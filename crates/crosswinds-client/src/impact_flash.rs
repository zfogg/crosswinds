//! Short, per-instance material flashes for authoritative impact feedback.
use bevy::prelude::*;
use crosswinds_sim::{Combatant, ImpactFeedbackTarget, SimEvent};

use crate::{
    Game,
    cel_shading::{NoCelShade, Outline},
    menu::LiveMatch,
    minion_visual::MinionModel,
    movable_terrain::WallModel,
    presentation::Actor,
    presentation_time, tick, tick_event_time,
};

const FLASH_SECONDS: f32 = 0.22;

/// Identifies a model that can receive a flash without knowing its mesh layout.
trait ImpactFlashable {
    fn accepts_impact(&self, target: ImpactFeedbackTarget, game: &Game) -> bool;
}

impl ImpactFlashable for Actor {
    fn accepts_impact(&self, target: ImpactFeedbackTarget, game: &Game) -> bool {
        let ImpactFeedbackTarget::Body(Combatant::Hero { id, .. }) = target else {
            return false;
        };
        match *self {
            Actor::Player => game.0.hero.instance == id,
            Actor::Enemy => game.0.enemy.instance == id,
            Actor::Remote(instance) => instance == id,
        }
    }
}

impl ImpactFlashable for MinionModel {
    fn accepts_impact(&self, target: ImpactFeedbackTarget, _: &Game) -> bool {
        matches!(target, ImpactFeedbackTarget::Body(Combatant::Minion { id, .. }) if id == self.id)
    }
}

impl ImpactFlashable for WallModel {
    fn accepts_impact(&self, target: ImpactFeedbackTarget, _: &Game) -> bool {
        target == ImpactFeedbackTarget::Movable(self.id)
    }
}

#[derive(Resource, Default)]
struct Pending(Vec<(ImpactFeedbackTarget, bool, f32)>);

#[derive(Component)]
struct Flash {
    original: Handle<StandardMaterial>,
    tinted: Handle<StandardMaterial>,
    until: f32,
}

pub(crate) struct ImpactFlashes;

impl Plugin for ImpactFlashes {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pending>()
            .add_systems(FixedUpdate, collect.after(tick).run_if(in_state(LiveMatch)))
            .add_systems(
                Update,
                (apply, enforce, expire)
                    .chain()
                    .after(crate::minion_visual::MinionAnimation),
            )
            .add_systems(OnExit(LiveMatch), clear);
    }
}

fn collect(game: Res<Game>, fixed: Res<Time<Fixed>>, mut pending: ResMut<Pending>) {
    for event in &game.0.events {
        if let SimEvent::ImpactFeedback {
            target,
            friendly,
            tick_fraction,
        } = *event
            && tick_fraction.is_finite()
            && (0.0..=1.0).contains(&tick_fraction)
        {
            pending.0.push((
                target,
                friendly,
                tick_event_time(game.0.time, fixed.timestep().as_secs_f32(), tick_fraction),
            ));
        }
    }
}

fn apply(
    mut commands: Commands,
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    time: Res<Time>,
    mut pending: ResMut<Pending>,
    actors: Query<(&Actor, Option<&Visibility>)>,
    minions: Query<&MinionModel>,
    walls: Query<&WallModel>,
    parents: Query<&ChildOf>,
    mut meshes: Query<
        (
            Entity,
            &mut MeshMaterial3d<StandardMaterial>,
            Option<&mut Flash>,
        ),
        (Without<Outline>, Without<NoCelShade>),
    >,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let now = presentation_time(game.0.time, &fixed);
    let mut ready = Vec::new();
    pending.0.retain(|&(target, friendly, at)| {
        if now >= at {
            ready.push((target, friendly));
            false
        } else {
            true
        }
    });
    if ready.is_empty() {
        return;
    }
    for (entity, mut handle, flash) in &mut meshes {
        let mut ancestor = Some(entity);
        let mut color = None;
        while let Some(id) = ancestor {
            for &(target, friendly) in ready.iter().rev() {
                if actors.get(id).is_ok_and(|(model, visibility)| {
                    visibility.is_none_or(|visibility| *visibility != Visibility::Hidden)
                        && model.accepts_impact(target, &game)
                }) || minions
                    .get(id)
                    .is_ok_and(|model| model.accepts_impact(target, &game))
                    || walls
                        .get(id)
                        .is_ok_and(|model| model.accepts_impact(target, &game))
                {
                    color = Some(if friendly {
                        Color::srgb(0.20, 1.0, 0.32)
                    } else {
                        Color::srgb(1.0, 0.16, 0.12)
                    });
                    break;
                }
            }
            if color.is_some() {
                break;
            }
            ancestor = parents.get(id).ok().map(ChildOf::parent);
        }
        let Some(color) = color else { continue };
        let until = time.elapsed_secs() + FLASH_SECONDS;
        if let Some(mut flash) = flash {
            flash.until = until;
            if let Some(mut material) = materials.get_mut(&flash.tinted) {
                material.base_color = color;
                material.emissive = color.to_linear() * 0.35;
            }
        } else if let Some(original) = materials.get(&handle.0).cloned() {
            let mut tinted = original;
            tinted.base_color = color;
            tinted.emissive = color.to_linear() * 0.35;
            let previous = handle.0.clone();
            let tinted = materials.add(tinted);
            handle.0 = tinted.clone();
            commands.entity(entity).insert(Flash {
                original: previous,
                tinted,
                until,
            });
        }
    }
}

fn enforce(mut flashes: Query<(&mut MeshMaterial3d<StandardMaterial>, &mut Flash)>) {
    for (mut material, mut flash) in &mut flashes {
        if material.0 != flash.tinted {
            flash.original = material.0.clone();
            material.0 = flash.tinted.clone();
        }
    }
}

fn expire(
    mut commands: Commands,
    time: Res<Time>,
    mut flashes: Query<(Entity, &mut MeshMaterial3d<StandardMaterial>, &Flash)>,
) {
    for (entity, mut material, flash) in &mut flashes {
        if time.elapsed_secs() >= flash.until {
            material.0 = flash.original.clone();
            commands.entity(entity).remove::<Flash>();
        }
    }
}

fn clear(
    mut commands: Commands,
    mut pending: ResMut<Pending>,
    mut flashes: Query<(Entity, &mut MeshMaterial3d<StandardMaterial>, &Flash)>,
) {
    pending.0.clear();
    for (entity, mut material, flash) in &mut flashes {
        material.0 = flash.original.clone();
        commands.entity(entity).remove::<Flash>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_sim::{CombatBody, HeroId, MatchState};
    use std::time::Duration;

    #[test]
    fn flash_is_per_model_and_restores_the_shared_material() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Time<Fixed>>()
            .init_resource::<Pending>()
            .init_resource::<Assets<StandardMaterial>>()
            .insert_resource(Game(MatchState::new(HeroId::Pip)))
            .add_systems(Update, (apply, enforce, expire).chain());
        let original = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default());
        let player = app.world_mut().spawn(Actor::Player).id();
        let enemy = app.world_mut().spawn(Actor::Enemy).id();
        let player_mesh = app
            .world_mut()
            .spawn((ChildOf(player), MeshMaterial3d(original.clone())))
            .id();
        let enemy_mesh = app
            .world_mut()
            .spawn((ChildOf(enemy), MeshMaterial3d(original.clone())))
            .id();
        let target = app.world().resource::<Game>().0.hero.combatant();
        app.world_mut().resource_mut::<Pending>().0.push((
            ImpactFeedbackTarget::Body(target),
            true,
            1.0,
        ));
        app.update();
        assert!(app.world().get::<Flash>(player_mesh).is_none());
        app.world_mut().resource_mut::<Pending>().0[0].2 = -1.0;
        app.update();
        assert_ne!(
            app.world()
                .get::<MeshMaterial3d<StandardMaterial>>(player_mesh)
                .unwrap()
                .0,
            original
        );
        assert_eq!(
            app.world()
                .get::<MeshMaterial3d<StandardMaterial>>(enemy_mesh)
                .unwrap()
                .0,
            original
        );
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(FLASH_SECONDS + 0.01));
        app.update();
        assert_eq!(
            app.world()
                .get::<MeshMaterial3d<StandardMaterial>>(player_mesh)
                .unwrap()
                .0,
            original
        );
        assert!(app.world().get::<Flash>(player_mesh).is_none());
        let target = app.world().resource::<Game>().0.enemy.combatant();
        app.world_mut().resource_mut::<Pending>().0.push((
            ImpactFeedbackTarget::Body(target),
            false,
            -1.0,
        ));
        app.update();
        let tinted = &app
            .world()
            .get::<MeshMaterial3d<StandardMaterial>>(enemy_mesh)
            .unwrap()
            .0;
        assert_eq!(
            app.world()
                .resource::<Assets<StandardMaterial>>()
                .get(tinted)
                .unwrap()
                .base_color,
            Color::srgb(1.0, 0.16, 0.12)
        );
        assert_eq!(
            app.world()
                .get::<MeshMaterial3d<StandardMaterial>>(player_mesh)
                .unwrap()
                .0,
            original
        );
    }
}
