//! Snapshot frame builders for heroes, minions, towers, cores, arena, anchor, props, and effects.

use crosswinds_protocol::{
    AbilityFrame, AnchorFrame, ArenaFrame, CastFrame, CoreFrame, HeroFrame, HeroVitals,
    MinionFrame, NetEntityId, ProjectileFrame, ShockwaveFrame, TowerFrame, ZoneFrame,
    sim::ability_slot,
};
use crosswinds_sim::{
    CombatBody, Combatant, DeliveryZoneFrame, DynamicPushableFrame, Friend, HeroState,
    MatchOutcome, MatchState, ObjectiveEvent, Player, PushableWall, SkillId, SkillType, Slowable,
    StormWard, Team, TempestMooring, TempestMooringFrame, WardFrame, WindRibbonFrame, ZoneKind,
};

use super::ViewerScope;

pub(super) fn visible_walls<'a>(scope: &ViewerScope<'a>) -> Vec<&'a PushableWall> {
    scope
        .sim()
        .pushable_walls()
        .iter()
        .filter(|wall| scope.can_scout_wall(wall))
        .collect()
}

pub(super) fn pushable_wall_centers(walls: &[&PushableWall]) -> Vec<[f32; 3]> {
    walls.iter().map(|wall| wall.bounds().center).collect()
}

pub(super) fn pushable_wall_latched(walls: &[&PushableWall]) -> Vec<bool> {
    walls.iter().map(|wall| wall.is_latched()).collect()
}

pub(super) fn pushable_wall_cooldowns(walls: &[&PushableWall]) -> Vec<bool> {
    walls.iter().map(|wall| wall.is_cooling_down()).collect()
}

pub(super) fn dynamic_pushables(
    sim: &MatchState,
    walls: &[&PushableWall],
) -> Vec<DynamicPushableFrame> {
    sim.dynamic_pushables()
        .filter(|frame| walls.iter().any(|wall| wall.id() == frame.id))
        .collect()
}

pub(super) fn wind_ribbons(scope: &ViewerScope<'_>) -> Vec<WindRibbonFrame> {
    scope
        .sim()
        .wind_ribbons()
        .iter()
        .filter(|ribbon| scope.can_scout_wind_ribbon(ribbon))
        .map(Into::into)
        .collect()
}

pub(super) fn delivery_zones(scope: &ViewerScope<'_>) -> Vec<DeliveryZoneFrame> {
    scope
        .sim()
        .delivery_zones()
        .iter()
        .filter(|zone| scope.can_scout_delivery_zone(zone))
        .map(Into::into)
        .collect()
}

pub(super) fn tempest_moorings(scope: &ViewerScope<'_>) -> Vec<TempestMooringFrame> {
    scope
        .sim()
        .tempest_moorings()
        .iter()
        .filter(|zone| scope.can_scout_tempest_mooring(zone))
        .map(TempestMooring::frame)
        .collect()
}

pub(super) fn wards(scope: &ViewerScope<'_>) -> Vec<WardFrame> {
    scope
        .sim()
        .wards()
        .iter()
        .filter(|ward| scope.can_see_ward(ward))
        .map(StormWard::frame)
        .collect()
}

pub(super) fn arena_frame(sim: &MatchState) -> Option<ArenaFrame> {
    sim.arena_tickets().map(|tickets| ArenaFrame {
        cover_seed: sim.arena_cover_seed().expect("Arena has a cover schedule"),
        push_event: sim.terrain().is_push_event(),
        tickets,
        barge: sim.arena_barge(),
        winner: match sim.outcome {
            MatchOutcome::InProgress => None,
            MatchOutcome::TideVictory => Some(Team::Tide.into()),
            MatchOutcome::GaleVictory => Some(Team::Gale.into()),
        },
    })
}

pub(super) fn objective_events(sim: &MatchState) -> Vec<ObjectiveEvent> {
    if sim.outcome == MatchOutcome::InProgress {
        Vec::new()
    } else {
        sim.objective_events().to_vec()
    }
}

pub(super) fn hero_frames(scope: &ViewerScope<'_>) -> Vec<HeroFrame> {
    scope
        .sim()
        .heroes()
        .filter(|hero| scope.can_see_entity(NetEntityId::Hero(hero.instance_id().into())))
        .map(|hero| hero_frame(scope, hero))
        .collect()
}

fn hero_frame(scope: &ViewerScope<'_>, hero: &HeroState) -> HeroFrame {
    let sim = scope.sim();
    let unseen = scope.is_hero_unseen(hero);
    let can_see_trinket = scope.can_see_hero_trinket(hero);
    let mut abilities = [AbilityFrame::default(); 4];
    for ((_, state), output) in hero.abilities().zip(&mut abilities) {
        *output = AbilityFrame {
            rank: state.rank as u8,
            cooldown: state.cooldown,
        };
    }
    let cast = sim.cast_view_for(hero.instance_id(), 0.0).and_then(|cast| {
        Some(CastFrame {
            slot: ability_slot(hero, cast.ability)?,
            direction: cast.direction.to_array(),
            pose: cast.pose,
            windup: cast.windup,
            ground: cast
                .ground
                .map(|ground| (ground.center.to_array(), ground.radius)),
        })
    });
    let mut frame = HeroFrame {
        player: hero.instance_id().into(),
        pick: hero.definition().id.into(),
        team: hero.team().into(),
        position: hero.position().to_array(),
        facing: hero.facing().to_array(),
        alive: hero.is_alive(),
        priority_parcel_ready: hero
            .skill_is_ready(SkillId::PipPriorityParcel, SkillType::SkillPassive),
        revealed_to_viewer: scope.is_hero_revealed(hero),
        unseen,
        vitals: scope.can_scout_hero(hero).then(|| HeroVitals {
            health: hero.health(),
            mana: hero.current_mana(),
            shield: hero.shield_amount(),
        }),
        stats: hero.stats(),
        level: hero.level(),
        xp: hero.xp(),
        skill_points: hero.skill_points(),
        attack_cooldown: hero.attack_cooldown(),
        attack_pose: hero.attack_pose(0.0),
        attack_serial: hero.attack_serial,
        respawn_seconds: hero.respawn_time_remaining(sim.time),
        slowed: hero.is_slowed(),
        speed_multiplier: hero.speed_multiplier(),
        dashing: sim.is_express_dashing(hero.instance_id()),
        ward_charges: if can_see_trinket {
            hero.ward_trinket.charges
        } else {
            0
        },
        ward_recharge: if can_see_trinket {
            hero.ward_trinket.recharge_remaining
        } else {
            0.0
        },
        abilities,
        cast,
    };
    frame.scrub_unseen();
    frame
}

pub(super) fn minion_frames(scope: &ViewerScope<'_>) -> Vec<MinionFrame> {
    scope
        .sim()
        .minions()
        .iter()
        .filter(|unit| scope.can_see_minion(unit))
        .map(|unit| MinionFrame {
            kind: unit.kind,
            id: unit.id(),
            team: unit.team.into(),
            position: unit.position.to_array(),
            facing: unit.facing.to_array(),
            health: unit.health,
            attack_pose: unit.attack_pose(0.0),
            slowed: unit.is_slowed(),
        })
        .collect()
}

pub(super) fn tower_frames(scope: &ViewerScope<'_>) -> Vec<TowerFrame> {
    scope
        .sim()
        .towers()
        .iter()
        .filter(|tower| scope.can_see_entity(NetEntityId::Tower(tower.id)))
        .map(|tower| TowerFrame {
            id: tower.id,
            health: tower.health,
            telegraph: scope
                .can_see_tower_telegraph(tower)
                .then(|| {
                    tower
                        .attack_telegraph()
                        .map(|(target, pose)| (target.to_array(), pose))
                })
                .flatten(),
        })
        .collect()
}

pub(super) fn core_frames(sim: &MatchState) -> [CoreFrame; 2] {
    [(Team::Tide, sim.tide_core), (Team::Gale, sim.gale_core)].map(|(team, health)| CoreFrame {
        team: team.into(),
        health,
        protected: sim.core_is_protected(team),
    })
}

pub(super) fn anchor_frame(sim: &MatchState) -> AnchorFrame {
    sim.anchor.into()
}

pub(super) fn projectile_frames(scope: &ViewerScope<'_>) -> Vec<ProjectileFrame> {
    scope
        .sim()
        .projectile_frames()
        .filter(|frame| scope.can_see_projectile(frame))
        .map(|frame| ProjectileFrame {
            id: frame.id,
            team: frame.team.into(),
            position: frame.position,
            direction: frame.direction,
            kind: frame.kind,
        })
        .collect()
}

pub(super) fn zone_frames(scope: &ViewerScope<'_>) -> Vec<ZoneFrame> {
    scope
        .sim()
        .zones()
        .iter()
        .filter_map(|zone| {
            let Combatant::Hero { id, .. } = zone.owner else {
                return None;
            };
            scope.can_see_zone(zone).then_some(ZoneFrame {
                id: zone.id,
                owner: id.into(),
                center: zone.center.to_array(),
                radius: zone.radius,
                remaining: zone.remaining,
                storm: zone.kind == ZoneKind::Storm,
            })
        })
        .collect()
}

pub(super) fn shockwave_frames(scope: &ViewerScope<'_>) -> Vec<ShockwaveFrame> {
    scope
        .sim()
        .shockwaves()
        .iter()
        .filter_map(|wave| {
            let Combatant::Hero { id, .. } = wave.owner() else {
                return None;
            };
            scope.can_see_shockwave(wave).then_some(ShockwaveFrame {
                id: wave.id,
                owner: id.into(),
                origin: wave.origin.to_array(),
                radius: wave.radius,
                max_radius: wave.max_radius,
            })
        })
        .collect()
}
