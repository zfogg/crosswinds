use std::{
    f32::consts::TAU,
    hash::{Hash, Hasher},
    time::SystemTime,
};

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::VisibilityRange,
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use crosswinds_sim::Terrain;
use gotel::{
    opentelemetry::{Context, trace::SpanKind},
    process::Span,
};

use crate::scenery::MapLayer;

const SEA_LEVEL: f32 = -5.1;
const HAZE_RANGE: std::ops::Range<f32> = 1_420.0..1_690.0;

struct IslandJob {
    map_index: usize,
    parent: Entity,
    detail_range: std::ops::Range<f32>,
    transform: Transform,
    island: Island,
}

struct MapTelemetry {
    map_name: &'static str,
    started: SystemTime,
    triangles: [u64; 2],
    cache_hits: i64,
    remaining: usize,
    finished: bool,
}

/// Builds procedural coastal islands incrementally across frames so startup
/// shader warmup and loading animations stay responsive.
pub(crate) struct CoastlineBuilder {
    stone: Handle<StandardMaterial>,
    jobs: Vec<IslandJob>,
    cursor: usize,
    telemetry: [MapTelemetry; 2],
}

impl CoastlineBuilder {
    pub(crate) fn new(
        materials: &mut Assets<StandardMaterial>,
        maps: [(&Terrain, Entity, MapLayer); 2],
    ) -> Self {
        let stone = materials.add(StandardMaterial {
            perceptual_roughness: 0.92,
            reflectance: 0.19,
            ..default()
        });
        let now = SystemTime::now();
        let mut jobs = Vec::with_capacity(40);
        let mut counts = [0_usize; 2];
        for (map_index, (map, parent, layer)) in maps.into_iter().enumerate() {
            let arena = layer == MapLayer::Arena;
            let detail_range = if arena { 140.0..218.0 } else { 290.0..395.0 };
            let radius = if arena {
                187.0
            } else {
                map.bounds[0].hypot(map.bounds[1]) * 0.64
            };
            // Broad islands sit farther back than the skerries so their silhouettes overlap.
            for (belt, count, offset) in [(0, 9, 0.04), (1, 11, 0.46)] {
                for index in 0..count {
                    let seed = index + belt * 19;
                    let angle =
                        TAU * (index as f32 + offset + 0.21 * random(seed, 1)) / count as f32;
                    let dist =
                        radius * (1.0 + 0.20 * random(seed, 2)) + belt as f32 * radius * 0.68;
                    let center = Vec3::new(dist * angle.cos(), SEA_LEVEL, dist * angle.sin());
                    let width = radius * (0.12 + 0.13 * random(seed, 3) + belt as f32 * 0.12);
                    let depth = width * (0.33 + 0.21 * random(seed, 4));
                    let height = (15.0 + 27.0 * random(seed, 5)) * if arena { 0.54 } else { 1.12 }
                        + belt as f32 * if arena { 11.0 } else { 18.0 };
                    let transform = Transform::from_translation(center).with_rotation(
                        Quat::from_rotation_y(-angle - TAU * 0.25 + random(seed, 6) * 0.36),
                    );
                    jobs.push(IslandJob {
                        map_index,
                        parent,
                        detail_range: detail_range.clone(),
                        transform,
                        island: Island {
                            width,
                            depth,
                            height,
                            seed,
                        },
                    });
                    counts[map_index] += 1;
                }
            }
        }
        let telemetry = [
            MapTelemetry {
                map_name: if maps[0].2 == MapLayer::Arena {
                    "the_bellring"
                } else {
                    "gale_reach"
                },
                started: now,
                triangles: [0; 2],
                cache_hits: 0,
                remaining: counts[0],
                finished: false,
            },
            MapTelemetry {
                map_name: if maps[1].2 == MapLayer::Arena {
                    "the_bellring"
                } else {
                    "gale_reach"
                },
                started: now,
                triangles: [0; 2],
                cache_hits: 0,
                remaining: counts[1],
                finished: false,
            },
        ];
        Self {
            stone,
            jobs,
            cursor: 0,
            telemetry,
        }
    }

    pub(crate) fn is_complete(&self) -> bool {
        self.cursor >= self.jobs.len()
    }

    pub(crate) fn progress(&self) -> f32 {
        if self.jobs.is_empty() {
            1.0
        } else {
            (self.cursor as f32 / self.jobs.len() as f32).clamp(0.0, 1.0)
        }
    }

    pub(crate) fn step(
        &mut self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        budget: usize,
    ) -> bool {
        let end = (self.cursor + budget.max(1)).min(self.jobs.len());
        for job in &self.jobs[self.cursor..end] {
            let stats = &mut self.telemetry[job.map_index];
            for (level, segments, rings, range) in [
                (
                    0,
                    96,
                    12,
                    VisibilityRange {
                        start_margin: 0.0..0.0,
                        end_margin: job.detail_range.clone(),
                        use_aabb: false,
                    },
                ),
                (
                    1,
                    32,
                    5,
                    VisibilityRange {
                        start_margin: job.detail_range.clone(),
                        end_margin: HAZE_RANGE,
                        use_aabb: false,
                    },
                ),
            ] {
                let (mesh, hit) = job.island.mesh(segments, rings);
                stats.cache_hits += i64::from(hit);
                stats.triangles[level] +=
                    mesh.indices().map_or(0, |indices| indices.len() as u64 / 3);
                commands.spawn((
                    Name::new(if level == 0 {
                        "Coastal island"
                    } else {
                        "Coastal island silhouette"
                    }),
                    ChildOf(job.parent),
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(self.stone.clone()),
                    job.transform,
                    range,
                    NotShadowCaster,
                ));
            }
            stats.remaining = stats.remaining.saturating_sub(1);
            if stats.remaining == 0 && !stats.finished {
                stats.finished = true;
                let span = Span::at(
                    "render.coastline",
                    SpanKind::Internal,
                    &Context::current(),
                    stats.started,
                );
                span.attribute("game.map", stats.map_name);
                span.attribute("cache.hits", stats.cache_hits);
                span.attribute("render.islands", 20_i64);
                span.attribute("render.detail_triangles", stats.triangles[0] as i64);
                span.attribute("render.silhouette_triangles", stats.triangles[1] as i64);
                span.finish("generated", None);
            }
        }
        self.cursor = end;
        self.is_complete()
    }
}

struct Island {
    width: f32,
    depth: f32,
    height: f32,
    seed: usize,
}

impl Island {
    fn mesh(&self, segments: usize, rings: usize) -> (Mesh, bool) {
        let vertices = segments * rings + 1;
        let key = self.cache_key(segments, rings);
        let path = dirs::data_local_dir().map(|base| {
            base.join("crosswinds/cache/coastline")
                .join(format!("{key:016x}.bin"))
        });
        if let Some((positions, colors)) = path
            .as_deref()
            .and_then(|path| read_vertices(path, vertices))
        {
            return (island_mesh(positions, colors, segments, rings), true);
        }
        let mut positions = Vec::with_capacity(vertices);
        let mut colors = Vec::with_capacity(positions.capacity());
        let phase = random(self.seed, 7) * TAU;
        let crown = Vec2::new(phase.cos() * 0.16, phase.sin() * 0.24);
        for ring in 0..rings {
            let progress = ring as f32 / rings as f32;
            let inland = ((progress - 0.06) / 0.94).max(0.0);
            let slope = 1.0 - (1.0 - inland).powf(2.7);
            for side in 0..segments {
                let angle = TAU * side as f32 / segments as f32;
                let (sin, cos) = angle.sin_cos();
                let strata = (TAU * 3.2 * inland + (angle * 3.0 + phase).sin() * 0.8).sin();
                let gullies = (angle * 11.0 + phase + inland * 1.7).cos();
                let surface = (angle * 19.0 - phase + inland * 12.0).sin() * gullies;
                let relief = (strata * 0.046 + gullies * 0.08) * slope;
                let edge = 1.0
                    + 0.17 * (angle * 3.0 + phase).sin()
                    + 0.10 * (angle * 7.0 - phase).sin()
                    + 0.06 * (angle * 13.0 + phase).cos()
                    + relief;
                let footprint = Vec2::new(cos, sin) * edge * (1.0 - progress);
                let xy = footprint + crown * progress;
                let shoulder = slope * ridge(xy, phase);
                let bedding = (strata * 0.053 + gullies * 0.05 + surface * 0.019)
                    * (1.0 - inland)
                    * slope.sqrt();
                let height = self.height * (shoulder + bedding) - 2.5;
                positions.push([xy.x * self.width, height, xy.y * self.depth]);
                colors.push(rock_color(height / self.height, strata, surface));
            }
        }
        let peak_height = self.height * ridge(crown, phase) - 2.5;
        positions.push([crown.x * self.width, peak_height, crown.y * self.depth]);
        colors.push(rock_color(peak_height / self.height, 0.0, 0.0));
        if let Some(path) = path {
            let saved_positions = positions.clone();
            let saved_colors = colors.clone();
            queue_vertices(path, saved_positions, saved_colors);
        }
        (island_mesh(positions, colors, segments, rings), false)
    }

    fn cache_key(&self, segments: usize, rings: usize) -> u64 {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        // Invalidate cached geometry whenever the generator changes.
        include_str!("shoreline.rs").hash(&mut hash);
        self.width.to_bits().hash(&mut hash);
        self.depth.to_bits().hash(&mut hash);
        self.height.to_bits().hash(&mut hash);
        self.seed.hash(&mut hash);
        segments.hash(&mut hash);
        rings.hash(&mut hash);
        hash.finish()
    }
}

fn read_vertices(path: &std::path::Path, count: usize) -> Option<(Vec<[f32; 3]>, Vec<[f32; 4]>)> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take((count * 28 + 33) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() != count * 28 + 32 {
        return None;
    }
    let (checksum, bytes) = bytes.split_at(32);
    if blake3::hash(bytes).as_bytes() != checksum {
        return None;
    }
    let mut positions = Vec::with_capacity(count);
    let mut colors = Vec::with_capacity(count);
    for vertex in bytes.as_chunks::<28>().0 {
        let mut values = [0.0_f32; 7];
        for (value, bytes) in values.iter_mut().zip(vertex.as_chunks::<4>().0) {
            *value = f32::from_le_bytes(*bytes);
            if !value.is_finite() {
                return None;
            }
        }
        positions.push([values[0], values[1], values[2]]);
        colors.push([values[3], values[4], values[5], values[6]]);
    }
    Some((positions, colors))
}

type CacheWrite = (std::path::PathBuf, Vec<[f32; 3]>, Vec<[f32; 4]>);

fn queue_vertices(path: std::path::PathBuf, positions: Vec<[f32; 3]>, colors: Vec<[f32; 4]>) {
    static WRITER: std::sync::OnceLock<std::sync::mpsc::Sender<CacheWrite>> =
        std::sync::OnceLock::new();
    let sender = WRITER.get_or_init(|| {
        let (sender, receiver) = std::sync::mpsc::channel::<CacheWrite>();
        std::thread::spawn(move || {
            for (path, positions, colors) in receiver {
                if write_vertices(&path, &positions, &colors).is_err() {
                    let span = Span::at(
                        "render.coastline.cache_save",
                        SpanKind::Internal,
                        &Context::current(),
                        SystemTime::now(),
                    );
                    span.finish("failure", None);
                }
            }
        });
        sender
    });
    let _ = sender.send((path, positions, colors));
}

fn write_vertices(
    path: &std::path::Path,
    positions: &[[f32; 3]],
    colors: &[[f32; 4]],
) -> std::io::Result<()> {
    let mut bytes = Vec::with_capacity(positions.len() * 28);
    for (position, color) in positions.iter().zip(colors) {
        for value in position.iter().chain(color) {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    crate::renderer::write_cache_bytes(path, &bytes)
}

fn island_mesh(
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    segments: usize,
    rings: usize,
) -> Mesh {
    let mut indices = Vec::with_capacity(segments * rings * 6);
    let peak = (positions.len() - 1) as u32;
    for ring in 0..rings {
        for side in 0..segments {
            let a = (ring * segments + side) as u32;
            let b = (ring * segments + (side + 1) % segments) as u32;
            if ring + 1 == rings {
                indices.extend([a, peak, b]);
            } else {
                let inner_a = a + segments as u32;
                let inner_b = b + segments as u32;
                indices.extend([a, inner_a, b, b, inner_a, inner_b]);
            }
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_indices(Indices::U32(indices))
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.compute_smooth_normals();
    mesh
}

fn ridge(point: Vec2, phase: f32) -> f32 {
    0.74 + 0.19 * (point.x * 6.0 + point.y * 2.7 + phase).cos().abs()
        + 0.07 * (point.x * 13.0 - point.y * 3.0 - phase).sin()
}

fn rock_color(height: f32, stratum: f32, surface: f32) -> [f32; 4] {
    let vegetation = ((height - 0.40 + surface * 0.085) * 2.5).clamp(0.0, 1.0);
    let damp = (1.0 - height * 12.0).clamp(0.0, 1.0);
    let stone = Vec3::new(0.29, 0.34, 0.39) * (0.83 + stratum * 0.17 + surface * 0.10);
    let moss = Vec3::new(0.31, 0.40, 0.25) * (0.95 + surface * 0.16);
    let tint = stone.lerp(moss, vegetation) * (1.0 - damp * 0.38);
    [tint.x, tint.y, tint.z, 1.0]
}

fn random(seed: usize, stream: usize) -> f32 {
    let bits = ((seed as u32 + 13) * 127 + stream as u32 * 103)
        .wrapping_mul(0x9e37_79b9)
        .rotate_left(13);
    (bits & 1023) as f32 / 1023.0
}

#[cfg(test)]
mod cache_tests {
    use super::*;

    #[test]
    fn vertices_round_trip_and_invalid_data_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vertices.bin");
        let positions = vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]];
        let colors = vec![[0.1, 0.2, 0.3, 1.0], [0.4, 0.5, 0.6, 1.0]];
        write_vertices(&path, &positions, &colors).unwrap();
        assert_eq!(read_vertices(&path, 2), Some((positions, colors)));
        assert!(read_vertices(&path, 3).is_none());
        std::fs::write(&path, [0_u8; 3]).unwrap();
        assert!(read_vertices(&path, 2).is_none());
    }
}
