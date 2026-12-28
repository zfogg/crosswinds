use crate::*;

#[derive(Resource, Clone, Copy)]
pub(crate) struct WorldMapParents {
    pub(crate) campaign: Entity,
    pub(crate) arena: Entity,
}

impl WorldMapParents {
    pub(crate) fn pairs(self) -> [(&'static Terrain, Entity, scenery::MapLayer); 2] {
        [
            (
                Terrain::gale_reach(),
                self.campaign,
                scenery::MapLayer::Campaign,
            ),
            (
                Terrain::the_bellring(),
                self.arena,
                scenery::MapLayer::Arena,
            ),
        ]
    }
}

/// Lightweight frame-0 setup so the animated 3D loading scene renders immediately
/// without blocking on heavy skybox mipping, foliage, or procedural coastline meshes.
pub(crate) fn setup(mut commands: Commands) {
    commands.spawn((
        CameraRig,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            far: 2_800.0,
            ..default()
        }),
        view_transition::ViewFrame::default(),
        Bloom {
            intensity: 0.11,
            ..Bloom::NATURAL
        },
        DistanceFog {
            color: loading_scene::LOADING_FOG_COLOR,
            falloff: FogFalloff::ExponentialSquared {
                density: loading_scene::LOADING_FOG_DENSITY,
            },
            ..default()
        },
        loading_scene::orbital_camera_transform(loading_scene::LOADING_STAGE_ORIGIN, 0.0),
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
    let campaign = scenery::map_props(&mut commands, scenery::MapLayer::Campaign);
    let arena = scenery::map_props(&mut commands, scenery::MapLayer::Arena);
    commands.insert_resource(WorldMapParents { campaign, arena });
}

/// Deferred world prop setup (towers, cores, rising arena cover), invoked during
/// incremental loading warmup after frame 1 has already painted.
pub(crate) fn build_props_stage(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    textures: &art_textures::PropTextures,
    parents: WorldMapParents,
) {
    let map_props = parents.pairs();
    spawn_towers(commands, meshes, materials, textures, map_props);
    scenery::build_cores(commands, meshes, materials, textures, map_props);
    scenery::spawn_arena_cover_meshes(commands, meshes, materials, textures);
}

/// Decoded storm skybox prepared during warmup and attached on `OnExit(Screen::Loading)`
/// so the loading diorama keeps a consistent twilight backdrop without a mid-load pop.
#[derive(Resource, Default)]
pub(crate) struct PendingStormSky(pub(crate) Option<bevy::light::Skybox>);

/// Deferred storm skybox decode & mipmap generation, invoked during incremental warmup.
pub(crate) fn prepare_storm_sky(commands: &mut Commands, images: &mut Assets<Image>) {
    commands.insert_resource(PendingStormSky(Some(scenery::storm_sky(images))));
}

/// Attaches the pre-decoded storm skybox to `CameraRig` when leaving `Screen::Loading`.
pub(crate) fn attach_prepared_storm_sky(
    mut commands: Commands,
    pending: Option<ResMut<PendingStormSky>>,
    cameras: Query<Entity, With<CameraRig>>,
) {
    let Some(mut pending) = pending else {
        return;
    };
    let Some(skybox) = pending.0.take() else {
        return;
    };
    if let Ok(camera) = cameras.single() {
        commands.entity(camera).insert(skybox);
    }
}

/// Deferred campaign foliage and coastal rocks setup, invoked during incremental warmup.
pub(crate) fn build_foliage_and_coast_stage(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    parents: WorldMapParents,
) {
    let terrain = Terrain::gale_reach();
    core_foliage::build(
        commands,
        meshes,
        materials,
        images,
        terrain,
        parents.campaign,
    );
    scenery::build_coast(commands, meshes, materials, terrain, parents.campaign);
}
