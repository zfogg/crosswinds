use std::collections::VecDeque;

use bevy::prelude::*;
use crosswinds_protocol::{
    AbilitySlot, Action, Aim, GameplayEvent, HeroFrame, ImpactFeedbackRecipient,
    ImpactMarkRecipient, InputChannel, InputFrame, MatchEvent, MatchId, NetEntityId, PlayerId,
    RoomPhase, Snapshot, Team,
};
use crosswinds_sim::{
    AbilityState, AttackOutcome, CastView, CollisionFootprint, Combatant, Damage, Death, HeroId,
    MATCH_TICK_HZ, MATCH_TICK_SECONDS, MatchCommand, MatchState, PlacementPreview, ProjectileFrame,
    ProjectileImpact, SimEvent, ZoneKind,
    modes::arena::BargeStatus,
    presentation::{
        CampaignBargeView, HeroView, MinionView, NeutralView, ShockwaveView, TowerView, ZoneView,
    },
};
use lightyear::prelude::{Connected, MessageSender};

use crate::{Game, PlayerInput, PreviousPositions, loading::MatchFrames, menu::Screen, positions};

use super::Online;

const DISPLAY_DELAY: f64 = 7.0;
const INPUT_LEAD: u64 = 5;
const INPUT_HISTORY: usize = 96;

fn record_rejected_wall_snapshot() {
    use gotel::opentelemetry::{Context, KeyValue, metrics::Counter, trace::SpanKind};
    use std::{sync::OnceLock, time::SystemTime};
    static REJECTED: OnceLock<Counter<u64>> = OnceLock::new();
    if let Some(meter) = gotel::process::meter("crosswinds") {
        REJECTED
            .get_or_init(|| meter.u64_counter("terrain.snapshot_rejections").build())
            .add(1, &[KeyValue::new("reason", "invalid_snapshot")]);
    }
    let operation = gotel::process::Span::at(
        "terrain.snapshot_rejected",
        SpanKind::Internal,
        &Context::current(),
        SystemTime::now(),
    );
    operation.attribute("reason", "invalid_snapshot");
    let _guard = operation.context().attach();
    warn!(name: "terrain.snapshot_rejected", reason = "invalid_snapshot", "terrain.snapshot_rejected");
    operation.finish("rejected", None);
}

fn record_rejected_ribbon_snapshot() {
    use gotel::opentelemetry::{Context, KeyValue, metrics::Counter, trace::SpanKind};
    use std::{sync::OnceLock, time::SystemTime};
    static REJECTED: OnceLock<Counter<u64>> = OnceLock::new();
    if let Some(meter) = gotel::process::meter("crosswinds") {
        REJECTED
            .get_or_init(|| {
                meter
                    .u64_counter("game.wind_ribbon_snapshot_rejections")
                    .build()
            })
            .add(1, &[KeyValue::new("reason", "invalid_snapshot")]);
    }
    let operation = gotel::process::Span::at(
        "game.wind_ribbon_snapshot_rejected",
        SpanKind::Internal,
        &Context::current(),
        SystemTime::now(),
    );
    operation.attribute("reason", "invalid_snapshot");
    let _guard = operation.context().attach();
    warn!(name: "game.wind_ribbon_snapshot_rejected", reason = "invalid_snapshot", "game.wind_ribbon_snapshot_rejected");
    operation.finish("rejected", None);
}

fn record_rejected_delivery_zone_snapshot() {
    use gotel::opentelemetry::{Context, KeyValue, metrics::Counter, trace::SpanKind};
    use std::{sync::OnceLock, time::SystemTime};
    static REJECTED: OnceLock<Counter<u64>> = OnceLock::new();
    if let Some(meter) = gotel::process::meter("crosswinds") {
        REJECTED
            .get_or_init(|| {
                meter
                    .u64_counter("game.delivery_zone_snapshot_rejections")
                    .build()
            })
            .add(1, &[KeyValue::new("reason", "invalid_snapshot")]);
    }
    let operation = gotel::process::Span::at(
        "game.delivery_zone_snapshot_rejected",
        SpanKind::Internal,
        &Context::current(),
        SystemTime::now(),
    );
    operation.attribute("reason", "invalid_snapshot");
    let _guard = operation.context().attach();
    warn!(name: "game.delivery_zone_snapshot_rejected", reason = "invalid_snapshot", "game.delivery_zone_snapshot_rejected");
    operation.finish("rejected", None);
}

fn record_rejected_tempest_mooring_snapshot() {
    use gotel::opentelemetry::{Context, KeyValue, metrics::Counter, trace::SpanKind};
    use std::{sync::OnceLock, time::SystemTime};
    static REJECTED: OnceLock<Counter<u64>> = OnceLock::new();
    if let Some(meter) = gotel::process::meter("crosswinds") {
        REJECTED
            .get_or_init(|| {
                meter
                    .u64_counter("game.tempest_mooring_snapshot_rejections")
                    .build()
            })
            .add(1, &[KeyValue::new("reason", "invalid_snapshot")]);
    }
    let operation = gotel::process::Span::at(
        "game.tempest_mooring_snapshot_rejected",
        SpanKind::Internal,
        &Context::current(),
        SystemTime::now(),
    );
    operation.attribute("reason", "invalid_snapshot");
    let _guard = operation.context().attach();
    warn!(name: "game.tempest_mooring_snapshot_rejected", reason = "invalid_snapshot", "game.tempest_mooring_snapshot_rejected");
    operation.finish("rejected", None);
}

fn record_rejected_wind_lift_snapshot() {
    use gotel::opentelemetry::{Context, KeyValue, metrics::Counter, trace::SpanKind};
    use std::{sync::OnceLock, time::SystemTime};
    static REJECTED: OnceLock<Counter<u64>> = OnceLock::new();
    if let Some(meter) = gotel::process::meter("crosswinds") {
        REJECTED
            .get_or_init(|| {
                meter
                    .u64_counter("game.wind_lift_snapshot_rejections")
                    .build()
            })
            .add(1, &[KeyValue::new("reason", "invalid_snapshot")]);
    }
    let operation = gotel::process::Span::at(
        "game.wind_lift_snapshot_rejected",
        SpanKind::Internal,
        &Context::current(),
        SystemTime::now(),
    );
    operation.attribute("reason", "invalid_snapshot");
    let _guard = operation.context().attach();
    warn!(name: "game.wind_lift_snapshot_rejected", reason = "invalid_snapshot", "game.wind_lift_snapshot_rejected");
    operation.finish("rejected", None);
}

fn record_rejected_neutral_snapshot() {
    use gotel::opentelemetry::{Context, KeyValue, metrics::Counter, trace::SpanKind};
    use std::{sync::OnceLock, time::SystemTime};
    static REJECTED: OnceLock<Counter<u64>> = OnceLock::new();
    if let Some(meter) = gotel::process::meter("crosswinds") {
        REJECTED
            .get_or_init(|| {
                meter
                    .u64_counter("game.neutral_snapshot_rejections")
                    .build()
            })
            .add(1, &[KeyValue::new("reason", "invalid_snapshot")]);
    }
    let operation = gotel::process::Span::at(
        "game.neutral_snapshot_rejected",
        SpanKind::Internal,
        &Context::current(),
        SystemTime::now(),
    );
    operation.attribute("reason", "invalid_snapshot");
    let _guard = operation.context().attach();
    warn!(name: "game.neutral_snapshot_rejected", reason = "invalid_snapshot", "game.neutral_snapshot_rejected");
    operation.finish("rejected", None);
}

pub(crate) struct Playback {
    player: PlayerId,
    pub id: MatchId,
    snapshots: VecDeque<Snapshot>,
    received: f64,
    input_sequence: u32,
    last_submitted_tick: Option<u64>,
    submitted: VecDeque<InputFrame>,
    queued_actions: VecDeque<(Action, Option<Aim>)>,
    pending_events: VecDeque<MatchEvent>,
    last_event: Option<(u64, u16)>,
    predicted_cast: Option<(u32, AbilitySlot, u64)>,
    presented_tick: f64,
    wall_snapshot_tick: Option<u64>,
}

impl Playback {
    pub(super) fn new(snapshot: Snapshot, player: PlayerId, received: f64) -> Self {
        let id = snapshot.match_id;
        let input_sequence = snapshot.last_input.map_or(0, |seq| seq.wrapping_add(1));
        let last_event = snapshot
            .events
            .last()
            .map(|event| (event.tick, event.ordinal));
        Self {
            player,
            id,
            received,
            input_sequence,
            last_event,
            snapshots: VecDeque::from([snapshot]),
            last_submitted_tick: None,
            submitted: VecDeque::new(),
            queued_actions: VecDeque::new(),
            pending_events: VecDeque::new(),
            predicted_cast: None,
            presented_tick: 0.0,
            wall_snapshot_tick: None,
        }
    }

    pub(super) fn local_pick(&self) -> Option<HeroId> {
        self.snapshots
            .back()?
            .heroes
            .iter()
            .find(|hero| hero.player == self.player)
            .map(|hero| hero.pick.into())
    }

    pub(crate) fn latest_hero(&self, player: PlayerId) -> Option<&HeroFrame> {
        self.snapshots
            .back()?
            .heroes
            .iter()
            .find(|hero| hero.player == player)
    }

    pub(super) fn has_finished(&self, winner: Team) -> bool {
        self.snapshots.back().is_some_and(|snapshot| {
            if let Some(arena) = snapshot.arena {
                return arena.winner == Some(winner);
            }
            snapshot
                .cores
                .iter()
                .any(|core| core.team != winner && core.health <= 0.0)
        })
    }

    pub(super) fn last_received(&self) -> f64 {
        self.received
    }

    pub(super) fn push(&mut self, snapshot: Snapshot, received: f64) -> bool {
        let newest = self.snapshots.back().expect("baseline");
        if snapshot.match_id != self.id || snapshot.tick <= newest.tick {
            return false;
        }
        let rate_changed = snapshot.simulation_rate != newest.simulation_rate;
        let control_changed =
            (snapshot.scripted_seats ^ newest.scripted_seats) & (1 << self.player.0) != 0;
        if rate_changed || control_changed {
            self.last_submitted_tick = None;
            self.submitted.clear();
            self.predicted_cast = None;
        }
        if let Some(last) = snapshot.last_input {
            self.submitted
                .retain(|frame| matches!(frame.sequence.wrapping_sub(last), 1..=0x7fff_ffff));
        }
        self.submitted.retain(|frame| {
            snapshot.tick.saturating_sub(frame.tick)
                <= (12.0 * snapshot.simulation_rate.max(1.0)) as u64
        });
        for event in &snapshot.events {
            let id = (event.tick, event.ordinal);
            if self.last_event.is_none_or(|last| id > last) {
                self.last_event = Some(id);
                self.pending_events.push_back(event.clone());
                match event.effect {
                    GameplayEvent::CastRequest {
                        sequence,
                        accepted: false,
                        ..
                    }
                    | GameplayEvent::CastEnded { sequence, .. }
                        if self
                            .predicted_cast
                            .is_some_and(|(started, _, _)| started == sequence) =>
                    {
                        self.predicted_cast = None;
                    }
                    _ => {}
                }
            }
        }
        self.received = received;
        self.snapshots.push_back(snapshot);
        while self.snapshots.len() > 12 {
            self.snapshots.pop_front();
        }
        true
    }

    fn estimated_server_tick(&self, now: f64) -> f64 {
        let latest = self.snapshots.back().expect("baseline");
        latest.tick as f64
            + (now - self.received).max(0.0)
                * f64::from(MATCH_TICK_HZ)
                * f64::from(latest.simulation_rate)
    }

    fn make_input(
        &mut self,
        game: &MatchState,
        input: &mut PlayerInput,
        active: bool,
        now: f64,
        concurrent: bool,
    ) -> Option<InputFrame> {
        let newest = self.snapshots.back().expect("baseline");
        let scripted = newest.scripted_seats & (1 << self.player.0) != 0;
        if scripted && !concurrent {
            input.pending.clear();
            self.queued_actions.clear();
            return None;
        }
        let lead = (INPUT_LEAD as f32 * newest.simulation_rate.max(1.0)).ceil() as u64;
        let tick = self.estimated_server_tick(now) as u64 + lead;
        let forward = if active && input.facing.length_squared() > 0.99 {
            input.facing
        } else {
            Vec3::from_array(game.hero.facing.to_array())
        }
        .normalize_or_zero();
        let movement = if active && !scripted {
            input.movement.clamp_length_max(1.0)
        } else {
            Vec3::ZERO
        };
        let mut aim = Aim::Direction(forward.to_array());
        let mut attack_held = false;
        if !active {
            input.pending.clear();
            self.queued_actions.clear();
        }
        if self
            .last_submitted_tick
            .is_some_and(|submitted| tick <= submitted)
        {
            return None;
        }
        for command in input.pending.drain(..) {
            match command {
                MatchCommand::AimAt { point } => aim = Aim::GroundPoint(point),
                MatchCommand::Aim { direction } => aim = Aim::Direction(direction),
                MatchCommand::BasicAttack => attack_held = true,
                MatchCommand::Cast { ability } => {
                    if let Some(slot) = crosswinds_protocol::sim::ability_slot(&game.hero, ability)
                    {
                        self.queued_actions
                            .push_back((Action::Cast(slot), Some(aim)));
                    }
                }
                MatchCommand::RankUp { ability } => {
                    if let Some(slot) = crosswinds_protocol::sim::ability_slot(&game.hero, ability)
                    {
                        self.queued_actions.push_back((Action::RankUp(slot), None));
                    }
                }
                _ => {}
            }
        }
        let queued = self.queued_actions.pop_front();
        let frame = InputFrame {
            match_id: self.id,
            sequence: self.input_sequence,
            tick,
            movement: [movement.x, movement.z],
            facing: [forward.x, forward.z],
            aim: queued.and_then(|(_, cast_aim)| cast_aim).unwrap_or(aim),
            attack_held,
            action: queued.map(|(action, _)| action),
        };
        self.input_sequence = self.input_sequence.wrapping_add(1);
        self.last_submitted_tick = Some(tick);
        if let Some(Action::Cast(slot)) = frame.action
            && let Some(hero) = newest.heroes.iter().find(|hero| hero.player == self.player)
            && hero.alive
            && !hero.cc_mask.blocks_casts()
            && hero.cast.is_none()
            && hero.abilities[slot.index()].rank > 0
            && hero.abilities[slot.index()].cooldown <= 0.0
            && hero.vitals.is_some_and(|vitals| {
                vitals.mana >= game.hero.definition.abilities[slot.index()].mana
            })
        {
            self.predicted_cast = Some((frame.sequence, slot, tick));
        }
        self.submitted.push_back(frame);
        while self.submitted.len() > INPUT_HISTORY {
            self.submitted.pop_front();
        }
        Some(frame)
    }

    pub(super) fn present(&mut self, game: &mut MatchState, now: f64) {
        let newest = self.snapshots.back().expect("baseline");
        if self.wall_snapshot_tick != Some(newest.tick) {
            self.wall_snapshot_tick = Some(newest.tick);
            if !game.set_replica_pushable_snapshot(
                &newest.dynamic_pushables,
                &newest.pushable_walls,
                &newest.pushable_latched,
                &newest.pushable_cooldowns,
            ) {
                record_rejected_wall_snapshot();
            }
            if !game.set_replica_wind_ribbons(&newest.wind_ribbons) {
                record_rejected_ribbon_snapshot();
            }
            if !game.set_replica_delivery_zones(&newest.delivery_zones) {
                record_rejected_delivery_zone_snapshot();
            }
            if !game.set_replica_tempest_moorings(&newest.tempest_moorings) {
                record_rejected_tempest_mooring_snapshot();
            }
            if !newest.wind_lift_cooldowns.is_empty()
                && !game.set_replica_wind_lift_cooldowns(&newest.wind_lift_cooldowns)
            {
                record_rejected_wind_lift_snapshot();
            }
            game.set_replica_dual_bridge_override(newest.dual_bridge_override);
        }
        if !newest.objectives.is_empty() && game.objective_events() != newest.objectives {
            game.set_replica_objectives(&newest.objectives);
        }
        let target = (self.estimated_server_tick(now)
            - DISPLAY_DELAY * f64::from(newest.simulation_rate.max(1.0)))
        .max(self.presented_tick)
        .clamp(
            self.snapshots.front().expect("baseline").tick as f64,
            newest.tick as f64,
        );
        self.presented_tick = target;
        let before = self
            .snapshots
            .iter()
            .rfind(|frame| frame.tick as f64 <= target)
            .unwrap_or(newest);
        let after = self
            .snapshots
            .iter()
            .find(|frame| frame.tick as f64 >= target)
            .unwrap_or(newest);
        let blend = if after.tick == before.tick {
            0.0
        } else {
            ((target - before.tick as f64) / (after.tick - before.tick) as f64) as f32
        };
        let display_time = before.time + (after.time - before.time) * blend;
        if let Some(arena) = newest.arena {
            game.set_replica_cover(arena.cover_seed, display_time);
        }
        let Some(local) = newest.heroes.iter().find(|hero| hero.player == self.player) else {
            return;
        };
        let mut hero = hero_view(local);
        // The local player uses the newest snapshot for responsiveness. Project its
        // presentation pose a short distance between snapshots without predicting hits.
        if let Some(previous) = self.snapshots.iter().rev().nth(1)
            && previous.simulation_rate == newest.simulation_rate
            && let Some(older) = previous
                .heroes
                .iter()
                .find(|hero| hero.player == self.player)
            && older.alive
            && local.alive
        {
            let spacing = (newest.tick - previous.tick) as f64;
            let ahead = (self.estimated_server_tick(now) - newest.tick as f64).clamp(0.0, 3.0);
            let fraction = (ahead / spacing) as f32;
            if local.dashing && older.dashing {
                hero.position += (Vec3::from_array(local.position)
                    - Vec3::from_array(older.position))
                    * fraction;
            }
            hero.attack_pose = (local.attack_pose
                + (local.attack_pose - older.attack_pose) * fraction)
                .clamp(0.0, 1.0);
            if let (Some(cast), Some(old_cast)) = (&mut hero.cast, hero_view(older).cast)
                && cast.ability == old_cast.ability
                && cast.windup == old_cast.windup
            {
                cast.pose = (cast.pose + (cast.pose - old_cast.pose) * fraction).clamp(0.0, 1.0);
            }
        }
        if hero.health > 0.0 && !local.dashing && !local.cc_mask.blocks_movement() {
            let map = game.terrain();
            let blockers = newest
                .heroes
                .iter()
                .filter(|frame| frame.player != self.player && frame.alive && !frame.hidden_in_bush)
                .map(|frame| {
                    CollisionFootprint::hero(
                        frame.pick.into(),
                        frame.position.into(),
                        frame.facing.into(),
                    )
                })
                .chain(
                    newest
                        .minions
                        .iter()
                        .filter(|frame| frame.health > 0.0)
                        .map(|frame| CollisionFootprint::minion(frame.position.into())),
                )
                .chain(
                    newest
                        .towers
                        .iter()
                        .filter(|frame| frame.health > 0.0)
                        .filter_map(|frame| {
                            let tower = game.towers().iter().find(|tower| tower.id == frame.id)?;
                            Some(CollisionFootprint::tower(tower.position))
                        }),
                );
            let current_bridge =
                matches!(newest.anchor, crosswinds_protocol::AnchorFrame::Open { .. })
                    || newest.dual_bridge_override > 0.0;
            let current_secondary_bridge = newest.dual_bridge_override > 0.0;
            let stride = newest.simulation_rate.max(1.0).ceil() as u64;
            let mut frames = self.submitted.iter().peekable();
            while let Some(frame) = frames.next() {
                let (start, end) = if stride == 1 {
                    (frame.tick, frame.tick + 1)
                } else {
                    let end = frames.peek().map_or(frame.tick + stride, |next| next.tick);
                    (frame.tick.max(newest.tick + 1), end)
                };
                for tick in start..end.min(frame.tick + 9 * stride) {
                    let (bridge, secondary_bridge) = if tick < newest.bridge_effective_tick {
                        self.snapshots
                            .iter()
                            .rfind(|snapshot| snapshot.tick <= tick)
                            .map_or((!current_bridge, !current_secondary_bridge), |snapshot| {
                                (
                                    matches!(
                                        snapshot.anchor,
                                        crosswinds_protocol::AnchorFrame::Open { .. }
                                    ) || snapshot.dual_bridge_override > 0.0,
                                    snapshot.dual_bridge_override > 0.0,
                                )
                            })
                    } else {
                        (current_bridge, current_secondary_bridge)
                    };
                    hero.position = map.predict_hero_movement_with_bodies_and_bridges(
                        CollisionFootprint::hero(hero.kit, hero.position, hero.facing),
                        [frame.movement[0], 0.0, frame.movement[1]].into(),
                        MATCH_TICK_SECONDS,
                        local.speed_multiplier,
                        bridge,
                        secondary_bridge,
                        blockers.clone(),
                    );
                }
            }
        }
        if hero.cast.is_none()
            && let Some((_, slot, started)) = self.predicted_cast
            && (self.estimated_server_tick(now) - started as f64) < 27.0
        {
            hero.cast = cast_preview(game, slot);
        }
        game.time = display_time;
        let remotes = before
            .heroes
            .iter()
            .filter(|hero| hero.player != self.player)
            .map(|frame| {
                let mut view = hero_view(frame);
                if let Some(next) = after.heroes.iter().find(|hero| hero.player == frame.player)
                    && frame.alive
                    && next.alive
                    && !frame.hidden_in_bush
                    && !next.hidden_in_bush
                    && (Vec3::from_array(frame.position) - Vec3::from_array(next.position))
                        .length_squared()
                        < 9.0
                {
                    view.position = sim_vec(
                        Vec3::from_array(frame.position)
                            .lerp(Vec3::from_array(next.position), blend),
                    );
                    view.facing = sim_vec(
                        Vec3::from_array(frame.facing)
                            .lerp(Vec3::from_array(next.facing), blend)
                            .normalize_or(Vec3::NEG_Z),
                    );
                    view.attack_pose += (next.attack_pose - view.attack_pose) * blend;
                    if let (Some(cast), Some(next_cast)) = (&mut view.cast, hero_view(next).cast)
                        && cast.ability == next_cast.ability
                        && cast.windup == next_cast.windup
                    {
                        cast.pose += (next_cast.pose - cast.pose) * blend;
                        cast.direction = cast
                            .direction
                            .lerp(next_cast.direction, blend)
                            .normalize_or(cast.direction);
                        if let (Some(ground), Some(next_ground)) =
                            (&mut cast.ground, next_cast.ground)
                        {
                            ground.center = ground.center.lerp(next_ground.center, blend);
                            ground.radius += (next_ground.radius - ground.radius) * blend;
                        }
                    }
                }
                view
            });
        game.replace_hero_views(hero, remotes);
        let minions = before
            .minions
            .iter()
            .map(|unit| {
                let previous = game
                    .minion(unit.id)
                    .map_or(sim_vec(Vec3::from_array(unit.position)), |previous| {
                        previous.position
                    });
                let next = after
                    .minions
                    .iter()
                    .find(|next| next.id == unit.id)
                    .unwrap_or(unit);
                MinionView {
                    kind: unit.kind,
                    id: unit.id,
                    team: unit.team.into(),
                    previous,
                    position: sim_vec(
                        Vec3::from_array(unit.position)
                            .lerp(Vec3::from_array(next.position), blend),
                    ),
                    facing: sim_vec(
                        Vec3::from_array(unit.facing)
                            .lerp(Vec3::from_array(next.facing), blend)
                            .normalize_or(Vec3::NEG_Z),
                    ),
                    health: unit.health,
                    pose: unit.attack_pose + (next.attack_pose - unit.attack_pose) * blend,
                    slowed: unit.slowed,
                }
            })
            .collect::<Vec<_>>();
        game.replace_field_views(
            newest.anchor.into(),
            newest.cores.map(|core| (core.health, core.protected)),
            minions,
            before.towers.iter().map(|frame| TowerView {
                id: frame.id,
                health: frame.health,
                telegraph: frame.telegraph.map(|(point, pose)| (point.into(), pose)),
            }),
            before.projectiles.iter().map(|frame| {
                let next = after
                    .projectiles
                    .iter()
                    .find(|next| frame.id == next.id)
                    .unwrap_or(frame);
                ProjectileFrame {
                    id: frame.id,
                    team: frame.team.into(),
                    previous: frame.position,
                    position: Vec3::from_array(frame.position)
                        .lerp(Vec3::from_array(next.position), blend)
                        .to_array(),
                    direction: frame.direction,
                    kind: frame.kind,
                }
            }),
            before.zones.iter().filter_map(|zone| {
                let owner = before
                    .heroes
                    .iter()
                    .find(|hero| hero.player == zone.owner)?;
                Some(ZoneView {
                    id: zone.id,
                    owner: Combatant::Hero {
                        id: owner.player.into(),
                        team: owner.team.into(),
                        hero: owner.pick.into(),
                    },
                    center: zone.center.into(),
                    radius: zone.radius,
                    remaining: zone.remaining,
                    kind: if zone.storm {
                        ZoneKind::Storm
                    } else {
                        ZoneKind::GroundSlow
                    },
                })
            }),
        );
        game.replace_shockwave_views(before.shockwaves.iter().filter_map(|wave| {
            let owner = before
                .heroes
                .iter()
                .find(|hero| hero.player == wave.owner)?;
            let next = after
                .shockwaves
                .iter()
                .find(|next| next.id == wave.id)
                .unwrap_or(wave);
            Some(ShockwaveView {
                id: wave.id,
                owner: Combatant::Hero {
                    id: owner.player.into(),
                    team: owner.team.into(),
                    hero: owner.pick.into(),
                },
                origin: wave.origin.into(),
                radius: wave.radius + (next.radius - wave.radius) * blend,
                max_radius: wave.max_radius,
            })
        }));
        let valid_neutral = |unit: &crosswinds_protocol::NeutralFrame| {
            unit.position.iter().all(|v| v.is_finite())
                && unit.facing.iter().all(|v| v.is_finite())
                && unit.health.is_finite()
                && unit.max_health.is_finite()
                && unit.max_health > 0.0
                && unit.attack_pose.is_finite()
                && unit.boss_telegraph.is_none_or(|(origin, radius, _)| {
                    origin.iter().all(|v| v.is_finite()) && radius.is_finite() && radius >= 0.0
                })
        };
        let valid_barge = |barge: &crosswinds_protocol::CampaignBargeFrame| {
            barge.position.iter().all(|v| v.is_finite())
                && barge.facing.iter().all(|v| v.is_finite())
                && barge.health.is_finite()
                && barge.health >= 0.0
                && barge.max_health.is_finite()
                && barge.max_health > 0.0
        };
        let neutrals_valid = before.neutrals.iter().all(valid_neutral)
            && after.neutrals.iter().all(valid_neutral)
            && newest.camp_timers.iter().all(|timer| {
                timer.position.iter().all(|v| v.is_finite())
                    && match timer.status {
                        crosswinds_sim::CampTimerStatus::Alive => true,
                        crosswinds_sim::CampTimerStatus::Waiting { remaining }
                        | crosswinds_sim::CampTimerStatus::Respawning { remaining } => {
                            remaining.is_finite() && remaining >= 0.0
                        }
                    }
            })
            && before.campaign_barge.as_ref().is_none_or(valid_barge)
            && after.campaign_barge.as_ref().is_none_or(valid_barge)
            && newest.campaign_barge.as_ref().is_none_or(valid_barge);
        if neutrals_valid {
            let neutrals = before.neutrals.iter().map(|unit| {
                let next = after
                    .neutrals
                    .iter()
                    .find(|next| next.id == unit.id)
                    .unwrap_or(unit);
                let position =
                    Vec3::from_array(unit.position).lerp(Vec3::from_array(next.position), blend);
                NeutralView {
                    id: unit.id,
                    camp: unit.camp,
                    kind: unit.kind,
                    previous: sim_vec(Vec3::from_array(unit.position)),
                    position: sim_vec(position),
                    facing: sim_vec(
                        Vec3::from_array(unit.facing)
                            .lerp(Vec3::from_array(next.facing), blend)
                            .normalize_or(Vec3::NEG_Z),
                    ),
                    health: unit.health,
                    max_health: unit.max_health,
                    attack_pose: unit.attack_pose + (next.attack_pose - unit.attack_pose) * blend,
                    leashing: unit.leashing,
                    cc_mask: unit.cc_mask,
                    boss_telegraph: unit
                        .boss_telegraph
                        .map(|(origin, radius, kind)| (origin.into(), radius, kind)),
                }
            });
            let timers = newest
                .camp_timers
                .iter()
                .map(|timer| crosswinds_sim::CampTimerView {
                    camp: timer.camp,
                    kind: timer.kind,
                    position: timer.position.into(),
                    status: timer.status,
                    buff: timer.buff,
                });
            game.replace_neutral_views(neutrals, timers);
            let barge_view = newest.campaign_barge.map(|barge| {
                let (position, facing) = match (before.campaign_barge, after.campaign_barge) {
                    (Some(from), Some(to)) if from.id == barge.id && to.id == barge.id => (
                        Vec3::from_array(from.position).lerp(Vec3::from_array(to.position), blend),
                        Vec3::from_array(from.facing)
                            .lerp(Vec3::from_array(to.facing), blend)
                            .normalize_or(Vec3::NEG_Z),
                    ),
                    _ => (
                        Vec3::from_array(barge.position),
                        Vec3::from_array(barge.facing).normalize_or(Vec3::NEG_Z),
                    ),
                };
                CampaignBargeView {
                    id: barge.id,
                    team: barge.team.into(),
                    position: sim_vec(position),
                    facing: sim_vec(facing),
                    health: barge.health,
                    max_health: barge.max_health,
                }
            });
            game.set_replica_campaign_barge(barge_view);
        } else {
            record_rejected_neutral_snapshot();
        }
        game.set_replica_arena(newest.arena.map(|arena| {
            let barge = arena.barge.map(|mut status| {
                if let BargeStatus::UnderTow { id, position, .. } = &mut status
                    && let Some(BargeStatus::UnderTow {
                        id: from_id,
                        position: from,
                        ..
                    }) = before.arena.and_then(|frame| frame.barge)
                    && let Some(BargeStatus::UnderTow {
                        id: to_id,
                        position: to,
                        ..
                    }) = after.arena.and_then(|frame| frame.barge)
                    && *id == from_id
                    && *id == to_id
                {
                    *position = Vec3::from_array(from)
                        .lerp(Vec3::from_array(to), blend)
                        .to_array();
                }
                status
            });
            (arena.tickets, barge)
        }));
        game.events.clear();
        while self
            .pending_events
            .front()
            .is_some_and(|event| event.tick as f64 <= target)
        {
            let event = self.pending_events.pop_front().expect("front event");
            if let Some(event) = convert_event(&event.effect, before) {
                game.events.push(event);
            }
        }
    }
}

fn hero_view(frame: &HeroFrame) -> HeroView {
    let kit: HeroId = frame.pick.into();
    let cast = frame.cast.and_then(|cast| {
        let hero = crosswinds_sim::HeroDefinition::roster()
            .iter()
            .find(|hero| hero.id == kit)?;
        Some(CastView {
            ability: hero.abilities.get(cast.slot.index())?.id,
            direction: cast.direction.into(),
            pose: cast.pose,
            windup: cast.windup,
            ground: cast.ground.map(|(center, radius)| PlacementPreview {
                center: center.into(),
                radius,
                ready: true,
            }),
        })
    });
    let health = frame
        .vitals
        .map_or(if frame.alive { 1.0 } else { 0.0 }, |vitals| vitals.health);
    HeroView {
        id: frame.player.into(),
        kit,
        team: frame.team.into(),
        position: frame.position.into(),
        facing: frame.facing.into(),
        health,
        max_health: frame.vitals.map_or(0.0, |vitals| vitals.max_health),
        mana: frame.vitals.map_or(0.0, |vitals| vitals.mana),
        max_mana: frame.vitals.map_or(0.0, |vitals| vitals.max_mana),
        shield: frame.vitals.map_or(0.0, |vitals| vitals.shield),
        slowed: frame.slowed,
        cc_mask: frame.cc_mask,
        level: frame.level,
        xp: frame.xp,
        skill_points: frame.skill_points,
        respawn_seconds: frame.respawn_seconds,
        attack_cooldown: frame.attack_cooldown,
        attack_pose: frame.attack_pose,
        attack_serial: frame.attack_serial,
        priority_parcel_ready: frame.priority_parcel_ready,
        revealed_to_viewer: frame.revealed_to_viewer,
        hidden_in_bush: frame.hidden_in_bush,
        dashing: frame.dashing,
        camp_buffs: frame
            .camp_buffs
            .iter()
            .filter(|buff| buff.remaining.is_finite() && buff.remaining > 0.0)
            .map(|buff| (buff.kind, buff.remaining))
            .collect(),
        abilities: frame.abilities.map(|a| AbilityState {
            rank: usize::from(a.rank),
            cooldown: a.cooldown,
        }),
        cast,
    }
}

fn cast_preview(game: &MatchState, slot: AbilitySlot) -> Option<CastView> {
    Some(CastView {
        ability: game.hero.definition.abilities.get(slot.index())?.id,
        direction: game.hero.facing,
        pose: 0.18,
        windup: true,
        ground: None,
    })
}

// Bevy and the simulation use different minor releases of glam.
fn sim_vec(vector: Vec3) -> crosswinds_sim::presentation::Position {
    vector.to_array().into()
}

fn convert_event(event: &GameplayEvent, frame: &Snapshot) -> Option<SimEvent> {
    let actor = |id, team: Option<Team>| match id {
        NetEntityId::Hero(player) => {
            let hero = frame.heroes.iter().find(|hero| hero.player == player)?;
            Some(Combatant::Hero {
                team: team?.into(),
                id: player.into(),
                hero: hero.pick.into(),
            })
        }
        NetEntityId::Minion(id) => Some(Combatant::Minion {
            team: team?.into(),
            id,
        }),
        NetEntityId::Neutral(id) => {
            let (camp, kind) = frame.neutrals.iter().find(|unit| unit.id == id).map_or(
                (
                    crosswinds_sim::CampId(0),
                    crosswinds_sim::NeutralKind::GaleWisp,
                ),
                |u| (u.camp, u.kind),
            );
            Some(Combatant::Neutral { id, camp, kind })
        }
        NetEntityId::Tower(id) => Some(Combatant::Tower {
            team: team?.into(),
            id,
        }),
        NetEntityId::Barge(id) => Some(Combatant::Barge {
            team: team?.into(),
            id,
        }),
        _ => None,
    };
    match *event {
        GameplayEvent::ImpactMark {
            source,
            source_team,
            target,
            point,
            normal,
            tick_fraction,
        } => Some(SimEvent::ImpactMark {
            source: actor(source, source_team)?,
            target: match target {
                ImpactMarkRecipient::Body { id, team } => {
                    crosswinds_sim::ImpactMarkTarget::Body(actor(id, team)?)
                }
                ImpactMarkRecipient::Movable(id) => crosswinds_sim::ImpactMarkTarget::Movable(id),
                ImpactMarkRecipient::StaticTerrain(id) => {
                    crosswinds_sim::ImpactMarkTarget::Terrain(
                        crosswinds_sim::TerrainSurface::Static(id),
                    )
                }
                ImpactMarkRecipient::ArenaCover(id) => crosswinds_sim::ImpactMarkTarget::Terrain(
                    crosswinds_sim::TerrainSurface::ArenaCover(id),
                ),
                ImpactMarkRecipient::Core(team) => {
                    crosswinds_sim::ImpactMarkTarget::Core(team.into())
                }
                ImpactMarkRecipient::Banner(id) => crosswinds_sim::ImpactMarkTarget::Banner(id),
            },
            point: point.into(),
            normal: normal.into(),
            tick_fraction,
        }),
        GameplayEvent::ImpactFeedback {
            target,
            friendly,
            tick_fraction,
        } => Some(SimEvent::ImpactFeedback {
            target: match target {
                ImpactFeedbackRecipient::Body { id, team } => {
                    crosswinds_sim::ImpactFeedbackTarget::Body(actor(id, team)?)
                }
                ImpactFeedbackRecipient::Movable(id) => {
                    crosswinds_sim::ImpactFeedbackTarget::Movable(id)
                }
            },
            friendly,
            tick_fraction,
        }),
        GameplayEvent::PriorityParcelReady { player, position } => Some(SimEvent::PriorityParcel {
            owner: player.into(),
            position: position.into(),
            transition: crosswinds_sim::DeliveryTransition::Ready,
        }),
        GameplayEvent::PassiveTriggered {
            player,
            kind,
            position,
        } => Some(SimEvent::PassiveTriggered {
            owner: player.into(),
            kind,
            position: position.into(),
        }),
        GameplayEvent::Attack {
            source,
            team,
            position,
        } => Some(SimEvent::AttackStarted {
            source: actor(source, team)?,
            position: position.into(),
        }),
        GameplayEvent::Death {
            source,
            victim,
            teams,
            position,
        } => Some(SimEvent::Death(Death {
            killer: actor(source, teams[0])?,
            victim: actor(victim, teams[1])?,
            position: position.into(),
        })),
        GameplayEvent::Damage {
            source,
            target,
            teams,
            position,
            amount,
            tick_fraction,
        } => Some(SimEvent::Damage(Damage {
            ability: None,
            source: actor(source, teams[0])?,
            target: actor(target, teams[1])?,
            position: position.into(),
            amount,
            tick_fraction,
        })),
        GameplayEvent::Impact {
            source,
            from,
            position,
            direction,
            team,
            kind,
            hit,
            blocked,
            stopped,
            tick_fraction,
        } => {
            let outcome = if hit {
                AttackOutcome::Hit
            } else if blocked {
                AttackOutcome::Blocked
            } else {
                AttackOutcome::Missed
            };
            Some(SimEvent::ProjectileImpact(ProjectileImpact {
                source: actor(source, Some(team))?,
                from: from.into(),
                center: position.into(),
                direction: direction.into(),
                team: team.into(),
                tick_fraction,
                stopped,
                outcome,
                kind,
                target: None,
            }))
        }
        GameplayEvent::CrowdControlApplied {
            source,
            target,
            teams,
            kind,
            duration,
        } => Some(SimEvent::CrowdControlApplied {
            source: actor(source, teams[0])?,
            target: actor(target, teams[1])?,
            kind,
            duration,
        }),
        GameplayEvent::AbilityStarted { player, slot }
        | GameplayEvent::AbilityReleased { player, slot } => {
            let hero = frame.heroes.iter().find(|hero| hero.player == player)?;
            let pick: crosswinds_sim::HeroId = hero.pick.into();
            let definition = crosswinds_sim::HeroDefinition::roster()
                .iter()
                .find(|definition| definition.id == pick)?;
            let ability = definition.abilities.get(slot.index())?.id;
            Some(if matches!(event, GameplayEvent::AbilityStarted { .. }) {
                SimEvent::CastStarted {
                    caster: player.into(),
                    ability,
                }
            } else {
                SimEvent::CastEnded {
                    caster: player.into(),
                    ability,
                    released: true,
                }
            })
        }
        GameplayEvent::Bridge { open: true } => Some(SimEvent::AnchorOpened),
        GameplayEvent::Bridge { open: false } => Some(SimEvent::AnchorClosed),
        GameplayEvent::DualBridgeOverride { active } => Some(SimEvent::DualBridgeOverride {
            active,
            duration_s: 0.0,
        }),
        GameplayEvent::WindLiftUsed {
            vent_id,
            player,
            origin,
            elevation_delta,
        } => Some(SimEvent::WindLiftUsed {
            vent_id,
            rider: player.map(Into::into),
            origin: origin.into(),
            elevation_delta,
        }),
        GameplayEvent::MinionStrike {
            id,
            position,
            landed,
            tick_fraction,
        } => Some(SimEvent::MinionStrike {
            id,
            position: position.into(),
            landed,
            tick_fraction,
        }),
        GameplayEvent::CampCleared {
            camp,
            kind,
            killer_team,
            stolen,
            position,
        } => Some(SimEvent::CampCleared {
            camp,
            kind,
            killer_team: killer_team.into(),
            killer_hero: crosswinds_sim::HeroInstanceId(0),
            stolen,
            respawn_at: 0.0,
            position: position.into(),
        }),
        GameplayEvent::CampBuffGranted {
            player,
            kind,
            duration_s,
            transferred,
        } => {
            let team = frame
                .heroes
                .iter()
                .find(|hero| hero.player == player)
                .map_or(crosswinds_sim::Team::Tide, |hero| hero.team.into());
            Some(SimEvent::CampBuffGranted {
                hero: player.into(),
                team,
                kind,
                duration_s,
                transferred,
            })
        }
        _ => None,
    }
}

pub(super) fn advance(
    mut online: ResMut<Online>,
    (mut game, mut input, mut previous): (
        ResMut<Game>,
        ResMut<PlayerInput>,
        ResMut<PreviousPositions>,
    ),
    screen: Res<State<Screen>>,
    time: Res<Time<Real>>,
    frames: Option<Res<MatchFrames>>,
    mut links: Query<&mut MessageSender<InputFrame>, With<Connected>>,
    mut history: Option<ResMut<crate::action_recording::History>>,
) {
    if !matches!(
        online.roster.as_ref().map(|room| room.phase),
        Some(RoomPhase::Playing { .. })
    ) || !screen.get().match_is_live()
        || !crate::loading::match_frame_ready(frames)
    {
        return;
    }
    let Some(link) = online.link else { return };
    let Ok(mut sender) = links.get_mut(link) else {
        return;
    };
    let concurrent = online.console_script.is_some();
    let Some(round) = &mut online.round else {
        return;
    };
    let now = time.elapsed_secs_f64();
    let active = *screen.get() == Screen::Playing;
    let frame = round.make_input(&game.0, &mut input, active, now, concurrent);
    if let Some(history) = &mut history
        && let Some(snapshot) = round.snapshots.back()
    {
        history.observe_online(
            snapshot,
            round.player,
            frame.as_ref().map(|frame| frame.tick),
        );
    }
    if let Some(frame) = frame {
        let redundancy = round.submitted.iter().rev().skip(1).take(2);
        for input in redundancy {
            sender.send::<InputChannel>(*input);
        }
        sender.send::<InputChannel>(frame);
    }
    *previous = positions(&game.0);
    round.present(&mut game.0, now);
    if previous
        .hero
        .distance_squared(Vec3::from_array(game.0.hero.position.to_array()))
        > 9.0
    {
        previous.hero = Vec3::from_array(game.0.hero.position.to_array());
    }
    let enemy_pos = Vec3::from_array(game.0.enemy.position.to_array());
    if crosswinds_sim::Player::previous_position(&game.0.enemy) == game.0.enemy.position
        || previous.enemy.distance_squared(enemy_pos) > 9.0
    {
        previous.enemy = enemy_pos;
    }
}

#[cfg(test)]
pub(in crate::net) mod tests {
    use crosswinds_protocol::{
        AbilityFrame, AnchorFrame, CoreFrame, HeroPick, HeroVitals, MinionFrame,
    };
    use crosswinds_sim::Terrain;

    use super::*;

    #[test]
    fn movable_cover_follows_the_latest_authoritative_snapshot() {
        let mut game = MatchState::new(HeroId::Sable);
        let centers: Vec<_> = game
            .pushable_walls()
            .iter()
            .map(|wall| wall.bounds().center)
            .collect();
        let count = centers.len();
        let mut baseline = world(120);
        baseline.pushable_walls = centers.clone();
        baseline.pushable_latched = vec![false; count];
        baseline.pushable_cooldowns = vec![false; count];
        let mut playback = Playback::new(baseline, PlayerId(0), 0.0);
        let mut update = world(121);
        let mut moved_walls = centers.clone();
        moved_walls[0][0] -= 1.0;
        let moved = moved_walls[0];
        update.pushable_walls = moved_walls;
        update.pushable_latched = vec![false; count];
        update.pushable_latched[0] = true;
        update.pushable_cooldowns = vec![false; count];
        assert!(playback.push(update, 0.0));
        playback.present(&mut game, 0.0);
        assert_eq!(game.pushable_walls()[0].bounds().center, moved);
        assert!(game.pushable_walls()[0].is_latched());
        let mut cooling = world(122);
        cooling.pushable_walls = centers;
        cooling.pushable_latched = vec![false; count];
        cooling.pushable_cooldowns = vec![false; count];
        cooling.pushable_cooldowns[0] = true;
        assert!(playback.push(cooling, 0.0));
        playback.present(&mut game, 0.0);
        assert!(game.pushable_walls()[0].is_cooling_down());
        assert!(!game.pushable_walls()[0].is_latched());
    }

    #[test]
    fn dynamic_cover_appears_and_disappears_from_authoritative_snapshots() {
        let _telemetry = std::env::var_os("CROSSWINDS_TEST_TELEMETRY").map(|_| {
            let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-client");
            crate::logging::init();
            telemetry
        });
        let mut authority = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        let mut replica = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        let mut baseline = world(120);
        baseline.pushable_walls = authority
            .pushable_walls()
            .iter()
            .map(|wall| wall.bounds().center)
            .collect();
        baseline.pushable_latched = vec![false; baseline.pushable_walls.len()];
        baseline.pushable_cooldowns = vec![false; baseline.pushable_walls.len()];
        let mut playback = Playback::new(baseline.clone(), PlayerId(0), 0.0);
        let index = authority
            .add_pushable_wall(
                crosswinds_sim::TerrainBox {
                    center: [0.0, 1.0, 6.0],
                    size: [2.0, 2.0, 1.0],
                },
                0.25,
            )
            .unwrap();
        let mut update = baseline.clone();
        update.tick = 121;
        update.dynamic_pushables = authority.dynamic_pushables().collect();
        update.pushable_walls = authority
            .pushable_walls()
            .iter()
            .map(|wall| wall.bounds().center)
            .collect();
        update.pushable_latched = vec![false; update.pushable_walls.len()];
        update.pushable_cooldowns = vec![false; update.pushable_walls.len()];
        assert!(playback.push(update.clone(), 0.0));
        playback.present(&mut replica, 0.0);
        assert_eq!(
            replica.pushable_walls()[index].id(),
            authority.pushable_walls()[index].id()
        );
        update.tick = 122;
        update.dynamic_pushables[0].bounds.size[0] = f32::NAN;
        assert!(playback.push(update, 0.0));
        playback.present(&mut replica, 0.0);
        assert_eq!(
            replica.pushable_walls()[index].id(),
            authority.pushable_walls()[index].id()
        );
        playback.present(&mut replica, 0.1);
        baseline.tick = 123;
        assert!(playback.push(baseline, 0.0));
        playback.present(&mut replica, 0.0);
        assert_eq!(replica.pushable_walls().len(), index);
    }

    #[test]
    fn attack_sequence_and_dash_state_follow_the_snapshot() {
        let mut snapshot = world(120);
        snapshot.heroes[0].attack_serial = 17;
        snapshot.heroes[0].dashing = true;
        let mut game = MatchState::new(HeroId::Sable);
        game.replace_hero_views(
            hero_view(&snapshot.heroes[0]),
            [hero_view(&snapshot.heroes[1])],
        );
        assert_eq!(game.hero.attack_serial, 17);
        assert!(game.is_express_dashing(game.hero.instance));
        snapshot.heroes[0].dashing = false;
        game.replace_hero_views(
            hero_view(&snapshot.heroes[0]),
            [hero_view(&snapshot.heroes[1])],
        );
        assert!(!game.is_express_dashing(game.hero.instance));
    }

    #[test]
    fn concealed_replica_keeps_its_last_position_and_does_not_interpolate_on_reveal() {
        use crosswinds_sim::Player;
        let mut game = MatchState::new(HeroId::Sable);
        let mut snapshot = world(120);
        let last_known = game.enemy.position;
        snapshot.heroes[1].position = [0.0; 3];
        snapshot.heroes[1].hidden_in_bush = true;
        game.replace_hero_views(
            hero_view(&snapshot.heroes[0]),
            [hero_view(&snapshot.heroes[1])],
        );
        assert!(game.enemy.hidden_from_viewer);
        assert_eq!(game.enemy.position, last_known);
        snapshot.heroes[1].hidden_in_bush = false;
        snapshot.heroes[1].position = [3.0, 1.0, 4.0];
        game.replace_hero_views(
            hero_view(&snapshot.heroes[0]),
            [hero_view(&snapshot.heroes[1])],
        );
        assert!(!game.enemy.hidden_from_viewer);
        assert_eq!(
            game.enemy.position,
            crosswinds_sim::presentation::Position::new(3.0, 1.0, 4.0)
        );
        assert_eq!(game.enemy.previous_position(), game.enemy.position);
    }

    #[test]
    fn delivery_zones_follow_snapshots_and_reject_invalid_updates() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        let baseline = world(120);
        let mut playback = Playback::new(baseline.clone(), PlayerId(0), 0.0);
        let mut update = baseline.clone();
        update.tick = 121;
        update
            .delivery_zones
            .push(crosswinds_sim::DeliveryZoneFrame {
                owner: 0,
                team: crosswinds_sim::Team::Tide,
                center: [0.0, 0.0, 5.0],
                health: 100.0,
                remaining: 5.0,
                gust_available: true,
                gust: None,
            });
        assert!(playback.push(update.clone(), 0.0));
        playback.present(&mut game, 0.0);
        assert_eq!(game.delivery_zones().len(), 1);
        update.tick = 122;
        update.delivery_zones[0].center[0] = f32::NAN;
        assert!(playback.push(update, 0.0));
        playback.present(&mut game, 0.0);
        assert_eq!(game.delivery_zones()[0].center.x, 0.0);
        let mut clear = baseline;
        clear.tick = 123;
        assert!(playback.push(clear, 0.0));
        playback.present(&mut game, 0.0);
        assert!(game.delivery_zones().is_empty());
    }

    #[test]
    fn wind_ribbons_follow_snapshots_and_reject_invalid_updates() {
        let _telemetry = std::env::var_os("CROSSWINDS_TEST_TELEMETRY").map(|_| {
            let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-client");
            crate::logging::init();
            telemetry
        });
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        let mut baseline = world(120);
        baseline.pushable_walls = game
            .pushable_walls()
            .iter()
            .map(|wall| wall.bounds().center)
            .collect();
        baseline.pushable_latched = vec![false; baseline.pushable_walls.len()];
        baseline.pushable_cooldowns = vec![false; baseline.pushable_walls.len()];
        let mut playback = Playback::new(baseline.clone(), PlayerId(0), 0.0);
        let mut update = baseline.clone();
        update.tick = 121;
        update.wind_ribbons.push(crosswinds_sim::WindRibbonFrame {
            id: 33,
            owner: 0,
            team: crosswinds_sim::Team::Tide,
            start: [0.0, 1.0, 0.0],
            end: [6.0, 1.0, 0.0],
            remaining: 1.5,
        });
        assert!(playback.push(update.clone(), 0.0));
        playback.present(&mut game, 0.0);
        assert_eq!(game.wind_ribbons().len(), 1);
        update.tick = 122;
        update.wind_ribbons[0].end[0] = f32::NAN;
        assert!(playback.push(update, 0.0));
        playback.present(&mut game, 0.0);
        assert_eq!(game.wind_ribbons()[0].end.x, 6.0);
        baseline.tick = 123;
        assert!(playback.push(baseline, 0.0));
        playback.present(&mut game, 0.0);
        assert!(game.wind_ribbons().is_empty());
    }

    #[test]
    fn replicated_release_uses_the_casters_ability_slot() {
        let snapshot = world(120);
        let hero = &snapshot.heroes[0];
        let event = GameplayEvent::AbilityReleased {
            player: hero.player,
            slot: AbilitySlot::First,
        };
        let pick: HeroId = hero.pick.into();
        let expected = crosswinds_sim::HeroDefinition::roster()
            .iter()
            .find(|definition| definition.id == pick)
            .unwrap()
            .abilities[0]
            .id;
        assert!(matches!(convert_event(&event, &snapshot),
            Some(SimEvent::CastEnded { caster, ability: actual, released: true }) if actual == expected && caster == hero.player.into()));
        let start = GameplayEvent::AbilityStarted {
            player: hero.player,
            slot: AbilitySlot::First,
        };
        assert!(matches!(convert_event(&start, &snapshot),
            Some(SimEvent::CastStarted { caster, ability: actual }) if actual == expected && caster == hero.player.into()));
    }

    #[test]
    fn parcel_kind_survives_snapshot_and_impact_playback() {
        let mut baseline = world(120);
        baseline
            .projectiles
            .push(crosswinds_protocol::ProjectileFrame {
                id: 42,
                team: Team::Tide,
                position: [0.0, 1.0, 1.0],
                direction: [0.0, 0.0, 1.0],
                kind: crosswinds_sim::ProjectileKind::Parcel,
            });
        let impact = GameplayEvent::Impact {
            source: NetEntityId::Hero(PlayerId(0)),
            from: [0.0, 1.0, 1.0],
            position: [0.0, 1.0, 2.0],
            direction: [0.0, 0.0, 1.0],
            team: Team::Tide,
            kind: crosswinds_sim::ProjectileKind::Parcel,
            hit: true,
            blocked: false,
            stopped: true,
            tick_fraction: 0.5,
        };
        assert!(
            matches!(convert_event(&impact, &baseline), Some(SimEvent::ProjectileImpact(hit)) if hit.kind == crosswinds_sim::ProjectileKind::Parcel)
        );
        let mut playback = Playback::new(baseline, PlayerId(0), 0.0);
        let mut game = MatchState::new(HeroId::Sable);
        playback.present(&mut game, 0.0);
        assert_eq!(
            game.projectile_frames().next().unwrap().kind,
            crosswinds_sim::ProjectileKind::Parcel
        );
    }

    #[test]
    fn projectile_mark_and_flash_decode_with_their_target_and_timing() {
        let snapshot = world(120);
        let mark = GameplayEvent::ImpactMark {
            source: NetEntityId::Hero(snapshot.heroes[0].player),
            source_team: Some(snapshot.heroes[0].team),
            target: ImpactMarkRecipient::Body {
                id: NetEntityId::Minion(7),
                team: Some(Team::Gale),
            },
            point: [1.0, 2.0, 3.0],
            normal: [0.0, 1.0, 0.0],
            tick_fraction: 0.25,
        };
        assert!(matches!(convert_event(&mark, &snapshot),
            Some(SimEvent::ImpactMark { target: crosswinds_sim::ImpactMarkTarget::Body(Combatant::Minion { id: 7, .. }), point, tick_fraction: 0.25, .. }) if point == crosswinds_sim::presentation::Position::from([1.0, 2.0, 3.0])));
        let flash = GameplayEvent::ImpactFeedback {
            target: ImpactFeedbackRecipient::Movable(9),
            friendly: false,
            tick_fraction: 0.5,
        };
        assert!(matches!(
            convert_event(&flash, &snapshot),
            Some(SimEvent::ImpactFeedback {
                target: crosswinds_sim::ImpactFeedbackTarget::Movable(9),
                friendly: false,
                tick_fraction: 0.5
            })
        ));
    }

    #[test]
    fn replicated_release_is_presented_once_at_its_server_tick() {
        let mut playback = Playback::new(world(120), PlayerId(0), 0.0);
        let mut snapshot = world(126);
        snapshot.events.push(MatchEvent {
            tick: 124,
            ordinal: 0,
            effect: GameplayEvent::AbilityReleased {
                player: PlayerId(5),
                slot: AbilitySlot::First,
            },
        });
        assert!(playback.push(snapshot.clone(), 0.0));
        let mut game = MatchState::new(HeroId::Sable);
        playback.present(&mut game, 0.0);
        assert!(game.events.is_empty());
        let release_time = 5.0 / f64::from(MATCH_TICK_HZ);
        playback.present(&mut game, release_time);
        assert!(matches!(
            game.events.as_slice(),
            [SimEvent::CastEnded { released: true, .. }]
        ));
        snapshot.tick = 129;
        assert!(playback.push(snapshot, release_time));
        playback.present(&mut game, release_time);
        assert!(game.events.is_empty(), "repeated event played twice");
    }

    #[test]
    fn remote_cast_pose_and_aim_blend_between_authoritative_snapshots() {
        use crosswinds_protocol::CastFrame;
        use crosswinds_sim::Player;

        let mut first = world(123);
        first.heroes[1].attack_pose = 0.2;
        first.heroes[1].cast = Some(CastFrame {
            slot: AbilitySlot::First,
            direction: [1.0, 0.0, 0.0],
            pose: 0.2,
            windup: true,
            ground: None,
        });
        let mut second = first.clone();
        second.tick = 129;
        second.time = 129.0 * MATCH_TICK_SECONDS;
        second.heroes[1].attack_pose = 0.8;
        let cast = second.heroes[1].cast.as_mut().unwrap();
        cast.pose = 0.8;
        cast.direction = [0.0, 0.0, 1.0];
        let mut playback = Playback::new(first, PlayerId(0), 0.0);
        assert!(playback.push(second, 0.0));
        let mut game = MatchState::new(HeroId::Sable);
        playback.present(&mut game, 4.0 / f64::from(MATCH_TICK_HZ));
        let cast = game.cast_view_for(PlayerId(5).into(), 0.0).unwrap();
        assert!((cast.pose - 0.5).abs() < 0.001);
        assert!((cast.direction.x - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.001);
        assert!((cast.direction.z - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.001);
        assert!(
            (game
                .hero_instance(PlayerId(5).into())
                .unwrap()
                .attack_pose(0.0)
                - 0.5)
                .abs()
                < 0.001
        );
    }

    #[test]
    fn local_cast_and_attack_poses_advance_between_snapshots() {
        use crosswinds_protocol::CastFrame;
        use crosswinds_sim::Player;

        let mut first = world(123);
        first.heroes[0].attack_pose = 0.2;
        first.heroes[0].cast = Some(CastFrame {
            slot: AbilitySlot::First,
            direction: [1.0, 0.0, 0.0],
            pose: 0.3,
            windup: true,
            ground: None,
        });
        let mut second = first.clone();
        second.tick = 126;
        second.heroes[0].attack_pose = 0.4;
        second.heroes[0].cast.as_mut().unwrap().pose = 0.6;
        let mut playback = Playback::new(first, PlayerId(0), 0.0);
        assert!(playback.push(second, 0.0));
        let mut game = MatchState::new(HeroId::Sable);
        playback.present(&mut game, 1.5 / f64::from(MATCH_TICK_HZ));
        assert!((game.cast_view(0.0).unwrap().pose - 0.75).abs() < 0.001);
        assert!((game.hero.attack_pose(0.0) - 0.5).abs() < 0.001);
    }

    #[test]
    fn arena_reconnect_presents_live_objectives_and_finishes_on_tickets() {
        use crosswinds_protocol::ArenaFrame;
        use crosswinds_sim::modes::arena::ArenaTickets;

        let mut game = MatchState::arena([HeroId::Sable; 5], [HeroId::Sable; 5]);
        let mut baseline = world(120);
        for hero in &mut baseline.heroes {
            hero.position = game.terrain().hero_spawn(hero.team.into()).to_array();
        }
        baseline.anchor = AnchorFrame::Ready;
        let tickets = ArenaTickets {
            tide: 82,
            gale: 24,
            sudden_death: false,
        };
        let barge = BargeStatus::UnderTow {
            id: 2,
            team: crosswinds_sim::Team::Tide,
            position: [2.0, 1.0, 0.0],
            facing: Vec3::X.to_array(),
            health: 140.0,
            max_health: 400.0,
            escorted: true,
            contested: false,
        };
        baseline.arena = Some(ArenaFrame {
            cover_seed: 17,
            push_event: false,
            tickets,
            barge: Some(barge),
            winner: None,
        });
        let mut playback = Playback::new(baseline.clone(), PlayerId(0), 2.0);
        playback.present(&mut game, 2.0);
        assert_eq!(game.arena_tickets(), Some(tickets));
        assert_eq!(game.arena_cover_seed(), Some(17));
        assert_eq!(game.arena_barge(), Some(barge));
        assert!(!game.shortcut_active());
        assert!(!playback.has_finished(Team::Tide));

        baseline.tick += 3;
        baseline.arena = Some(ArenaFrame {
            cover_seed: 17,
            push_event: false,
            tickets: ArenaTickets { gale: 0, ..tickets },
            barge: Some(BargeStatus::Waiting { remaining: 35.0 }),
            winner: Some(Team::Tide),
        });
        playback.push(baseline, 2.05);
        assert!(playback.has_finished(Team::Tide));
        assert!(!playback.has_finished(Team::Gale));
        playback.present(&mut game, 2.05);
        assert_eq!(game.arena_tickets().unwrap().gale, 0);
    }

    #[test]
    fn accelerated_snapshots_keep_manual_input_for_uncontrolled_seats() {
        let mut snapshot = world(120);
        snapshot.simulation_rate = 8.0;
        snapshot.scripted_seats = 1;
        let mut scripted = Playback::new(snapshot.clone(), PlayerId(0), 1.0);
        let mut manual = Playback::new(snapshot, PlayerId(5), 1.0);
        let game = MatchState::new(HeroId::Sable);
        let mut input = PlayerInput::default();
        assert!(
            scripted
                .make_input(&game, &mut input, true, 1.0, false)
                .is_none()
        );
        let frame = manual
            .make_input(&game, &mut input, true, 1.0, false)
            .unwrap();
        assert_eq!(frame.tick, 160);
        assert!((manual.estimated_server_tick(1.25) - 240.0).abs() < 0.001);
        let mut reset = world(145);
        reset.simulation_rate = 1.0;
        manual.push(reset, 1.28);
        let frame = manual
            .make_input(&game, &mut input, true, 1.28, false)
            .unwrap();
        assert_eq!(frame.tick, 150);
    }

    pub(in crate::net) fn world(tick: u64) -> Snapshot {
        let map = Terrain::gale_reach();
        let hero = |player, team: crosswinds_sim::Team| HeroFrame {
            player: PlayerId(player),
            team: team.into(),
            pick: HeroPick::Sable,
            position: map.hero_spawn(team).to_array(),
            facing: [1.0, 0.0, 0.0],
            alive: true,
            priority_parcel_ready: false,
            revealed_to_viewer: false,
            hidden_in_bush: false,
            vitals: Some(HeroVitals {
                health: 480.0,
                max_health: 480.0,
                mana: 340.0,
                max_mana: 340.0,
                shield: 0.0,
            }),
            stats: Default::default(),
            level: 1,
            xp: 0.0,
            skill_points: 0,
            attack_cooldown: 0.0,
            attack_pose: 0.0,
            attack_serial: 0,
            respawn_seconds: 0.0,
            slowed: false,
            cc_mask: Default::default(),
            speed_multiplier: 1.0,
            dashing: false,
            camp_buffs: Vec::new(),
            abilities: [AbilityFrame {
                rank: 1,
                cooldown: 0.0,
            }; 4],
            cast: None,
        };
        Snapshot {
            objectives: Vec::new(),
            arena: None,
            match_id: MatchId(1),
            tick,
            simulation_rate: 1.0,
            scripted_seats: 0,
            time: tick as f32 * MATCH_TICK_SECONDS,
            last_input: None,
            heroes: vec![
                hero(0, crosswinds_sim::Team::Tide),
                hero(5, crosswinds_sim::Team::Gale),
            ],
            minions: Vec::new(),
            neutrals: Vec::new(),
            camp_timers: Vec::new(),
            campaign_barge: None,
            towers: Vec::new(),
            pushable_walls: Vec::new(),
            dynamic_pushables: Vec::new(),
            wind_ribbons: Vec::new(),
            delivery_zones: Vec::new(),
            tempest_moorings: Vec::new(),
            pushable_latched: Vec::new(),
            pushable_cooldowns: Vec::new(),
            wind_lift_cooldowns: Vec::new(),
            dual_bridge_override: 0.0,
            cores: [Team::Tide, Team::Gale].map(|team| CoreFrame {
                team,
                health: crosswinds_sim::CORE_MAX_HEALTH,
                protected: true,
            }),
            anchor: AnchorFrame::Ready,
            bridge_effective_tick: 0,
            projectiles: Vec::new(),
            zones: Vec::new(),
            shockwaves: Vec::new(),
            events: Vec::new(),
        }
    }

    #[test]
    fn campaign_action_history_deduplicates_events_and_omits_unseen_players() {
        let mut history = crate::action_recording::History::default();
        let local = PlayerId(0);
        let enemy = PlayerId(5);
        history.observe_online(&world(100), local, None);
        let mut visible = world(103);
        visible.heroes[1].position[0] += 1.0;
        visible.events.push(MatchEvent {
            tick: 102,
            ordinal: 0,
            effect: GameplayEvent::Attack {
                source: NetEntityId::Hero(enemy),
                team: Some(Team::Gale),
                position: visible.heroes[1].position,
            },
        });
        history.observe_online(&visible, local, None);
        history.observe_online(&visible, local, None);
        assert_eq!(history.rows[&enemy.0].len(), 2);
        assert!(
            history.rows[&enemy.0]
                .iter()
                .any(|row| row.contains("Tick 102  Basic attack"))
        );
        let mut hidden = world(106);
        hidden.heroes[1].vitals = None;
        hidden.events = visible.events;
        hidden.events[0].tick = 105;
        history.observe_online(&hidden, local, None);
        assert_eq!(history.rows[&enemy.0].len(), 2);
    }

    #[test]
    fn movement_predicts_immediately_and_replays_only_unacknowledged_input() {
        let baseline = world(100);
        let start = baseline.heroes[0].position.into();
        let mut playback = Playback::new(baseline, PlayerId(0), 0.0);
        let mut game = MatchState::new(HeroId::Sable);
        let mut input = PlayerInput {
            movement: Vec3::X,
            facing: Vec3::X,
            ..default()
        };
        let first = playback
            .make_input(&game, &mut input, true, 0.0, false)
            .unwrap();
        let map = Terrain::gale_reach();
        let movement = [1.0, 0.0, 0.0].into();
        let expected = map.predict_hero_movement(start, movement, MATCH_TICK_SECONDS, 1.0, false);
        playback.present(&mut game, 0.0);
        assert_eq!(game.hero.position, expected);
        assert_ne!(game.hero.position, start);
        playback
            .make_input(&game, &mut input, true, 0.04, false)
            .unwrap();
        let mut correction = world(106);
        let authority = map.predict_hero_movement(
            start,
            [0.0, 0.0, 1.0].into(),
            MATCH_TICK_SECONDS,
            1.0,
            false,
        );
        correction.heroes[0].position = authority.to_array();
        correction.last_input = Some(first.sequence);
        playback.push(correction, 0.1);
        playback.present(&mut game, 0.1);
        assert_eq!(
            game.hero.position,
            map.predict_hero_movement(authority, movement, MATCH_TICK_SECONDS, 1.0, false)
        );
        assert_eq!(playback.submitted.len(), 1);
    }

    #[test]
    fn authoritative_dash_does_not_replay_regular_movement_prediction() {
        let mut baseline = world(100);
        baseline.heroes[0].dashing = true;
        let authority = Vec3::from_array(baseline.heroes[0].position);
        let mut playback = Playback::new(baseline, PlayerId(0), 0.0);
        let mut game = MatchState::new(HeroId::Sable);
        let mut input = PlayerInput {
            movement: Vec3::X,
            facing: Vec3::X,
            ..default()
        };
        playback
            .make_input(&game, &mut input, true, 0.0, false)
            .unwrap();
        playback.present(&mut game, 0.0);
        assert_eq!(game.hero.position, authority);
    }

    #[test]
    fn accelerated_prediction_replays_each_simulation_tick() {
        let mut baseline = world(100);
        baseline.simulation_rate = 8.0;
        let start = baseline.heroes[0].position.into();
        let mut playback = Playback::new(baseline, PlayerId(0), 0.0);
        let mut game = MatchState::new(HeroId::Sable);
        let mut input = PlayerInput {
            movement: Vec3::X,
            facing: Vec3::X,
            ..default()
        };
        playback
            .make_input(&game, &mut input, true, 0.0, false)
            .unwrap();
        playback.present(&mut game, 0.0);
        let expected = (0..8).fold(start, |position, _| {
            Terrain::gale_reach().predict_hero_movement(
                position,
                [1.0, 0.0, 0.0].into(),
                MATCH_TICK_SECONDS,
                1.0,
                false,
            )
        });
        assert_eq!(game.hero.position, expected);

        let reset = world(108);
        playback.push(reset, 1.0);
        assert!(playback.submitted.is_empty());
        playback
            .make_input(&game, &mut input, true, 1.0, false)
            .unwrap();
        playback.present(&mut game, 1.0);
        assert_eq!(
            game.hero.position,
            Terrain::gale_reach().predict_hero_movement(
                start,
                [1.0, 0.0, 0.0].into(),
                MATCH_TICK_SECONDS,
                1.0,
                false,
            )
        );
    }

    #[test]
    fn a_cast_queued_behind_rank_up_keeps_its_placement_point() {
        let mut baseline = world(100);
        baseline.heroes[0].pick = HeroPick::Ione;
        let mut playback = Playback::new(baseline, PlayerId(0), 0.0);
        let game = MatchState::new(HeroId::Ione);
        let ability = crosswinds_sim::AbilityId::IoneGroundSlow;
        let point = [17.0, 2.0, -29.0];
        let mut input = PlayerInput {
            facing: Vec3::X,
            pending: vec![
                MatchCommand::RankUp { ability },
                MatchCommand::AimAt { point },
                MatchCommand::Cast { ability },
            ],
            ..default()
        };
        let first = playback
            .make_input(&game, &mut input, true, 0.0, false)
            .unwrap();
        assert_eq!(first.action, Some(Action::RankUp(AbilitySlot::Second)));
        let second = playback
            .make_input(&game, &mut input, true, 0.04, false)
            .unwrap();
        assert_eq!(second.action, Some(Action::Cast(AbilitySlot::Second)));
        assert_eq!(second.aim, Aim::GroundPoint(point));
    }

    #[test]
    fn interpolates_across_a_lost_snapshot_and_plays_bridge_event_once() {
        let mut baseline = world(100);
        baseline.minions.push(MinionFrame {
            kind: crosswinds_sim::MinionKind::Mage,
            id: 1,
            team: Team::Tide,
            position: [0.0; 3],
            facing: [1.0, 0.0, 0.0],
            health: 60.0,
            attack_pose: 0.0,
            slowed: false,
        });
        let mut next = baseline.clone();
        let remote_start = baseline.heroes[1].position[0];
        next.tick = 106;
        next.heroes[1].position[0] += 1.0;
        next.minions[0].position[0] = 2.0;
        next.anchor = AnchorFrame::Open { remaining: 33.0 };
        next.bridge_effective_tick = 103;
        next.events.push(MatchEvent {
            tick: 103,
            ordinal: 0,
            effect: GameplayEvent::Bridge { open: true },
        });
        let mut playback = Playback::new(baseline, PlayerId(0), 0.0);
        playback.push(next.clone(), 0.100);
        let mut game = MatchState::new(HeroId::Sable);
        playback.present(&mut game, 0.167);
        assert!((game.enemy.position.x - remote_start - 0.5).abs() < 0.01);
        assert!((game.minion(1).unwrap().position.x - 1.0).abs() < 0.01);
        assert_eq!(
            game.minion(1).unwrap().kind,
            crosswinds_sim::MinionKind::Mage
        );
        assert!(game.shortcut_active());
        assert_eq!(game.events, [SimEvent::AnchorOpened]);
        next.tick = 109;
        playback.push(next, 0.2);
        playback.present(&mut game, 0.25);
        assert!(game.events.is_empty());
    }

    #[test]
    fn playback_replicates_tempest_moorings_and_deduplicates_passive_events() {
        let baseline = world(100);
        let mut playback = Playback::new(baseline.clone(), PlayerId(0), 0.0);
        let mut game = MatchState::new(HeroId::Kestral);

        let mut appeared = baseline.clone();
        appeared.tick = 106;
        appeared
            .tempest_moorings
            .push(crosswinds_sim::TempestMooringFrame {
                owner: 0,
                team: crosswinds_sim::Team::Tide,
                center: [2.0, 0.0, -3.0],
                radius: crosswinds_sim::MOORING_RADIUS,
                health: 220.0,
                max_health: 220.0,
                remaining: 7.5,
            });
        appeared.events.push(MatchEvent {
            tick: 103,
            ordinal: 0,
            effect: GameplayEvent::PassiveTriggered {
                player: PlayerId(0),
                kind: crosswinds_sim::PassiveTriggerKind::IoneArcFlash,
                position: [2.0, 1.0, -3.0],
            },
        });
        playback.push(appeared.clone(), 0.100);
        playback.present(&mut game, 0.167);
        assert_eq!(game.tempest_moorings().len(), 1);
        assert_eq!(game.tempest_moorings()[0].health, 220.0);
        assert_eq!(
            game.events
                .iter()
                .filter(|ev| matches!(
                    ev,
                    SimEvent::PassiveTriggered {
                        kind: crosswinds_sim::PassiveTriggerKind::IoneArcFlash,
                        ..
                    }
                ))
                .count(),
            1
        );

        // Damaged mooring + repeated PassiveTriggered event (same tick & ordinal) must not replay VFX.
        let mut damaged = appeared.clone();
        damaged.tick = 112;
        damaged.tempest_moorings[0].health = 120.0;
        damaged.tempest_moorings[0].remaining = 6.5;
        playback.push(damaged, 0.200);
        playback.present(&mut game, 0.267);
        assert_eq!(game.tempest_moorings().len(), 1);
        assert_eq!(game.tempest_moorings()[0].health, 120.0);
        assert!(game.events.is_empty());

        // Destroyed/expired mooring disappears on replica.
        let mut gone = baseline;
        gone.tick = 118;
        playback.push(gone, 0.300);
        playback.present(&mut game, 0.367);
        assert!(game.tempest_moorings().is_empty());
    }

    #[test]
    fn predicts_walking_across_secondary_storm_bridge_and_rejects_bad_wind_lifts() {
        let map = Terrain::gale_reach();
        let [s_start, s_end] = map
            .secondary_shortcut_endpoints()
            .expect("Gale Reach secondary_shortcut");
        let across = (s_end - s_start).normalize();
        // Find the last solid cliff point right before the suspended secondary Storm Bridge span.
        let mut edge = s_start;
        for step in 1..=100 {
            let probe = s_start.lerp(s_end, step as f32 / 100.0);
            if !map
                .ground_point([probe.x, probe.y + 1.0, probe.z].into(), false)
                .is_some_and(|ground| (ground.y - s_start.y).abs() < 0.25)
            {
                break;
            }
            edge = probe;
        }
        let start_pos = [edge.x, edge.y + 1.0, edge.z];

        // Without DualBridgeOverride, client prediction must stay blocked at the cliff lip.
        let mut closed = world(100);
        closed.heroes[0].position = start_pos;
        closed.anchor = AnchorFrame::Ready;
        closed.dual_bridge_override = 0.0;
        let mut closed_playback = Playback::new(closed, PlayerId(0), 0.0);
        let mut closed_game = MatchState::new(HeroId::Sable);
        for step in 1..=20u64 {
            closed_playback.submitted.push_back(InputFrame {
                match_id: MatchId(1),
                tick: 100 + step,
                sequence: step as u32,
                movement: [across.x, across.z],
                facing: [across.x, across.z],
                aim: Aim::Direction(across.to_array()),
                attack_held: false,
                action: None,
            });
        }
        closed_playback.present(&mut closed_game, 0.0);
        assert!(
            !map.on_secondary_bridge(closed_game.hero.position),
            "closed secondary bridge must block client prediction at cliff lip, got {}",
            closed_game.hero.position
        );

        let mut baseline = world(100);
        baseline.heroes[0].position = start_pos;
        baseline.anchor = AnchorFrame::Ready;
        baseline.dual_bridge_override = 44.0;
        baseline.bridge_effective_tick = 100;
        baseline.wind_lift_cooldowns = vec![0.0, 6.0, 0.0, 12.0];

        let mut playback = Playback::new(baseline.clone(), PlayerId(0), 0.0);
        let mut game = MatchState::new(HeroId::Sable);
        playback.present(&mut game, 0.0);
        assert!(game.shortcut_active());
        assert!(game.secondary_shortcut_active());
        assert_eq!(game.wind_lift_cooldowns(), &[0.0, 6.0, 0.0, 12.0]);

        // Submit predicted movement inputs walking onto the secondary Storm Bridge.
        for step in 1..=20u64 {
            playback.submitted.push_back(InputFrame {
                match_id: MatchId(1),
                tick: 100 + step,
                sequence: step as u32,
                movement: [across.x, across.z],
                facing: [across.x, across.z],
                aim: Aim::Direction(across.to_array()),
                attack_held: false,
                action: None,
            });
        }
        playback.present(&mut game, 0.0);
        assert!(
            map.on_secondary_bridge(game.hero.position),
            "client prediction should walk onto secondary Storm Bridge during DualBridgeOverride, got {}",
            game.hero.position
        );

        // Malformed wind_lift_cooldowns snapshot is rejected without clobbering prior state.
        let mut bad = baseline;
        bad.tick = 106;
        bad.wind_lift_cooldowns = vec![f32::NAN, 0.0, 0.0, 0.0];
        assert!(playback.push(bad, 0.1));
        playback.present(&mut game, 0.1);
        assert_eq!(game.wind_lift_cooldowns(), &[0.0, 6.0, 0.0, 12.0]);
    }
}
