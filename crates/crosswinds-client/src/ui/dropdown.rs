use std::collections::HashMap;

use bevy::{
    prelude::*,
    ui::{Pressed, UiScale},
    ui_widgets::Button,
    window::{PrimaryWindow, WindowResized, WindowScaleFactorChanged},
};

use crate::{modal::font, ui_style as style};

const POPUP_MAX_HEIGHT: f32 = 216.0;
const POPUP_ROW_HEIGHT: f32 = 30.0;
const POPUP_GAP: f32 = 4.0;
const POPUP_EDGE_MARGIN: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Component)]
pub(crate) struct DropdownId(pub(crate) &'static str);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DropdownOption {
    pub(crate) label: String,
    pub(crate) selected: bool,
}

#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub(crate) struct DropdownPicked {
    pub(crate) id: DropdownId,
    pub(crate) index: usize,
}

#[derive(Component)]
pub(crate) struct DropdownTrigger(pub(crate) DropdownId);

#[derive(Component)]
pub(crate) struct DropdownTriggerLabel(pub(crate) DropdownId);

#[derive(Component)]
pub(crate) struct DropdownChevron(pub(crate) DropdownId);

#[derive(Component)]
pub(crate) struct DropdownPopupOverlay;

#[derive(Component)]
struct DropdownBackdrop;

#[derive(Component)]
struct DropdownOptionButton {
    id: DropdownId,
    index: usize,
}

#[derive(Resource, Default, Debug)]
pub(crate) struct DropdownManager {
    open: Option<DropdownId>,
    options: HashMap<DropdownId, Vec<DropdownOption>>,
    trigger_labels: HashMap<DropdownId, String>,
    dirty_popup: bool,
}

impl DropdownManager {
    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub(crate) fn open_id(&self) -> Option<DropdownId> {
        self.open
    }

    pub(crate) fn set_options(
        &mut self,
        id: DropdownId,
        options: Vec<DropdownOption>,
        current_label: String,
    ) {
        let changed = self.options.get(&id) != Some(&options);
        if changed {
            self.options.insert(id, options);
            if self.open == Some(id) {
                self.dirty_popup = true;
            }
        }
        self.trigger_labels.insert(id, current_label);
    }

    pub(crate) fn toggle(&mut self, id: DropdownId) {
        if self.open == Some(id) {
            self.open = None;
        } else {
            self.open = Some(id);
        }
        self.dirty_popup = true;
    }

    pub(crate) fn close(&mut self) {
        if self.open.take().is_some() {
            self.dirty_popup = true;
        }
    }

    pub(crate) fn options_for(&self, id: DropdownId) -> &[DropdownOption] {
        self.options.get(&id).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn trigger_label(&self, id: DropdownId) -> Option<&str> {
        self.trigger_labels.get(&id).map(String::as_str)
    }
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct DropdownSystems;

pub(crate) struct DropdownPlugin;

impl Plugin for DropdownPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DropdownManager>()
            .add_message::<DropdownPicked>()
            .add_systems(
                Update,
                (handle_interactions, sync_trigger_visuals, sync_popup)
                    .chain()
                    .in_set(DropdownSystems),
            );
    }
}

/// Spawns a labeled Crosswinds-styled dropdown row inside a form column.
pub(crate) fn spawn_field(
    parent: &mut ChildSpawnerCommands,
    id: DropdownId,
    label: &str,
    initial_value: &str,
) {
    parent
        .spawn(Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            width: Val::Percent(100.0),
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                Text::new(label),
                font(14.0),
                TextColor(style::CREAM),
                Node {
                    width: Val::Px(116.0),
                    flex_shrink: 0.0,
                    ..default()
                },
            ));
            row.spawn((
                DropdownTrigger(id),
                Button,
                style::HoverMotion::button(false),
                BackgroundColor(style::SURFACE),
                BorderColor::all(style::RULE),
                Node {
                    flex_grow: 1.0,
                    min_width: Val::Px(0.0),
                    min_height: Val::Px(32.0),
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    column_gap: Val::Px(8.0),
                    ..default()
                },
            ))
            .with_children(|trigger| {
                trigger
                    .spawn((
                        Pickable::IGNORE,
                        Node {
                            flex_grow: 1.0,
                            min_width: Val::Px(0.0),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                    ))
                    .with_child((
                        DropdownTriggerLabel(id),
                        Pickable::IGNORE,
                        Text::new(initial_value),
                        TextLayout::no_wrap(),
                        font(13.0),
                        TextColor(style::CREAM),
                    ));
                // Geometric two-bar chevron avoids missing-glyph fallback issues.
                trigger
                    .spawn((
                        DropdownChevron(id),
                        Pickable::IGNORE,
                        Node {
                            width: Val::Px(12.0),
                            height: Val::Px(12.0),
                            flex_shrink: 0.0,
                            ..default()
                        },
                    ))
                    .with_children(|chevron| {
                        for (left, angle) in [(1.5_f32, 0.72_f32), (5.5, -0.72)] {
                            chevron.spawn((
                                Pickable::IGNORE,
                                BackgroundColor(style::MUTED),
                                UiTransform::from_rotation(Rot2::radians(angle)),
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(left),
                                    top: Val::Px(5.0),
                                    width: Val::Px(6.0),
                                    height: Val::Px(1.8),
                                    border_radius: BorderRadius::MAX,
                                    ..default()
                                },
                            ));
                        }
                    });
            });
        });
}

/// Computes the popup `(left, top, width, max_height)` in logical UI pixels,
/// flipping upward when there is not enough room below the trigger.
pub(crate) fn compute_popup_rect(
    trigger_center: Vec2,
    trigger_size: Vec2,
    viewport_size: Vec2,
    option_count: usize,
) -> (f32, f32, f32, f32) {
    let width = trigger_size.x.max(180.0);
    let left = (trigger_center.x - trigger_size.x * 0.5).clamp(
        POPUP_EDGE_MARGIN,
        (viewport_size.x - width - POPUP_EDGE_MARGIN).max(POPUP_EDGE_MARGIN),
    );
    let trigger_top = trigger_center.y - trigger_size.y * 0.5;
    let trigger_bottom = trigger_center.y + trigger_size.y * 0.5;
    let content_height =
        (option_count.max(1) as f32 * (POPUP_ROW_HEIGHT + 3.0) + 14.0).min(POPUP_MAX_HEIGHT);
    let space_below = (viewport_size.y - trigger_bottom - POPUP_GAP - POPUP_EDGE_MARGIN).max(0.0);
    let space_above = (trigger_top - POPUP_GAP - POPUP_EDGE_MARGIN).max(0.0);
    let (top, max_height) = if space_below >= content_height || space_below >= space_above {
        (
            trigger_bottom + POPUP_GAP,
            space_below.clamp(POPUP_ROW_HEIGHT + 16.0, POPUP_MAX_HEIGHT),
        )
    } else {
        let clamped_height = content_height.min(space_above.max(POPUP_ROW_HEIGHT + 16.0));
        (
            (trigger_top - POPUP_GAP - clamped_height).max(POPUP_EDGE_MARGIN),
            clamped_height.min(POPUP_MAX_HEIGHT),
        )
    };
    (left, top, width, max_height)
}

fn handle_interactions(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut manager: ResMut<DropdownManager>,
    mut resized: MessageReader<WindowResized>,
    mut rescaled: MessageReader<WindowScaleFactorChanged>,
    triggers: Query<&DropdownTrigger, Added<Pressed>>,
    backdrops: Query<(), (With<DropdownBackdrop>, Added<Pressed>)>,
    options: Query<&DropdownOptionButton, Added<Pressed>>,
    mut picked: MessageWriter<DropdownPicked>,
) {
    let layout_changed = resized.read().count() > 0 || rescaled.read().count() > 0;
    if layout_changed && manager.is_open() {
        manager.close();
        return;
    }
    if keys.just_pressed(KeyCode::Escape) && manager.is_open() {
        keys.clear_just_pressed(KeyCode::Escape);
        manager.close();
        return;
    }
    if let Some(option) = options.iter().next() {
        picked.write(DropdownPicked {
            id: option.id,
            index: option.index,
        });
        manager.close();
        return;
    }
    if !backdrops.is_empty() {
        manager.close();
        return;
    }
    if let Some(trigger) = triggers.iter().next() {
        manager.toggle(trigger.0);
    }
}

fn sync_trigger_visuals(
    manager: Res<DropdownManager>,
    mut labels: Query<(&DropdownTriggerLabel, &mut Text)>,
    mut triggers: Query<(&DropdownTrigger, &mut BorderColor)>,
    mut chevrons: Query<(&DropdownChevron, &mut UiTransform)>,
) {
    for (label, mut text) in &mut labels {
        if let Some(expected) = manager.trigger_label(label.0)
            && **text != expected
        {
            **text = expected.to_owned();
        }
    }
    let open = manager.open_id();
    for (trigger, mut border) in &mut triggers {
        let color = if open == Some(trigger.0) {
            style::PINK
        } else {
            style::RULE
        };
        if *border != BorderColor::all(color) {
            *border = BorderColor::all(color);
        }
    }
    for (chevron, mut transform) in &mut chevrons {
        let target = if open == Some(chevron.0) {
            Rot2::radians(std::f32::consts::PI)
        } else {
            Rot2::IDENTITY
        };
        if transform.rotation != target {
            transform.rotation = target;
        }
    }
}

fn sync_popup(
    mut commands: Commands,
    mut manager: ResMut<DropdownManager>,
    existing: Query<Entity, With<DropdownPopupOverlay>>,
    triggers: Query<(&DropdownTrigger, &ComputedNode, &UiGlobalTransform)>,
    windows: Query<&Window, With<PrimaryWindow>>,
    ui_scale: Option<Res<UiScale>>,
) {
    if !manager.dirty_popup {
        return;
    }
    manager.dirty_popup = false;
    for entity in &existing {
        commands.entity(entity).despawn();
    }
    let Some(open_id) = manager.open_id() else {
        return;
    };
    let options = manager.options_for(open_id).to_vec();
    let Some((_, computed, global_transform)) =
        triggers.iter().find(|(trigger, _, _)| trigger.0 == open_id)
    else {
        manager.open = None;
        return;
    };

    let scale_factor = windows
        .single()
        .ok()
        .map_or(1.0, |window| window.scale_factor().max(0.5))
        * ui_scale.as_deref().map_or(1.0, |s| s.0.max(0.5));
    let viewport = windows
        .single()
        .ok()
        .map_or(Vec2::new(1280.0, 720.0), |window| {
            window.physical_size().as_vec2() / scale_factor
        });
    let trigger_center = global_transform.translation / scale_factor;
    let trigger_size = computed.size() / scale_factor;
    let (left, top, width, max_height) =
        compute_popup_rect(trigger_center, trigger_size, viewport, options.len());

    commands
        .spawn((
            DropdownPopupOverlay,
            style::ModalFocusScope,
            GlobalZIndex(40),
            Node {
                position_type: PositionType::Absolute,
                left: Val::ZERO,
                top: Val::ZERO,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
        ))
        .with_children(|overlay| {
            // Fullscreen dismiss veil occludes controls behind the open dropdown.
            overlay.spawn((
                DropdownBackdrop,
                Button,
                style::SkipKeyboardNav,
                BackgroundColor(Color::srgba(0.01, 0.02, 0.04, 0.16)),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::ZERO,
                    top: Val::ZERO,
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
            ));
            overlay
                .spawn((
                    GlobalZIndex(45),
                    BorderColor::all(style::PINK),
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(left),
                        top: Val::Px(top),
                        width: Val::Px(width),
                        max_height: Val::Px(max_height),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(8.0)),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                ))
                .with_children(|frame| {
                    style::scroll_panel(
                        frame,
                        Node {
                            width: Val::Percent(100.0),
                            max_height: Val::Px(max_height),
                            overflow: Overflow::scroll_y(),
                            padding: UiRect::all(Val::Px(5.0)),
                            row_gap: Val::Px(3.0),
                            flex_direction: FlexDirection::Column,
                            ..default()
                        },
                        BackgroundColor(style::CARD),
                        |list| {
                            if options.is_empty() {
                                list.spawn((
                                    Text::new("No devices detected"),
                                    font(13.0),
                                    TextColor(style::MUTED),
                                    Node {
                                        padding: UiRect::axes(Val::Px(8.0), Val::Px(6.0)),
                                        ..default()
                                    },
                                ));
                                return;
                            }
                            for (index, option) in options.iter().enumerate() {
                                let mut hover = if option.selected {
                                    style::HoverMotion::tinted(
                                        style::LOGIN_BLUE,
                                        style::LOGIN_BLUE_HOVER,
                                    )
                                } else {
                                    style::HoverMotion::button(false)
                                };
                                hover.select(option.selected);
                                list.spawn((
                                    DropdownOptionButton { id: open_id, index },
                                    Button,
                                    hover,
                                    BackgroundColor(if option.selected {
                                        style::LOGIN_BLUE
                                    } else {
                                        style::SURFACE
                                    }),
                                    Node {
                                        width: Val::Percent(100.0),
                                        min_height: Val::Px(POPUP_ROW_HEIGHT),
                                        padding: UiRect::axes(Val::Px(9.0), Val::Px(5.0)),
                                        border_radius: BorderRadius::all(Val::Px(5.0)),
                                        align_items: AlignItems::Center,
                                        column_gap: Val::Px(6.0),
                                        overflow: Overflow::clip(),
                                        ..default()
                                    },
                                ))
                                .with_children(|row| {
                                    if option.selected {
                                        row.spawn((
                                            Pickable::IGNORE,
                                            BackgroundColor(style::PINK),
                                            Node {
                                                width: Val::Px(3.0),
                                                height: Val::Px(14.0),
                                                border_radius: BorderRadius::MAX,
                                                flex_shrink: 0.0,
                                                ..default()
                                            },
                                        ));
                                    }
                                    row.spawn((
                                        Pickable::IGNORE,
                                        Text::new(option.label.clone()),
                                        TextLayout::no_wrap(),
                                        font(13.0),
                                        TextColor(style::CREAM),
                                    ));
                                });
                            }
                        },
                    );
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropdown_manager_toggles_switches_and_closes_cleanly() {
        let mut manager = DropdownManager::default();
        let monitor = DropdownId("monitor");
        let speakers = DropdownId("speakers");
        assert!(!manager.is_open());

        manager.toggle(monitor);
        assert_eq!(manager.open_id(), Some(monitor));

        manager.toggle(speakers);
        assert_eq!(manager.open_id(), Some(speakers));

        manager.toggle(speakers);
        assert!(!manager.is_open());

        manager.toggle(monitor);
        manager.close();
        assert!(!manager.is_open());
    }

    #[test]
    fn popup_rect_flips_above_trigger_when_near_bottom_edge() {
        // Plenty of space below -> opens underneath trigger.
        let (left, top, width, max_h) = compute_popup_rect(
            Vec2::new(400.0, 200.0),
            Vec2::new(320.0, 32.0),
            Vec2::new(1280.0, 720.0),
            4,
        );
        assert!((left - 240.0).abs() < 0.01);
        assert!((top - (216.0 + POPUP_GAP)).abs() < 0.01);
        assert!((width - 320.0).abs() < 0.01);
        assert!(max_h >= 120.0);

        // Near bottom of 720px viewport -> flips above trigger.
        let (_, flipped_top, _, _) = compute_popup_rect(
            Vec2::new(400.0, 680.0),
            Vec2::new(320.0, 32.0),
            Vec2::new(1280.0, 720.0),
            4,
        );
        assert!(flipped_top < 664.0);
    }

    #[test]
    fn picking_option_and_backdrop_and_escape_emit_and_close_dropdown() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<DropdownManager>()
            .add_message::<DropdownPicked>()
            .add_message::<WindowResized>()
            .add_message::<WindowScaleFactorChanged>()
            .add_systems(Update, handle_interactions);

        let id = DropdownId("speakers");
        app.world_mut().resource_mut::<DropdownManager>().toggle(id);
        let opt = app
            .world_mut()
            .spawn((DropdownOptionButton { id, index: 2 }, Pressed))
            .id();
        app.update();

        assert!(!app.world().resource::<DropdownManager>().is_open());
        let events: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<DropdownPicked>>()
            .drain()
            .collect();
        assert_eq!(events, vec![DropdownPicked { id, index: 2 }]);
        app.world_mut().despawn(opt);

        // Escape closes open dropdown and consumes the key so parent menus stay open.
        app.world_mut().resource_mut::<DropdownManager>().toggle(id);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        assert!(!app.world().resource::<DropdownManager>().is_open());
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::Escape)
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();

        // Backdrop click closes open dropdown.
        app.world_mut().resource_mut::<DropdownManager>().toggle(id);
        app.world_mut().spawn((DropdownBackdrop, Pressed));
        app.update();
        assert!(!app.world().resource::<DropdownManager>().is_open());

        // Window resize closes open dropdown so popup coordinates never go stale.
        let win = app.world_mut().spawn_empty().id();
        app.world_mut().resource_mut::<DropdownManager>().toggle(id);
        app.world_mut()
            .resource_mut::<Messages<WindowResized>>()
            .write(WindowResized {
                window: win,
                width: 1440.0,
                height: 900.0,
            });
        app.update();
        assert!(!app.world().resource::<DropdownManager>().is_open());
    }
}
