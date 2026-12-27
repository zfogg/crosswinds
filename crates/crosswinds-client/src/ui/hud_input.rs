use bevy::{ecs::system::SystemParam, prelude::*, ui::UiGlobalTransform, window::PrimaryWindow};

use crate::script::{ScriptInput, console::Interactive};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum CursorMode {
    #[default]
    Menu,
    Aim,
    CombatHud,
    Scoreboard,
}

/// A modal takes ownership of the cursor before gameplay or the scoreboard can use it.
#[derive(Clone, Copy, Component)]
pub(crate) enum MatchModal {
    #[allow(dead_code)] // The item shop will attach this to its open overlay.
    ItemShop,
}

impl CursorMode {
    pub(crate) fn playing(
        keys: &ButtonInput<KeyCode>,
        focused: bool,
        alive: bool,
        modal: bool,
    ) -> Self {
        if !focused || modal || keys.just_pressed(KeyCode::Escape) {
            Self::Menu
        } else if keys.pressed(KeyCode::Tab) {
            Self::Scoreboard
        } else if alive && keys.pressed(KeyCode::AltLeft) {
            Self::CombatHud
        } else {
            Self::Aim
        }
    }

    pub(crate) fn is_hud(self) -> bool {
        matches!(self, Self::CombatHud | Self::Scoreboard)
    }
}

#[derive(SystemParam)]
pub(crate) struct HudPointer<'w, 's> {
    window: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    script: Option<Res<'w, ScriptInput>>,
    console: Option<Res<'w, Interactive>>,
}

impl HudPointer<'_, '_> {
    pub(crate) fn logical_position(&self) -> Option<Vec2> {
        let window = self.window.single().ok()?;
        if let Some(console) = self
            .console
            .as_deref()
            .filter(|console| console.open || console.needs_device())
        {
            console
                .pointer()
                .or_else(|| self.script.as_deref().and_then(ScriptInput::pointer))
        } else if let Some(script) = self
            .script
            .as_deref()
            .filter(|script| script.is_dispatching())
        {
            script.pointer()
        } else {
            window.cursor_position()
        }
    }

    pub(crate) fn ui_position(&self, ui_scale: f32) -> Option<Vec2> {
        Some(self.logical_position()? / ui_scale.max(0.1))
    }

    pub(crate) fn position(&self) -> Option<Vec2> {
        let window = self.window.single().ok()?;
        Some(self.logical_position()? * window.scale_factor())
    }
}

pub(crate) fn hit(point: Vec2, node: &ComputedNode, transform: &UiGlobalTransform) -> Option<Vec2> {
    node.normalize_point(*transform, point)
        .filter(|point| point.is_finite())
        .map(|point| point + Vec2::splat(0.5))
}

pub(crate) fn inside(point: Vec2) -> bool {
    point.cmpge(Vec2::ZERO).all() && point.cmple(Vec2::ONE).all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alt_owns_the_combat_cursor_only_while_alive_and_focused() {
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::AltLeft);
        keys.press(KeyCode::ShiftLeft);
        assert_eq!(
            CursorMode::playing(&keys, true, true, false),
            CursorMode::CombatHud
        );
        assert_eq!(
            CursorMode::playing(&keys, true, false, false),
            CursorMode::Aim
        );
        assert_eq!(
            CursorMode::playing(&keys, false, true, false),
            CursorMode::Menu
        );
        assert_eq!(
            CursorMode::playing(&keys, true, true, true),
            CursorMode::Menu
        );
        keys.release(KeyCode::AltLeft);
        assert_eq!(
            CursorMode::playing(&keys, true, true, false),
            CursorMode::Aim
        );
    }

    #[test]
    fn scoreboard_owns_the_cursor_even_when_dead_and_yields_to_modals() {
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::AltLeft);
        keys.press(KeyCode::Tab);
        assert_eq!(
            CursorMode::playing(&keys, true, false, false),
            CursorMode::Scoreboard
        );
        assert_eq!(
            CursorMode::playing(&keys, true, true, true),
            CursorMode::Menu
        );
        keys.press(KeyCode::Escape);
        assert_eq!(
            CursorMode::playing(&keys, true, true, false),
            CursorMode::Menu
        );
    }
}
