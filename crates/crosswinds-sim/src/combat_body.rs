use glam::Vec3;

use crate::{Team, projectiles::unit_hit_fraction};

#[derive(Clone, Copy, Debug)]
pub struct Hurtbox {
    pub position: Vec3,
    pub radius: f32,
    pub team: Team,
}

pub trait CombatBody {
    fn hurtbox(&self) -> Hurtbox;
    fn is_alive(&self) -> bool;
    fn take_damage(&mut self, amount: f32);

    fn swept_hit(
        &self,
        attacker: Team,
        from: Vec3,
        to: Vec3,
        previous: Vec3,
        fraction: f32,
    ) -> Option<f32> {
        let body = self.hurtbox();
        if !self.is_alive() || attacker == body.team {
            return None;
        }
        unit_hit_fraction(
            from,
            to,
            previous,
            previous.lerp(body.position, fraction),
            body.radius,
        )
    }
}
