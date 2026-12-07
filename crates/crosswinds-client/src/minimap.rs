use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    text::FontSize,
};
use crosswinds_protocol::PingKind;
use crosswinds_sim::{AnchorState, Team, Terrain, modes::arena::BargeStatus};

use crate::{Game, MatchHud, menu::LiveMatch, team_hud::TeamSignals, ui_style as style};

const WIDTH: u32 = 220;
const HEIGHT: u32 = 170;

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
            .add_systems(Update, refresh.run_if(in_state(LiveMatch)));
    }
}

#[derive(Resource)]
struct MapImage {
    texture: Handle<Image>,
    courses: [Vec<u8>; 2],
}

#[derive(Component)]
struct BridgeReadout;

#[derive(Component)]
struct CampaignLegend;

#[derive(Component)]
struct PingHint;

fn course(map: &Terrain) -> Vec<u8> {
    let mut pixels = [13, 28, 39, 237].repeat((WIDTH * HEIGHT) as usize);
    if let Some(arena) = map.arena_site() {
        let center = project(map, [0.0; 3]);
        let rim = project(map, [arena.floor_radius, 0.0, 0.0]).x - center.x;
        dot(&mut pixels, center, rim, [104, 150, 159, 255]);
        dot(&mut pixels, center, rim - 2, [48, 75, 88, 255]);
        dot(&mut pixels, center, rim * 3 / 4, [53, 84, 93, 255]);
        for cover in map.cover() {
            let mark = project(map, cover.center);
            dot(&mut pixels, mark, 2, [93, 113, 122, 255]);
        }
        return pixels;
    }
    for connection in &map.connections {
        for edge in connection.windows(2) {
            line(
                &mut pixels,
                project(map, edge[0]),
                project(map, edge[1]),
                1,
                LINKS,
            );
        }
    }
    for (index, ink) in LANES.into_iter().take(map.lanes.len()).enumerate() {
        let mut previous = None;
        for point in map.lane_route(index, Team::Tide) {
            let point = project(map, point.to_array());
            if let Some(start) = previous {
                line(&mut pixels, start, point, 2, ink);
            }
            previous = Some(point);
        }
    }
    pixels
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
        courses[0].clone(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::nearest();
    let texture = images.add(image);
    commands
        .spawn((
            MatchHud,
            Visibility::Hidden,
            BackgroundColor(style::PANEL),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(16.0),
                bottom: Val::Px(12.0),
                width: Val::Px(214.0),
                max_width: Val::Percent(30.0),
                padding: UiRect::all(Val::Px(5.0)),
                border_radius: BorderRadius::all(Val::Px(9.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                ..default()
            },
        ))
        .with_children(|hud| {
            hud.spawn((
                BridgeReadout,
                Text::default(),
                style::heading(13.0),
                TextColor(style::PINK),
            ));
            hud.spawn((
                ImageNode::new(texture.clone()),
                Node {
                    width: Val::Percent(100.0),
                    aspect_ratio: Some(WIDTH as f32 / HEIGHT as f32),
                    ..default()
                },
            ));
            hud.spawn((
                CampaignLegend,
                Node {
                    justify_content: JustifyContent::SpaceEvenly,
                    ..default()
                },
            ))
            .with_children(|legend| {
                for (name, [r, g, b, _]) in ["High", "Storm", "Docks"].into_iter().zip(LANES) {
                    legend.spawn((
                        Text::new(name),
                        TextFont {
                            font_size: FontSize::Px(12.0),
                            ..default()
                        },
                        TextColor(Color::srgb_u8(r, g, b)),
                    ));
                }
            });
            hud.spawn((
                PingHint,
                Text::new("Alt+Z Contest · Alt+X Cross · Alt+V Fall back"),
                style::text(11.0),
                TextColor(style::MUTED),
            ));
        });
    commands.insert_resource(MapImage { texture, courses });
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
    let now = time.elapsed_secs();
    if last.is_some_and(|(previous, mode)| mode == arena.is_some() && now - previous < 0.085) {
        return;
    }
    *last = Some((now, arena.is_some()));
    let Some(mut image) = images.get_mut(&map_image.texture) else {
        return;
    };
    let Some(pixels) = image.data.as_mut() else {
        return;
    };
    pixels.copy_from_slice(&map_image.courses[usize::from(arena.is_some())]);
    let landings = arena.is_none().then(|| {
        map.shortcut_endpoints()
            .map(|point| project(map, point.to_array()))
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
        dot(pixels, project(map, site.to_array()), 5, team_ink(team));
    }
    for tower in game.0.towers().iter().filter(|tower| tower.health > 0.0) {
        dot(
            pixels,
            project(map, tower.position.to_array()),
            2,
            team_ink(tower.team),
        );
    }
    for unit in game.0.minions() {
        dot(
            pixels,
            project(map, unit.position.to_array()),
            1,
            team_ink(unit.team),
        );
    }
    let anchor = project(
        map,
        arena.map_or_else(|| map.anchor().position, |site| site.tow_point),
    );
    match game.0.arena_barge() {
        Some(BargeStatus::Available { .. }) => ring(pixels, anchor, [246, 177, 82, 255]),
        Some(BargeStatus::UnderTow { position, team, .. }) => {
            let site = project(map, position);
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
        let marker = project(map, hero.position.to_array());
        dot(pixels, marker, 3, [255, 235, 212, 255]);
        dot(pixels, marker, 2, team_ink(hero.team));
    }
    if game.0.hero.health > 0.0 {
        let hero = game.0.hero.position;
        let at = project(map, hero.to_array());
        let direction = project(map, (hero + game.0.hero.facing * 4.0).to_array());
        line(pixels, at, direction, 1, PLAYER);
        dot(pixels, at, 4, [7, 19, 22, 255]);
        dot(pixels, at, 3, PLAYER);
    }
    if let Some((_, kind)) = signals.visible(time.elapsed_secs_f64()) {
        let retreat = arena.map(|site| project(map, site.gate(game.0.hero.team).to_array()));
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

fn project(map: &Terrain, [x, _, z]: [f32; 3]) -> IVec2 {
    let height = HEIGHT as f32 - 14.0;
    let width = if map.arena_site().is_some() {
        height
    } else {
        WIDTH as f32 - 14.0
    };
    let scale = Vec2::new(width, height);
    (Vec2::new(x / map.bounds[0], z / map.bounds[1]) * scale
        + Vec2::new(WIDTH as f32, HEIGHT as f32) * 0.5)
        .round()
        .as_ivec2()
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
