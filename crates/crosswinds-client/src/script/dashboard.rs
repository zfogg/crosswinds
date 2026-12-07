use bevy::{
    input::ButtonState,
    picking::hover::Hovered,
    prelude::*,
    ui::Pressed,
    window::{CursorOptions, PrimaryWindow, WindowEvent},
};

use crate::view_transition::{PanelMotion, ViewTransition};
use crate::{action_recording::History, modal, net::Online, settings::ClientSettings, shoulder};

use super::ScriptInput;

pub(crate) struct ScriptDashboard;

impl Plugin for ScriptDashboard {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (control, show).chain());
    }
}

#[derive(Clone, Copy, Component)]
enum Control {
    Pause,
    Step,
    Stop,
}

#[derive(Component)]
struct Panel;

#[derive(Component)]
enum Label {
    Action,
    Timers,
    Detail,
    Pause,
}

fn apply(control: Control, script: &mut ScriptInput, history: &mut History, online: bool) {
    match control {
        Control::Pause if !online => {
            script.paused = !script.paused;
            script.step_tick = false;
        }
        Control::Step if !online => script.request_step(),
        Control::Stop if history.replaying => {
            history.stop_replay();
            script.paused = false;
            script.step_tick = false;
        }
        Control::Stop => script.stop_requested = true,
        _ => {}
    }
}

type DashboardButtons<'w, 's> = Query<
    'w,
    's,
    (
        &'static Control,
        &'static Hovered,
        Option<Ref<'static, Pressed>>,
        &'static mut BackgroundColor,
        &'static mut Node,
    ),
>;

fn control(
    settings: Res<ClientSettings>,
    online: Res<Online>,
    mut script: ResMut<ScriptInput>,
    mut history: ResMut<History>,
    mut window_events: MessageReader<WindowEvent>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
    mut buttons: DashboardButtons,
    transition: Option<Res<ViewTransition>>,
) {
    let online = online.round.is_some();
    let enabled = settings.values().debug_script_ui;
    if online || !enabled {
        script.paused = false;
        script.step_tick = false;
    }
    let interactive = enabled
        && (script.active || history.replaying)
        && !transition.is_some_and(|transition| transition.blocks_input());
    let mut selected = None;
    for event in window_events.read() {
        if interactive
            && let WindowEvent::KeyboardInput(key) = event
            && !key.repeat
            && key.state == ButtonState::Pressed
        {
            selected = match key.key_code {
                KeyCode::Pause if !online => Some(Control::Pause),
                KeyCode::ScrollLock if !online => Some(Control::Step),
                _ => selected,
            };
        }
    }
    for (&action, hover, pressed, mut color, mut node) in &mut buttons {
        let visible = matches!(action, Control::Stop) || !online;
        node.display = if visible {
            Display::Flex
        } else {
            Display::None
        };
        color.set_if_neq(BackgroundColor(modal::button_color(
            hover.get(),
            pressed.is_some(),
        )));
        if interactive && visible && pressed.is_some_and(|pressed| pressed.is_added()) {
            selected = Some(action);
        }
    }
    if let Some(control) = selected {
        apply(control, &mut script, &mut history, online);
    }
    if interactive
        && script.paused
        && let Ok(mut cursor) = cursor.single_mut()
    {
        shoulder::set_cursor_capture(&mut cursor, false);
    }
}

fn show(
    mut commands: Commands,
    settings: Res<ClientSettings>,
    input: Res<ScriptInput>,
    history: Res<History>,
    mut roots: Query<(&mut PanelMotion, &mut Visibility), With<Panel>>,
    mut labels: Query<(&Label, &mut Text, &mut TextColor)>,
) {
    let visible = settings.values().debug_script_ui
        && (input.active || history.replaying || input.failure.is_some());
    for (mut motion, mut visibility) in &mut roots {
        motion.set_open(visible, &mut visibility);
    }
    if !visible {
        return;
    }
    let (action, current, total, detail) = if history.replaying {
        let status = &history.replay_status;
        let seconds = |ticks: u64| ticks as f64 / f64::from(crosswinds_sim::MATCH_TICK_HZ);
        let action = if status.command.is_empty() {
            "Recorded match"
        } else {
            &status.command
        };
        (
            action,
            seconds(status.tick - status.command_tick),
            seconds(status.tick),
            if history.playing_tape() {
                format!("Recorded tick {}", status.tick)
            } else {
                "Playback complete".into()
            },
        )
    } else {
        let action = if input.current.text.is_empty() {
            "Starting script"
        } else {
            &input.current.text
        };
        (
            action,
            input.elapsed - input.command_started,
            input.elapsed,
            input
                .failure
                .clone()
                .or_else(|| {
                    input
                        .navigation
                        .as_ref()
                        .and_then(|navigation| navigation.activity())
                })
                .unwrap_or_else(|| {
                    if input.paused {
                        "Paused".into()
                    } else {
                        format!("Line {}", input.current.line)
                    }
                }),
        )
    };
    let timers = format!("Command {}   Total {}", timer(current), timer(total));
    let pause = if input.paused { "Resume" } else { "Pause" };
    let progress = (current / 0.28).clamp(0.0, 1.0) as f32;
    let opacity = 0.70 + 0.30 * (1.0 - (1.0 - progress).powi(3));
    let foreground = Color::srgba(0.82, 0.96, 1.0, opacity);
    if roots.is_empty() {
        spawn(&mut commands, action, timers, detail, pause, foreground);
        return;
    }
    for (label, mut text, mut color) in &mut labels {
        let value = match label {
            Label::Action => {
                color.set_if_neq(TextColor(foreground));
                action
            }
            Label::Timers => &timers,
            Label::Detail => &detail,
            Label::Pause => pause,
        };
        if text.0 != value {
            text.0 = value.into();
        }
    }
}

fn timer(seconds: f64) -> String {
    let seconds = seconds.max(0.0);
    let minutes = (seconds as u64) / 60;
    format!("{minutes:02}:{:04.1}", seconds % 60.0)
}

fn spawn(
    commands: &mut Commands,
    action: &str,
    timers: String,
    detail: String,
    pause: &str,
    color: Color,
) {
    let mut motion = PanelMotion::overlay(0.);
    let mut visibility = Visibility::Hidden;
    motion.set_open(true, &mut visibility);
    commands
        .spawn((
            Panel,
            motion,
            visibility,
            GlobalZIndex(18),
            BackgroundColor(modal::PANEL),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(64.0),
                left: Val::Px(14.0),
                width: Val::Percent(94.0),
                max_width: Val::Px(380.0),
                padding: UiRect::all(Val::Px(12.0)),
                row_gap: Val::Px(5.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .with_children(|panel| {
            panel.spawn((
                Label::Action,
                Text::new(action),
                modal::font(22.0),
                TextColor(color),
            ));
            panel.spawn((
                Label::Timers,
                Text::new(timers),
                modal::font(13.0),
                TextColor(modal::SECONDARY),
            ));
            panel.spawn((
                Label::Detail,
                Text::new(detail),
                modal::font(13.0),
                TextColor(modal::SECONDARY),
            ));
            panel
                .spawn(Node {
                    column_gap: Val::Px(5.0),
                    flex_wrap: FlexWrap::Wrap,
                    ..default()
                })
                .with_children(|row| {
                    row.spawn((
                        Control::Pause,
                        bevy::ui_widgets::Button,
                        Hovered::default(),
                        BackgroundColor(modal::BUTTON),
                        Node {
                            min_height: Val::Px(30.0),
                            padding: UiRect::horizontal(Val::Px(10.0)),
                            align_items: AlignItems::Center,
                            ..default()
                        },
                    ))
                    .with_child((
                        Label::Pause,
                        Text::new(pause),
                        modal::font(15.0),
                        TextColor(Color::WHITE),
                    ));
                    modal::button(row, Control::Step, "Step tick");
                    modal::button(row, Control::Stop, "Stop");
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn online_scripts_ignore_pause_and_step_and_can_stop() {
        let mut script = ScriptInput {
            active: true,
            ..Default::default()
        };
        let mut history = History::default();
        apply(Control::Pause, &mut script, &mut history, true);
        apply(Control::Step, &mut script, &mut history, true);
        assert!(!script.paused && !script.step_tick);
        apply(Control::Stop, &mut script, &mut history, true);
        assert!(script.stop_requested);
    }

    #[test]
    fn a_step_grants_one_tick_and_keeps_the_script_paused() {
        let mut script = ScriptInput {
            active: true,
            ..Default::default()
        };
        let mut history = History::default();
        apply(Control::Step, &mut script, &mut history, false);
        assert!(script.paused && script.step_tick);
        script.consume_step();
        assert!(script.paused && !script.step_tick);
        apply(Control::Pause, &mut script, &mut history, false);
        assert!(!script.paused);
    }
}
