//! Procedural fallback for player icons, shared by native and public profiles.

type Ink = [u8; 3];
const SIZE: usize = 32;
// Sky, character and luminous accent. Each palette keeps bright faces readable at roster size.
const PALETTES: [(Ink, Ink, Ink); 16] = [
    ([19, 38, 58], [75, 204, 190], [235, 255, 211]), // sea glass
    ([41, 22, 53], [224, 124, 206], [255, 219, 164]), // mulberry
    ([21, 32, 65], [116, 171, 252], [214, 255, 244]), // glacier
    ([61, 31, 48], [252, 132, 99], [255, 233, 160]), // sunset
    ([29, 49, 42], [149, 217, 116], [250, 252, 167]), // spring
    ([44, 29, 71], [175, 147, 253], [255, 209, 224]), // wisteria
    ([67, 39, 32], [235, 177, 77], [255, 244, 197]), // honey
    ([56, 28, 43], [233, 90, 134], [255, 226, 217]), // poppy
    ([21, 47, 58], [117, 218, 250], [255, 229, 140]), // lagoon
    ([37, 43, 61], [202, 216, 222], [255, 248, 220]), // pearl
    ([51, 49, 34], [211, 228, 91], [238, 255, 209]), // citron
    ([50, 27, 40], [222, 141, 111], [255, 211, 188]), // clay
    ([48, 42, 73], [137, 193, 245], [255, 185, 219]), // twilight
    ([44, 57, 48], [139, 197, 169], [255, 241, 192]), // sage
    ([64, 32, 35], [255, 175, 146], [255, 242, 220]), // coral
    ([33, 38, 69], [171, 146, 250], [182, 252, 225]), // aurora
];

struct Portrait {
    cells: [Ink; SIZE * SIZE],
    sky: Ink,
    body: Ink,
    light: Ink,
}

impl Portrait {
    fn new(seed: &[u8; 32]) -> Self {
        let (sky, body, light) = PALETTES[usize::from(seed[1]) % PALETTES.len()];
        let sky = mix(sky, PALETTES[usize::from(seed[9]) % PALETTES.len()].0);
        let mut portrait = Self {
            cells: std::array::from_fn(|i| {
                let (x, y) = ((i % SIZE) as i32, (i / SIZE) as i32);
                let diamond = (2 * x - 31).abs() + (2 * y - 31).abs();
                let halo = (2 * x - 31).pow(2) + (2 * y - 31).pow(2);
                let ornament = match seed[2] % 4 {
                    0 => (690..=810).contains(&halo),
                    1 => (39..=41).contains(&diamond),
                    2 => y > 18 && (y - 19) % 4 == 0,
                    _ => (x + 2 * y) % 11 == 0 && y < 18,
                };
                shade(sky, (12 - y / 2 + if ornament { 19 } else { 0 }) as i16)
            }),
            sky,
            body,
            light,
        };
        for (i, (x, y)) in [(5, 7), (26, 6), (4, 23), (27, 24), (9, 28), (23, 28)]
            .into_iter()
            .enumerate()
        {
            let x = x + i32::from(seed[10 + i] % 3) - 1;
            let y = y + i32::from(seed[16 + i] % 3) - 1;
            let rays = i < 2 && seed[22 + i].is_multiple_of(2);
            portrait.fill(if i < 2 { light } else { shade(body, -23) }, |xx, yy| {
                (x - xx).abs() + (y - yy).abs() <= i32::from(rays)
            });
        }
        portrait
    }

    fn fill(&mut self, ink: Ink, mask: impl Fn(i32, i32) -> bool) {
        for (i, pixel) in self.cells.iter_mut().enumerate() {
            if mask((i % SIZE) as i32, (i / SIZE) as i32) {
                *pixel = ink;
            }
        }
    }

    fn shape(&mut self, ink: Ink, mask: impl Fn(i32, i32) -> bool) {
        let outline = shade(self.sky, -15);
        for (i, pixel) in self.cells.iter_mut().enumerate() {
            let (x, y) = ((i % SIZE) as i32, (i / SIZE) as i32);
            if mask(x, y) {
                let border = [(0, -1), (0, 1), (-1, 0), (1, 0)]
                    .into_iter()
                    .any(|(dx, dy)| !mask(x + dx, y + dy));
                *pixel = if border {
                    outline
                } else {
                    shade(ink, (21 - y) as i16 * 2)
                };
            }
        }
    }

    fn orb(&mut self, ink: Ink, x: i32, y: i32, rx: i32, ry: i32) {
        self.shape(ink, |xx, yy| ellipse(xx - x, yy - y, rx, ry));
    }

    fn sprite(&mut self, seed: &[u8; 32]) {
        let (body, light) = (self.body, self.light);
        let secondary = mix(body, light);
        let shadow = shade(body, -39);
        let ink = shade(self.sky, -22);
        let mut eyes = (16, 5);
        match seed[0] % 8 {
            0 => {
                // Moth with sweeping wings and bobbed antennae.
                self.shape(shadow, |x, y| {
                    let wing = (x - 16).abs();
                    ellipse(wing - 6, y - 16 + (wing - 6) / 2, 7, 7)
                        || (3..=7).contains(&y) && wing == y - 1
                });
                self.fill(light, |x, y| {
                    ((x - 16).abs() - 2).abs() + (y - 3).abs() <= 1
                });
                self.orb(body, 16, 17, 8, 9);
                self.fill(light, |x, y| (x - 16).abs() + (y - 12).abs() <= 2);
                eyes = (17, 3);
            }
            1 => {
                // Fox with tall ears and cheek tufts.
                self.shape(body, |x, y| {
                    let d = (x - 16).abs();
                    ((4..=15).contains(&y) && (d - (10 - (y - 4) / 3)).abs() <= (y - 3) / 2)
                        || ((12..=26).contains(&y)
                            && d <= (13 - (y - 19).abs() - (y - 20).max(0) / 2))
                });
                self.fill(shadow, |x, y| {
                    (7..=12).contains(&y) && ((x - 16).abs() - 8).abs() <= (y - 6) / 2
                });
                self.fill(light, |x, y| {
                    (19..=23).contains(&y) && (x - 16).abs() <= 8 - (y - 21).abs() * 2
                });
            }
            2 => {
                // Owl with ear tufts and a pale heart-shaped face.
                self.shape(body, |x, y| {
                    let d = (x - 16).abs();
                    ellipse(d, y - 17, 11, 11)
                        || ((5..=13).contains(&y) && (d - 8).abs() <= (y - 4) / 2)
                });
                self.fill(secondary, |x, y| ellipse((x - 16).abs() - 4, y - 17, 5, 7));
                self.fill(light, |x, y| (x - 16).abs() + (y - 21).abs() <= 2);
                eyes = (16, 4);
            }
            3 => {
                // Stag with asymmetric-looking branching antlers.
                self.shape(secondary, |x, y| {
                    let d = (x - 16).abs();
                    (3..=15).contains(&y)
                        && ((d - (8 - y / 3)).abs() <= 1
                            || (5..=10).contains(&y) && (d - (13 - y / 2)).abs() <= 1)
                });
                self.shape(body, |x, y| {
                    ellipse(x - 16, y - 18, 8, 10)
                        || ellipse((x - 16).abs() - 8, y - 14 + ((x - 16).abs() - 7) / 2, 5, 3)
                });
                self.fill(light, |x, y| ellipse(x - 16, y - 23, 4, 3));
                eyes = (17, 4);
            }
            4 => {
                // Frog with raised eyes and a broad, low silhouette.
                self.shape(body, |x, y| {
                    ellipse(x - 16, y - 19, 13, 7) || ellipse((x - 16).abs() - 7, y - 14, 5, 6)
                });
                self.fill(secondary, |x, y| ellipse(x - 16, y - 21, 8, 3));
                eyes = (14, 7);
            }
            5 => {
                // Spirit mask with long crown blades and a pointed chin.
                self.shape(body, |x, y| {
                    let d = (x - 16).abs();
                    ((6..=14).contains(&y) && (d - 7).abs() < (y - 3) / 2)
                        || ((10..=28).contains(&y) && d < 11 - (y - 17).max(0) * 4 / 5)
                });
                self.fill(secondary, |x, y| {
                    (11..=23).contains(&y) && ((x - 16).abs() - (25 - y) / 2).abs() <= 1
                });
                self.fill(light, |x, y| (x - 16).abs() + (y - 11).abs() <= 2);
            }
            6 => {
                // Jellyfish under a domed bell.
                self.shape(shadow, |x, y| {
                    (18..=27).contains(&y)
                        && [9, 14, 18, 23].iter().enumerate().any(|(i, &root)| {
                            (x - root - (y + i as i32 * 3) % 5 / 3).abs() <= 1
                                && y < 28 - i as i32 % 2 * 3
                        })
                });
                self.shape(body, |x, y| y <= 20 && ellipse(x - 16, y - 17, 12, 10));
                self.fill(secondary, |x, y| y <= 19 && ellipse(x - 16, y - 16, 10, 2));
                eyes = (15, 5);
            }
            _ => {
                // Bat with scalloped wings and a small face.
                self.shape(shadow, |x, y| {
                    let d = (x - 16).abs();
                    (4..=14).contains(&d) && y >= 8 + (14 - d) / 2 && y <= 22 - (d - 4) % 6
                });
                self.shape(body, |x, y| {
                    ellipse(x - 16, y - 18, 8, 8)
                        || ((8..=17).contains(&y) && ((x - 16).abs() - 5).abs() <= (y - 7) / 3)
                });
                eyes = (17, 4);
            }
        }
        let (eye_y, spread) = eyes;
        let expression = seed[3] % 4;
        let mirror = if seed[4] & 1 == 0 { 1 } else { -1 };
        let mark = mix(light, PALETTES[usize::from(seed[6]) % PALETTES.len()].1);
        self.fill(mark, |x, y| {
            let dx = (x - 16) * mirror;
            let dy = y - eye_y;
            match seed[7] % 6 {
                0 => (dx.abs(), dy) == (5, 2) || (dx.abs(), dy) == (7, 3),
                1 => (5..=7).contains(&dx.abs()) && dy == 3,
                2 => (dx - 2).abs() + (dy + 4).abs() <= 2,
                3 => (-5..=-3).contains(&dy) && (dx - dy - 6).abs() <= 1,
                4 => (dx - 4).abs() + (dy - 3).abs() <= 1,
                _ => false,
            }
        });
        self.fill(ink, |x, y| {
            let side = (x - 16).signum() * mirror;
            let dx = (x - 16).abs() - spread;
            let dy = y - eye_y;
            match expression {
                1 if side == 1 => dx.abs() <= 1 && dy == 1 - dx.abs(), // wink
                2 => dx.abs() <= 1 && (0..=1).contains(&dy),           // sleepy
                3 => ellipse(dx, dy, 1, 2),                            // wide-eyed
                _ => dx.abs() <= 1 && (-1..=1).contains(&dy),
            }
        });
        if matches!(expression, 0 | 3) {
            self.fill(light, |x, y| (x - 16).abs() == spread && y == eye_y - 1);
        }
        if seed[5] & 1 == 0 && !matches!(seed[0] % 8, 1..=3 | 6) {
            self.fill(ink, |x, y| (x - 16).abs() <= 1 && y == eye_y + 4);
        }
    }
}

fn ellipse(x: i32, y: i32, rx: i32, ry: i32) -> bool {
    x * x * ry * ry + y * y * rx * rx <= rx * rx * ry * ry
}

fn shade(color: Ink, amount: i16) -> Ink {
    color.map(|channel| (i16::from(channel) + amount).clamp(0, 255) as u8)
}

fn mix(a: Ink, b: Ink) -> Ink {
    std::array::from_fn(|i| (u16::from(a[i]) + u16::from(b[i])).div_ceil(2) as u8)
}

/// Render a portrait from the exact public handle (display name and unique tag).
pub fn generated_rgba(public_handle: &str, width: u32, height: u32) -> Option<Vec<u8>> {
    if width == 0 || height == 0 {
        return None;
    }
    let length = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(length).ok()?;
    let hash = blake3::hash(public_handle.as_bytes());
    let seed = hash.as_bytes();
    let mut portrait = Portrait::new(seed);
    portrait.sprite(seed);
    let side = i64::from(width.min(height));
    let offset_x = i64::from(width) - side;
    let offset_y = i64::from(height) - side;
    for y in 0..height {
        for x in 0..width {
            let cell = |position: u32, offset: i64| {
                ((i64::from(position) * 2 + 1 - offset) * 16 / side).clamp(0, 31) as usize
            };
            let [r, g, b] = portrait.cells[cell(x, offset_x) + SIZE * cell(y, offset_y)];
            pixels.extend_from_slice(&[r, g, b, 255]);
        }
    }
    Some(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portrait_families_differ_even_with_the_same_palette_and_expression() {
        let mut seed = [0; 32];
        let drawings: Vec<_> = (0..8)
            .map(|family| {
                seed[0] = family;
                let mut portrait = Portrait::new(&seed);
                portrait.sprite(&seed);
                portrait.cells
            })
            .collect();
        for (index, drawing) in drawings.iter().enumerate() {
            for other in &drawings[..index] {
                assert!(drawing.iter().zip(other).filter(|(a, b)| a != b).count() > 65);
            }
        }
    }

    #[test]
    fn stable_distinct_icons_keep_the_same_geometry_at_integer_scales() {
        let handle = "Tide Finch#000001";
        let small = generated_rgba(handle, 32, 32).unwrap();
        let big = generated_rgba(handle, 256, 256).unwrap();
        assert_eq!(big.len(), 256 * 256 * 4);
        assert_ne!(small, generated_rgba("Tide Finch#000002", 32, 32).unwrap());
        assert_ne!(small, generated_rgba("Sunbird#000001", 32, 32).unwrap());
        for y in 0..32 {
            for x in 0..32 {
                let a = (y * 32 + x) * 4;
                let b = (y * 8 * 256 + x * 8) * 4;
                assert_eq!(&small[a..a + 4], &big[b..b + 4]);
            }
        }
        assert_eq!(generated_rgba(handle, 69, 37).unwrap().len(), 69 * 37 * 4);
        assert!(generated_rgba(handle, 0, 32).is_none());
    }
}
