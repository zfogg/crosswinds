//! Reusable inverted-hull cartoon outlines for selected world models.
use bevy::{
    ecs::system::EntityCommands, light::NotShadowCaster, prelude::*, render::render_resource::Face,
};

#[derive(Component)]
pub(crate) struct CelShadeRoot;
#[derive(Component)]
pub(crate) struct CelShadeInk(pub Handle<StandardMaterial>);
#[derive(Component)]
pub(crate) struct NoCelShade;
#[derive(Component)]
pub(crate) struct Outline;

pub(crate) trait CelShade {
    fn cel_shade(&mut self) -> &mut Self;
}

impl CelShade for EntityCommands<'_> {
    fn cel_shade(&mut self) -> &mut Self {
        self.insert(CelShadeRoot)
    }
}

#[derive(Resource)]
struct Ink(Handle<StandardMaterial>);

pub(crate) struct CelShading;
impl Plugin for CelShading {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, make_ink)
            .add_systems(Update, outline_new_meshes);
    }
}

fn make_ink(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    commands.insert_resource(Ink(materials.add(StandardMaterial {
        base_color: Color::srgb(0.012, 0.014, 0.022),
        unlit: true,
        cull_mode: Some(Face::Front),
        ..default()
    })));
}

fn outline_new_meshes(
    mut commands: Commands,
    ink: Res<Ink>,
    meshes: Query<
        (Entity, &Mesh3d, Option<&ChildOf>),
        (Added<Mesh3d>, Without<Outline>, Without<NoCelShade>),
    >,
    parents: Query<&ChildOf>,
    roots: Query<Option<&CelShadeInk>, With<CelShadeRoot>>,
    names: Query<&Name>,
) {
    for (entity, mesh, parent) in &meshes {
        let mut current = Some(entity);
        let mut marked = false;
        let mut outline_material = &ink.0;
        while let Some(id) = current {
            if let Ok(custom) = roots.get(id) {
                if let Some(custom) = custom {
                    outline_material = &custom.0;
                }
                marked = true;
                break;
            }
            if names
                .get(id)
                .is_ok_and(|name| name.as_str().to_ascii_lowercase().contains("wall"))
            {
                marked = true;
                break;
            }
            current = if id == entity {
                parent.map(ChildOf::parent)
            } else {
                parents.get(id).ok().map(ChildOf::parent)
            };
        }
        if marked {
            commands.spawn((
                ChildOf(entity),
                Outline,
                Mesh3d(mesh.0.clone()),
                MeshMaterial3d(outline_material.clone()),
                Transform::from_scale(Vec3::splat(1.07)),
                NotShadowCaster,
            ));
        }
    }
}
