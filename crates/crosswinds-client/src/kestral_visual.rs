//! Visuals for Kestral's Tempest Mooring capstan and perimeter rigging lines.

use bevy::prelude::*;
use crosswinds_sim::Team;

use crate::{Game, Screen};

pub(crate) struct KestralVisual;

impl Plugin for KestralVisual {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, draw_tempest_moorings);
    }
}

fn draw_tempest_moorings(screen: Res<State<Screen>>, game: Res<Game>, mut gizmos: Gizmos) {
    if !screen.get().match_is_live() {
        return;
    }
    let phase = game.0.time;
    for zone in game.0.tempest_moorings() {
        if !zone.is_active() || !game.0.can_scout_tempest_mooring(game.0.hero.team, zone) {
            continue;
        }
        let color = if zone.team == Team::Tide {
            Color::srgba(0.18, 0.92, 0.84, 0.85)
        } else {
            Color::srgba(0.96, 0.36, 0.22, 0.85)
        };
        let center = Vec3::from_array(zone.center.to_array());
        let top = center + Vec3::Y * 1.6;
        // Central storm-capstan post.
        gizmos.line(center, top, color);
        gizmos.circle(
            Isometry3d::new(
                center + Vec3::Y * 0.08,
                Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            ),
            0.42,
            color,
        );
        // Spinning taut perimeter rigging lines.
        let segments = 12;
        let spin = phase * 0.45;
        for i in 0..segments {
            let a0 = spin + (i as f32) * std::f32::consts::TAU / (segments as f32);
            let a1 = spin + ((i + 1) as f32) * std::f32::consts::TAU / (segments as f32);
            let p0 = center + Vec3::new(a0.cos() * zone.radius, 0.65, a0.sin() * zone.radius);
            let p1 = center + Vec3::new(a1.cos() * zone.radius, 0.65, a1.sin() * zone.radius);
            gizmos.line(p0, p1, color);
            if i % 3 == 0 {
                gizmos.line(top, p0, color.with_alpha(0.35));
            }
        }
    }
}
