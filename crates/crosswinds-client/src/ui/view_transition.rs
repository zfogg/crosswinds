use std::{
    f32::consts::TAU,
    path::{Path, PathBuf},
};

use bevy::{
    asset::io::embedded::EmbeddedAssetRegistry,
    core_pipeline::{
        fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin},
        upscaling::upscaling,
    },
    ecs::{schedule::ScheduleConfigs, system::BoxedSystem},
    prelude::*,
    render::{extract_component::ExtractComponent, render_resource::ShaderType},
    shader::ShaderRef,
    state::state::StateTransitionSystems,
    ui::{UiSystems, UiTransform},
    ui_render::ui_pass,
};

use crate::menu::{DebugPage, Screen};

#[derive(Clone, Copy)]
struct Timing {
    exit: f32,
    black: f32,
    enter: f32,
}

impl Timing {
    const SCREEN: Self = Self {
        exit: 0.18,
        black: 0.06,
        enter: 0.26,
    };
    const MENU: Self = Self {
        exit: 0.07,
        black: 0.025,
        enter: 0.12,
    };
    const REDUCED: Self = Self {
        exit: 0.06,
        black: 0.025,
        enter: 0.09,
    };
}

/// A full turn is 1.0. Zero is right, and positive turns rotate toward up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SlideXyAligned(Vec2);

impl SlideXyAligned {
    pub(crate) fn from_turns(turns: f32) -> Self {
        let (y, x) = (turns.rem_euclid(1.0) * TAU).sin_cos();
        Self(Vec2::new(x, -y))
    }

    fn offset(self, amount: f32, size: Vec2) -> Vec2 {
        // Move along the same pixel-space angle at every aspect ratio. Exit as soon
        // as either axis has moved a full viewport, including diagonal directions.
        let uv_direction = self.0 / size.max(Vec2::ONE);
        uv_direction / uv_direction.abs().max_element() * amount
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ViewAnimation {
    FadeOutIn,
    SlideXyAligned(SlideXyAligned),
    FadeAndSlide(SlideXyAligned),
}

fn match_menu(screen: Screen) -> bool {
    matches!(
        screen,
        Screen::Playing
            | Screen::EscMenu
            | Screen::LeaveConfirm
            | Screen::MatchSettings(_)
            | Screen::Debug(crate::menu::DebugOrigin::Match, _)
    )
}

fn route(from: Screen, to: Screen) -> (ViewAnimation, Timing) {
    use Screen::*;
    let slide = |turns| ViewAnimation::SlideXyAligned(SlideXyAligned::from_turns(turns));
    let combo = |turns| ViewAnimation::FadeAndSlide(SlideXyAligned::from_turns(turns));
    let fade = ViewAnimation::FadeOutIn;
    match (from, to) {
        // Each destination reached directly from the title has its own entrance.
        (Title, Heroes) => (combo(0.5), Timing::SCREEN),
        (Title, CampaignQueue) => (combo(0.38), Timing::SCREEN),
        (Title, OnlineRoom) => (combo(0.62), Timing::SCREEN),
        (Title, Leaderboard(_)) => (combo(0.12), Timing::SCREEN),
        (Title, Social) => (combo(0.88), Timing::SCREEN),
        (Title, TitleSettings(_)) => (combo(0.25), Timing::SCREEN),
        (Title, Debug(crate::menu::DebugOrigin::Title, _)) => (combo(0.75), Timing::SCREEN),
        // Back goes right; deeper navigation goes left.
        (
            Heroes
            | CampaignQueue
            | OnlineRoom
            | Leaderboard(_)
            | Social
            | TitleSettings(_)
            | Debug(crate::menu::DebugOrigin::Title, _),
            Title,
        ) => (slide(0.0), Timing::SCREEN),
        (CampaignQueue, OnlineRoom) => (slide(0.5), Timing::SCREEN),
        (OnlineRoom, CampaignQueue) => (slide(0.0), Timing::SCREEN),
        (Results, CampaignQueue | Heroes) => (combo(0.5), Timing::SCREEN),
        (TitleSettings(a), TitleSettings(b)) => {
            (slide(if b > a { 0.5 } else { 0.0 }), Timing::MENU)
        }
        (Debug(origin, a), Debug(other, b)) if origin == other => (
            slide(if b == DebugPage::Home || a == DebugPage::Scripts {
                0.0
            } else {
                0.5
            }),
            Timing::MENU,
        ),
        _ => (fade, Timing::SCREEN),
    }
}

impl ViewAnimation {
    fn sample(self, amount: f32, entering: bool, viewport: Vec2) -> ViewFrame {
        let distance = if entering { -amount } else { amount };
        let offset = match self {
            Self::FadeOutIn => Vec2::ZERO,
            Self::SlideXyAligned(slide) | Self::FadeAndSlide(slide) => {
                slide.offset(distance, viewport)
            }
        };
        let fade = match self {
            Self::FadeOutIn | Self::FadeAndSlide(_) => amount,
            Self::SlideXyAligned(_) => 0.0,
        };
        ViewFrame { offset, fade }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Out,
    Black,
    In,
}

struct Active {
    target: Screen,
    animation: ViewAnimation,
    timing: Timing,
    phase: Phase,
    elapsed: f32,
}

#[derive(Clone, Copy)]
struct Destination {
    screen: Screen,
    reenter: bool,
}

#[derive(Default, Resource)]
pub(crate) struct ViewTransition {
    active: Option<Active>,
    queued: Option<Destination>,
}

impl ViewTransition {
    pub(crate) fn blocks_input(&self) -> bool {
        self.active.is_some()
    }

    fn request(&mut self, from: Screen, destination: Destination, reduced: bool) {
        let target = destination.screen;
        if from == target && !destination.reenter {
            return;
        }
        if let Some(active) = &mut self.active {
            if active.target == target {
                return;
            }
            // A new destination can replace an unseen one. Finish an entrance already on screen.
            if active.phase == Phase::In {
                self.queued = Some(destination);
            } else if active.target != Screen::Exiting {
                active.target = target;
                if active.phase == Phase::Black {
                    active.elapsed = 0.;
                }
            }
            return;
        }

        let (animation, timing) = if reduced {
            (ViewAnimation::FadeOutIn, Timing::REDUCED)
        } else {
            route(from, target)
        };
        self.active = Some(Active {
            target,
            animation,
            timing,
            phase: Phase::Out,
            elapsed: 0.0,
        });
    }

    fn advance(
        &mut self,
        dt: f32,
        screen: Screen,
        viewport: Vec2,
        ready: bool,
    ) -> (ViewFrame, Option<Screen>) {
        let Some(active) = &mut self.active else {
            return (
                if screen == Screen::Exiting {
                    ViewFrame::BLACK
                } else {
                    ViewFrame::default()
                },
                None,
            );
        };
        active.elapsed += dt.min(0.05);
        match active.phase {
            Phase::Out if active.elapsed >= active.timing.exit => {
                active.phase = Phase::Black;
                active.elapsed = 0.0;
                (ViewFrame::BLACK, Some(active.target))
            }
            Phase::Out => {
                let progress = active.elapsed / active.timing.exit;
                (
                    active
                        .animation
                        .sample(exit_amount(progress), false, viewport),
                    None,
                )
            }
            Phase::Black => {
                if screen == active.target && ready && active.elapsed >= active.timing.black {
                    if screen == Screen::Exiting {
                        self.active = None;
                        self.queued = None;
                    } else {
                        active.phase = Phase::In;
                        active.elapsed = 0.0;
                    }
                } else if screen != active.target {
                    return (ViewFrame::BLACK, Some(active.target));
                }
                (ViewFrame::BLACK, None)
            }
            Phase::In if active.elapsed >= active.timing.enter => {
                self.active = None;
                (ViewFrame::default(), None)
            }
            Phase::In => {
                let progress = active.elapsed / active.timing.enter;
                (
                    active
                        .animation
                        .sample(enter_amount(progress), true, viewport),
                    None,
                )
            }
        }
    }
}

fn exit_amount(progress: f32) -> f32 {
    progress.powi(2)
}

fn enter_amount(progress: f32) -> f32 {
    (1.0 - progress).powi(3)
}

/// A local slide uses the same direction and easing as screen changes. It leaves the world visible.
#[derive(Component)]
#[require(UiTransform, Visibility)]
pub(crate) struct PanelMotion {
    slide: SlideXyAligned,
    position: f32,
    open: bool,
    stage: Option<u8>,
    persistent: bool,
}

impl PanelMotion {
    pub(crate) fn overlay(turns: f32) -> Self {
        Self {
            slide: SlideXyAligned::from_turns(turns),
            position: 0.,
            open: false,
            stage: None,
            persistent: false,
        }
    }

    pub(crate) fn staged(turns: f32) -> Self {
        Self {
            position: 1.,
            open: true,
            persistent: true,
            ..Self::overlay(turns)
        }
    }

    pub(crate) fn set_open(&mut self, open: bool, visibility: &mut Visibility) {
        self.open = open;
        *visibility = if open || self.position > 0. {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }

    pub(crate) fn set_stage(&mut self, stage: u8) {
        if self
            .stage
            .replace(stage)
            .is_some_and(|previous| previous != stage)
        {
            self.position = 0.;
        }
    }

    fn advance(&mut self, delta: f32, settle: bool) -> f32 {
        let target = if self.open { 1. } else { 0. };
        if settle {
            self.position = target;
        } else if self.open {
            self.position = (self.position + delta / 0.18).min(target);
        } else {
            self.position = (self.position - delta / 0.12).max(target);
        }
        if self.persistent {
            enter_amount(self.position)
        } else {
            // The same curve in both directions avoids jumping if a held overlay reverses.
            exit_amount(1. - self.position)
        }
    }
}

fn animate_panels(
    time: Res<Time<Real>>,
    transition: Res<ViewTransition>,
    settings: Option<Res<crate::settings::ClientSettings>>,
    screen: Res<State<Screen>>,
    mut panels: Query<(&mut PanelMotion, &mut UiTransform, &mut Visibility)>,
) {
    let reduced = settings.is_some_and(|settings| settings.values().reduced_motion);
    for (mut panel, mut transform, mut visibility) in &mut panels {
        let amount = panel.advance(
            time.delta_secs().min(0.05),
            reduced || transition.blocks_input() || match_menu(*screen.get()),
        );
        let offset = -panel.slide.0 * amount;
        let next = if panel.persistent {
            UiTransform::from_xy(Val::Px(18. * offset.x), Val::Px(18. * offset.y))
        } else {
            visibility.set_if_neq(if panel.open || panel.position > 0. {
                Visibility::Visible
            } else {
                Visibility::Hidden
            });
            UiTransform::from_xy(Val::Percent(125. * offset.x), Val::Percent(125. * offset.y))
        };
        transform.set_if_neq(next);
    }
}

#[derive(Clone, Copy, Component, Debug, Default, ExtractComponent, PartialEq, ShaderType)]
#[extract_app(bevy::render::RenderApp)]
pub(crate) struct ViewFrame {
    offset: Vec2,
    fade: f32,
}

impl ViewFrame {
    const BLACK: Self = Self {
        offset: Vec2::ZERO,
        fade: 1.0,
    };
}

impl FullscreenMaterial for ViewFrame {
    fn fragment_shader() -> ShaderRef {
        "embedded://shaders/view_transition.wgsl".into()
    }

    fn schedule_configs(system: ScheduleConfigs<BoxedSystem>) -> ScheduleConfigs<BoxedSystem> {
        system.after(ui_pass).before(upscaling)
    }
}

pub(crate) struct ViewTransitions;

impl Plugin for ViewTransitions {
    fn build(&self, app: &mut App) {
        app.init_resource::<ViewTransition>();
        if app.get_sub_app(bevy::render::RenderApp).is_some() {
            app.add_systems(
                StateTransition,
                animate.before(StateTransitionSystems::DependentTransitions),
            );
            app.add_systems(PostUpdate, animate_panels.before(UiSystems::Layout));
            app.world()
                .resource::<EmbeddedAssetRegistry>()
                .insert_asset(
                    PathBuf::new(),
                    Path::new("shaders/view_transition.wgsl"),
                    include_bytes!("../../../../assets/shaders/view_transition.wgsl").as_slice(),
                );
            app.add_plugins(FullscreenMaterialPlugin::<ViewFrame>::default());
        }
    }
}

fn record_transition(mode: &'static str) {
    use gotel::opentelemetry::{Context, trace::SpanKind};
    let span = gotel::process::Span::at(
        "screen.transition",
        SpanKind::Internal,
        &Context::current(),
        std::time::SystemTime::now(),
    );
    span.attribute("transition.mode", mode);
    span.finish("requested", None);
}

/// All normal `NextState<Screen>` writes pass here before Bevy runs its state schedules.
/// Route handlers never need to know how the change will be presented.
fn animate(
    mut transition: ResMut<ViewTransition>,
    mut next: ResMut<NextState<Screen>>,
    screen: Res<State<Screen>>,
    time: Res<Time<Real>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut views: Query<&mut ViewFrame>,
    settings: Option<Res<crate::settings::ClientSettings>>,
    input: Option<ResMut<crate::PlayerInput>>,
    frames: Option<Res<crate::loading::MatchFrames>>,
) {
    let size = window.single().map_or(Vec2::ONE, |window| {
        Vec2::new(
            window.physical_width() as f32,
            window.physical_height() as f32,
        )
    });
    let current = *screen.get();
    let reduced = settings.is_some_and(|settings| settings.values().reduced_motion);
    let was_active = transition.blocks_input();
    if !was_active && let Some(destination) = transition.queued.take() {
        transition.request(current, destination, reduced);
    }
    let requested = match std::mem::take(next.bypass_change_detection()) {
        NextState::Pending(screen) => Some(Destination {
            screen,
            reenter: true,
        }),
        NextState::PendingIfDifferent(screen) => Some(Destination {
            screen,
            reenter: false,
        }),
        NextState::Unchanged => None,
    };
    if let Some(destination) = requested {
        if destination.screen == Screen::Exiting
            || (match_menu(current) && !(destination.reenter && destination.screen == current))
        {
            record_transition("immediate");
            transition.active = None;
            transition.queued = None;
            if destination.reenter {
                next.set(destination.screen);
            } else {
                next.set_if_different(destination.screen);
            }
            for mut view in &mut views {
                view.set_if_neq(ViewFrame::default());
            }
            return;
        }
        record_transition("animated");
        transition.request(current, destination, reduced);
    }
    if !was_active
        && transition.blocks_input()
        && let Some(mut input) = input
    {
        *input = crate::PlayerInput::default();
    }
    let ready = current != Screen::Playing || crate::loading::match_frame_ready(frames);
    let (frame, target) = transition.advance(time.delta_secs(), current, size, ready);
    if let Some(target) = target {
        next.set(target);
    }
    for mut view in &mut views {
        view.set_if_neq(frame);
    }
}

pub(crate) fn accepts_input(transition: Option<Res<ViewTransition>>) -> bool {
    !transition.is_some_and(|transition| transition.blocks_input())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{DebugOrigin, SettingsTab};
    use bevy::{state::app::StatesPlugin, time::TimeUpdateStrategy};
    use std::time::Duration;

    fn request(app: &mut App, target: Screen) {
        app.world_mut()
            .resource_mut::<NextState<Screen>>()
            .set_if_different(target);
    }

    fn test_app(initial: Screen) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(initial)
            .init_resource::<ViewTransition>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                20,
            )))
            .add_systems(
                StateTransition,
                animate.before(StateTransitionSystems::DependentTransitions),
            );
        let camera = app.world_mut().spawn(ViewFrame::default()).id();
        app.update();
        (app, camera)
    }

    fn screen(app: &App) -> Screen {
        *app.world().resource::<State<Screen>>().get()
    }

    #[test]
    fn ordinary_bevy_requests_animate_across_all_screen_families() {
        use Screen::*;
        let (mut app, camera) = test_app(Loading);
        for target in [
            LoadFailed,
            Loading,
            Title,
            Screen::TITLE_SETTINGS,
            TitleSettings(SettingsTab::Controls),
            TitleSettings(SettingsTab::Aim),
            TitleSettings(SettingsTab::Audio),
            Title,
            Debug(DebugOrigin::Title, DebugPage::Home),
            Debug(DebugOrigin::Title, DebugPage::History),
            Debug(DebugOrigin::Title, DebugPage::Scripts),
            Title,
            CampaignQueue,
            OnlineRoom,
            OnlineLoading,
            Playing,
            EscMenu,
            LeaveConfirm,
            EscMenu,
            Screen::MATCH_SETTINGS,
            MatchSettings(SettingsTab::Controls),
            EscMenu,
            Playing,
            Debug(DebugOrigin::Match, DebugPage::Home),
            Debug(DebugOrigin::Match, DebugPage::History),
            Playing,
            Results,
            Debug(DebugOrigin::Results, DebugPage::Home),
            Results,
            CampaignQueue,
            Title,
            Heroes,
            Playing,
            Results,
            Title,
        ] {
            let from = screen(&app);
            request(&mut app, target);
            app.update();
            if match_menu(from) {
                for _ in 0..3 {
                    app.update();
                }
                assert_eq!(screen(&app), target, "{from:?} -> {target:?}");
                assert!(!app.world().resource::<ViewTransition>().blocks_input());
                assert_eq!(
                    *app.world().get::<ViewFrame>(camera).unwrap(),
                    ViewFrame::default()
                );
                continue;
            }
            assert_eq!(screen(&app), from);
            assert!(app.world().resource::<ViewTransition>().blocks_input());
            let mut switched = false;
            for _ in 0..50 {
                app.update();
                if !switched && screen(&app) == target {
                    assert_eq!(
                        *app.world().get::<ViewFrame>(camera).unwrap(),
                        ViewFrame::BLACK
                    );
                    switched = true;
                }
            }
            assert!(switched, "{from:?} -> {target:?}");
            assert!(!app.world().resource::<ViewTransition>().blocks_input());
            assert_eq!(
                *app.world().get::<ViewFrame>(camera).unwrap(),
                ViewFrame::default()
            );
        }
    }

    #[test]
    fn menu_routes_use_distinct_title_entrances_and_directional_depth() {
        let title = Screen::Title;
        let routes = [
            Screen::Heroes,
            Screen::CampaignQueue,
            Screen::OnlineRoom,
            Screen::Leaderboard(false),
            Screen::Social,
            Screen::TITLE_SETTINGS,
        ];
        let animations: Vec<_> = routes
            .into_iter()
            .map(|target| route(title, target).0)
            .collect();
        for (index, animation) in animations.iter().enumerate() {
            assert!(!animations[..index].contains(animation));
        }
        assert_eq!(
            route(Screen::CampaignQueue, Screen::OnlineRoom).0,
            ViewAnimation::SlideXyAligned(SlideXyAligned::from_turns(0.5))
        );
        assert_eq!(
            route(Screen::OnlineRoom, Screen::CampaignQueue).0,
            ViewAnimation::SlideXyAligned(SlideXyAligned::from_turns(0.0))
        );
        assert_eq!(
            route(Screen::Heroes, Screen::Title).0,
            ViewAnimation::SlideXyAligned(SlideXyAligned::from_turns(0.0))
        );
    }

    #[test]
    fn network_redirect_replaces_unseen_screen_and_preserves_later_request() {
        let (mut app, camera) = test_app(Screen::OnlineRoom);
        request(&mut app, Screen::OnlineLoading);
        app.update();
        request(&mut app, Screen::Playing);
        for _ in 0..30 {
            app.update();
            assert_ne!(screen(&app), Screen::OnlineLoading);
            if screen(&app) == Screen::Playing {
                break;
            }
        }
        assert_eq!(screen(&app), Screen::Playing);
        assert_eq!(
            *app.world().get::<ViewFrame>(camera).unwrap(),
            ViewFrame::BLACK
        );
        request(&mut app, Screen::Results);
        for _ in 0..65 {
            app.update();
        }
        assert_eq!(screen(&app), Screen::Results);
        assert!(!app.world().resource::<ViewTransition>().blocks_input());
    }

    #[test]
    fn same_screen_reset_animates_without_restarting_an_idempotent_request() {
        let (mut app, camera) = test_app(Screen::Playing);
        #[derive(Default, Resource)]
        struct Entries(usize);
        app.init_resource::<Entries>()
            .add_systems(OnEnter(Screen::Playing), |mut entries: ResMut<Entries>| {
                entries.0 += 1
            });
        request(&mut app, Screen::Playing);
        app.update();
        assert!(!app.world().resource::<ViewTransition>().blocks_input());
        app.world_mut()
            .resource_mut::<NextState<Screen>>()
            .set(Screen::Playing);
        let mut black = false;
        for _ in 0..50 {
            app.update();
            assert_eq!(screen(&app), Screen::Playing);
            black |= *app.world().get::<ViewFrame>(camera).unwrap() == ViewFrame::BLACK;
        }
        assert!(black);
        assert_eq!(app.world().resource::<Entries>().0, 1);
    }

    #[test]
    fn loading_stays_black_until_ready_and_exit_stays_black() {
        let mut transition = ViewTransition::default();
        let destination = |screen| Destination {
            screen,
            reenter: false,
        };
        transition.request(Screen::Heroes, destination(Screen::Playing), false);
        for _ in 0..4 {
            transition.advance(0.05, Screen::Heroes, Vec2::ONE, true);
        }
        for _ in 0..12 {
            let (frame, next) = transition.advance(0.05, Screen::Playing, Vec2::ONE, false);
            assert_eq!(frame, ViewFrame::BLACK);
            assert_eq!(next, None);
        }
        assert_eq!(
            transition.advance(0.05, Screen::Playing, Vec2::ONE, true).0,
            ViewFrame::BLACK
        );
        assert_ne!(
            transition.advance(0.05, Screen::Playing, Vec2::ONE, true).0,
            ViewFrame::BLACK
        );

        let (mut app, camera) = test_app(Screen::EscMenu);
        request(&mut app, Screen::Exiting);
        for _ in 0..50 {
            app.update();
        }
        assert_eq!(screen(&app), Screen::Exiting);
        assert!(!app.world().resource::<ViewTransition>().blocks_input());
        assert_eq!(
            *app.world().get::<ViewFrame>(camera).unwrap(),
            ViewFrame::BLACK
        );
    }

    #[test]
    fn reduced_motion_removes_translation_and_held_panels_can_reverse() {
        let mut transition = ViewTransition::default();
        transition.request(
            Screen::Title,
            Destination {
                screen: Screen::Heroes,
                reenter: false,
            },
            true,
        );
        let (frame, _) = transition.advance(0.03, Screen::Title, Vec2::ONE, true);
        assert_eq!(frame.offset, Vec2::ZERO);
        assert!(frame.fade > 0.);

        let mut motion = PanelMotion::overlay(0.75);
        let mut visibility = Visibility::Hidden;
        motion.set_open(true, &mut visibility);
        let opened = motion.advance(0.06, false);
        assert!(opened < 1.);
        motion.set_open(false, &mut visibility);
        assert_eq!(visibility, Visibility::Visible);
        assert!(motion.advance(0.01, false) > opened);
        motion.set_open(true, &mut visibility);
        assert_eq!(motion.advance(0.01, true), 0.);
        motion.set_open(false, &mut visibility);
        assert_eq!(motion.advance(0.01, true), 1.);
    }

    #[test]
    fn slide_uses_turns_and_enters_from_the_opposite_edge() {
        let size = Vec2::new(1280., 720.);
        for (turns, direction) in [
            (0., Vec2::X),
            (0.25, Vec2::NEG_Y),
            (0.5, Vec2::NEG_X),
            (0.75, Vec2::Y),
            (1., Vec2::X),
        ] {
            let animation = ViewAnimation::SlideXyAligned(SlideXyAligned::from_turns(turns));
            let out = animation.sample(1., false, size);
            let enter = animation.sample(1., true, size);
            assert!(out.offset.abs_diff_eq(direction, 0.000001));
            assert_eq!(enter.offset, -out.offset);
            assert_eq!(out.fade, 0.);
        }
        let slide = SlideXyAligned::from_turns(0.125);
        let pixel_offset = slide.offset(1., size) * size;
        assert!((pixel_offset.x + pixel_offset.y).abs() < 0.001);
    }

    #[test]
    fn combined_effect_holds_black_across_the_state_change() {
        let mut transition = ViewTransition::default();
        transition.request(
            Screen::Title,
            Destination {
                screen: Screen::Heroes,
                reenter: false,
            },
            false,
        );
        let mut screen = Screen::Title;
        let mut previous = ViewFrame::default();
        let mut black_frames = 0;
        for _ in 0..60 {
            let (frame, next) = transition.advance(1. / 60., screen, Vec2::ONE, true);
            if let Some(next) = next {
                assert_eq!(frame, ViewFrame::BLACK);
                screen = next;
            }
            if frame == ViewFrame::BLACK {
                black_frames += 1;
            } else {
                assert_eq!(frame.offset.x.abs(), frame.fade);
            }
            if previous == ViewFrame::BLACK && frame != ViewFrame::BLACK {
                assert!(frame.offset.x > 0.);
            }
            previous = frame;
        }
        assert!(black_frames >= 4);
        assert_eq!(screen, Screen::Heroes);
        assert!(!transition.blocks_input());
        assert_eq!(previous, ViewFrame::default());
    }
}
