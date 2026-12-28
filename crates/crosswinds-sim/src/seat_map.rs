//! Fixed-capacity, stack-backed per-seat table indexed by [`HeroInstanceId`].

use crate::{CAMPAIGN_TEAM_SIZE, HeroInstanceId};

/// Total number of hero seats in a full 5v5 match.
pub const SEAT_COUNT: usize = CAMPAIGN_TEAM_SIZE * 2;

/// Fixed-capacity, stack-backed table indexed by [`HeroInstanceId`].
///
/// Unifies per-seat storage (`other_heroes`, `bots`, `bush_visibility`, and
/// `IonePassiveState::charges`) while eliminating per-tick `Vec` allocations on the 60 Hz
/// simulation hot path (`MatchState` intentionally retains `pub hero` / `pub enemy` alongside
/// `other_heroes: SeatMap<HeroState>` for downstream compatibility).
#[derive(Clone, Copy, Debug)]
pub struct SeatMap<T> {
    slots: [Option<T>; SEAT_COUNT],
}

impl<T> Default for SeatMap<T> {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
        }
    }
}

impl<T> SeatMap<T> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, id: HeroInstanceId) -> Option<&T> {
        self.slots.get(usize::from(id.0))?.as_ref()
    }

    pub fn get_mut(&mut self, id: HeroInstanceId) -> Option<&mut T> {
        self.slots.get_mut(usize::from(id.0))?.as_mut()
    }

    /// Inserts `value` at seat `id`, returning the previous value if occupied.
    ///
    /// Out-of-bounds seat indices (`usize::from(id.0) >= SEAT_COUNT`) are a silent no-op:
    /// `value` is dropped and `None` is returned (same as inserting into an empty valid slot).
    pub fn insert(&mut self, id: HeroInstanceId, value: T) -> Option<T> {
        let slot = self.slots.get_mut(usize::from(id.0))?;
        slot.replace(value)
    }

    pub fn remove(&mut self, id: HeroInstanceId) -> Option<T> {
        self.slots.get_mut(usize::from(id.0))?.take()
    }

    pub fn entry_or_insert_with(
        &mut self,
        id: HeroInstanceId,
        f: impl FnOnce() -> T,
    ) -> Option<&mut T> {
        let slot = self.slots.get_mut(usize::from(id.0))?;
        Some(slot.get_or_insert_with(f))
    }

    pub fn contains(&self, id: HeroInstanceId) -> bool {
        self.get(id).is_some()
    }

    pub fn clear(&mut self) {
        for slot in &mut self.slots {
            *slot = None;
        }
    }

    pub fn len(&self) -> usize {
        self.slots.iter().filter(|slot| slot.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }

    pub fn iter(&self) -> impl Iterator<Item = (HeroInstanceId, &T)> + Clone {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(i, slot)| slot.as_ref().map(|v| (HeroInstanceId(i as u8), v)))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (HeroInstanceId, &mut T)> {
        self.slots
            .iter_mut()
            .enumerate()
            .filter_map(|(i, slot)| slot.as_mut().map(|v| (HeroInstanceId(i as u8), v)))
    }

    pub fn values(&self) -> impl Iterator<Item = &T> + Clone {
        self.slots.iter().flatten()
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.slots.iter_mut().flatten()
    }

    pub fn as_slice(&self) -> &[Option<T>; SEAT_COUNT] {
        &self.slots
    }

    pub fn as_mut_slice(&mut self) -> &mut [Option<T>; SEAT_COUNT] {
        &mut self.slots
    }

    /// Safe simultaneous mutable borrow of two distinct seats (zero cloning / zero unsafe).
    pub fn get_pair_mut(
        &mut self,
        a: HeroInstanceId,
        b: HeroInstanceId,
    ) -> Option<(&mut T, &mut T)> {
        let (ia, ib) = (usize::from(a.0), usize::from(b.0));
        if ia == ib || ia >= SEAT_COUNT || ib >= SEAT_COUNT {
            return None;
        }
        if ia < ib {
            let (left, right) = self.slots.split_at_mut(ib);
            Some((left[ia].as_mut()?, right[0].as_mut()?))
        } else {
            let (left, right) = self.slots.split_at_mut(ia);
            Some((right[0].as_mut()?, left[ib].as_mut()?))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_get_remove_and_iteration_order() {
        let mut map = SeatMap::new();
        assert!(map.is_empty());
        assert_eq!(map.len(), 0);

        assert_eq!(map.insert(HeroInstanceId(5), "gale-top"), None);
        assert_eq!(map.insert(HeroInstanceId(0), "tide-top"), None);
        assert_eq!(map.insert(HeroInstanceId(9), "gale-adc"), None);
        assert_eq!(
            map.insert(HeroInstanceId(9), "gale-adc-v2"),
            Some("gale-adc")
        );
        assert_eq!(map.insert(HeroInstanceId(SEAT_COUNT as u8), "oob"), None);

        assert_eq!(map.len(), 3);
        assert!(!map.is_empty());
        assert_eq!(map.get(HeroInstanceId(0)), Some(&"tide-top"));
        assert_eq!(map.get(HeroInstanceId(5)), Some(&"gale-top"));
        assert_eq!(map.get(HeroInstanceId(9)), Some(&"gale-adc-v2"));
        assert_eq!(map.get(HeroInstanceId(3)), None);
        assert_eq!(map.get(HeroInstanceId(SEAT_COUNT as u8)), None);

        let pairs: Vec<_> = map.iter().map(|(id, &val)| (id.0, val)).collect();
        assert_eq!(
            pairs,
            vec![(0, "tide-top"), (5, "gale-top"), (9, "gale-adc-v2")]
        );

        assert_eq!(map.remove(HeroInstanceId(5)), Some("gale-top"));
        assert_eq!(map.remove(HeroInstanceId(5)), None);
        assert_eq!(map.len(), 2);

        map.clear();
        assert!(map.is_empty());
    }

    #[test]
    fn get_pair_mut_handles_both_orderings_and_rejects_same_or_missing() {
        let mut map = SeatMap::new();
        map.insert(HeroInstanceId(1), 10u32);
        map.insert(HeroInstanceId(7), 70u32);

        {
            let (a, b) = map
                .get_pair_mut(HeroInstanceId(1), HeroInstanceId(7))
                .expect("distinct seats");
            *a += 5;
            *b += 5;
        }
        assert_eq!(map.get(HeroInstanceId(1)), Some(&15));
        assert_eq!(map.get(HeroInstanceId(7)), Some(&75));

        {
            let (b, a) = map
                .get_pair_mut(HeroInstanceId(7), HeroInstanceId(1))
                .expect("reverse order");
            *b += 1;
            *a += 2;
        }
        assert_eq!(map.get(HeroInstanceId(1)), Some(&17));
        assert_eq!(map.get(HeroInstanceId(7)), Some(&76));

        assert!(
            map.get_pair_mut(HeroInstanceId(1), HeroInstanceId(1))
                .is_none()
        );
        assert!(
            map.get_pair_mut(HeroInstanceId(1), HeroInstanceId(2))
                .is_none()
        );
        assert!(
            map.get_pair_mut(HeroInstanceId(1), HeroInstanceId(SEAT_COUNT as u8))
                .is_none()
        );
    }
}
