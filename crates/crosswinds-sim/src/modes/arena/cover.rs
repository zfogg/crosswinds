use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
};

use glam::Vec3;

use crate::{HERO_CAPSULE_RADIUS, HeroState, terrain::TerrainBox};

pub(crate) const COVER_COUNT: usize = 20;
const MOTION_SECONDS: f32 = 4.5;
const SLIDE_SPEED: f32 = 1.9;
const GRAVITY: f32 = 11.0;

pub(crate) fn round_seed() -> u64 {
    RandomState::new().build_hasher().finish()
}

#[derive(Debug)]
pub(crate) struct CoverClock {
    pub(crate) seed: u64,
    random: u64,
    raised: [bool; COVER_COUNT],
    next: f32,
    motion: Option<Motion>,
    now: f32,
    pub(crate) tops: [f32; COVER_COUNT],
}

#[derive(Debug)]
struct Motion {
    index: usize,
    start: f32,
    rising: bool,
}

impl CoverClock {
    pub(crate) fn new(seed: u64, boxes: &[TerrainBox]) -> Self {
        assert_eq!(boxes.len(), COVER_COUNT, "Bellring cover layout");
        let mut clock = Self {
            seed,
            random: seed,
            raised: [false; COVER_COUNT],
            next: 0.0,
            motion: None,
            now: 0.0,
            tops: [0.0; COVER_COUNT],
        };
        let mut counts = [1, 2, 3, 4];
        for i in (1..counts.len()).rev() {
            let other = clock.roll(i + 1);
            counts.swap(i, other);
        }
        for (quadrant, count) in counts.into_iter().enumerate() {
            let mut candidates: Vec<_> = boxes
                .iter()
                .enumerate()
                .filter_map(|(i, slot)| {
                    let side =
                        usize::from(slot.center[0] > 0.0) * 2 + usize::from(slot.center[2] > 0.0);
                    (side == quadrant).then_some(i)
                })
                .collect();
            for _ in 0..count {
                let pick = clock.roll(candidates.len());
                clock.raised[candidates.swap_remove(pick)] = true;
            }
        }
        clock.next = clock.interval();
        clock.tops = clock.heights_at(boxes, 0.0);
        clock
    }

    fn roll(&mut self, len: usize) -> usize {
        // SplitMix64 keeps the schedule stable on the server and every client.
        self.random = self.random.wrapping_add(0x9e3779b97f4a7c15);
        let mut bits = self.random;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((bits ^ (bits >> 31)) % len as u64) as usize
    }

    fn interval(&mut self) -> f32 {
        45.0 + self.roll(31) as f32
    }

    pub(crate) fn advance(&mut self, now: f32, boxes: &[TerrainBox]) {
        if now < self.now {
            *self = Self::new(self.seed, boxes);
        }
        let animated = self
            .motion
            .as_ref()
            .is_some_and(|motion| self.now < motion.start + MOTION_SECONDS);
        let changed = self.next <= now;
        self.now = now;
        while self.next <= now {
            let count = self.raised.iter().filter(|&&raised| raised).count();
            let rising = count <= 8 || (count < 11 && self.roll(2) == 0);
            let count = if rising { COVER_COUNT - count } else { count };
            let pick = self.roll(count);
            let index = self
                .raised
                .iter()
                .enumerate()
                .filter(|(_, raised)| **raised != rising)
                .nth(pick)
                .unwrap()
                .0;
            self.raised[index] = rising;
            self.motion = Some(Motion {
                index,
                start: self.next,
                rising,
            });
            self.next += self.interval();
        }
        if changed || animated {
            self.tops = self.heights_at(boxes, now);
        }
    }

    pub(crate) fn heights_at(&self, boxes: &[TerrainBox], time: f32) -> [f32; COVER_COUNT] {
        std::array::from_fn(|i| {
            let raised =
                if let Some(motion) = self.motion.as_ref().filter(|motion| motion.index == i) {
                    let progress = ((time - motion.start) / MOTION_SECONDS).clamp(0.0, 1.0);
                    let eased = progress * progress * (3.0 - 2.0 * progress);
                    if motion.rising { eased } else { 1.0 - eased }
                } else if self.raised[i] {
                    1.0
                } else {
                    0.0
                };
            boxes[i].size[1] * raised
        })
    }
}

#[derive(Clone, Debug)]
pub(crate) enum CoverRide {
    Sliding { block: usize, exit: Vec3 },
    Falling { speed: f32 },
}

fn footprint(slot: &TerrainBox, point: Vec3) -> bool {
    let [x, _, z] = slot.center;
    let [width, _, depth] = slot.size;
    (point.x - x).abs() < width * 0.5 && (point.z - z).abs() < depth * 0.5
}

fn nearest_exit(slot: &TerrainBox, point: Vec3) -> Vec3 {
    let [x, _, z] = slot.center;
    let [width, _, depth] = slot.size;
    let margin = HERO_CAPSULE_RADIUS + 0.025;
    [
        Vec3::new(x - width * 0.5 - margin, 0.0, point.z),
        Vec3::new(x + width * 0.5 + margin, 0.0, point.z),
        Vec3::new(point.x, 0.0, z - depth * 0.5 - margin),
        Vec3::new(point.x, 0.0, z + depth * 0.5 + margin),
    ]
    .into_iter()
    .min_by(|a, b| {
        a.distance_squared(point)
            .total_cmp(&b.distance_squared(point))
    })
    .unwrap()
}

pub(crate) fn move_rider(
    hero: &mut HeroState,
    boxes: &[TerrainBox],
    before: &[f32],
    after: &[f32],
    dt: f32,
) {
    if hero.health <= 0.0 {
        hero.cover_ride = None;
        return;
    }
    if hero.cover_ride.is_none() {
        let feet = hero.position.y - 1.0;
        if let Some((block, slot)) = boxes.iter().enumerate().find(|(i, slot)| {
            after[*i] > before[*i]
                && (feet - before[*i]).abs() < 0.035
                && footprint(slot, hero.position)
        }) {
            hero.cover_ride = Some(CoverRide::Sliding {
                block,
                exit: nearest_exit(slot, hero.position),
            });
        }
    }
    match hero.cover_ride {
        Some(CoverRide::Sliding { block, exit }) => {
            let delta = exit - hero.position.with_y(0.0);
            hero.position += delta.clamp_length_max(SLIDE_SPEED * dt);
            hero.position.y = 1.0 + after[block];
            if delta.length_squared() <= (SLIDE_SPEED * dt).powi(2) {
                hero.cover_ride = Some(CoverRide::Falling { speed: 0.0 });
            }
        }
        Some(CoverRide::Falling { speed }) => {
            hero.position.y = (hero.position.y - speed * dt - 0.5 * GRAVITY * dt * dt).max(1.0);
            hero.cover_ride = (hero.position.y > 1.0).then_some(CoverRide::Falling {
                speed: speed + GRAVITY * dt,
            });
        }
        None => {}
    }
}
