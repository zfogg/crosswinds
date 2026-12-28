//! Snapshot frame builders for heroes, minions, towers, cores, arena, anchor, props, and effects.

use crosswinds_protocol::{
    AbilityFrame, AnchorFrame, ArenaFrame, CampBuffFrame, CampTimerFrame, CampaignBargeFrame,
    CastFrame, CoreFrame, HeroFrame, HeroVitals, MinionFrame, NetEntityId, NeutralFrame,
    ProjectileFrame, ShockwaveFrame, TowerFrame, ZoneFrame, sim::ability_slot,
};
use crosswinds_sim::{
    CombatBody, Combatant, CrowdControllable, DeliveryZoneFrame, DynamicPushableFrame, Friend,
    HeroState, MatchOutcome, MatchState, ObjectiveEvent, Player, PushableWall, SkillId, SkillType,
    Slowable, Team, TempestMooring, TempestMooringFrame, WindRibbonFrame, ZoneKind,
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

pub(super) fn wind_lift_cooldowns(sim: &MatchState) -> Vec<f32> {
    sim.wind_lift_cooldowns().to_vec()
}

pub(super) fn dual_bridge_override(sim: &MatchState) -> f32 {
    sim.dual_bridge_override_remaining()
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
    let hidden_in_bush = scope.is_hero_hidden_in_bush(hero);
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
    let stats = hero.effective_stats();
    let cc_mask = hero.cc_mask();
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
        hidden_in_bush,
        vitals: scope.can_scout_hero(hero).then(|| HeroVitals {
            health: hero.health(),
            max_health: stats.max_health,
            mana: hero.current_mana(),
            max_mana: stats.max_mana,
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
        cc_mask,
        speed_multiplier: hero.speed_multiplier(),
        dashing: sim.is_express_dashing(hero.instance_id()),
        camp_buffs: hero
            .active_camp_buffs()
            .map(|(kind, remaining)| CampBuffFrame { kind, remaining })
            .collect(),
        abilities,
        cast,
    };
    frame.scrub_concealed();
    frame
}

pub(super) fn minion_frames(scope: &ViewerScope<'_>) -> Vec<MinionFrame> {
    scope
        .sim()
        .minions()
        .iter()
        .filter(|unit| scope.can_see_entity(NetEntityId::Minion(unit.id())))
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

pub(super) fn neutral_frames(scope: &ViewerScope<'_>) -> Vec<NeutralFrame> {
    scope
        .sim()
        .neutrals()
        .into_iter()
        .filter(|unit| {
            scope.can_see_entity(NetEntityId::Neutral(unit.id()))
                && scope.can_scout_point(unit.position)
        })
        .map(|unit| NeutralFrame {
            id: unit.id(),
            camp: unit.camp,
            kind: unit.kind,
            position: unit.position.to_array(),
            facing: unit.facing.to_array(),
            health: unit.health,
            max_health: unit.max_health,
            attack_pose: unit.attack_pose(0.0),
            leashing: unit.leashing,
            cc_mask: unit.cc_mask(),
            boss_telegraph: unit
                .telegraph
                .map(|t| (t.origin.to_array(), t.radius, t.kind as u8)),
        })
        .collect()
}

pub(super) fn camp_timer_frames(scope: &ViewerScope<'_>) -> Vec<CampTimerFrame> {
    scope
        .sim()
        .camp_timers_for_team(scope.viewer_team())
        .into_iter()
        .map(|view| CampTimerFrame {
            camp: view.camp,
            kind: view.kind,
            position: view.position.to_array(),
            status: view.status,
            buff: view.buff,
        })
        .collect()
}

pub(super) fn campaign_barge_frame(scope: &ViewerScope<'_>) -> Option<CampaignBargeFrame> {
    let barge = scope.sim().campaign_barge()?;
    if !barge.body.is_alive() {
        return None;
    }
    let combatant = barge.body.combatant();
    let crosswinds_sim::Combatant::Barge { id, team } = combatant else {
        return None;
    };
    if !scope.can_see_entity(NetEntityId::Barge(id)) {
        return None;
    }
    let position = barge.body.hurtbox().position;
    let visible = scope
        .viewer_team()
        .is_none_or(|viewer_team| viewer_team == team || scope.can_scout_point(position));
    visible.then(|| CampaignBargeFrame {
        id,
        team: team.into(),
        position: position.to_array(),
        facing: barge.body.facing().to_array(),
        health: barge.body.health(),
        max_health: barge.body.max_health,
    })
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
            telegraph: tower
                .attack_telegraph()
                .map(|(target, pose)| (target.to_array(), pose)),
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
        .filter(|frame| scope.can_see_entity(NetEntityId::Projectile(frame.id)))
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
            scope
                .can_see_entity(NetEntityId::Zone(zone.id))
                .then_some(ZoneFrame {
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
            scope
                .can_see_entity(NetEntityId::Shockwave(wave.id))
                .then_some(ShockwaveFrame {
                    id: wave.id,
                    owner: id.into(),
                    origin: wave.origin.to_array(),
                    radius: wave.radius,
                    max_radius: wave.max_radius,
                })
        })
        .collect()
}
