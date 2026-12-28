use std::{
    collections::HashMap,
    num::NonZeroU8,
    sync::{LazyLock, OnceLock, RwLock},
};

use crate::{
    AnchorSite, Deck, MINION_RADIUS, Team, TowerLine,
    modes::arena::{
        ArenaSite, BargeRules,
        cover::{COVER_COUNT, CoverClock},
    },
    physics::{
        cast,
        collision::{GroundedBody, SweepHit, TerrainQueries},
        decks::DeckSpec,
    },
};
use glam::{IVec2, Vec2, Vec3, Vec3Swizzles};
use parry3d::{
    math::Vector,
    shape::{Ball, Capsule, Cuboid, Shape},
};
use serde::{Deserialize, Serialize};

pub const HERO_CAPSULE_RADIUS: f32 = 0.65;
pub const HERO_CAPSULE_SEGMENT: f32 = 1.4;
const SKIN: f32 = 0.015;
const MAX_STEP_UP: f32 = 0.30;
const MAX_STEP_DOWN: f32 = 0.42;
const SUPPORT_SAMPLE: f32 = 0.24;
const DECK_CELL_SIZE: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeContact {
    Deck,
    Landing(usize),
}

/// Stable identifier for a terrain surface within a match.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TerrainSurface {
    Static(u64),
    ArenaCover(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct TerrainSurfaceContact {
    pub fraction: f32,
    pub point: Vec3,
    pub normal: Vec3,
    pub surface: TerrainSurface,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct TerrainBox {
    pub center: [f32; 3],
    pub size: [f32; 3],
}

/// Ground beneath movable terrain determines its friction sound.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub enum PushSurface {
    #[default]
    Stone,
    Dirt,
    Wood,
}

/// Visual identity of a movable piece; its collision remains its authored bounds.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub enum PushableKind {
    #[default]
    Stone,
    Planter,
    CourierCart,
    CargoCrate,
    HollowLog,
    FoldingScreen,
}

/// Stable identifier for a neutral jungle camp or boss pit.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct CampId(pub u8);

/// Neutral camp or boss archetype authored in map RON.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum NeutralKind {
    GaleWisp,
    BasaltCrag,
    ReefBrute,
    BarnacleSkitterer,
    IroncladHermit,
    SlipstreamStrider,
    SquallHerald,
    TempestLeviathan,
}

/// Timed buff granted by clearing a neutral camp or epic boss.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum CampBuffKind {
    GaleCrest,
    ReefMight,
    Slipstream,
    TempestBanner,
}

/// Timed boss pit evolution (Tempest Eye: Squall Herald -> Tempest Leviathan).
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct BossEvolution {
    pub evolve_at_s: f32,
    pub evolved_kind: NeutralKind,
    pub evolved_respawn_s: f32,
    pub evolved_buff: CampBuffKind,
    pub open_all_bridges_s: f32,
    #[serde(default)]
    pub early_barge_rules: Option<BargeRules>,
}

/// Neutral jungle camp or boss pit authored directly in map RON.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct CampSite {
    pub id: CampId,
    pub name: String,
    pub position: [f32; 3],
    pub pit_radius: f32,
    pub leash_radius: f32,
    pub lantern_position: [f32; 3],
    pub initial_spawn_s: f32,
    pub respawn_s: f32,
    pub kind: NeutralKind,
    pub count: u8,
    #[serde(default)]
    pub buff: Option<CampBuffKind>,
    #[serde(default)]
    pub evolution: Option<BossEvolution>,
}

/// Storm-fed vertical updraft launching heroes +4m with an audible chime.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct WindLiftSite {
    pub id: u8,
    pub origin: [f32; 3],
    pub landing: [f32; 3],
    pub radius: f32,
    pub launch_height: f32,
    pub travel_seconds: f32,
    pub cooldown_seconds: f32,
}

/// Data-driven concealment brush authored in map RON (`Terrain::bushes`).
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct BushSite {
    pub center: [f32; 3],
    pub radius: f32,
}

/// Directed one-way drop ledge navigable downward only.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DropEdge {
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub width: f32,
}

/// Movable map geometry. A direction and distance constrain a one-way door.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct PushableSite {
    pub bounds: TerrainBox,
    pub transfer: f32,
    #[serde(default)]
    pub surface: PushSurface,
    #[serde(default)]
    pub kind: PushableKind,
    #[serde(default)]
    pub direction: Option<[f32; 3]>,
    #[serde(default)]
    pub distance: Option<f32>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct RockOutcrops {
    pub profile: Vec<[f32; 3]>,
    pub placements: Vec<TerrainBox>,
}

#[derive(Debug)]
struct MovingCover {
    center_clearance: f32,
    clock: RwLock<CoverClock>,
}

#[derive(Debug, Deserialize)]
pub struct Terrain {
    pub bounds: [f32; 2],
    pub minions_per_wave: NonZeroU8,
    pub minion_health: f32,
    surfaces: Vec<DeckSpec>,
    #[serde(skip)]
    decks: OnceLock<Vec<Deck>>,
    #[serde(skip)]
    deck_cells: OnceLock<HashMap<IVec2, Vec<usize>>>,
    #[serde(skip)]
    shortcut: OnceLock<Deck>,
    #[serde(skip)]
    secondary_shortcut: OnceLock<Option<Deck>>,
    #[serde(skip)]
    queries: OnceLock<TerrainQueries>,
    cover: Vec<TerrainBox>,
    #[serde(default)]
    pub(crate) pushables: Vec<PushableSite>,
    #[serde(skip)]
    push_event: bool,
    #[serde(skip)]
    moving_cover: Option<MovingCover>,
    #[serde(default)]
    pub(crate) outcrops: RockOutcrops,
    pub lanes: Vec<Lane>,
    pub connections: Vec<Vec<[f32; 3]>>,
    /// Directed one-way drop-offs navigable downward only.
    #[serde(default)]
    pub drop_edges: Vec<DropEdge>,
    #[serde(default)]
    pub camps: Vec<CampSite>,
    #[serde(default)]
    pub wind_lifts: Vec<WindLiftSite>,
    #[serde(default)]
    pub bushes: Vec<BushSite>,
    pub cores: Vec<CoreSite>,
    pub towers: Vec<TowerSite>,
    #[serde(default, deserialize_with = "read_anchor")]
    anchor: Option<AnchorSite>,
    #[serde(default)]
    arena: Option<ArenaSite>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Lane {
    pub id: String,
    pub name: String,
    pub waypoints: Vec<[f32; 3]>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CoreSite {
    pub team: Team,
    pub position: [f32; 3],
    pub hero_spawn: [f32; 3],
}

#[derive(Clone, Debug, Deserialize)]
pub struct TowerSite {
    pub team: Team,
    pub line: TowerLine,
    pub lane: Option<String>,
    pub position: [f32; 3],
    pub range: f32,
}

fn read_anchor<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<AnchorSite>, D::Error> {
    AnchorSite::deserialize(d).map(Some)
}

impl Terrain {
    pub(crate) fn on_arena_floor(&self, point: Vec3, margin: f32) -> bool {
        self.arena.as_ref().is_some_and(|arena| {
            point.xz().length_squared() <= (arena.floor_radius - margin).max(0.0).powi(2)
        })
    }

    pub(crate) fn wall_floor(&self, footprint: crate::CollisionFootprint) -> Option<f32> {
        let position = footprint.position;
        if !position.is_finite()
            || (position.xz().abs() + Vec2::splat(footprint.radius))
                .cmpgt(Vec2::from_array(self.bounds) * 0.5)
                .any()
        {
            return None;
        }
        self.support_at(
            position,
            position.y + footprint.bottom,
            footprint.radius,
            None,
            None,
            false,
        )
    }

    pub(crate) fn wall_overlaps_cover(&self, footprint: crate::CollisionFootprint) -> bool {
        self.queries().wall_overlaps_cover(footprint)
    }

    pub fn ground_point(&self, point: Vec3, shortcut: bool) -> Option<Vec3> {
        self.ground_point_with_bridges(point, shortcut, false)
    }

    pub fn ground_point_with_bridges(
        &self,
        point: Vec3,
        shortcut: bool,
        secondary_shortcut: bool,
    ) -> Option<Vec3> {
        if self.arena.is_some() {
            return (point.y >= -0.16 && self.on_arena_floor(point, 0.0))
                .then(|| point.with_y(0.0));
        }
        self.decks()
            .iter()
            .chain((shortcut && self.anchor.is_some()).then(|| self.shortcut()))
            .chain(
                secondary_shortcut
                    .then(|| self.secondary_shortcut())
                    .flatten(),
            )
            .filter_map(|deck| deck.height_at(point))
            .filter(|height| *height <= point.y + 0.16)
            .max_by(f32::total_cmp)
            .map(|height| point.with_y(height))
    }

    pub(crate) fn zone_reach(&self, center: Vec3, edge: Vec3, bridge: bool) -> Vec3 {
        self.zone_reach_with_bridges(center, edge, bridge, false)
    }

    pub(crate) fn zone_reach_with_bridges(
        &self,
        center: Vec3,
        edge: Vec3,
        bridge: bool,
        secondary_bridge: bool,
    ) -> Vec3 {
        let shortcut = (bridge && self.anchor.is_some()).then(|| self.shortcut());
        let secondary = secondary_bridge
            .then(|| self.secondary_shortcut())
            .flatten();
        let surface = self.supported_path(
            center,
            edge.with_y(0.0),
            0.0,
            0.0,
            shortcut,
            secondary,
            false,
        );
        let lift = Vec3::Y * 0.25;
        let Some(contact) = self.sphere_cast_with_bridges(
            (center + lift).to_array(),
            (surface + lift).to_array(),
            0.03,
            bridge,
            secondary_bridge,
        ) else {
            return surface;
        };
        let blocked = center.lerp(surface, contact);
        self.supported_path(
            center,
            blocked.with_y(0.0),
            0.0,
            0.0,
            shortcut,
            secondary,
            false,
        )
    }

    pub fn decks(&self) -> &[Deck] {
        self.decks
            .get_or_init(|| self.surfaces.iter().map(Deck::from_spec).collect())
    }

    pub fn shortcut(&self) -> &Deck {
        self.shortcut
            .get_or_init(|| Deck::from_spec(&self.anchor().shortcut))
    }

    pub fn secondary_shortcut(&self) -> Option<&Deck> {
        self.secondary_shortcut
            .get_or_init(|| {
                self.anchor
                    .as_ref()
                    .and_then(|anchor| anchor.secondary_shortcut.as_ref())
                    .map(Deck::from_spec)
            })
            .as_ref()
    }

    pub(crate) fn with_moving_cover(&self, seed: u64) -> Self {
        Self {
            bounds: self.bounds,
            minions_per_wave: self.minions_per_wave,
            minion_health: self.minion_health,
            surfaces: self.surfaces.clone(),
            decks: OnceLock::new(),
            deck_cells: OnceLock::new(),
            shortcut: OnceLock::new(),
            secondary_shortcut: OnceLock::new(),
            queries: OnceLock::new(),
            cover: self.cover.clone(),
            pushables: self.pushables.clone(),
            push_event: self.push_event,
            moving_cover: Some(MovingCover {
                center_clearance: self
                    .cover
                    .iter()
                    .map(|slot| (slot.center[2].abs() - slot.size[2] * 0.5).max(0.0))
                    .min_by(f32::total_cmp)
                    .unwrap_or(0.0),
                clock: RwLock::new(CoverClock::new(seed, &self.cover)),
            }),
            outcrops: self.outcrops.clone(),
            lanes: self.lanes.clone(),
            connections: self.connections.clone(),
            drop_edges: self.drop_edges.clone(),
            camps: self.camps.clone(),
            wind_lifts: self.wind_lifts.clone(),
            bushes: self.bushes.clone(),
            cores: self.cores.clone(),
            towers: self.towers.clone(),
            anchor: self.anchor.clone(),
            arena: self.arena.clone(),
        }
    }

    pub(crate) fn cover_seed(&self) -> Option<u64> {
        Some(
            self.moving_cover
                .as_ref()?
                .clock
                .read()
                .expect("Arena cover lock")
                .seed,
        )
    }

    pub(crate) fn update_cover(&self, now: f32, seed: Option<u64>) {
        if let Some(clock) = &self.moving_cover {
            let mut clock = clock.clock.write().expect("Arena cover lock");
            if let Some(seed) = seed.filter(|&seed| seed != clock.seed) {
                *clock = CoverClock::new(seed, &self.cover);
            }
            clock.advance(now, &self.cover);
        }
    }

    pub fn cover_heights(&self) -> Option<[f32; COVER_COUNT]> {
        Some(
            self.moving_cover
                .as_ref()?
                .clock
                .read()
                .expect("Arena cover lock")
                .tops,
        )
    }

    pub fn cover_heights_at(&self, seconds: f32) -> Option<[f32; COVER_COUNT]> {
        Some(
            self.moving_cover
                .as_ref()?
                .clock
                .read()
                .expect("Arena cover lock")
                .heights_at(&self.cover, seconds),
        )
    }

    pub(crate) fn has_moving_cover(&self) -> bool {
        self.moving_cover.is_some()
    }

    fn sweep_cover(
        &self,
        from: Vec3,
        delta: Vec3,
        bounds: Vec3,
        shape: &dyn Shape,
    ) -> Option<SweepHit> {
        self.sweep_cover_indexed(from, delta, bounds, shape)
            .map(|(_, hit)| hit)
    }

    fn sweep_cover_indexed(
        &self,
        from: Vec3,
        delta: Vec3,
        bounds: Vec3,
        shape: &dyn Shape,
    ) -> Option<(usize, SweepHit)> {
        let moving = self.moving_cover.as_ref()?;
        let end = from + delta;
        if from.z.abs().max(end.z.abs()) + bounds.z < moving.center_clearance {
            return None;
        }
        let tops = moving.clock.read().expect("Arena cover lock").tops;
        let min = from.min(end) - bounds;
        let max = from.max(end) + bounds;
        self.cover
            .iter()
            .zip(tops)
            .enumerate()
            .filter_map(|(index, (slot, top))| {
                if top <= 0.003 {
                    return None;
                }
                let center = Vec3::from_array(slot.center).with_y(top * 0.5);
                let half = Vec3::from_array(slot.size).with_y(top) * 0.5;
                if (center + half).cmplt(min).any() || (center - half).cmpgt(max).any() {
                    return None;
                }
                let box_shape = Cuboid::new(Vector::from_array(half.to_array()));
                let hit = cast(from, delta, shape, center, &box_shape)?;
                Some((
                    index,
                    SweepHit {
                        fraction: hit.time_of_impact,
                        normal: Vec3::from_array(hit.normal2.to_array()),
                    },
                ))
            })
            .min_by(|a, b| a.1.fraction.total_cmp(&b.1.fraction))
    }

    pub fn cover(&self) -> &[TerrainBox] {
        &self.cover
    }

    pub fn anchor(&self) -> &AnchorSite {
        self.anchor
            .as_ref()
            .expect("Campaign terrain has a storm anchor")
    }

    pub(crate) fn anchor_site(&self) -> Option<&AnchorSite> {
        self.anchor.as_ref()
    }

    pub fn arena_site(&self) -> Option<&ArenaSite> {
        self.arena.as_ref()
    }

    pub(crate) fn wave_endpoint(&self, team: Team) -> Vec3 {
        self.arena_site()
            .map_or_else(|| self.core_position(team), |arena| arena.gate(team))
    }

    pub(crate) fn queries(&self) -> &TerrainQueries {
        self.queries.get_or_init(|| TerrainQueries::new(self))
    }

    pub(crate) fn anchor_contains(&self, point: Vec3) -> bool {
        self.queries().anchor_contains(point)
    }

    pub fn shortcut_endpoints(&self) -> [Vec3; 2] {
        let shortcut = &self.anchor().shortcut;
        [
            Vec3::from_array(shortcut.start),
            Vec3::from_array(shortcut.end),
        ]
    }

    pub fn secondary_shortcut_endpoints(&self) -> Option<[Vec3; 2]> {
        let shortcut = self.anchor.as_ref()?.secondary_shortcut.as_ref()?;
        Some([
            Vec3::from_array(shortcut.start),
            Vec3::from_array(shortcut.end),
        ])
    }
    pub fn core_position(&self, team: Team) -> Vec3 {
        Vec3::from_array(self.core(team).position)
    }

    pub fn hero_spawn(&self, team: Team) -> Vec3 {
        Vec3::from_array(self.core(team).hero_spawn)
    }

    pub(crate) fn spawn_heading(&self, team: Team) -> Vec3 {
        (self.core_position(team.opponent()) - self.hero_spawn(team))
            .with_y(0.0)
            .normalize_or_zero()
    }

    fn core(&self, team: Team) -> &CoreSite {
        self.cores
            .iter()
            .find(|core| core.team == team)
            .expect("the map needs one core per team")
    }

    pub fn lane_route(&self, lane: usize, team: Team) -> impl Iterator<Item = Vec3> + '_ {
        let points = &self.lanes[lane].waypoints;
        let team_order = (0..points.len()).map(move |i| {
            if team == Team::Tide {
                i
            } else {
                points.len() - 1 - i
            }
        });
        std::iter::once(self.wave_endpoint(team))
            .chain(team_order.map(|i| Vec3::from_array(points[i])))
            .chain(std::iter::once(self.wave_endpoint(team.opponent())))
    }
    pub fn gale_reach() -> &'static Self {
        static MAP: LazyLock<Terrain> = LazyLock::new(|| {
            Terrain::from_ron(include_str!("../../../assets/maps/gale_reach.ron"))
                .expect("Gale Reach must define ground and cover")
        });
        &MAP
    }

    pub fn the_bellring() -> &'static Self {
        static MAP: LazyLock<Terrain> = LazyLock::new(|| {
            Terrain::from_ron(include_str!("../../../assets/maps/the_bellring.ron"))
                .expect("The Bellring must define valid Arena terrain")
        });
        &MAP
    }

    /// Prototype event layout, based on the normal Arena with extra movable cover.
    pub fn bellring_push_event() -> &'static Self {
        static MAP: LazyLock<Terrain> = LazyLock::new(|| {
            let mut map = Terrain::from_ron(include_str!("../../../assets/maps/the_bellring.ron"))
                .expect("The Bellring must be valid");
            let extra: Vec<PushableSite> =
                ron::from_str(include_str!("../../../assets/maps/bellring_push_event.ron"))
                    .expect("The event cover must be valid");
            map.pushables.extend(extra);
            map.push_event = true;
            map
        });
        &MAP
    }

    pub fn is_push_event(&self) -> bool {
        self.push_event
    }

    pub fn from_ron(source: &str) -> Result<Self, ron::error::SpannedError> {
        ron::from_str(source)
    }

    /// Nearest terrain collision as a fraction along the requested movement.
    pub fn sphere_cast(&self, start: [f32; 3], end: [f32; 3], radius: f32) -> Option<f32> {
        self.sphere_cast_in_match(start, end, radius, false)
    }

    pub fn sphere_cast_in_match(
        &self,
        start: [f32; 3],
        end: [f32; 3],
        radius: f32,
        bridge_open: bool,
    ) -> Option<f32> {
        self.sphere_cast_with_bridges(start, end, radius, bridge_open, false)
    }

    pub fn sphere_cast_with_bridges(
        &self,
        start: [f32; 3],
        end: [f32; 3],
        radius: f32,
        bridge_open: bool,
        secondary_bridge_open: bool,
    ) -> Option<f32> {
        let from = Vec3::from_array(start);
        let delta = Vec3::from_array(end) - from;
        let fixed =
            self.queries()
                .sweep_sphere(from, delta, radius, bridge_open, secondary_bridge_open);
        let moving = self
            .sweep_cover(from, delta, Vec3::splat(radius), &Ball::new(radius))
            .map(|hit| hit.fraction);
        fixed.into_iter().chain(moving).min_by(f32::total_cmp)
    }

    /// Contact point and normal for placing effects on fixed or moving terrain.
    pub fn sphere_surface_contact(
        &self,
        from: Vec3,
        to: Vec3,
        radius: f32,
        bridge_open: bool,
    ) -> Option<TerrainSurfaceContact> {
        self.sphere_surface_contact_with_bridges(from, to, radius, bridge_open, false)
    }

    pub fn sphere_surface_contact_with_bridges(
        &self,
        from: Vec3,
        to: Vec3,
        radius: f32,
        bridge_open: bool,
        secondary_bridge_open: bool,
    ) -> Option<TerrainSurfaceContact> {
        let delta = to - from;
        let fixed = self
            .queries()
            .sphere_surface(from, delta, radius, bridge_open, secondary_bridge_open)
            .map(|(fraction, point, normal, id)| TerrainSurfaceContact {
                fraction,
                point,
                normal,
                surface: TerrainSurface::Static(id),
            });
        let moving = self
            .sweep_cover_indexed(from, delta, Vec3::splat(radius), &Ball::new(radius))
            .map(|(index, hit)| TerrainSurfaceContact {
                fraction: hit.fraction,
                point: from + delta * hit.fraction - hit.normal * radius,
                normal: hit.normal,
                surface: TerrainSurface::ArenaCover(index as u32),
            });
        fixed
            .into_iter()
            .chain(moving)
            .min_by(|a, b| a.fraction.total_cmp(&b.fraction))
    }

    pub fn on_bridge(&self, position: Vec3) -> bool {
        self.bridge_contact(position) == Some(BridgeContact::Deck)
    }

    pub fn on_secondary_bridge(&self, position: Vec3) -> bool {
        self.secondary_bridge_contact(position) == Some(BridgeContact::Deck)
    }

    pub fn on_any_bridge(&self, position: Vec3) -> bool {
        self.on_bridge(position) || self.on_secondary_bridge(position)
    }

    /// Identify the surface beneath a hero where the shortcut overlaps solid terrain.
    pub fn bridge_contact(&self, position: Vec3) -> Option<BridgeContact> {
        self.anchor.as_ref()?;
        self.deck_bridge_contact(self.shortcut(), position)
    }

    /// Identify the surface beneath a hero on the mirrored secondary Storm Bridge.
    pub fn secondary_bridge_contact(&self, position: Vec3) -> Option<BridgeContact> {
        let deck = self.secondary_shortcut()?;
        self.deck_bridge_contact(deck, position)
    }

    fn deck_bridge_contact(&self, deck: &Deck, position: Vec3) -> Option<BridgeContact> {
        let feet = position.y - 1.0;
        let height = deck
            .height_at(position)
            .filter(|height| (feet - height).abs() < MAX_STEP_DOWN)?;
        // Keep the bridge under a capsule until its entire footprint has a landing.
        if self
            .support_at(position, feet, HERO_CAPSULE_RADIUS, None, None, false)
            .is_none()
        {
            return Some(BridgeContact::Deck);
        }
        let along = (deck.rotation.conjugate() * (position.with_y(height) - deck.center)).z;
        Some(BridgeContact::Landing(usize::from(along > 0.0)))
    }

    pub fn predict_hero_movement(
        &self,
        position: Vec3,
        direction: Vec3,
        seconds: f32,
        speed_multiplier: f32,
        bridge_open: bool,
    ) -> Vec3 {
        self.predict_hero_movement_with_bridges(
            position,
            direction,
            seconds,
            speed_multiplier,
            bridge_open,
            false,
        )
    }

    pub fn predict_hero_movement_with_bridges(
        &self,
        position: Vec3,
        direction: Vec3,
        seconds: f32,
        speed_multiplier: f32,
        bridge_open: bool,
        secondary_bridge_open: bool,
    ) -> Vec3 {
        if self.has_moving_cover() && position.y > 1.001 {
            return position;
        }
        let Some(heading) = direction.with_y(0.0).try_normalize() else {
            return position;
        };
        self.move_grounded_with_bridges(
            position,
            heading * crate::commands::PLAYER_SPEED * seconds * speed_multiplier,
            true,
            bridge_open,
            secondary_bridge_open,
            GroundedBody::Hero,
        )
    }

    pub(crate) fn move_capsule(
        &self,
        start: Vec3,
        step: Vec3,
        slide: bool,
        bridge_open: bool,
    ) -> Vec3 {
        self.move_grounded(start, step, slide, bridge_open, GroundedBody::Hero)
    }

    pub(crate) fn move_capsule_with_bridges(
        &self,
        start: Vec3,
        step: Vec3,
        slide: bool,
        bridge_open: bool,
        secondary_bridge_open: bool,
    ) -> Vec3 {
        self.move_grounded_with_bridges(
            start,
            step,
            slide,
            bridge_open,
            secondary_bridge_open,
            GroundedBody::Hero,
        )
    }

    pub(crate) fn move_minion(&self, start: Vec3, step: Vec3, slide: bool) -> Vec3 {
        self.move_grounded(start, step, slide, false, GroundedBody::Minion)
    }

    pub(crate) fn move_grounded(
        &self,
        start: Vec3,
        step: Vec3,
        slide: bool,
        bridge_open: bool,
        body: GroundedBody,
    ) -> Vec3 {
        self.move_grounded_with_bridges(start, step, slide, bridge_open, false, body)
    }

    pub(crate) fn move_grounded_with_bridges(
        &self,
        start: Vec3,
        step: Vec3,
        slide: bool,
        bridge_open: bool,
        secondary_bridge_open: bool,
        body: GroundedBody,
    ) -> Vec3 {
        let footprint = match body {
            GroundedBody::Hero => crate::CollisionFootprint::terrain_probe(start),
            GroundedBody::Minion => crate::CollisionFootprint::minion(start),
            GroundedBody::Wall => unreachable!("a wall needs its own footprint"),
        };
        self.solve_grounded(
            footprint,
            step,
            slide,
            bridge_open,
            secondary_bridge_open,
            body,
            false,
            std::iter::empty(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn move_with_bodies(
        &self,
        footprint: crate::CollisionFootprint,
        step: Vec3,
        slide: bool,
        bridge_open: bool,
        body: GroundedBody,
        interaction: crate::physics::locomotion::BodyInteraction,
        blockers: impl Iterator<Item = crate::CollisionFootprint> + Clone,
    ) -> Vec3 {
        self.move_with_bodies_and_bridges(
            footprint,
            step,
            slide,
            bridge_open,
            false,
            body,
            interaction,
            blockers,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn move_with_bodies_and_bridges(
        &self,
        footprint: crate::CollisionFootprint,
        step: Vec3,
        slide: bool,
        bridge_open: bool,
        secondary_bridge_open: bool,
        body: GroundedBody,
        interaction: crate::physics::locomotion::BodyInteraction,
        blockers: impl Iterator<Item = crate::CollisionFootprint> + Clone,
    ) -> Vec3 {
        use crate::physics::locomotion::BodyInteraction;

        if interaction == BodyInteraction::PassThrough {
            let end = self.solve_grounded(
                footprint,
                step,
                slide,
                bridge_open,
                secondary_bridge_open,
                body,
                false,
                blockers.clone().filter(|other| !other.phaseable()),
            );
            let landing = footprint.at(end);
            if !blockers
                .clone()
                .chain(self.core_blockers())
                .any(|other| landing.overlaps(other))
            {
                return end;
            }
        }
        self.solve_grounded(
            footprint,
            step,
            slide,
            bridge_open,
            secondary_bridge_open,
            body,
            false,
            blockers,
        )
    }

    pub(crate) fn slide_walking_body(
        &self,
        footprint: crate::CollisionFootprint,
        step: Vec3,
        bridge_open: bool,
        body: GroundedBody,
        blockers: impl Iterator<Item = crate::CollisionFootprint> + Clone,
    ) -> Vec3 {
        self.slide_walking_body_with_bridges(footprint, step, bridge_open, false, body, blockers)
    }

    pub(crate) fn slide_walking_body_with_bridges(
        &self,
        footprint: crate::CollisionFootprint,
        step: Vec3,
        bridge_open: bool,
        secondary_bridge_open: bool,
        body: GroundedBody,
        blockers: impl Iterator<Item = crate::CollisionFootprint> + Clone,
    ) -> Vec3 {
        self.solve_grounded(
            footprint,
            step,
            true,
            bridge_open,
            secondary_bridge_open,
            body,
            true,
            blockers,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn solve_grounded(
        &self,
        footprint: crate::CollisionFootprint,
        step: Vec3,
        slide: bool,
        bridge_open: bool,
        secondary_bridge_open: bool,
        body: GroundedBody,
        walking: bool,
        blockers: impl Iterator<Item = crate::CollisionFootprint> + Clone,
    ) -> Vec3 {
        let start = footprint.position;
        if matches!(body, GroundedBody::Hero) && self.has_moving_cover() && start.y > 1.001 {
            return start;
        }
        let (radius, ground_offset) = match body {
            GroundedBody::Hero => (HERO_CAPSULE_RADIUS, 1.0),
            GroundedBody::Minion => (MINION_RADIUS, MINION_RADIUS),
            GroundedBody::Wall => (footprint.radius, -footprint.bottom),
        };
        let shortcut = (self.anchor.is_some()
            && matches!(body, GroundedBody::Hero)
            && (bridge_open || self.on_bridge(start)))
        .then(|| self.shortcut());
        let secondary = (matches!(body, GroundedBody::Hero)
            && (secondary_bridge_open || self.on_secondary_bridge(start)))
        .then(|| self.secondary_shortcut())
        .flatten();
        let allow_drops = matches!(body, GroundedBody::Hero | GroundedBody::Minion);
        let limit = Vec3::new(
            self.bounds[0] * 0.5 - radius,
            0.0,
            self.bounds[1] * 0.5 - radius,
        );
        let clip = |point: Vec3| {
            let point = point.with_y(0.0);
            if self.arena.is_some() {
                point
            } else {
                point.clamp(-limit, limit)
            }
        };
        let mut position = start;
        let mut target = clip(start + step);
        for _ in 0..if slide { 3 } else { 1 } {
            let supported = self.supported_path(
                position,
                target,
                radius,
                ground_offset,
                shortcut,
                secondary,
                allow_drops,
            );
            let delta = supported - position;
            let distance = delta.length();
            if distance <= f32::EPSILON {
                break;
            }
            let moving = footprint.at(position);
            let terrain_hit = self.queries().sweep_motion(body, moving, delta);
            let cover_hit = self
                .has_moving_cover()
                .then(|| match body {
                    GroundedBody::Hero => moving
                        .lobes()
                        .filter_map(|(center, radius)| {
                            self.sweep_cover(
                                center,
                                delta,
                                Vec3::new(radius, radius + HERO_CAPSULE_SEGMENT * 0.5, radius),
                                &Capsule::new_y(HERO_CAPSULE_SEGMENT * 0.5, radius),
                            )
                        })
                        .min_by(|a, b| a.fraction.total_cmp(&b.fraction)),
                    GroundedBody::Minion => {
                        self.sweep_cover(position, delta, Vec3::splat(radius), &Ball::new(radius))
                    }
                    GroundedBody::Wall => {
                        let half = moving.wall_size().expect("wall footprint") * 0.5;
                        self.sweep_cover(
                            position,
                            delta,
                            half,
                            &Cuboid::new(Vector::from_array(half.to_array())),
                        )
                    }
                })
                .flatten();
            let terrain_hit = terrain_hit
                .into_iter()
                .chain(cover_hit)
                .min_by(|a, b| a.fraction.total_cmp(&b.fraction))
                .map(|hit| (hit, SKIN, 1.0));
            let body_hit = blockers
                .clone()
                .chain(self.core_blockers())
                .filter_map(|other| {
                    let hit = moving.sweep(delta, other)?;
                    // Walking against another body loses some tangential travel to friction.
                    let retention = if walking && other.phaseable() {
                        0.78
                    } else {
                        1.0
                    };
                    Some((hit, 0.0005, retention))
                })
                .min_by(|(a, ..), (b, ..)| a.fraction.total_cmp(&b.fraction));
            let Some((hit, skin, retention)) = terrain_hit
                .into_iter()
                .chain(body_hit)
                .min_by(|(a, ..), (b, ..)| a.fraction.total_cmp(&b.fraction))
            else {
                return supported;
            };
            position += delta * (hit.fraction - skin / distance).max(0.0);
            let normal = hit.normal.with_y(0.0).normalize_or_zero();
            let remaining = delta * (1.0 - hit.fraction);
            let tangent = remaining - normal * remaining.dot(normal).min(0.0);
            target = clip(position + tangent * retention);
        }
        position
    }

    #[allow(clippy::too_many_arguments)]
    fn supported_path(
        &self,
        start: Vec3,
        end: Vec3,
        radius: f32,
        offset: f32,
        shortcut: Option<&Deck>,
        secondary_shortcut: Option<&Deck>,
        allow_drops: bool,
    ) -> Vec3 {
        let travel = end - start.with_y(0.0);
        if travel.length_squared() <= f32::EPSILON {
            return start;
        }
        // On the circular floor, two supported endpoints put the entire segment
        // on flat ground. Cover is tested separately by the movement query.
        if self.on_arena_floor(start, radius)
            && let Some(height) = self.support_at(
                end,
                start.y - offset,
                radius,
                shortcut,
                secondary_shortcut,
                allow_drops,
            )
        {
            return end.with_y(height + offset);
        }
        let samples = (travel.length() / SUPPORT_SAMPLE).ceil() as u32;
        let mut last = start;
        for sample in 1..=samples {
            let point = start + travel * (sample as f32 / samples as f32);
            let Some(height) = self.support_at(
                point,
                last.y - offset,
                radius,
                shortcut,
                secondary_shortcut,
                allow_drops,
            ) else {
                // Walk to the edge of the deck, even when a long dash reaches it first.
                let mut gap = point;
                for _ in 0..8 {
                    let mid = last.lerp(gap, 0.5);
                    if let Some(height) = self.support_at(
                        mid,
                        last.y - offset,
                        radius,
                        shortcut,
                        secondary_shortcut,
                        allow_drops,
                    ) {
                        last = mid.with_y(height + offset);
                    } else {
                        gap = mid;
                    }
                }
                break;
            };
            last = point.with_y(height + offset);
        }
        last
    }

    fn decks_at<'a>(
        &'a self,
        point: Vec3,
        shortcut: Option<&'a Deck>,
        secondary_shortcut: Option<&'a Deck>,
    ) -> impl Iterator<Item = &'a Deck> {
        let cell = |point: Vec2| (point / DECK_CELL_SIZE).floor().as_ivec2();
        let decks = self.decks();
        let index = self.deck_cells.get_or_init(|| {
            let mut bins: HashMap<_, Vec<usize>> = HashMap::new();
            for (index, deck) in decks.iter().enumerate() {
                let [min, max] = deck.horizontal_bounds().map(cell);
                for z in min.y..=max.y {
                    for x in min.x..=max.x {
                        bins.entry(IVec2::new(x, z)).or_default().push(index);
                    }
                }
            }
            bins
        });
        index
            .get(&cell(point.xz()))
            .into_iter()
            .flatten()
            .map(|&index| &decks[index])
            .chain(shortcut)
            .chain(secondary_shortcut)
    }

    fn support_at(
        &self,
        point: Vec3,
        feet: f32,
        radius: f32,
        shortcut: Option<&Deck>,
        secondary_shortcut: Option<&Deck>,
        allow_drops: bool,
    ) -> Option<f32> {
        if self.arena.is_some() {
            return ((-MAX_STEP_UP..=MAX_STEP_DOWN).contains(&feet)
                && self.on_arena_floor(point, radius))
            .then_some(0.0);
        }
        let deck_floor = self
            .decks_at(point, shortcut, secondary_shortcut)
            .filter_map(|deck| deck.height_at(point))
            .filter(|height| (feet - MAX_STEP_DOWN..=feet + MAX_STEP_UP).contains(height))
            .filter(|&floor| {
                radius == 0.0
                    || [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z]
                        .into_iter()
                        .all(|side| {
                            let edge = point + side * radius;
                            self.decks_at(edge, shortcut, secondary_shortcut)
                                .filter_map(|deck| deck.height_at(edge))
                                .any(|height| (height - floor).abs() <= MAX_STEP_DOWN + 0.08)
                        })
            })
            .max_by(f32::total_cmp);
        if deck_floor.is_some() {
            return deck_floor;
        }
        allow_drops
            .then(|| self.drop_edge_height(point, feet, radius))
            .flatten()
    }

    fn drop_edge_height(&self, point: Vec3, feet: f32, radius: f32) -> Option<f32> {
        let mut best: Option<f32> = None;
        for edge in &self.drop_edges {
            let from = Vec3::from_array(edge.from);
            let to = Vec3::from_array(edge.to);
            if from.y <= to.y + MAX_STEP_UP {
                continue;
            }
            let span_xz = (to - from).xz();
            let span = span_xz.length();
            if span <= 0.01 {
                continue;
            }
            let forward = span_xz / span;
            let side = Vec2::new(-forward.y, forward.x);
            let rel = point.xz() - from.xz();
            let along = rel.dot(forward);
            let across = rel.dot(side).abs();
            let half_width = (edge.width * 0.5 - radius).max(0.25);
            if across > half_width || along < -0.75 || along > span + 0.75 {
                continue;
            }
            if feet < to.y - MAX_STEP_DOWN || feet > from.y + MAX_STEP_UP + 0.15 {
                continue;
            }
            let t = (along / span).clamp(0.0, 1.0);
            let corridor_y = from.y + (to.y - from.y) * t;
            // Strictly one-way downward: never allow climbing back up a drop ledge.
            if corridor_y <= feet + 0.001 && corridor_y >= to.y - 0.001 {
                best = Some(best.map_or(corridor_y, |prev| prev.max(corridor_y)));
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn jungle_gate_closes_the_shortcut_without_blocking_the_lane() {
        use std::collections::{HashSet, VecDeque};

        fn can_walk(map: &Terrain, start: (i32, i32), goal: (i32, i32)) -> bool {
            let mut seen = HashSet::from([start]);
            let mut queue = VecDeque::from([start]);
            while let Some((x, z)) = queue.pop_front() {
                if (x, z) == goal {
                    return true;
                }
                let from = Vec3::new(x as f32, -1.0, z as f32);
                for (dx, dz) in [
                    (1, 0),
                    (-1, 0),
                    (0, 1),
                    (0, -1),
                    (1, 1),
                    (1, -1),
                    (-1, 1),
                    (-1, -1),
                ] {
                    let next = (x + dx, z + dz);
                    if !(-180..=-145).contains(&next.0)
                        || !(2..=36).contains(&next.1)
                        || seen.contains(&next)
                    {
                        continue;
                    }
                    let target = Vec3::new(next.0 as f32, -1.0, next.1 as f32);
                    if map
                        .move_capsule(from, target - from, false, false)
                        .distance_squared(target)
                        < 0.0001
                    {
                        seen.insert(next);
                        queue.push_back(next);
                    }
                }
            }
            false
        }

        let with_gate = |open: bool| {
            let mut map =
                Terrain::from_ron(include_str!("../../../assets/maps/gale_reach.ron")).unwrap();
            let mut gate = map.pushables[0].bounds.clone();
            if open {
                gate.center[0] -= 8.0;
            }
            map.cover.push(gate);
            map
        };
        let closed = with_gate(false);
        assert!(
            !can_walk(&closed, (-156, 19), (-164, 19)),
            "walked around the closed gate"
        );
        assert!(
            !can_walk(&closed, (-164, 19), (-156, 19)),
            "walked around the closed gate from the lane"
        );
        assert!(
            can_walk(&closed, (-180, 15), (-180, 30)),
            "the gate blocks the main lane"
        );
        let open = with_gate(true);
        assert!(
            can_walk(&open, (-156, 19), (-164, 19)),
            "the opened shortcut is impassable"
        );
    }
    #[test]
    fn pushable_surface_defaults_to_stone_and_accepts_wood_and_dirt() {
        for (field, expected) in [
            ("", super::PushSurface::Stone),
            (", surface: Dirt", super::PushSurface::Dirt),
            (", surface: Wood", super::PushSurface::Wood),
        ] {
            let input = format!(
                "(bounds: (center: (0.0, 0.0, 0.0), size: (1.0, 1.0, 1.0)), transfer: 0.2{field})"
            );
            let site: super::PushableSite = ron::from_str(&input).unwrap();
            assert_eq!(site.surface, expected);
        }
    }
    use super::*;

    #[test]
    fn zone_reach_follows_slopes_and_stops_at_open_water() {
        let mut map: Terrain =
            Terrain::from_ron(include_str!("../testdata/combat_arena.ron")).unwrap();
        map.cover.clear();
        let deck = |start, end| DeckSpec {
            start,
            end,
            width: 4.0,
            thickness: 0.6,
        };
        map.surfaces = vec![
            deck([-4.0, 0.0, 0.0], [0.0, 0.6, 0.0]),
            deck([0.7, 0.6, 0.0], [4.0, 0.6, 0.0]),
        ];
        let origin = Vec3::new(-2.0, 0.3, 0.0);
        let reached = map.zone_reach(origin, Vec3::new(1.0, 0.0, 0.0), false);
        assert!(reached.x.abs() < 0.002);
        assert!((reached.y - 0.6).abs() < 0.002);
    }

    #[test]
    fn indexed_deck_candidates_preserve_support_at_seams() {
        let map = Terrain::gale_reach();
        for deck in map.decks() {
            let [min, max] = deck.horizontal_bounds();
            for point in [
                min,
                max,
                min.lerp(max, 0.5),
                Vec2::new(min.x, max.y),
                Vec2::new(max.x, min.y),
            ] {
                let point = Vec3::new(point.x, 0.0, point.y);
                let expected: Vec<_> = map
                    .decks()
                    .iter()
                    .filter_map(|deck| deck.height_at(point))
                    .collect();
                let actual: Vec<_> = map
                    .decks_at(point, None, None)
                    .filter_map(|deck| deck.height_at(point))
                    .collect();
                assert_eq!(actual, expected, "at {point}");
            }
        }
    }

    #[test]
    fn rock_spires_stop_shots_at_the_convex_mesh() {
        let map = Terrain::gale_reach();
        for side in [-1.0, 1.0] {
            let center = Vec3::new(side * 10.0, 2.0, side * -115.0);
            let cast_down = |point: Vec3| {
                map.sphere_cast(
                    (point + Vec3::Y * 9.0).to_array(),
                    point.to_array(),
                    crate::PROJECTILE_RADIUS,
                )
            };
            assert!(cast_down(center).is_some());
            let empty_corner = center + Vec3::new(-side * 8.55, 0.0, -side * 7.2);
            assert!(cast_down(empty_corner).is_none());
        }
    }

    #[test]
    fn gale_reach_rotations_follow_the_mapped_ramps() {
        let map = Terrain::gale_reach();
        for path in &map.connections {
            for pair in path.windows(2) {
                let mut position = Vec3::from_array(pair[0]) + Vec3::Y;
                let target = Vec3::from_array(pair[1]) + Vec3::Y;
                for _ in 0..(position.distance(target) * 12.0) as u32 {
                    if position.distance(target) < 0.12 {
                        break;
                    }
                    position = map.move_capsule(
                        position,
                        (target - position).with_y(0.0).clamp_length_max(0.13),
                        true,
                        false,
                    );
                }
                assert!(
                    position.distance(target) < 0.12,
                    "{pair:?} stopped at {position}"
                );
            }
        }
    }

    #[test]
    fn the_outer_stormway_ledges_do_not_connect_to_other_lanes() {
        let map = Terrain::gale_reach();
        let mid = &map.lanes[1].waypoints;
        for index in [2, mid.len() - 4] {
            let start =
                Vec3::from_array(mid[index]).lerp(Vec3::from_array(mid[index + 1]), 0.5) + Vec3::Y;
            for side in [-1.0, 1.0] {
                let mut position = start;
                for _ in 0..240 {
                    position = map.move_capsule(position, Vec3::Z * side * 0.14, true, false);
                }
                let distance = position.distance(start);
                assert!(
                    (5.0..17.0).contains(&distance),
                    "{start} reached {position}"
                );
            }
        }
    }

    #[test]
    fn stacked_center_spans_have_no_direct_lane_exits() {
        let map = Terrain::gale_reach();
        for from in &map.lanes {
            let center = from.waypoints.len() / 2;
            let start = Vec3::from_array(from.waypoints[center]) + Vec3::Y;
            for to in map.lanes.iter().filter(|other| other.id != from.id) {
                let mid = to.waypoints.len() / 2;
                for index in [mid - 1, mid + 1] {
                    let destination = Vec3::from_array(to.waypoints[index]) + Vec3::Y;
                    let reached = map.move_capsule(start, destination - start, false, false);
                    assert!(
                        reached.distance(destination) > 1.5,
                        "{} crossed straight into {} at {reached}",
                        from.name,
                        to.name
                    );
                }
            }
        }
    }

    #[test]
    fn stormway_ruins_screen_the_alcoves_and_leave_the_main_shooting_lane_open() {
        let map = Terrain::gale_reach();
        let bolt = |start: Vec3, end: Vec3| {
            map.sphere_cast(start.to_array(), end.to_array(), crate::PROJECTILE_RADIUS)
        };
        assert!(bolt(Vec3::new(-31.5, 0.5, -23.52), Vec3::new(31.5, 0.5, 23.52)).is_none());
        for mirror in [-1.0_f32, 1.0] {
            let point = |x, y, z| Vec3::new(x * (1.5 * mirror), y, z * (1.6 * mirror));
            let high_road = point(9.0, 8.0, 13.68);
            let alcove = point(-11.518, 1.0, 20.204);
            assert!(bolt(high_road, alcove).is_some());

            let corner = point(-8.0, 1.0, 3.0);
            let exposed = point(-8.0, 1.0, -5.0);
            assert!(bolt(exposed, corner).is_some());
            let route = [
                corner,
                point(-5.5, 1.0, 3.0),
                point(-5.5, 1.0, -5.0),
                exposed,
            ];
            for edge in route.windows(2) {
                let reached = map.move_capsule(edge[0], edge[1] - edge[0], false, false);
                assert!(reached.distance(edge[1]) < 0.05, "blocked at {reached}");
            }
        }
    }

    #[test]
    fn high_road_side_ramps_offer_cover_until_the_outer_tower_corner() {
        let map = Terrain::gale_reach();
        for mirror in [-1.0_f32, 1.0] {
            let point = |x, y, z| Vec3::new(x * (1.5 * mirror), y, z * (1.6 * mirror));
            let exposed_lane = point(-58.0, 6.2, -121.7);
            let lower_ramp = point(-79.0, 5.0, -119.0);
            let staging = point(-83.0, 5.0, -131.0);
            let exit = point(-75.8, 5.0, -139.0);
            let tower = point(-72.948, 4.9, -139.503);
            for (from, to) in [(exposed_lane, lower_ramp), (tower, staging)] {
                assert!(
                    map.sphere_cast(from.to_array(), to.to_array(), crate::PROJECTILE_RADIUS)
                        .is_some(),
                    "exposed shot from {from} to {to}"
                );
            }
            assert!(exit.distance(tower) < 4.6);
            assert!(
                map.sphere_cast(exit.to_array(), tower.to_array(), crate::PROJECTILE_RADIUS)
                    .is_none()
            );
        }
    }

    #[test]
    fn mooring_yards_have_hard_cover_and_room_to_circle_the_warehouse() {
        let map = Terrain::gale_reach();
        for mirror in [-1.0, 1.0] {
            let point = |x, z| Vec3::new(x * (1.5 * mirror), -2.0, z * (1.6 * mirror));
            let outside = point(-91.5, 61.2);
            let through = point(-77.5, 61.2);
            assert!(
                map.sphere_cast(outside.to_array(), through.to_array(), 0.096)
                    .is_some()
            );
            let stopped = map.move_capsule(outside, through - outside, false, false);
            assert!(stopped.distance(through) > 10.0);

            let route = [
                point(-91.5, 54.5),
                point(-91.5, 66.9),
                point(-77.5, 66.9),
                point(-77.5, 54.5),
            ];
            for edge in route.windows(2) {
                let reached = map.move_capsule(edge[0], edge[1] - edge[0], false, false);
                assert!(reached.distance(edge[1]) < 0.05, "blocked at {reached}");
            }
            let quay = route[1];
            let edge = map.move_capsule(quay, Vec3::Z * mirror * 9.0, false, false);
            assert!((108.0..110.0).contains(&edge.z.abs()));
        }
    }

    #[test]
    fn the_shortcut_and_anchor_are_filtered_by_query_purpose() {
        let map = Terrain::gale_reach();
        let anchor = Vec3::from_array(map.anchor().position);
        assert!(map.anchor_contains(anchor + Vec3::Y));
        assert!(!map.anchor_contains(anchor + Vec3::Y * 2.1));
        assert!(!map.anchor_contains(anchor + Vec3::X * (map.anchor().radius + 0.1)));
        let top = (anchor + Vec3::Y * 1.75).to_array();
        let feet = (anchor + Vec3::Y * 0.3).to_array();
        assert!(map.sphere_cast_in_match(top, feet, 0.1, true).is_none());

        let [a, b] = map.shortcut_endpoints();
        let span = a.lerp(b, 0.5);
        let start = (span + Vec3::Y).to_array();
        let end = (span - Vec3::Y).to_array();
        assert!(map.sphere_cast_in_match(start, end, 0.1, false).is_none());
        let bridge_hit = map.sphere_cast_in_match(start, end, 0.1, true).unwrap();
        assert!((bridge_hit - 0.45).abs() < 0.005);
    }

    #[test]
    fn gale_reach_routes_have_distinct_lengths_and_continuous_support() {
        let map = Terrain::gale_reach();
        assert!(map.bounds[0] >= 630.0 && map.bounds[1] >= 570.0);
        let mut lengths = Vec::new();
        let mut blocked = Vec::new();
        for (index, lane) in map.lanes.iter().enumerate() {
            let route: Vec<_> = map.lane_route(index, Team::Tide).collect();
            assert_eq!(
                route,
                map.lane_route(index, Team::Gale)
                    .map(|p| Vec3::new(-p.x, p.y, -p.z))
                    .collect::<Vec<_>>()
            );
            let mut length = 0.0;
            for (i, edge) in route.windows(2).enumerate() {
                let start = edge[0] + Vec3::Y * MINION_RADIUS;
                let end = edge[1] + Vec3::Y * MINION_RADIUS;
                let desired = if i + 2 == route.len() {
                    end + (start - end).normalize() * (crate::CORE_RADIUS + MINION_RADIUS + 0.005)
                } else {
                    end
                };
                let reached = map.move_minion(start, desired - start, true);
                if reached.distance(desired) >= 0.05 {
                    blocked.push(format!(
                        "{} from {start} to {desired} stopped at {reached}",
                        lane.name
                    ));
                }
                length += start.distance(end);
            }
            lengths.push(length);
        }
        assert!(blocked.is_empty(), "{}", blocked.join("\n"));
        assert!(
            lengths[0] > lengths[2] && lengths[2] > lengths[1],
            "{lengths:?}"
        );
        for path in &map.connections {
            for edge in path.windows(2) {
                let start = Vec3::from_array(edge[0]) + Vec3::Y;
                let end = Vec3::from_array(edge[1]) + Vec3::Y;
                let reached = map.move_capsule(start, end - start, false, false);
                if reached.distance(end) >= 0.05 {
                    blocked.push(format!(
                        "lane junction from {start} to {end} stopped at {reached}"
                    ));
                }
            }
        }
        assert!(blocked.is_empty(), "{}", blocked.join("\n"));
        assert!(lengths[1] >= 545.0, "{lengths:?}");
        let towers = crate::MatchState::new(crate::HeroId::Sable);
        for lane in &map.lanes {
            for team in [Team::Tide, Team::Gale] {
                let line: Vec<_> = map
                    .towers
                    .iter()
                    .zip(towers.towers())
                    .filter(|(site, _)| site.team == team && site.lane.as_ref() == Some(&lane.id))
                    .map(|(_, tower)| tower)
                    .collect();
                assert_eq!(line.len(), 3);
                for pair in line.windows(2) {
                    let gap = pair[0].position.distance(pair[1].position)
                        - pair[0].attack_range()
                        - pair[1].attack_range();
                    assert!(
                        gap >= 24.0,
                        "{} has only {gap:.1}m between tower ranges",
                        lane.name
                    );
                }
            }
        }
        for (lane, edge, direction) in [
            (0, 2, Vec3::Z),
            (0, 7, Vec3::NEG_Z),
            (2, 2, Vec3::NEG_Z),
            (2, 7, Vec3::Z),
        ] {
            let points = &map.lanes[lane].waypoints;
            let side = Vec3::from_array(points[edge]).lerp(Vec3::from_array(points[edge + 1]), 0.5)
                + Vec3::Y;
            let reached = map.move_capsule(side, direction * 45.0, false, false);
            assert!(reached.distance(side) < 23.0, "{side} to {reached}");
        }
    }

    #[test]
    fn ground_follows_a_ramp_and_stays_on_the_correct_deck_at_a_crossing() {
        let mut map: Terrain =
            Terrain::from_ron(include_str!("../testdata/combat_arena.ron")).unwrap();
        map.bounds = [30.0, 30.0];
        map.cover.clear();
        let deck = |start, end| DeckSpec {
            start,
            end,
            width: 4.0,
            thickness: 0.65,
        };
        map.surfaces = vec![
            deck([-8.0, 0.0, 0.0], [-4.0, 0.0, 0.0]),
            deck([-4.0, 0.0, 0.0], [4.0, 2.5, 0.0]),
            deck([4.0, 2.5, 0.0], [8.0, 2.5, 0.0]),
            deck([0.0, -2.0, -6.0], [0.0, -2.0, 6.0]),
        ];
        let start = Vec3::new(-6.0, 1.0, 0.0);
        let high = map.move_capsule(start, Vec3::X * 12.0, false, true);
        assert!(high.distance(Vec3::new(6.0, 3.5, 0.0)) < 0.01);
        let edge = map.move_capsule(high, Vec3::X * 6.0, false, true);
        assert!((edge.x - (8.0 - HERO_CAPSULE_RADIUS)).abs() < 0.003);
        assert_eq!(edge.y, 3.5);
        let lower = map.move_capsule(Vec3::new(0.0, -1.0, -4.0), Vec3::Z * 8.0, false, true);
        assert_eq!(lower, Vec3::new(0.0, -1.0, 4.0));
        let hit = map
            .sphere_cast([0.0, 8.0, 0.0], [0.0, -3.0, 0.0], 0.1)
            .unwrap();
        assert!((0.59..0.62).contains(&hit));
        let surface = map
            .sphere_surface_contact(
                Vec3::new(0.0, 8.0, 0.0),
                Vec3::new(0.0, -3.0, 0.0),
                0.1,
                false,
            )
            .unwrap();
        assert!((surface.fraction - hit).abs() < 0.001);
        assert!(surface.normal.dot(Vec3::Y) > 0.8);
    }

    #[test]
    fn a_capsule_can_step_up_a_low_riser_but_cannot_cross_a_ledge() {
        let mut map: Terrain =
            Terrain::from_ron(include_str!("../testdata/combat_arena.ron")).unwrap();
        map.cover.clear();
        map.surfaces = [(-5.0, -1.0, 0.0), (-1.0, 3.0, 0.22), (3.0, 7.0, -0.4)]
            .into_iter()
            .map(|(start, end, height)| DeckSpec {
                start: [start, height, 0.0],
                end: [end, height, 0.0],
                width: 4.0,
                thickness: 0.5,
            })
            .collect();

        let start = Vec3::new(-3.0, 1.0, 0.0);
        let riser = map.move_capsule(start, Vec3::X * 3.0, true, false);
        assert!(riser.distance(Vec3::new(0.0, 1.22, 0.0)) < 0.003);

        let edge = map.move_capsule(riser, Vec3::X * 6.0, false, false);
        assert!((edge.x - (3.0 - HERO_CAPSULE_RADIUS)).abs() < 0.003);
        assert_eq!(edge.y, riser.y);
        let below = map.move_capsule(Vec3::new(5.0, 0.6, 0.0), Vec3::NEG_X * 6.0, true, false);
        assert!((below.x - (3.0 + HERO_CAPSULE_RADIUS)).abs() < 0.003);
        assert!((below.y - 0.6).abs() < 0.003);
    }
}
