//! Authoritative kill-streak, multikill, shutdown, ace, and objective announcer tracker.

use serde::{Deserialize, Serialize};

use crate::{HeroInstanceId, SeatMap, SimEvent, Team};

/// Maximum elapsed seconds between consecutive hero kills to continue a multikill chain.
pub const MULTIKILL_WINDOW_SECONDS: f32 = 10.0;
/// Minimum uninterrupted hero kills required to trigger a Killing Spree or Shutdown bounty.
pub const KILLING_SPREE_THRESHOLD: u8 = 3;

/// Match-wide objective milestones celebrated by [`AnnouncerEvent::ObjectiveClaimed`].
///
/// Extensible for jungle/boss objectives (e.g., Squall Herald / Tempest Leviathan in #36).
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum AnnouncerObjective {
    AnchorCaptured,
    TowerDestroyed,
    BargeClaimed,
    CoreDestroyed,
}

impl AnnouncerObjective {
    /// Bounded OTLP attribute label for objective announcements.
    pub const fn telemetry_name(self) -> &'static str {
        match self {
            Self::AnchorCaptured => "anchor_captured",
            Self::TowerDestroyed => "tower_destroyed",
            Self::BargeClaimed => "barge_claimed",
            Self::CoreDestroyed => "core_destroyed",
        }
    }

    pub const fn headline(self) -> &'static str {
        match self {
            Self::AnchorCaptured => "STORM ANCHOR CAPTURED",
            Self::TowerDestroyed => "TOWER DESTROYED",
            Self::BargeClaimed => "BARGE DELIVERED",
            Self::CoreDestroyed => "CORE DESTROYED",
        }
    }
}

/// Deterministic match-wide momentum callouts emitted by [`KillTracker`] and replicated to clients.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum AnnouncerEvent {
    FirstBlood {
        killer: HeroInstanceId,
        victim: HeroInstanceId,
    },
    /// Consecutive hero kills within [`MULTIKILL_WINDOW_SECONDS`] (`2`=Double .. `5`=Penta).
    MultiKill {
        killer: HeroInstanceId,
        count: u8,
    },
    KillingSpree {
        killer: HeroInstanceId,
        streak: u8,
    },
    Shutdown {
        killer: HeroInstanceId,
        victim: HeroInstanceId,
        ended_streak: u8,
        bonus_gold: u32,
    },
    Ace {
        team: Team,
    },
    ObjectiveClaimed {
        team: Team,
        kind: AnnouncerObjective,
    },
}

impl AnnouncerEvent {
    /// Bounded OTLP attribute label suitable for `combat.announcer_event` counters.
    pub const fn telemetry_kind(self) -> &'static str {
        match self {
            Self::FirstBlood { .. } => "first_blood",
            Self::MultiKill { count: 2, .. } => "double_kill",
            Self::MultiKill { count: 3, .. } => "triple_kill",
            Self::MultiKill { count: 4, .. } => "quadra_kill",
            Self::MultiKill { count: 5, .. } => "penta_kill",
            Self::MultiKill { .. } => "multi_kill",
            Self::KillingSpree { .. } => "killing_spree",
            Self::Shutdown { .. } => "shutdown",
            Self::Ace { .. } => "ace",
            Self::ObjectiveClaimed { kind, .. } => kind.telemetry_name(),
        }
    }

    /// Headline tier text for a multikill count (`2` = `"DOUBLE KILL"`, ..., `5` = `"PENTA KILL"`).
    pub fn multikill_title(count: u8) -> &'static str {
        match count {
            2 => "DOUBLE KILL",
            3 => "TRIPLE KILL",
            4 => "QUADRA KILL",
            5 => "PENTA KILL",
            _ => "RAMPAGE KILL",
        }
    }

    /// Headline tier text for a killing spree streak (`3+`).
    pub fn spree_title(streak: u8) -> &'static str {
        match streak {
            3 => "KILLING SPREE",
            4 => "RAMPAGE",
            5 => "UNSTOPPABLE",
            6 => "DOMINATING",
            7 => "GODLIKE",
            _ => "LEGENDARY",
        }
    }
}

/// Deterministic shutdown bonus gold awarded for ending an opposing hero's streak.
///
/// Consumed directly by `GoldBounty` in the economy pipeline (#42).
pub const fn shutdown_bonus_gold(victim_streak: u8) -> u32 {
    if victim_streak < KILLING_SPREE_THRESHOLD {
        return 0;
    }
    let extra_tiers = (victim_streak - KILLING_SPREE_THRESHOLD) as u32;
    let bonus = 150 + extra_tiers * 100;
    if bonus > 750 { 750 } else { bonus }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HeroKillStreak {
    pub kill_streak: u8,
    pub multikill_count: u8,
    pub last_kill_time: Option<f32>,
}

/// Authoritative per-match kill-streak and multikill state backed by [`SeatMap`].
#[derive(Clone, Copy, Debug, Default)]
pub struct KillTracker {
    streaks: SeatMap<HeroKillStreak>,
    first_blood_claimed: bool,
    /// Tracks whether `Ace` has already been announced for `[Tide, Gale]` being wiped, preventing
    /// duplicate `Ace` callouts on same-tick AoE multi-kills until a hero on that team respawns.
    team_wiped: [bool; 2],
}

fn team_slot(team: Team) -> usize {
    match team {
        Team::Tide => 0,
        Team::Gale => 1,
    }
}

impl KillTracker {
    pub fn first_blood_claimed(&self) -> bool {
        self.first_blood_claimed
    }

    pub fn streak_of(&self, hero: HeroInstanceId) -> HeroKillStreak {
        self.streaks.get(hero).copied().unwrap_or_default()
    }

    /// Rearm Ace detection for `team` once any hero on that team respawns.
    pub fn on_hero_respawned(&mut self, team: Team) {
        self.team_wiped[team_slot(team)] = false;
    }

    /// Reset a hero's streak when executed by non-hero damage (tower/minion/environment).
    pub fn on_hero_executed(&mut self, victim: HeroInstanceId) {
        self.reset_streak(victim);
    }

    /// Record a hero-on-hero kill, emit all resulting [`AnnouncerEvent`]s into `events`, and
    /// return the deterministic shutdown bonus gold (`0` if the victim was not on a spree).
    pub fn on_hero_kill(
        &mut self,
        now: f32,
        killer: HeroInstanceId,
        victim: HeroInstanceId,
        killer_team: Team,
        victim_team_all_dead: bool,
        events: &mut Vec<SimEvent>,
    ) -> u32 {
        if !self.first_blood_claimed {
            self.first_blood_claimed = true;
            events.push(SimEvent::Announcer(AnnouncerEvent::FirstBlood {
                killer,
                victim,
            }));
        }

        let ended_streak = self.streak_of(victim).kill_streak;
        self.reset_streak(victim);
        let bonus_gold = shutdown_bonus_gold(ended_streak);
        if ended_streak >= KILLING_SPREE_THRESHOLD {
            events.push(SimEvent::Announcer(AnnouncerEvent::Shutdown {
                killer,
                victim,
                ended_streak,
                bonus_gold,
            }));
        }

        let Some(streak) = self
            .streaks
            .entry_or_insert_with(killer, HeroKillStreak::default)
        else {
            return bonus_gold;
        };

        streak.kill_streak = streak.kill_streak.saturating_add(1);
        let chained = streak
            .last_kill_time
            .is_some_and(|prev| now - prev <= MULTIKILL_WINDOW_SECONDS);
        streak.multikill_count = if chained {
            streak.multikill_count.saturating_add(1)
        } else {
            1
        };
        streak.last_kill_time = Some(now);

        let multikill_count = streak.multikill_count;
        let kill_streak = streak.kill_streak;

        if multikill_count >= 2 {
            events.push(SimEvent::Announcer(AnnouncerEvent::MultiKill {
                killer,
                count: multikill_count,
            }));
        }
        if kill_streak >= KILLING_SPREE_THRESHOLD {
            events.push(SimEvent::Announcer(AnnouncerEvent::KillingSpree {
                killer,
                streak: kill_streak,
            }));
        }
        if victim_team_all_dead {
            let slot = team_slot(killer_team.opponent());
            if !self.team_wiped[slot] {
                self.team_wiped[slot] = true;
                events.push(SimEvent::Announcer(AnnouncerEvent::Ace {
                    team: killer_team,
                }));
            }
        } else {
            self.team_wiped[team_slot(killer_team.opponent())] = false;
        }

        bonus_gold
    }

    fn reset_streak(&mut self, hero: HeroInstanceId) {
        if let Some(entry) = self.streaks.get_mut(hero) {
            *entry = HeroKillStreak::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn announcer_events(events: &[SimEvent]) -> Vec<AnnouncerEvent> {
        events
            .iter()
            .filter_map(|event| match *event {
                SimEvent::Announcer(ann) => Some(ann),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn first_blood_fires_once_and_multikill_window_resets_after_ten_seconds() {
        let mut tracker = KillTracker::default();
        let mut events = Vec::new();
        let killer = HeroInstanceId(0);

        let bonus = tracker.on_hero_kill(
            10.0,
            killer,
            HeroInstanceId(5),
            Team::Tide,
            false,
            &mut events,
        );
        assert_eq!(bonus, 0);
        assert_eq!(
            announcer_events(&events),
            vec![AnnouncerEvent::FirstBlood {
                killer,
                victim: HeroInstanceId(5)
            }]
        );

        events.clear();
        tracker.on_hero_kill(
            18.0,
            killer,
            HeroInstanceId(6),
            Team::Tide,
            false,
            &mut events,
        );
        assert_eq!(
            announcer_events(&events),
            vec![AnnouncerEvent::MultiKill { killer, count: 2 }]
        );

        // 10.5s later: multikill chain expires, but killing spree continues to 3!
        events.clear();
        tracker.on_hero_kill(
            28.5,
            killer,
            HeroInstanceId(7),
            Team::Tide,
            false,
            &mut events,
        );
        assert_eq!(
            announcer_events(&events),
            vec![AnnouncerEvent::KillingSpree { killer, streak: 3 }]
        );
        assert_eq!(tracker.streak_of(killer).multikill_count, 1);
        assert_eq!(tracker.streak_of(killer).kill_streak, 3);
    }

    #[test]
    fn penta_kill_ace_and_shutdown_reset_work_deterministically() {
        let mut tracker = KillTracker::default();
        let mut events = Vec::new();
        let killer = HeroInstanceId(0);
        let avenger = HeroInstanceId(5);

        for (i, victim_seat) in [5u8, 6, 7, 8, 9].into_iter().enumerate() {
            let all_dead = i == 4;
            tracker.on_hero_kill(
                20.0 + i as f32 * 1.5,
                killer,
                HeroInstanceId(victim_seat),
                Team::Tide,
                all_dead,
                &mut events,
            );
        }
        let ann = announcer_events(&events);
        assert!(ann.contains(&AnnouncerEvent::MultiKill { killer, count: 5 }));
        assert!(ann.contains(&AnnouncerEvent::KillingSpree { killer, streak: 5 }));
        assert!(ann.contains(&AnnouncerEvent::Ace { team: Team::Tide }));

        // Avenger shuts down the 5-kill spree!
        events.clear();
        let bonus = tracker.on_hero_kill(40.0, avenger, killer, Team::Gale, false, &mut events);
        assert_eq!(bonus, shutdown_bonus_gold(5));
        assert_eq!(bonus, 350);
        assert_eq!(
            announcer_events(&events),
            vec![AnnouncerEvent::Shutdown {
                killer: avenger,
                victim: killer,
                ended_streak: 5,
                bonus_gold: 350,
            }]
        );
        assert_eq!(tracker.streak_of(killer).kill_streak, 0);
        assert_eq!(tracker.streak_of(killer).multikill_count, 0);
    }

    #[test]
    fn same_tick_multi_kill_emits_ace_only_once_until_respawn() {
        let mut tracker = KillTracker::default();
        let mut events = Vec::new();
        let killer = HeroInstanceId(0);

        // Two final enemies die in the same tick; both calls observe `victim_team_all_dead == true`.
        tracker.on_hero_kill(
            30.0,
            killer,
            HeroInstanceId(8),
            Team::Tide,
            true,
            &mut events,
        );
        tracker.on_hero_kill(
            30.0,
            killer,
            HeroInstanceId(9),
            Team::Tide,
            true,
            &mut events,
        );
        let ace_count = announcer_events(&events)
            .into_iter()
            .filter(|e| matches!(e, AnnouncerEvent::Ace { team: Team::Tide }))
            .count();
        assert_eq!(ace_count, 1, "Ace must fire once per team wipe");

        // Once a Gale hero respawns, a subsequent wipe emits Ace again.
        events.clear();
        tracker.on_hero_respawned(Team::Gale);
        tracker.on_hero_kill(
            45.0,
            killer,
            HeroInstanceId(5),
            Team::Tide,
            true,
            &mut events,
        );
        assert!(announcer_events(&events).contains(&AnnouncerEvent::Ace { team: Team::Tide }));
    }

    #[test]
    fn shutdown_bonus_gold_scales_monotonically_and_caps() {
        assert_eq!(shutdown_bonus_gold(0), 0);
        assert_eq!(shutdown_bonus_gold(2), 0);
        assert_eq!(shutdown_bonus_gold(3), 150);
        assert_eq!(shutdown_bonus_gold(4), 250);
        assert_eq!(shutdown_bonus_gold(5), 350);
        assert_eq!(shutdown_bonus_gold(9), 750);
        assert_eq!(shutdown_bonus_gold(20), 750);
    }
}
