//! Lightweight, Crosswinds-themed animated 3D hero loading screen and shader
//! compilation HUD.
//!
//! Renders immediately on frame 1 using only built-in `StandardMaterial` and
//! Bevy UI (zero custom WESL shaders required) while heavy match shaders, ocean
//! FFT pipelines, procedural coastline geometry, and map GLBs warm up
//! incrementally across frames.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::{
    light::NotShadowCaster,
    pbr::{DistanceFog, FogFalloff},
    prelude::*,
    ui::UiTransform,
    world_serialization::WorldInstanceReady,
};
use crosswinds_sim::HeroId;

use crate::{
    COAST_HAZE_DENSITY, CameraRig, HORIZON, cel_shading,
    loading::{LoadingPreview, StageStatus, WarmupStage, WarmupTracker},
    menu::Screen,
    ui_style as style,
};

/// World-space anchor for the isolated loading diorama (well clear of Gale
/// Reach and the spectral ocean plane).
pub(crate) const LOADING_STAGE_ORIGIN: Vec3 = Vec3::new(0.0, 260.0, 0.0);

/// Position tucked inside the opaque basalt pier plinth where tiny warmup
/// probes are placed briefly during shader compilation so Bevy extracts and
/// compiles every custom WESL pipeline without visual clutter.
pub(crate) const WARMUP_PROBE_POSITION: Vec3 = Vec3::new(0.0, 260.22, 0.0);

pub(crate) const LOADING_FOG_COLOR: Color = Color::srgb(0.055, 0.105, 0.165);
pub(crate) const LOADING_FOG_DENSITY: f32 = 0.016;

const PLINTH_TOP_Y: f32 = 0.50;
const HERO_CYCLE_SECONDS: f32 = 3.2;
const HERO_TRANSITION_SECONDS: f32 = 0.34;
const PARTICLE_COUNT: usize = 56;

const HERO_ORDER: [HeroId; 5] = [
    HeroId::Brann,
    HeroId::Sable,
    HeroId::Ione,
    HeroId::Pip,
    HeroId::Kestral,
];

pub(crate) struct LoadingScene;

impl Plugin for LoadingScene {
    fn build(&self, app: &mut App) {
        app.init_resource::<ShowcaseState>()
            .add_systems(OnEnter(Screen::Loading), spawn_loading_scene)
            .add_systems(OnExit(Screen::Loading), despawn_loading_scene)
            .add_systems(
                Update,
                (
                    advance_showcase_clock,
                    animate_loading_camera,
                    animate_loading_heroes,
                    animate_stage_props_and_particles,
                    update_loading_hud,
                )
                    .chain()
                    .run_if(in_state(Screen::Loading)),
            );
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LoadingJointKind {
    Body,
    Leg,
    Arm,
    Mantle,
}

impl LoadingJointKind {
    pub(crate) fn from_node(name: &str) -> Option<(Self, f32)> {
        if name == "Body" {
            return Some((Self::Body, 0.0));
        }
        let (joint, side) = name.split_once('.')?;
        let side = match side {
            "-1" => -1.0,
            "1" => 1.0,
            _ => return None,
        };
        let kind = match joint {
            "Leg" => Self::Leg,
            "Arm" => Self::Arm,
            "Mantle" => Self::Mantle,
            _ => return None,
        };
        Some((kind, side))
    }
}

#[derive(Clone, Copy)]
struct HeroVignetteMeta {
    slug: &'static str,
    title: &'static str,
    action_caption: &'static str,
    accent: Color,
    emissive: LinearRgba,
}

const fn hero_meta(hero: HeroId) -> HeroVignetteMeta {
    match hero {
        HeroId::Brann => HeroVignetteMeta {
            slug: "brann",
            title: "Brann, Anchor Keeper",
            action_caption: "Bracing the Storm Anchor",
            accent: Color::srgb(0.28, 0.86, 0.78),
            emissive: LinearRgba::rgb(0.55, 2.2, 1.95),
        },
        HeroId::Sable => HeroVignetteMeta {
            slug: "sable",
            title: "Sable, Rigging Scout",
            action_caption: "Sighting the Rigging Wind",
            accent: Color::srgb(0.55, 0.92, 0.48),
            emissive: LinearRgba::rgb(1.1, 2.3, 0.9),
        },
        HeroId::Ione => HeroVignetteMeta {
            slug: "ione",
            title: "Ione, Storm Caller",
            action_caption: "Channeling Static Surge",
            accent: Color::srgb(0.54, 0.62, 1.0),
            emissive: LinearRgba::rgb(1.0, 1.2, 3.0),
        },
        HeroId::Pip => HeroVignetteMeta {
            slug: "pip",
            title: "Pip, the Waymaker",
            action_caption: "Balancing Express Parcel",
            accent: Color::srgb(0.98, 0.66, 0.34),
            emissive: LinearRgba::rgb(2.4, 1.35, 0.55),
        },
        HeroId::Kestral => HeroVignetteMeta {
            slug: "kestral",
            title: "Kestral, the Rig-Dancer",
            action_caption: "Flourishing Twin Scimitars",
            accent: Color::srgb(0.32, 0.90, 0.84),
            emissive: LinearRgba::rgb(0.6, 2.4, 2.1),
        },
    }
}

/// Returns `(y_lift_above_plinth, uniform_scale)` so each articulated hero's
/// boots rest cleanly on top of the basalt pier deck regardless of GLB origin.
pub(crate) fn hero_plinth_placement(hero: HeroId) -> (f32, f32) {
    match hero {
        // Brann, Sable, Ione, and Pip share y_min = -0.94 in their GLBs.
        HeroId::Brann => (0.94, 1.04),
        HeroId::Sable => (0.94, 1.02),
        HeroId::Ione => (0.94, 0.96),
        HeroId::Pip => (0.94, 1.08),
        // Kestral's GLB has y_min = -0.015 and height ~1.255m; scale up to match silhouette.
        HeroId::Kestral => (0.02, 1.34),
    }
}

/// Organic dual-harmonic storm gust envelope in `[0.0, 1.0]`.
pub(crate) fn wind_gust(elapsed: f32) -> f32 {
    let primary = (elapsed * 1.65).sin();
    let secondary = (elapsed * 4.15 + 0.85).sin();
    (0.52 + 0.33 * primary + 0.15 * secondary).clamp(0.0, 1.0)
}

/// Computes `(hero_index, local_cycle_time, scale_factor_0_to_1)` for the
/// cycling hero vignette.
pub(crate) fn hero_cycle_state(elapsed: f32, start_offset: usize) -> (usize, f32, f32) {
    let t = elapsed.max(0.0);
    let slot = (t / HERO_CYCLE_SECONDS).floor() as usize;
    let local = t - (slot as f32) * HERO_CYCLE_SECONDS;
    let index = (start_offset + slot) % HERO_ORDER.len();
    let enter = (local / HERO_TRANSITION_SECONDS).clamp(0.0, 1.0);
    let exit = ((HERO_CYCLE_SECONDS - local) / HERO_TRANSITION_SECONDS).clamp(0.0, 1.0);
    let ease = |x: f32| x * x * (3.0 - 2.0 * x);
    let scale = ease(enter).min(ease(exit));
    (index, local, scale.clamp(0.0, 1.0))
}

/// Slow orbital diorama camera centered on the hero plinth.
pub(crate) fn orbital_camera_transform(origin: Vec3, elapsed: f32) -> Transform {
    let azimuth = -0.38 + elapsed * 0.22;
    let radius = 4.65 + 0.14 * (elapsed * 0.45).sin();
    let height = 1.88 + 0.12 * (elapsed * 0.65).sin();
    let eye = origin + Vec3::new(azimuth.sin() * radius, height, azimuth.cos() * radius);
    let focus = origin + Vec3::new(0.0, 1.18, 0.0);
    Transform::from_translation(eye).looking_at(focus, Vec3::Y)
}

/// Custom bespoke loading-screen joint choreography for every articulated hero.
/// Returns `(local_rotation_offset, local_position_offset)` relative to rest pose.
pub(crate) fn hero_loading_pose(
    hero: HeroId,
    kind: LoadingJointKind,
    side: f32,
    elapsed: f32,
) -> (Quat, Vec3) {
    let gust = wind_gust(elapsed);
    let breath = (elapsed * 2.1).sin();

    match hero {
        // Brann: wide braced stance, rhythmic weighty anchor heft & settle into the gale.
        HeroId::Brann => {
            let heft_wave = ((elapsed * 1.75).sin() * 0.5 + 0.5).powf(1.4);
            let strain = (elapsed * 11.0).sin() * 0.018 * heft_wave;
            match kind {
                LoadingJointKind::Body => {
                    let rot = Quat::from_rotation_y(-0.18 + 0.24 * heft_wave)
                        * Quat::from_rotation_z(-0.05 * gust + 0.04 * heft_wave)
                        * Quat::from_rotation_x(0.06 * gust - 0.08 * heft_wave);
                    (rot, Vec3::new(0.0, 0.025 * breath - 0.02 * heft_wave, 0.0))
                }
                LoadingJointKind::Leg => {
                    let rot = Quat::from_rotation_z(side * 0.14)
                        * Quat::from_rotation_x(side * 0.10 + 0.05 * heft_wave * side);
                    (rot, Vec3::ZERO)
                }
                LoadingJointKind::Arm => {
                    if side > 0.0 {
                        // Anchor arm hefts forward & upward and steadies against the storm wind.
                        let rot = Quat::from_rotation_y(-0.18 + 0.28 * heft_wave)
                            * Quat::from_rotation_z(0.14 - 0.18 * heft_wave)
                            * Quat::from_rotation_x(0.55 + 0.62 * heft_wave + strain);
                        (rot, Vec3::ZERO)
                    } else {
                        // Shield-brace off-arm leans forward into the wind and counterbalances each heft.
                        let rot = Quat::from_rotation_y(0.28 + 0.15 * gust - 0.18 * heft_wave)
                            * Quat::from_rotation_z(-0.28 - 0.10 * heft_wave)
                            * Quat::from_rotation_x(0.72 + 0.18 * gust - 0.20 * heft_wave);
                        (rot, Vec3::ZERO)
                    }
                }
                LoadingJointKind::Mantle => (Quat::from_rotation_x(0.22 + 0.24 * gust), Vec3::ZERO),
            }
        }

        // Sable: agile archer stance, sighting across the horizon & flexing her bowstring.
        HeroId::Sable => {
            let draw = ((elapsed * 1.9).sin() * 0.5 + 0.5).powf(1.6);
            let scan = (elapsed * 0.95).sin();
            match kind {
                LoadingJointKind::Body => {
                    let rot = Quat::from_rotation_y(0.34 + 0.22 * scan)
                        * Quat::from_rotation_z(0.04 * gust)
                        * Quat::from_rotation_x(-0.04 * draw);
                    (rot, Vec3::new(0.0, 0.02 * breath, 0.0))
                }
                LoadingJointKind::Leg => {
                    let rot = Quat::from_rotation_z(side * 0.11)
                        * Quat::from_rotation_x(if side > 0.0 { -0.18 } else { 0.16 });
                    (rot, Vec3::ZERO)
                }
                LoadingJointKind::Arm => {
                    if side > 0.0 {
                        // Bow arm extends steadily forward and tracks her target across the squall.
                        let rot = Quat::from_rotation_y(-0.24 + 0.22 * scan)
                            * Quat::from_rotation_z(0.12)
                            * Quat::from_rotation_x(1.24 + 0.08 * draw);
                        (rot, Vec3::ZERO)
                    } else {
                        // Draw arm pulls smoothly across to flex the bowstring, then relaxes.
                        let rot = Quat::from_rotation_y(0.45 + 0.32 * draw)
                            * Quat::from_rotation_z(-0.24 - 0.18 * draw)
                            * Quat::from_rotation_x(0.96 + 0.28 * draw);
                        (rot, Vec3::ZERO)
                    }
                }
                LoadingJointKind::Mantle => {
                    let flutter = (elapsed * 6.2 + side * 0.7).sin() * 0.12;
                    let rot = Quat::from_rotation_x(0.36 + 0.38 * gust + flutter)
                        * Quat::from_rotation_y(side * 0.14 * gust);
                    (rot, Vec3::ZERO)
                }
            }
        }

        // Ione: poised storm-caller channeling a hovering static spark between her hands.
        HeroId::Ione => {
            let pulse = (elapsed * 2.6).sin();
            let swirl = (elapsed * 1.4).cos();
            match kind {
                LoadingJointKind::Body => {
                    let rot = Quat::from_rotation_y(0.14 * swirl)
                        * Quat::from_rotation_x(-0.06 - 0.04 * pulse);
                    let hover = Vec3::new(0.0, 0.055 + 0.035 * (elapsed * 2.2).sin(), 0.0);
                    (rot, hover)
                }
                LoadingJointKind::Leg => {
                    let rot = Quat::from_rotation_z(side * 0.07)
                        * Quat::from_rotation_x(0.08 * (elapsed * 2.2 + side).sin());
                    (rot, Vec3::ZERO)
                }
                LoadingJointKind::Arm => {
                    if side > 0.0 {
                        // Staff arm held high and forward with a ritual channeling cadence.
                        let rot = Quat::from_rotation_y(-0.30 + 0.22 * swirl)
                            * Quat::from_rotation_z(0.26 + 0.12 * pulse)
                            * Quat::from_rotation_x(1.22 + 0.20 * pulse);
                        (rot, Vec3::ZERO)
                    } else {
                        // Off-hand raised forward and cupped to conduct the hovering static spark.
                        let rot = Quat::from_rotation_y(0.36 - 0.16 * swirl)
                            * Quat::from_rotation_z(-0.22 - 0.12 * pulse)
                            * Quat::from_rotation_x(1.10 - 0.14 * pulse);
                        (rot, Vec3::ZERO)
                    }
                }
                LoadingJointKind::Mantle => {
                    let wave = (elapsed * 4.8 + side * 0.9).sin() * 0.18;
                    let rot = Quat::from_rotation_x(0.42 + 0.42 * gust + wave)
                        * Quat::from_rotation_z(side * (0.14 + 0.10 * gust));
                    (rot, Vec3::ZERO)
                }
            }
        }

        // Pip: lively courier bounce, balancing a hovering glowing parcel on one hand.
        HeroId::Pip => {
            let hop = (elapsed * 3.4).sin();
            let sway = (elapsed * 1.8).sin();
            match kind {
                LoadingJointKind::Body => {
                    let rot = Quat::from_rotation_y(0.24 * sway)
                        * Quat::from_rotation_z(0.11 * sway)
                        * Quat::from_rotation_x(-0.05 + 0.04 * hop);
                    (rot, Vec3::new(0.0, 0.045 * hop.abs(), 0.0))
                }
                LoadingJointKind::Leg => {
                    let rot = Quat::from_rotation_z(side * 0.10)
                        * Quat::from_rotation_x(side * 0.22 * sway);
                    (rot, Vec3::ZERO)
                }
                LoadingJointKind::Arm => {
                    if side < 0.0 {
                        // Outstretched left hand reaching forward to balance the hovering courier parcel.
                        let rot = Quat::from_rotation_y(0.22 + 0.14 * sway)
                            * Quat::from_rotation_z(-0.18)
                            * Quat::from_rotation_x(1.06 + 0.16 * hop);
                        (rot, Vec3::ZERO)
                    } else {
                        // Right sling arm flourishing playfully forward as she checks the route.
                        let rot = Quat::from_rotation_y(-0.28 - 0.22 * sway)
                            * Quat::from_rotation_z(0.26 + 0.14 * hop)
                            * Quat::from_rotation_x(0.68 - 0.22 * sway);
                        (rot, Vec3::ZERO)
                    }
                }
                LoadingJointKind::Mantle => {
                    let flutter = (elapsed * 7.2 + side).sin() * 0.16;
                    (
                        Quat::from_rotation_x(0.30 + 0.34 * gust + flutter),
                        Vec3::ZERO,
                    )
                }
            }
        }

        // Kestral: fluid rig-dancer twin-scimitar flourish with billowing cloak.
        HeroId::Kestral => {
            let flourish = (elapsed * 2.4).sin();
            let counter = (elapsed * 2.4).cos();
            match kind {
                LoadingJointKind::Body => {
                    let rot = Quat::from_rotation_y(0.36 * flourish)
                        * Quat::from_rotation_z(0.10 * counter)
                        * Quat::from_rotation_x(-0.09 + 0.05 * flourish.abs());
                    (rot, Vec3::new(0.0, 0.03 * counter, 0.0))
                }
                LoadingJointKind::Leg => {
                    let rot = Quat::from_rotation_z(side * 0.14)
                        * Quat::from_rotation_x(side * 0.24 * flourish);
                    (rot, Vec3::ZERO)
                }
                LoadingJointKind::Arm => {
                    if side > 0.0 {
                        // Keep pitch <= ~60 deg so the -Z scimitar stays forward/up, clear of cloak.
                        let pitch = 0.58 + 0.36 * (0.5 + 0.5 * flourish);
                        let rot = Quat::from_rotation_y(0.55 * flourish)
                            * Quat::from_rotation_z(-0.28 * counter)
                            * Quat::from_rotation_x(pitch);
                        (rot, Vec3::ZERO)
                    } else {
                        let pitch = 0.44 + 0.34 * (0.5 - 0.5 * flourish);
                        let rot = Quat::from_rotation_y(-0.48 * flourish)
                            * Quat::from_rotation_z(0.24 * counter)
                            * Quat::from_rotation_x(pitch);
                        (rot, Vec3::ZERO)
                    }
                }
                LoadingJointKind::Mantle => {
                    // Negative X rotates Kestral's hanging -Y cloak backward (+Z) away from legs.
                    let billow = 0.28 + 0.34 * gust + 0.14 * (elapsed * 5.6 + side).sin().abs();
                    let rot =
                        Quat::from_rotation_x(-billow) * Quat::from_rotation_y(0.18 * flourish);
                    (rot, Vec3::ZERO)
                }
            }
        }
    }
}

#[derive(Resource, Default)]
struct ShowcaseState {
    elapsed: f32,
    hero_offset: usize,
    manual_hero_time: f32,
    active_hero: Option<HeroId>,
    stage_link_materials: Vec<Handle<StandardMaterial>>,
    rim_light: Option<Entity>,
    plinth_light: Option<Entity>,
}

#[derive(Component)]
struct LoadingDiorama;

#[derive(Component)]
struct LoadingHero {
    hero: HeroId,
    base_y: f32,
    base_scale: f32,
}

#[derive(Component)]
struct LoadingJoint {
    owner: Entity,
    hero: HeroId,
    kind: LoadingJointKind,
    side: f32,
    rest_rot: Quat,
    rest_pos: Vec3,
}

#[derive(Component)]
struct AstrolabeRing {
    speed: f32,
}

#[derive(Component)]
struct HeroProp {
    hero: HeroId,
    kind: HeroPropKind,
}

#[derive(Clone, Copy)]
enum HeroPropKind {
    BrannRuneRing,
    SableWindSight,
    IoneSparkCore,
    IoneSparkRing(f32),
    PipParcel,
    KestralBladeArc(f32),
}

#[derive(Component)]
struct StormParticle {
    seed: Vec3,
    speed: f32,
    is_mote: bool,
}

#[derive(Component)]
struct LoadingHud;

#[derive(Component)]
struct CompassOuterRing;

#[derive(Component)]
struct CompassInnerNeedle;

#[derive(Component)]
struct HudTitleLabel;

#[derive(Component)]
struct HudPercentLabel;

#[derive(Component)]
struct HudStageLabel;

#[derive(Component)]
struct HudStageDetail;

#[derive(Component)]
struct HudFillBar;

#[derive(Component)]
struct HudBridgeLink(WarmupStage);

#[derive(Component)]
struct HudBridgeLinkText(WarmupStage);

#[derive(Component)]
struct HudHeroName;

#[derive(Component)]
struct HudHeroCaption;

#[derive(Component)]
struct HudHeroAccentBar;

#[derive(Component)]
struct HudHeroPip(usize);

fn spawn_loading_scene(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    preview: Option<Res<LoadingPreview>>,
    mut showcase: ResMut<ShowcaseState>,
) {
    let start_offset = preview
        .as_ref()
        .and_then(|p| p.initial_hero)
        .and_then(|hero| HERO_ORDER.iter().position(|&id| id == hero))
        .unwrap_or(0);
    let preview_enabled = preview.as_ref().is_some_and(|p| p.enabled);

    *showcase = ShowcaseState {
        elapsed: 0.0,
        hero_offset: start_offset,
        manual_hero_time: 0.0,
        active_hero: Some(HERO_ORDER[start_offset]),
        stage_link_materials: Vec::with_capacity(WarmupStage::COUNT),
        rim_light: None,
        plinth_light: None,
    };

    // Simple built-in PBR & unlit materials only -> zero custom WESL shaders on frame 1!
    let basalt_dark = materials.add(StandardMaterial {
        base_color: Color::srgb(0.11, 0.15, 0.21),
        perceptual_roughness: 0.72,
        metallic: 0.08,
        ..default()
    });
    let basalt_mid = materials.add(StandardMaterial {
        base_color: Color::srgb(0.16, 0.21, 0.28),
        perceptual_roughness: 0.64,
        metallic: 0.10,
        ..default()
    });
    let basalt_deck = materials.add(StandardMaterial {
        base_color: Color::srgb(0.13, 0.18, 0.24),
        perceptual_roughness: 0.48,
        metallic: 0.14,
        ..default()
    });
    let brass = materials.add(StandardMaterial {
        base_color: Color::srgb(0.79, 0.60, 0.30),
        metallic: 0.78,
        perceptual_roughness: 0.34,
        ..default()
    });
    let rune_mint = materials.add(StandardMaterial {
        base_color: Color::srgb(0.38, 0.94, 0.86),
        emissive: LinearRgba::rgb(0.6, 2.3, 2.0),
        unlit: true,
        ..default()
    });
    let lantern_amber = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.78, 0.45),
        emissive: LinearRgba::rgb(3.2, 1.8, 0.65),
        unlit: true,
        ..default()
    });
    let sea_horizon = materials.add(StandardMaterial {
        base_color: Color::srgb(0.025, 0.055, 0.095),
        perceptual_roughness: 0.96,
        metallic: 0.02,
        unlit: true,
        ..default()
    });

    let mut stage_link_materials = Vec::with_capacity(WarmupStage::COUNT);
    for _ in 0..WarmupStage::COUNT {
        stage_link_materials.push(materials.add(StandardMaterial {
            base_color: Color::srgb(0.24, 0.30, 0.40),
            emissive: LinearRgba::rgb(0.08, 0.12, 0.18),
            perceptual_roughness: 0.35,
            metallic: 0.35,
            ..default()
        }));
    }
    showcase.stage_link_materials = stage_link_materials.clone();

    let diorama = commands
        .spawn((
            LoadingDiorama,
            Name::new("Crosswinds Loading Diorama"),
            Transform::from_translation(LOADING_STAGE_ORIGIN),
            Visibility::Visible,
        ))
        .id();

    // 3-point storm diorama lighting.
    commands.spawn((
        ChildOf(diorama),
        Name::new("Loading key lantern light"),
        PointLight {
            color: Color::srgb(1.0, 0.78, 0.56),
            intensity: 85_000.0,
            range: 20.0,
            radius: 0.5,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(-2.8, 3.6, 3.2),
    ));
    let rim_light = commands
        .spawn((
            ChildOf(diorama),
            Name::new("Loading storm rim light"),
            PointLight {
                color: hero_meta(HERO_ORDER[start_offset]).accent,
                intensity: 70_000.0,
                range: 18.0,
                radius: 0.6,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_xyz(3.0, 2.8, -2.8),
        ))
        .id();
    let plinth_light = commands
        .spawn((
            ChildOf(diorama),
            Name::new("Loading plinth rune glow"),
            PointLight {
                color: Color::srgb(0.32, 0.92, 0.85),
                intensity: 18_000.0,
                range: 8.0,
                radius: 0.4,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_xyz(0.0, 0.75, 0.0),
        ))
        .id();
    showcase.rim_light = Some(rim_light);
    showcase.plinth_light = Some(plinth_light);

    // Subtle dark twilight sea horizon plane below the pier.
    commands.spawn((
        ChildOf(diorama),
        Name::new("Storm sea horizon"),
        Mesh3d(meshes.add(Cylinder::new(28.0, 0.12).mesh().resolution(32))),
        MeshMaterial3d(sea_horizon),
        Transform::from_xyz(0.0, -3.6, 0.0),
        NotShadowCaster,
    ));

    // Tiered octagonal storm-swept basalt pier plinth.
    commands.spawn((
        ChildOf(diorama),
        Name::new("Basalt pier base tier"),
        Mesh3d(meshes.add(Cylinder::new(2.55, 0.44).mesh().resolution(8))),
        MeshMaterial3d(basalt_dark.clone()),
        Transform::from_xyz(0.0, -0.02, 0.0),
    ));
    commands.spawn((
        ChildOf(diorama),
        Name::new("Basalt pier mid tier"),
        Mesh3d(meshes.add(Cylinder::new(2.05, 0.26).mesh().resolution(8))),
        MeshMaterial3d(basalt_mid.clone()),
        Transform::from_xyz(0.0, 0.28, 0.0),
    ));
    commands.spawn((
        ChildOf(diorama),
        Name::new("Basalt anchor deck"),
        Mesh3d(meshes.add(Cylinder::new(1.62, 0.14).mesh().resolution(16))),
        MeshMaterial3d(basalt_deck),
        Transform::from_xyz(0.0, PLINTH_TOP_Y - 0.07, 0.0),
    ));

    // Inlaid brass compass bezel & luminous tide-rune ring on the plinth deck.
    commands.spawn((
        ChildOf(diorama),
        Name::new("Plinth brass compass bezel"),
        Mesh3d(
            meshes.add(
                Torus::new(1.42, 1.50)
                    .mesh()
                    .major_resolution(40)
                    .minor_resolution(10),
            ),
        ),
        MeshMaterial3d(brass.clone()),
        Transform::from_xyz(0.0, PLINTH_TOP_Y + 0.01, 0.0),
        NotShadowCaster,
    ));
    commands.spawn((
        ChildOf(diorama),
        Name::new("Plinth tide rune ring"),
        Mesh3d(
            meshes.add(
                Torus::new(0.98, 1.015)
                    .mesh()
                    .major_resolution(36)
                    .minor_resolution(8),
            ),
        ),
        MeshMaterial3d(rune_mint.clone()),
        Transform::from_xyz(0.0, PLINTH_TOP_Y + 0.012, 0.0),
        NotShadowCaster,
    ));

    // 8 radial compass spokes inlaid into the basalt deck.
    let spoke_mesh = meshes.add(Cuboid::new(0.045, 0.018, 0.42));
    for index in 0..8 {
        let angle = index as f32 * TAU / 8.0;
        let radius = 1.21;
        commands.spawn((
            ChildOf(diorama),
            Mesh3d(spoke_mesh.clone()),
            MeshMaterial3d(brass.clone()),
            Transform::from_xyz(
                angle.sin() * radius,
                PLINTH_TOP_Y + 0.01,
                angle.cos() * radius,
            )
            .with_rotation(Quat::from_rotation_y(angle)),
            NotShadowCaster,
        ));
    }

    // Floating rotating outer brass astrolabe ring carrying the 8 stage link crystals.
    let astrolabe = commands
        .spawn((
            ChildOf(diorama),
            AstrolabeRing { speed: 0.22 },
            Name::new("Storm-anchor astrolabe ring"),
            Transform::from_xyz(0.0, PLINTH_TOP_Y + 0.08, 0.0),
            Visibility::Inherited,
        ))
        .id();
    commands.spawn((
        ChildOf(astrolabe),
        Mesh3d(
            meshes.add(
                Torus::new(2.14, 2.18)
                    .mesh()
                    .major_resolution(48)
                    .minor_resolution(8),
            ),
        ),
        MeshMaterial3d(brass.clone()),
        NotShadowCaster,
    ));
    let link_crystal = meshes.add(Cuboid::new(0.18, 0.12, 0.28));
    for (index, stage) in WarmupStage::ALL.into_iter().enumerate() {
        let angle = index as f32 * TAU / WarmupStage::COUNT as f32;
        let r = 2.16;
        commands.spawn((
            ChildOf(astrolabe),
            Name::new(format!("Stage link crystal: {}", stage.slug())),
            Mesh3d(link_crystal.clone()),
            MeshMaterial3d(stage_link_materials[index].clone()),
            Transform::from_xyz(angle.sin() * r, 0.03, angle.cos() * r)
                .with_rotation(Quat::from_rotation_y(angle)),
            NotShadowCaster,
        ));
    }

    // Flanking storm-swept hexagonal basalt pier pilings + harbor lantern beacons.
    let piling_specs = [
        (-3.55, -2.55, 2.35, 0.34, 0.06, -0.05, true),
        (3.40, -2.85, 2.75, 0.38, -0.05, 0.07, true),
        (-4.25, 0.65, 1.65, 0.30, 0.08, 0.04, false),
        (4.15, 0.95, 1.90, 0.32, -0.07, -0.04, true),
        (-1.45, -4.10, 3.10, 0.42, 0.04, 0.05, false),
        (1.65, -4.35, 2.15, 0.34, -0.04, -0.06, false),
    ];
    let collar_mesh = meshes.add(
        Torus::new(0.32, 0.37)
            .mesh()
            .major_resolution(16)
            .minor_resolution(8),
    );
    let lantern_mesh = meshes.add(Sphere::new(0.11).mesh().ico(1).expect("valid icosphere"));
    for (x, z, height, radius, tilt_x, tilt_z, has_beacon) in piling_specs {
        let piling = commands
            .spawn((
                ChildOf(diorama),
                Mesh3d(meshes.add(Cylinder::new(radius, height).mesh().resolution(6))),
                MeshMaterial3d(basalt_dark.clone()),
                Transform::from_xyz(x, height * 0.5 - 1.35, z).with_rotation(Quat::from_euler(
                    EulerRot::XYZ,
                    tilt_x,
                    x * 0.5,
                    tilt_z,
                )),
                NotShadowCaster,
            ))
            .id();
        commands.spawn((
            ChildOf(piling),
            Mesh3d(collar_mesh.clone()),
            MeshMaterial3d(brass.clone()),
            Transform::from_xyz(0.0, height * 0.5 - 0.14, 0.0)
                .with_scale(Vec3::splat(radius / 0.34)),
            NotShadowCaster,
        ));
        if has_beacon {
            commands.spawn((
                ChildOf(piling),
                Mesh3d(lantern_mesh.clone()),
                MeshMaterial3d(lantern_amber.clone()),
                Transform::from_xyz(0.0, height * 0.5 + 0.16, 0.0),
                NotShadowCaster,
            ));
        }
    }

    // Spawn all 5 real embedded articulated hero GLB models & hero-specific stage props.
    let prop_ring_mesh = meshes.add(
        Torus::new(0.76, 0.82)
            .mesh()
            .major_resolution(32)
            .minor_resolution(8),
    );
    let spark_core_mesh = meshes.add(Sphere::new(0.11).mesh().ico(0).expect("valid icosphere"));
    let spark_ring_mesh = meshes.add(
        Torus::new(0.20, 0.225)
            .mesh()
            .major_resolution(24)
            .minor_resolution(6),
    );
    let parcel_mesh = meshes.add(Cuboid::new(0.28, 0.22, 0.24));
    let parcel_seal_mesh = meshes.add(Cuboid::new(0.09, 0.09, 0.26));
    let sight_glint_mesh = meshes.add(Cuboid::new(0.04, 0.04, 0.65));
    let blade_arc_mesh = meshes.add(
        Torus::new(0.54, 0.57)
            .mesh()
            .major_resolution(28)
            .minor_resolution(6),
    );

    for (index, hero) in HERO_ORDER.into_iter().enumerate() {
        let meta = hero_meta(hero);
        let (lift, base_scale) = hero_plinth_placement(hero);
        let base_y = PLINTH_TOP_Y + lift * base_scale;
        let visible = index == start_offset;
        let scene = assets.load(
            GltfAssetLabel::Scene(0).from_asset(format!("embedded://heroes/{}.glb", meta.slug)),
        );
        let hero_root = commands
            .spawn((
                ChildOf(diorama),
                LoadingHero {
                    hero,
                    base_y,
                    base_scale,
                },
                cel_shading::CelShadeRoot,
                Name::new(format!("Loading hero vignette: {}", meta.slug)),
                WorldAssetRoot(scene),
                Transform::from_xyz(0.0, base_y, 0.0).with_scale(Vec3::splat(if visible {
                    base_scale
                } else {
                    0.001
                })),
                if visible {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                },
            ))
            .observe(bind_loading_hero_rig)
            .id();

        let prop_glow = materials.add(StandardMaterial {
            base_color: meta.accent,
            emissive: meta.emissive,
            unlit: true,
            ..default()
        });
        match hero {
            HeroId::Brann => {
                commands.spawn((
                    ChildOf(diorama),
                    HeroProp {
                        hero,
                        kind: HeroPropKind::BrannRuneRing,
                    },
                    Mesh3d(prop_ring_mesh.clone()),
                    MeshMaterial3d(prop_glow),
                    Transform::from_xyz(0.0, PLINTH_TOP_Y + 0.03, 0.0),
                    if visible {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    },
                    NotShadowCaster,
                ));
            }
            HeroId::Sable => {
                commands.spawn((
                    ChildOf(diorama),
                    HeroProp {
                        hero,
                        kind: HeroPropKind::SableWindSight,
                    },
                    Mesh3d(sight_glint_mesh.clone()),
                    MeshMaterial3d(prop_glow),
                    Transform::from_xyz(0.32, PLINTH_TOP_Y + 1.48, -0.78),
                    if visible {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    },
                    NotShadowCaster,
                ));
            }
            HeroId::Ione => {
                commands.spawn((
                    ChildOf(diorama),
                    HeroProp {
                        hero,
                        kind: HeroPropKind::IoneSparkCore,
                    },
                    Mesh3d(spark_core_mesh.clone()),
                    MeshMaterial3d(prop_glow.clone()),
                    Transform::from_xyz(0.0, PLINTH_TOP_Y + 1.72, -0.66),
                    if visible {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    },
                    NotShadowCaster,
                ));
                for tilt in [-0.65_f32, 0.65] {
                    commands.spawn((
                        ChildOf(diorama),
                        HeroProp {
                            hero,
                            kind: HeroPropKind::IoneSparkRing(tilt),
                        },
                        Mesh3d(spark_ring_mesh.clone()),
                        MeshMaterial3d(prop_glow.clone()),
                        Transform::from_xyz(0.0, PLINTH_TOP_Y + 1.72, -0.66),
                        if visible {
                            Visibility::Inherited
                        } else {
                            Visibility::Hidden
                        },
                        NotShadowCaster,
                    ));
                }
            }
            HeroId::Pip => {
                let parcel_body = materials.add(StandardMaterial {
                    base_color: Color::srgb(0.62, 0.34, 0.22),
                    perceptual_roughness: 0.62,
                    ..default()
                });
                let parcel = commands
                    .spawn((
                        ChildOf(diorama),
                        HeroProp {
                            hero,
                            kind: HeroPropKind::PipParcel,
                        },
                        Mesh3d(parcel_mesh.clone()),
                        MeshMaterial3d(parcel_body),
                        Transform::from_xyz(-0.34, PLINTH_TOP_Y + 1.32, -0.54),
                        if visible {
                            Visibility::Inherited
                        } else {
                            Visibility::Hidden
                        },
                        NotShadowCaster,
                    ))
                    .id();
                commands.spawn((
                    ChildOf(parcel),
                    Mesh3d(parcel_seal_mesh.clone()),
                    MeshMaterial3d(prop_glow),
                    NotShadowCaster,
                ));
            }
            HeroId::Kestral => {
                for sign in [-1.0_f32, 1.0] {
                    commands.spawn((
                        ChildOf(diorama),
                        HeroProp {
                            hero,
                            kind: HeroPropKind::KestralBladeArc(sign),
                        },
                        Mesh3d(blade_arc_mesh.clone()),
                        MeshMaterial3d(prop_glow.clone()),
                        Transform::from_xyz(sign * 0.42, PLINTH_TOP_Y + 1.18, -0.25),
                        if visible {
                            Visibility::Inherited
                        } else {
                            Visibility::Hidden
                        },
                        NotShadowCaster,
                    ));
                }
            }
        }
        let _ = hero_root;
    }

    // Floating storm rain streaks & glowing wind-mote particles.
    let rain_mesh = meshes.add(Cuboid::new(0.012, 0.44, 0.012));
    let mote_mesh = meshes.add(Sphere::new(0.036).mesh().ico(0).expect("valid icosphere"));
    let rain_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(0.68, 0.86, 0.96, 0.55),
        emissive: LinearRgba::rgb(0.28, 0.46, 0.62),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    let mote_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.55, 0.96, 0.88),
        emissive: LinearRgba::rgb(0.75, 2.2, 1.9),
        unlit: true,
        ..default()
    });
    for i in 0..PARTICLE_COUNT {
        let is_mote = i >= 36;
        let f = i as f32 + 1.0;
        let seed = Vec3::new(
            ((f * 0.754_877_7).fract() - 0.5) * 11.0,
            ((f * 0.569_840_3).fract()) * 6.0 - 0.6,
            ((f * 0.430_159_7).fract() - 0.5) * 11.0,
        );
        let speed = if is_mote {
            0.8 + (f * 0.37).fract() * 0.9
        } else {
            4.8 + (f * 0.53).fract() * 2.6
        };
        commands.spawn((
            ChildOf(diorama),
            StormParticle {
                seed,
                speed,
                is_mote,
            },
            Mesh3d(if is_mote {
                mote_mesh.clone()
            } else {
                rain_mesh.clone()
            }),
            MeshMaterial3d(if is_mote {
                mote_mat.clone()
            } else {
                rain_mat.clone()
            }),
            Transform::from_translation(seed),
            NotShadowCaster,
        ));
    }

    spawn_loading_hud(&mut commands, HERO_ORDER[start_offset], preview_enabled);
}

fn bind_loading_hero_rig(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    children: Query<&Children>,
    heroes: Query<&LoadingHero>,
    nodes: Query<(&Name, &Transform)>,
) {
    let Ok(loading_hero) = heroes.get(ready.entity) else {
        return;
    };
    for entity in children.iter_descendants(ready.entity) {
        if let Ok((name, transform)) = nodes.get(entity)
            && let Some((kind, side)) = LoadingJointKind::from_node(name.as_str())
        {
            commands.entity(entity).insert(LoadingJoint {
                owner: ready.entity,
                hero: loading_hero.hero,
                kind,
                side,
                rest_rot: transform.rotation,
                rest_pos: transform.translation,
            });
        }
    }
}

fn spawn_loading_hud(commands: &mut Commands, initial_hero: HeroId, preview_enabled: bool) {
    let meta = hero_meta(initial_hero);
    let initial_index = HERO_ORDER
        .iter()
        .position(|&h| h == initial_hero)
        .unwrap_or(0);

    commands
        .spawn((
            LoadingHud,
            GlobalZIndex(25),
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                padding: UiRect::all(Val::Px(26.0)),
                ..default()
            },
        ))
        .with_children(|root| {
            // Top bar: Left title crest + Right featured hero card.
            root.spawn((
                Pickable::IGNORE,
                Node {
                    width: Val::Percent(100.0),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::FlexStart,
                    ..default()
                },
            ))
            .with_children(|top| {
                // Top-left Crosswinds title crest.
                top.spawn((
                    Pickable::IGNORE,
                    BackgroundColor(style::PANEL.with_alpha(0.82)),
                    BorderColor::all(style::RULE.with_alpha(0.75)),
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(4.0),
                        padding: UiRect::axes(Val::Px(18.0), Val::Px(12.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(14.0)),
                        ..default()
                    },
                ))
                .with_children(|crest| {
                    crest.spawn((
                        Text::new("CROSSWINDS"),
                        style::heading(28.0),
                        TextColor(style::CREAM),
                    ));
                    crest.spawn((
                        BackgroundColor(style::MINT),
                        Node {
                            width: Val::Px(46.0),
                            height: Val::Px(2.5),
                            border_radius: BorderRadius::all(Val::Px(2.0)),
                            ..default()
                        },
                    ));
                    crest.spawn((
                        Text::new(if preview_enabled {
                            "GALE REACH · LOADING PREVIEW"
                        } else {
                            "GALE REACH · STORM WARMUP"
                        }),
                        style::text(12.5),
                        TextColor(style::MUTED),
                    ));
                });

                // Top-right featured hero vignette card.
                top.spawn((
                    Pickable::IGNORE,
                    BackgroundColor(style::PANEL.with_alpha(0.84)),
                    BorderColor::all(style::RULE.with_alpha(0.75)),
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::FlexEnd,
                        row_gap: Val::Px(5.0),
                        padding: UiRect::axes(Val::Px(18.0), Val::Px(12.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(14.0)),
                        min_width: Val::Px(240.0),
                        ..default()
                    },
                ))
                .with_children(|card| {
                    card.spawn((
                        HudHeroName,
                        Text::new(meta.title),
                        style::heading(18.0),
                        TextColor(style::CREAM),
                    ));
                    card.spawn((
                        HudHeroAccentBar,
                        BackgroundColor(meta.accent),
                        Node {
                            width: Val::Px(64.0),
                            height: Val::Px(2.5),
                            border_radius: BorderRadius::all(Val::Px(2.0)),
                            ..default()
                        },
                    ));
                    card.spawn((
                        HudHeroCaption,
                        Text::new(meta.action_caption),
                        style::text(13.0),
                        TextColor(style::MUTED),
                    ));
                    // 5 hero roster pips.
                    card.spawn((
                        Pickable::IGNORE,
                        Node {
                            flex_direction: FlexDirection::Row,
                            column_gap: Val::Px(6.0),
                            margin: UiRect::top(Val::Px(3.0)),
                            ..default()
                        },
                    ))
                    .with_children(|pips| {
                        for i in 0..HERO_ORDER.len() {
                            let active = i == initial_index;
                            pips.spawn((
                                HudHeroPip(i),
                                BackgroundColor(if active {
                                    meta.accent
                                } else {
                                    style::SURFACE
                                }),
                                Node {
                                    width: Val::Px(if active { 20.0 } else { 8.0 }),
                                    height: Val::Px(5.0),
                                    border_radius: BorderRadius::all(Val::Px(3.0)),
                                    ..default()
                                },
                            ));
                        }
                    });
                });
            });

            // Bottom center Crosswinds Shader-Compilation HUD bar.
            root.spawn((
                Pickable::IGNORE,
                Node {
                    width: Val::Percent(100.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::FlexEnd,
                    ..default()
                },
            ))
            .with_children(|bottom| {
                bottom
                    .spawn((
                        Pickable::IGNORE,
                        BackgroundColor(style::PANEL.with_alpha(0.90)),
                        BorderColor::all(style::RULE.with_alpha(0.85)),
                        Node {
                            width: Val::Percent(100.0),
                            max_width: Val::Px(790.0),
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(18.0),
                            padding: UiRect::axes(Val::Px(22.0), Val::Px(16.0)),
                            border: UiRect::all(Val::Px(1.5)),
                            border_radius: BorderRadius::all(Val::Px(18.0)),
                            ..default()
                        },
                    ))
                    .with_children(|console| {
                        // Left: Animated Rotating Brass Compass Emblem.
                        console
                            .spawn((
                                Pickable::IGNORE,
                                BackgroundColor(style::CARD),
                                BorderColor::all(Color::srgb(0.79, 0.60, 0.30)),
                                Node {
                                    width: Val::Px(54.0),
                                    height: Val::Px(54.0),
                                    flex_shrink: 0.0,
                                    align_items: AlignItems::Center,
                                    justify_content: JustifyContent::Center,
                                    border: UiRect::all(Val::Px(2.5)),
                                    border_radius: BorderRadius::all(Val::Px(27.0)),
                                    ..default()
                                },
                            ))
                            .with_children(|compass| {
                                // Rotating outer brass cross-ring.
                                compass
                                    .spawn((
                                        CompassOuterRing,
                                        UiTransform::default(),
                                        BorderColor::all(Color::srgba(0.86, 0.70, 0.40, 0.65)),
                                        Node {
                                            position_type: PositionType::Absolute,
                                            width: Val::Px(36.0),
                                            height: Val::Px(36.0),
                                            border: UiRect::all(Val::Px(1.5)),
                                            border_radius: BorderRadius::all(Val::Px(6.0)),
                                            ..default()
                                        },
                                    ));
                                // Counter-rotating compass needle bar.
                                compass.spawn((
                                    CompassInnerNeedle,
                                    UiTransform::default(),
                                    BackgroundColor(style::PEACH),
                                    Node {
                                        position_type: PositionType::Absolute,
                                        width: Val::Px(30.0),
                                        height: Val::Px(4.0),
                                        border_radius: BorderRadius::all(Val::Px(2.0)),
                                        ..default()
                                    },
                                ));
                                // Center tide-mint jewel.
                                compass.spawn((
                                    BackgroundColor(style::MINT),
                                    Node {
                                        width: Val::Px(10.0),
                                        height: Val::Px(10.0),
                                        border_radius: BorderRadius::all(Val::Px(5.0)),
                                        ..default()
                                    },
                                ));
                            });

                        // Right: Titles, percentage, N/M shader counter, bridge links & bar.
                        console
                            .spawn((
                                Pickable::IGNORE,
                                Node {
                                    flex_grow: 1.0,
                                    flex_direction: FlexDirection::Column,
                                    row_gap: Val::Px(7.0),
                                    ..default()
                                },
                            ))
                            .with_children(|col| {
                                // Header row: "Compiling Storm Shaders..." + "0% · 0 / 8 shaders".
                                col.spawn((
                                    Pickable::IGNORE,
                                    Node {
                                        width: Val::Percent(100.0),
                                        justify_content: JustifyContent::SpaceBetween,
                                        align_items: AlignItems::Baseline,
                                        ..default()
                                    },
                                ))
                                .with_children(|header| {
                                    header.spawn((
                                        HudTitleLabel,
                                        Text::new("Compiling Storm Shaders..."),
                                        style::heading(19.0),
                                        TextColor(style::CREAM),
                                    ));
                                    header.spawn((
                                        HudPercentLabel,
                                        Text::new(format!("0%  ·  0 / {} shaders", WarmupStage::COUNT)),
                                        style::heading(15.0),
                                        TextColor(style::MINT),
                                    ));
                                });

                                // Active stage label & shader detail row.
                                col.spawn((
                                    Pickable::IGNORE,
                                    Node {
                                        width: Val::Percent(100.0),
                                        justify_content: JustifyContent::SpaceBetween,
                                        align_items: AlignItems::Baseline,
                                        column_gap: Val::Px(12.0),
                                        ..default()
                                    },
                                ))
                                .with_children(|stage_row| {
                                    stage_row.spawn((
                                        HudStageLabel,
                                        Text::new(WarmupStage::HeroRigs.label()),
                                        style::text(14.0),
                                        TextColor(style::PEACH),
                                    ));
                                    stage_row.spawn((
                                        HudStageDetail,
                                        Text::new(WarmupStage::HeroRigs.detail()),
                                        style::text(12.5),
                                        TextColor(style::MUTED),
                                    ));
                                });

                                // 8 Storm-Anchor Bridge Links progress indicator.
                                col.spawn((
                                    Pickable::IGNORE,
                                    Node {
                                        width: Val::Percent(100.0),
                                        flex_direction: FlexDirection::Row,
                                        align_items: AlignItems::Center,
                                        column_gap: Val::Px(5.0),
                                        margin: UiRect::top(Val::Px(2.0)),
                                        ..default()
                                    },
                                ))
                                .with_children(|links| {
                                    for stage in WarmupStage::ALL {
                                        links
                                            .spawn((
                                                HudBridgeLink(stage),
                                                BackgroundColor(style::SURFACE),
                                                BorderColor::all(style::RULE.with_alpha(0.5)),
                                                Node {
                                                    flex_grow: 1.0,
                                                    height: Val::Px(20.0),
                                                    align_items: AlignItems::Center,
                                                    justify_content: JustifyContent::Center,
                                                    border: UiRect::all(Val::Px(1.0)),
                                                    border_radius: BorderRadius::all(Val::Px(5.0)),
                                                    ..default()
                                                },
                                            ))
                                            .with_child((
                                                HudBridgeLinkText(stage),
                                                Text::new(stage.short_tag()),
                                                style::heading(10.0),
                                                TextColor(style::MUTED),
                                            ));
                                    }
                                });

                                // Smooth continuous progress fill track.
                                col.spawn((
                                    Pickable::IGNORE,
                                    BackgroundColor(style::CARD),
                                    Node {
                                        width: Val::Percent(100.0),
                                        height: Val::Px(5.0),
                                        border_radius: BorderRadius::all(Val::Px(3.0)),
                                        overflow: Overflow::clip(),
                                        ..default()
                                    },
                                ))
                                .with_children(|track| {
                                    track.spawn((
                                        HudFillBar,
                                        BackgroundColor(style::MINT),
                                        Node {
                                            width: Val::Percent(2.0),
                                            height: Val::Percent(100.0),
                                            border_radius: BorderRadius::all(Val::Px(3.0)),
                                            ..default()
                                        },
                                    ));
                                });

                                if preview_enabled {
                                    col.spawn((
                                        Text::new("Preview Mode  ·  Space / Arrows: cycle hero  ·  Esc: continue to title"),
                                        style::text(11.5),
                                        TextColor(style::MUTED.with_alpha(0.8)),
                                    ));
                                }
                            });
                    });
            });
        });
}

fn despawn_loading_scene(
    mut commands: Commands,
    mut showcase: ResMut<ShowcaseState>,
    dioramas: Query<Entity, With<LoadingDiorama>>,
    huds: Query<Entity, With<LoadingHud>>,
    mut camera: Query<Option<&mut DistanceFog>, With<CameraRig>>,
) {
    for entity in &dioramas {
        commands.entity(entity).despawn();
    }
    for entity in &huds {
        commands.entity(entity).despawn();
    }
    *showcase = ShowcaseState::default();
    if let Ok(Some(mut fog)) = camera.single_mut() {
        fog.color = HORIZON;
        fog.falloff = FogFalloff::ExponentialSquared {
            density: COAST_HAZE_DENSITY,
        };
    }
}

fn advance_showcase_clock(
    time: Res<Time<Real>>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    preview: Option<Res<LoadingPreview>>,
    mut showcase: ResMut<ShowcaseState>,
) {
    let dt = time.delta_secs().min(0.1);
    showcase.elapsed += dt;
    showcase.manual_hero_time += dt;

    if preview.is_some_and(|p| p.enabled)
        && let Some(keys) = keys
    {
        if keys.just_pressed(KeyCode::Space) || keys.just_pressed(KeyCode::ArrowRight) {
            showcase.hero_offset = (showcase.hero_offset + 1) % HERO_ORDER.len();
            showcase.manual_hero_time = 0.0;
        } else if keys.just_pressed(KeyCode::ArrowLeft) {
            showcase.hero_offset = (showcase.hero_offset + HERO_ORDER.len() - 1) % HERO_ORDER.len();
            showcase.manual_hero_time = 0.0;
        }
    }
}

fn animate_loading_camera(
    showcase: Res<ShowcaseState>,
    mut camera: Query<(&mut Transform, Option<&mut DistanceFog>), With<CameraRig>>,
) {
    let Ok((mut transform, fog)) = camera.single_mut() else {
        return;
    };
    *transform = orbital_camera_transform(LOADING_STAGE_ORIGIN, showcase.elapsed);
    if let Some(mut fog) = fog {
        fog.color = LOADING_FOG_COLOR;
        fog.falloff = FogFalloff::ExponentialSquared {
            density: LOADING_FOG_DENSITY,
        };
    }
}

fn animate_loading_heroes(
    mut showcase: ResMut<ShowcaseState>,
    mut heroes: Query<(&LoadingHero, &mut Transform, &mut Visibility)>,
    mut joints: Query<(&LoadingJoint, &mut Transform), Without<LoadingHero>>,
    mut lights: Query<&mut PointLight>,
) {
    let (hero_index, local_time, scale_ease) =
        hero_cycle_state(showcase.manual_hero_time, showcase.hero_offset);
    let active_hero = HERO_ORDER[hero_index];
    showcase.active_hero = Some(active_hero);
    let meta = hero_meta(active_hero);

    if let Some(rim) = showcase.rim_light
        && let Ok(mut light) = lights.get_mut(rim)
    {
        light.color = meta.accent;
    }

    for (hero, mut transform, mut visibility) in &mut heroes {
        if hero.hero == active_hero {
            visibility.set_if_neq(Visibility::Inherited);
            let s = (hero.base_scale * scale_ease).max(0.001);
            // Slight showcase turn-in on entrance.
            let entrance_yaw = (1.0 - scale_ease) * 0.55;
            transform.translation = Vec3::new(0.0, hero.base_y, 0.0);
            transform.scale = Vec3::splat(s);
            transform.rotation = Quat::from_rotation_y(PI + entrance_yaw);
        } else {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }

    let elapsed = showcase.elapsed;
    let _ = local_time;
    for (joint, mut transform) in &mut joints {
        if joint.hero != active_hero {
            continue;
        }
        let (rot_offset, pos_offset) =
            hero_loading_pose(joint.hero, joint.kind, joint.side, elapsed);
        transform.rotation = joint.rest_rot * rot_offset;
        transform.translation = joint.rest_pos + pos_offset;
        let _ = joint.owner;
    }
}

fn animate_stage_props_and_particles(
    showcase: Res<ShowcaseState>,
    tracker: Res<WarmupTracker>,
    preview: Option<Res<LoadingPreview>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut rings: Query<(&AstrolabeRing, &mut Transform), (Without<HeroProp>, Without<StormParticle>)>,
    mut props: Query<
        (&HeroProp, &mut Transform, &mut Visibility),
        (Without<AstrolabeRing>, Without<StormParticle>),
    >,
    mut particles: Query<
        (&StormParticle, &mut Transform),
        (Without<AstrolabeRing>, Without<HeroProp>),
    >,
    mut lights: Query<&mut PointLight>,
) {
    let elapsed = showcase.elapsed;
    let gust = wind_gust(elapsed);
    let active_hero = showcase.active_hero.unwrap_or(HeroId::Brann);

    // Rotate outer brass astrolabe ring.
    for (ring, mut transform) in &mut rings {
        transform.rotation = Quat::from_rotation_y(elapsed * ring.speed);
    }

    // Light up the 8 3D stage-link crystals on the astrolabe ring.
    let default_preview = LoadingPreview::default();
    let preview_ref = preview.as_deref().unwrap_or(&default_preview);
    let (progress, _, _, _) = preview_ref.display_state(&tracker);
    let pulse = 0.55 + 0.45 * (elapsed * 5.2).sin();
    for (index, handle) in showcase.stage_link_materials.iter().enumerate() {
        let Some(mut mat) = materials.get_mut(handle) else {
            continue;
        };
        let status = preview_ref.display_stage_status(&tracker, WarmupStage::from_index(index));
        match status {
            StageStatus::Complete => {
                mat.base_color = style::MINT;
                mat.emissive = LinearRgba::rgb(0.45, 2.2, 1.85);
            }
            StageStatus::Active => {
                mat.base_color = style::PEACH;
                mat.emissive = LinearRgba::rgb(2.6 * pulse, 1.35 * pulse, 0.55 * pulse);
            }
            StageStatus::Pending => {
                mat.base_color = Color::srgb(0.22, 0.28, 0.38);
                mat.emissive = LinearRgba::rgb(0.06, 0.10, 0.16);
            }
            StageStatus::Error => {
                mat.base_color = style::LOSS;
                mat.emissive = LinearRgba::rgb(3.2 * pulse, 0.45 * pulse, 0.55 * pulse);
            }
        }
    }

    if let Some(plinth_light) = showcase.plinth_light
        && let Ok(mut light) = lights.get_mut(plinth_light)
    {
        light.intensity = 16_000.0 + 14_000.0 * progress + 3_500.0 * pulse;
    }

    // Animate hero-specific diegetic stage props.
    for (prop, mut transform, mut visibility) in &mut props {
        if prop.hero != active_hero {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        visibility.set_if_neq(Visibility::Inherited);
        match prop.kind {
            HeroPropKind::BrannRuneRing => {
                let s = 0.94 + 0.12 * (elapsed * 1.75).sin().abs();
                transform.translation = Vec3::new(0.0, PLINTH_TOP_Y + 0.03, 0.0);
                transform.scale = Vec3::new(s, 1.0, s);
                transform.rotation = Quat::from_rotation_y(elapsed * 0.45);
            }
            HeroPropKind::SableWindSight => {
                let scan = (elapsed * 0.95).sin();
                transform.translation = Vec3::new(-0.24 - 0.14 * scan, PLINTH_TOP_Y + 1.44, 0.85);
                transform.rotation = Quat::from_rotation_y(0.32 + 0.22 * scan);
                transform.scale = Vec3::new(1.0, 1.0, 0.85 + 0.25 * (elapsed * 4.0).sin().abs());
            }
            HeroPropKind::IoneSparkCore => {
                let bob = 0.07 * (elapsed * 2.6).sin();
                transform.translation = Vec3::new(0.0, PLINTH_TOP_Y + 1.66 + bob, 0.62);
                transform.rotation =
                    Quat::from_euler(EulerRot::YXZ, elapsed * 2.1, elapsed * 1.4, elapsed * 0.9);
                let s = 0.92 + 0.22 * (elapsed * 6.0).sin().abs();
                transform.scale = Vec3::splat(s);
            }
            HeroPropKind::IoneSparkRing(tilt) => {
                let bob = 0.07 * (elapsed * 2.6).sin();
                transform.translation = Vec3::new(0.0, PLINTH_TOP_Y + 1.66 + bob, 0.62);
                transform.rotation = Quat::from_rotation_z(tilt)
                    * Quat::from_rotation_y(elapsed * (2.6 * tilt.signum()))
                    * Quat::from_rotation_x(FRAC_PI_2 * 0.45);
            }
            HeroPropKind::PipParcel => {
                let hop = (elapsed * 3.4).sin();
                let sway = (elapsed * 1.8).sin();
                transform.translation = Vec3::new(
                    0.34 + 0.06 * sway,
                    PLINTH_TOP_Y + 1.24 + 0.09 * hop.abs(),
                    0.56,
                );
                transform.rotation =
                    Quat::from_euler(EulerRot::YXZ, elapsed * 1.15, 0.18 * sway, 0.15 * hop);
            }
            HeroPropKind::KestralBladeArc(sign) => {
                let flourish = (elapsed * 2.4).sin();
                transform.translation = Vec3::new(
                    sign * 0.42,
                    PLINTH_TOP_Y + 1.12 + 0.12 * flourish * sign,
                    0.28,
                );
                transform.rotation = Quat::from_euler(
                    EulerRot::YXZ,
                    elapsed * 2.4 * sign,
                    0.55 * sign,
                    0.42 * flourish,
                );
            }
        }
    }

    // Animate storm rain streaks & floating wind motes wrapping seamlessly.
    let wind_x = 1.65 + 1.45 * gust;
    let wind_z = 0.75 + 0.55 * gust;
    for (particle, mut transform) in &mut particles {
        if particle.is_mote {
            let x = (particle.seed.x + elapsed * particle.speed * wind_x * 0.45 + 5.5)
                .rem_euclid(11.0)
                - 5.5;
            let y = particle.seed.y + 0.45 * (elapsed * 1.3 + particle.seed.x).sin() + 0.25 * gust;
            let z = (particle.seed.z + elapsed * particle.speed * wind_z * 0.45 + 5.5)
                .rem_euclid(11.0)
                - 5.5;
            transform.translation = Vec3::new(x, y, z);
            let s = 0.75 + 0.45 * (elapsed * 3.2 + particle.seed.z).sin().abs();
            transform.scale = Vec3::splat(s);
        } else {
            let x = (particle.seed.x + elapsed * particle.speed * 0.36 * wind_x + 5.5)
                .rem_euclid(11.0)
                - 5.5;
            let y = (particle.seed.y - elapsed * particle.speed + 0.6).rem_euclid(6.4) - 0.6;
            let z = (particle.seed.z + elapsed * particle.speed * 0.20 * wind_z + 5.5)
                .rem_euclid(11.0)
                - 5.5;
            transform.translation = Vec3::new(x, y, z);
            transform.rotation = Quat::from_rotation_z(-0.28 - 0.12 * gust);
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_loading_hud(
    showcase: Res<ShowcaseState>,
    tracker: Res<WarmupTracker>,
    preview: Option<Res<LoadingPreview>>,
    mut compass_parts: Query<
        (&mut UiTransform, Has<CompassOuterRing>),
        Or<(With<CompassOuterRing>, With<CompassInnerNeedle>)>,
    >,
    mut title_label: Query<
        (&mut Text, &mut TextColor),
        (
            With<HudTitleLabel>,
            Without<HudPercentLabel>,
            Without<HudStageLabel>,
            Without<HudStageDetail>,
            Without<HudHeroName>,
            Without<HudHeroCaption>,
            Without<HudBridgeLinkText>,
        ),
    >,
    mut percent_label: Query<
        (&mut Text, &mut TextColor),
        (
            With<HudPercentLabel>,
            Without<HudTitleLabel>,
            Without<HudStageLabel>,
            Without<HudStageDetail>,
            Without<HudHeroName>,
            Without<HudHeroCaption>,
            Without<HudBridgeLinkText>,
        ),
    >,
    mut stage_label: Query<
        (&mut Text, &mut TextColor),
        (
            With<HudStageLabel>,
            Without<HudTitleLabel>,
            Without<HudPercentLabel>,
            Without<HudStageDetail>,
            Without<HudHeroName>,
            Without<HudHeroCaption>,
            Without<HudBridgeLinkText>,
        ),
    >,
    mut stage_detail: Query<
        &mut Text,
        (
            With<HudStageDetail>,
            Without<HudTitleLabel>,
            Without<HudPercentLabel>,
            Without<HudStageLabel>,
            Without<HudHeroName>,
            Without<HudHeroCaption>,
            Without<HudBridgeLinkText>,
        ),
    >,
    mut hero_name: Query<
        &mut Text,
        (
            With<HudHeroName>,
            Without<HudTitleLabel>,
            Without<HudPercentLabel>,
            Without<HudStageLabel>,
            Without<HudStageDetail>,
            Without<HudHeroCaption>,
            Without<HudBridgeLinkText>,
        ),
    >,
    mut hero_caption: Query<
        &mut Text,
        (
            With<HudHeroCaption>,
            Without<HudTitleLabel>,
            Without<HudPercentLabel>,
            Without<HudStageLabel>,
            Without<HudStageDetail>,
            Without<HudHeroName>,
            Without<HudBridgeLinkText>,
        ),
    >,
    mut fill_bar: Query<
        (&mut Node, &mut BackgroundColor),
        (
            With<HudFillBar>,
            Without<HudHeroPip>,
            Without<HudBridgeLink>,
            Without<HudHeroAccentBar>,
        ),
    >,
    mut bridge_links: Query<
        (&HudBridgeLink, &mut BackgroundColor, &mut BorderColor),
        (
            Without<HudFillBar>,
            Without<HudHeroAccentBar>,
            Without<HudHeroPip>,
        ),
    >,
    mut bridge_link_texts: Query<
        (&HudBridgeLinkText, &mut TextColor),
        (
            Without<HudTitleLabel>,
            Without<HudPercentLabel>,
            Without<HudStageLabel>,
        ),
    >,
    mut hero_accent: Query<
        &mut BackgroundColor,
        (
            With<HudHeroAccentBar>,
            Without<HudBridgeLink>,
            Without<HudHeroPip>,
            Without<HudFillBar>,
        ),
    >,
    mut hero_pips: Query<
        (&HudHeroPip, &mut BackgroundColor, &mut Node),
        (
            Without<HudBridgeLink>,
            Without<HudHeroAccentBar>,
            Without<HudFillBar>,
        ),
    >,
) {
    let elapsed = showcase.elapsed;
    let default_preview = LoadingPreview::default();
    let preview_ref = preview.as_deref().unwrap_or(&default_preview);
    let (progress, active_stage, completed, total) = preview_ref.display_state(&tracker);
    let has_error = tracker.has_error();
    let pct = (progress * 100.0).round().clamp(0.0, 100.0) as u32;

    for (mut ui, is_outer) in &mut compass_parts {
        ui.rotation = Rot2::radians(if is_outer {
            elapsed * 0.95
        } else {
            -elapsed * 1.9
        });
    }

    if let Ok((mut text, mut color)) = title_label.single_mut() {
        let next = if has_error {
            "Shader Compilation Failed"
        } else {
            "Compiling Storm Shaders..."
        };
        if text.0 != next {
            text.0 = next.into();
        }
        color.0 = if has_error { style::LOSS } else { style::CREAM };
    }

    if let Ok((mut text, mut color)) = percent_label.single_mut() {
        let next = if has_error {
            let count = tracker.errored_pipelines.max(1);
            format!(
                "FAILED  ·  {} ({count} error{})",
                active_stage.short_tag(),
                if count == 1 { "" } else { "s" }
            )
        } else if !preview_ref.enabled && tracker.waiting_pipelines > 0 {
            format!(
                "{pct}%  ·  {completed} / {total} shaders ({} compiling)",
                tracker.waiting_pipelines
            )
        } else {
            format!("{pct}%  ·  {completed} / {total} shaders")
        };
        if text.0 != next {
            text.0 = next;
        }
        color.0 = if has_error { style::LOSS } else { style::MINT };
    }
    if let Ok((mut text, mut color)) = stage_label.single_mut() {
        let next = if has_error {
            format!("Failed stage: {}", active_stage.label())
        } else if progress >= 0.999 {
            "Storm Shaders Compiled · Entering Gale Reach".into()
        } else {
            active_stage.label().into()
        };
        if text.0 != next {
            text.0 = next;
        }
        color.0 = if has_error { style::LOSS } else { style::PEACH };
    }
    if let Ok(mut text) = stage_detail.single_mut() {
        let next = active_stage.detail();
        if text.0 != next {
            text.0 = next.into();
        }
    }

    if let Ok((mut node, mut bg)) = fill_bar.single_mut() {
        node.width = Val::Percent((progress * 100.0).clamp(2.0, 100.0));
        bg.0 = if has_error { style::LOSS } else { style::MINT };
    }

    let pulse = 0.65 + 0.35 * (elapsed * 5.0).sin();
    for (link, mut bg, mut border) in &mut bridge_links {
        let status = preview_ref.display_stage_status(&tracker, link.0);
        match status {
            StageStatus::Complete => {
                bg.0 = style::MINT;
                *border = BorderColor::all(style::MINT);
            }
            StageStatus::Active => {
                bg.0 = Color::srgb(1.0, 0.72 + 0.14 * pulse, 0.45 + 0.22 * pulse);
                *border = BorderColor::all(style::PEACH);
            }
            StageStatus::Pending => {
                bg.0 = style::SURFACE;
                *border = BorderColor::all(style::RULE.with_alpha(0.5));
            }
            StageStatus::Error => {
                bg.0 = style::LOSS;
                *border = BorderColor::all(style::LOSS);
            }
        }
    }
    for (link_text, mut color) in &mut bridge_link_texts {
        let status = preview_ref.display_stage_status(&tracker, link_text.0);
        color.0 = match status {
            StageStatus::Pending => style::MUTED,
            StageStatus::Complete | StageStatus::Active | StageStatus::Error => style::INK,
        };
    }

    let active_hero = showcase.active_hero.unwrap_or(HeroId::Brann);
    let active_index = HERO_ORDER
        .iter()
        .position(|&h| h == active_hero)
        .unwrap_or(0);
    let meta = hero_meta(active_hero);
    if let Ok(mut text) = hero_name.single_mut()
        && text.0 != meta.title
    {
        text.0 = meta.title.into();
    }
    if let Ok(mut text) = hero_caption.single_mut()
        && text.0 != meta.action_caption
    {
        text.0 = meta.action_caption.into();
    }
    if let Ok(mut bg) = hero_accent.single_mut() {
        bg.0 = meta.accent;
    }
    for (pip, mut bg, mut node) in &mut hero_pips {
        let is_active = pip.0 == active_index;
        bg.0 = if is_active {
            meta.accent
        } else {
            style::SURFACE
        };
        node.width = Val::Px(if is_active { 20.0 } else { 8.0 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joint_parser_recognizes_body_and_sided_limbs() {
        assert_eq!(
            LoadingJointKind::from_node("Body"),
            Some((LoadingJointKind::Body, 0.0))
        );
        assert_eq!(
            LoadingJointKind::from_node("Arm.1"),
            Some((LoadingJointKind::Arm, 1.0))
        );
        assert_eq!(
            LoadingJointKind::from_node("Leg.-1"),
            Some((LoadingJointKind::Leg, -1.0))
        );
        assert_eq!(
            LoadingJointKind::from_node("Mantle.1"),
            Some((LoadingJointKind::Mantle, 1.0))
        );
        assert_eq!(LoadingJointKind::from_node("Unknown.1"), None);
        assert_eq!(LoadingJointKind::from_node("Arm.0"), None);
    }

    #[test]
    fn every_hero_has_finite_animated_loading_poses_across_all_joints() {
        let kinds = [
            (LoadingJointKind::Body, 0.0),
            (LoadingJointKind::Leg, -1.0),
            (LoadingJointKind::Leg, 1.0),
            (LoadingJointKind::Arm, -1.0),
            (LoadingJointKind::Arm, 1.0),
            (LoadingJointKind::Mantle, -1.0),
            (LoadingJointKind::Mantle, 1.0),
        ];
        for hero in HERO_ORDER {
            let (lift, scale) = hero_plinth_placement(hero);
            assert!(lift > 0.0 && scale > 0.5);
            for (kind, side) in kinds {
                let (rot_a, pos_a) = hero_loading_pose(hero, kind, side, 0.25);
                let (rot_b, pos_b) = hero_loading_pose(hero, kind, side, 1.65);
                assert!(rot_a.is_finite() && pos_a.is_finite());
                assert!(rot_b.is_finite() && pos_b.is_finite());
                assert!((rot_a.length() - 1.0).abs() < 0.001);
                assert!((rot_b.length() - 1.0).abs() < 0.001);
                if matches!(kind, LoadingJointKind::Arm | LoadingJointKind::Body) {
                    assert!(
                        !rot_a.abs_diff_eq(rot_b, 0.001) || !pos_a.abs_diff_eq(pos_b, 0.001),
                        "{hero:?} {kind:?}({side}) did not animate between t=0.25 and t=1.65"
                    );
                }
            }
        }
    }

    #[test]
    fn kestral_cloak_always_billows_backward_away_from_legs() {
        for step in 0..24 {
            let t = step as f32 * 0.25;
            let (rot, _) = hero_loading_pose(HeroId::Kestral, LoadingJointKind::Mantle, 1.0, t);
            let (x_pitch, _, _) = rot.to_euler(EulerRot::XYZ);
            assert!(
                x_pitch < 0.0,
                "expected negative X cloak pitch at t={t}, got {x_pitch}"
            );
        }
    }

    #[test]
    fn hero_cycle_wraps_through_full_roster_with_smooth_transitions() {
        let (idx0, _, s0) = hero_cycle_state(0.0, 0);
        assert_eq!(idx0, 0);
        assert_eq!(s0, 0.0);

        let (idx_mid, _, s_mid) = hero_cycle_state(HERO_CYCLE_SECONDS * 0.5, 0);
        assert_eq!(idx_mid, 0);
        assert!((s_mid - 1.0).abs() < 0.001);

        let (idx_next, _, _) = hero_cycle_state(HERO_CYCLE_SECONDS + 0.5, 0);
        assert_eq!(idx_next, 1);

        let (idx_wrap, _, _) = hero_cycle_state(HERO_CYCLE_SECONDS * 5.0 + 0.5, 2);
        assert_eq!(idx_wrap, 2);
    }

    #[test]
    fn orbital_camera_stays_at_diorama_distance_and_faces_plinth() {
        let origin = LOADING_STAGE_ORIGIN;
        let a = orbital_camera_transform(origin, 0.0);
        let b = orbital_camera_transform(origin, 3.0);
        assert!(a.translation.is_finite() && b.translation.is_finite());
        assert!(a.translation.distance(b.translation) > 0.5);
        let focus = origin + Vec3::new(0.0, 1.18, 0.0);
        let to_focus = (focus - a.translation).normalize();
        assert!(a.forward().dot(to_focus) > 0.99);
    }

    #[test]
    fn wind_gust_is_bounded_between_zero_and_one() {
        for step in 0..200 {
            let g = wind_gust(step as f32 * 0.17);
            assert!((0.0..=1.0).contains(&g), "wind_gust out of range: {g}");
        }
    }

    #[test]
    fn hud_surfaces_failed_stage_instead_of_hundred_percent() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ShowcaseState>()
            .insert_resource(WarmupTracker {
                stage: WarmupStage::CombatShaders,
                completed_stages: WarmupStage::CombatShaders.index(),
                failed_stage: Some(WarmupStage::CombatShaders),
                errored_pipelines: 1,
                ..default()
            })
            .add_systems(Update, update_loading_hud);

        let title = app
            .world_mut()
            .spawn((
                HudTitleLabel,
                Text::new("Compiling Storm Shaders..."),
                TextColor(style::CREAM),
            ))
            .id();
        let percent = app
            .world_mut()
            .spawn((HudPercentLabel, Text::new("0%"), TextColor(style::MINT)))
            .id();
        let stage = app
            .world_mut()
            .spawn((HudStageLabel, Text::new(""), TextColor(style::PEACH)))
            .id();
        let failed_link = app
            .world_mut()
            .spawn((
                HudBridgeLink(WarmupStage::CombatShaders),
                BackgroundColor(style::SURFACE),
                BorderColor::all(style::RULE),
            ))
            .id();
        let fill = app
            .world_mut()
            .spawn((HudFillBar, Node::default(), BackgroundColor(style::MINT)))
            .id();

        app.update();

        assert_eq!(
            app.world().get::<Text>(title).unwrap().0,
            "Shader Compilation Failed"
        );
        assert_eq!(app.world().get::<TextColor>(title).unwrap().0, style::LOSS);
        let pct_text = &app.world().get::<Text>(percent).unwrap().0;
        assert!(pct_text.contains("FAILED") && pct_text.contains("COMBAT"));
        assert!(!pct_text.contains("100%"));
        assert!(
            app.world()
                .get::<Text>(stage)
                .unwrap()
                .0
                .contains(WarmupStage::CombatShaders.label())
        );
        assert_eq!(
            app.world().get::<BackgroundColor>(failed_link).unwrap().0,
            style::LOSS
        );
        assert_eq!(
            app.world().get::<BackgroundColor>(fill).unwrap().0,
            style::LOSS
        );
    }
}
