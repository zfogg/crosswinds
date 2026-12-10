//! Directional-light visibility queries against rendered world meshes.
use bevy::{
    picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings, RayCastVisibility},
    prelude::*,
};

pub(crate) trait ShadowQuery {
    /// Returns whether a shadow-casting mesh intersects a bounded ray toward the light.
    fn is_shadowed(
        &mut self,
        point: Vec3,
        toward_light: Vec3,
        distance: f32,
        casts_shadow: &dyn Fn(Entity) -> bool,
    ) -> bool;
}

impl ShadowQuery for MeshRayCast<'_, '_> {
    fn is_shadowed(
        &mut self,
        point: Vec3,
        toward_light: Vec3,
        distance: f32,
        casts_shadow: &dyn Fn(Entity) -> bool,
    ) -> bool {
        let Ok(direction) = Dir3::new(toward_light) else {
            return false;
        };
        if !distance.is_finite() || distance <= 0.0 {
            return false;
        }
        let settings = MeshRayCastSettings {
            visibility: RayCastVisibility::Visible,
            filter: casts_shadow,
            ..default()
        };
        self.cast_ray(Ray3d::new(point, direction), &settings)
            .first()
            .is_some_and(|(_, hit)| hit.distance <= distance)
    }
}
