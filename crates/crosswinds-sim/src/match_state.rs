//! Authoritative match state, constructors, scouting helpers, and the 60 Hz tick loop.

use std::{ops::Deref, sync::Arc};

use glam::Vec3;

use crate::{
    AbilityId, ActiveChannel, AimContact, AnchorState, AttackOutcome, AttackResolution,
    AttackStyle, BasicWindupView, BossPitPhase, CAMPAIGN_TEAM_SIZE, CORE_MAX_HEALTH, CORE_RADIUS,
    CampBuffKind, CampId, CampState, CampTimerView, CampaignBarge, CcKind, CcOutcome,
    ChannelAction, CleanseFilter, CombatBody, Combatant, CrowdControllable, DELIVERY_BANNER_RADIUS,
    Damage, Damageable, Death, DeliveryTransition, DeliveryZone, DeliveryZoneTransition,
    DeployedZone, Foe, Friend, GroundArea, HeroId, HeroInstanceId, HeroState, Hurtbox,
    ImpactFeedbackTarget, ImpactMarkTarget, MINION_RADIUS, MOORING_CAPSTAN_RADIUS, MatchCommand,
    MatchOutcome, Minion, MovableContext, MovableInteraction, MovableResponse, NeutralUnit,
    PassiveTriggerKind, PhysicalBody, PlacedZone, Player, ProjectileFrame, PushableWall,
    RandomSeed, SEAT_COUNT, ScreenTransition, SeatMap, Shockwave, SimEvent, SimRng, SkillId,
    Slowable, StatusEffect, TargetKind, TargetVitals, Team, TeamRole, TempestMooring, Terrain,
    Tower, WindRibbon, ZoneBehavior, ZoneKind,
    bodies::{
        self,
        minions::Waves,
        neutral::JungleState,
        player::AttackWindup,
        towers::{self, core_protected},
    },
    bot, commands, concealment_bushes,
    heroes::{
        kestral,
        pip::parcel::{self, DeliveryStreak},
    },
    modes::{
        self,
        arena::{
            ArenaScore, ArenaScoreEvent, ArenaTickets, ArenaTuning, BARGE_RADIUS, BargeObjective,
            BargeStatus,
        },
    },
    objectives,
    physics::{
        self,
        projectiles::{
            BOLT_RADIUS, Bolt, BoltEffect, DeliveryShot, unit_hit_fraction,
            unit_hit_fraction_radius,
        },
    },
};

#[derive(Clone, Debug)]
pub(crate) enum MatchTerrain {
    Static(&'static Terrain),
    Arena(Arc<Terrain>),
}

impl Deref for MatchTerrain {
    type Target = Terrain;

    fn deref(&self) -> &Terrain {
        match self {
            Self::Static(map) => map,
            Self::Arena(map) => map,
        }
    }
}

#[derive(Debug)]
pub struct MatchState {
    pub(crate) map: MatchTerrain,
    pub time: f32,
    pub hero: HeroState,
    pub enemy: HeroState,
    pub(crate) other_heroes: SeatMap<HeroState>,
    pub(crate) bots: SeatMap<bot::Bot>,
    pub anchor: AnchorState,
    pub(crate) dual_bridge_override_remaining: f32,
    pub(crate) wind_lift_cooldowns: Vec<f32>,
    pub(crate) boss_pit_phase: Option<BossPitPhase>,
    pub events: Vec<SimEvent>,
    pub combat_relationships: bodies::CombatRelationships,
    pub(crate) recent_actions: Vec<(HeroInstanceId, MatchCommand)>,
    pub tide_core: f32,
    pub gale_core: f32,
    pub(crate) replica_core_protection: Option<[bool; 2]>,
    pub outcome: MatchOutcome,
    pub(crate) arena: Option<ArenaScore>,
    pub(crate) barge: Option<BargeObjective>,
    pub(crate) replica_arena: Option<(ArenaTickets, Option<BargeStatus>)>,
    pub(crate) objective_log: objectives::ObjectiveLog,
    pub(crate) zones: Vec<PlacedZone>,
    pub(crate) delivery_zones: Vec<DeliveryZone>,
    pub(crate) tempest_moorings: Vec<TempestMooring>,
    pub(crate) wall_sparks: Vec<kestral::WallSpark>,
    pub(crate) bush_visibility: SeatMap<bool>,
    pub(crate) wind_ribbons: Vec<WindRibbon>,
    pub(crate) body_dashes: Vec<physics::locomotion::BodyDash>,
    pub(crate) terrain_impulses: Vec<physics::locomotion::TerrainImpulse>,
    pub(crate) shockwaves: Vec<Shockwave>,
    pub(crate) bolts: Vec<Bolt>,
    pub(crate) replica_projectiles: Vec<ProjectileFrame>,
    pub(crate) next_effect_id: u32,
    pub(crate) random_seed: RandomSeed,
    pub(crate) rng: SimRng,
    pub(crate) waves: Waves,
    pub(crate) jungle: JungleState,
    pub(crate) towers: Vec<Tower>,
    pub(crate) pushable_walls: Vec<PushableWall>,
    pub(crate) next_pushable_id: u32,
}

fn hero_slots_mut<'a>(
    hero: &'a mut HeroState,
    enemy: &'a mut HeroState,
    other_heroes: &'a mut SeatMap<HeroState>,
) -> SeatMap<&'a mut HeroState> {
    let mut map = SeatMap::default();
    map.insert(hero.instance, hero);
    map.insert(enemy.instance, enemy);
    for (id, other) in other_heroes.iter_mut() {
        map.insert(id, other);
    }
    map
}

fn damage_deployed_zone<B: ZoneBehavior>(
    zones: &mut Vec<DeployedZone<B>>,
    index: usize,
    attacker: Team,
    damage: f32,
    events: &mut Vec<SimEvent>,
) {
    if Damageable::apply_damage(&mut zones[index], attacker, damage) > 0.0
        && !zones[index].is_active()
    {
        let event = zones[index].behavior.destroyed_event();
        zones.remove(index);
        events.push(event);
    }
}

#[derive(Clone, Copy)]
enum BasicTarget {
    Hero(HeroInstanceId),
    Minion(usize),
    Neutral(u32),
    Tower(usize),
    Barge,
    CampaignBarge,
    Core,
    Screen(usize),
    Banner(usize),
    Mooring(usize),
}

fn melee_surface_mark(
    body: &(impl CombatBody + ?Sized),
    from: Vec3,
    to: Vec3,
) -> Option<(ImpactMarkTarget, Vec3, Vec3)> {
    const RADIUS: f32 = 0.02;
    let (fraction, normal) =
        body.swept_contact_details(from, to, body.hurtbox().position, 1.0, RADIUS)?;
    Some((
        ImpactMarkTarget::Body(body.combatant()),
        from.lerp(to, fraction) - normal * RADIUS,
        normal,
    ))
}

impl MatchState {
    /// Allow minions to push movable scenery in a mode that explicitly opts in.
    pub fn set_minions_can_push_movables(&mut self, enabled: bool) {
        if self.waves.minions_can_push_movables != enabled {
            self.events.push(SimEvent::MinionMovableMode { enabled });
        }
        self.waves.minions_can_push_movables = enabled;
    }

    pub fn new(hero: HeroId) -> Self {
        Self::new_with_seed(hero, RandomSeed::default_for_match())
    }

    pub fn new_with_seed(hero: HeroId, seed: RandomSeed) -> Self {
        Self::on_map_with_seed(hero, Terrain::gale_reach(), seed)
    }

    pub fn on_map(hero: HeroId, map: &'static Terrain) -> Self {
        Self::on_map_with_seed(hero, map, RandomSeed::default_for_match())
    }

    pub fn on_map_with_seed(hero: HeroId, map: &'static Terrain, seed: RandomSeed) -> Self {
        Self::on_match_terrain(hero, MatchTerrain::Static(map), seed)
    }

    pub(crate) fn on_match_terrain(hero: HeroId, terrain: MatchTerrain, seed: RandomSeed) -> Self {
        let map = &*terrain;
        let enemy_id = TeamRole::Top.hero(Team::Gale);
        let mut bots = SeatMap::default();
        bots.insert(
            enemy_id,
            bot::Bot::with_seed(seed.derive("bot", u64::from(enemy_id.0))),
        );
        let mut state = Self {
            map: terrain.clone(),
            time: 0.0,
            hero: HeroState::at_spawn(TeamRole::Top.hero(Team::Tide), hero, Team::Tide, map),
            enemy: HeroState::at_spawn(enemy_id, HeroId::Sable, Team::Gale, map),
            other_heroes: SeatMap::default(),
            bots,
            anchor: AnchorState::Ready,
            dual_bridge_override_remaining: 0.0,
            wind_lift_cooldowns: vec![0.0; map.wind_lifts.len()],
            boss_pit_phase: None,
            events: Vec::new(),
            combat_relationships: bodies::CombatRelationships::default(),
            recent_actions: Vec::new(),
            tide_core: CORE_MAX_HEALTH,
            gale_core: CORE_MAX_HEALTH,
            replica_core_protection: None,
            outcome: MatchOutcome::InProgress,
            arena: None,
            barge: None,
            replica_arena: None,
            zones: Vec::new(),
            delivery_zones: Vec::new(),
            tempest_moorings: Vec::new(),
            wall_sparks: Vec::new(),
            bush_visibility: SeatMap::default(),
            wind_ribbons: Vec::new(),
            body_dashes: Vec::new(),
            terrain_impulses: Vec::new(),
            shockwaves: Vec::new(),
            bolts: Vec::new(),
            replica_projectiles: Vec::new(),
            next_effect_id: 1,
            objective_log: objectives::ObjectiveLog::default(),
            random_seed: seed,
            rng: seed.derive("skills", 0).rng(),
            waves: Waves::with_seed(seed.derive("minions", 0)),
            jungle: JungleState::from_terrain(map),
            pushable_walls: Vec::new(),
            next_pushable_id: 0,
            towers: map
                .towers
                .iter()
                .enumerate()
                .map(|(id, site)| {
                    let mut tower = Tower::new(site, id as u32);
                    tower.spawn_guard = map.arena_site().is_some();
                    tower
                })
                .collect(),
        };
        for site in &map.pushables {
            let placed = match (site.direction, site.distance) {
                (Some(direction), Some(distance)) => state.add_one_way_wall(
                    site.bounds.clone(),
                    site.transfer,
                    direction.into(),
                    distance,
                ),
                (None, None) => state.add_pushable_wall(site.bounds.clone(), site.transfer),
                _ => None,
            };
            let index = placed
                .unwrap_or_else(|| panic!("invalid or obstructed pushable terrain: {site:?}"));
            state.pushable_walls[index].set_surface(site.surface);
            state.pushable_walls[index].set_kind(site.kind);
        }
        state
    }

    pub fn campaign(
        tide: [HeroId; CAMPAIGN_TEAM_SIZE],
        gale: [HeroId; CAMPAIGN_TEAM_SIZE],
    ) -> Self {
        Self::campaign_with_seed(tide, gale, RandomSeed::default_for_match())
    }

    pub fn campaign_with_seed(
        tide: [HeroId; CAMPAIGN_TEAM_SIZE],
        gale: [HeroId; CAMPAIGN_TEAM_SIZE],
        seed: RandomSeed,
    ) -> Self {
        Self::team_match_on_map(
            tide,
            gale,
            MatchTerrain::Static(Terrain::gale_reach()),
            seed,
        )
    }

    pub fn arena_on_map(
        tide: [HeroId; CAMPAIGN_TEAM_SIZE],
        gale: [HeroId; CAMPAIGN_TEAM_SIZE],
        map: &'static Terrain,
        tuning: ArenaTuning,
    ) -> Self {
        Self::arena_on_map_with_seed(
            tide,
            gale,
            map,
            tuning,
            RandomSeed::default_for_match().as_u64(),
        )
    }

    pub fn arena_on_map_with_seed(
        tide: [HeroId; CAMPAIGN_TEAM_SIZE],
        gale: [HeroId; CAMPAIGN_TEAM_SIZE],
        map: &'static Terrain,
        tuning: ArenaTuning,
        seed: u64,
    ) -> Self {
        let terrain = if map.arena_site().is_some_and(|site| site.moving_cover) {
            MatchTerrain::Arena(Arc::new(map.with_moving_cover(seed)))
        } else {
            MatchTerrain::Static(map)
        };
        let mut state = Self::team_match_on_map(tide, gale, terrain, RandomSeed::from_u64(seed));
        state.arena = Some(ArenaScore::new(tuning));
        if let Some(site) = map.arena_site() {
            state.barge = site.barge.map(BargeObjective::new);
            for hero in state.heroes_mut() {
                hero.level = site.starting_level;
                hero.skill_points = site.starting_skill_points;
            }
        }
        state
    }

    pub fn arena(tide: [HeroId; CAMPAIGN_TEAM_SIZE], gale: [HeroId; CAMPAIGN_TEAM_SIZE]) -> Self {
        Self::arena_with_seed(tide, gale, RandomSeed::default_for_match())
    }

    pub fn arena_with_seed(
        tide: [HeroId; CAMPAIGN_TEAM_SIZE],
        gale: [HeroId; CAMPAIGN_TEAM_SIZE],
        seed: RandomSeed,
    ) -> Self {
        let map = Terrain::the_bellring();
        Self::arena_on_map_with_seed(
            tide,
            gale,
            map,
            map.arena_site().expect("Arena tuning").tickets,
            seed.as_u64(),
        )
    }

    pub fn arena_practice(hero: HeroId) -> Self {
        Self::arena_practice_with_seed(hero, RandomSeed::default_for_match().as_u64())
    }

    pub fn arena_practice_with_seed(hero: HeroId, seed: u64) -> Self {
        use HeroId::{Brann, Ione, Sable};
        let map = Terrain::the_bellring();
        let mut game = Self::arena_on_map_with_seed(
            [hero, Ione, Sable, Brann, Ione],
            [Brann, Sable, Ione, Sable, Brann],
            map,
            map.arena_site().expect("Arena tuning").tickets,
            seed,
        );
        for role in TeamRole::ALL {
            game.give_control_to_bot(role.hero(Team::Gale));
            if role != TeamRole::Top {
                game.give_control_to_bot(role.hero(Team::Tide));
            }
        }
        game
    }

    pub fn random_seed(&self) -> RandomSeed {
        self.random_seed
    }

    pub fn rng(&mut self) -> &mut SimRng {
        &mut self.rng
    }

    pub fn derive_rng(&self, domain: &str, salt: u64) -> SimRng {
        self.random_seed.derive(domain, salt).rng()
    }

    pub fn terrain(&self) -> &Terrain {
        &self.map
    }

    pub fn arena_cover_seed(&self) -> Option<u64> {
        self.map.cover_seed()
    }

    pub fn set_replica_cover(&self, seed: u64, now: f32) {
        self.map.update_cover(now, Some(seed));
    }

    pub fn arena_tickets(&self) -> Option<ArenaTickets> {
        self.replica_arena
            .map(|(tickets, _)| tickets)
            .or_else(|| self.arena.as_ref().map(ArenaScore::tickets))
    }

    pub fn arena_barge(&self) -> Option<BargeStatus> {
        if let Some((_, barge)) = self.replica_arena {
            return barge;
        }
        let rules = self.map.arena_site()?.barge?;
        Some(self.barge.as_ref()?.view(self.time, rules))
    }

    pub fn set_replica_arena(&mut self, frame: Option<(ArenaTickets, Option<BargeStatus>)>) {
        self.replica_arena = frame;
    }

    fn team_match_on_map(
        tide: [HeroId; CAMPAIGN_TEAM_SIZE],
        gale: [HeroId; CAMPAIGN_TEAM_SIZE],
        terrain: MatchTerrain,
        seed: RandomSeed,
    ) -> Self {
        let map = &*terrain;
        let mut state = Self::on_match_terrain(tide[0], terrain.clone(), seed);
        state.bots.clear();
        state.enemy = HeroState::at_spawn(TeamRole::Top.hero(Team::Gale), gale[0], Team::Gale, map);
        for (team, picks) in [(Team::Tide, tide), (Team::Gale, gale)] {
            for (slot, (role, pick)) in TeamRole::ALL.into_iter().zip(picks).enumerate().skip(1) {
                let id = role.hero(team);
                let mut hero = HeroState::at_spawn(id, pick, team, map);
                let space = map.spawn_heading(team).cross(Vec3::Y);
                let offset = [0.0, -1.6, 1.6, -3.2, 3.2][slot];
                hero.spawn = map.move_capsule(hero.spawn, space * offset, false, false);
                hero.position = hero.spawn;
                hero.previous_position = hero.spawn;
                state.other_heroes.insert(id, hero);
            }
        }
        state
    }

    pub fn squad_practice(hero: HeroId) -> Self {
        Self::squad_practice_with_seed(hero, RandomSeed::default_for_match())
    }

    pub fn squad_practice_with_seed(hero: HeroId, seed: RandomSeed) -> Self {
        let allies = [
            hero,
            HeroId::Brann,
            HeroId::Ione,
            HeroId::Brann,
            HeroId::Sable,
        ];
        let mut game = Self::campaign_with_seed(allies, [HeroId::Sable; CAMPAIGN_TEAM_SIZE], seed);
        for role in TeamRole::ALL {
            game.give_control_to_bot(role.hero(Team::Gale));
        }
        game
    }

    pub fn player(&self) -> &HeroState {
        &self.hero
    }

    pub fn player_mut(&mut self) -> &mut HeroState {
        &mut self.hero
    }

    pub fn opponent(&self) -> &HeroState {
        &self.enemy
    }

    pub fn opponent_mut(&mut self) -> &mut HeroState {
        &mut self.enemy
    }

    pub fn heroes(&self) -> impl Iterator<Item = &HeroState> + Clone {
        [&self.hero, &self.enemy]
            .into_iter()
            .chain(self.other_heroes.values())
    }

    pub(crate) fn heroes_mut(&mut self) -> impl Iterator<Item = &mut HeroState> {
        [&mut self.hero, &mut self.enemy]
            .into_iter()
            .chain(self.other_heroes.values_mut())
    }

    pub fn hero_instance(&self, id: HeroInstanceId) -> Option<&HeroState> {
        if self.hero.instance == id {
            Some(&self.hero)
        } else if self.enemy.instance == id {
            Some(&self.enemy)
        } else {
            self.other_heroes.get(id)
        }
    }

    pub(crate) fn hero_instance_mut(&mut self, id: HeroInstanceId) -> Option<&mut HeroState> {
        if self.hero.instance == id {
            Some(&mut self.hero)
        } else if self.enemy.instance == id {
            Some(&mut self.enemy)
        } else {
            self.other_heroes.get_mut(id)
        }
    }

    pub(crate) fn remember_positions(&mut self) {
        for hero in self.heroes_mut() {
            hero.previous_position = hero.position;
        }
        self.waves.remember_positions();
        self.jungle.remember_positions();
    }

    pub fn tick(&mut self, dt: f32) {
        self.events.clear();
        self.remember_positions();
        self.tick_simulation(dt);
    }

    pub(crate) fn tick_simulation(&mut self, dt: f32) {
        if self.outcome != MatchOutcome::InProgress {
            return;
        }
        self.time += dt;
        self.advance_folding_screens(dt);
        self.advance_contested_pushes();
        self.advance_gates(dt);
        self.advance_terrain_impulses(dt);
        self.advance_wind_lifts(dt);
        self.advance_body_dashes(dt);
        self.advance_dual_bridge_override(dt);
        self.advance_boss_pit_phase();
        self.step_kestral(dt);
        self.tick_passives();
        if let Some(before) = self.map.cover_heights() {
            self.map.update_cover(self.time, None);
            let after = self.map.cover_heights().expect("moving Arena cover");
            let cover = self.map.cover();
            for hero in [&mut self.hero, &mut self.enemy]
                .into_iter()
                .chain(self.other_heroes.values_mut())
            {
                if before != after || hero.cover_ride.is_some() {
                    modes::arena::cover::move_rider(hero, cover, &before, &after, dt);
                }
            }
        }
        let was_open = self.anchor.is_open();
        let terrain = self.map.clone();
        let arena_site = self.arena.as_ref().and(terrain.arena_site());
        for hero in self.heroes_mut() {
            hero.tick_vitals(dt, hero.healing_center(&terrain));
        }
        self.advance_hero_channels(dt);
        if self.map.anchor_site().is_some() {
            self.anchor.update(
                dt,
                &self.map,
                [&self.hero, &self.enemy]
                    .into_iter()
                    .chain(self.other_heroes.values()),
                &mut self.events,
            );
        }
        let wave = {
            let mut hero_slots =
                hero_slots_mut(&mut self.hero, &mut self.enemy, &mut self.other_heroes);
            self.waves.advance(
                dt,
                &self.map,
                &mut hero_slots,
                &mut self.events,
                &mut self.towers,
                &mut self.pushable_walls,
                self.anchor.is_open(),
            )
        };
        if !self.core_is_protected(Team::Tide) {
            self.tide_core = (self.tide_core - wave.tide_core).max(0.0);
        }
        if !self.core_is_protected(Team::Gale) {
            self.gale_core = (self.gale_core - wave.gale_core).max(0.0);
        }
        self.run_bot_commands(dt);
        self.advance_wind_ribbons(dt);
        self.advance_bolts(dt);
        self.advance_zones(dt);
        self.advance_delivery_zones(dt);
        self.advance_shockwaves(dt);
        self.advance_basic_attack(self.hero.instance, dt);
        self.advance_cast_for(self.hero.instance, dt);
        for tower in &mut self.towers {
            let charging = tower.attack_telegraph().is_some();
            if let Some(bolt) = tower.shoot(
                dt,
                &self.map,
                [&self.hero, &self.enemy]
                    .into_iter()
                    .chain(self.other_heroes.values()),
                &self.waves.units,
            ) {
                self.bolts.push(bolt);
            } else if charging && tower.attack_telegraph().is_none() {
                self.events.push(SimEvent::AttackCanceled {
                    source: tower.combatant(),
                });
            }
        }
        self.advance_basic_attack(self.enemy.instance, dt);
        self.advance_cast_for(self.enemy.instance, dt);
        let mut other_ids = [None; SEAT_COUNT];
        for (slot, (id, _)) in self.other_heroes.iter().enumerate() {
            other_ids[slot] = Some(id);
        }
        for id in other_ids.into_iter().flatten() {
            self.advance_basic_attack(id, dt);
            self.advance_cast_for(id, dt);
        }
        self.jungle.record_damage_from_events(&self.events);
        self.advance_jungle(dt);
        self.award_defeat_xp();
        if let Some(site) = arena_site {
            self.award_passive_xp(site.passive_xp_per_second * dt);
        }
        self.record_hero_stats();
        self.resolve_wave_retaliation(0);
        let mut gate_scores = Vec::new();
        self.waves.units.retain(|unit| {
            if !unit.is_alive() {
                return false;
            }
            if self.arena.is_some()
                && self.map.arena_site().is_some_and(|arena| {
                    arena.at_gate(
                        unit.team.opponent(),
                        unit.position - Vec3::Y * MINION_RADIUS,
                    )
                })
            {
                gate_scores.push(ArenaScoreEvent::MinionAtGate {
                    id: unit.id(),
                    team: unit.team,
                });
                return false;
            }
            true
        });
        let map = &*terrain;
        let enemy_id = self.enemy.instance;
        if self.respawn_hero(enemy_id) {
            self.enemy.face(map.spawn_heading(self.enemy.team));
            self.enemy.aim_direction = self.enemy.facing;
            self.enemy.aim_position = None;
            if let Some(bot) = self.bots.get_mut(enemy_id) {
                bot.reset_on_respawn();
            }
            self.events.push(SimEvent::HeroRespawned(self.enemy.team));
        }
        let hero_id = self.hero.instance;
        if self.respawn_hero(hero_id) {
            if let Some(bot) = self.bots.get_mut(hero_id) {
                bot.reset_on_respawn();
            }
            self.events.push(SimEvent::HeroRespawned(self.hero.team));
        }
        for id in other_ids.into_iter().flatten() {
            if self.respawn_hero(id) {
                let team = {
                    let hero = self.other_heroes.get_mut(id).expect("respawned hero");
                    hero.face(map.spawn_heading(hero.team));
                    hero.aim_direction = hero.facing;
                    hero.aim_position = None;
                    hero.team
                };
                if let Some(bot) = self.bots.get_mut(id) {
                    bot.reset_on_respawn();
                }
                self.events.push(SimEvent::HeroRespawned(team));
            }
        }
        for id in self
            .bolts
            .iter_mut()
            .map(|bolt| &mut bolt.id)
            .chain(self.zones.iter_mut().map(|zone| &mut zone.id))
            .chain(self.delivery_zones.iter_mut().map(|zone| &mut zone.id))
            .chain(self.tempest_moorings.iter_mut().map(|zone| &mut zone.id))
            .chain(self.shockwaves.iter_mut().map(|wave| &mut wave.id))
            .filter(|id| **id == 0)
        {
            *id = self.next_effect_id;
            self.next_effect_id += 1;
        }
        self.record_bush_visibility();
        let barge_score = self
            .barge
            .as_mut()
            .zip(arena_site)
            .and_then(|(barge, site)| {
                barge.tick(
                    self.time,
                    dt,
                    site,
                    [&self.hero, &self.enemy]
                        .into_iter()
                        .chain(self.other_heroes.values()),
                )
            });
        if let Some(arena) = &mut self.arena {
            self.outcome = arena.resolve_tick(
                self.events
                    .iter()
                    .filter_map(|event| match event {
                        SimEvent::Death(death) => Some(ArenaScoreEvent::Defeat(*death)),
                        _ => None,
                    })
                    .chain(gate_scores)
                    .chain(barge_score),
            );
        } else {
            self.outcome = modes::campaign::victory(self.tide_core, self.gale_core);
            self.record_objectives(was_open);
        }
    }

    pub(crate) fn record_hero_stats(&mut self) {
        for index in 0..self.events.len() {
            match self.events[index] {
                SimEvent::Damage(damage) => self.remember_assist_damage(damage),
                SimEvent::Death(death) => self.record_defeat(death),
                _ => {}
            }
        }
    }

    fn remember_assist_damage(&mut self, damage: Damage) {
        let (
            Combatant::Hero {
                id: attacker, team, ..
            },
            Combatant::Hero {
                id: victim,
                team: victim_team,
                ..
            },
        ) = (damage.source, damage.target)
        else {
            return;
        };
        let now = self.time;
        if team != victim_team
            && damage.amount > 0.0
            && let Some(hero) = self.hero_instance_mut(victim)
            && let Some(credit) = hero.recent_attackers.get_mut(usize::from(attacker.0))
        {
            *credit = Some(now);
        }
    }

    pub(crate) fn record_defeat(&mut self, death: Death) {
        const ASSIST_WINDOW_SECONDS: f32 = 10.0;
        let pvp_killer = match death.killer {
            Combatant::Hero { id, team, .. } => Some((id, team)),
            _ => None,
        };
        let mut transferred_buffs = Vec::new();
        let recent_attackers = match death.victim {
            Combatant::Hero {
                id,
                team: victim_team,
                ..
            } => self.hero_instance_mut(id).map(|hero| {
                hero.stats.deaths += 1;
                if let Some((killer_id, killer_team)) = pvp_killer
                    && killer_team != victim_team
                {
                    transferred_buffs = bodies::neutral::transfer_camp_buffs_on_pvp_kill(
                        hero,
                        killer_id,
                        killer_team,
                    );
                } else {
                    // Always clear camp buffs on non-PvP executions (neutrals/towers)
                    // so dead heroes do not retain/replicate active buffs until respawn.
                    hero.statuses
                        .retain(|status| !matches!(status, StatusEffect::CampBuff { .. }));
                }
                std::mem::take(&mut hero.recent_attackers)
            }),
            _ => None,
        };
        let Some((killer, team)) = pvp_killer else {
            return;
        };
        if death.victim.team_opt() == Some(team) {
            return;
        }
        for (kind, duration_s) in transferred_buffs {
            if let Some(killer_hero) = self.hero_instance_mut(killer)
                && killer_hero.is_alive()
            {
                killer_hero.grant_camp_buff(kind, duration_s);
                self.events.push(SimEvent::CampBuffGranted {
                    hero: killer,
                    team,
                    kind,
                    duration_s,
                    transferred: true,
                });
            }
        }
        let Some(hero) = self.hero_instance_mut(killer) else {
            return;
        };
        match death.victim {
            Combatant::Hero { .. } => hero.stats.kills += 1,
            Combatant::Minion { .. } | Combatant::Neutral { .. } => hero.stats.minion_kills += 1,
            _ => {}
        }
        if let Combatant::Hero { id: victim, .. } = death.victim
            && let Some(contributions) = recent_attackers
        {
            let earliest = self.time - ASSIST_WINDOW_SECONDS;
            let mut participants = [killer; CAMPAIGN_TEAM_SIZE];
            let mut count = 1;
            for role in TeamRole::ALL {
                let contributor = role.hero(team);
                if contributor != killer
                    && contributions[usize::from(contributor.0)].is_some_and(|at| at >= earliest)
                    && let Some(hero) = self.hero_instance_mut(contributor)
                {
                    hero.stats.assists += 1;
                    participants[count] = contributor;
                    count += 1;
                    self.events.push(SimEvent::AssistCredited {
                        killer,
                        assistant: contributor,
                    });
                }
            }
            self.combat_relationships
                .record_takedown(killer, victim, &participants[..count]);
        }
    }

    pub fn can_scout_hero(&self, team: Team, subject: &(impl Player + ?Sized)) -> bool {
        const SCOUT_RANGE: f32 = 24.0;
        if subject.is_friend_of(team)
            || subject.statuses().iter().any(|status| matches!(status, StatusEffect::Revealed { to, remaining } if *to == team && *remaining > 0.0))
        {
            return true;
        }
        let bush = concealment_bushes(&self.map).find(|bush| bush.contains(subject.position()));
        self.heroes().any(|ally| {
            ally.is_friend_of(team)
                && ally.is_alive()
                && ally.position().distance_squared(subject.position()) <= SCOUT_RANGE * SCOUT_RANGE
                && bush.is_none_or(|bush| bush.contains(ally.position()))
        })
    }

    /// A concealed enemy is hidden unless a teammate shares the bush or a reveal applies.
    pub fn hero_hidden_in_bush(&self, team: Team, hero: &HeroState) -> bool {
        hero.hidden_from_viewer
            || (!hero.is_friend_of(team)
                && concealment_bushes(&self.map).any(|bush| bush.contains(hero.position))
                && !self.can_scout_hero(team, hero))
    }

    pub(crate) fn alloc_effect_id(&mut self) -> u32 {
        let id = self.next_effect_id;
        self.next_effect_id += 1;
        id
    }

    pub(crate) fn record_bush_visibility(&mut self) {
        let mut observed = SeatMap::default();
        for hero in self.heroes() {
            observed.insert(
                hero.instance,
                hero.is_alive() && self.hero_hidden_in_bush(hero.team.opponent(), hero),
            );
        }
        for (id, &hidden) in observed.iter() {
            if self
                .bush_visibility
                .get(id)
                .is_some_and(|&prev| prev != hidden)
            {
                self.events.push(SimEvent::BushVisibility { hidden });
            }
        }
        self.bush_visibility = observed;
    }

    /// All ground-placed areas (placed zones, delivery banners, and tempest moorings).
    pub fn ground_areas(&self) -> impl Iterator<Item = &dyn GroundArea> {
        self.zones
            .iter()
            .map(|zone| zone as &dyn GroundArea)
            .chain(
                self.delivery_zones
                    .iter()
                    .map(|zone| zone as &dyn GroundArea),
            )
            .chain(
                self.tempest_moorings
                    .iter()
                    .map(|zone| zone as &dyn GroundArea),
            )
    }

    /// A ground area is visible to `team` when a living teammate has nearby unobstructed sight.
    pub fn can_scout_ground_area(&self, team: Team, area: &dyn GroundArea) -> bool {
        self.can_scout_point(team, area.center() + Vec3::Y, None)
    }

    /// A screen is visible only while at least one living teammate has nearby sight.
    pub fn can_scout_screen(&self, team: Team, wall: &PushableWall) -> bool {
        if wall.folding_screen().is_none() {
            return true;
        }
        self.can_scout_point(
            team,
            Vec3::from_array(wall.bounds().center),
            Some(wall.id()),
        )
    }

    /// A route is visible when a teammate can see an end or its middle.
    pub fn can_scout_wind_ribbon(&self, team: Team, ribbon: &WindRibbon) -> bool {
        [ribbon.start, ribbon.start.lerp(ribbon.end, 0.5), ribbon.end]
            .into_iter()
            .any(|point| self.can_scout_point(team, point, None))
    }

    /// Living and dead heroes that are not currently concealed from `viewer` in a bush.
    pub fn visible_heroes(&self, viewer: Team) -> impl Iterator<Item = &HeroState> + Clone {
        self.heroes()
            .filter(move |hero| !self.hero_hidden_in_bush(viewer, hero))
    }

    /// True when at least one living hero on `team` has nearby unobstructed sight to `target`.
    pub fn can_scout_point_for_team(&self, team: Team, target: Vec3) -> bool {
        self.can_scout_point(team, target, None)
    }

    pub(crate) fn can_scout_point(
        &self,
        team: Team,
        target: Vec3,
        ignored_wall: Option<u32>,
    ) -> bool {
        self.heroes().any(|ally| {
            ally.team == team
                && ally.is_alive()
                && ally.position.distance_squared(target) <= 24.0_f32.powi(2)
                && self
                    .map
                    .sphere_cast_with_bridges(
                        ally.position.to_array(),
                        target.to_array(),
                        0.01,
                        self.shortcut_active(),
                        self.secondary_shortcut_active(),
                    )
                    .is_none()
                && self
                    .pushable_walls
                    .iter()
                    .filter(|other| Some(other.id()) != ignored_wall)
                    .all(|other| other.sphere_cast(ally.position, target, 0.01).is_none())
        })
    }

    pub fn basic_windup(&self, team: Team, seconds_before_tick: f32) -> Option<BasicWindupView> {
        let attack = if team == self.hero.team {
            self.hero.pending_attack.as_ref()
        } else {
            self.enemy.pending_attack.as_ref()
        }?;
        Some(BasicWindupView {
            direction: attack.direction,
            progress: commands::ActionWindup::progress(attack, -seconds_before_tick.max(0.0)),
        })
    }

    /// Apply crowd control to a hero, interrupting channels if required and emitting
    /// [`SimEvent::CrowdControlApplied`] (and [`SimEvent::ChannelInterrupted`]) on success.
    pub fn apply_cc_to_hero(
        &mut self,
        source: Combatant,
        target_id: HeroInstanceId,
        kind: CcKind,
        base_duration: f32,
    ) -> CcOutcome {
        let mut events = std::mem::take(&mut self.events);
        let outcome = self
            .hero_instance_mut(target_id)
            .map_or(CcOutcome::IgnoredWeaker, |target| {
                target.apply_cc_with_events(source, kind, base_duration, &mut events)
            });
        self.events = events;
        outcome
    }

    /// Cleanse crowd control from a hero matching `filter` and emit
    /// [`SimEvent::CrowdControlCleansed`] when at least one effect was removed.
    pub fn cleanse_hero(&mut self, target_id: HeroInstanceId, filter: CleanseFilter) -> usize {
        let Some(target) = self.hero_instance_mut(target_id) else {
            return 0;
        };
        let target_combatant = target.combatant();
        let removed = target.cleanse(filter);
        if removed > 0 {
            self.events.push(SimEvent::CrowdControlCleansed {
                target: target_combatant,
                filter,
                removed,
            });
        }
        removed
    }

    /// Start an interruptible [`ActiveChannel`] on `id`.
    pub fn start_hero_channel(&mut self, id: HeroInstanceId, channel: ActiveChannel) -> bool {
        self.hero_instance_mut(id)
            .is_some_and(|hero| hero.start_channel(channel))
    }

    fn advance_hero_channels(&mut self, dt: f32) {
        let mut completed = Vec::new();
        for hero in self.heroes_mut() {
            if !hero.is_alive() {
                hero.active_channel = None;
                continue;
            }
            let Some(channel) = hero.active_channel.as_mut() else {
                continue;
            };
            if channel.advance(dt) {
                let kind = channel.kind();
                hero.active_channel = None;
                completed.push((hero.instance, kind));
            }
        }
        for (hero, kind) in completed {
            self.events.push(SimEvent::ChannelCompleted { hero, kind });
        }
    }

    pub(crate) fn advance_basic_attack(&mut self, id: HeroInstanceId, dt: f32) {
        let actor = self.hero_instance_mut(id).expect("active hero");
        if !actor.is_alive() || actor.cc_mask().blocks_attacks() {
            if actor.pending_attack.take().is_some() {
                let source = actor.combatant();
                self.events.push(SimEvent::AttackCanceled { source });
            }
            return;
        }
        if let Some(attack) = AttackWindup::advance(&mut actor.pending_attack, dt) {
            let direction = if actor.definition.id.kit().attack_style() == AttackStyle::Melee {
                attack.direction
            } else {
                Bolt::direction_to(actor.position, attack.point, attack.direction)
            };
            self.release_attack(id, direction);
        }
    }

    pub(crate) fn release_attack(&mut self, id: HeroInstanceId, direction: Vec3) {
        let shortcut_active = self.shortcut_active();
        let secondary_shortcut_active = self.secondary_shortcut_active();
        let attacker = self.hero_instance(id).expect("active hero");
        let team = attacker.team;
        let origin = attacker.position;
        let killer = attacker.combatant();
        let range = attacker.definition.attack_range;
        let damage = attacker.effective_stats().attack_damage;
        let is_pip = attacker.definition.id == HeroId::Pip;
        let attacker_id_kind = attacker.definition.id;
        let is_melee = attacker.definition.id.kit().attack_style() == AttackStyle::Melee;
        let bolt = (!is_melee).then(|| Bolt::basic(attacker, direction));
        self.events.push(SimEvent::AttackReleased {
            source: killer,
            position: origin,
        });
        if let Some(mut bolt) = bolt {
            if is_pip {
                let priority = self
                    .hero_instance_mut(id)
                    .expect("active hero")
                    .pip_streak_mut()
                    .is_some_and(DeliveryStreak::take_priority);
                bolt.delivery = Some(if priority {
                    DeliveryShot::Priority
                } else {
                    DeliveryShot::Basic
                });
                if priority {
                    bolt.damage *= 1.5;
                    self.events.push(SimEvent::PriorityParcel {
                        owner: id,
                        position: origin,
                        transition: DeliveryTransition::Fired,
                    });
                }
            } else if attacker_id_kind == HeroId::Ione
                && self
                    .hero_instance(id)
                    .is_some_and(|hero| hero.is_in_own_zone(self, SkillId::IoneStaticCharge))
            {
                bolt.speed *= 1.35;
            }
            let now = self.time;
            let twin_ready = attacker_id_kind == HeroId::Sable
                && self
                    .hero_instance_mut(id)
                    .and_then(|hero| hero.sable_state_mut())
                    .is_some_and(|state| {
                        let ready = state.twin_shot_until >= now;
                        state.twin_shot_until = 0.0;
                        ready
                    });
            if twin_ready {
                let mut trailing =
                    Bolt::basic(self.hero_instance(id).expect("active hero"), direction);
                trailing.damage *= 0.45;
                let flat_dir = direction.with_y(0.0).normalize_or_zero();
                let right = flat_dir.cross(Vec3::Y).normalize_or_zero();
                // Offset forward and laterally to Sable's bow side so it never spawns behind her back.
                trailing.position += flat_dir * 0.35 + right * 0.24;
                self.bolts.push(trailing);
                self.events.push(SimEvent::PassiveTriggered {
                    owner: id,
                    kind: PassiveTriggerKind::SableTwinRigFired,
                    position: origin,
                });
            }
            self.bolts.push(bolt);
            return;
        }

        let minions = self
            .waves
            .units
            .iter()
            .enumerate()
            .filter(|(_, unit)| Damageable::can_be_damaged_by(*unit, team))
            .map(|(i, unit)| (BasicTarget::Minion(i), unit.position));
        let neutrals = self
            .jungle
            .units()
            .into_iter()
            .filter(|unit| Damageable::can_be_damaged_by(*unit, team))
            .map(|unit| (BasicTarget::Neutral(unit.id), unit.position));
        let heroes = self
            .heroes()
            .filter(|hero| Damageable::can_be_damaged_by(*hero, team))
            .map(|hero| (BasicTarget::Hero(hero.instance), hero.position));
        let core = (
            BasicTarget::Core,
            self.map.core_position(team.opponent()) + Vec3::Y * CORE_RADIUS,
        );
        let towers = self
            .towers
            .iter()
            .enumerate()
            .filter(|(_, tower)| Damageable::can_be_damaged_by(*tower, team))
            .map(|(i, tower)| (BasicTarget::Tower(i), tower.position));
        let barge = self
            .barge
            .as_ref()
            .and_then(|barge| barge.body.as_ref())
            .filter(|body| Damageable::can_be_damaged_by(*body, team))
            .map(|body| (BasicTarget::Barge, body.position));
        let campaign_barge = self
            .jungle
            .campaign_barge
            .as_ref()
            .filter(|barge| Damageable::can_be_damaged_by(&barge.body, team))
            .map(|barge| (BasicTarget::CampaignBarge, barge.body.position));
        let screens = self
            .pushable_walls
            .iter()
            .enumerate()
            .filter(|(_, wall)| Damageable::can_be_damaged_by(*wall, team))
            .map(|(index, wall)| {
                (
                    BasicTarget::Screen(index),
                    Damageable::target_hurtbox(wall).position,
                )
            });
        let banners = self
            .delivery_zones
            .iter()
            .enumerate()
            .filter(|(_, zone)| Damageable::can_be_damaged_by(*zone, team))
            .map(|(index, zone)| {
                (
                    BasicTarget::Banner(index),
                    Damageable::target_hurtbox(zone).position,
                )
            });
        let moorings = self
            .tempest_moorings
            .iter()
            .enumerate()
            .filter(|(_, zone)| Damageable::can_be_damaged_by(*zone, team))
            .map(|(index, zone)| {
                (
                    BasicTarget::Mooring(index),
                    Damageable::target_hurtbox(zone).position,
                )
            });
        let target = heroes
            .chain(minions)
            .chain(neutrals)
            .chain(towers)
            .chain(barge)
            .chain(campaign_barge)
            .chain(screens)
            .chain(banners)
            .chain(moorings)
            .chain(self.arena.is_none().then_some(core))
            .filter_map(|(target, position)| {
                let offset = position - origin;
                let distance = offset.length();
                let bonus_reach = match target {
                    BasicTarget::Neutral(neutral_id) => self
                        .jungle
                        .find_unit(neutral_id)
                        .map_or(0.0, |u| (u.radius() - MINION_RADIUS).max(0.0)),
                    _ => 0.0,
                };
                (distance <= range + bonus_reach
                    && offset.normalize_or_zero().dot(direction) >= 0.35)
                    .then_some((target, position, distance))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2));
        if let Some((target, position, _)) = target {
            let terrain_contact = self.map.sphere_cast_with_bridges(
                origin.to_array(),
                position.to_array(),
                0.02,
                shortcut_active,
                secondary_shortcut_active,
            );
            let wall_contact = self
                .pushable_walls
                .iter()
                .enumerate()
                .filter(
                    |(index, _)| !matches!(target, BasicTarget::Screen(target) if target == *index),
                )
                .filter_map(|(_, wall)| wall.sphere_cast(origin, position, 0.02))
                .min_by(f32::total_cmp);
            if let Some(contact) = terrain_contact
                .into_iter()
                .chain(wall_contact)
                .min_by(f32::total_cmp)
            {
                self.events.push(AttackResolution::event(
                    killer,
                    AttackOutcome::Blocked,
                    origin.lerp(position, contact),
                ));
                return;
            }
            let mark = match target {
                BasicTarget::Hero(id) => self
                    .hero_instance(id)
                    .and_then(|hero| melee_surface_mark(hero, origin, position)),
                BasicTarget::Minion(index) => {
                    melee_surface_mark(&self.waves.units[index], origin, position)
                }
                BasicTarget::Neutral(neutral_id) => self
                    .jungle
                    .find_unit(neutral_id)
                    .and_then(|unit| melee_surface_mark(unit, origin, position)),
                BasicTarget::Tower(index) => {
                    melee_surface_mark(&self.towers[index], origin, position)
                }
                BasicTarget::Barge => self
                    .barge
                    .as_ref()
                    .and_then(|barge| barge.body.as_ref())
                    .and_then(|body| melee_surface_mark(body, origin, position)),
                BasicTarget::CampaignBarge => self
                    .jungle
                    .campaign_barge
                    .as_ref()
                    .and_then(|barge| melee_surface_mark(&barge.body, origin, position)),
                BasicTarget::Screen(index) => self.pushable_walls[index]
                    .sphere_contact(origin, position, 0.02)
                    .map(|(fraction, normal)| {
                        (
                            ImpactMarkTarget::Movable(self.pushable_walls[index].id()),
                            origin.lerp(position, fraction) - normal * 0.02,
                            normal,
                        )
                    }),
                BasicTarget::Core => unit_hit_fraction_radius(
                    origin,
                    position,
                    position,
                    position,
                    CORE_RADIUS,
                    0.02,
                )
                .and_then(|fraction| {
                    let center = origin.lerp(position, fraction);
                    let normal = (center - position).try_normalize()?;
                    Some((
                        ImpactMarkTarget::Core(team.opponent()),
                        center - normal * 0.02,
                        normal,
                    ))
                }),
                BasicTarget::Banner(index) => unit_hit_fraction_radius(
                    origin,
                    position,
                    position,
                    position,
                    DELIVERY_BANNER_RADIUS,
                    0.02,
                )
                .and_then(|fraction| {
                    let center = origin.lerp(position, fraction);
                    let normal = (center - position).try_normalize()?;
                    Some((
                        ImpactMarkTarget::Banner(u32::from(self.delivery_zones[index].owner.0)),
                        center - normal * 0.02,
                        normal,
                    ))
                }),
                BasicTarget::Mooring(index) => unit_hit_fraction_radius(
                    origin,
                    position,
                    position,
                    position,
                    MOORING_CAPSTAN_RADIUS,
                    0.02,
                )
                .and_then(|fraction| {
                    let center = origin.lerp(position, fraction);
                    let normal = (center - position).try_normalize()?;
                    Some((
                        ImpactMarkTarget::Banner(u32::from(self.tempest_moorings[index].owner.0)),
                        center - normal * 0.02,
                        normal,
                    ))
                }),
            };
            if let Some((target, point, normal)) = mark {
                self.events.push(SimEvent::ImpactMark {
                    source: killer,
                    target,
                    point,
                    normal,
                    tick_fraction: 1.0,
                });
            }
            let has_reef_might = self
                .hero_instance(id)
                .is_some_and(|hero| hero.has_camp_buff(CampBuffKind::ReefMight));
            match target {
                BasicTarget::Hero(id) => {
                    let mut events = std::mem::take(&mut self.events);
                    let victim = self.hero_instance_mut(id).expect("melee target");
                    victim.receive_hit(killer, damage, &mut events);
                    if has_reef_might {
                        victim.apply_cc_with_events(
                            killer,
                            CcKind::Slow { multiplier: 0.80 },
                            1.5,
                            &mut events,
                        );
                    }
                    self.events = events;
                }
                BasicTarget::Minion(i) => {
                    self.waves.units[i].receive_hit(killer, damage, &mut self.events);
                    if has_reef_might {
                        self.waves.units[i].apply_slow(0.80, 1.5);
                    }
                }
                BasicTarget::Neutral(neutral_id) => {
                    if let Some(unit) = self.jungle.unit_mut(neutral_id) {
                        unit.receive_hit(killer, damage, &mut self.events);
                        if has_reef_might {
                            unit.apply_slow(0.80, 1.5);
                        }
                    }
                }
                BasicTarget::Tower(i) => {
                    self.towers[i].receive_hit(killer, damage, &mut self.events)
                }
                BasicTarget::Barge => self
                    .barge
                    .as_mut()
                    .unwrap()
                    .body
                    .as_mut()
                    .unwrap()
                    .receive_hit(killer, damage, &mut self.events),
                BasicTarget::CampaignBarge => {
                    if let Some(barge) = &mut self.jungle.campaign_barge {
                        barge.body.receive_hit(killer, damage, &mut self.events);
                    }
                }
                BasicTarget::Core => {
                    if self.core_is_protected(team.opponent()) {
                        self.events.push(AttackResolution::event(
                            killer,
                            AttackOutcome::Blocked,
                            position,
                        ));
                        return;
                    }
                    let health = if team == Team::Tide {
                        &mut self.gale_core
                    } else {
                        &mut self.tide_core
                    };
                    *health = (*health - damage).max(0.0);
                }
                BasicTarget::Screen(index) => {
                    if Damageable::apply_damage(&mut self.pushable_walls[index], team, damage) > 0.0
                        && self.pushable_walls[index]
                            .folding_screen()
                            .is_some_and(|screen| screen.health == 0.0)
                    {
                        self.events
                            .push(SimEvent::FoldingScreen(ScreenTransition::Destroyed));
                    }
                }
                BasicTarget::Banner(index) => {
                    damage_deployed_zone(
                        &mut self.delivery_zones,
                        index,
                        team,
                        damage,
                        &mut self.events,
                    );
                }
                BasicTarget::Mooring(index) => {
                    damage_deployed_zone(
                        &mut self.tempest_moorings,
                        index,
                        team,
                        damage,
                        &mut self.events,
                    );
                }
            }
            let hit_hero = match target {
                BasicTarget::Hero(target_id) => Some(target_id),
                _ => None,
            };
            if let Some(target_id) = hit_hero {
                self.on_brann_hero_hit(id, target_id, true);
            }
            self.apply_kestral_melee_post_hit(id, hit_hero, direction);
            self.events.push(AttackResolution::event(
                killer,
                AttackOutcome::Hit,
                position,
            ));
        } else {
            self.events.push(AttackResolution::event(
                killer,
                AttackOutcome::Missed,
                origin,
            ));
        }
    }

    pub fn bolt_positions(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.bolts.iter().map(|bolt| bolt.position)
    }

    pub fn projectile_frames(&self) -> impl Iterator<Item = ProjectileFrame> + '_ {
        self.bolts
            .iter()
            .map(|bolt| ProjectileFrame {
                id: bolt.id,
                previous: bolt.previous.to_array(),
                position: bolt.position.to_array(),
                direction: bolt.direction.to_array(),
                team: bolt.team,
                kind: bolt.kind(),
            })
            .chain(self.replica_projectiles.iter().copied())
    }

    pub fn zones(&self) -> &[PlacedZone] {
        &self.zones
    }

    /// Return the last reachable ground point from a zone center toward its edge.
    pub fn zone_reach(&self, center: [f32; 3], edge: [f32; 3]) -> [f32; 3] {
        self.map
            .zone_reach_with_bridges(
                Vec3::from_array(center),
                Vec3::from_array(edge),
                self.shortcut_active(),
                self.secondary_shortcut_active(),
            )
            .to_array()
    }

    pub fn shockwaves(&self) -> &[Shockwave] {
        &self.shockwaves
    }

    pub(crate) fn advance_shockwaves(&mut self, dt: f32) {
        let bridge_open = self.shortcut_active();
        let secondary_bridge_open = self.secondary_shortcut_active();
        let mut heroes = hero_slots_mut(&mut self.hero, &mut self.enemy, &mut self.other_heroes);
        let mut neutrals: Vec<&mut NeutralUnit> = self
            .jungle
            .camps
            .iter_mut()
            .flat_map(|camp| camp.units.iter_mut())
            .collect();
        self.shockwaves.retain_mut(|wave| {
            wave.step(
                dt,
                &self.map,
                bridge_open,
                secondary_bridge_open,
                &mut heroes,
                &mut self.waves.units,
                &mut neutrals,
                &self.towers,
                &self.pushable_walls,
                self.barge.as_mut().and_then(|barge| barge.body.as_mut()),
                &mut self.delivery_zones,
                &mut self.events,
            );
            wave.radius < wave.max_radius
        });
    }

    pub(crate) fn strike_hostile_units(
        &mut self,
        killer: Combatant,
        ability: AbilityId,
        damage: f32,
        reaches: impl Fn(Hurtbox) -> bool,
    ) {
        let mut hit_heroes = Vec::new();
        for hero in [&mut self.hero, &mut self.enemy]
            .into_iter()
            .chain(self.other_heroes.values_mut())
            .filter(|hero| hero.team != killer.team() && hero.is_alive() && reaches(hero.hurtbox()))
        {
            hero.receive_ability_hit(killer, damage, ability, &mut self.events);
            hit_heroes.push(hero.instance);
            self.events.push(AttackResolution::event(
                killer,
                AttackOutcome::Hit,
                hero.position,
            ));
        }
        if let Combatant::Hero { id, hero, .. } = killer {
            for target_id in hit_heroes {
                match hero {
                    HeroId::Brann => self.on_brann_hero_hit(id, target_id, false),
                    HeroId::Ione => self.apply_ione_static(id, target_id, 1),
                    _ => {}
                }
            }
        }
        for unit in
            self.waves.units.iter_mut().filter(|unit| {
                unit.team != killer.team() && unit.is_alive() && reaches(unit.hurtbox())
            })
        {
            unit.receive_ability_hit(killer, damage, ability, &mut self.events);
            self.events.push(AttackResolution::event(
                killer,
                AttackOutcome::Hit,
                unit.position,
            ));
        }
        for camp in &mut self.jungle.camps {
            for unit in camp
                .units
                .iter_mut()
                .filter(|unit| unit.is_alive() && reaches(unit.hurtbox()))
            {
                unit.receive_ability_hit(killer, damage, ability, &mut self.events);
                self.events.push(AttackResolution::event(
                    killer,
                    AttackOutcome::Hit,
                    unit.position,
                ));
            }
        }
        self.delivery_zones.retain_mut(|zone| {
            let position = zone.banner_center();
            if zone.team != killer.team()
                && reaches(Hurtbox::from_team(
                    position,
                    DELIVERY_BANNER_RADIUS,
                    zone.team,
                ))
                && zone.damage(killer.team(), damage)
            {
                self.events.push(AttackResolution::event(
                    killer,
                    AttackOutcome::Hit,
                    position,
                ));
                if zone.health <= 0.0 {
                    self.events
                        .push(SimEvent::DeliveryZone(DeliveryZoneTransition::Destroyed));
                    return false;
                }
            }
            true
        });
        if let Some(body) = self.barge.as_mut().and_then(|barge| barge.body.as_mut())
            && body.team != killer.team()
            && body.is_alive()
            && reaches(body.hurtbox())
        {
            body.receive_ability_hit(killer, damage, ability, &mut self.events);
            self.events.push(AttackResolution::event(
                killer,
                AttackOutcome::Hit,
                body.position,
            ));
        }
    }

    pub(crate) fn advance_zones(&mut self, dt: f32) {
        let bridge = self.shortcut_active();
        let secondary_bridge = self.secondary_shortcut_active();
        let terrain = self.map.clone();
        let map = &*terrain;
        let mut zone_static_hits = Vec::new();
        self.zones.retain_mut(|zone| {
            let killer = zone.owner;
            if map
                .ground_point_with_bridges(zone.center, bridge, secondary_bridge)
                .is_none_or(|floor| (floor.y - zone.center.y).abs() > 0.04)
            {
                return false;
            }
            let active = dt.min(zone.remaining);
            zone.remaining -= active;
            zone.until_pulse -= active;
            let mut pulses = 0;
            while zone.until_pulse <= 0.0 {
                zone.until_pulse += 0.5;
                pulses += 1;
            }
            for _ in 0..pulses {
                for hero in [&mut self.hero, &mut self.enemy]
                    .into_iter()
                    .chain(self.other_heroes.values_mut())
                    .filter(|hero| {
                        hero.team != killer.team()
                            && hero.is_alive()
                            && zone.reaches_with_bridges(
                                map,
                                hero.position - Vec3::Y,
                                bridge,
                                secondary_bridge,
                            )
                    })
                {
                    if zone.kind == ZoneKind::Storm {
                        hero.receive_ability_hit(
                            killer,
                            zone.damage,
                            AbilityId::IoneStormZone,
                            &mut self.events,
                        );
                        if let Combatant::Hero {
                            id,
                            hero: HeroId::Ione,
                            ..
                        } = killer
                        {
                            zone_static_hits.push((id, hero.instance));
                        }
                    } else if matches!(
                        hero.apply_cc_with_events(
                            killer,
                            CcKind::Slow { multiplier: 0.45 },
                            0.6,
                            &mut self.events,
                        ),
                        CcOutcome::Applied { .. }
                    ) {
                        self.events
                            .push(SimEvent::AbilityControl(AbilityId::IoneGroundSlow));
                        if let Combatant::Hero {
                            id,
                            hero: HeroId::Ione,
                            ..
                        } = killer
                        {
                            zone_static_hits.push((id, hero.instance));
                        }
                    }
                }
                for unit in self.waves.units.iter_mut().filter(|unit| {
                    unit.team != killer.team()
                        && unit.is_alive()
                        && zone.reaches_with_bridges(
                            map,
                            unit.position - Vec3::Y * MINION_RADIUS,
                            bridge,
                            secondary_bridge,
                        )
                }) {
                    if zone.kind == ZoneKind::Storm {
                        unit.receive_ability_hit(
                            killer,
                            zone.damage,
                            AbilityId::IoneStormZone,
                            &mut self.events,
                        );
                    } else {
                        unit.apply_slow(0.45, 0.6);
                    }
                }
                for camp in &mut self.jungle.camps {
                    for unit in camp.units.iter_mut().filter(|unit| {
                        unit.is_alive()
                            && zone.reaches_with_bridges(
                                map,
                                unit.position - Vec3::Y * unit.radius(),
                                bridge,
                                secondary_bridge,
                            )
                    }) {
                        if zone.kind == ZoneKind::Storm {
                            unit.receive_ability_hit(
                                killer,
                                zone.damage,
                                AbilityId::IoneStormZone,
                                &mut self.events,
                            );
                        } else {
                            unit.apply_slow(0.45, 0.6);
                        }
                    }
                }
                if zone.kind == ZoneKind::Storm {
                    self.delivery_zones.retain_mut(|banner| {
                        if banner.team != killer.team()
                            && zone.reaches_with_bridges(
                                map,
                                banner.center,
                                bridge,
                                secondary_bridge,
                            )
                            && banner.damage(killer.team(), zone.damage)
                            && banner.health <= 0.0
                        {
                            self.events
                                .push(SimEvent::DeliveryZone(DeliveryZoneTransition::Destroyed));
                            return false;
                        }
                        true
                    });
                }
                if zone.kind == ZoneKind::Storm
                    && let Some(body) = self.barge.as_mut().and_then(|barge| barge.body.as_mut())
                    && body.team != killer.team()
                    && body.is_alive()
                    && zone.reaches_with_bridges(
                        map,
                        body.position - Vec3::Y * BARGE_RADIUS,
                        bridge,
                        secondary_bridge,
                    )
                {
                    body.receive_ability_hit(
                        killer,
                        zone.damage,
                        AbilityId::IoneStormZone,
                        &mut self.events,
                    );
                }
            }
            zone.remaining > 0.0
        });
        for (ione_id, target_id) in zone_static_hits {
            self.apply_ione_static(ione_id, target_id, 1);
        }
    }

    pub fn minions(&self) -> &[Minion] {
        &self.waves.units
    }

    pub fn minion(&self, id: u32) -> Option<&Minion> {
        let units = self.minions();
        let index = units.binary_search_by_key(&id, Minion::id).ok()?;
        Some(&units[index])
    }

    pub fn camps(&self) -> &[CampState] {
        &self.jungle.camps
    }

    pub fn neutrals(&self) -> Vec<&NeutralUnit> {
        self.jungle.units()
    }

    pub fn neutral(&self, id: u32) -> Option<&NeutralUnit> {
        self.jungle.find_unit(id)
    }

    pub fn camp_timers(&self) -> Vec<CampTimerView> {
        self.jungle.timers_for_team(self.time, Some(self.hero.team))
    }

    pub fn camp_timers_for_team(&self, viewer_team: Option<Team>) -> Vec<CampTimerView> {
        self.jungle.timers_for_team(self.time, viewer_team)
    }

    pub fn campaign_barge(&self) -> Option<&CampaignBarge> {
        if let Some(replica) = &self.jungle.replica_campaign_barge {
            return replica.as_ref();
        }
        self.jungle.campaign_barge.as_ref()
    }

    pub fn campaign_barge_mut(&mut self) -> Option<&mut CampaignBarge> {
        self.jungle.campaign_barge.as_mut()
    }

    /// Force spawn a neutral camp immediately (for tests and scripted practice drills).
    pub fn force_spawn_camp(&mut self, camp_id: CampId) -> bool {
        self.jungle.force_spawn_camp(camp_id, &self.map)
    }

    fn advance_jungle(&mut self, dt: f32) {
        if self.jungle.camps.is_empty() && self.jungle.campaign_barge.is_none() {
            return;
        }
        let bridge_open = self.primary_bridge_open();
        let outcome = {
            let mut hero_slots =
                hero_slots_mut(&mut self.hero, &mut self.enemy, &mut self.other_heroes);
            self.jungle.advance(
                self.time,
                dt,
                &self.map,
                bridge_open,
                &mut hero_slots,
                &mut self.towers,
                &self.pushable_walls,
                &mut self.events,
            )
        };
        if outcome.core_damage[0] > 0.0 && !self.core_is_protected(Team::Tide) {
            self.tide_core = (self.tide_core - outcome.core_damage[0]).max(0.0);
        }
        if outcome.core_damage[1] > 0.0 && !self.core_is_protected(Team::Gale) {
            self.gale_core = (self.gale_core - outcome.core_damage[1]).max(0.0);
        }
        for (hero_id, team, kind, duration_s) in outcome.hero_buffs {
            if let Some(hero) = self.hero_instance_mut(hero_id)
                && hero.is_alive()
            {
                hero.grant_camp_buff(kind, duration_s);
                self.events.push(SimEvent::CampBuffGranted {
                    hero: hero_id,
                    team,
                    kind,
                    duration_s,
                    transferred: false,
                });
            }
        }
        for (team, kind, duration_s) in outcome.team_buffs {
            let mut granted = Vec::new();
            for hero in self.heroes_mut() {
                if hero.team == team && hero.is_alive() {
                    hero.grant_camp_buff(kind, duration_s);
                    granted.push(hero.instance);
                }
            }
            for hero_id in granted {
                self.events.push(SimEvent::CampBuffGranted {
                    hero: hero_id,
                    team,
                    kind,
                    duration_s,
                    transferred: false,
                });
            }
        }
        if let Some(duration_s) = outcome.dual_bridge_override_s {
            self.trigger_dual_bridge_override(duration_s);
        }
        if let Some((team, pos, rules)) = outcome.summon_barge {
            self.jungle
                .spawn_campaign_barge(team, pos, rules, &self.map);
            self.notify_boss_pit_barge_summoned(team);
        }
    }

    pub fn bot_route(&self) -> impl Iterator<Item = Vec3> + '_ {
        std::iter::once(self.enemy.position).chain(
            self.bots
                .get(self.enemy.instance)
                .into_iter()
                .flat_map(bot::Bot::planned_points),
        )
    }

    pub fn towers(&self) -> &[Tower] {
        &self.towers
    }

    pub fn core_is_protected(&self, team: Team) -> bool {
        self.arena.is_some()
            || self.replica_core_protection.map_or_else(
                || core_protected(&self.towers, team),
                |protected| protected[usize::from(team == Team::Gale)],
            )
    }

    fn enemy_core_center(&self) -> Vec3 {
        self.map.core_position(self.hero.team.opponent()) + Vec3::Y * CORE_RADIUS
    }

    pub fn primary_bridge_open(&self) -> bool {
        self.anchor.is_open() || self.dual_bridge_override_active()
    }

    pub fn secondary_bridge_open(&self) -> bool {
        self.map.secondary_shortcut().is_some() && self.dual_bridge_override_active()
    }

    pub fn dual_bridge_override_remaining(&self) -> f32 {
        self.dual_bridge_override_remaining
    }

    pub fn dual_bridge_override_active(&self) -> bool {
        self.dual_bridge_override_remaining > 0.0
    }

    /// Force both primary and secondary Storm Bridges open with active tailwind haste
    /// (e.g., 45s override on Tempest Leviathan kill).
    pub fn trigger_dual_bridge_override(&mut self, duration_s: f32) {
        if !duration_s.is_finite() || duration_s <= 0.0 || self.map.anchor_site().is_none() {
            return;
        }
        let was_active = self.dual_bridge_override_remaining > 0.0;
        self.dual_bridge_override_remaining = self.dual_bridge_override_remaining.max(duration_s);
        if !was_active {
            self.events.push(SimEvent::DualBridgeOverride {
                active: true,
                duration_s: self.dual_bridge_override_remaining,
            });
        }
    }

    pub fn set_replica_dual_bridge_override(&mut self, remaining: f32) {
        if remaining.is_finite() && remaining >= 0.0 {
            self.dual_bridge_override_remaining = remaining;
        }
    }

    pub fn boss_pit_phase(&self) -> Option<BossPitPhase> {
        self.boss_pit_phase
    }

    /// Emit the boss-pit Storm Barge summon telemetry event (consumed by #36 Squall Herald kill).
    pub fn notify_boss_pit_barge_summoned(&mut self, team: Team) {
        self.events.push(SimEvent::BossPitBargeSummoned { team });
    }

    fn advance_dual_bridge_override(&mut self, dt: f32) {
        if self.dual_bridge_override_remaining > 0.0 {
            self.dual_bridge_override_remaining =
                (self.dual_bridge_override_remaining - dt).max(0.0);
            if self.dual_bridge_override_remaining <= 0.0 {
                self.events.push(SimEvent::DualBridgeOverride {
                    active: false,
                    duration_s: 0.0,
                });
            } else {
                // Active tailwind haste for heroes crossing either Storm Bridge during override.
                const TAILWIND_MULTIPLIER: f32 = 1.25;
                const TAILWIND_REFRESH_S: f32 = 0.25;
                let terrain = self.map.clone();
                for hero in self.heroes_mut() {
                    if hero.is_alive() && terrain.on_any_bridge(hero.position) {
                        if let Some(StatusEffect::Haste { remaining, .. }) =
                            hero.statuses.iter_mut().find(|status| {
                                matches!(
                                    status,
                                    StatusEffect::Haste { multiplier, .. }
                                        if (*multiplier - TAILWIND_MULTIPLIER).abs() < 0.001
                                )
                            })
                        {
                            *remaining = remaining.max(TAILWIND_REFRESH_S);
                        } else {
                            hero.statuses.push(StatusEffect::Haste {
                                multiplier: TAILWIND_MULTIPLIER,
                                remaining: TAILWIND_REFRESH_S,
                            });
                        }
                    }
                }
            }
        }
    }

    fn advance_boss_pit_phase(&mut self) {
        let Some(camp) = self.map.camps.iter().find(|camp| camp.evolution.is_some()) else {
            return;
        };
        let Some(evolution) = &camp.evolution else {
            return;
        };
        let target_phase = if self.time >= evolution.evolve_at_s {
            Some(BossPitPhase::TempestLeviathan)
        } else if self.time >= camp.initial_spawn_s {
            Some(BossPitPhase::SquallHerald)
        } else {
            None
        };
        if let Some(phase) = target_phase
            && self.boss_pit_phase != Some(phase)
        {
            self.boss_pit_phase = Some(phase);
            self.events.push(SimEvent::BossPitEvolved { phase });
        }
    }

    pub fn shortcut_active(&self) -> bool {
        self.map.anchor_site().is_some()
            && (self.primary_bridge_open()
                || self
                    .heroes()
                    .any(|hero| hero.is_alive() && self.map.on_bridge(hero.position)))
    }

    pub fn secondary_shortcut_active(&self) -> bool {
        self.map.secondary_shortcut().is_some()
            && (self.secondary_bridge_open()
                || self
                    .heroes()
                    .any(|hero| hero.is_alive() && self.map.on_secondary_bridge(hero.position)))
    }

    pub fn aim_point(&self, camera_origin: [f32; 3], ray_end: [f32; 3]) -> [f32; 3] {
        self.aim_contact(camera_origin, ray_end).point.to_array()
    }

    pub fn aim_contact(&self, camera_origin: [f32; 3], ray_end: [f32; 3]) -> AimContact {
        let start = Vec3::from_array(camera_origin);
        let end = Vec3::from_array(ray_end);
        let mut nearest = self
            .map
            .sphere_cast_with_bridges(
                camera_origin,
                ray_end,
                0.01,
                self.shortcut_active(),
                self.secondary_shortcut_active(),
            )
            .unwrap_or(1.0);
        let mut target = None;
        let mut consider = |hit: Option<f32>, vitals: TargetVitals| {
            if let Some(hit) = hit.filter(|&hit| hit < nearest) {
                nearest = hit;
                target = Some(vitals);
            }
        };
        let contact = |body: &dyn CombatBody| {
            body.swept_hit(self.hero.team, start, end, body.hurtbox().position, 1.0)
        };
        for hero in self.heroes().filter(|hero| hero.team != self.hero.team) {
            consider(
                contact(hero),
                TargetVitals {
                    kind: TargetKind::Hero(hero.instance),
                    health: hero.health,
                    max_health: hero.effective_stats().max_health,
                },
            );
        }
        for unit in &self.waves.units {
            consider(
                contact(unit),
                TargetVitals {
                    kind: TargetKind::Minion,
                    health: unit.health,
                    max_health: self.map.minion_health,
                },
            );
        }
        for unit in self.jungle.units() {
            consider(
                contact(unit),
                TargetVitals {
                    kind: TargetKind::Neutral(unit.kind),
                    health: unit.health,
                    max_health: unit.max_health,
                },
            );
        }
        if let Some(barge) = &self.jungle.campaign_barge {
            consider(
                contact(&barge.body),
                TargetVitals {
                    kind: TargetKind::Barge,
                    health: barge.body.health(),
                    max_health: barge.body.max_health,
                },
            );
        }
        for tower in &self.towers {
            consider(
                contact(tower),
                TargetVitals {
                    kind: TargetKind::Tower(tower.line),
                    health: tower.health,
                    max_health: towers::MAX_HEALTH,
                },
            );
        }
        if let Some(body) = self.arena_barge().and_then(modes::arena::Barge::from_view) {
            consider(
                contact(&body),
                TargetVitals {
                    kind: TargetKind::Barge,
                    health: body.health(),
                    max_health: body.max_health,
                },
            );
        }
        let core = self.enemy_core_center();
        let opposing_health = match self.hero.team {
            Team::Tide => self.gale_core,
            Team::Gale => self.tide_core,
        };
        if self.arena.is_none() && opposing_health > 0.0 {
            consider(
                unit_hit_fraction(start, end, core, core, CORE_RADIUS),
                TargetVitals {
                    kind: TargetKind::Core {
                        protected: self.core_is_protected(self.hero.team.opponent()),
                    },
                    health: opposing_health,
                    max_health: CORE_MAX_HEALTH,
                },
            );
        }
        AimContact {
            point: start.lerp(end, nearest),
            target,
        }
    }

    fn auto_rank_bot(&mut self, id: HeroInstanceId) {
        let Some(hero) = self.hero_instance(id) else {
            return;
        };
        let rank = hero
            .abilities()
            .filter(|(skill, _)| hero.can_rank_up(skill.id))
            .min_by_key(|(_, state)| state.rank)
            .map(|(skill, _)| skill.id);
        if let Some(ability) = rank {
            self.rank_up_for(id, ability);
        }
    }

    fn run_bot_commands(&mut self, dt: f32) {
        let mut bots = std::mem::take(&mut self.bots);
        for (id, bot) in bots.iter_mut() {
            self.auto_rank_bot(id);
            let Some(hero) = self.hero_instance(id) else {
                continue;
            };
            let Some(target) = self
                .heroes()
                .filter(|opponent| opponent.is_foe_of(hero.team()))
                .min_by(|a, b| {
                    b.is_alive().cmp(&a.is_alive()).then_with(|| {
                        a.position
                            .distance_squared(hero.position)
                            .total_cmp(&b.position.distance_squared(hero.position))
                    })
                })
            else {
                continue;
            };
            let order = bot.decide(
                self.time,
                &self.map,
                self.anchor,
                [hero, target],
                bot::Field {
                    minions: &self.waves.units,
                    towers: &self.towers,
                    barge: self.arena_barge(),
                },
            );
            self.apply_bot_order(id, order, dt);
        }
        self.bots = bots;
    }

    pub fn take_control_from_bot(&mut self, id: HeroInstanceId) -> bool {
        self.bots.remove(id).is_some()
    }

    pub fn give_control_to_bot(&mut self, id: HeroInstanceId) {
        if self.hero_instance(id).is_some() && !self.bots.contains(id) {
            self.bots.insert(
                id,
                bot::Bot::with_seed(self.random_seed.derive("bot", u64::from(id.0))),
            );
        }
    }

    fn apply_bot_order(&mut self, id: HeroInstanceId, order: bot::Order, dt: f32) {
        match order {
            bot::Order::Move(offset) => {
                let direction = offset.to_array();
                let step = 4.2 * dt;
                self.apply_hero_command(id, MatchCommand::Face { direction }, step, true);
                self.apply_hero_command(id, MatchCommand::Move { direction }, step, true);
            }
            bot::Order::Shoot(offset) => {
                let direction = offset.to_array();
                self.apply_hero_command(id, MatchCommand::Face { direction }, 0.0, true);
                if self.apply_hero_command(id, MatchCommand::Aim { direction }, 0.0, true) {
                    self.apply_hero_command(id, MatchCommand::BasicAttack, 0.0, true);
                }
            }
            bot::Order::Cast(ability, point) => {
                let hero = self.hero_instance(id).expect("active bot");
                let direction = (point - hero.position).to_array();
                self.apply_hero_command(id, MatchCommand::Face { direction }, 0.0, true);
                if self.apply_hero_command(
                    id,
                    MatchCommand::AimAt {
                        point: point.to_array(),
                    },
                    0.0,
                    true,
                ) {
                    self.apply_hero_command(id, MatchCommand::Cast { ability }, 0.0, true);
                }
            }
            bot::Order::Wait => {}
        }
    }

    pub(crate) fn advance_bolts(&mut self, dt: f32) {
        let terrain = self.map.clone();
        let map = &*terrain;
        let arena = self.arena.is_some();
        let shortcut_active = self.shortcut_active();
        let secondary_shortcut_active = self.secondary_shortcut_active();
        let mut heroes = hero_slots_mut(&mut self.hero, &mut self.enemy, &mut self.other_heroes);
        let mut impulses = Vec::new();
        let mut delivery_outcomes = Vec::new();
        let mut bolt_passive_hits = Vec::new();
        self.bolts.retain_mut(|bolt| {
            let projectile_radius = bolt.radius();
            let velocity = bolt.direction * bolt.speed;
            let gravity = Vec3::NEG_Y * bolt.gravity;
            let flight_dt = bolt.flight_remaining.map_or(dt, |remaining| remaining.min(dt));
            let step = velocity * flight_dt + gravity * (0.5 * flight_dt * flight_dt);
            let full_step = step.length();
            let distance = full_step.min(bolt.remaining);
            let step_fraction = if full_step > 0.0 {
                distance / full_step
            } else {
                0.0
            };
            let fraction = if dt > 0.0 { step_fraction * (flight_dt / dt) } else { 0.0 };
            let end = bolt.position + step * step_fraction;
            let target_team = bolt.team.opponent();
            let wall = map.sphere_cast_with_bridges(bolt.position.to_array(), end.to_array(), projectile_radius, shortcut_active, secondary_shortcut_active)
                .into_iter()
                .map(|fraction| (fraction, None))
                .chain(self.pushable_walls.iter().enumerate().filter_map(|(index, wall)| bolt.contact(wall, end - bolt.position).map(|hit| (hit.fraction, Some((index, hit.normal))))))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            loop {
            let firing_tower = match bolt.source {
                Combatant::Tower { id, team } => self.towers.iter().find(|tower| tower.id == id && tower.team == team),
                _ => None,
            };
            let hero_hits = heroes.values()
                .filter(|hero| bolt.effect.can_hit_hero(hero.instance))
                .filter(|hero| !matches!(bolt.source, Combatant::Hero { id, .. } if id == hero.instance))
                .filter(|hero| firing_tower.is_none_or(|tower| tower.in_attack_range(hero.position)))
                .filter_map(|hero| {
                    let contact = if matches!(bolt.effect, BoltEffect::Parcel(_)) {
                        hero.swept_contact_radius(bolt.position, end, hero.previous_position, fraction, projectile_radius)
                    } else {
                        hero.swept_hit_radius(bolt.team, bolt.position, end, hero.previous_position, fraction, projectile_radius)
                    };
                    contact
                        .map(|hit| (hit, BasicTarget::Hero(hero.instance)))
                });
            let minions = self
                .waves
                .units
                .iter()
                .enumerate()
                .filter(|(_, unit)| {
                    !(arena && matches!(bolt.source, Combatant::Tower { .. }))
                        && bolt.effect.can_hit_minion(unit.id)
                })
                .filter_map(|(i, unit)| {
                    unit.swept_hit_radius(
                        bolt.team,
                        bolt.position,
                        end,
                        unit.previous_position(),
                        fraction,
                        projectile_radius,
                    )
                    .map(|hit| (hit, BasicTarget::Minion(i)))
                });
            let neutrals = self
                .jungle
                .units()
                .into_iter()
                .filter(|unit| {
                    !matches!(bolt.source, Combatant::Tower { .. })
                        && bolt.effect.can_hit_neutral(unit.id)
                })
                .filter_map(|unit| {
                    unit.swept_hit_radius(
                        bolt.team,
                        bolt.position,
                        end,
                        unit.previous_position(),
                        fraction,
                        projectile_radius,
                    )
                    .map(|hit| (hit, BasicTarget::Neutral(unit.id)))
                });
            let core = map.core_position(target_team) + Vec3::Y * CORE_RADIUS;
            let core_hit = (!arena)
                .then(|| unit_hit_fraction_radius(bolt.position, end, core, core, CORE_RADIUS, projectile_radius))
                .flatten();
            let towers = self
                .towers
                .iter()
                .enumerate()
                .filter(|(_, tower)| tower.team == target_team && tower.health > 0.0)
                .filter_map(|(i, tower)| {
                    tower.swept_hit_radius(bolt.team, bolt.position, end, tower.position, 1.0, projectile_radius)
                    .map(|hit| (hit, BasicTarget::Tower(i)))
                });
            let barge = self.barge.as_ref().and_then(|barge| barge.body.as_ref())
                .and_then(|body| body.swept_hit_radius(bolt.team, bolt.position, end, body.position, fraction, projectile_radius))
                .map(|hit| (hit, BasicTarget::Barge));
            let campaign_barge = self.jungle.campaign_barge.as_ref()
                .and_then(|barge| barge.body.swept_hit_radius(bolt.team, bolt.position, end, barge.body.position, fraction, projectile_radius))
                .map(|hit| (hit, BasicTarget::CampaignBarge));
            let banners = self.delivery_zones.iter().enumerate()
                .filter(|(_, zone)| zone.team != bolt.team && zone.health > 0.0)
                .filter_map(|(index, zone)| {
                    let center = zone.banner_center();
                    unit_hit_fraction_radius(bolt.position, end, center, center, DELIVERY_BANNER_RADIUS, projectile_radius)
                        .map(|hit| (hit, BasicTarget::Banner(index)))
                });
            let target = hero_hits
                .chain(minions)
                .chain(neutrals)
                .chain(towers)
                .chain(barge)
                .chain(campaign_barge)
                .chain(banners)
                .chain(core_hit.map(|hit| (hit, BasicTarget::Core)))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((contact, hit_wall)) = wall.filter(|wall| target.is_none_or(|hit| wall.0 <= hit.0)) {
                if matches!(bolt.source, Combatant::Hero { .. }) && bolt.ability.is_none() {
                    let mark = if let Some((index, normal)) = hit_wall {
                        Some((
                            ImpactMarkTarget::Movable(self.pushable_walls[index].id()),
                            bolt.position.lerp(end, contact) - normal * projectile_radius,
                            normal,
                        ))
                    } else {
                        map.sphere_surface_contact_with_bridges(bolt.position, end, projectile_radius, shortcut_active, secondary_shortcut_active)
                            .map(|surface| (ImpactMarkTarget::Terrain(surface.surface), surface.point, surface.normal))
                    };
                    if let Some((target, point, normal)) = mark {
                        self.events.push(SimEvent::ImpactMark {
                            source: bolt.source, target, point, normal, tick_fraction: contact * fraction,
                        });
                    }
                }
                if bolt.delivery == Some(DeliveryShot::Basic) && let Combatant::Hero { id, .. } = bolt.source {
                    delivery_outcomes.push((id, false));
                }
                if bolt.delivery == Some(DeliveryShot::Priority)
                    && let Some((index, normal)) = hit_wall
                    && let Combatant::Hero { id: owner, .. } = bolt.source
                    && self.pushable_walls[index].folding_screen().is_some_and(|screen| screen.owner == owner.0)
                {
                    if let Some((exit, through)) = parcel::screen_exit(bolt.position.lerp(end, contact), normal, self.pushable_walls[index].bounds()) {
                    let aim = heroes.get(owner).map_or(bolt.direction, |hero| hero.aim_direction);
                    let candidates = heroes.values().filter(|hero| hero.team != bolt.team && hero.is_alive())
                        .map(|hero| parcel::Candidate { key: u32::from(hero.instance.0), hero: true, position: hero.position })
                        .chain(self.waves.units.iter().filter(|unit| unit.team != bolt.team && unit.is_alive())
                            .map(|unit| parcel::Candidate { key: unit.id(), hero: false, position: unit.hurtbox().position }));
                    let chosen = parcel::target(
                        exit,
                        Vec3::from_array(self.pushable_walls[index].bounds().center),
                        through,
                        aim,
                        candidates,
                        |candidate| {
                            let target = candidate.hero.then(|| heroes.get(HeroInstanceId(candidate.key as u8))).flatten();
                            if target.is_some_and(|hero| hero.statuses.iter().any(|status| matches!(status, StatusEffect::Revealed { to, remaining } if *to == bolt.team && *remaining > 0.0))) { return true; }
                            let bush = target.and_then(|_| concealment_bushes(map).find(|bush| bush.contains(candidate.position)));
                            heroes.values().any(|ally| ally.team == bolt.team && ally.is_alive() && ally.position.distance_squared(candidate.position) <= 24.0 * 24.0 && bush.is_none_or(|bush| bush.contains(ally.position)))
                        },
                        |from, to| map.sphere_cast_with_bridges(from.to_array(), to.to_array(), BOLT_RADIUS, shortcut_active, secondary_shortcut_active).is_none()
                            && self.pushable_walls.iter().enumerate().all(|(other, wall)| other == index || wall.sphere_cast(from, to, BOLT_RADIUS).is_none()),
                    );
                    if let Some(target) = chosen && let Some(direction) = (target.position - exit).try_normalize() {
                        bolt.resolve_target(&mut self.events, end, contact, fraction, AttackOutcome::Hit, false, Some(ImpactMarkTarget::Movable(self.pushable_walls[index].id())));
                        bolt.previous = exit;
                        bolt.position = exit;
                        bolt.direction = direction;
                        bolt.remaining = exit.distance(target.position) + 0.5;
                        bolt.damage *= 0.65;
                        bolt.delivery = Some(DeliveryShot::Ricochet);
                        self.events.push(SimEvent::PriorityParcel { owner, position: exit, transition: DeliveryTransition::Ricochet });
                        return true;
                    }
                    }
                    // A charged parcel that finds no visible target is spent on the screen.
                    bolt.resolve_target(&mut self.events, end, contact, fraction, AttackOutcome::Blocked, true, Some(ImpactMarkTarget::Movable(self.pushable_walls[index].id())));
                    return false;
                }
                let parcel = matches!(bolt.effect, BoltEffect::Parcel(_));
                if parcel && let Some((index, _)) = hit_wall {
                    self.events.push(SimEvent::ImpactFeedback {
                        target: ImpactFeedbackTarget::Movable(self.pushable_walls[index].id()),
                        friendly: false,
                        tick_fraction: contact * fraction,
                    });
                }
                if let Some((index, normal)) = hit_wall {
                    let wall = &self.pushable_walls[index];
                    if let MovableResponse::Impulse { distance, source } = bolt.movable_response(wall, MovableContext::default()) {
                        let direction = (-normal).with_y(0.0).try_normalize().unwrap_or(bolt.direction.with_y(0.0));
                        impulses.push((wall.id(), direction, bolt.team, MovableResponse::Impulse { source, distance }));
                    }
                }
                let damaged = !parcel && hit_wall.is_some_and(|(index, _)| Damageable::apply_damage(&mut self.pushable_walls[index], bolt.team, bolt.damage) > 0.0);
                if damaged && hit_wall.is_some_and(|(index, _)| self.pushable_walls[index].folding_screen().is_some_and(|screen| screen.health == 0.0)) {
                    self.events.push(SimEvent::FoldingScreen(ScreenTransition::Destroyed));
                }
                bolt.resolve_target(&mut self.events, end, contact, fraction,
                    if damaged || (parcel && hit_wall.is_some()) { AttackOutcome::Hit } else { AttackOutcome::Blocked }, true,
                    hit_wall.map(|(index, _)| ImpactMarkTarget::Movable(self.pushable_walls[index].id())));
                return false;
            }
            let Some((contact, target)) = target else { break; };
            if matches!(bolt.source, Combatant::Hero { .. }) && bolt.ability.is_none() {
                let mark = match target {
                    BasicTarget::Hero(id) => heroes.get(id).and_then(|hero| {
                        hero.swept_contact_details(bolt.position, end, hero.previous_position, fraction, projectile_radius)
                            .map(|(_, normal)| (ImpactMarkTarget::Body(hero.combatant()), normal))
                    }),
                    BasicTarget::Minion(index) => {
                        let unit = &self.waves.units[index];
                        unit.swept_contact_details(bolt.position, end, unit.previous_position(), fraction, projectile_radius)
                            .map(|(_, normal)| (ImpactMarkTarget::Body(unit.combatant()), normal))
                    }
                    BasicTarget::Neutral(neutral_id) => self.jungle.find_unit(neutral_id).and_then(|unit| {
                        unit.swept_contact_details(bolt.position, end, unit.previous_position(), fraction, projectile_radius)
                            .map(|(_, normal)| (ImpactMarkTarget::Body(unit.combatant()), normal))
                    }),
                    BasicTarget::Tower(index) => {
                        let tower = &self.towers[index];
                        tower.swept_contact_details(bolt.position, end, tower.position, 1.0, projectile_radius)
                            .map(|(_, normal)| (ImpactMarkTarget::Body(tower.combatant()), normal))
                    }
                    BasicTarget::Barge => self.barge.as_ref().and_then(|barge| barge.body.as_ref()).and_then(|body| {
                        body.swept_contact_details(bolt.position, end, body.position, fraction, projectile_radius)
                            .map(|(_, normal)| (ImpactMarkTarget::Body(body.combatant()), normal))
                    }),
                    BasicTarget::CampaignBarge => self.jungle.campaign_barge.as_ref().and_then(|barge| {
                        barge.body.swept_contact_details(bolt.position, end, barge.body.position, fraction, projectile_radius)
                            .map(|(_, normal)| (ImpactMarkTarget::Body(barge.body.combatant()), normal))
                    }),
                    BasicTarget::Core => (bolt.position.lerp(end, contact) - core).try_normalize()
                        .map(|normal| (ImpactMarkTarget::Core(target_team), normal)),
                    BasicTarget::Banner(index) => (bolt.position.lerp(end, contact) - self.delivery_zones[index].banner_center()).try_normalize()
                        .map(|normal| (ImpactMarkTarget::Banner(u32::from(self.delivery_zones[index].owner.0)), normal)),
                    BasicTarget::Mooring(index) => (bolt.position.lerp(end, contact) - (self.tempest_moorings[index].center + Vec3::Y * 0.75)).try_normalize()
                        .map(|normal| (ImpactMarkTarget::Banner(u32::from(self.tempest_moorings[index].owner.0)), normal)),
                    BasicTarget::Screen(_) => None,
                };
                if let Some((target, normal)) = mark {
                    self.events.push(SimEvent::ImpactMark {
                        source: bolt.source,
                        target,
                        point: bolt.position.lerp(end, contact) - normal * projectile_radius,
                        normal,
                        tick_fraction: contact * fraction,
                    });
                }
            }
            if bolt.delivery == Some(DeliveryShot::Basic) && let Combatant::Hero { id, .. } = bolt.source {
                delivery_outcomes.push((id, matches!(target, BasicTarget::Hero(_))));
            }
            let tick_fraction = contact * fraction;
            if matches!(bolt.effect, BoltEffect::Parcel(_)) {
                let recipient = match target {
                    BasicTarget::Hero(id) => heroes.get(id).map(|hero| hero.combatant()),
                    BasicTarget::Minion(index) => Some(self.waves.units[index].combatant()),
                    BasicTarget::Neutral(neutral_id) => {
                        self.jungle.find_unit(neutral_id).map(CombatBody::combatant)
                    }
                    _ => None,
                };
                if let Some(recipient) = recipient {
                    self.events.push(SimEvent::ImpactFeedback {
                        target: ImpactFeedbackTarget::Body(recipient),
                        friendly: recipient.is_friend_of(bolt.team),
                        tick_fraction,
                    });
                }
            }
            let mut continues = false;
                let impact_target = match target {
                    BasicTarget::Hero(id) => heroes
                        .get(id)
                        .map(|hero| ImpactMarkTarget::Body(hero.combatant())),
                    BasicTarget::Minion(i) => Some(ImpactMarkTarget::Body(self.waves.units[i].combatant())),
                    BasicTarget::Neutral(neutral_id) => self
                        .jungle
                        .find_unit(neutral_id)
                        .map(|unit| ImpactMarkTarget::Body(unit.combatant())),
                    BasicTarget::Tower(i) => Some(ImpactMarkTarget::Body(self.towers[i].combatant())),
                    BasicTarget::Barge => self
                        .barge
                        .as_ref()
                        .and_then(|barge| barge.body.as_ref())
                        .map(|body| ImpactMarkTarget::Body(body.combatant())),
                    BasicTarget::CampaignBarge => self
                        .jungle
                        .campaign_barge
                        .as_ref()
                        .map(|barge| ImpactMarkTarget::Body(barge.body.combatant())),
                    BasicTarget::Core => Some(ImpactMarkTarget::Core(target_team)),
                    BasicTarget::Screen(_) => None,
                    BasicTarget::Banner(index) => Some(ImpactMarkTarget::Banner(u32::from(
                        self.delivery_zones[index].owner.0,
                    ))),
                    BasicTarget::Mooring(index) => Some(ImpactMarkTarget::Banner(u32::from(
                        self.tempest_moorings[index].owner.0,
                    ))),
                };
                let bolt_has_reef_might = bolt.ability.is_none()
                    && matches!(bolt.source, Combatant::Hero { id, .. }
                        if heroes.get(id).is_some_and(|hero| hero.has_camp_buff(CampBuffKind::ReefMight)));
                match target {
                    BasicTarget::Hero(id) => {
                        let opponent = heroes.get_mut(id).expect("projectile target");
                        let friendly_parcel = matches!(bolt.effect, BoltEffect::Parcel(_)) && opponent.team == bolt.team;
                        if !friendly_parcel {
                            opponent.receive_hit_with_ability_at(bolt.source, bolt.damage, bolt.ability, tick_fraction, &mut self.events);
                            if bolt_has_reef_might {
                                opponent.apply_cc_with_events(
                                    bolt.source,
                                    CcKind::Slow { multiplier: 0.80 },
                                    1.5,
                                    &mut self.events,
                                );
                            }
                        }
                        if matches!(bolt.delivery, Some(DeliveryShot::Priority | DeliveryShot::Ricochet)) {
                            let remaining = (2.0 - (1.0 - tick_fraction) * dt).max(0.0);
                            opponent.statuses.push(StatusEffect::Revealed { to: bolt.team, remaining });
                            if let Combatant::Hero { id, .. } = bolt.source {
                                self.events.push(SimEvent::PriorityParcel { owner: id, position: opponent.position, transition: DeliveryTransition::Hit });
                            }
                        }
                        match &mut bolt.effect {
                            BoltEffect::Pierce { hit_heroes, .. } => {
                                hit_heroes.push(opponent.instance);
                                continues = true;
                            }
                            BoltEffect::Snare {
                                slow_duration,
                                root_duration,
                            } => {
                                opponent.apply_cc_with_events(
                                    bolt.source,
                                    CcKind::Slow { multiplier: 0.45 },
                                    *slow_duration,
                                    &mut self.events,
                                );
                                if let Some(root_s) = *root_duration {
                                    opponent.apply_cc_with_events(
                                        bolt.source,
                                        CcKind::Root,
                                        root_s,
                                        &mut self.events,
                                    );
                                }
                                if let Some(ability) = bolt.ability {
                                    self.events.push(SimEvent::AbilityControl(ability));
                                }
                            }
                            BoltEffect::Parcel(power) => {
                                let elapsed = (1.0 - tick_fraction) * dt;
                                if friendly_parcel {
                                    let amount = 65.0 * *power;
                                    opponent.statuses.push(StatusEffect::Shield { amount, remaining: (2.0 - elapsed).max(0.0) });
                                    opponent.statuses.push(StatusEffect::Haste { multiplier: 1.25, remaining: (1.5 - elapsed).max(0.0) });
                                    self.events.push(SimEvent::AbilityShield { ability: AbilityId::PipParcelPost, amount });
                                } else {
                                    opponent.apply_cc_with_events(
                                        bolt.source,
                                        CcKind::Slow { multiplier: 0.7 },
                                        (1.5 - elapsed).max(0.0),
                                        &mut self.events,
                                    );
                                }
                                self.events.push(SimEvent::AbilityControl(AbilityId::PipParcelPost));
                            }
                            BoltEffect::Stop => {}
                        }
                        if let Combatant::Hero {
                            id: source_id,
                            hero: source_hero,
                            ..
                        } = bolt.source
                        {
                            bolt_passive_hits.push((
                                source_id,
                                source_hero,
                                id,
                                opponent.is_slowed(),
                                bolt.ability.is_none(),
                            ));
                        }
                    }
                    BasicTarget::Minion(i) => {
                        let unit = &mut self.waves.units[i];
                        unit.receive_hit_with_ability_at(bolt.source, bolt.damage, bolt.ability, tick_fraction, &mut self.events);
                        if bolt_has_reef_might {
                            unit.apply_slow(0.80, 1.5);
                        }
                        match &mut bolt.effect {
                            BoltEffect::Pierce { hit_minions, .. } => {
                                hit_minions.push(unit.id);
                                continues = true;
                            }
                            BoltEffect::Snare {
                                slow_duration,
                                root_duration,
                            } => {
                                unit.apply_slow(0.45, *slow_duration);
                                if let Some(root_s) = *root_duration {
                                    unit.apply_cc(CcKind::Root, root_s);
                                }
                            }
                            BoltEffect::Parcel(_) => {
                                unit.apply_slow(0.7, 1.5);
                            }
                            BoltEffect::Stop => {}
                        }
                    }
                    BasicTarget::Neutral(neutral_id) => {
                        if let Some(unit) = self.jungle.unit_mut(neutral_id) {
                            unit.receive_hit_with_ability_at(bolt.source, bolt.damage, bolt.ability, tick_fraction, &mut self.events);
                            if bolt_has_reef_might {
                                unit.apply_slow(0.80, 1.5);
                            }
                            match &mut bolt.effect {
                                BoltEffect::Pierce { hit_neutrals, .. } => {
                                    hit_neutrals.push(unit.id);
                                    continues = true;
                                }
                                BoltEffect::Snare {
                                    slow_duration,
                                    root_duration,
                                } => {
                                    unit.apply_slow(0.45, *slow_duration);
                                    if let Some(root_s) = *root_duration
                                        && let CcOutcome::Applied { effective_duration, .. } = unit.apply_cc(CcKind::Root, root_s)
                                    {
                                        self.events.push(SimEvent::CrowdControlApplied {
                                            source: bolt.source,
                                            target: unit.combatant(),
                                            kind: CcKind::Root,
                                            duration: effective_duration,
                                        });
                                    }
                                }
                                BoltEffect::Parcel(_) => {
                                    unit.apply_slow(0.7, 1.5);
                                }
                                BoltEffect::Stop => {}
                            }
                        }
                    }
                    BasicTarget::Tower(i) => self.towers[i].receive_hit_with_ability_at(bolt.source, bolt.damage, bolt.ability, tick_fraction, &mut self.events),
                    BasicTarget::Barge => self.barge.as_mut().unwrap().body.as_mut().unwrap()
                        .receive_hit_with_ability_at(bolt.source, bolt.damage, bolt.ability, tick_fraction, &mut self.events),
                    BasicTarget::CampaignBarge => {
                        if let Some(barge) = &mut self.jungle.campaign_barge {
                            barge.body.receive_hit_with_ability_at(bolt.source, bolt.damage, bolt.ability, tick_fraction, &mut self.events);
                        }
                    }
                    BasicTarget::Core => {
                        if core_protected(&self.towers, target_team) {
                            bolt.resolve_target(&mut self.events, end, contact, fraction, AttackOutcome::Blocked, true, impact_target);
                            return false;
                        }
                        let health = match target_team {
                            Team::Tide => &mut self.tide_core,
                            Team::Gale => &mut self.gale_core,
                        };
                        *health = (*health - bolt.damage).max(0.0);
                    }
                    BasicTarget::Screen(_) => unreachable!("screen contacts are resolved with terrain"),
                    BasicTarget::Banner(index) => {
                        damage_deployed_zone(
                            &mut self.delivery_zones,
                            index,
                            bolt.team,
                            bolt.damage,
                            &mut self.events,
                        );
                    }
                    BasicTarget::Mooring(index) => {
                        damage_deployed_zone(
                            &mut self.tempest_moorings,
                            index,
                            bolt.team,
                            bolt.damage,
                            &mut self.events,
                        );
                    }
                }
                bolt.resolve_target(&mut self.events, end, contact, fraction, AttackOutcome::Hit, !continues, impact_target);
                if !continues {
                    return false;
                }
            }
            bolt.remaining -= distance;
            if let Some(remaining) = &mut bolt.flight_remaining {
                *remaining -= flight_dt;
            }
            if bolt.remaining <= 0.0 || bolt.flight_remaining.is_some_and(|remaining| remaining <= 0.0) {
                if bolt.delivery == Some(DeliveryShot::Basic) && let Combatant::Hero { id, .. } = bolt.source {
                    delivery_outcomes.push((id, false));
                }
                if !matches!(&bolt.effect, BoltEffect::Pierce { hit_heroes, hit_minions, hit_neutrals } if !hit_heroes.is_empty() || !hit_minions.is_empty() || !hit_neutrals.is_empty()) {
                    bolt.resolve(&mut self.events, end, 1.0, fraction, AttackOutcome::Missed, true);
                }
                return false;
            }
            bolt.previous = bolt.position;
            bolt.position = end;
            let velocity = velocity + gravity * flight_dt;
            if let Some(direction) = velocity.try_normalize() {
                bolt.direction = direction;
                bolt.speed = velocity.length();
            }
            true
        });
        for (source_id, source_hero, victim_id, target_slowed, is_basic) in bolt_passive_hits {
            match source_hero {
                HeroId::Sable if target_slowed => {
                    self.on_sable_slowed_target_hit(source_id);
                }
                HeroId::Ione => {
                    let stacks = if is_basic
                        && self.hero_instance(source_id).is_some_and(|hero| {
                            hero.is_in_own_zone(self, SkillId::IoneStaticCharge)
                        }) {
                        2
                    } else {
                        1
                    };
                    self.apply_ione_static(source_id, victim_id, stacks);
                }
                _ => {}
            }
        }
        for (id, hit_hero) in delivery_outcomes {
            let Some(hero) = self.hero_instance_mut(id).filter(|hero| hero.is_alive()) else {
                continue;
            };
            let Some(streak) = hero.pip_streak_mut() else {
                continue;
            };
            let transition = if hit_hero {
                streak.hit_enemy_hero().then_some(DeliveryTransition::Ready)
            } else {
                streak.reset().then_some(DeliveryTransition::Reset)
            };
            let position = hero.position;
            if let Some(transition) = transition {
                self.events.push(SimEvent::PriorityParcel {
                    owner: id,
                    position,
                    transition,
                });
            }
        }
        for (wall, direction, team, response) in impulses {
            self.request_movable_response(wall, -direction, Some(team), response);
        }
    }

    pub(crate) fn rank_up_for(&mut self, id: HeroInstanceId, ability: AbilityId) -> bool {
        let Some(hero) = self.hero_instance_mut(id) else {
            return false;
        };
        if !hero.can_rank_up(ability) {
            return false;
        }
        let Some(index) = hero.ability_index(ability) else {
            return false;
        };
        let state = &mut hero.ability_states[index];
        hero.skill_points -= 1;
        state.rank += 1;
        self.events.push(SimEvent::AbilityRanked(ability));
        true
    }

    pub(crate) fn resolve_wave_retaliation(&mut self, first_event: usize) {
        for event in &self.events[first_event..] {
            if let SimEvent::Damage(damage) = *event
                && let Combatant::Hero { id, .. } = damage.source
                && let Some(position) = self
                    .hero_instance(id)
                    .filter(|hero| hero.is_alive())
                    .map(|hero| hero.position)
            {
                self.waves.retaliate(&self.map, damage, position);
            }
        }
    }
}
