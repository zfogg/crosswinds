use glam::{Mat3, Quat, Vec2, Vec3};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct DeckSpec {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub width: f32,
    pub thickness: f32,
}

#[derive(Debug)]
pub struct Deck {
    pub center: Vec3,
    pub rotation: Quat,
    pub size: Vec3,
    top: Vec3,
    normal: Vec3,
    extent_x: f32,
    extent_z: f32,
}

impl Deck {
    pub(crate) fn from_spec(spec: &DeckSpec) -> Self {
        let start = Vec3::from_array(spec.start);
        let end = Vec3::from_array(spec.end);
        let length = start.distance(end);
        assert!(length > 0.0 && spec.width > 0.0 && spec.thickness > 0.0);
        let forward = (end - start) / length;
        let right = Vec3::Y.cross(forward).normalize();
        let normal = forward.cross(right);
        assert!(
            normal.y >= 0.8,
            "walkable ramps must be shallow enough to climb"
        );
        let rotation = Quat::from_mat3(&Mat3::from_cols(right, normal, forward));
        let top = start.lerp(end, 0.5);
        let size = Vec3::new(spec.width, spec.thickness, length);
        Self {
            center: top - normal * spec.thickness * 0.5,
            rotation,
            size,
            top,
            normal,
            extent_x: (right.x.abs() * size.x + forward.x.abs() * size.z) * 0.5 + 0.0001,
            extent_z: (right.z.abs() * size.x + forward.z.abs() * size.z) * 0.5 + 0.0001,
        }
    }

    pub(crate) fn height_at(&self, point: Vec3) -> Option<f32> {
        let delta = point - self.top;
        if delta.x.abs() > self.extent_x || delta.z.abs() > self.extent_z {
            return None;
        }
        let height =
            self.top.y - (delta.x * self.normal.x + delta.z * self.normal.z) / self.normal.y;
        let local = self.rotation.conjugate() * (point.with_y(height) - self.top);
        (local.x.abs() <= self.size.x * 0.5 + 0.0001 && local.z.abs() <= self.size.z * 0.5 + 0.0001)
            .then_some(height)
    }

    pub(crate) fn horizontal_bounds(&self) -> [Vec2; 2] {
        let center = Vec2::new(self.top.x, self.top.z);
        let extent = Vec2::new(self.extent_x, self.extent_z);
        [center - extent, center + extent]
    }
}
