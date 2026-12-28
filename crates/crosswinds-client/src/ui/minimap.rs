use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    input::{
        InputSystems,
        mouse::{MouseScrollUnit, MouseWheel},
    },
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    text::FontSize,
    ui::UiGlobalTransform,
};
use crosswinds_protocol::{PingKind, PlayerId, TeamPing};
use crosswinds_sim::{AnchorState, CombatBody, Team, Terrain, modes::arena::BargeStatus};

mod raster;
use raster::{Raster, downsample};

use crate::{
    CameraRig, Game, MatchHud, ShoulderLook,
    hud_input::{self, CursorMode, HudPointer},
    menu::{LiveMatch, Screen},
    net::Online,
    present_camera,
    role_camera::CameraView,
    sample_input,
    script::{self, ScriptDevice, ScriptSeats},
    settings::ClientSettings,
    team_hud::{TeamSignals, map_ping_kind},
    ui_style as style,
};

const WIDTH: u32 = 248;
const HEIGHT: u32 = 225;
const SOURCE_SIZE: UVec2 = UVec2::new(WIDTH * 3, HEIGHT * 3);
const INSET: f32 = 8.0;
const NEARBY_RADIUS_METERS: f32 = 58.0; // About eight seconds at the normal 7.2 m/s walk speed.
const PLAYER_RADIUS: f32 = 4.0;
const GLOW_RADIUS: f32 = 10.0;
const CONE_LENGTH: f32 = 20.0;
const FRAME: Vec2 = Vec2::new((WIDTH - 1) as f32, (HEIGHT - 1) as f32);

type Ink = [u8; 4];
const WATER: Ink = [19, 26, 33, 255];
const LANES: [Ink; 3] = [
    [148, 179, 221, 255],
    [212, 193, 138, 255],
    [202, 135, 93, 255],
];
const LINKS: Ink = [83, 100, 108, 255];
const PLAYER: Ink = [249, 241, 163, 255];

pub(crate) struct Minimap;

impl Plugin for Minimap {
    fn build(&self, app: &mut App) {
        app.init_resource::<MapView>()
            .add_systems(Startup, spawn)
            .add_systems(Update, fade)
            .add_systems(OnExit(LiveMatch), |mut view: ResMut<MapView>| {
                *view = MapView::default()
            })
            .add_systems(OnExit(Screen::Playing), |mut view: ResMut<MapView>| {
                view.drag = None
            })
            .add_systems(
                PreUpdate,
                interact
                    .after(InputSystems)
                    .after(sample_input)
                    .run_if(script::frame_controls)
                    .run_if(script::can_tick)
                    .run_if(crate::action_recording::accepting_live_input)
                    .run_if(crate::loading::match_frame_ready)
                    .run_if(in_state(Screen::Playing))
                    .run_if(crate::view_transition::accepts_input),
            )
            .add_systems(
                FixedPreUpdate,
                interact
                    .after(sample_input)
                    .run_if(script::tick_commands)
                    .run_if(script::can_tick)
                    .run_if(crate::loading::match_frame_ready)
                    .run_if(crate::view_transition::accepts_input),
            )
            .add_systems(
                Update,
                refresh
                    .after(present_camera)
                    .before(crate::shoulder::apply_shake)
                    .run_if(in_state(LiveMatch)),
            );
    }
}

#[derive(Resource)]
struct MapImage {
    texture: Handle<Image>,
    projections: [MapProjection; 2],
    source: Vec<u8>,
    sampled: Vec<u8>,
    sampling: Option<(Vec2, f32, UVec2, bool)>,
}

#[derive(Component)]
struct CampaignLegend;

#[derive(Component)]
struct PingHint;

impl MapImage {
    fn base(&self, map: &Terrain) -> &MapProjection {
        &self.projections[usize::from(map.arena_site().is_some())]
    }
}

#[derive(Component)]
struct BridgeReadout;

#[derive(Component)]
struct MapOpacity;

#[derive(Component)]
struct MapPanel;

#[derive(Component)]
struct MapSurface;

#[derive(Resource)]
struct MapView {
    zoom: f32,
    center: Vec2,
    drag: Option<Vec2>,
}

impl Default for MapView {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            center: Vec2::splat(0.5),
            drag: None,
        }
    }
}

impl MapView {
    fn map_point(&self, pointer: Vec2) -> Vec2 {
        self.center + (pointer - 0.5) / self.zoom
    }

    fn zoom_at(&mut self, pointer: Vec2, scroll: f32, limit: f32) {
        let anchor = self.map_point(pointer);
        self.zoom = (self.zoom * 1.25_f32.powf(scroll)).clamp(1.0, limit);
        self.center = anchor - (pointer - 0.5) / self.zoom;
        self.clamp(limit);
    }

    fn pan(&mut self, delta: Vec2, limit: f32) {
        self.center -= delta / self.zoom;
        self.clamp(limit);
    }

    fn clamp(&mut self, limit: f32) {
        // At close range the player can center on the shoreline, even where the full map ends.
        let progress = (self.zoom - 1.0) / (limit - 1.0).max(f32::EPSILON);
        let margin = Vec2::splat((1.0 - progress) * 0.5 / self.zoom);
        self.center = self.center.clamp(margin, Vec2::ONE - margin);
    }

    fn projection(&self, base: &MapProjection) -> MapProjection {
        MapProjection {
            center: base.center + (self.center - 0.5) * FRAME / base.scale,
            scale: base.scale * self.zoom,
        }
    }
}

fn extent(size: UVec2) -> Extent3d {
    Extent3d {
        width: size.x,
        height: size.y,
        depth_or_array_layers: 1,
    }
}

fn spawn(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mut image = Image::new_fill(
        extent(UVec2::new(WIDTH, HEIGHT)),
        TextureDimension::D2,
        &WATER,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::linear();
    let texture = images.add(image);
    commands
        .spawn((
            MatchHud,
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                right: Val::ZERO,
                bottom: Val::ZERO,
                width: Val::Px(WIDTH as f32),
                max_width: Val::Percent(30.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .with_children(|hud| {
            hud.spawn((
                BridgeReadout,
                MapOpacity,
                MapPanel,
                Text::default(),
                style::heading(13.0),
                TextColor(style::PINK),
                BackgroundColor(style::PANEL),
                Node {
                    padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                    ..default()
                },
            ));
            hud.spawn((
                MapOpacity,
                MapSurface,
                ImageNode::new(texture.clone()),
                Node {
                    width: Val::Percent(100.0),
                    aspect_ratio: Some(WIDTH as f32 / HEIGHT as f32),
                    ..default()
                },
            ));
            hud.spawn((
                MapOpacity,
                MapPanel,
                BackgroundColor(style::PANEL),
                Node {
                    padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(2.0),
                    ..default()
                },
            ))
            .with_children(|footer| {
                footer
                    .spawn((
                        CampaignLegend,
                        Node {
                            justify_content: JustifyContent::SpaceEvenly,
                            ..default()
                        },
                    ))
                    .with_children(|legend| {
                        for (name, ink) in ["High", "Storm", "Docks"].into_iter().zip(LANES) {
                            let [r, g, b, _] = muted(ink, 0.62);
                            legend.spawn((
                                MapOpacity,
                                Text::new(name),
                                TextFont::from_font_size(FontSize::Px(12.0)),
                                TextColor(Color::srgb_u8(r, g, b)),
                            ));
                        }
                    });
                footer.spawn((
                    MapOpacity,
                    PingHint,
                    Text::default(),
                    style::text(11.0),
                    TextColor(style::MUTED),
                ));
            });
        });
    commands.insert_resource(MapImage {
        texture,
        projections: [
            MapProjection::for_terrain(Terrain::gale_reach()),
            MapProjection::for_terrain(Terrain::the_bellring()),
        ],
        source: vec![0; (SOURCE_SIZE.x * SOURCE_SIZE.y * 4) as usize],
        sampled: Vec::new(),
        sampling: None,
    });
}

fn interact(
    look: Res<ShoulderLook>,
    settings: Res<ClientSettings>,
    pointer: HudPointer,
    surface: Single<(&ComputedNode, &UiGlobalTransform), With<MapSurface>>,
    (keys, mouse): (Res<ButtonInput<KeyCode>>, Res<ButtonInput<MouseButton>>),
    mut wheel: MessageReader<MouseWheel>,
    device: Option<Res<ScriptDevice>>,
    map_image: Res<MapImage>,
    mut view: ResMut<MapView>,
    mut signals: ResMut<TeamSignals>,
    mut online: ResMut<Online>,
    game: Res<Game>,
    time: Res<Time<Real>>,
    seats: Option<Res<ScriptSeats>>,
    mut spectator: Option<ResMut<crate::spectator::SpectatorState>>,
) {
    let scroll = wheel
        .read()
        .map(|event| match event.unit {
            MouseScrollUnit::Line => event.y,
            MouseScrollUnit::Pixel => event.y / 40.0,
        })
        .sum::<f32>();
    let (keys, mouse, scroll) = device
        .as_deref()
        .filter(|device| device.fixed)
        .map_or((&*keys, &*mouse, scroll), |device| {
            (&device.keys, &device.mouse, device.scroll)
        });
    let at = pointer
        .position()
        .and_then(|point| hud_input::hit(point, surface.0, surface.1));
    let spectating = spectator.as_ref().is_some_and(|s| s.active);
    let Some(at) = at.filter(|_| {
        (spectating || look.cursor_mode == CursorMode::CombatHud)
            && settings.values().minimap_opacity > 0.0
    }) else {
        if view.drag.is_some() {
            view.drag = None;
        }
        return;
    };
    let over = hud_input::inside(at);
    let hero = seats
        .as_ref()
        .map_or(&game.0.hero, |seats| seats.controlled(&game.0));
    let map = game.0.terrain();
    let base = map_image.base(map);
    let limit = base.zoom_limit();
    if over && scroll.is_finite() && scroll != 0.0 {
        let player = view
            .projection(base)
            .hero(hero.position, PLAYER_RADIUS, view.zoom);
        let over_player = (at * FRAME).distance(player) <= PLAYER_RADIUS + GLOW_RADIUS;
        view.zoom_at(at, scroll, limit);
        if scroll > 0.0 && view.zoom == limit && over_player {
            view.center = base.point(hero.position.to_array()) / FRAME;
            view.clamp(limit);
        }
    }
    if mouse.pressed(MouseButton::Middle) {
        if let Some(previous) = view.drag {
            if previous != at {
                view.pan(at - previous, limit);
                view.drag = Some(at);
            }
        } else if over && mouse.just_pressed(MouseButton::Middle) {
            view.drag = Some(at);
        }
    } else if view.drag.is_some() {
        view.drag = None;
    }
    if over && !mouse.pressed(MouseButton::Middle) && mouse.pressed(MouseButton::Left) {
        let projection = view.projection(base);
        let world = projection.center + (at - 0.5) * FRAME / projection.scale;
        if let Some(spec) = spectator.as_mut().filter(|s| s.active) {
            let [bound_x, bound_z] = map.bounds;
            let max_x = (bound_x * 0.55).max(40.0);
            let max_z = (bound_z * 0.55).max(40.0);
            spec.target_focus = Vec3::new(
                world.x.clamp(-max_x, max_x),
                spec.target_focus.y,
                world.y.clamp(-max_z, max_z),
            );
            spec.set_mode(crate::spectator::SpectatorCameraMode::Free);
            return;
        }
        if !mouse.just_pressed(MouseButton::Left) {
            return;
        }
        let ping = TeamPing {
            position: Some(world.round().to_array().map(|axis| axis as i16)),
            kind: match map_ping_kind(keys) {
                PingKind::Cross if map.arena_site().is_some() => PingKind::Attention,
                kind => kind,
            },
        };
        if ping.valid_for(map.bounds) {
            signals.send(
                &mut online,
                PlayerId(hero.instance.0),
                ping,
                time.elapsed_secs_f64(),
            );
        }
    }
}

fn fade(
    settings: Res<ClientSettings>,
    mut parts: Query<
        (
            Option<&mut BackgroundColor>,
            Option<&mut ImageNode>,
            Option<&mut TextColor>,
            Has<MapPanel>,
        ),
        With<MapOpacity>,
    >,
) {
    if settings.is_changed() {
        let opacity = settings.values().minimap_opacity;
        for (background, image, text, panel) in &mut parts {
            if panel && let Some(mut background) = background {
                background.0.set_alpha(opacity);
            }
            if let Some(mut image) = image {
                image.color.set_alpha(opacity);
            }
            if let Some(mut text) = text {
                text.0.set_alpha(opacity);
            }
        }
    }
}

fn refresh(
    game: Res<Game>,
    mut map_image: ResMut<MapImage>,
    mut images: ResMut<Assets<Image>>,
    mut last: Local<Option<f32>>,
    mut label: Single<&mut Text, (With<BridgeReadout>, Without<PingHint>)>,
    mut legend: Single<&mut Node, With<CampaignLegend>>,
    signals: Res<TeamSignals>,
    time: Res<Time<Real>>,
    camera: Single<(&Transform, &Projection), With<CameraRig>>,
    camera_view: CameraView,
    mut prior_cone: Local<Option<(Vec2, f32)>>,
    mut hint: Single<&mut Text, (With<PingHint>, Without<BridgeReadout>)>,
    view: Res<MapView>,
    surface: Single<&ComputedNode, With<MapSurface>>,
    spectator: Option<Res<crate::spectator::SpectatorState>>,
) {
    let map = game.0.terrain();
    let arena = map.arena_site();
    let display = if arena.is_some() {
        Display::None
    } else {
        Display::Flex
    };
    if legend.display != display {
        legend.display = display;
    }
    label.set_if_neq(Text::new(match game.0.anchor {
        _ if arena.is_some() => "The Bellring".into(),
        AnchorState::Ready => "Storm anchor ready".into(),
        AnchorState::Capturing { remaining, .. } => {
            format!("Anchor capture · {:.0}s", remaining.ceil())
        }
        AnchorState::Scheduled { .. } => "Bridge opening · High ↔ Docks".into(),
        AnchorState::Open { remaining } => format!("Bridge closes in {:.0}s", remaining.ceil()),
        AnchorState::Cooling { remaining } => format!("Anchor returns in {:.0}s", remaining.ceil()),
    }));
    hint.set_if_neq(Text::new(if spectator.as_ref().is_some_and(|s| s.active) {
        "Click to pan camera\nScroll to zoom · Middle drag to pan"
    } else if arena.is_some() {
        "Alt + click to ping · Z / V\nScroll to zoom · Middle drag to pan"
    } else {
        "Alt + click to ping · Z / X / V\nScroll to zoom · Middle drag to pan"
    }));
    let (transform, lens) = *camera;
    let cone = if game.0.hero.health > 0.0
        && camera_view.subject(&game.0).instance_id() == game.0.hero.instance
        && let Projection::Perspective(lens) = lens
    {
        let forward = transform.forward().xz();
        let slope = (lens.fov * 0.5).tan() * lens.aspect_ratio;
        Some((
            forward.normalize_or_zero(),
            slope / forward.length().max(0.4),
        ))
    } else {
        None
    };
    let now = time.elapsed_secs();
    let size = surface.size().round().as_uvec2().min(SOURCE_SIZE);
    if !size.cmpgt(UVec2::ONE).all() {
        return;
    }
    let sampling = (view.center, view.zoom, size, arena.is_some());
    let interval = if *prior_cone == cone { 0.085 } else { 0.05 };
    if map_image.sampling == Some(sampling)
        && !signals.is_changed()
        && last.is_some_and(|previous| now - previous < interval)
    {
        return;
    }
    *prior_cone = cone;
    *last = Some(now);
    let projection = view.projection(map_image.base(map));
    if map_image.sampling != Some(sampling) {
        let MapImage {
            source, sampled, ..
        } = &mut *map_image;
        let mut source_raster = Raster::new(source, SOURCE_SIZE);
        source_raster.clear(WATER);
        draw_terrain(&mut source_raster, map, &projection);
        sampled.resize((size.x * size.y * 4) as usize, 0);
        downsample(source, SOURCE_SIZE, sampled, size);
        map_image.sampling = Some(sampling);
    }
    let Some(mut image) = images.get_mut(&map_image.texture) else {
        return;
    };
    if image.texture_descriptor.size != extent(size) {
        image.resize(extent(size));
    }
    let Some(pixels) = image.data.as_mut() else {
        return;
    };
    pixels.copy_from_slice(&map_image.sampled);
    let mut canvas = Raster::new(pixels, size);
    if let Some(tops) = map.cover_heights() {
        for (cover, top) in map.cover().iter().zip(tops) {
            if top > 0.20 {
                canvas.dot(projection.point(cover.center), 2.0, [93, 113, 122, 255]);
            }
        }
    }
    for wall in game.0.pushable_walls() {
        if wall.folding_screen().is_some() && !game.0.can_scout_screen(game.0.hero.team, wall) {
            continue;
        }
        let bounds = wall.bounds();
        let center = Vec3::from_array(bounds.center);
        let along = if bounds.size[0] > bounds.size[2] {
            Vec3::X * (bounds.size[0] * 0.5)
        } else {
            Vec3::Z * (bounds.size[2] * 0.5)
        };
        let screen = wall.folding_screen().is_some();
        let color = if screen {
            [111, 240, 218, 255]
        } else {
            [245, 179, 78, 255]
        };
        canvas.line(
            projection.point((center - along).to_array()),
            projection.point((center + along).to_array()),
            if screen { 2.2 } else { 1.2 },
            color,
        );
        if screen {
            canvas.dot(
                projection.point(center.to_array()),
                1.5,
                [255, 255, 235, 255],
            );
        }
    }
    let landings = arena.is_none().then(|| {
        map.shortcut_endpoints()
            .map(|point| projection.point(point.to_array()))
    });
    if let Some([a, b]) = landings {
        if game.0.shortcut_active() {
            canvas.line(a, b, 1.0, [92, 226, 232, 255]);
        }
        let landing = match game.0.anchor {
            AnchorState::Capturing { .. } | AnchorState::Scheduled { .. } => [255, 188, 212, 255],
            AnchorState::Open { .. } => [172, 239, 222, 255],
            _ => [129, 100, 145, 255],
        };
        for endpoint in [a, b] {
            canvas.dot(endpoint, 4.0, landing);
            canvas.dot(endpoint, 2.0, [24, 21, 40, 255]);
        }
    }
    if arena.is_none()
        && let Some([sa, sb]) = map
            .secondary_shortcut_endpoints()
            .map(|pair| pair.map(|point| projection.point(point.to_array())))
    {
        if game.0.secondary_shortcut_active() {
            canvas.line(sa, sb, 1.0, [92, 226, 232, 255]);
        }
        let landing = if game.0.secondary_shortcut_active() {
            [172, 239, 222, 255]
        } else {
            [129, 100, 145, 255]
        };
        for endpoint in [sa, sb] {
            canvas.dot(endpoint, 4.0, landing);
            canvas.dot(endpoint, 2.0, [24, 21, 40, 255]);
        }
    }
    if arena.is_none() {
        for (index, vent) in map.wind_lifts.iter().enumerate() {
            let ready = game
                .0
                .wind_lift_cooldowns()
                .get(index)
                .is_none_or(|&remaining| remaining <= 0.0);
            canvas.dot(
                projection.point(vent.origin),
                2.0,
                if ready {
                    [92, 226, 232, 255]
                } else {
                    [129, 100, 145, 255]
                },
            );
        }
        let timer_viewer = camp_timer_viewer_team(spectator.as_deref(), game.0.hero.team);
        for timer in game.0.camp_timers_for_team(timer_viewer) {
            let point = projection.point(timer.position.to_array());
            let is_boss = timer.kind.is_boss();
            let base_radius = if is_boss {
                4.2
            } else if timer.buff.is_some() {
                3.0
            } else {
                2.2
            };
            let color = match timer.status {
                crosswinds_sim::CampTimerStatus::Alive => {
                    if is_boss {
                        [188, 128, 255, 255]
                    } else if let Some(buff) = timer.buff {
                        match buff {
                            crosswinds_sim::CampBuffKind::GaleCrest => [92, 226, 245, 255],
                            crosswinds_sim::CampBuffKind::ReefMight => [246, 118, 86, 255],
                            crosswinds_sim::CampBuffKind::Slipstream => [98, 236, 188, 255],
                            crosswinds_sim::CampBuffKind::TempestBanner => [206, 138, 255, 255],
                        }
                    } else {
                        [216, 184, 112, 255]
                    }
                }
                crosswinds_sim::CampTimerStatus::Waiting { remaining }
                | crosswinds_sim::CampTimerStatus::Respawning { remaining }
                    if remaining <= 15.0 =>
                {
                    [248, 198, 72, 255]
                }
                crosswinds_sim::CampTimerStatus::Waiting { .. }
                | crosswinds_sim::CampTimerStatus::Respawning { .. } => [78, 92, 102, 255],
            };
            canvas.dot(point, base_radius, color);
            if !matches!(timer.status, crosswinds_sim::CampTimerStatus::Alive) {
                canvas.dot(point, (base_radius - 1.2).max(0.8), [22, 26, 34, 255]);
            }
        }
        if let Some(barge) = game.0.campaign_barge() {
            let color = match barge.body.combatant().team_opt() {
                Some(team) => team_ink(team),
                None => [240, 220, 140, 255],
            };
            canvas.dot(
                projection.point(barge.body.hurtbox().position.to_array()),
                3.6,
                color,
            );
        }
    }
    for team in [Team::Tide, Team::Gale] {
        let site = arena.map_or_else(|| map.core_position(team), |site| site.gate(team));
        canvas.dot(
            projection.point(site.to_array()),
            5.0,
            muted(team_ink(team), 0.38),
        );
    }
    for tower in game.0.towers().iter().filter(|tower| tower.health > 0.0) {
        canvas.dot(
            projection.point(tower.position.to_array()),
            2.0,
            muted(team_ink(tower.team), 0.65),
        );
    }
    let active_spec = spectator.as_deref().filter(|s| s.active);
    for unit in game
        .0
        .minions()
        .iter()
        .filter(|unit| active_spec.is_none_or(|spec| spec.visible_to_fog(unit.team)))
    {
        canvas.dot(
            projection.point(unit.position.to_array()),
            1.0,
            muted(team_ink(unit.team), 0.70),
        );
    }
    let anchor =
        projection.point(arena.map_or_else(|| map.anchor().position, |site| site.tow_point));
    match game.0.arena_barge() {
        Some(BargeStatus::Available { .. }) => canvas.ring(anchor, [246, 177, 82, 255]),
        Some(BargeStatus::UnderTow { position, team, .. }) => {
            canvas.dot(projection.point(position), 5.0, team_ink(team));
        }
        None if arena.is_none() => canvas.dot(
            anchor,
            3.0,
            if game.0.anchor.is_open() {
                [109, 233, 217, 255]
            } else {
                [246, 177, 82, 255]
            },
        ),
        _ => {}
    }
    for hero in game.0.heroes().filter(|hero| {
        hero.health > 0.0
            && if let Some(spec) = active_spec {
                spec.visible_to_fog(hero.team)
            } else {
                hero.instance != game.0.hero.instance
                    && !game.0.hero_hidden_in_bush(game.0.hero.team, hero)
            }
    }) {
        let marker = projection.hero(hero.position, 4.0, view.zoom);
        canvas.dot(marker, 4.0, [12, 19, 26, 255]);
        canvas.dot(marker, 3.0, team_ink(hero.team));
    }
    if game.0.hero.health > 0.0 {
        let at = projection.hero(game.0.hero.position, PLAYER_RADIUS, view.zoom);
        if let Some((heading, slope)) = cone {
            canvas.cone(at, heading, slope, CONE_LENGTH, PLAYER);
        }
        canvas.glow(at, GLOW_RADIUS, PLAYER);
        canvas.dot(at, PLAYER_RADIUS + 1.0, [12, 19, 26, 255]);
        canvas.dot(at, PLAYER_RADIUS, PLAYER);
    }
    if let Some(spec) = spectator.as_ref().filter(|s| s.active) {
        let pulse = 0.5 + 0.5 * (now * 4.2).sin();
        let tip_time = spec
            .timeline
            .iter()
            .next_back()
            .map_or(game.0.time, |e| e.time_seconds.max(game.0.time));
        for event in spec
            .timeline
            .iter()
            .rev()
            .filter(|e| tip_time - e.time_seconds <= 15.0 || spec.last_jump_key == Some(e.key))
            .take(3)
        {
            let color = match event.kind {
                crosswinds_protocol::spectator::SpectatorEventKind::Fight
                | crosswinds_protocol::spectator::SpectatorEventKind::Kill => [255, 130, 148, 255],
                crosswinds_protocol::spectator::SpectatorEventKind::TowerAttack
                | crosswinds_protocol::spectator::SpectatorEventKind::TowerFall => {
                    [255, 201, 171, 255]
                }
                crosswinds_protocol::spectator::SpectatorEventKind::Objective => {
                    [176, 240, 212, 255]
                }
            };
            let pt = projection.point(event.position);
            canvas.ring(pt, color);
            if pulse > 0.45 {
                canvas.dot(pt, 3.0 + pulse * 2.5, color);
            }
        }
        // Camera frustum rectangle centered on spectator focus point.
        let half_w = (spec.distance * 0.65).clamp(8.0, 42.0);
        let half_h = (spec.distance * 0.38).clamp(5.0, 25.0);
        let (sy, cy) = spec.yaw.sin_cos();
        let right = Vec2::new(cy, -sy);
        let fwd = Vec2::new(-sy, -cy);
        let center = Vec2::new(spec.focus_point.x, spec.focus_point.z);
        let corners = [
            center - right * half_w - fwd * half_h,
            center + right * half_w - fwd * half_h,
            center + right * half_w + fwd * half_h,
            center - right * half_w + fwd * half_h,
        ]
        .map(|p| projection.point([p.x, 0.0, p.y]));
        let frustum_color = [255, 184, 209, 255];
        for i in 0..4 {
            canvas.line(corners[i], corners[(i + 1) % 4], 1.5, frustum_color);
        }
    }
    if let Some((_, ping)) = signals.visible(time.elapsed_secs_f64()) {
        let color = match ping.kind {
            PingKind::Contest => [255, 188, 212, 255],
            PingKind::Cross => [172, 239, 222, 255],
            PingKind::Retreat => [255, 155, 132, 255],
            PingKind::Attention => [249, 241, 163, 255],
        };
        if let Some([x, z]) = ping.position {
            canvas.ring(projection.point([f32::from(x), 0.0, f32::from(z)]), color);
        } else if ping.kind == PingKind::Contest {
            canvas.ring(anchor, color);
        } else if let Some(site) = arena {
            if ping.kind == PingKind::Retreat {
                canvas.ring(
                    projection.point(site.gate(game.0.hero.team).to_array()),
                    color,
                );
            }
        } else if let Some(points) = landings {
            for point in points {
                canvas.ring(point, color);
            }
        }
    }
}

fn draw_terrain(canvas: &mut Raster, map: &Terrain, projection: &MapProjection) {
    if let Some(arena) = map.arena_site() {
        let center = projection.point([0.0; 3]);
        let rim = arena.floor_radius * projection.scale;
        canvas.dot(center, rim, [104, 150, 159, 255]);
        canvas.dot(center, rim - 2.0, [48, 75, 88, 255]);
        canvas.dot(center, rim * 0.75, [53, 84, 93, 255]);
        return;
    }
    for connection in &map.connections {
        for edge in connection.windows(2) {
            canvas.line(
                projection.point(edge[0]),
                projection.point(edge[1]),
                1.0,
                LINKS,
            );
        }
    }
    for (index, ink) in LANES.into_iter().enumerate() {
        let color = muted(ink, 0.62);
        let mut route = map
            .lane_route(index, Team::Tide)
            .map(|point| projection.point(point.to_array()));
        if let Some(mut start) = route.next() {
            for end in route {
                canvas.line(start, end, 2.0, color);
                start = end;
            }
        }
    }
}

fn camp_timer_viewer_team(
    spectator: Option<&crate::spectator::SpectatorState>,
    player_team: Team,
) -> Option<Team> {
    match spectator.filter(|s| s.active) {
        Some(spec) if !spec.can_cycle_fog() => None,
        Some(spec) => match spec.fog_view {
            crate::spectator::FogView::Both => None,
            crate::spectator::FogView::Tide => Some(Team::Tide),
            crate::spectator::FogView::Gale => Some(Team::Gale),
        },
        None => Some(player_team),
    }
}

fn team_ink(team: Team) -> Ink {
    match team {
        Team::Tide => [64, 210, 238, 255],
        Team::Gale => [244, 107, 96, 255],
    }
}

fn muted([r, g, b, a]: Ink, amount: f32) -> Ink {
    let gray = r as f32 * 0.2126 + g as f32 * 0.7152 + b as f32 * 0.0722;
    let [r, g, b] = [r, g, b].map(|value| (value as f32).lerp(gray, amount).round() as u8);
    [r, g, b, a]
}

struct MapProjection {
    center: Vec2,
    scale: f32,
}

impl MapProjection {
    fn for_terrain(map: &Terrain) -> Self {
        if let Some(arena) = map.arena_site() {
            let diameter = arena.floor_radius * 2.0;
            return Self {
                center: Vec2::ZERO,
                scale: ((WIDTH.min(HEIGHT) - 1) as f32 - 2.0 * INSET) / diameter,
            };
        }
        let points = map
            .lanes
            .iter()
            .flat_map(|lane| lane.waypoints.iter().copied())
            .chain(map.connections.iter().flatten().copied())
            .chain(map.cores.iter().map(|core| core.position))
            .chain(map.towers.iter().map(|tower| tower.position))
            .chain(map.shortcut_endpoints().map(|point| point.to_array()))
            .chain([map.anchor().position]);
        let (min, max) = points.fold(
            (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
            |(min, max), [x, _, z]| {
                let point = Vec2::new(x, z);
                (min.min(point), max.max(point))
            },
        );
        Self {
            center: (min + max) * 0.5,
            scale: ((FRAME - 2.0 * INSET) / (max - min)).min_element(),
        }
    }

    fn zoom_limit(&self) -> f32 {
        (FRAME.length() / (2.0 * self.scale * NEARBY_RADIUS_METERS)).max(1.0)
    }

    fn point(&self, [x, _, z]: [f32; 3]) -> Vec2 {
        (Vec2::new(x, z) - self.center) * self.scale + FRAME * 0.5
    }

    fn hero(&self, position: Vec3, radius: f32, zoom: f32) -> Vec2 {
        let point = self.point(position.to_array());
        if zoom > 1.0 {
            return point;
        }
        let margin = Vec2::splat(radius + 1.0);
        point.clamp(margin, FRAME - margin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_preserves_the_point_under_the_cursor_and_pan_moves_content_with_the_drag() {
        let mut view = MapView::default();
        let limit = MapProjection::for_terrain(Terrain::gale_reach()).zoom_limit();
        let cursor = Vec2::new(0.32, 0.68);
        let before = view.map_point(cursor);
        view.zoom_at(cursor, 4.0, limit);
        assert!(view.zoom > 2.0);
        assert!(view.map_point(cursor).abs_diff_eq(before, 0.00001));
        let delta = Vec2::new(0.10, -0.05);
        view.pan(delta, limit);
        assert!(view.map_point(cursor + delta).abs_diff_eq(before, 0.00001));
    }

    #[test]
    fn panning_is_bounded_and_zooming_out_restores_the_full_map() {
        let mut view = MapView::default();
        let base = MapProjection::for_terrain(Terrain::gale_reach());
        let limit = base.zoom_limit();
        view.zoom_at(Vec2::ZERO, 100.0, limit);
        assert_eq!(view.zoom, limit);
        let half_diagonal = FRAME.length() * 0.5 / view.projection(&base).scale;
        assert!((half_diagonal - NEARBY_RADIUS_METERS).abs() < 0.01);
        view.pan(Vec2::splat(-100.0), limit);
        assert_eq!(view.center, Vec2::ONE);
        view.zoom_at(Vec2::ONE, -100.0, limit);
        assert_eq!(view.zoom, 1.0);
        assert_eq!(view.center, Vec2::splat(0.5));
    }

    #[test]
    fn the_click_projection_inverts_the_render_projection_after_pan_and_zoom() {
        let base = MapProjection::for_terrain(Terrain::gale_reach());
        let mut view = MapView::default();
        view.zoom_at(Vec2::splat(0.5), 3.0, base.zoom_limit());
        view.pan(Vec2::new(0.12, -0.05), base.zoom_limit());
        let projection = view.projection(&base);
        let at = Vec2::new(0.71, 0.25);
        let world = projection.center + (at - 0.5) * FRAME / projection.scale;
        assert!(
            projection
                .point([world.x, 0.0, world.y])
                .abs_diff_eq(at * FRAME, 0.0001)
        );
    }

    #[test]
    fn camp_timer_viewer_team_respects_spectator_fog_view() {
        use crate::spectator::{FogView, SpectatorState};
        use crosswinds_protocol::social::SpectatePolicy;

        assert_eq!(camp_timer_viewer_team(None, Team::Gale), Some(Team::Gale));

        let mut spec = SpectatorState::default();
        assert_eq!(
            camp_timer_viewer_team(Some(&spec), Team::Tide),
            Some(Team::Tide)
        );

        spec.active = true;
        spec.policy = SpectatePolicy::Live;
        spec.fog_view = FogView::Both;
        assert_eq!(camp_timer_viewer_team(Some(&spec), Team::Tide), None);

        spec.fog_view = FogView::Tide;
        assert_eq!(
            camp_timer_viewer_team(Some(&spec), Team::Gale),
            Some(Team::Tide)
        );

        spec.fog_view = FogView::Gale;
        assert_eq!(
            camp_timer_viewer_team(Some(&spec), Team::Tide),
            Some(Team::Gale)
        );

        spec.policy = SpectatePolicy::Delayed;
        spec.fog_view = FogView::Tide;
        assert_eq!(camp_timer_viewer_team(Some(&spec), Team::Tide), None);
    }
}
