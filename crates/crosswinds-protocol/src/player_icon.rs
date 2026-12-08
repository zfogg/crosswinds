//! Procedural fallback for player icons, shared by native and public profiles.

type Ink = [u8; 3];
const WIDTHS: [i32; 15] = [0, 2, 3, 4, 5, 6, 7, 8, 8, 7, 6, 5, 4, 3, 1];
const PALETTES: [(Ink, Ink, Ink); 6] = [
    ([18, 35, 55], [80, 202, 190], [233, 255, 213]),
    ([41, 23, 57], [223, 133, 213], [255, 227, 183]),
    ([24, 35, 70], [127, 167, 255], [214, 255, 239]),
    ([53, 28, 58], [250, 147, 119], [255, 232, 170]),
    ([24, 48, 56], [157, 219, 131], [252, 251, 191]),
    ([44, 29, 70], [174, 145, 255], [254, 208, 223]),
];

/// Paint a sprite crest on a 32-cell grid. A stable account tag sets the
/// palette, wings, markings and constellations. Integer geometry keeps the
/// same drawing across resolutions and machine architectures.
pub fn generated_rgba(player_tag: &str, width: u32, height: u32) -> Option<Vec<u8>> {
    if width == 0 || height == 0 {
        return None;
    }
    let length = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(length).ok()?;
    let hash = blake3::hash(player_tag.as_bytes());
    let seed = hash.as_bytes();
    let (night, wing, light) = PALETTES[usize::from(seed[0]) % PALETTES.len()];
    let side = i64::from(width.min(height));
    let offset_x = i64::from(width) - side;
    let offset_y = i64::from(height) - side;

    let pixel = |x: i32, y: i32| {
        let dx = (x * 2 - 31).abs();
        let dy = y * 2 - 31;
        let radius = dx * dx + dy * dy;
        let background = shade(night, ((31 - y) / 3) as i16);
        if radius > 930 {
            return night;
        }
        if radius > 815 {
            return shade(night, 22);
        }
        let stars = [(6, 5), (24, 7), (4, 19), (27, 22), (10, 27), (22, 25)];
        for (index, (star_x, star_y)) in stars.into_iter().enumerate() {
            let star_x = star_x + i32::from(seed[8 + index] % 3) - 1;
            let star_y = star_y + i32::from(seed[15 + index] % 3) - 1;
            let distance = (x - star_x).abs() + (y - star_y).abs();
            if distance == 0 {
                return light;
            }
            if distance == 1 && seed[index + 22] & 1 != 0 {
                return wing;
            }
        }
        let row = y - 9;
        let span = usize::try_from(row).ok().and_then(|row| WIDTHS.get(row));
        let half = dx / 2;
        let width = span.map_or(0, |&span| {
            span + if (3..=10).contains(&row) {
                i32::from(seed[1] % 3)
            } else {
                0
            }
        });
        if half < width {
            if half + 1 == width || row == 14 {
                return shade(wing, -42);
            }
            if (7..=8).contains(&row) && (2..=3).contains(&half) {
                return if half == 2 && row == 7 { light } else { night };
            }
            if (row == 4 && half <= 1) || (row == 9 && half >= 5) {
                return light;
            }
            let vein = if half > 3 && (row + half + i32::from(seed[2] % 4)) % 4 == 0 {
                23
            } else {
                15 - row * 3
            };
            return shade(wing, vein as i16);
        }
        let antenna = 8 - (half - i32::from(seed[3] % 3)).abs();
        if (2..=6).contains(&half) && (5..=9).contains(&y) && y == antenna + 2 {
            return if half == 6 { light } else { wing };
        }
        if y >= 25 && y <= 29 && dx + (y - 27).abs() * 2 <= 5 {
            return light;
        }
        background
    };

    let artwork: [Ink; 1024] =
        std::array::from_fn(|index| pixel((index % 32) as i32, (index / 32) as i32));
    for y in 0..height {
        for x in 0..width {
            let raster = |position: u32, offset: i64| {
                ((i64::from(position) * 2 + 1 - offset) * 16 / side).clamp(0, 31) as usize
            };
            let color = artwork[raster(x, offset_x) + 32 * raster(y, offset_y)];
            pixels.extend_from_slice(&[color[0], color[1], color[2], 255]);
        }
    }
    Some(pixels)
}

fn shade(color: Ink, amount: i16) -> Ink {
    color.map(|channel| (i16::from(channel) + amount).clamp(0, 255) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_distinct_icons_keep_the_same_geometry_at_integer_scales() {
        let small = generated_rgba("000001", 32, 32).unwrap();
        let big = generated_rgba("000001", 256, 256).unwrap();
        assert_eq!(big.len(), 256 * 256 * 4);
        assert_ne!(small, generated_rgba("000002", 32, 32).unwrap());
        for y in 0..32 {
            for x in 0..32 {
                let a = (y * 32 + x) * 4;
                let b = (y * 8 * 256 + x * 8) * 4;
                assert_eq!(&small[a..a + 4], &big[b..b + 4]);
            }
        }
        assert_eq!(generated_rgba("000001", 69, 37).unwrap().len(), 69 * 37 * 4);
        assert!(generated_rgba("000001", 0, 32).is_none());
    }
}
