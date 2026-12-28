use bevy::asset::io::embedded::EmbeddedAssetRegistry;
use bevy::{
    input::InputSystems,
    input_focus::{FocusCause, InputFocus},
    picking::hover::Hovered,
    prelude::*,
    text::{FontSize, FontWeight},
    ui::{InteractionDisabled, Pressed, UiScale, UiStack},
    ui_widgets::{Button, ControlOrientation, Scrollbar, ScrollbarThumb, Slider},
};
use std::path::{Path, PathBuf};

pub(crate) const INK: Color = Color::srgb(0.105, 0.09, 0.16);
pub(crate) const PANEL: Color = Color::srgb(0.105, 0.105, 0.17);
pub(crate) const SURFACE: Color = Color::srgb(0.18, 0.17, 0.25);
pub(crate) const SURFACE_HOVER: Color = Color::srgb(0.26, 0.23, 0.34);
pub(crate) const CARD: Color = Color::srgb(0.074, 0.064, 0.113);
const CARD_HOVER: Color = Color::srgb(0.14, 0.12, 0.21);
pub(crate) const CREAM: Color = Color::srgb(1.0, 0.96, 0.89);
pub(crate) const MUTED: Color = Color::srgb(0.79, 0.77, 0.86);
pub(crate) const PINK: Color = Color::srgb(1.0, 0.72, 0.82);
pub(crate) const PINK_HOVER: Color = Color::srgb(1.0, 0.84, 0.9);
pub(crate) const LOGIN_BLUE: Color = Color::srgb(0.22, 0.50, 0.92);
pub(crate) const LOGIN_BLUE_HOVER: Color = Color::srgb(0.32, 0.60, 0.98);
pub(crate) const LOGOUT_RED: Color = Color::srgb(0.80, 0.24, 0.29);
pub(crate) const LOGOUT_RED_HOVER: Color = Color::srgb(0.90, 0.33, 0.38);
pub(crate) const DISABLED_SURFACE: Color = Color::srgb(0.13, 0.13, 0.18);
pub(crate) const DISABLED_TEXT: Color = Color::srgb(0.47, 0.46, 0.55);
pub(crate) const MINT: Color = Color::srgb(0.69, 0.94, 0.83);
pub(crate) const PEACH: Color = Color::srgb(1.0, 0.79, 0.67);
pub(crate) const LOSS: Color = Color::srgb(1.0, 0.51, 0.58);
pub(crate) const RULE: Color = Color::srgb(0.36, 0.32, 0.42);

#[derive(Component)]
pub(crate) struct FocusScope;

#[derive(Component)]
pub(crate) struct ModalFocusScope;

/// Marks a `Button` (such as a fullscreen modal backdrop dismiss veil) that
/// should be skipped by keyboard `Tab` focus cycling.
#[derive(Component)]
pub(crate) struct SkipKeyboardNav;

#[derive(Component)]
struct VerticalScrollTrack;

#[derive(Default)]
struct KeyboardFocus {
    selected: Option<Entity>,
    pressed: Option<Entity>,
}

#[derive(Resource)]
struct InterfaceFont(Handle<Font>);

pub(crate) struct InterfaceStyle;

#[derive(Clone, Copy, Debug)]
pub(crate) struct HoverVisualState {
    pub(crate) ease: f32,
    pub(crate) pressed: bool,
    pub(crate) selected: bool,
    pub(crate) disabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HoverVisualStyle {
    pub(crate) background: Color,
    pub(crate) border: Option<Color>,
    pub(crate) scale: f32,
}

/// Trait for reusable hover visual effects driven by [`HoverMotion`].
pub(crate) trait HoverEffect: Send + Sync {
    fn transition_duration(&self) -> f32 {
        0.12
    }

    fn evaluate(&self, state: HoverVisualState) -> HoverVisualStyle;
}

struct ButtonHover {
    primary: bool,
}

impl HoverEffect for ButtonHover {
    fn evaluate(&self, state: HoverVisualState) -> HoverVisualStyle {
        use bevy::color::Mix;

        if state.disabled {
            return HoverVisualStyle {
                background: DISABLED_SURFACE,
                border: None,
                scale: 1.0,
            };
        }
        let base = control_color(self.primary, false);
        let highlight = control_color(self.primary, true);
        let scale = if state.pressed {
            0.98
        } else if !state.selected {
            1.0 + 0.025 * state.ease
        } else {
            1.0
        };
        HoverVisualStyle {
            background: base.mix(&highlight, state.ease),
            border: None,
            scale,
        }
    }
}

struct TintedHover {
    base: Color,
    hover: Color,
}

impl HoverEffect for TintedHover {
    fn evaluate(&self, state: HoverVisualState) -> HoverVisualStyle {
        use bevy::color::Mix;

        if state.disabled {
            return HoverVisualStyle {
                background: DISABLED_SURFACE,
                border: None,
                scale: 1.0,
            };
        }
        let scale = if state.pressed {
            0.98
        } else if !state.selected {
            1.0 + 0.025 * state.ease
        } else {
            1.0
        };
        HoverVisualStyle {
            background: self.base.mix(&self.hover, state.ease),
            border: None,
            scale,
        }
    }
}

struct FieldHover;

impl HoverEffect for FieldHover {
    fn evaluate(&self, state: HoverVisualState) -> HoverVisualStyle {
        use bevy::color::Mix;

        if state.disabled {
            return HoverVisualStyle {
                background: DISABLED_SURFACE,
                border: None,
                scale: 1.0,
            };
        }
        HoverVisualStyle {
            background: CARD.mix(&SURFACE, 0.55 * state.ease),
            border: None,
            scale: 1.0,
        }
    }
}

struct TabHover;

impl HoverEffect for TabHover {
    fn evaluate(&self, state: HoverVisualState) -> HoverVisualStyle {
        use bevy::color::Mix;

        if state.disabled {
            return HoverVisualStyle {
                background: DISABLED_SURFACE,
                border: None,
                scale: 1.0,
            };
        }
        let background = if state.selected {
            LOGIN_BLUE
        } else {
            CARD.mix(&SURFACE_HOVER, state.ease)
        };
        HoverVisualStyle {
            background,
            border: None,
            scale: 1.0,
        }
    }
}

struct DataRowHover;

impl HoverEffect for DataRowHover {
    fn transition_duration(&self) -> f32 {
        0.16
    }

    fn evaluate(&self, state: HoverVisualState) -> HoverVisualStyle {
        use bevy::color::Mix;

        if state.disabled {
            return HoverVisualStyle {
                background: DISABLED_SURFACE,
                border: None,
                scale: 1.0,
            };
        }
        HoverVisualStyle {
            background: CARD.mix(&CARD_HOVER, state.ease),
            border: Some(CARD.mix(&MINT, 0.4 * state.ease)),
            scale: 1.0,
        }
    }
}

struct CardTintHover {
    base_bg: Color,
    hover_bg: Color,
    base_border: Color,
    hover_border: Color,
}

impl HoverEffect for CardTintHover {
    fn transition_duration(&self) -> f32 {
        0.10
    }

    fn evaluate(&self, state: HoverVisualState) -> HoverVisualStyle {
        use bevy::color::Mix;

        if state.disabled {
            return HoverVisualStyle {
                background: DISABLED_SURFACE,
                border: Some(self.base_border),
                scale: 1.0,
            };
        }
        HoverVisualStyle {
            background: self.base_bg.mix(&self.hover_bg, state.ease),
            border: Some(self.base_border.mix(&self.hover_border, state.ease)),
            scale: 1.0,
        }
    }
}

#[derive(Component)]
#[require(Hovered, BackgroundColor, BorderColor, UiTransform)]
pub(crate) struct HoverMotion {
    effect: Box<dyn HoverEffect>,
    progress: f32,
    selected: bool,
}

impl HoverMotion {
    pub(crate) fn custom(effect: impl HoverEffect + 'static) -> Self {
        Self {
            effect: Box::new(effect),
            progress: 0.0,
            selected: false,
        }
    }

    pub(crate) fn button(primary: bool) -> Self {
        Self::custom(ButtonHover { primary })
    }

    pub(crate) fn tinted(base: Color, hover: Color) -> Self {
        Self::custom(TintedHover { base, hover })
    }

    pub(crate) fn field() -> Self {
        Self::custom(FieldHover)
    }

    pub(crate) fn tab() -> Self {
        Self::custom(TabHover)
    }

    pub(crate) fn data() -> Self {
        Self::custom(DataRowHover)
    }

    pub(crate) fn card(
        base_bg: Color,
        hover_bg: Color,
        base_border: Color,
        hover_border: Color,
    ) -> Self {
        Self::custom(CardTintHover {
            base_bg,
            hover_bg,
            base_border,
            hover_border,
        })
    }

    pub(crate) fn select(&mut self, selected: bool) {
        self.selected = selected;
    }

    pub(crate) fn is_selected(&self) -> bool {
        self.selected
    }
}

impl Plugin for InterfaceStyle {
    fn build(&self, app: &mut App) {
        if let Some(mut fonts) = app.world_mut().get_resource_mut::<Assets<Font>>() {
            let font = Font::from_bytes(
                include_bytes!("../../../../assets/fonts/bricolage-grotesque.ttf").to_vec(),
            );
            let font = fonts.add(font);
            app.insert_resource(InterfaceFont(font))
                .add_systems(PostUpdate, apply_font.before(bevy::ui::UiSystems::Prepare));
        }
        if let Some(registry) = app.world().get_resource::<EmbeddedAssetRegistry>() {
            for (path, bytes) in [
                (
                    "heroes/brann-portrait.png",
                    include_bytes!("../../../../assets/heroes/brann-portrait.png").as_slice(),
                ),
                (
                    "heroes/sable-portrait.png",
                    include_bytes!("../../../../assets/heroes/sable-portrait.png").as_slice(),
                ),
                (
                    "heroes/ione-portrait.png",
                    include_bytes!("../../../../assets/heroes/ione-portrait.png").as_slice(),
                ),
                (
                    "heroes/pip-portrait.png",
                    include_bytes!("../../../../assets/heroes/pip-portrait.png").as_slice(),
                ),
                (
                    "heroes/kestral-portrait.png",
                    include_bytes!("../../../../assets/heroes/kestral-portrait.png").as_slice(),
                ),
                (
                    "heroes/vesper-portrait.png",
                    include_bytes!("../../../../assets/heroes/vesper-portrait.png").as_slice(),
                ),
                (
                    "ui/passives/brann-passive.png",
                    include_bytes!("../../../../assets/ui/passives/brann-passive.png").as_slice(),
                ),
                (
                    "ui/passives/sable-passive.png",
                    include_bytes!("../../../../assets/ui/passives/sable-passive.png").as_slice(),
                ),
                (
                    "ui/passives/ione-passive.png",
                    include_bytes!("../../../../assets/ui/passives/ione-passive.png").as_slice(),
                ),
                (
                    "ui/passives/pip-passive.png",
                    include_bytes!("../../../../assets/ui/passives/pip-passive.png").as_slice(),
                ),
                (
                    "ui/passives/kestral-passive.png",
                    include_bytes!("../../../../assets/ui/passives/kestral-passive.png").as_slice(),
                ),
                (
                    "ui/passives/vesper-passive.png",
                    include_bytes!("../../../../assets/ui/passives/vesper-passive.png").as_slice(),
                ),
            ] {
                registry.insert_asset(PathBuf::new(), Path::new(path), bytes);
            }
        }
        app.add_systems(
            Update,
            (
                crate::hero_picker::scroll_panels,
                sync_interface_scale,
                crate::player_avatar::resolve,
            ),
        )
        .add_systems(PreUpdate, navigate_menu.after(InputSystems))
        .add_systems(
            PostUpdate,
            animate_hover.before(bevy::ui::UiSystems::Prepare),
        )
        .add_systems(
            PostUpdate,
            show_scroll_tracks.after(bevy::ui::UiSystems::Layout),
        );
    }
}

fn sync_interface_scale(
    settings: Res<crate::settings::ClientSettings>,
    mut scale: ResMut<UiScale>,
) {
    if settings.is_changed() {
        scale.0 = settings.values().ui_scale;
    }
}

fn navigate_menu(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<State<crate::menu::Screen>>,
    stack: Res<UiStack>,
    buttons: Query<
        (&ComputedNode, &InheritedVisibility, Has<Button>),
        (
            Or<(With<Button>, With<Slider>)>,
            Without<InteractionDisabled>,
            Without<SkipKeyboardNav>,
        ),
    >,
    (scopes, modal_scopes, parents, context, recovery): (
        Query<(), With<FocusScope>>,
        Query<(Entity, &Node, Option<&GlobalZIndex>), With<ModalFocusScope>>,
        Query<&ChildOf>,
        Query<Entity, With<crate::player_context::ContextOverlay>>,
        Query<
            Entity,
            Or<(
                With<crate::too_small::TooSmallOverlay>,
                With<crate::too_small::DisplayTooSmallOverlay>,
            )>,
        >,
    ),
    (mut focus, mut keyboard): (ResMut<InputFocus>, Local<KeyboardFocus>),
    transition: Option<Res<crate::view_transition::ViewTransition>>,
) {
    if let Some(pressed) = keyboard.pressed.take()
        && let Ok(mut button) = commands.get_entity(pressed)
    {
        button.remove::<Pressed>();
    }
    if screen.is_changed() {
        if let Some(old) = keyboard.selected.take()
            && let Ok(mut button) = commands.get_entity(old)
        {
            button.remove::<Outline>();
        }
        focus.clear();
    }
    if transition.is_some_and(|transition| transition.blocks_input()) {
        return;
    }
    let active_modal = modal_scopes
        .iter()
        .filter(|(_, node, _)| node.display != Display::None)
        .max_by_key(|(_, _, z)| z.map_or(0, |z| z.0))
        .map(|(entity, _, _)| entity);
    let overlay = recovery
        .single()
        .ok()
        .or_else(|| context.single().ok())
        .or(active_modal);
    let eligible = |entity| {
        buttons
            .get(entity)
            .is_ok_and(|(node, visible, _)| visible.get() && node.size().cmpgt(Vec2::ZERO).all())
            && parents.iter_ancestors(entity).any(|parent| {
                overlay.map_or_else(|| scopes.contains(parent), |overlay| overlay == parent)
            })
    };
    if keyboard.selected.is_some()
        && focus.get() != keyboard.selected
        && let Some(old) = keyboard.selected.take()
        && let Ok(mut button) = commands.get_entity(old)
    {
        button.remove::<Outline>();
    }
    if keys.just_pressed(KeyCode::Tab) {
        let options = stack
            .uinodes
            .iter()
            .copied()
            .filter(|&entity| eligible(entity))
            .collect::<Vec<_>>();
        if options.is_empty() {
            return;
        }
        let reverse = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
        let current_focus = keyboard.selected.or_else(|| focus.get());
        let previous = current_focus
            .and_then(|selected| options.iter().position(|&entity| entity == selected));
        let index = match (previous, reverse) {
            (Some(index), false) => (index + 1) % options.len(),
            (Some(index), true) => (index + options.len() - 1) % options.len(),
            (None, false) => 0,
            (None, true) => options.len() - 1,
        };
        if let Some(old) = keyboard.selected
            && let Ok(mut button) = commands.get_entity(old)
        {
            button.remove::<Outline>();
        }
        let button = options[index];
        focus.set(button, FocusCause::Navigated);
        keyboard.selected = Some(button);
        commands
            .entity(button)
            .insert(Outline::new(Val::Px(2.0), Val::Px(2.0), PINK));
    }
    if keys.just_pressed(KeyCode::Space)
        && let Some(button) = keyboard.selected.filter(|&button| eligible(button))
        && buttons.get(button).is_ok_and(|(_, _, is_button)| is_button)
    {
        commands.entity(button).insert(Pressed);
        keyboard.pressed = Some(button);
    }
}

fn apply_font(
    font: Res<InterfaceFont>,
    mut text: Query<
        &mut TextFont,
        (
            Or<(With<Text>, With<TextSpan>)>,
            Added<TextFont>,
            Without<crate::script::console::ConsoleFont>,
        ),
    >,
) {
    for mut text in &mut text {
        if text.font == Default::default() {
            text.font = font.0.clone().into();
        }
    }
}

pub(crate) fn text(size: f32) -> TextFont {
    TextFont::from_font_size(FontSize::Px(size))
}

pub(crate) fn heading(size: f32) -> TextFont {
    text(size).with_font_weight(FontWeight::BOLD)
}

pub(crate) fn control_color(primary: bool, active: bool) -> Color {
    match (primary, active) {
        (true, true) => PINK_HOVER,
        (true, false) => PINK,
        (false, true) => SURFACE_HOVER,
        (false, false) => SURFACE,
    }
}

pub(crate) fn card() -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        padding: UiRect::all(Val::Px(12.0)),
        row_gap: Val::Px(7.0),
        border_radius: BorderRadius::all(Val::Px(12.0)),
        ..default()
    }
}

pub(crate) fn bridge_card(
    parent: &mut ChildSpawnerCommands,
    layout: Node,
    contents: impl FnOnce(&mut ChildSpawnerCommands),
) {
    parent
        .spawn((layout, BackgroundColor(CARD)))
        .with_children(|card| {
            card.spawn((Text::new("Bridge Stories"), heading(23.0), TextColor(CREAM)));
            scroll_panel(
                card,
                Node {
                    width: Val::Percent(100.0),
                    max_height: Val::Px(320.0),
                    overflow: Overflow::scroll_y(),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(7.0),
                    padding: UiRect::vertical(Val::Px(5.0)),
                    ..default()
                },
                (),
                contents,
            );
        });
}

/// Add a draggable track beside the clipped content. Reserve its gutter so
/// showing a scrollbar never changes the measured width of a text row.
pub(crate) fn scroll_panel(
    parent: &mut ChildSpawnerCommands,
    node: Node,
    surface: impl Bundle,
    contents: impl FnOnce(&mut ChildSpawnerCommands),
) {
    let shell = Node {
        width: node.width,
        max_width: node.max_width,
        height: node.height,
        max_height: node.max_height,
        min_height: Val::Px(0.0),
        border_radius: node.border_radius,
        flex_grow: node.flex_grow,
        flex_basis: node.flex_basis,
        flex_direction: FlexDirection::Column,
        ..default()
    };
    let padding_right = match node.padding.right {
        Val::Px(px) => Val::Px(px.max(19.0)),
        Val::Auto | Val::Percent(0.0) => Val::Px(19.0),
        other => other,
    };
    let scrollable = Node {
        width: Val::Percent(100.0),
        max_width: Val::Auto,
        height: Val::Auto,
        max_height: Val::Percent(100.0),
        min_height: Val::Px(0.0),
        flex_grow: 1.0,
        padding: UiRect {
            right: padding_right,
            ..node.padding
        },
        ..node
    };
    parent.spawn((shell, surface)).with_children(|wrapper| {
        let target = wrapper
            .spawn((scrollable, crate::hero_picker::ScrollPanel))
            .with_children(contents)
            .id();
        wrapper
            .spawn((
                VerticalScrollTrack,
                Scrollbar::new(target, ControlOrientation::Vertical, 28.0),
                Visibility::Hidden,
                ZIndex(1),
                BackgroundColor(CARD),
                Node {
                    position_type: PositionType::Absolute,
                    top: Val::Px(7.0),
                    bottom: Val::Px(7.0),
                    right: Val::Px(5.0),
                    width: Val::Px(9.0),
                    border_radius: BorderRadius::all(Val::Px(5.0)),
                    ..default()
                },
            ))
            .with_child((
                ScrollbarThumb {
                    border_radius: BorderRadius::all(Val::Px(5.0)),
                    ..default()
                },
                BackgroundColor(MUTED),
            ));
    });
}

fn show_scroll_tracks(
    mut tracks: Query<(&Scrollbar, &mut Visibility), With<VerticalScrollTrack>>,
    panels: Query<&ComputedNode, With<crate::hero_picker::ScrollPanel>>,
) {
    for (bar, mut visibility) in &mut tracks {
        let overflows = panels
            .get(bar.target)
            .is_ok_and(|panel| panel.content_size().y > panel.size().y + 1.0);
        visibility.set_if_neq(if overflows {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

fn animate_hover(
    time: Res<Time<Real>>,
    mut controls: Query<(
        &Hovered,
        Has<Pressed>,
        Has<InteractionDisabled>,
        &mut HoverMotion,
        &mut BackgroundColor,
        &mut BorderColor,
        &mut UiTransform,
    )>,
) {
    for (hovered, pressed, disabled, mut motion, mut fill, mut edge, mut transform) in &mut controls
    {
        let active = !disabled && (hovered.get() || pressed || motion.selected);
        let target = if active { 1.0 } else { 0.0 };
        let duration = motion.effect.transition_duration().max(0.001);
        let advance = time.delta_secs() / duration;
        let progress = motion.progress + (target - motion.progress).clamp(-advance, advance);
        let ease = 1.0 - (1.0 - progress).powi(3);
        let style = motion.effect.evaluate(HoverVisualState {
            ease,
            pressed,
            selected: motion.selected,
            disabled,
        });
        if motion.progress != progress {
            motion.progress = progress;
        }
        fill.set_if_neq(BackgroundColor(style.background));
        if let Some(border) = style.border {
            edge.set_if_neq(BorderColor::all(border));
        }
        let from = transform.scale.x;
        let max_delta = 0.06 * advance;
        let next = from + (style.scale - from).clamp(-max_delta, max_delta);
        if from != next {
            transform.scale = Vec2::splat(next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_scale_but_data_rows_tint_in_place() {
        let mut world = World::new();
        let mut clock = Time::<Real>::default();
        clock.advance_by(std::time::Duration::from_millis(60));
        world.insert_resource(clock);
        let button = world
            .spawn((
                HoverMotion::button(false),
                Hovered(true),
                BackgroundColor(SURFACE),
            ))
            .id();
        let row = world
            .spawn((HoverMotion::data(), Hovered(true), BackgroundColor(CARD)))
            .id();
        world.run_system_cached(animate_hover).unwrap();
        assert!(world.get::<UiTransform>(button).unwrap().scale.x > 1.0);
        assert_eq!(world.get::<UiTransform>(row).unwrap().scale, Vec2::ONE);
        assert_ne!(world.get::<BackgroundColor>(row).unwrap().0, CARD);
        world.entity_mut(button).insert(Hovered(false));
        world.entity_mut(row).insert(Hovered(false));
        world.run_system_cached(animate_hover).unwrap();
        assert_eq!(world.get::<UiTransform>(button).unwrap().scale, Vec2::ONE);
        assert_eq!(world.get::<BackgroundColor>(row).unwrap().0, CARD);
    }

    #[test]
    fn tab_navigation_advances_from_click_or_enter_input_focus() {
        use bevy::state::app::StatesPlugin;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<crate::menu::Screen>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .init_resource::<UiStack>()
            .add_systems(Update, navigate_menu);

        let scope = app.world_mut().spawn(FocusScope).id();
        let make_button = |app: &mut App| {
            let computed = ComputedNode {
                size: Vec2::new(100.0, 32.0),
                ..default()
            };
            app.world_mut()
                .spawn((
                    Button,
                    computed,
                    InheritedVisibility::VISIBLE,
                    ChildOf(scope),
                ))
                .id()
        };
        let first = make_button(&mut app);
        let second = make_button(&mut app);
        let third = make_button(&mut app);
        app.world_mut().resource_mut::<UiStack>().uinodes = vec![first, second, third];
        app.update();

        // Clicking `second` sets InputFocus without prior Tab navigation; Tab should advance to `third`.
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(second, FocusCause::Pressed);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Tab);
        app.update();
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(third));
        assert!(app.world().entity(third).contains::<Outline>());

        // Moving InputFocus programmatically (like Enter advancing a field) clears old Outline and Tab continues from `first`.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(first, FocusCause::Navigated);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Tab);
        app.update();
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(second));
        assert!(!app.world().entity(third).contains::<Outline>());
        assert!(app.world().entity(second).contains::<Outline>());
    }
}
