use bevy::prelude::*;

use super::{FRAME, Ink};

pub(super) struct Raster<'a> {
    pixels: &'a mut [u8],
    size: UVec2,
    scale: Vec2,
}

impl<'a> Raster<'a> {
    pub(super) fn new(pixels: &'a mut [u8], size: UVec2) -> Self {
        let scale = (size.as_vec2() - 1.0) / FRAME;
        Self {
            pixels,
            size,
            scale,
        }
    }

    pub(super) fn clear(&mut self, color: Ink) {
        for pixel in self.pixels.as_chunks_mut::<4>().0 {
            *pixel = color;
        }
    }

    pub(super) fn line(&mut self, start: Vec2, end: Vec2, radius: f32, color: Ink) {
        let start = start * self.scale;
        let end = end * self.scale;
        let radius = radius * self.scale.min_element();
        let padding = Vec2::splat(radius + 0.5);
        let segment = end - start;
        let length = segment.length_squared().max(f32::EPSILON);
        self.shade(
            start.min(end) - padding,
            start.max(end) + padding,
            color,
            |point| {
                let offset = point - start;
                let nearest = segment * (offset.dot(segment) / length).clamp(0.0, 1.0);
                radius + 0.5 - (offset - nearest).length()
            },
        );
    }

    pub(super) fn dot(&mut self, center: Vec2, radius: f32, color: Ink) {
        self.line(center, center, radius, color);
    }

    pub(super) fn ring(&mut self, center: Vec2, color: Ink) {
        self.circle_outline(center, 7.0, 0.85, color);
    }

    pub(super) fn circle_outline(
        &mut self,
        center: Vec2,
        radius: f32,
        half_width: f32,
        color: Ink,
    ) {
        let center = center * self.scale;
        let density = self.scale.min_element();
        let radius = radius * density;
        let half_width = half_width * density;
        let extent = Vec2::splat(radius + half_width + 0.5);
        self.shade(center - extent, center + extent, color, |point| {
            half_width + 0.5 - ((point - center).length() - radius).abs()
        });
    }

    /// Shade every pixel outside the given `(center_frame_px, radius_frame_px)` vision circles
    /// to render real-time Fog of War on the minimap.
    pub(super) fn fog_of_war(&mut self, emitters: &[(Vec2, f32)], shade: f32) {
        let shade = shade.clamp(0.0, 1.0);
        if shade <= 0.0 {
            return;
        }
        let density = self.scale.min_element();
        let scaled: Vec<(f32, f32, f32, f32)> = emitters
            .iter()
            .filter_map(|&(center, radius)| {
                let c = center * self.scale;
                let r = (radius * density).max(0.0);
                (r > 0.0 && c.is_finite()).then_some((c.x, c.y, r, r * r))
            })
            .collect();
        let keep = 1.0 - shade;
        let w = self.size.x as usize;
        let h = self.size.y as usize;
        for y in 0..h {
            let fy = y as f32;
            let row_offset = y * w * 4;
            for x in 0..w {
                let fx = x as f32;
                let lit = scaled.iter().any(|&(cx, cy, r, r_sq)| {
                    let dx = fx - cx;
                    if dx.abs() > r {
                        return false;
                    }
                    let dy = fy - cy;
                    if dy.abs() > r {
                        return false;
                    }
                    dx * dx + dy * dy <= r_sq
                });
                if !lit {
                    let offset = row_offset + x * 4;
                    let pixel = &mut self.pixels[offset..offset + 4];
                    pixel[0] = (pixel[0] as f32 * keep).round() as u8;
                    pixel[1] = (pixel[1] as f32 * keep).round() as u8;
                    pixel[2] = (pixel[2] as f32 * keep).round() as u8;
                }
            }
        }
    }

    pub(super) fn glow(&mut self, center: Vec2, radius: f32, color: Ink) {
        let center = center * self.scale;
        let radius = radius * self.scale.min_element();
        let extent = Vec2::splat(radius);
        self.shade(center - extent, center + extent, color, |point| {
            let fade = 1.0 - (point - center).length() / radius;
            fade.max(0.0).powi(2) * 0.85
        });
    }

    pub(super) fn cone(
        &mut self,
        center: Vec2,
        heading: Vec2,
        slope: f32,
        length: f32,
        color: Ink,
    ) {
        let center = center * self.scale;
        let length = length * self.scale.min_element();
        let side = heading.perp();
        let left = length * (heading - side * slope);
        let right = length * (heading + side * slope);
        self.shade(
            center + left.min(right).min(Vec2::ZERO) - 1.0,
            center + left.max(right).max(Vec2::ZERO) + 1.0,
            color,
            |point| {
                let offset = point - center;
                let distance = offset.dot(heading);
                if !(0.0..length).contains(&distance) {
                    return 0.0;
                }
                let across = offset.dot(side).abs();
                let coverage = (distance * slope - across + 0.5).clamp(0.0, 1.0);
                coverage * (1.0 - distance / length) * 0.85
            },
        );
    }

    fn shade(&mut self, min: Vec2, max: Vec2, color: Ink, coverage: impl Fn(Vec2) -> f32) {
        let min = min.floor().as_ivec2().max(IVec2::ZERO);
        let max = max.ceil().as_ivec2().min(self.size.as_ivec2() - 1);
        for y in min.y..=max.y {
            for x in min.x..=max.x {
                let opacity = coverage(Vec2::new(x as f32, y as f32));
                if opacity <= 0.0 {
                    continue;
                }
                let offset = (y as usize * self.size.x as usize + x as usize) * 4;
                let pixel = &mut self.pixels[offset..offset + 4];
                if opacity >= 1.0 {
                    pixel.copy_from_slice(&color);
                } else {
                    for (channel, color) in pixel[..3].iter_mut().zip(color) {
                        *channel = (*channel as f32).lerp(color as f32, opacity).round() as u8;
                    }
                }
            }
        }
    }
}

/// Each display pixel covers an area in the larger raster. Weight source pixels by coverage.
pub(super) fn downsample(source: &[u8], source_size: UVec2, output: &mut [u8], size: UVec2) {
    if source_size == size {
        output.copy_from_slice(source);
        return;
    }
    let span = source_size.as_vec2() / size.as_vec2();
    for y in 0..size.y {
        for x in 0..size.x {
            let start = Vec2::new(x as f32, y as f32) * span;
            let end = (start + span).min(source_size.as_vec2());
            let lo = start.floor().as_uvec2();
            let hi = end.ceil().as_uvec2();
            let mut sum = Vec3::ZERO;
            for sy in lo.y..hi.y {
                let height = end.y.min((sy + 1) as f32) - start.y.max(sy as f32);
                for sx in lo.x..hi.x {
                    let width = end.x.min((sx + 1) as f32) - start.x.max(sx as f32);
                    let offset = (sy * source_size.x + sx) as usize * 4;
                    let [r, g, b, _]: [u8; 4] = source[offset..offset + 4].try_into().unwrap();
                    sum += Vec3::new(r as f32, g as f32, b as f32) * (width * height);
                }
            }
            let [r, g, b] = (sum / ((end.x - start.x) * (end.y - start.y)))
                .round()
                .to_array();
            let offset = (y * size.x + x) as usize * 4;
            output[offset..offset + 4].copy_from_slice(&[r as u8, g as u8, b as u8, 255]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_resolution_downsampling_weights_the_shared_source_pixel() {
        let source = [0, 0, 0, 255, 150, 150, 150, 255, 255, 255, 255, 255];
        let mut display = [0; 8];
        downsample(&source, UVec2::new(3, 1), &mut display, UVec2::new(2, 1));
        assert_eq!(display, [50, 50, 50, 255, 220, 220, 220, 255]);
    }

    #[test]
    fn diagonal_lines_have_partially_covered_edge_pixels_at_display_resolution() {
        let size = UVec2::new(248, 225);
        let mut pixels = vec![0; (size.x * size.y * 4) as usize];
        let mut canvas = Raster::new(&mut pixels, size);
        canvas.clear([0, 0, 0, 255]);
        canvas.line(Vec2::new(10.0, 10.0), Vec2::new(30.0, 24.0), 1.0, [255; 4]);
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| (1..255).contains(&pixel[0]))
        );
    }

    #[test]
    fn fog_of_war_darkens_unseen_pixels_and_keeps_vision_circles_lit() {
        let size = UVec2::new(248, 225);
        let mut pixels = vec![0; (size.x * size.y * 4) as usize];
        let mut canvas = Raster::new(&mut pixels, size);
        canvas.clear([100, 120, 140, 255]);
        canvas.fog_of_war(&[(Vec2::new(40.0, 40.0), 20.0)], 0.5);
        let lit_offset = (40 * size.x as usize + 40) * 4;
        let dark_offset = (180 * size.x as usize + 180) * 4;
        assert_eq!(&pixels[lit_offset..lit_offset + 4], &[100, 120, 140, 255]);
        assert_eq!(&pixels[dark_offset..dark_offset + 4], &[50, 60, 70, 255]);
    }
}
