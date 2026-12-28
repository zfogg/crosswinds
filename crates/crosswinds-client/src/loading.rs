use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering},
    },
    time::{Instant, SystemTime},
};

use bevy::{
    asset::{LoadState, RecursiveDependencyLoadState},
    camera::NormalizedRenderTarget,
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        camera::ExtractedCamera,
        render_resource::{CachedPipelineState, PipelineCache, PipelineDescriptor},
        renderer::RenderQueue,
        view::ViewTarget,
    },
    shader::{Shader, ShaderCacheError},
    world_serialization::WorldInstanceReady,
};
use clap::error::ErrorKind;
use crosswinds_sim::HeroId;
use gotel::opentelemetry::{Context, KeyValue, metrics::Histogram, trace::SpanKind};

use crate::{
    Game,
    art_textures::{PendingModelMips, PropTextures},
    delivery_banner_visual::{self, DeliveryMaterial},
    loading_scene,
    menu::{LiveMatch, Screen},
    ocean_fft::{OceanField, OceanPipeline},
    passive_effects::{self, AnchorSlamMaterial},
    scenery,
    shoreline::CoastlineBuilder,
    status_visual::{self, ShieldMaterial},
    storm_bridge::{self, BridgeMaterial},
    ultimate_visual::{self, SigilMaterial},
    water::{self, Sea},
    world::{self, WorldMapParents},
    zone_visual::{self, ZoneMaterial},
};

const WARMUP_SPAN: &str = "loading.shader_warmup";
const WARMUP_STAGE_SPAN: &str = "loading.shader_warmup.stage";
const COASTLINE_ISLANDS_PER_FRAME: usize = 4;
const STARTUP_PIPELINE_WAIT_CAP_FRAMES: u8 = 12;

/// Required Crosswinds shaders mapped to the warmup stage that owns them.
pub(crate) const REQUIRED_STAGE_SHADERS: &[(WarmupStage, &str)] = &[
    (WarmupStage::OceanSpectrum, "shaders/ocean_spectrum.wesl"),
    (WarmupStage::OceanSpectrum, "shaders/ocean_stockham.wesl"),
    (WarmupStage::GaleWater, "shaders/gale_water.wesl"),
    (WarmupStage::StormBridge, "shaders/storm_bridge.wesl"),
    (WarmupStage::CombatShaders, "shaders/anchor_slam.wesl"),
    (WarmupStage::CombatShaders, "shaders/ione_zone.wesl"),
    (WarmupStage::AuraShaders, "shaders/hero_shield.wesl"),
    (WarmupStage::AuraShaders, "shaders/grand_opening.wesl"),
    (WarmupStage::UltimateSigils, "shaders/ultimate_sigil.wesl"),
];

pub(crate) struct LoadGaleReach;

impl Plugin for LoadGaleReach {
    fn build(&self, app: &mut App) {
        let warmup = Warmup::default();
        let match_frames = MatchFrames::default();
        let startup_frame = StartupFrame::default();
        app.insert_resource(warmup.clone())
            .insert_resource(match_frames.clone())
            .insert_resource(startup_frame.clone())
            .insert_resource(StartupClock(Instant::now()))
            .init_resource::<WarmupTracker>()
            .init_resource::<WarmupTelemetry>()
            .add_systems(Update, reveal_startup_window)
            .add_systems(OnEnter(LiveMatch), begin_match_warmup)
            .add_systems(
                OnExit(Screen::Loading),
                (cleanup_warmup_probes, world::attach_prepared_storm_sky),
            )
            .add_systems(
                Update,
                (advance_warmup_stages, tick_loading_preview, finish_loading)
                    .chain()
                    .run_if(in_state(Screen::Loading)),
            );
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

/// Marker for tiny occluded probe meshes spawned briefly during `Screen::Loading`
/// so Bevy's `PipelineCache` compiles every custom WESL shader incrementally
/// before gameplay begins.
#[derive(Component)]
pub(crate) struct WarmupProbe;

/// Ordered incremental warmup stages executed across frames while the animated
/// 3D loading scene plays.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum WarmupStage {
    #[default]
    HeroRigs = 0,
    OceanSpectrum = 1,
    GaleWater = 2,
    StormBridge = 3,
    CombatShaders = 4,
    AuraShaders = 5,
    UltimateSigils = 6,
    CoastlineAndMaps = 7,
}

impl WarmupStage {
    pub(crate) const COUNT: usize = 8;

    pub(crate) const ALL: [Self; Self::COUNT] = [
        Self::HeroRigs,
        Self::OceanSpectrum,
        Self::GaleWater,
        Self::StormBridge,
        Self::CombatShaders,
        Self::AuraShaders,
        Self::UltimateSigils,
        Self::CoastlineAndMaps,
    ];

    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    pub(crate) const fn from_index(index: usize) -> Self {
        match index {
            0 => Self::HeroRigs,
            1 => Self::OceanSpectrum,
            2 => Self::GaleWater,
            3 => Self::StormBridge,
            4 => Self::CombatShaders,
            5 => Self::AuraShaders,
            6 => Self::UltimateSigils,
            _ => Self::CoastlineAndMaps,
        }
    }

    pub(crate) const fn next(self) -> Option<Self> {
        match self {
            Self::HeroRigs => Some(Self::OceanSpectrum),
            Self::OceanSpectrum => Some(Self::GaleWater),
            Self::GaleWater => Some(Self::StormBridge),
            Self::StormBridge => Some(Self::CombatShaders),
            Self::CombatShaders => Some(Self::AuraShaders),
            Self::AuraShaders => Some(Self::UltimateSigils),
            Self::UltimateSigils => Some(Self::CoastlineAndMaps),
            Self::CoastlineAndMaps => None,
        }
    }

    pub(crate) const fn slug(self) -> &'static str {
        match self {
            Self::HeroRigs => "hero_rigs",
            Self::OceanSpectrum => "ocean_spectrum",
            Self::GaleWater => "gale_water",
            Self::StormBridge => "storm_bridge",
            Self::CombatShaders => "combat_shaders",
            Self::AuraShaders => "aura_shaders",
            Self::UltimateSigils => "ultimate_sigils",
            Self::CoastlineAndMaps => "coastline_maps",
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::HeroRigs => "Awakening Articulated Hero Rigs",
            Self::OceanSpectrum => "Calibrating Ocean Spectrum",
            Self::GaleWater => "Compiling Gale Water Surface",
            Self::StormBridge => "Forging Storm Bridge Links",
            Self::CombatShaders => "Igniting Anchor Slam & Storm Zones",
            Self::AuraShaders => "Weaving Hero Shields & Banners",
            Self::UltimateSigils => "Etching Ultimate Sigils",
            Self::CoastlineAndMaps => "Charting Gale Reach & The Bellring",
        }
    }

    pub(crate) const fn detail(self) -> &'static str {
        match self {
            Self::HeroRigs => "Brann, Sable, Ione, Pip & Kestral models",
            Self::OceanSpectrum => "ocean_spectrum & Stockham FFT compute shaders",
            Self::GaleWater => "gale_water surface shader & spectral sea mesh",
            Self::StormBridge => "storm_bridge shader & harbor structures",
            Self::CombatShaders => "anchor_slam & ione_zone combat shaders",
            Self::AuraShaders => "hero_shield & grand_opening shaders",
            Self::UltimateSigils => "ultimate_sigil shader & storm skybox",
            Self::CoastlineAndMaps => "Coastline islands & battleground maps",
        }
    }

    pub(crate) const fn short_tag(self) -> &'static str {
        match self {
            Self::HeroRigs => "RIGS",
            Self::OceanSpectrum => "FFT",
            Self::GaleWater => "SEA",
            Self::StormBridge => "BRIDGE",
            Self::CombatShaders => "COMBAT",
            Self::AuraShaders => "AURAS",
            Self::UltimateSigils => "SIGILS",
            Self::CoastlineAndMaps => "COAST",
        }
    }

    pub(crate) const fn has_required_shaders(self) -> bool {
        matches!(
            self,
            Self::OceanSpectrum
                | Self::GaleWater
                | Self::StormBridge
                | Self::CombatShaders
                | Self::AuraShaders
                | Self::UltimateSigils
        )
    }

    fn required_shader_mask(self) -> u16 {
        let mut mask = 0_u16;
        for (bit, &(stage, _)) in REQUIRED_STAGE_SHADERS.iter().enumerate() {
            if stage == self {
                mask |= 1_u16 << bit;
            }
        }
        mask
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StageStatus {
    Pending,
    Active,
    Complete,
    Error,
}

/// Three-way classification of a Bevy `CachedPipelineState`.
///
/// Bevy's `PipelineCache::process_pipeline` removes permanently failed shaders
/// (`ProcessShaderError` / `CreateShaderModule`) from `waiting_pipelines()`, so
/// checking `waiting_pipelines()` alone cannot distinguish success from failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PipelineStatus {
    Pending,
    Ready,
    Error,
}

/// Classifies a Bevy `CachedPipelineState` into `Ready`, `Pending`, or permanent `Error`.
pub(crate) fn classify_pipeline_state(state: &CachedPipelineState) -> PipelineStatus {
    match state {
        CachedPipelineState::Ok(_) => PipelineStatus::Ready,
        CachedPipelineState::Queued | CachedPipelineState::Creating(_) => PipelineStatus::Pending,
        CachedPipelineState::Err(
            ShaderCacheError::ShaderNotLoaded(_) | ShaderCacheError::ShaderImportNotYetAvailable,
        ) => PipelineStatus::Pending,
        CachedPipelineState::Err(
            ShaderCacheError::ProcessShaderError(_) | ShaderCacheError::CreateShaderModule(_),
        ) => PipelineStatus::Error,
    }
}

const STAGE_HEALTH_UNSEEN: u8 = 0;
const STAGE_HEALTH_PENDING: u8 = 1;
const STAGE_HEALTH_READY: u8 = 2;
const STAGE_HEALTH_ERROR: u8 = 3;
const NO_STAGE: u8 = u8::MAX;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct PipelineAudit {
    pub(crate) total_pipelines: usize,
    pub(crate) ready_pipelines: usize,
    pub(crate) pending_pipelines: usize,
    pub(crate) errored_pipelines: usize,
    pub(crate) stage_health: [u8; WarmupStage::COUNT],
    pub(crate) first_errored_stage: Option<WarmupStage>,
}

impl PipelineAudit {
    pub(crate) fn all_ok(&self) -> bool {
        self.pending_pipelines == 0 && self.errored_pipelines == 0
    }

    pub(crate) fn required_stages_ready(&self) -> bool {
        self.all_ok()
            && WarmupStage::ALL
                .into_iter()
                .filter(|stage| stage.has_required_shaders())
                .all(|stage| self.stage_health[stage.index()] == STAGE_HEALTH_READY)
    }

    pub(crate) fn from_entries(
        entries: impl IntoIterator<Item = (Option<usize>, PipelineStatus)>,
        waiting_count: usize,
        active_stage: WarmupStage,
    ) -> Self {
        let mut audit = Self::default();
        let mut seen_mask = 0_u16;
        let mut ready_mask = 0_u16;
        let mut pending_mask = 0_u16;
        let mut error_mask = 0_u16;

        for (shader_index, status) in entries {
            audit.total_pipelines += 1;
            match status {
                PipelineStatus::Ready => audit.ready_pipelines += 1,
                PipelineStatus::Pending => audit.pending_pipelines += 1,
                PipelineStatus::Error => audit.errored_pipelines += 1,
            }
            if let Some(shader_idx) = shader_index
                && let Some(&(stage, _)) = REQUIRED_STAGE_SHADERS.get(shader_idx)
            {
                let bit = 1_u16 << shader_idx;
                seen_mask |= bit;
                match status {
                    PipelineStatus::Ready => ready_mask |= bit,
                    PipelineStatus::Pending => pending_mask |= bit,
                    PipelineStatus::Error => {
                        error_mask |= bit;
                        if audit.first_errored_stage.is_none() {
                            audit.first_errored_stage = Some(stage);
                        }
                    }
                }
            }
        }

        // Preserve any pipelines queued in `new_pipelines` or `waiting_pipelines`
        // that haven't been moved into `pipelines` yet.
        audit.pending_pipelines = audit.pending_pipelines.max(waiting_count);

        for stage in WarmupStage::ALL {
            let idx = stage.index();
            let req = stage.required_shader_mask();
            if req == 0 {
                audit.stage_health[idx] = STAGE_HEALTH_UNSEEN;
                continue;
            }
            audit.stage_health[idx] = if (error_mask & req) != 0 {
                STAGE_HEALTH_ERROR
            } else if (pending_mask & req) != 0 {
                STAGE_HEALTH_PENDING
            } else if (ready_mask & req) == req {
                STAGE_HEALTH_READY
            } else if (seen_mask & req) != 0 {
                STAGE_HEALTH_PENDING
            } else {
                STAGE_HEALTH_UNSEEN
            };
        }

        if audit.errored_pipelines > 0 && audit.first_errored_stage.is_none() {
            audit.first_errored_stage = Some(active_stage);
            audit.stage_health[active_stage.index()] = STAGE_HEALTH_ERROR;
        }

        audit
    }
}

fn required_shader_index(path: &str) -> Option<usize> {
    let normalized = path.replace('\\', "/");
    REQUIRED_STAGE_SHADERS
        .iter()
        .position(|&(_, suffix)| normalized.ends_with(suffix))
}

fn descriptor_shader_handles(descriptor: &PipelineDescriptor) -> Vec<&Handle<Shader>> {
    let mut handles = Vec::with_capacity(3);
    match descriptor {
        PipelineDescriptor::RenderPipelineDescriptor(desc) => {
            handles.push(&desc.vertex.shader);
            if let Some(fragment) = &desc.fragment {
                handles.push(&fragment.shader);
            }
        }
        PipelineDescriptor::ComputePipelineDescriptor(desc) => {
            handles.push(&desc.shader);
        }
        PipelineDescriptor::MeshPipelineDescriptor(desc) => {
            if let Some(task) = &desc.task {
                handles.push(&task.shader);
            }
            handles.push(&desc.mesh.shader);
            if let Some(fragment) = &desc.fragment {
                handles.push(&fragment.shader);
            }
        }
    }
    handles
}

fn audit_pipeline_cache(
    pipelines: &PipelineCache,
    ocean: Option<&OceanPipeline>,
    active_stage: WarmupStage,
) -> PipelineAudit {
    let mut entries = Vec::new();
    let mut ocean_ids = [usize::MAX; 3];
    // `OceanPipeline::compute_pipeline_ids()` order: [evolve (ocean_spectrum), horizontal (stockham), vertical (stockham)].
    const OCEAN_SHADER_INDICES: [usize; 3] = [0, 1, 1];
    if let Some(ocean) = ocean {
        for ((slot, id), shader_idx) in ocean_ids
            .iter_mut()
            .zip(ocean.compute_pipeline_ids())
            .zip(OCEAN_SHADER_INDICES)
        {
            *slot = id.id();
            let status = classify_pipeline_state(pipelines.get_compute_pipeline_state(id));
            entries.push((Some(shader_idx), status));
        }
    }

    for (id, cached) in pipelines.pipelines().enumerate() {
        if ocean_ids.contains(&id) {
            continue;
        }
        let status = classify_pipeline_state(&cached.state);
        let mut matched_shader = None;
        for handle in descriptor_shader_handles(&cached.descriptor) {
            if let Some(path) = handle.path()
                && let Some(idx) = required_shader_index(&path.path().to_string_lossy())
            {
                matched_shader = Some(idx);
                break;
            }
        }
        entries.push((matched_shader, status));
    }

    let waiting_count = pipelines.waiting_pipelines().count();
    PipelineAudit::from_entries(entries, waiting_count, active_stage)
}

/// Main-world state machine driving incremental shader compilation and asset
/// setup during `Screen::Loading`.
#[derive(Resource, Debug)]
pub(crate) struct WarmupTracker {
    pub(crate) stage: WarmupStage,
    pub(crate) stage_dispatched: bool,
    pub(crate) stage_start_render_frame: u64,
    pub(crate) stage_main_frames: u8,
    pub(crate) completed_stages: usize,
    pub(crate) all_done: bool,
    pub(crate) failed_stage: Option<WarmupStage>,
    pub(crate) waiting_pipelines: usize,
    pub(crate) ready_pipelines: usize,
    pub(crate) errored_pipelines: usize,
    pub(crate) peak_waiting_pipelines: usize,
    pub(crate) coastline_progress: f32,
    pub(crate) scenes_ready: usize,
    pub(crate) scenes_total: usize,
    pub(crate) startup_wait_frames: u8,
}

impl Default for WarmupTracker {
    fn default() -> Self {
        Self {
            stage: WarmupStage::HeroRigs,
            stage_dispatched: false,
            stage_start_render_frame: 0,
            stage_main_frames: 0,
            completed_stages: 0,
            all_done: false,
            failed_stage: None,
            waiting_pipelines: 0,
            ready_pipelines: 0,
            errored_pipelines: 0,
            peak_waiting_pipelines: 0,
            coastline_progress: 0.0,
            scenes_ready: 0,
            scenes_total: 0,
            startup_wait_frames: 0,
        }
    }
}

impl WarmupTracker {
    pub(crate) fn has_error(&self) -> bool {
        self.failed_stage.is_some() || self.errored_pipelines > 0
    }

    pub(crate) fn stage_status(&self, stage: WarmupStage) -> StageStatus {
        if self.failed_stage == Some(stage) {
            StageStatus::Error
        } else if self.all_done || stage.index() < self.completed_stages {
            StageStatus::Complete
        } else if stage == self.stage {
            if self.has_error() {
                StageStatus::Error
            } else {
                StageStatus::Active
            }
        } else {
            StageStatus::Pending
        }
    }

    pub(crate) fn progress_fraction(&self) -> f32 {
        if self.has_error() {
            let cap = (self.completed_stages as f32 + 0.5) / WarmupStage::COUNT as f32;
            return cap.clamp(0.05, 0.95);
        }
        if self.all_done {
            return 1.0;
        }
        let base = self.completed_stages as f32;
        let intra = match self.stage {
            WarmupStage::HeroRigs if self.scenes_total > 0 => {
                (self.scenes_ready as f32 / self.scenes_total as f32) * 0.85
            }
            WarmupStage::CoastlineAndMaps => {
                let scene_ratio = if self.scenes_total > 0 {
                    self.scenes_ready as f32 / self.scenes_total as f32
                } else {
                    0.0
                };
                (self.coastline_progress * 0.55 + scene_ratio * 0.35).clamp(0.0, 0.92)
            }
            _ => {
                if !self.stage_dispatched {
                    0.10
                } else if self.waiting_pipelines > 0 {
                    0.50
                } else {
                    0.85
                }
            }
        };
        ((base + intra) / WarmupStage::COUNT as f32).clamp(0.0, 0.99)
    }

    pub(crate) fn shader_counts(&self) -> (usize, usize) {
        (
            self.completed_stages.min(WarmupStage::COUNT),
            WarmupStage::COUNT,
        )
    }

    pub(crate) fn mark_stage_dispatched(&mut self, render_frame: u64) {
        self.stage_dispatched = true;
        self.stage_start_render_frame = render_frame;
        self.stage_main_frames = 0;
    }

    pub(crate) fn record_shader_error(&mut self, stage: WarmupStage, errored: usize) {
        self.failed_stage.get_or_insert(stage);
        self.errored_pipelines = self.errored_pipelines.max(errored.max(1));
        self.all_done = false;
    }

    /// Returns `Some(completed_stage)` if the current stage finished and transitioned.
    pub(crate) fn complete_current_stage(&mut self) -> Option<WarmupStage> {
        if self.all_done || self.has_error() {
            return None;
        }
        let finished = self.stage;
        self.completed_stages = (finished.index() + 1).min(WarmupStage::COUNT);
        self.stage_dispatched = false;
        self.stage_main_frames = 0;
        if let Some(next) = finished.next() {
            self.stage = next;
        } else {
            self.all_done = true;
        }
        Some(finished)
    }
}

/// Configuration & runtime state for `--loading-preview` so the loading screen
/// can be previewed and captured as a GIF/screenshot on demand even when driver
/// shader caches are warm.
#[derive(Resource, Clone, Debug, Default)]
pub(crate) struct LoadingPreview {
    pub(crate) enabled: bool,
    pub(crate) duration_seconds: Option<f32>,
    pub(crate) initial_hero: Option<HeroId>,
    pub(crate) exit_when_done: bool,
    pub(crate) elapsed: f32,
    pub(crate) dismissed: bool,
    pub(crate) recording_started: bool,
    pub(crate) exit_sent: bool,
}

impl LoadingPreview {
    pub(crate) fn from_args(args: &clap::ArgMatches) -> Result<Self, clap::Error> {
        let preview_seconds = args.get_one::<f64>("loading-preview").copied();
        let initial_hero = args
            .get_one::<String>("loading-preview-hero")
            .and_then(|slug| HeroId::from_slug(slug));
        let exit_when_done = args.get_flag("loading-preview-exit");
        if let Some(seconds) = preview_seconds
            && (!seconds.is_finite() || seconds < 0.0)
        {
            return Err(crate::screenshots::cli().error(
                ErrorKind::InvalidValue,
                "--loading-preview needs finite, non-negative seconds",
            ));
        }
        let enabled = preview_seconds.is_some() || initial_hero.is_some() || exit_when_done;
        let duration_seconds = match preview_seconds {
            Some(seconds) if seconds > 0.0 => Some(seconds as f32),
            _ if exit_when_done => Some(8.0),
            _ => None,
        };
        Ok(Self {
            enabled,
            duration_seconds,
            initial_hero,
            exit_when_done,
            elapsed: 0.0,
            dismissed: false,
            recording_started: false,
            exit_sent: false,
        })
    }

    pub(crate) fn active_on(&self, screen: Screen) -> bool {
        self.enabled && screen == Screen::Loading
    }

    pub(crate) fn should_hold(&self) -> bool {
        if !self.enabled || self.dismissed {
            return false;
        }
        match self.duration_seconds {
            Some(limit) => self.elapsed < limit,
            None => true,
        }
    }

    pub(crate) fn display_stage_status(
        &self,
        tracker: &WarmupTracker,
        stage: WarmupStage,
    ) -> StageStatus {
        // Real shader compilation failures always take precedence over preview pacing.
        if tracker.has_error() {
            return tracker.stage_status(stage);
        }
        if !self.enabled {
            return tracker.stage_status(stage);
        }
        let (progress, active_stage, completed, _) = self.display_state(tracker);
        if stage.index() < completed || progress >= 0.999 {
            StageStatus::Complete
        } else if stage == active_stage {
            StageStatus::Active
        } else {
            StageStatus::Pending
        }
    }

    /// Computes HUD display values `(progress 0..=1, active stage, completed count, total count)`.
    /// In preview mode, paces the progress bar smoothly across the preview cycle so
    /// shader-compilation UI animation stays lively even when pipelines are cached.
    pub(crate) fn display_state(
        &self,
        tracker: &WarmupTracker,
    ) -> (f32, WarmupStage, usize, usize) {
        if tracker.has_error() || !self.enabled {
            let (done, total) = tracker.shader_counts();
            let stage = tracker.failed_stage.unwrap_or(tracker.stage);
            return (tracker.progress_fraction(), stage, done, total);
        }
        let cycle = self.duration_seconds.unwrap_or(10.0).max(2.0);
        let progress = if self.duration_seconds.is_some() {
            (self.elapsed / cycle).clamp(0.0, 1.0)
        } else {
            let loop_len = cycle + 1.4;
            let phase = self.elapsed.rem_euclid(loop_len);
            (phase / cycle).clamp(0.0, 1.0)
        };
        let completed =
            ((progress * WarmupStage::COUNT as f32).floor() as usize).min(WarmupStage::COUNT);
        let active_index = completed.min(WarmupStage::COUNT - 1);
        (
            progress,
            WarmupStage::from_index(active_index),
            completed,
            WarmupStage::COUNT,
        )
    }
}

#[derive(Resource)]
struct StartupClock(Instant);

#[derive(Resource, Default)]
struct WarmupTelemetry {
    started_at: Option<Instant>,
    root_span: Option<gotel::process::Span>,
    stage_started_at: Option<Instant>,
    stage_span: Option<(WarmupStage, gotel::process::Span)>,
    finished: bool,
}

fn warmup_duration_histogram() -> Option<&'static Histogram<f64>> {
    static HIST: OnceLock<Option<Histogram<f64>>> = OnceLock::new();
    HIST.get_or_init(|| {
        gotel::process::meter("crosswinds").map(|meter| {
            meter
                .f64_histogram("loading.shader_warmup.duration")
                .with_unit("ms")
                .build()
        })
    })
    .as_ref()
}

fn stage_duration_histogram() -> Option<&'static Histogram<f64>> {
    static HIST: OnceLock<Option<Histogram<f64>>> = OnceLock::new();
    HIST.get_or_init(|| {
        gotel::process::meter("crosswinds").map(|meter| {
            meter
                .f64_histogram("loading.shader_warmup.stage.duration")
                .with_unit("ms")
                .build()
        })
    })
    .as_ref()
}

fn first_frame_histogram() -> Option<&'static Histogram<f64>> {
    static HIST: OnceLock<Option<Histogram<f64>>> = OnceLock::new();
    HIST.get_or_init(|| {
        gotel::process::meter("crosswinds").map(|meter| {
            meter
                .f64_histogram("loading.shader_warmup.first_frame")
                .with_unit("ms")
                .build()
        })
    })
    .as_ref()
}

impl WarmupTelemetry {
    fn ensure_started(&mut self, preview: bool) {
        if self.started_at.is_some() || self.finished {
            return;
        }
        self.started_at = Some(Instant::now());
        let span = gotel::process::Span::at(
            WARMUP_SPAN,
            SpanKind::Internal,
            &Context::current(),
            SystemTime::now(),
        );
        span.attribute("loading.preview", preview);
        self.root_span = Some(span);
    }

    fn begin_stage(&mut self, stage: WarmupStage, preview: bool) {
        self.ensure_started(preview);
        let parent = self
            .root_span
            .as_ref()
            .map(gotel::process::Span::context)
            .unwrap_or_else(Context::current);
        let span = gotel::process::Span::at(
            WARMUP_STAGE_SPAN,
            SpanKind::Internal,
            &parent,
            SystemTime::now(),
        );
        span.attribute("stage", stage.slug());
        self.stage_started_at = Some(Instant::now());
        self.stage_span = Some((stage, span));
    }

    fn finish_stage(&mut self, outcome: &'static str) {
        let elapsed_ms = self
            .stage_started_at
            .take()
            .map_or(0.0, |started| started.elapsed().as_secs_f64() * 1_000.0);
        if let Some((stage, span)) = self.stage_span.take() {
            if let Some(hist) = stage_duration_histogram() {
                hist.record(elapsed_ms, &[KeyValue::new("stage", stage.slug())]);
            }
            span.finish(outcome, None);
        }
    }

    fn finish(
        &mut self,
        outcome: &'static str,
        stages_completed: usize,
        peak_waiting_pipelines: usize,
        failed_stage: Option<WarmupStage>,
        preview: bool,
    ) {
        if self.finished {
            return;
        }
        self.finish_stage(outcome);
        self.finished = true;
        let duration_ms = self
            .started_at
            .take()
            .map_or(0.0, |started| started.elapsed().as_secs_f64() * 1_000.0);
        if let Some(hist) = warmup_duration_histogram() {
            hist.record(duration_ms, &[KeyValue::new("outcome", outcome)]);
        }
        if let Some(span) = self.root_span.take() {
            span.attribute("loading.stages_completed", stages_completed as i64);
            span.attribute(
                "loading.peak_waiting_pipelines",
                peak_waiting_pipelines as i64,
            );
            if let Some(failed) = failed_stage {
                span.attribute("loading.failed_stage", failed.slug());
            }
            let _guard = span.context().attach();
            info!(
                name: "loading.shader_warmup",
                {
                    outcome,
                    duration_ms,
                    stages = stages_completed as i64,
                    peak_waiting_pipelines = peak_waiting_pipelines as i64,
                    preview
                },
                "Shader warmup finished"
            );
            span.finish(outcome, None);
        }
    }
}

#[derive(Resource, Clone, Default)]
pub(crate) struct StartupFrame(Arc<StartupFrameProgress>);

impl StartupFrame {
    pub(crate) fn is_finished(&self) -> bool {
        self.0.finished.load(Ordering::Acquire)
    }
}

#[derive(Default)]
struct StartupFrameProgress {
    submitted: AtomicBool,
    finished: AtomicBool,
}

fn finish_startup_frame(
    startup: Res<StartupFrame>,
    pipelines: Res<PipelineCache>,
    ocean: Option<Res<OceanPipeline>>,
    queue: Res<RenderQueue>,
    views: Query<(&ExtractedCamera, &ViewTarget)>,
    mut waited_frames: Local<u8>,
) {
    if startup.0.submitted.load(Ordering::Acquire) {
        return;
    }
    let has_window = views.iter().any(|(camera, target)| {
        matches!(camera.target, Some(NormalizedRenderTarget::Window(_))) && target.needs_present()
    });
    if !has_window {
        return;
    }
    // Only wait for the lightweight loading-scene render pipelines (ignoring the
    // background OceanFft compute pipelines queued in RenderStartup) so frame 1
    // reveals immediately on a cold cache without a black flash.
    let ocean_ids: [usize; 3] = ocean.as_deref().map_or([usize::MAX; 3], |o| {
        o.compute_pipeline_ids().map(|id| id.id())
    });
    let loading_render_pending = pipelines
        .waiting_pipelines()
        .any(|id| !ocean_ids.contains(&id));
    if loading_render_pending && *waited_frames < STARTUP_PIPELINE_WAIT_CAP_FRAMES {
        *waited_frames += 1;
        return;
    }
    startup.0.submitted.store(true, Ordering::Release);
    let progress = startup.0.clone();
    queue.on_submitted_work_done(move || progress.finished.store(true, Ordering::Release));
}

fn reveal_startup_window(
    startup: Res<StartupFrame>,
    clock: Option<Res<StartupClock>>,
    mut revealed: Local<bool>,
    mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>,
) {
    if *revealed || !startup.0.finished.load(Ordering::Acquire) {
        return;
    }
    *revealed = true;
    for mut window in &mut windows {
        if !window.visible {
            window.visible = true;
            if let Some(clock) = &clock {
                let first_frame_ms = clock.0.elapsed().as_secs_f64() * 1_000.0;
                if let Some(hist) = first_frame_histogram() {
                    hist.record(first_frame_ms, &[]);
                }
                info!(
                    name: "loading.first_frame",
                    { first_frame_ms },
                    "Loading screen first frame presented"
                );
            }
            let span = gotel::process::Span::at(
                "window.presented",
                SpanKind::Internal,
                &Context::current(),
                SystemTime::now(),
            );
            span.finish("ready", None);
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
    ocean: Option<Res<OceanPipeline>>,
    queue: Res<RenderQueue>,
    views: Query<(&ExtractedCamera, &ViewTarget)>,
    mut sequence: Local<ReadyFrameSequence>,
) {
    let Some(generation) = extracted.generation else {
        return;
    };
    let audit = audit_pipeline_cache(&pipelines, ocean.as_deref(), WarmupStage::CoastlineAndMaps);
    let rendered = extracted.scenes_ready
        && audit.all_ok()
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

struct WarmupProgress {
    scenes_spawned: AtomicBool,
    gpu_fence_submitted: AtomicBool,
    pipelines_ready: AtomicBool,
    waiting_pipelines: AtomicUsize,
    ready_pipelines: AtomicUsize,
    errored_pipelines: AtomicUsize,
    peak_waiting_pipelines: AtomicUsize,
    render_frames: AtomicU64,
    active_stage: AtomicU8,
    first_errored_stage: AtomicU8,
    stage_health: [AtomicU8; WarmupStage::COUNT],
}

impl Default for WarmupProgress {
    fn default() -> Self {
        Self {
            scenes_spawned: AtomicBool::new(false),
            gpu_fence_submitted: AtomicBool::new(false),
            pipelines_ready: AtomicBool::new(false),
            waiting_pipelines: AtomicUsize::new(0),
            ready_pipelines: AtomicUsize::new(0),
            errored_pipelines: AtomicUsize::new(0),
            peak_waiting_pipelines: AtomicUsize::new(0),
            render_frames: AtomicU64::new(0),
            active_stage: AtomicU8::new(WarmupStage::HeroRigs.index() as u8),
            first_errored_stage: AtomicU8::new(NO_STAGE),
            stage_health: std::array::from_fn(|_| AtomicU8::new(STAGE_HEALTH_UNSEEN)),
        }
    }
}

impl WarmupProgress {
    fn publish_audit(&self, audit: &PipelineAudit) {
        self.waiting_pipelines
            .store(audit.pending_pipelines, Ordering::Release);
        self.ready_pipelines
            .store(audit.ready_pipelines, Ordering::Release);
        self.errored_pipelines
            .store(audit.errored_pipelines, Ordering::Release);
        self.peak_waiting_pipelines
            .fetch_max(audit.pending_pipelines, Ordering::AcqRel);
        for (slot, &health) in self.stage_health.iter().zip(&audit.stage_health) {
            slot.store(health, Ordering::Release);
        }
        if let Some(stage) = audit.first_errored_stage {
            let _ = self.first_errored_stage.compare_exchange(
                NO_STAGE,
                stage.index() as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
    }

    fn first_errored_stage(&self) -> Option<WarmupStage> {
        let raw = self.first_errored_stage.load(Ordering::Acquire);
        (raw != NO_STAGE).then(|| WarmupStage::from_index(raw as usize))
    }

    fn stage_health(&self, stage: WarmupStage) -> u8 {
        self.stage_health[stage.index()].load(Ordering::Acquire)
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct WarmupShaders<'w> {
    meshes: ResMut<'w, Assets<Mesh>>,
    standard: ResMut<'w, Assets<StandardMaterial>>,
    images: ResMut<'w, Assets<Image>>,
    sea: Option<ResMut<'w, Assets<Sea>>>,
    bridge: Option<ResMut<'w, Assets<BridgeMaterial>>>,
    anchor: Option<ResMut<'w, Assets<AnchorSlamMaterial>>>,
    zone: Option<ResMut<'w, Assets<ZoneMaterial>>>,
    shield: Option<ResMut<'w, Assets<ShieldMaterial>>>,
    delivery: Option<ResMut<'w, Assets<DeliveryMaterial>>>,
    sigil: Option<ResMut<'w, Assets<SigilMaterial>>>,
}

#[derive(bevy::ecs::system::SystemParam)]
struct WarmupWorldContext<'w> {
    assets: Res<'w, AssetServer>,
    startup: Res<'w, StartupFrame>,
    warmup: Res<'w, Warmup>,
    preview: Option<Res<'w, LoadingPreview>>,
    parents: Option<Res<'w, WorldMapParents>>,
    textures: Option<Res<'w, PropTextures>>,
    pending_mips: Option<Res<'w, PendingModelMips>>,
    ocean_field: Option<Res<'w, OceanField>>,
}

fn advance_warmup_stages(
    mut commands: Commands,
    ctx: WarmupWorldContext,
    mut tracker: ResMut<WarmupTracker>,
    mut telemetry: ResMut<WarmupTelemetry>,
    mut shaders: WarmupShaders,
    scenes: Query<&InitialScene>,
    probes: Query<Entity, With<WarmupProbe>>,
    mut coastline: Local<Option<CoastlineBuilder>>,
) {
    let preview_enabled = ctx.preview.as_ref().is_some_and(|preview| preview.enabled);
    telemetry.ensure_started(preview_enabled);

    let waiting = ctx.warmup.0.waiting_pipelines.load(Ordering::Acquire);
    let ready = ctx.warmup.0.ready_pipelines.load(Ordering::Acquire);
    let errored = ctx.warmup.0.errored_pipelines.load(Ordering::Acquire);
    let peak = ctx.warmup.0.peak_waiting_pipelines.load(Ordering::Acquire);
    let render_frame = ctx.warmup.0.render_frames.load(Ordering::Acquire);
    tracker.waiting_pipelines = waiting;
    tracker.ready_pipelines = ready;
    tracker.errored_pipelines = errored;
    tracker.peak_waiting_pipelines = tracker.peak_waiting_pipelines.max(peak);

    let mut ready_count = 0_usize;
    let mut total_count = 0_usize;
    for scene in &scenes {
        total_count += 1;
        if scene.ready {
            ready_count += 1;
        }
    }
    tracker.scenes_ready = ready_count;
    tracker.scenes_total = total_count;

    // Immediately halt progression if any required or compiled shader failed permanently.
    if errored > 0 || tracker.has_error() {
        let failed = ctx
            .warmup
            .0
            .first_errored_stage()
            .or(tracker.failed_stage)
            .unwrap_or(tracker.stage);
        let newly_failed = tracker.failed_stage.is_none();
        tracker.record_shader_error(failed, errored);
        if newly_failed {
            error!(
                "Shader compilation failed during loading stage '{}' ({errored} failed pipeline(s))",
                failed.label()
            );
            telemetry.finish(
                "shader_error",
                tracker.completed_stages,
                tracker.peak_waiting_pipelines,
                Some(failed),
                preview_enabled,
            );
        }
        return;
    }

    if tracker.all_done {
        return;
    }

    ctx.warmup
        .0
        .active_stage
        .store(tracker.stage.index() as u8, Ordering::Release);

    // Hold off heavy asset & shader warmup until the lightweight loading screen has
    // rendered and submitted its first frame. Only use the 4-frame fallback when no
    // RenderApp is running (`render_frame == 0`, e.g. headless unit tests) so cold-cache
    // frame 1 is never delayed by early heavy warmup work.
    if !ctx.startup.is_finished() && (render_frame > 0 || tracker.startup_wait_frames < 4) {
        tracker.startup_wait_frames += 1;
        return;
    }

    let probe_pos = loading_scene::WARMUP_PROBE_POSITION;

    if !tracker.stage_dispatched {
        telemetry.begin_stage(tracker.stage, preview_enabled);
        match tracker.stage {
            WarmupStage::HeroRigs => {}
            WarmupStage::OceanSpectrum => {
                water::init_ocean_spectrum(&mut commands, &mut shaders.images);
            }
            WarmupStage::GaleWater => {
                if let (Some(field), Some(sea_materials)) =
                    (ctx.ocean_field.as_deref(), shaders.sea.as_deref_mut())
                {
                    water::spawn_ocean_surface(
                        &mut commands,
                        &mut shaders.meshes,
                        sea_materials,
                        &mut shaders.images,
                        field,
                        probe_pos,
                    );
                }
            }
            WarmupStage::StormBridge => {
                if let Some(materials) = shaders.bridge.as_deref_mut() {
                    storm_bridge::spawn_warmup_probe(
                        &mut commands,
                        &mut shaders.meshes,
                        materials,
                        probe_pos,
                    );
                }
                if let (Some(parents), Some(textures)) =
                    (ctx.parents.as_deref(), ctx.textures.as_deref())
                {
                    world::build_props_stage(
                        &mut commands,
                        &mut shaders.meshes,
                        &mut shaders.standard,
                        textures,
                        *parents,
                    );
                }
            }
            WarmupStage::CombatShaders => {
                if let Some(materials) = shaders.anchor.as_deref_mut() {
                    passive_effects::spawn_warmup_probe(
                        &mut commands,
                        &mut shaders.meshes,
                        materials,
                        probe_pos,
                    );
                }
                if let Some(materials) = shaders.zone.as_deref_mut() {
                    zone_visual::spawn_warmup_probe(
                        &mut commands,
                        &mut shaders.meshes,
                        materials,
                        probe_pos,
                    );
                }
            }
            WarmupStage::AuraShaders => {
                if let Some(materials) = shaders.shield.as_deref_mut() {
                    status_visual::spawn_warmup_probe(
                        &mut commands,
                        &mut shaders.meshes,
                        materials,
                        probe_pos,
                    );
                }
                if let Some(materials) = shaders.delivery.as_deref_mut() {
                    delivery_banner_visual::spawn_warmup_probe(
                        &mut commands,
                        &mut shaders.meshes,
                        materials,
                        probe_pos,
                    );
                }
            }
            WarmupStage::UltimateSigils => {
                if let Some(materials) = shaders.sigil.as_deref_mut() {
                    ultimate_visual::spawn_warmup_probe(
                        &mut commands,
                        &mut shaders.meshes,
                        materials,
                        probe_pos,
                    );
                }
                world::prepare_storm_sky(&mut commands, &mut shaders.images);
            }
            WarmupStage::CoastlineAndMaps => {
                if let Some(parents) = ctx.parents.as_deref() {
                    world::build_foliage_and_coast_stage(
                        &mut commands,
                        &mut shaders.meshes,
                        &mut shaders.standard,
                        &mut shaders.images,
                        *parents,
                    );
                    *coastline = Some(CoastlineBuilder::new(
                        &mut shaders.standard,
                        parents.pairs(),
                    ));
                }
                scenery::spawn_environment_maps(&mut commands, &ctx.assets);
            }
        }
        tracker.mark_stage_dispatched(render_frame);
        return;
    }

    tracker.stage_main_frames = tracker.stage_main_frames.saturating_add(1);

    if tracker.stage == WarmupStage::CoastlineAndMaps
        && let Some(builder) = coastline.as_mut()
    {
        if !builder.is_complete() {
            builder.step(
                &mut commands,
                &mut shaders.meshes,
                COASTLINE_ISLANDS_PER_FRAME,
            );
        }
        tracker.coastline_progress = builder.progress();
    }

    let render_active = render_frame > 0;
    let render_observed = render_frame >= tracker.stage_start_render_frame.saturating_add(2)
        || (!render_active && tracker.stage_main_frames >= 2);
    let stage_pipeline_health = ctx.warmup.0.stage_health(tracker.stage);

    let stage_ready = match tracker.stage {
        WarmupStage::HeroRigs => total_count == 0 || ready_count == total_count,
        WarmupStage::OceanSpectrum
        | WarmupStage::GaleWater
        | WarmupStage::StormBridge
        | WarmupStage::CombatShaders
        | WarmupStage::AuraShaders
        | WarmupStage::UltimateSigils => {
            if render_active {
                render_observed
                    && waiting == 0
                    && errored == 0
                    && stage_pipeline_health == STAGE_HEALTH_READY
            } else {
                render_observed && waiting == 0 && errored == 0
            }
        }
        WarmupStage::CoastlineAndMaps => {
            let coast_done = coastline.as_ref().is_none_or(CoastlineBuilder::is_complete);
            let scenes_done = total_count > 0 && ready_count == total_count;
            let mips_done = ctx.pending_mips.as_ref().is_none_or(|mips| mips.0 == 0);
            coast_done
                && scenes_done
                && mips_done
                && render_observed
                && waiting == 0
                && errored == 0
        }
    };

    if stage_ready {
        debug!(
            stage = tracker.stage.slug(),
            waiting, ready, "Warmup stage complete"
        );
        for entity in &probes {
            commands.entity(entity).despawn();
        }
        if tracker.stage == WarmupStage::CoastlineAndMaps {
            *coastline = None;
            tracker.coastline_progress = 1.0;
        }
        telemetry.finish_stage("ready");
        tracker.complete_current_stage();
    }
}

fn cleanup_warmup_probes(mut commands: Commands, probes: Query<Entity, With<WarmupProbe>>) {
    for entity in &probes {
        commands.entity(entity).despawn();
    }
}

fn tick_loading_preview(
    time: Res<Time<Real>>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    startup: Res<StartupFrame>,
    capture: Option<Res<crate::screenshots::CapturePlan>>,
    mut recorder: Option<ResMut<crate::recording::Recorder>>,
    preview: Option<ResMut<LoadingPreview>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut preview) = preview else {
        return;
    };
    if !preview.enabled {
        return;
    }
    if startup.is_finished() || preview.elapsed > 0.0 {
        preview.elapsed += time.delta_secs().min(0.1);
    }
    if let Some(keys) = keys
        && (keys.just_pressed(KeyCode::Escape) || keys.just_pressed(KeyCode::Enter))
    {
        preview.dismissed = true;
    }
    if preview.exit_when_done && !preview.should_hold() && !preview.exit_sent {
        let screenshots_pending = capture
            .as_ref()
            .is_some_and(|plan| plan.has_pending_scheduled());
        if !screenshots_pending {
            if let Some(recorder) = recorder.as_mut() {
                recorder.preserve_scripted_exit();
            }
            preview.exit_sent = true;
            exit.write(AppExit::Success);
        }
    }
}

/// Drives scheduled `--gif` / `--mp4` recordings during `--loading-preview` at
/// the fixed 60 Hz capture cadence.
pub(crate) fn step_preview_recording(
    startup: Res<StartupFrame>,
    preview: Option<ResMut<LoadingPreview>>,
    recorder: Option<ResMut<crate::recording::Recorder>>,
) {
    let (Some(mut preview), Some(mut recorder)) = (preview, recorder) else {
        return;
    };
    if !preview.enabled || !startup.is_finished() {
        return;
    }
    let first = !preview.recording_started;
    preview.recording_started = true;
    recorder.after_tick(first, false);
}

fn finish_loading(
    assets: Res<AssetServer>,
    scenes: Query<(&WorldAssetRoot, &InitialScene)>,
    warmup: Res<Warmup>,
    tracker: Option<Res<WarmupTracker>>,
    preview: Option<Res<LoadingPreview>>,
    mut telemetry: Option<ResMut<WarmupTelemetry>>,
    mut next: ResMut<NextState<Screen>>,
) {
    let preview_enabled = preview.as_ref().is_some_and(|preview| preview.enabled);
    if warmup.0.errored_pipelines.load(Ordering::Acquire) > 0
        || tracker.as_ref().is_some_and(|tracker| tracker.has_error())
    {
        warmup.0.scenes_spawned.store(false, Ordering::Release);
        return;
    }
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
            if let Some(telemetry) = telemetry.as_mut() {
                let (completed, peak) = tracker.as_ref().map_or((0, 0), |tracker| {
                    (tracker.completed_stages, tracker.peak_waiting_pipelines)
                });
                telemetry.finish("failed", completed, peak, None, preview_enabled);
            }
            next.set(Screen::LoadFailed);
            return;
        }
    }
    let stages_done = tracker.as_ref().is_none_or(|tracker| tracker.all_done);
    warmup
        .0
        .scenes_spawned
        .store(all_spawned && stages_done, Ordering::Release);
    if all_spawned && stages_done && warmup.0.pipelines_ready.load(Ordering::Acquire) {
        if let Some(telemetry) = telemetry.as_mut() {
            let (completed, peak) = tracker.as_ref().map_or((WarmupStage::COUNT, 0), |tracker| {
                (tracker.completed_stages, tracker.peak_waiting_pipelines)
            });
            telemetry.finish(
                if preview_enabled { "preview" } else { "ready" },
                completed,
                peak,
                None,
                preview_enabled,
            );
        }
        if preview
            .as_ref()
            .is_some_and(|preview| preview.should_hold())
        {
            return;
        }
        if preview
            .as_ref()
            .is_some_and(|preview| preview.exit_when_done)
        {
            return;
        }
        next.set(Screen::Title);
    }
}

fn finish_warmup(
    warmup: Res<Warmup>,
    pipelines: Res<PipelineCache>,
    ocean: Option<Res<OceanPipeline>>,
    queue: Res<RenderQueue>,
    views: Query<(&ExtractedCamera, &ViewTarget)>,
    mut idle_frames: Local<u8>,
) {
    warmup.0.render_frames.fetch_add(1, Ordering::AcqRel);
    let active_stage =
        WarmupStage::from_index(warmup.0.active_stage.load(Ordering::Acquire) as usize);
    let audit = audit_pipeline_cache(&pipelines, ocean.as_deref(), active_stage);
    warmup.0.publish_audit(&audit);

    if warmup.0.pipelines_ready.load(Ordering::Relaxed)
        || warmup.0.gpu_fence_submitted.load(Ordering::Acquire)
    {
        return;
    }
    if !warmup.0.scenes_spawned.load(Ordering::Acquire) || !audit.required_stages_ready() {
        *idle_frames = 0;
        return;
    }
    let has_window = views.iter().any(|(camera, view)| {
        matches!(camera.target, Some(NormalizedRenderTarget::Window(_))) && view.needs_present()
    });
    if !has_window {
        *idle_frames = 0;
        return;
    }
    // Give newly spawned meshes another extraction and require a GPU frame fence
    // before transitioning out of the loading screen.
    *idle_frames += 1;
    if *idle_frames >= 2 {
        warmup.0.gpu_fence_submitted.store(true, Ordering::Release);
        let progress = warmup.0.clone();
        queue.on_submitted_work_done(move || {
            progress.pipelines_ready.store(true, Ordering::Release);
        });
    }
}

#[cfg(test)]
mod tests {
    use bevy::{
        asset::{AssetId, AssetPlugin},
        shader::ShaderCache,
        state::app::StatesPlugin,
    };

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

    #[test]
    fn warmup_tracker_progresses_monotonically_through_all_eight_stages() {
        let mut tracker = WarmupTracker::default();
        assert_eq!(tracker.stage, WarmupStage::HeroRigs);
        assert_eq!(tracker.shader_counts(), (0, WarmupStage::COUNT));
        assert_eq!(
            tracker.stage_status(WarmupStage::HeroRigs),
            StageStatus::Active
        );
        assert_eq!(
            tracker.stage_status(WarmupStage::OceanSpectrum),
            StageStatus::Pending
        );

        let mut last_progress = -1.0_f32;
        for expected in WarmupStage::ALL {
            assert_eq!(tracker.stage, expected);
            assert_eq!(tracker.stage_status(expected), StageStatus::Active);
            tracker.mark_stage_dispatched(expected.index() as u64 * 3);
            let p = tracker.progress_fraction();
            assert!(
                p >= last_progress && p < 1.0,
                "progress {p} regressed from {last_progress} at {expected:?}"
            );
            last_progress = p;
            let completed = tracker.complete_current_stage();
            assert_eq!(completed, Some(expected));
            assert_eq!(tracker.stage_status(expected), StageStatus::Complete);
        }
        assert!(tracker.all_done);
        assert_eq!(tracker.progress_fraction(), 1.0);
        assert_eq!(
            tracker.shader_counts(),
            (WarmupStage::COUNT, WarmupStage::COUNT)
        );
        assert_eq!(tracker.complete_current_stage(), None);
    }

    #[test]
    fn loading_preview_holds_and_paces_progress_for_capture() {
        let tracker = WarmupTracker {
            all_done: true,
            completed_stages: WarmupStage::COUNT,
            ..default()
        };
        let mut timed = LoadingPreview {
            enabled: true,
            duration_seconds: Some(8.0),
            ..default()
        };
        assert!(timed.should_hold());
        let (p0, stage0, done0, total0) = timed.display_state(&tracker);
        assert_eq!(p0, 0.0);
        assert_eq!(stage0, WarmupStage::HeroRigs);
        assert_eq!((done0, total0), (0, WarmupStage::COUNT));

        timed.elapsed = 4.0;
        let (p_mid, stage_mid, done_mid, _) = timed.display_state(&tracker);
        assert!((p_mid - 0.5).abs() < 0.001);
        assert_eq!(stage_mid, WarmupStage::CombatShaders);
        assert_eq!(done_mid, 4);
        assert!(timed.should_hold());

        timed.elapsed = 8.5;
        assert!(!timed.should_hold());
        let (p_end, _, done_end, _) = timed.display_state(&tracker);
        assert_eq!(p_end, 1.0);
        assert_eq!(done_end, WarmupStage::COUNT);

        let mut indefinite = LoadingPreview {
            enabled: true,
            duration_seconds: None,
            ..default()
        };
        assert!(indefinite.should_hold());
        indefinite.elapsed = 50.0;
        assert!(indefinite.should_hold());
        indefinite.dismissed = true;
        assert!(!indefinite.should_hold());
    }

    #[test]
    fn loading_preview_blocks_transition_to_title_until_finished() {
        let mut app = App::new();
        let warmup = Warmup::default();
        warmup.0.pipelines_ready.store(true, Ordering::Release);
        app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
            .init_state::<Screen>()
            .insert_resource(warmup.clone())
            .insert_resource(WarmupTracker {
                all_done: true,
                completed_stages: WarmupStage::COUNT,
                ..default()
            })
            .insert_resource(LoadingPreview {
                enabled: true,
                duration_seconds: Some(6.0),
                elapsed: 2.0,
                ..default()
            })
            .add_systems(Update, finish_loading.run_if(in_state(Screen::Loading)));
        app.world_mut().spawn((
            WorldAssetRoot(Handle::default()),
            InitialScene { ready: true },
        ));
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<Screen>>().get(),
            Screen::Loading
        );

        app.world_mut().resource_mut::<LoadingPreview>().elapsed = 6.5;
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<Screen>>().get(),
            Screen::Title
        );
    }

    #[test]
    fn invalid_shader_reports_error_instead_of_ready_even_when_waiting_queue_is_empty() {
        // Compile a deliberately invalid WESL shader through Bevy's real ShaderCache to
        // produce a genuine ProcessShaderError, then verify it is never mistaken for 100% ready
        // even after Bevy drops permanently failed pipelines from `waiting_pipelines()`.
        let mut shader_cache: ShaderCache<(), ()> = ShaderCache::new((), |_, _, _| Ok(()));
        let broken_id = AssetId::<Shader>::default();
        shader_cache.set_shader(
            broken_id,
            Shader::from_wesl(
                "fn broken_anchor_slam( {{{ invalid syntax",
                "embedded://shaders/anchor_slam.wesl",
            ),
        );
        let compile_err = shader_cache
            .get(0, broken_id, &[])
            .expect_err("invalid WESL shader must fail compilation");
        let failed_state = CachedPipelineState::Err(compile_err);
        assert_eq!(
            classify_pipeline_state(&failed_state),
            PipelineStatus::Error,
            "permanent ProcessShaderError must classify as Error"
        );
        assert_eq!(
            classify_pipeline_state(&CachedPipelineState::Err(
                ShaderCacheError::ShaderNotLoaded(broken_id)
            )),
            PipelineStatus::Pending,
            "transient ShaderNotLoaded must remain Pending"
        );

        // Simulate waiting_pipelines == 0 (Bevy removed the permanently failed pipeline from
        // waiting_pipelines) while all other required stages compiled cleanly.
        let mut entries: Vec<(Option<usize>, PipelineStatus)> = REQUIRED_STAGE_SHADERS
            .iter()
            .enumerate()
            .map(|(idx, &(_, path))| {
                let status = if path == "shaders/anchor_slam.wesl" {
                    classify_pipeline_state(&failed_state)
                } else {
                    PipelineStatus::Ready
                };
                (Some(idx), status)
            })
            .collect();
        entries.push((None, PipelineStatus::Ready));

        let audit = PipelineAudit::from_entries(entries, 0, WarmupStage::CombatShaders);
        assert_eq!(audit.pending_pipelines, 0);
        assert_eq!(audit.errored_pipelines, 1);
        assert_eq!(audit.first_errored_stage, Some(WarmupStage::CombatShaders));
        assert_eq!(
            audit.stage_health[WarmupStage::CombatShaders.index()],
            STAGE_HEALTH_ERROR
        );
        assert!(!audit.all_ok());
        assert!(!audit.required_stages_ready());

        // Feed the error audit through the real WarmupTracker & finish_loading ECS systems:
        // progress must stay below 100%, failed_stage must be surfaced, and Screen must stay Loading.
        let mut app = App::new();
        let warmup = Warmup::default();
        warmup.0.publish_audit(&audit);
        let startup = StartupFrame::default();
        startup.0.finished.store(true, Ordering::Release);

        app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
            .init_state::<Screen>()
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<Image>()
            .insert_resource(warmup.clone())
            .insert_resource(startup)
            .insert_resource(WarmupTracker {
                stage: WarmupStage::CombatShaders,
                completed_stages: WarmupStage::CombatShaders.index(),
                ..default()
            })
            .init_resource::<WarmupTelemetry>()
            .add_systems(
                Update,
                (advance_warmup_stages, finish_loading)
                    .chain()
                    .run_if(in_state(Screen::Loading)),
            );
        app.world_mut().spawn((
            WorldAssetRoot(Handle::default()),
            InitialScene { ready: true },
        ));

        app.update();
        app.update();

        let tracker = app.world().resource::<WarmupTracker>();
        assert!(tracker.has_error());
        assert_eq!(tracker.failed_stage, Some(WarmupStage::CombatShaders));
        assert_eq!(
            tracker.stage_status(WarmupStage::CombatShaders),
            StageStatus::Error
        );
        assert!(
            tracker.progress_fraction() < 1.0,
            "failed shader compilation must not report 100%, got {}",
            tracker.progress_fraction()
        );
        assert!(!tracker.all_done);
        assert!(!warmup.0.pipelines_ready.load(Ordering::Acquire));
        assert_eq!(
            *app.world().resource::<State<Screen>>().get(),
            Screen::Loading
        );

        // Even with preview mode enabled, real shader errors must surface instead of 100%.
        let preview = LoadingPreview {
            enabled: true,
            duration_seconds: Some(8.0),
            elapsed: 8.0,
            ..default()
        };
        let (pct, stage, _, _) = preview.display_state(tracker);
        assert!(pct < 1.0);
        assert_eq!(stage, WarmupStage::CombatShaders);
        assert_eq!(
            preview.display_stage_status(tracker, WarmupStage::CombatShaders),
            StageStatus::Error
        );
    }

    #[test]
    fn multi_shader_stage_requires_every_distinct_shader_entry_to_be_ready() {
        let anchor_idx = required_shader_index("embedded://shaders/anchor_slam.wesl").unwrap();
        // Two ready pipeline variants of `anchor_slam.wesl` must NOT satisfy `CombatShaders`
        // while its sibling shader `ione_zone.wesl` has not compiled yet.
        let audit = PipelineAudit::from_entries(
            [
                (Some(anchor_idx), PipelineStatus::Ready),
                (Some(anchor_idx), PipelineStatus::Ready),
            ],
            0,
            WarmupStage::CombatShaders,
        );
        assert_eq!(
            audit.stage_health[WarmupStage::CombatShaders.index()],
            STAGE_HEALTH_PENDING
        );
        assert!(!audit.required_stages_ready());

        // Once the sibling shader compiles too, the stage becomes ready.
        let ione_idx = required_shader_index("embedded://shaders/ione_zone.wesl").unwrap();
        let audit_complete = PipelineAudit::from_entries(
            [
                (Some(anchor_idx), PipelineStatus::Ready),
                (Some(ione_idx), PipelineStatus::Ready),
            ],
            0,
            WarmupStage::CombatShaders,
        );
        assert_eq!(
            audit_complete.stage_health[WarmupStage::CombatShaders.index()],
            STAGE_HEALTH_READY
        );
    }
}
