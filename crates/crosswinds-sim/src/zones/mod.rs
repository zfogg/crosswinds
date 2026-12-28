//! Ground-placed and destructible deployed zones sharing the [`GroundArea`] spatial contract.

mod deployed;
mod placed;

use glam::Vec3;

pub use deployed::{DeployedZone, ZoneBehavior};
pub use placed::{PlacedZone, ZoneKind};

use crate::{Allegiance, HeroInstanceId, SkillId, Terrain};

/// Shared spatial & ownership contract for all ground-placed areas (destructible or not).
pub trait GroundArea {
    fn area_id(&self) -> u32;
    fn owner_hero(&self) -> Option<HeroInstanceId>;
    fn allegiance(&self) -> Allegiance;
    fn skill_source(&self) -> Option<SkillId>;
    fn center(&self) -> Vec3;
    fn radius(&self) -> f32;
    fn is_active(&self) -> bool;

    /// Returns whether ground point `point` lies inside this area while respecting terrain reach.
    fn contains_point(&self, map: &Terrain, point: Vec3, bridge: bool) -> bool {
        if !self.is_active() || !point.is_finite() {
            return false;
        }
        let offset = point - self.center();
        if offset.y.abs() > 3.0
            || offset.with_y(0.0).length_squared() > self.radius() * self.radius()
        {
            return false;
        }
        let reached = map.zone_reach(self.center(), point, bridge);
        let difference = reached - point;
        difference.with_y(0.0).length_squared() < 0.015 * 0.015 && difference.y.abs() < 0.20
    }

    /// Returns whether an actor centered at `position` (typically 1m above ground) stands inside
    /// this ground area.
    fn contains_actor(&self, map: &Terrain, position: Vec3, bridge: bool) -> bool {
        self.contains_point(map, position - Vec3::Y, bridge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HeroId, MatchState, SkillId, Team};

    #[test]
    fn ground_areas_unifies_placed_zones_and_deployed_zones() {
        let mut game = MatchState::on_map(HeroId::Ione, crate::test_arena());
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let owner = game.hero.instance;
        let placed = PlacedZone::new(
            ZoneKind::Storm,
            Vec3::new(0.0, 0.0, 0.0),
            1.0,
            crate::CombatBody::combatant(&game.hero),
        );
        game.zones.push(placed);
        assert!(game.plant_delivery_zone(owner, Vec3::new(4.0, 0.0, 0.0)));
        assert!(game.plant_tempest_mooring(owner, Vec3::new(-4.0, 0.0, 0.0), 1.0));

        let sources: Vec<_> = game
            .ground_areas()
            .filter_map(GroundArea::skill_source)
            .collect();
        assert_eq!(
            sources,
            vec![
                SkillId::IoneStormZone,
                SkillId::PipGrandOpening,
                SkillId::KestralTempestMooring,
            ]
        );
        assert!(game.ground_areas().all(|area| {
            area.owner_hero() == Some(owner)
                && area.allegiance() == Allegiance::Team(Team::Tide)
                && area.is_active()
        }));
        assert!(game.hero.is_in_own_zone(&game, SkillId::IoneStormZone));
        assert!(game.hero.is_in_own_zone(&game, SkillId::IoneStaticCharge));
    }
}
