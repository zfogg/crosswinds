use bevy::prelude::*;
use crosswinds_sim::{AnchorState, MatchState, Team, modes::arena::BargeStatus};

use crate::{
    Game, art_textures::PropTextures, menu::Screen, settings::ClientSettings, sound::CombatSounds,
    ui_style as style,
};

pub(crate) struct ArenaHud;

impl Plugin for ArenaHud {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, (spawn_hud, spawn_barge))
            .add_systems(
                Update,
                (update_hud, update_barge, draw_tow_point, warn_bridge),
            );
    }
}

#[derive(Component)]
struct Ribbon;

#[derive(Component)]
enum Readout {
    Tide,
    Gale,
    Center,
    Bridge,
    Barge,
}

use crate::storm_bridge::arena_warning as bridge_warning;

fn bridge_text(game: &MatchState) -> String {
    match game.anchor {
        AnchorState::Open { remaining } => format!("North bridge open · {:.0}s", remaining.ceil()),
        AnchorState::Cooling { remaining } if bridge_warning(game) => {
            format!("North flank opens in {:.0}s", remaining.ceil())
        }
        AnchorState::Cooling { remaining } => {
            format!("Next north crossing · {:.0}s", remaining.ceil())
        }
        _ => "North bridge preparing".into(),
    }
}

fn spawn_hud(mut commands: Commands) {
    commands
        .spawn((
            Ribbon,
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(14.0),
                left: Val::ZERO,
                right: Val::ZERO,
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: Val::Px(344.0),
                    max_width: Val::Percent(90.0),
                    padding: UiRect::new(Val::Px(13.0), Val::Px(13.0), Val::Px(7.0), Val::Px(9.0)),
                    align_items: AlignItems::Center,
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(2.0),
                    border_radius: BorderRadius::all(Val::Px(12.0)),
                    ..default()
                },
                BackgroundColor(style::PANEL.with_alpha(0.92)),
                Pickable::IGNORE,
            ))
            .with_children(|ribbon| {
                ribbon
                    .spawn(Node {
                        width: Val::Percent(100.0),
                        align_items: AlignItems::Baseline,
                        justify_content: JustifyContent::SpaceBetween,
                        column_gap: Val::Px(6.0),
                        ..default()
                    })
                    .with_children(|counts| {
                        for (field, size, color) in [
                            (Readout::Tide, 23.0, style::MINT),
                            (Readout::Center, 13.0, style::CREAM),
                            (Readout::Gale, 23.0, style::PEACH),
                        ] {
                            counts.spawn((
                                field,
                                Text::default(),
                                style::heading(size),
                                TextColor(color),
                                Pickable::IGNORE,
                            ));
                        }
                    });
                ribbon.spawn((
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(1.0),
                        ..default()
                    },
                    BackgroundColor(style::RULE),
                ));
                ribbon.spawn((
                    Readout::Bridge,
                    Text::default(),
                    style::heading(14.0),
                    TextColor(style::MINT),
                    Node::default(),
                    Pickable::IGNORE,
                ));
                ribbon.spawn((
                    Readout::Barge,
                    Text::default(),
                    style::text(13.0),
                    TextColor(style::MUTED),
                    Node::default(),
                    Pickable::IGNORE,
                ));
            });
        });
}

fn update_hud(
    game: Res<Game>,
    screen: Res<State<Screen>>,
    mut ribbon: Single<&mut Visibility, With<Ribbon>>,
    mut labels: Query<(&Readout, &mut Text, &mut TextColor, &mut Node)>,
) {
    let Some(tickets) = game
        .0
        .arena_tickets()
        .filter(|_| *screen.get() == Screen::Playing)
    else {
        ribbon.set_if_neq(Visibility::Hidden);
        return;
    };
    ribbon.set_if_neq(Visibility::Inherited);
    for (field, mut text, mut ink, mut node) in &mut labels {
        let value = match field {
            Readout::Tide => format!("Tide {}", tickets.tide),
            Readout::Gale => format!("{} Gale", tickets.gale),
            Readout::Center if tickets.sudden_death => "Sudden death".into(),
            Readout::Center => "Tickets".into(),
            Readout::Bridge => {
                ink.set_if_neq(TextColor(if bridge_warning(&game.0) {
                    style::PEACH
                } else {
                    style::MINT
                }));
                bridge_text(&game.0)
            }
            Readout::Barge => {
                let barge = game.0.arena_barge();
                let display = if barge.is_some() {
                    Display::Flex
                } else {
                    Display::None
                };
                if node.display != display {
                    node.display = display;
                }
                barge.map_or_else(String::new, barge_text)
            }
        };
        text.set_if_neq(Text::new(value));
    }
}

fn barge_text(status: BargeStatus) -> String {
    match status {
        BargeStatus::Waiting { remaining } => {
            format!("Barge at center in {:.0}s", remaining.ceil())
        }
        BargeStatus::Available {
            contested: true, ..
        } => "Tow point contested".into(),
        BargeStatus::Available {
            claiming: Some(team),
            progress,
            ..
        } => {
            format!("{team:?} securing tow point · {:.0}%", progress * 100.0)
        }
        BargeStatus::Available { .. } => "Hold the center to tow the barge".into(),
        BargeStatus::UnderTow {
            team,
            contested,
            escorted,
            health,
            max_health,
            ..
        } => {
            let action = if contested {
                "contested"
            } else if escorted {
                "under tow"
            } else {
                "needs escort"
            };
            format!(
                "{team:?} barge {action} · {:.0}%",
                100.0 * health / max_health
            )
        }
    }
}

#[derive(Component)]
struct BargeModel;

#[derive(Component)]
struct BargeLens;

#[derive(Resource)]
struct BargeGlass([Handle<StandardMaterial>; 2]);

fn spawn_barge(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    textures: Res<PropTextures>,
) {
    let prism = meshes.add(Cuboid::new(0.58, 0.52, 0.71));
    let platform = meshes.add(Cuboid::new(1.6, 0.56, 2.8));
    let rail = meshes.add(Cuboid::new(0.14, 0.16, 2.65));
    let bronze = materials.add(StandardMaterial {
        base_color_texture: Some(textures.brass.clone()),
        metallic: 0.54,
        perceptual_roughness: 0.42,
        ..default()
    });
    let keel = materials.add(StandardMaterial {
        base_color_texture: Some(textures.stone.clone()),
        base_color: Color::srgb(0.43, 0.52, 0.65),
        perceptual_roughness: 0.62,
        ..default()
    });
    let glass = [[0.15, 0.79, 0.95], [0.99, 0.36, 0.18]].map(|[r, g, b]| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(r, g, b),
            emissive: LinearRgba::rgb(r, g, b) * 1.5,
            ..default()
        })
    });
    commands
        .spawn((
            Name::new("Anchor barge"),
            BargeModel,
            Transform::IDENTITY,
            Visibility::Hidden,
        ))
        .with_children(|parent| {
            parent.spawn((
                Mesh3d(platform),
                MeshMaterial3d(keel),
                Transform::from_xyz(0.0, -0.16, 0.0),
            ));
            for side in [-0.73, 0.73] {
                parent.spawn((
                    Mesh3d(rail.clone()),
                    MeshMaterial3d(bronze.clone()),
                    Transform::from_xyz(side, 0.17, 0.0),
                ));
            }
            parent.spawn((
                BargeLens,
                Mesh3d(prism),
                MeshMaterial3d(glass[0].clone()),
                Transform::from_xyz(0.0, 0.21, 0.0).with_rotation(Quat::from_rotation_y(0.75)),
            ));
        });
    commands.insert_resource(BargeGlass(glass));
}

fn update_barge(
    game: Res<Game>,
    screen: Res<State<Screen>>,
    mut model: Single<(&mut Transform, &mut Visibility), With<BargeModel>>,
    mut lens: Single<&mut MeshMaterial3d<StandardMaterial>, With<BargeLens>>,
    glass: Res<BargeGlass>,
) {
    let (transform, visible) = &mut *model;
    let Some(BargeStatus::UnderTow {
        team,
        position,
        facing,
        ..
    }) = game
        .0
        .arena_barge()
        .filter(|_| screen.get().match_is_live())
    else {
        visible.set_if_neq(Visibility::Hidden);
        return;
    };
    let position = Vec3::from_array(position);
    **transform =
        Transform::from_translation(position).looking_to(Vec3::from_array(facing), Vec3::Y);
    visible.set_if_neq(Visibility::Inherited);
    lens.set_if_neq(MeshMaterial3d(
        glass.0[usize::from(team == Team::Gale)].clone(),
    ));
}

fn draw_tow_point(game: Res<Game>, screen: Res<State<Screen>>, mut gizmos: Gizmos) {
    if !screen.get().match_is_live() {
        return;
    }
    let Some(BargeStatus::Available {
        claiming,
        progress,
        contested,
    }) = game.0.arena_barge()
    else {
        return;
    };
    let center = Vec3::from_array(game.0.terrain().anchor().position) + Vec3::Y * 0.1;
    let color = match (claiming, contested) {
        (_, true) => style::PINK,
        (Some(Team::Tide), _) => style::MINT,
        _ => style::PEACH,
    };
    let radius = game
        .0
        .terrain()
        .arena_site()
        .and_then(|site| site.barge)
        .map_or(4.5, |rules| rules.escort_radius);
    let frame = Isometry3d::new(center, Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2));
    gizmos.circle(frame, radius, color.with_alpha(0.68));
    let filled = (progress * 40.0).ceil() as usize;
    if filled > 0 {
        gizmos.linestrip(
            (0..=filled).map(|step| {
                let angle = step as f32 * std::f32::consts::TAU / 40.0;
                center + Vec3::new(angle.cos(), 0.0, angle.sin()) * (radius - 0.2)
            }),
            color,
        );
    }
    for (x, z) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
        let edge = center + Vec3::new(x, 0.0, z) * radius;
        gizmos.line(edge, edge + Vec3::Y * 0.9, color);
    }
}

fn warn_bridge(
    mut commands: Commands,
    game: Res<Game>,
    screen: Res<State<Screen>>,
    sounds: Res<CombatSounds>,
    settings: Res<ClientSettings>,
    mut warned: Local<bool>,
) {
    let warning = screen.get().match_is_live() && bridge_warning(&game.0);
    if warning && !*warned {
        sounds.play_bridge_warning(&mut commands, settings.master_volume());
    }
    *warned = warning;
}
