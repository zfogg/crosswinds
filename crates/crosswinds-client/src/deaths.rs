use std::collections::VecDeque;

use bevy::{prelude::*, text::FontSize};
use crosswinds_sim::{
    AnnouncerEvent, CombatBody, Combatant, Death, HeroDefinition, HeroInstanceId, MatchState,
    SimEvent, Team,
};

use crate::{
    Game,
    menu::{LiveMatch, Screen},
    tick,
};

const FEED_SECONDS: f64 = 60.0;
const ANNOUNCEMENT_SECONDS: f64 = 2.8;
const PAGE_SIZE: usize = 8;
pub(crate) const MINION_FALL_SECONDS: f32 = 0.72;

#[derive(Clone, Debug, PartialEq)]
struct BannerEntry {
    text: String,
    color: Color,
}

pub(crate) struct DeathFeedback;

impl Plugin for DeathFeedback {
    fn build(&self, app: &mut App) {
        app.init_resource::<DeathLog>()
            .add_systems(Startup, spawn_labels)
            .add_systems(OnEnter(LiveMatch), reset_for_new_match)
            .add_systems(FixedUpdate, record.after(tick).run_if(in_state(LiveMatch)))
            .add_systems(Update, present);
    }
}

#[derive(Default, Resource)]
pub(crate) struct DeathLog {
    feed: VecDeque<(Death, f64)>,
    corpses: Vec<(Death, f32)>,
    announcements: VecDeque<BannerEntry>,
    showing: Option<(BannerEntry, f64)>,
    page: usize,
}

impl DeathLog {
    fn add(&mut self, death: Death, now: f64, match_time: f32) {
        self.feed.push_back((death, now + FEED_SECONDS));
        if matches!(death.victim, Combatant::Minion { .. }) {
            self.corpses.push((death, match_time));
        }
    }

    fn push_announcer(&mut self, event: AnnouncerEvent, game: &MatchState) {
        self.announcements
            .push_back(format_announcer_banner(event, game));
    }

    fn advance(&mut self, now: f64) {
        while self.feed.front().is_some_and(|(_, ends)| *ends <= now) {
            self.feed.pop_front();
        }
        if self.showing.as_ref().is_some_and(|(_, ends)| *ends <= now) {
            self.showing = None;
        }
        if self.showing.is_none() {
            self.showing = self
                .announcements
                .pop_front()
                .map(|banner| (banner, now + ANNOUNCEMENT_SECONDS));
        }
    }

    pub(crate) fn minion_death(&self, id: u32) -> Option<(Vec3, f32)> {
        self.corpses
            .iter()
            .find_map(|(death, started)| match death.victim {
                Combatant::Minion { id: victim, .. } if victim == id => {
                    Some((Vec3::from_array(death.position.to_array()), *started))
                }
                _ => None,
            })
    }
}

fn record(mut log: ResMut<DeathLog>, game: Res<Game>, real: Res<Time<Real>>) {
    log.corpses
        .retain(|(_, started)| game.0.time - started < MINION_FALL_SECONDS);
    for event in &game.0.events {
        match *event {
            SimEvent::Death(death) => log.add(death, real.elapsed_secs_f64(), game.0.time),
            SimEvent::Announcer(announcer) => log.push_announcer(announcer, &game.0),
            _ => {}
        }
    }
}

fn hero_label(game: &MatchState, id: HeroInstanceId) -> String {
    game.hero_instance(id).map_or_else(
        || format!("Hero {}", id.0 + 1),
        |hero| name(hero.combatant()),
    )
}

fn team_label(team: Team) -> &'static str {
    match team {
        Team::Tide => "TIDE",
        Team::Gale => "GALE",
    }
}

fn format_announcer_banner(event: AnnouncerEvent, game: &MatchState) -> BannerEntry {
    match event {
        AnnouncerEvent::FirstBlood { killer, victim } => BannerEntry {
            text: format!(
                "FIRST BLOOD  /  {} eliminated {}",
                hero_label(game, killer),
                hero_label(game, victim)
            ),
            color: Color::srgb(1.0, 0.36, 0.30),
        },
        AnnouncerEvent::MultiKill { killer, count } => BannerEntry {
            text: format!(
                "{}  /  {}",
                hero_label(game, killer),
                AnnouncerEvent::multikill_title(count)
            ),
            color: Color::srgb(1.0, 0.78, 0.32),
        },
        AnnouncerEvent::KillingSpree { killer, streak } => BannerEntry {
            text: format!(
                "{}  /  {} ({streak} kills)",
                hero_label(game, killer),
                AnnouncerEvent::spree_title(streak)
            ),
            color: Color::srgb(1.0, 0.64, 0.28),
        },
        AnnouncerEvent::Shutdown {
            killer,
            victim,
            ended_streak,
            bonus_gold,
        } => BannerEntry {
            text: format!(
                "SHUTDOWN (+{bonus_gold}g)  /  {} halted {} ({ended_streak})",
                hero_label(game, killer),
                hero_label(game, victim)
            ),
            color: Color::srgb(0.45, 0.90, 1.0),
        },
        AnnouncerEvent::Ace { team } => BannerEntry {
            text: format!("ACE!  /  {} WIPED THE ENEMY TEAM", team_label(team)),
            color: Color::srgb(1.0, 0.88, 0.38),
        },
        AnnouncerEvent::ObjectiveClaimed { team, kind } => BannerEntry {
            text: format!("{}  /  {}", team_label(team), kind.headline()),
            color: Color::srgb(0.38, 0.92, 0.78),
        },
    }
}

fn reset_for_new_match(mut log: ResMut<DeathLog>, game: Res<Game>) {
    if game.0.time == 0.0 {
        *log = DeathLog::default();
    }
}

fn name(combatant: Combatant) -> String {
    let team = match combatant.team() {
        Team::Tide => "Tide",
        Team::Gale => "Gale",
    };
    match combatant {
        Combatant::Hero { hero, .. } => {
            let definition = HeroDefinition::roster()
                .iter()
                .find(|definition| definition.id == hero);
            format!(
                "{team} {}",
                definition.map_or("hero", |definition| definition
                    .name
                    .split(',')
                    .next()
                    .unwrap_or(&definition.name))
            )
        }
        Combatant::Minion { id, .. } => format!("{team} minion {}", id + 1),
        Combatant::Tower { .. } => format!("{team} tower"),
        Combatant::Barge { .. } => format!("{team} barge"),
    }
}

#[derive(Component)]
enum DeathLabel {
    Feed,
    Announcement,
}

fn spawn_labels(mut commands: Commands) {
    commands.spawn((
        DeathLabel::Feed,
        Text::default(),
        TextFont {
            font_size: FontSize::Px(14.0),
            ..default()
        },
        TextColor(Color::srgb(0.86, 0.95, 0.98)),
        BackgroundColor(Color::srgba(0.01, 0.035, 0.06, 0.82)),
        GlobalZIndex(21),
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(14.0),
            top: Val::Px(20.0),
            max_width: Val::Percent(55.0),
            padding: UiRect::all(Val::Px(9.0)),
            ..default()
        },
    ));
    commands.spawn((
        DeathLabel::Announcement,
        Text::default(),
        TextFont {
            font_size: FontSize::Px(26.0),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.76, 0.38)),
        TextLayout::justify(Justify::Center),
        GlobalZIndex(22),
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Percent(23.0),
            ..default()
        },
    ));
}

fn present(
    real: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<State<Screen>>,
    mut log: ResMut<DeathLog>,
    mut labels: Query<(&DeathLabel, &mut Text, &mut TextColor, &mut Visibility)>,
) {
    let visible = matches!(
        screen.get(),
        Screen::Playing | Screen::EscMenu | Screen::Results
    );
    log.advance(real.elapsed_secs_f64());
    let pages = log.feed.len().div_ceil(PAGE_SIZE).max(1);
    if keys.just_pressed(KeyCode::PageUp) {
        log.page += 1;
    }
    if keys.just_pressed(KeyCode::PageDown) {
        log.page = log.page.saturating_sub(1);
    }
    log.page = log.page.min(pages - 1);
    for (label, mut text, mut color, mut visibility) in &mut labels {
        let (content, next_color) = if !visible {
            (String::new(), None)
        } else {
            match label {
                DeathLabel::Feed if !log.feed.is_empty() => {
                    let mut rows = log
                        .feed
                        .iter()
                        .rev()
                        .skip(log.page * PAGE_SIZE)
                        .take(PAGE_SIZE)
                        .map(|(death, _)| {
                            format!("{} defeated {}", name(death.killer), name(death.victim))
                        })
                        .collect::<Vec<_>>();
                    if pages > 1 {
                        rows.push(format!("PgUp/PgDn  {}/{}", log.page + 1, pages));
                    }
                    (rows.join("\n"), None)
                }
                DeathLabel::Announcement => log.showing.as_ref().map_or_else(
                    || (String::new(), None),
                    |(banner, _)| (banner.text.clone(), Some(banner.color)),
                ),
                DeathLabel::Feed => (String::new(), None),
            }
        };
        if let Some(tint) = next_color
            && color.0 != tint
        {
            color.0 = tint;
        }
        visibility.set_if_neq(if content.is_empty() {
            Visibility::Hidden
        } else {
            Visibility::Visible
        });
        if **text != content {
            **text = content;
        }
    }
}

#[cfg(test)]
mod tests {
    use crosswinds_sim::{AnnouncerObjective, HeroId};

    use super::*;

    #[test]
    fn simultaneous_announcer_banners_wait_for_the_active_banner() {
        let game = MatchState::campaign([HeroId::Brann; 5], [HeroId::Sable; 5]);
        let mut log = DeathLog::default();
        let killer = HeroInstanceId(0);
        let victim = HeroInstanceId(5);
        for event in [
            AnnouncerEvent::FirstBlood { killer, victim },
            AnnouncerEvent::MultiKill { killer, count: 2 },
            AnnouncerEvent::MultiKill { killer, count: 3 },
            AnnouncerEvent::Shutdown {
                killer: victim,
                victim: killer,
                ended_streak: 3,
                bonus_gold: 150,
            },
            AnnouncerEvent::Ace { team: Team::Tide },
            AnnouncerEvent::ObjectiveClaimed {
                team: Team::Tide,
                kind: AnnouncerObjective::AnchorCaptured,
            },
        ] {
            log.push_announcer(event, &game);
        }

        log.advance(1.0);
        assert!(log.showing.as_ref().unwrap().0.text.contains("FIRST BLOOD"));
        log.advance(4.0);
        assert!(log.showing.as_ref().unwrap().0.text.contains("DOUBLE KILL"));
        log.advance(7.0);
        assert!(log.showing.as_ref().unwrap().0.text.contains("TRIPLE KILL"));
        log.advance(10.0);
        assert!(
            log.showing
                .as_ref()
                .unwrap()
                .0
                .text
                .contains("SHUTDOWN (+150g)")
        );
        log.advance(13.0);
        assert!(log.showing.as_ref().unwrap().0.text.contains("ACE!"));
        log.advance(16.0);
        assert!(
            log.showing
                .as_ref()
                .unwrap()
                .0
                .text
                .contains("STORM ANCHOR CAPTURED")
        );
    }

    #[test]
    fn death_feed_expires_after_feed_window() {
        let mut log = DeathLog::default();
        let death = Death {
            killer: Combatant::Hero {
                id: HeroInstanceId(0),
                team: Team::Tide,
                hero: HeroId::Brann,
            },
            victim: Combatant::Hero {
                id: HeroInstanceId(1),
                team: Team::Gale,
                hero: HeroId::Sable,
            },
            position: Default::default(),
        };
        for time in [1.0, 2.0, 2.0] {
            log.add(death, time, time as f32);
        }
        log.advance(61.0);
        assert_eq!(log.feed.len(), 2);
        log.advance(62.0);
        assert!(log.feed.is_empty());
    }
}
