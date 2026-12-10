use crate::*;

pub(crate) fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    textures: Res<art_textures::PropTextures>,
) {
    let terrain = Terrain::gale_reach();
    commands.spawn((
        CameraRig,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            far: 2_800.0,
            ..default()
        }),
        view_transition::ViewFrame::default(),
        scenery::storm_sky(&mut images),
        Bloom {
            intensity: 0.11,
            ..Bloom::NATURAL
        },
        DistanceFog {
            color: HORIZON,
            falloff: FogFalloff::ExponentialSquared {
                density: COAST_HAZE_DENSITY,
            },
            ..default()
        },
        coast_camera(terrain),
    ));
    commands.spawn((
        DirectionalLight {
            color: Color::srgb(1.0, 0.82, 0.66),
            illuminance: 13_500.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-6.0, 12.0, 8.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    let campaign_props = scenery::map_props(&mut commands, scenery::MapLayer::Campaign);
    let arena_props = scenery::map_props(&mut commands, scenery::MapLayer::Arena);
    let map_props = [
        (terrain, campaign_props, scenery::MapLayer::Campaign),
        (
            Terrain::the_bellring(),
            arena_props,
            scenery::MapLayer::Arena,
        ),
    ];
    spawn_towers(
        &mut commands,
        &mut meshes,
        &mut materials,
        &textures,
        map_props,
    );
    scenery::build_cores(
        &mut commands,
        &mut meshes,
        &mut materials,
        &textures,
        map_props,
    );
    core_foliage::build(
        &mut commands,
        &mut meshes,
        &mut materials,
        &mut images,
        terrain,
        campaign_props,
    );
    scenery::build_coast(
        &mut commands,
        &mut meshes,
        &mut materials,
        terrain,
        campaign_props,
    );
    shoreline::build(&mut commands, &mut meshes, &mut materials, map_props);
}
