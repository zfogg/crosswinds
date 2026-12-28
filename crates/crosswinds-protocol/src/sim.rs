//! Conversions between Campaign wire values and the shared simulation.

use crosswinds_sim as sim;

use crate::{
    AbilitySlot, AnchorFrame, DeathRecap, DeathRecapEntry, HeroPick, NetEntityId, PlayerId, Team,
};

impl From<sim::Team> for Team {
    fn from(team: sim::Team) -> Self {
        match team {
            sim::Team::Tide => Self::Tide,
            sim::Team::Gale => Self::Gale,
        }
    }
}

impl From<Team> for sim::Team {
    fn from(team: Team) -> Self {
        match team {
            Team::Tide => Self::Tide,
            Team::Gale => Self::Gale,
        }
    }
}

impl From<sim::HeroId> for HeroPick {
    fn from(hero: sim::HeroId) -> Self {
        match hero {
            sim::HeroId::Brann => Self::Brann,
            sim::HeroId::Sable => Self::Sable,
            sim::HeroId::Ione => Self::Ione,
            sim::HeroId::Pip => Self::Pip,
            sim::HeroId::Kestral => Self::Kestral,
        }
    }
}

impl From<HeroPick> for sim::HeroId {
    fn from(hero: HeroPick) -> Self {
        match hero {
            HeroPick::Brann => Self::Brann,
            HeroPick::Sable => Self::Sable,
            HeroPick::Ione => Self::Ione,
            HeroPick::Pip => Self::Pip,
            HeroPick::Kestral => Self::Kestral,
        }
    }
}

impl From<PlayerId> for sim::HeroInstanceId {
    fn from(player: PlayerId) -> Self {
        Self(player.0)
    }
}

impl From<sim::HeroInstanceId> for PlayerId {
    fn from(id: sim::HeroInstanceId) -> Self {
        Self(id.0)
    }
}

impl From<sim::Combatant> for NetEntityId {
    fn from(combatant: sim::Combatant) -> Self {
        match combatant {
            sim::Combatant::Hero { id, .. } => Self::Hero(id.into()),
            sim::Combatant::Minion { id, .. } => Self::Minion(id),
            sim::Combatant::Tower { id, .. } => Self::Tower(id),
            sim::Combatant::Barge { id, .. } => Self::Barge(id),
        }
    }
}

impl From<sim::AnchorState> for AnchorFrame {
    fn from(anchor: sim::AnchorState) -> Self {
        match anchor {
            sim::AnchorState::Ready => Self::Ready,
            sim::AnchorState::Capturing { team, remaining } => Self::Capturing {
                team: team.into(),
                remaining,
            },
            sim::AnchorState::Scheduled { team } => Self::Scheduled { team: team.into() },
            sim::AnchorState::Open { remaining } => Self::Open { remaining },
            sim::AnchorState::Cooling { remaining } => Self::Cooling { remaining },
        }
    }
}

impl From<AnchorFrame> for sim::AnchorState {
    fn from(anchor: AnchorFrame) -> Self {
        match anchor {
            AnchorFrame::Ready => Self::Ready,
            AnchorFrame::Capturing { team, remaining } => Self::Capturing {
                team: team.into(),
                remaining,
            },
            AnchorFrame::Scheduled { team } => Self::Scheduled { team: team.into() },
            AnchorFrame::Open { remaining } => Self::Open { remaining },
            AnchorFrame::Cooling { remaining } => Self::Cooling { remaining },
        }
    }
}

impl From<&sim::DeathRecap> for DeathRecap {
    fn from(recap: &sim::DeathRecap) -> Self {
        Self {
            victim: recap.victim.into(),
            killer: recap.killer.into(),
            killer_team: recap.killer.team().into(),
            window_seconds: recap.window_seconds,
            total_cc_seconds: recap.total_cc_seconds,
            breakdown: recap
                .breakdown
                .iter()
                .map(|entry| DeathRecapEntry {
                    source: entry.source.into(),
                    source_team: entry.source.team().into(),
                    kind: entry.kind,
                    total_damage: entry.total_damage,
                    total_mitigated: entry.total_mitigated,
                    hit_count: entry.hit_count,
                })
                .collect(),
        }
    }
}

pub fn ability_slot(
    hero: &(impl sim::Player + ?Sized),
    ability: sim::AbilityId,
) -> Option<AbilitySlot> {
    let index = hero
        .definition()
        .abilities
        .iter()
        .position(|definition| definition.id == ability)?;
    [
        AbilitySlot::First,
        AbilitySlot::Second,
        AbilitySlot::Third,
        AbilitySlot::Ultimate,
    ]
    .get(index)
    .copied()
}
