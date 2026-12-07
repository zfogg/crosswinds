use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    text::FontSize,
};
use crosswinds_protocol::PingKind;
use crosswinds_sim::{AnchorState, Team, Terrain, modes::arena::BargeStatus};

use crate::{
    CameraRig, Game, MatchHud, menu::LiveMatch, present_camera, script::ScriptSeats,
    settings::ClientSettings, team_hud::TeamSignals, ui_style as style,
};

const WIDTH: u32 = 240;
const HEIGHT: u32 = 218;
const INSET: f32 = 8.0;
const PLAYER_RADIUS: i32 = 4;
const GLOW_RADIUS: i32 = 10;
const CONE_LENGTH: f32 = 20.0;

type Ink = [u8; 4];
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
        app.add_systems(Startup, spawn)
            .add_systems(Update, fade)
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
    courses: [MapCourse; 2],
}

struct MapCourse {
    pixels: Vec<u8>,
    projection: MapProjection,
}

#[derive(Component)]
struct CampaignLegend;

#[derive(Component)]
struct PingHint;

#[derive(Component)]
struct BridgeReadout;

#[derive(Component)]
struct MapOpacity;

#[derive(Component)]
struct MapPanel;

fn course(map: &Terrain) -> MapCourse {
    let projection = MapProjection::for_terrain(map);
    let mut pixels = [19, 26, 33, 255].repeat((WIDTH * HEIGHT) as usize);
    if let Some(arena) = map.arena_site() {
        let center = projection.point([0.0; 3]);
        let rim = projection.point([arena.floor_radius, 0.0, 0.0]).x - center.x;
        dot(&mut pixels, center, rim, [104, 150, 159, 255]);
        dot(&mut pixels, center, rim - 2, [48, 75, 88, 255]);
        dot(&mut pixels, center, rim * 3 / 4, [53, 84, 93, 255]);
    } else {
        for connection in &map.connections {
            for edge in connection.windows(2) {
                line(
                    &mut pixels,
                    projection.point(edge[0]),
                    projection.point(edge[1]),
                    1,
                    LINKS,
                );
            }
        }
        for (index, ink) in LANES.into_iter().enumerate() {
            let mut previous = None;
            for point in map.lane_route(index, Team::Tide) {
                let point = projection.point(point.to_array());
                if let Some(start) = previous {
                    line(&mut pixels, start, point, 2, muted(ink, 0.62));
                }
                previous = Some(point);
            }
        }
    }
    MapCourse { pixels, projection }
}

fn spawn(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let courses = [
        course(Terrain::gale_reach()),
        course(Terrain::the_bellring()),
    ];
    let mut image = Image::new(
        Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        courses[0].pixels.clone(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::nearest();
    let texture = images.add(image);
    commands
        .spawn((
            MatchHud,
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                right: Val::ZERO,
                bottom: Val::ZERO,
                width: Val::Px(248.0),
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
                    Text::new("Alt+Z Anchor · Alt+X Cross · Alt+V Fall back"),
                    style::text(11.0),
                    TextColor(style::MUTED),
                ));
            });
        });
    commands.insert_resource(MapImage { texture, courses });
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
    map_image: Res<MapImage>,
    mut images: ResMut<Assets<Image>>,
    mut last: Local<Option<(f32, bool)>>,
    mut label: Single<&mut Text, (With<BridgeReadout>, Without<PingHint>)>,
    mut legend: Single<&mut Node, With<CampaignLegend>>,
    signals: Res<TeamSignals>,
    time: Res<Time<Real>>,
    camera: Single<(&Transform, &Projection), With<CameraRig>>,
    seats: Option<Res<ScriptSeats>>,
    mut prior_cone: Local<Option<(Vec2, f32)>>,
    mut hint: Single<&mut Text, (With<PingHint>, Without<BridgeReadout>)>,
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
    hint.set_if_neq(Text::new(if arena.is_some() {
        "Alt+Z Contest · Alt+V Fall back"
    } else {
        "Alt+Z Contest · Alt+X Cross · Alt+V Fall back"
    }));
    let (transform, lens) = *camera;
    let cone = if game.0.hero.health > 0.0
        && seats
            .as_ref()
            .is_none_or(|seats| seats.viewed(&game.0).instance == game.0.hero.instance)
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
    let interval = if *prior_cone == cone { 0.085 } else { 0.05 };
    if last.is_some_and(|(previous, mode)| mode == arena.is_some() && now - previous < interval) {
        return;
    }
    *prior_cone = cone;
    *last = Some((now, arena.is_some()));
    let Some(mut image) = images.get_mut(&map_image.texture) else {
        return;
    };
    let Some(pixels) = image.data.as_mut() else {
        return;
    };
    let course = &map_image.courses[usize::from(arena.is_some())];
    let projection = &course.projection;
    pixels.copy_from_slice(&course.pixels);
    if let Some(tops) = map.cover_heights() {
        for (cover, top) in map.cover().iter().zip(tops) {
            if top > 0.20 {
                dot(
                    pixels,
                    projection.point(cover.center),
                    2,
                    [93, 113, 122, 255],
                );
            }
        }
    }
    let landings = arena.is_none().then(|| {
        map.shortcut_endpoints()
            .map(|point| projection.point(point.to_array()))
    });
    if let Some([a, b]) = landings {
        if game.0.shortcut_active() {
            line(pixels, a, b, 1, [92, 226, 232, 255]);
        }
        let landing = match game.0.anchor {
            AnchorState::Capturing { .. } | AnchorState::Scheduled { .. } => [255, 188, 212, 255],
            AnchorState::Open { .. } => [172, 239, 222, 255],
            _ => [129, 100, 145, 255],
        };
        for endpoint in [a, b] {
            dot(pixels, endpoint, 4, landing);
            dot(pixels, endpoint, 2, [24, 21, 40, 255]);
        }
    }
    for team in [Team::Tide, Team::Gale] {
        let site = arena.map_or_else(|| map.core_position(team), |site| site.gate(team));
        dot(
            pixels,
            projection.point(site.to_array()),
            5,
            muted(team_ink(team), 0.38),
        );
    }
    for tower in game.0.towers().iter().filter(|tower| tower.health > 0.0) {
        dot(
            pixels,
            projection.point(tower.position.to_array()),
            2,
            muted(team_ink(tower.team), 0.65),
        );
    }
    for unit in game.0.minions() {
        dot(
            pixels,
            projection.point(unit.position.to_array()),
            1,
            muted(team_ink(unit.team), 0.70),
        );
    }
    let anchor =
        projection.point(arena.map_or_else(|| map.anchor().position, |site| site.tow_point));
    match game.0.arena_barge() {
        Some(BargeStatus::Available { .. }) => ring(pixels, anchor, [246, 177, 82, 255]),
        Some(BargeStatus::UnderTow { position, team, .. }) => {
            let site = projection.point(position);
            dot(pixels, site, 5, [255, 235, 212, 255]);
            dot(pixels, site, 3, team_ink(team));
        }
        _ if arena.is_none() => dot(
            pixels,
            anchor,
            3,
            if game.0.anchor.is_open() {
                [109, 233, 217, 255]
            } else {
                [246, 177, 82, 255]
            },
        ),
        _ => {}
    }
    for hero in game
        .0
        .heroes()
        .filter(|hero| hero.instance != game.0.hero.instance && hero.health > 0.0)
    {
        let marker = projection.hero(hero.position, 4);
        dot(pixels, marker, 4, [12, 19, 26, 255]);
        dot(pixels, marker, 3, team_ink(hero.team));
    }
    if game.0.hero.health > 0.0 {
        let at = projection.hero(game.0.hero.position, PLAYER_RADIUS);
        if let Some((heading, slope)) = cone {
            view_cone(pixels, at, heading, slope);
        }
        for y in -GLOW_RADIUS..=GLOW_RADIUS {
            for x in -GLOW_RADIUS..=GLOW_RADIUS {
                let offset = IVec2::new(x, y);
                let distance = offset.as_vec2().length();
                let fade = 1.0 - distance / GLOW_RADIUS as f32;
                blend(pixels, at + offset, PLAYER, fade.max(0.0).powi(2) * 0.85);
            }
        }
        dot(pixels, at, PLAYER_RADIUS + 1, [12, 19, 26, 255]);
        dot(pixels, at, PLAYER_RADIUS, PLAYER);
    }
    if let Some((_, kind)) = signals.visible(time.elapsed_secs_f64()) {
        let retreat = arena.map(|site| projection.point(site.gate(game.0.hero.team).to_array()));
        let crossings = landings.as_slice().as_flattened();
        let (points, color): (&[IVec2], Ink) = match kind {
            PingKind::Contest => (std::slice::from_ref(&anchor), [255, 188, 212, 255]),
            PingKind::Cross => (crossings, [172, 239, 222, 255]),
            PingKind::Retreat => (
                retreat.as_ref().map_or(crossings, std::slice::from_ref),
                [255, 198, 166, 255],
            ),
        };
        for &point in points {
            ring(pixels, point, color);
        }
    }
}

fn view_cone(pixels: &mut [u8], center: IVec2, heading: Vec2, slope: f32) {
    let side = heading.perp();
    let left = CONE_LENGTH * (heading - side * slope);
    let right = CONE_LENGTH * (heading + side * slope);
    let min = left
        .min(right)
        .min(Vec2::ZERO)
        .floor()
        .as_ivec2()
        .max(-center);
    let max = left
        .max(right)
        .max(Vec2::ZERO)
        .ceil()
        .as_ivec2()
        .min(IVec2::new(WIDTH as i32 - 1, HEIGHT as i32 - 1) - center);
    for y in min.y..=max.y {
        for x in min.x..=max.x {
            let offset = IVec2::new(x, y);
            let distance = offset.as_vec2().dot(heading);
            if !(0.0..CONE_LENGTH).contains(&distance) {
                continue;
            }
            let across = offset.as_vec2().dot(side).abs();
            let coverage = (distance * slope - across + 0.5).clamp(0.0, 1.0);
            let fade = 1.0 - distance / CONE_LENGTH;
            blend(pixels, center + offset, PLAYER, coverage * fade * 0.85);
        }
    }
}

fn blend(pixels: &mut [u8], point: IVec2, color: Ink, opacity: f32) {
    if opacity > 0.0
        && point.cmpge(IVec2::ZERO).all()
        && point.cmplt(IVec2::new(WIDTH as i32, HEIGHT as i32)).all()
    {
        let offset = (point.y as usize * WIDTH as usize + point.x as usize) * 4;
        for (channel, color) in pixels[offset..offset + 3].iter_mut().zip(color) {
            *channel = (*channel as f32).lerp(color as f32, opacity).round() as u8;
        }
    }
}

fn ring(pixels: &mut [u8], center: IVec2, color: Ink) {
    for x in -8..=8 {
        for y in -8..=8 {
            if (39..=64).contains(&(x * x + y * y)) {
                dot(pixels, center + IVec2::new(x, y), 0, color);
            }
        }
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
        let frame = Vec2::new((WIDTH - 1) as f32, (HEIGHT - 1) as f32);
        Self {
            center: (min + max) * 0.5,
            scale: ((frame - 2.0 * INSET) / (max - min)).min_element(),
        }
    }

    fn point(&self, [x, _, z]: [f32; 3]) -> IVec2 {
        let frame = Vec2::new((WIDTH - 1) as f32, (HEIGHT - 1) as f32);
        ((Vec2::new(x, z) - self.center) * self.scale + frame * 0.5)
            .round()
            .as_ivec2()
    }

    fn hero(&self, position: Vec3, radius: i32) -> IVec2 {
        let margin = IVec2::splat(radius + 1);
        self.point(position.to_array()).clamp(
            margin,
            IVec2::new(WIDTH as i32 - 1, HEIGHT as i32 - 1) - margin,
        )
    }
}

fn line(pixels: &mut [u8], start: IVec2, end: IVec2, radius: i32, color: Ink) {
    let delta = end - start;
    let steps = delta.x.abs().max(delta.y.abs()).max(1);
    for step in 0..=steps {
        dot(pixels, start + delta * step / steps, radius, color);
    }
}

fn dot(pixels: &mut [u8], point: IVec2, radius: i32, color: Ink) {
    for y in (point.y - radius).max(0)..=(point.y + radius).min(HEIGHT as i32 - 1) {
        for x in (point.x - radius).max(0)..=(point.x + radius).min(WIDTH as i32 - 1) {
            if point.distance_squared(IVec2::new(x, y)) <= radius * radius {
                let offset = (y as usize * WIDTH as usize + x as usize) * 4;
                pixels[offset..offset + 4].copy_from_slice(&color);
            }
        }
    }
}
