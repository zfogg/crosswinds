use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use bevy::{
    asset::{LoadState, RecursiveDependencyLoadState},
    camera::NormalizedRenderTarget,
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems, camera::ExtractedCamera,
        render_resource::PipelineCache, renderer::RenderQueue, view::ViewTarget,
    },
    world_serialization::WorldInstanceReady,
};

use crate::{
    Game,
    menu::{LiveMatch, Screen},
};

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct StartupWindowReveal;

pub(crate) struct LoadGaleReach;

impl Plugin for LoadGaleReach {
    fn build(&self, app: &mut App) {
        let warmup = Warmup::default();
        let match_frames = MatchFrames::default();
        let startup_frame = StartupFrame::default();
        app.insert_resource(warmup.clone())
            .insert_resource(match_frames.clone())
            .insert_resource(startup_frame.clone())
            .add_systems(Update, reveal_startup_window.in_set(StartupWindowReveal))
            .add_systems(OnEnter(LiveMatch), begin_match_warmup)
            .add_systems(Update, finish_loading.run_if(in_state(Screen::Loading)));
        app.sub_app_mut(RenderApp)
            .insert_resource(warmup)
            .insert_resource(match_frames)
            .insert_resource(startup_frame)
            .init_resource::<ExtractedMatch>()
            .add_systems(ExtractSchedule, extract_match_warmup)
            .add_systems(
                Render,
                (finish_warmup, finish_match_warmup, finish_startup_frame)
                    .after(RenderSystems::Render),
            );
    }
}

#[derive(Resource, Clone, Default)]
struct StartupFrame(Arc<StartupFrameProgress>);

#[derive(Default)]
struct StartupFrameProgress {
    submitted: AtomicBool,
    finished: AtomicBool,
}

fn finish_startup_frame(
    startup: Res<StartupFrame>,
    queue: Res<RenderQueue>,
    views: Query<(&ExtractedCamera, &ViewTarget)>,
) {
    if startup.0.submitted.load(Ordering::Acquire) {
        return;
    }
    if views.iter().any(|(camera, target)| {
        matches!(camera.target, Some(NormalizedRenderTarget::Window(_))) && target.needs_present()
    }) {
        startup.0.submitted.store(true, Ordering::Release);
        let progress = startup.0.clone();
        queue.on_submitted_work_done(move || progress.finished.store(true, Ordering::Release));
    }
}

fn reveal_startup_window(
    startup: Res<StartupFrame>,
    mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>,
) {
    if startup.0.finished.load(Ordering::Acquire) {
        for mut window in &mut windows {
            if !window.visible {
                window.visible = true;
                let span = gotel::process::Span::at(
                    "window.presented",
                    gotel::opentelemetry::trace::SpanKind::Internal,
                    &gotel::opentelemetry::Context::current(),
                    std::time::SystemTime::now(),
                );
                span.finish("ready", None);
            }
        }
    }
}

#[derive(Resource, Clone, Default)]
pub(crate) struct MatchFrames(Arc<MatchFrameProgress>);

#[derive(Default)]
struct MatchFrameProgress {
    requested: AtomicU64,
    finished: AtomicU64,
}

impl MatchFrameProgress {
    fn ready(&self) -> bool {
        self.requested.load(Ordering::Acquire) == self.finished.load(Ordering::Acquire)
    }
}

pub(crate) fn match_frame_ready(frames: Option<Res<MatchFrames>>) -> bool {
    frames.is_none_or(|frames| frames.0.ready())
}

fn begin_match_warmup(game: Res<Game>, frames: Res<MatchFrames>) {
    if game.0.time == 0.0 {
        frames.0.requested.fetch_add(1, Ordering::AcqRel);
    }
}

#[derive(Resource, Default)]
struct ExtractedMatch {
    generation: Option<u64>,
    scenes_ready: bool,
}

fn extract_match_warmup(
    mut commands: Commands,
    frames: Res<MatchFrames>,
    screen: Extract<Res<State<Screen>>>,
    scenes: Extract<Query<&InitialScene>>,
) {
    let pending = screen.get().match_is_live() && !frames.0.ready();
    commands.insert_resource(ExtractedMatch {
        generation: pending.then(|| frames.0.requested.load(Ordering::Acquire)),
        scenes_ready: pending && !scenes.is_empty() && scenes.iter().all(|scene| scene.ready),
    });
}

#[derive(Default)]
struct ReadyFrameSequence {
    generation: u64,
    consecutive: u8,
    submitted: bool,
}

impl ReadyFrameSequence {
    fn record(&mut self, generation: u64, ready: bool) -> bool {
        if self.generation != generation {
            *self = Self {
                generation,
                ..default()
            };
        }
        if self.submitted {
            return false;
        }
        if ready {
            self.consecutive += 1;
            self.submitted = self.consecutive == 3;
        } else {
            self.consecutive = 0;
        }
        self.submitted
    }
}

fn finish_match_warmup(
    extracted: Res<ExtractedMatch>,
    frames: Res<MatchFrames>,
    pipelines: Res<PipelineCache>,
    queue: Res<RenderQueue>,
    views: Query<(&ExtractedCamera, &ViewTarget)>,
    mut sequence: Local<ReadyFrameSequence>,
) {
    let Some(generation) = extracted.generation else {
        return;
    };
    let rendered = extracted.scenes_ready
        && pipelines.waiting_pipelines().next().is_none()
        && views.iter().any(|(camera, view)| {
            matches!(camera.target, Some(NormalizedRenderTarget::Window(_))) && view.needs_present()
        });
    if sequence.record(generation, rendered) {
        let progress = frames.0.clone();
        queue.on_submitted_work_done(move || {
            progress.finished.fetch_max(generation, Ordering::Release);
            info!(name: "client.view_ready", "Gameplay view ready after three rendered frames");
        });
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
    fn startup_window_stays_hidden_until_a_render_submission_completes() {
        let mut app = App::new();
        let startup = StartupFrame::default();
        app.insert_resource(startup.clone())
            .add_systems(Update, reveal_startup_window);
        let window = app
            .world_mut()
            .spawn((
                Window {
                    visible: false,
                    ..default()
                },
                bevy::window::PrimaryWindow,
            ))
            .id();
        app.update();
        assert!(!app.world().get::<Window>(window).unwrap().visible);
        startup.0.submitted.store(true, Ordering::Release);
        app.update();
        assert!(!app.world().get::<Window>(window).unwrap().visible);
        startup.0.finished.store(true, Ordering::Release);
        app.update();
        assert!(app.world().get::<Window>(window).unwrap().visible);
    }

    #[test]
    fn match_waits_for_three_complete_frames_and_gpu_completion() {
        let mut sequence = ReadyFrameSequence::default();
        assert!(!sequence.record(1, true));
        assert!(!sequence.record(1, false));
        assert!(!sequence.record(1, true));
        assert!(!sequence.record(1, true));
        assert!(sequence.record(1, true));
        assert!(!sequence.record(1, true));
        let progress = MatchFrameProgress::default();
        progress.requested.store(1, Ordering::Release);
        assert!(!progress.ready());
        progress.finished.store(1, Ordering::Release);
        assert!(progress.ready());
        progress.requested.store(2, Ordering::Release);
        assert!(!progress.ready());
        assert!(!sequence.record(2, true));
    }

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
