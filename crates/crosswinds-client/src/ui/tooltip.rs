//! Shared tooltip traits, cursor-following edge-flipping placement, and generic
//! static hover tooltips reusable across menus and HUD overlays.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui::{CalculatedClip, UiGlobalTransform, UiScale, UiStack},
    window::PrimaryWindow,
};

use crate::{
    script::{ScriptInput, console::Interactive},
    ui::hud_input::{self, HudPointer},
    ui_style as style,
    view_transition::ViewTransition,
};

pub(crate) const DEFAULT_CURSOR_OFFSET: Vec2 = Vec2::new(14.0, 18.0);
pub(crate) const DEFAULT_EDGE_MARGIN: f32 = 8.0;
const STATIC_TOOLTIP_MAX_WIDTH: f32 = 280.0;
const STATIC_TOOLTIP_FALLBACK_SIZE: Vec2 = Vec2::new(220.0, 56.0);

/// Structured content rendered by a floating tooltip popup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TooltipContent {
    pub(crate) title: String,
    pub(crate) body: Option<String>,
    pub(crate) footer: Option<String>,
}

impl TooltipContent {
    pub(crate) fn single_line(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: None,
            footer: None,
        }
    }

    pub(crate) fn new(
        title: impl Into<String>,
        body: impl Into<String>,
        footer: impl Into<String>,
    ) -> Self {
        let body = body.into();
        let footer = footer.into();
        Self {
            title: title.into(),
            body: (!body.is_empty()).then_some(body),
            footer: (!footer.is_empty()).then_some(footer),
        }
    }
}

/// Trait for UI descriptors and widgets that provide structured tooltip content.
pub(crate) trait TooltipProvider {
    fn tooltip_content(&self) -> TooltipContent;
}

/// Trait for hoverable UI components that trigger a cursor-following tooltip.
pub(crate) trait HoverTooltip: Component {
    fn requires_alt(&self) -> bool {
        false
    }

    fn cursor_offset(&self) -> Vec2 {
        DEFAULT_CURSOR_OFFSET
    }
}

/// Drop-in component for any UI widget that wants a static cursor-following tooltip.
#[derive(Component, Clone, Debug)]
#[require(Hovered)]
pub(crate) struct StaticTooltip {
    content: TooltipContent,
    require_alt: bool,
}

impl StaticTooltip {
    pub(crate) fn new(content: TooltipContent) -> Self {
        Self {
            content,
            require_alt: false,
        }
    }

    pub(crate) fn text(title: impl Into<String>) -> Self {
        Self::new(TooltipContent::single_line(title))
    }

    #[allow(dead_code)]
    pub(crate) fn with_require_alt(mut self, require_alt: bool) -> Self {
        self.require_alt = require_alt;
        self
    }
}

impl TooltipProvider for StaticTooltip {
    fn tooltip_content(&self) -> TooltipContent {
        self.content.clone()
    }
}

impl HoverTooltip for StaticTooltip {
    fn requires_alt(&self) -> bool {
        self.require_alt
    }
}

/// Resolved UI-logical top-left placement for a cursor-following tooltip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TooltipPlacement {
    pub(crate) position: Vec2,
    pub(crate) flipped_x: bool,
    pub(crate) flipped_y: bool,
}

/// Converts a `ComputedNode`'s physical size into UI logical coordinates
/// (`Val::Px` units), falling back when the node has not been laid out yet.
pub(crate) fn measured_ui_size(computed: &ComputedNode, fallback: Vec2) -> Vec2 {
    if computed.size().cmpgt(Vec2::ZERO).all() {
        computed.size() * computed.inverse_scale_factor()
    } else {
        fallback
    }
}

/// Viewport dimensions in UI logical coordinates (`Val::Px` units).
pub(crate) fn ui_viewport(window: &Window, ui_scale: f32) -> Vec2 {
    let scale = ui_scale.max(0.1);
    Vec2::new(window.width() / scale, window.height() / scale)
}

/// Maximum tooltip width that stays within the horizontal viewport margins.
pub(crate) fn max_width_for_viewport(viewport_width: f32, preferred_max: f32, margin: f32) -> f32 {
    let available = (viewport_width - 2.0 * margin).max(120.0);
    preferred_max.min(available)
}

/// Places a floating tooltip relative to `cursor` in UI logical coordinates.
///
/// Prefers the right and below sides of the cursor. When the tooltip would hit
/// a window edge, it flips to the opposite side of the cursor and double-checks
/// whether the opposite side has enough room to render completely. If neither
/// side fits (for example, after resizing the window narrow), it picks the side
/// with more room and clamps inside `[margin, viewport - margin - tooltip_size]`
/// so the tooltip never clips or overflows outside the viewport.
pub(crate) fn place_tooltip_around_cursor(
    cursor: Vec2,
    tooltip_size: Vec2,
    viewport: Vec2,
    offset: Vec2,
    margin: f32,
) -> TooltipPlacement {
    let (x, flipped_x) = place_axis(cursor.x, tooltip_size.x, viewport.x, offset.x, margin);
    let (y, flipped_y) = place_axis(cursor.y, tooltip_size.y, viewport.y, offset.y, margin);
    TooltipPlacement {
        position: Vec2::new(x, y),
        flipped_x,
        flipped_y,
    }
}

fn place_axis(
    cursor: f32,
    tip_len: f32,
    viewport_len: f32,
    offset: f32,
    margin: f32,
) -> (f32, bool) {
    let min_bound = margin;
    let max_edge = (viewport_len - margin).max(min_bound);
    let max_start = (max_edge - tip_len).max(min_bound);

    let positive = cursor + offset;
    let positive_fits = positive >= min_bound && positive + tip_len <= max_edge;
    if positive_fits {
        return (positive, false);
    }

    let negative = cursor - offset - tip_len;
    let negative_fits = negative >= min_bound && negative + tip_len <= max_edge;
    if negative_fits {
        return (negative, true);
    }

    // Double-check both sides when neither side fits cleanly (e.g., narrow/resized
    // window): choose whichever side has more room and clamp within safe bounds.
    let space_positive = max_edge - (cursor + offset);
    let space_negative = (cursor - offset) - min_bound;
    if space_negative > space_positive {
        (negative.clamp(min_bound, max_start), true)
    } else {
        (positive.clamp(min_bound, max_start), false)
    }
}

#[derive(Component)]
pub(crate) struct StaticTooltipPopup;

#[derive(Component)]
pub(crate) struct StaticTooltipLine(pub(crate) usize);

pub(crate) struct TooltipPlugin;

impl Plugin for TooltipPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_static_tooltip).add_systems(
            PostUpdate,
            update_static_tooltips.before(bevy::ui::UiSystems::Prepare),
        );
    }
}

fn spawn_static_tooltip(mut commands: Commands) {
    commands
        .spawn((
            StaticTooltipPopup,
            GlobalZIndex(55),
            Pickable::IGNORE,
            Visibility::Hidden,
            BackgroundColor(style::PANEL.with_alpha(0.96)),
            BorderColor::all(style::RULE),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                max_width: Val::Px(STATIC_TOOLTIP_MAX_WIDTH),
                flex_direction: FlexDirection::Column,
                padding: UiRect::axes(Val::Px(10.0), Val::Px(7.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(7.0)),
                row_gap: Val::Px(3.0),
                ..default()
            },
        ))
        .with_children(|popup| {
            for (index, (font, color)) in [
                (style::heading(14.0), style::CREAM),
                (style::text(12.0), style::CREAM),
                (style::text(11.0), style::MUTED),
            ]
            .into_iter()
            .enumerate()
            {
                popup.spawn((
                    StaticTooltipLine(index),
                    Pickable::IGNORE,
                    Text::default(),
                    font,
                    TextColor(color),
                    Node {
                        display: Display::None,
                        ..default()
                    },
                ));
            }
        });
}

type StaticTooltipSources<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static StaticTooltip,
        &'static Hovered,
        &'static InheritedVisibility,
        &'static Visibility,
        &'static Node,
        &'static ComputedNode,
        &'static UiGlobalTransform,
    ),
    (Without<StaticTooltipPopup>, Without<StaticTooltipLine>),
>;

type StaticTooltipUiNodes<'w, 's> = Query<
    'w,
    's,
    (
        &'static ComputedNode,
        &'static UiGlobalTransform,
        Option<&'static Pickable>,
        &'static InheritedVisibility,
        Option<&'static CalculatedClip>,
    ),
>;

type StaticTooltipModalScopes<'w, 's> = Query<
    'w,
    's,
    &'static Node,
    (
        With<style::ModalFocusScope>,
        Without<StaticTooltipPopup>,
        Without<StaticTooltipLine>,
    ),
>;

type StaticTooltipPopupQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Visibility,
        &'static mut Node,
        &'static ComputedNode,
    ),
    (With<StaticTooltipPopup>, Without<StaticTooltipLine>),
>;

fn update_static_tooltips(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    stack: Option<Res<UiStack>>,
    viewport: Option<Res<crate::too_small::ViewportFit>>,
    (identity, screen, transition, script, console): (
        Option<Res<crate::campaign_identity::Identity>>,
        Option<Res<State<crate::menu::Screen>>>,
        Option<Res<ViewTransition>>,
        Option<Res<ScriptInput>>,
        Option<Res<Interactive>>,
    ),
    (context_overlays, modal_scopes, ui_nodes): (
        Query<(), With<crate::player_context::ContextOverlay>>,
        StaticTooltipModalScopes,
        StaticTooltipUiNodes,
    ),
    pointer: HudPointer,
    windows: Query<&Window, With<PrimaryWindow>>,
    ui_scale: Option<Res<UiScale>>,
    sources: StaticTooltipSources,
    mut popup: StaticTooltipPopupQuery,
    mut lines: Query<(&StaticTooltipLine, &mut Text, &mut Node), Without<StaticTooltipPopup>>,
) {
    let Ok((mut vis, mut node, computed)) = popup.single_mut() else {
        return;
    };
    let modal_open =
        identity
            .as_deref()
            .zip(screen.as_deref())
            .is_some_and(|(identity, screen)| {
                crate::campaign_account_ui::modal_open(identity, *screen.get())
            })
            || modal_scopes
                .iter()
                .any(|modal| modal.display != Display::None)
            || !context_overlays.is_empty()
            || transition
                .as_deref()
                .is_some_and(ViewTransition::blocks_input)
            || console.as_deref().is_some_and(|console| console.open);
    if !crate::too_small::fits(viewport) || modal_open {
        vis.set_if_neq(Visibility::Hidden);
        return;
    }
    let pointer_phys = pointer.position();
    let virtual_pointer = script.as_deref().is_some_and(ScriptInput::is_dispatching);
    let alt_pressed = keys
        .as_deref()
        .is_some_and(|keys| keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight));
    let hovered = if let Some(stack) = stack.as_deref().filter(|stack| !stack.uinodes.is_empty()) {
        stack
            .uinodes
            .iter()
            .rev()
            .find_map(|id| {
                sources
                    .get(*id)
                    .ok()
                    .filter(|(_, _, h, iv, _, _, _, _)| h.get() && iv.get())
            })
            .or_else(|| {
                if !virtual_pointer {
                    return None;
                }
                let pos = pointer_phys?;
                for &id in stack.uinodes.iter().rev() {
                    let Ok((computed, transform, pickable, iv, clip)) = ui_nodes.get(id) else {
                        continue;
                    };
                    if !iv.get()
                        || !computed.size().cmpgt(Vec2::ZERO).all()
                        || pickable.is_some_and(|p| !p.is_hoverable && !p.should_block_lower)
                    {
                        continue;
                    }
                    if clip.is_some_and(|clip| !clip.contains_point(pos)) {
                        continue;
                    }
                    if !hud_input::hit(pos, computed, transform).is_some_and(hud_input::inside) {
                        continue;
                    }
                    if let Ok(source) = sources.get(id) {
                        return Some(source);
                    }
                    if pickable.is_none_or(|p| p.should_block_lower) {
                        return None;
                    }
                }
                None
            })
    } else {
        sources.iter().find(|(_, _, h, _, visibility, node, _, _)| {
            h.get() && node.display != Display::None && **visibility != Visibility::Hidden
        })
    };

    let Some((_, source, _, _, _, _, _, _)) = hovered else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    if source.requires_alt() && !alt_pressed {
        vis.set_if_neq(Visibility::Hidden);
        return;
    }
    let Ok(window) = windows.single() else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    let scale = ui_scale.map_or(1.0, |scale| scale.0).max(0.1);
    let Some(cursor) = pointer.ui_position(scale) else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };

    let content = source.tooltip_content();
    for (line, mut text, mut line_node) in &mut lines {
        let value = match line.0 {
            0 => Some(content.title.as_str()),
            1 => content.body.as_deref(),
            2 => content.footer.as_deref(),
            _ => None,
        };
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            text.set_if_neq(Text::new(value));
            if line_node.display != Display::Flex {
                line_node.display = Display::Flex;
            }
        } else if line_node.display != Display::None {
            line_node.display = Display::None;
        }
    }

    let viewport = ui_viewport(window, scale);
    let max_width =
        max_width_for_viewport(viewport.x, STATIC_TOOLTIP_MAX_WIDTH, DEFAULT_EDGE_MARGIN);
    node.max_width = Val::Px(max_width);
    let tip_size = measured_ui_size(
        computed,
        Vec2::new(
            STATIC_TOOLTIP_FALLBACK_SIZE.x.min(max_width),
            STATIC_TOOLTIP_FALLBACK_SIZE.y,
        ),
    );
    let placement = place_tooltip_around_cursor(
        cursor,
        tip_size,
        viewport,
        source.cursor_offset(),
        DEFAULT_EDGE_MARGIN,
    );
    node.left = Val::Px(placement.position.x);
    node.top = Val::Px(placement.position.y);
    vis.set_if_neq(Visibility::Inherited);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_right_and_below_when_space_allows() {
        let placement = place_tooltip_around_cursor(
            Vec2::new(200.0, 150.0),
            Vec2::new(316.0, 120.0),
            Vec2::new(1280.0, 720.0),
            DEFAULT_CURSOR_OFFSET,
            DEFAULT_EDGE_MARGIN,
        );
        assert_eq!(placement.position, Vec2::new(214.0, 168.0));
        assert!(!placement.flipped_x);
        assert!(!placement.flipped_y);
    }

    #[test]
    fn flips_left_and_above_when_hitting_right_or_bottom_edges() {
        let viewport = Vec2::new(1280.0, 720.0);
        let tip = Vec2::new(316.0, 140.0);
        let placement = place_tooltip_around_cursor(
            Vec2::new(1120.0, 650.0),
            tip,
            viewport,
            Vec2::new(16.0, 16.0),
            DEFAULT_EDGE_MARGIN,
        );
        assert!(placement.flipped_x);
        assert!(placement.flipped_y);
        assert_eq!(placement.position.x, 1120.0 - 16.0 - 316.0);
        assert_eq!(placement.position.y, 650.0 - 16.0 - 140.0);
        assert!(placement.position.x >= DEFAULT_EDGE_MARGIN);
        assert!(placement.position.y >= DEFAULT_EDGE_MARGIN);
        assert!(placement.position.x + tip.x <= viewport.x - DEFAULT_EDGE_MARGIN);
        assert!(placement.position.y + tip.y <= viewport.y - DEFAULT_EDGE_MARGIN);
    }

    #[test]
    fn double_checks_opposite_side_and_clamps_on_narrow_resized_window() {
        // Window resized to 500x360 with a 316x160 tooltip and cursor near the center:
        // neither right (250+16+316 = 582 > 492) nor left (250-16-316 = -82 < 8) fits!
        let viewport = Vec2::new(500.0, 360.0);
        let tip = Vec2::new(316.0, 160.0);
        for cursor in [
            Vec2::new(250.0, 180.0),
            Vec2::new(190.0, 175.0),
            Vec2::new(310.0, 195.0),
            Vec2::new(4.0, 4.0),
            Vec2::new(496.0, 356.0),
        ] {
            let placement = place_tooltip_around_cursor(
                cursor,
                tip,
                viewport,
                Vec2::new(16.0, 16.0),
                DEFAULT_EDGE_MARGIN,
            );
            assert!(
                placement.position.x >= DEFAULT_EDGE_MARGIN,
                "x clipped left for cursor {cursor:?}: {:?}",
                placement
            );
            assert!(
                placement.position.x + tip.x <= viewport.x - DEFAULT_EDGE_MARGIN,
                "x clipped right for cursor {cursor:?}: {:?}",
                placement
            );
            assert!(
                placement.position.y >= DEFAULT_EDGE_MARGIN,
                "y clipped top for cursor {cursor:?}: {:?}",
                placement
            );
            assert!(
                placement.position.y + tip.y <= viewport.y - DEFAULT_EDGE_MARGIN,
                "y clipped bottom for cursor {cursor:?}: {:?}",
                placement
            );
        }
    }

    #[test]
    fn static_tooltip_respects_stack_occlusion_and_overlays() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TooltipPlugin))
            .init_resource::<UiStack>();
        let mut window = Window {
            resolution: bevy::window::WindowResolution::new(1280, 720),
            ..default()
        };
        window.set_cursor_position(Some(Vec2::new(100.0, 100.0)));
        app.world_mut().spawn((window, PrimaryWindow));
        app.update();

        // Spawn a tooltip source laid out at (100, 100) with Hovered(false) (occluded by another UI node).
        let computed = ComputedNode {
            size: Vec2::new(120.0, 40.0),
            ..default()
        };
        let transform = UiGlobalTransform::from(bevy::math::Affine2::from_translation(Vec2::new(
            100.0, 100.0,
        )));
        let source = app
            .world_mut()
            .spawn((
                StaticTooltip::text("Please log in"),
                Hovered(false),
                Visibility::Inherited,
                InheritedVisibility::VISIBLE,
                Node::default(),
                computed,
                transform,
            ))
            .id();
        let occluder = app
            .world_mut()
            .spawn((
                Node::default(),
                computed,
                transform,
                InheritedVisibility::VISIBLE,
                Pickable::default(),
            ))
            .id();
        app.world_mut().resource_mut::<UiStack>().uinodes = vec![source, occluder];
        app.update();

        let popup_vis = |app: &mut App| {
            *app.world_mut()
                .query_filtered::<&Visibility, With<StaticTooltipPopup>>()
                .single(app.world())
                .unwrap()
        };
        // Must stay hidden when Hovered(false) even though cursor overlaps source's rect.
        assert_eq!(popup_vis(&mut app), Visibility::Hidden);

        // When actually hovered, tooltip shows — then hides when ContextOverlay is present.
        app.world_mut().entity_mut(source).insert(Hovered(true));
        app.update();
        assert_eq!(popup_vis(&mut app), Visibility::Inherited);

        let context = app
            .world_mut()
            .spawn(crate::player_context::ContextOverlay)
            .id();
        app.update();
        assert_eq!(popup_vis(&mut app), Visibility::Hidden);

        app.world_mut().entity_mut(context).despawn();
        app.update();
        assert_eq!(popup_vis(&mut app), Visibility::Inherited);
    }
}
