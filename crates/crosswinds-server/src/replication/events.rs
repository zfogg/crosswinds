//! `SimEvent` to protocol `GameplayEvent` translation and per-viewer event filtering.

use std::collections::VecDeque;

use crosswinds_protocol::{
    GameplayEvent, ImpactFeedbackRecipient, ImpactMarkRecipient, MatchEvent, NetEntityId,
};
use crosswinds_sim::{
    AttackOutcome, DeliveryTransition, DeliveryZoneFrame, ImpactFeedbackTarget, ImpactMarkTarget,
    PushableWall, SimEvent, TerrainSurface, WardFrame,
};

use crate::match_host::RecordedEvent;

use super::ViewerScope;

pub(super) fn filter_events(
    events: &VecDeque<RecordedEvent>,
    scope: &ViewerScope<'_>,
    walls: &[&PushableWall],
    delivery_zones: &[DeliveryZoneFrame],
    wards: &[WardFrame],
) -> Vec<MatchEvent> {
    events
        .iter()
        .filter_map(|recorded| filter_recorded_event(recorded, scope, walls, delivery_zones, wards))
        .collect()
}

fn filter_recorded_event(
    recorded: &RecordedEvent,
    scope: &ViewerScope<'_>,
    walls: &[&PushableWall],
    delivery_zones: &[DeliveryZoneFrame],
    wards: &[WardFrame],
) -> Option<MatchEvent> {
    let team_index = scope.team_index();
    if team_index.is_some_and(|i| !recorded.visible_to_team[i]) {
        return None;
    }
    let mut event = recorded.event.clone();
    let keep = match &mut event.effect {
        GameplayEvent::Attack { source, .. } | GameplayEvent::Impact { source, .. } => {
            scope.can_see_event_entity(*source)
        }
        GameplayEvent::Death {
            source,
            victim,
            position,
            ..
        } => {
            let show = scope.can_see_entity(*source) && scope.can_see_entity(*victim);
            let death_pos_hidden = team_index.is_some_and(|i| !recorded.death_position_visible[i]);
            if show && (!scope.can_see_event_entity(*victim) || death_pos_hidden) {
                *position = [0.0; 3];
            }
            show
        }
        GameplayEvent::Damage { source, target, .. } => {
            scope.can_see_entity(*source) && scope.can_see_event_entity(*target)
        }
        GameplayEvent::CastRequest { player: caster, .. }
        | GameplayEvent::CastEnded { player: caster, .. } => scope.can_see_cast_lifecycle(*caster),
        GameplayEvent::AbilityStarted { player: caster, .. }
        | GameplayEvent::AbilityReleased { player: caster, .. }
        | GameplayEvent::PriorityParcelReady { player: caster, .. } => {
            scope.can_see_event_entity(NetEntityId::Hero(*caster))
        }
        GameplayEvent::PassiveTriggered {
            player: caster,
            position,
            ..
        } => {
            scope.can_see_event_entity(NetEntityId::Hero(*caster))
                && scope.can_scout_point(glam::Vec3::from_array(*position))
        }
        GameplayEvent::ImpactFeedback { target, .. } => match *target {
            ImpactFeedbackRecipient::Body { id, .. } => scope.can_see_event_entity(id),
            ImpactFeedbackRecipient::Movable(id) => walls.iter().any(|wall| wall.id() == id),
        },
        GameplayEvent::ImpactMark { source, target, .. } => {
            scope.can_see_event_entity(*source)
                && match *target {
                    ImpactMarkRecipient::Body { id, .. } => scope.can_see_event_entity(id),
                    ImpactMarkRecipient::Movable(id) => walls.iter().any(|wall| wall.id() == id),
                    ImpactMarkRecipient::Banner(id) => delivery_zones
                        .iter()
                        .any(|zone| u32::from(zone.owner) == id),
                    ImpactMarkRecipient::Ward(id) => wards.iter().any(|ward| ward.id == id),
                    ImpactMarkRecipient::StaticTerrain { .. }
                    | ImpactMarkRecipient::ArenaCover(_)
                    | ImpactMarkRecipient::Core(_) => true,
                }
        }
        GameplayEvent::Bridge { .. } => true,
        GameplayEvent::MinionStrike { id, .. } => {
            scope.can_see_event_entity(NetEntityId::Minion(*id))
        }
        GameplayEvent::WardPlaced {
            id, team, position, ..
        } => {
            scope.can_see_entity(NetEntityId::Ward(*id))
                && (scope.is_omniscient()
                    || scope.viewer_team().is_some_and(|viewer| {
                        viewer == (*team).into()
                            || scope.can_scout_point(
                                glam::Vec3::from_array(*position) + glam::Vec3::Y * 0.55,
                            )
                    }))
        }
        GameplayEvent::WardDestroyed { id, .. } => scope.can_see_entity(NetEntityId::Ward(*id)),
    };
    keep.then_some(event)
}

pub(crate) fn event(event: SimEvent) -> Option<GameplayEvent> {
    match event {
        SimEvent::ImpactMark {
            source,
            target,
            point,
            normal,
            tick_fraction,
        } => Some(GameplayEvent::ImpactMark {
            source: source.into(),
            source_team: source.team().into(),
            target: match target {
                ImpactMarkTarget::Body(body) => ImpactMarkRecipient::Body {
                    id: body.into(),
                    team: body.team().into(),
                },
                ImpactMarkTarget::Movable(id) => ImpactMarkRecipient::Movable(id),
                ImpactMarkTarget::Terrain(TerrainSurface::Static(id)) => {
                    ImpactMarkRecipient::StaticTerrain(id)
                }
                ImpactMarkTarget::Terrain(TerrainSurface::ArenaCover(id)) => {
                    ImpactMarkRecipient::ArenaCover(id)
                }
                ImpactMarkTarget::Core(team) => ImpactMarkRecipient::Core(team.into()),
                ImpactMarkTarget::Banner(id) => ImpactMarkRecipient::Banner(id),
                ImpactMarkTarget::Ward(id) => ImpactMarkRecipient::Ward(id),
            },
            point: point.to_array(),
            normal: normal.to_array(),
            tick_fraction,
        }),
        SimEvent::ImpactFeedback {
            target,
            friendly,
            tick_fraction,
        } => Some(GameplayEvent::ImpactFeedback {
            target: match target {
                ImpactFeedbackTarget::Body(body) => ImpactFeedbackRecipient::Body {
                    id: body.into(),
                    team: body.team().into(),
                },
                ImpactFeedbackTarget::Movable(id) => ImpactFeedbackRecipient::Movable(id),
            },
            friendly,
            tick_fraction,
        }),
        SimEvent::PriorityParcel {
            owner,
            position,
            transition: DeliveryTransition::Ready,
        } => Some(GameplayEvent::PriorityParcelReady {
            player: owner.into(),
            position: position.to_array(),
        }),
        SimEvent::PassiveTriggered {
            owner,
            kind,
            position,
        } => Some(GameplayEvent::PassiveTriggered {
            player: owner.into(),
            kind,
            position: position.to_array(),
        }),
        SimEvent::AttackStarted { source, position } => Some(GameplayEvent::Attack {
            source: source.into(),
            team: source.team().into(),
            position: position.to_array(),
        }),
        SimEvent::Death(death) => Some(GameplayEvent::Death {
            source: death.killer.into(),
            victim: death.victim.into(),
            teams: [death.killer.team().into(), death.victim.team().into()],
            position: death.position.to_array(),
        }),
        SimEvent::Damage(hit) => Some(GameplayEvent::Damage {
            source: hit.source.into(),
            target: hit.target.into(),
            teams: [hit.source.team().into(), hit.target.team().into()],
            position: hit.position.to_array(),
            amount: hit.amount,
            tick_fraction: hit.tick_fraction,
        }),
        SimEvent::ProjectileImpact(hit) => Some(GameplayEvent::Impact {
            source: hit.source.into(),
            from: hit.from.to_array(),
            position: hit.center.to_array(),
            direction: hit.direction.to_array(),
            team: hit.team.into(),
            kind: hit.kind,
            hit: hit.outcome == AttackOutcome::Hit,
            blocked: hit.outcome == AttackOutcome::Blocked,
            stopped: hit.stopped,
            tick_fraction: hit.tick_fraction,
        }),
        SimEvent::AnchorOpened => Some(GameplayEvent::Bridge { open: true }),
        SimEvent::AnchorClosed => Some(GameplayEvent::Bridge { open: false }),
        SimEvent::MinionStrike {
            id,
            position,
            landed,
            tick_fraction,
        } => Some(GameplayEvent::MinionStrike {
            id,
            position: position.to_array(),
            landed,
            tick_fraction,
        }),
        SimEvent::WardPlaced {
            id,
            team,
            kind,
            position,
            ..
        } => Some(GameplayEvent::WardPlaced {
            id,
            team: team.into(),
            kind,
            position: position.to_array(),
        }),
        SimEvent::WardDestroyed { id, kind } => Some(GameplayEvent::WardDestroyed { id, kind }),
        _ => None,
    }
}
