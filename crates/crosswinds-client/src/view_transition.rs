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
    ui_render::ui_pass,
};

use crate::menu::Screen;

const EXIT_SECONDS: f32 = 0.18;
const BLACK_SECONDS: f32 = 0.06;
const ENTER_SECONDS: f32 = 0.26;

/// A full turn is 1.0. Zero is right, and positive turns rotate toward up.
#[derive(Clone, Copy, Debug)]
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

#[derive(Clone, Copy, Debug)]
pub(crate) enum ViewAnimation {
    FadeOutIn,
    SlideXyAligned(SlideXyAligned),
    FadeAndSlide(SlideXyAligned),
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

#[derive(Clone, Copy)]
enum Phase {
    Out,
    Black,
    In,
}

struct Active {
    target: Screen,
    animation: ViewAnimation,
    phase: Phase,
    elapsed: f32,
}

#[derive(Default, Resource)]
pub(crate) struct ViewTransition(Option<Active>);

impl ViewTransition {
    pub(crate) fn blocks_input(&self) -> bool {
        self.0.is_some()
    }

    pub(crate) fn go(&mut self, target: Screen) {
        self.go_with(target, ViewAnimation::FadeOutIn);
    }

    pub(crate) fn go_with(&mut self, target: Screen, animation: ViewAnimation) {
        if self.0.is_none() {
            self.0 = Some(Active {
                target,
                animation,
                phase: Phase::Out,
                elapsed: 0.0,
            });
        }
    }

    fn advance(&mut self, dt: f32, screen: Screen, viewport: Vec2) -> (ViewFrame, Option<Screen>) {
        let Some(active) = &mut self.0 else {
            return (ViewFrame::default(), None);
        };
        active.elapsed += dt.min(0.05);
        match active.phase {
            Phase::Out if active.elapsed >= EXIT_SECONDS => {
                active.phase = Phase::Black;
                active.elapsed = 0.0;
                (ViewFrame::BLACK, Some(active.target))
            }
            Phase::Out => {
                let progress = active.elapsed / EXIT_SECONDS;
                (
                    active.animation.sample(progress.powi(2), false, viewport),
                    None,
                )
            }
            Phase::Black => {
                if screen == active.target && active.elapsed >= BLACK_SECONDS {
                    active.phase = Phase::In;
                    active.elapsed = 0.0;
                } else if screen != active.target {
                    return (ViewFrame::BLACK, Some(active.target));
                }
                (ViewFrame::BLACK, None)
            }
            Phase::In if active.elapsed >= ENTER_SECONDS => {
                self.0 = None;
                (ViewFrame::default(), None)
            }
            Phase::In => {
                let remaining = 1.0 - active.elapsed / ENTER_SECONDS;
                (
                    active.animation.sample(remaining.powi(3), true, viewport),
                    None,
                )
            }
        }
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
        app.init_resource::<ViewTransition>()
            .add_systems(PostUpdate, animate);
        if app.get_sub_app(bevy::render::RenderApp).is_some() {
            app.world()
                .resource::<EmbeddedAssetRegistry>()
                .insert_asset(
                    PathBuf::new(),
                    Path::new("shaders/view_transition.wgsl"),
                    include_bytes!("../../../assets/shaders/view_transition.wgsl").as_slice(),
                );
            app.add_plugins(FullscreenMaterialPlugin::<ViewFrame>::default());
        }
    }
}

fn animate(
    mut transition: ResMut<ViewTransition>,
    mut next: ResMut<NextState<Screen>>,
    screen: Res<State<Screen>>,
    time: Res<Time<Real>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut views: Query<&mut ViewFrame>,
    settings: Option<Res<crate::settings::ClientSettings>>,
) {
    let size = window.single().map_or(Vec2::ONE, |window| {
        Vec2::new(
            window.physical_width() as f32,
            window.physical_height() as f32,
        )
    });
    if settings.is_some_and(|settings| settings.values().reduced_motion)
        && let Some(active) = &mut transition.0
    {
        active.animation = ViewAnimation::FadeOutIn;
    }
    let (frame, target) = transition.advance(time.delta_secs(), *screen.get(), size);
    if let Some(target) = target {
        next.set(target);
    }
    for mut view in &mut views {
        view.set_if_neq(frame);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        transition.go_with(
            Screen::Heroes,
            ViewAnimation::FadeAndSlide(SlideXyAligned::from_turns(0.)),
        );
        let mut screen = Screen::Title;
        let mut previous = ViewFrame::default();
        let mut black_frames = 0;
        for _ in 0..60 {
            let (frame, next) = transition.advance(1. / 60., screen, Vec2::ONE);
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
                assert!(frame.offset.x < 0.);
            }
            previous = frame;
        }
        assert!(black_frames >= 4);
        assert_eq!(screen, Screen::Heroes);
        assert!(!transition.blocks_input());
        assert_eq!(previous, ViewFrame::default());
    }
}
