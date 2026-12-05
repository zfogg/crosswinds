use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use bevy::{
    asset::{LoadState, RecursiveDependencyLoadState},
    prelude::*,
    render::{Render, RenderApp, RenderSystems, render_resource::PipelineCache},
    world_serialization::WorldInstanceReady,
};

use crate::menu::Screen;

pub(crate) struct LoadGaleReach;

impl Plugin for LoadGaleReach {
    fn build(&self, app: &mut App) {
        let warmup = Warmup::default();
        app.insert_resource(warmup.clone())
            .add_systems(Update, finish_loading.run_if(in_state(Screen::Loading)));
        app.sub_app_mut(RenderApp)
            .insert_resource(warmup)
            .add_systems(Render, finish_warmup.after(RenderSystems::Render));
    }
}

#[derive(Component, Default)]
pub(crate) struct InitialScene {
    ready: bool,
}

pub(crate) fn scene_ready(event: On<WorldInstanceReady>, mut scenes: Query<&mut InitialScene>) {
    if let Ok(mut scene) = scenes.get_mut(event.entity) {
        scene.ready = true;
    }
}

#[derive(Resource, Clone, Default)]
struct Warmup(Arc<WarmupProgress>);

#[derive(Default)]
struct WarmupProgress {
    scenes_spawned: AtomicBool,
    pipelines_ready: AtomicBool,
}

fn finish_loading(
    assets: Res<AssetServer>,
    scenes: Query<(&WorldAssetRoot, &InitialScene)>,
    warmup: Res<Warmup>,
    mut next: ResMut<NextState<Screen>>,
) {
    if scenes.is_empty() {
        return;
    }
    let mut all_spawned = true;
    for (root, scene) in &scenes {
        if scene.ready {
            continue;
        }
        all_spawned = false;
        if let Some((load, _, recursive)) = assets.get_load_states(root.0.id()) {
            let failure = match (load, recursive) {
                (LoadState::Failed(err), _) | (_, RecursiveDependencyLoadState::Failed(err)) => err,
                _ => continue,
            };
            error!(
                "Gale Reach scene {:?} could not load: {failure}",
                root.0.path()
            );
            next.set(Screen::LoadFailed);
            return;
        }
    }
    warmup
        .0
        .scenes_spawned
        .store(all_spawned, Ordering::Release);
    if all_spawned && warmup.0.pipelines_ready.load(Ordering::Acquire) {
        next.set(Screen::Title);
    }
}

fn finish_warmup(warmup: Res<Warmup>, pipelines: Res<PipelineCache>, mut idle_frames: Local<u8>) {
    if warmup.0.pipelines_ready.load(Ordering::Relaxed) {
        return;
    }
    if !warmup.0.scenes_spawned.load(Ordering::Acquire)
        || pipelines.waiting_pipelines().next().is_some()
    {
        *idle_frames = 0;
        return;
    }
    // Give newly spawned meshes another extraction before revealing the scene.
    *idle_frames += 1;
    if *idle_frames >= 2 {
        warmup.0.pipelines_ready.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use bevy::{asset::AssetPlugin, state::app::StatesPlugin};

    use super::*;

    #[test]
    fn title_waits_for_the_scene_and_renderer() {
        let mut app = App::new();
        let warmup = Warmup::default();
        app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
            .init_state::<Screen>()
            .insert_resource(warmup.clone())
            .add_systems(Update, finish_loading.run_if(in_state(Screen::Loading)));
        let root = app
            .world_mut()
            .spawn((WorldAssetRoot(Handle::default()), InitialScene::default()))
            .id();
        let screen = |app: &App| *app.world().resource::<State<Screen>>().get();
        app.update();
        assert_eq!(screen(&app), Screen::Loading);
        assert!(!warmup.0.scenes_spawned.load(Ordering::Acquire));
        app.world_mut().get_mut::<InitialScene>(root).unwrap().ready = true;
        app.update();
        assert!(warmup.0.scenes_spawned.load(Ordering::Acquire));
        assert_eq!(screen(&app), Screen::Loading);
        warmup.0.pipelines_ready.store(true, Ordering::Release);
        app.update();
        app.update();
        assert_eq!(screen(&app), Screen::Title);
    }
}
