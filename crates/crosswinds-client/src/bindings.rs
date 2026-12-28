use bevy::prelude::*;

use crate::settings::PlayerSettings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    Forward,
    Back,
    Left,
    Right,
    Attack,
    Ability(usize),
    Rank(usize),
    Recall,
    Shop,
    Relic,
}

pub(crate) const ALL: [Control; 16] = [
    Control::Forward,
    Control::Back,
    Control::Left,
    Control::Right,
    Control::Attack,
    Control::Ability(0),
    Control::Ability(1),
    Control::Ability(2),
    Control::Ability(3),
    Control::Rank(0),
    Control::Rank(1),
    Control::Rank(2),
    Control::Rank(3),
    Control::Recall,
    Control::Shop,
    Control::Relic,
];

impl Control {
    pub(crate) fn name(self) -> String {
        match self {
            Self::Forward => "Move forward".into(),
            Self::Back => "Move back".into(),
            Self::Left => "Move left".into(),
            Self::Right => "Move right".into(),
            Self::Attack => "Basic attack".into(),
            Self::Ability(slot) => format!("Ability {}", slot + 1),
            Self::Rank(slot) => format!("Rank ability {}", slot + 1),
            Self::Recall => "Base recall".into(),
            Self::Shop => "Item shop".into(),
            Self::Relic => "Active relic".into(),
        }
    }

    fn field(self, values: &PlayerSettings) -> &str {
        match self {
            Self::Forward => &values.move_forward,
            Self::Back => &values.move_back,
            Self::Left => &values.move_left,
            Self::Right => &values.move_right,
            Self::Attack => &values.basic_attack,
            Self::Ability(slot) => &values.ability_keys[slot],
            Self::Rank(slot) => &values.rank_keys[slot],
            Self::Recall => &values.recall_key,
            Self::Shop => &values.shop_key,
            Self::Relic => &values.relic_key,
        }
    }

    fn field_mut(self, values: &mut PlayerSettings) -> &mut String {
        match self {
            Self::Forward => &mut values.move_forward,
            Self::Back => &mut values.move_back,
            Self::Left => &mut values.move_left,
            Self::Right => &mut values.move_right,
            Self::Attack => &mut values.basic_attack,
            Self::Ability(slot) => &mut values.ability_keys[slot],
            Self::Rank(slot) => &mut values.rank_keys[slot],
            Self::Recall => &mut values.recall_key,
            Self::Shop => &mut values.shop_key,
            Self::Relic => &mut values.relic_key,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeyBinding(&'static str, KeyCode, Option<KeyCode>);

impl KeyBinding {
    pub(crate) fn label(self) -> &'static str {
        self.0
    }

    pub(crate) fn pressed(self, keys: &ButtonInput<KeyCode>) -> bool {
        (keys.pressed(self.1) && !self.reserved_for_role_camera(keys))
            || self.2.is_some_and(|key| keys.pressed(key))
    }

    pub(crate) fn just_pressed(self, keys: &ButtonInput<KeyCode>) -> bool {
        (keys.just_pressed(self.1) && !self.reserved_for_role_camera(keys))
            || self.2.is_some_and(|key| keys.just_pressed(key))
    }

    pub(crate) fn reserved_for_role_camera(self, keys: &ButtonInput<KeyCode>) -> bool {
        crate::role_camera::reserves_key(keys, self.1)
    }

    pub(crate) fn from_key(key: KeyCode) -> Option<Self> {
        OPTIONS
            .iter()
            .copied()
            .find(|binding| binding.1 == key || binding.2 == Some(key))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Bindings([KeyBinding; ALL.len()]);

impl Bindings {
    pub(crate) fn parse(values: &PlayerSettings) -> Option<Self> {
        let mut bindings = [OPTIONS[0]; ALL.len()];
        for (index, control) in ALL.into_iter().enumerate() {
            let key = control.field(values).trim();
            let binding = OPTIONS
                .iter()
                .copied()
                .find(|binding| binding.0.eq_ignore_ascii_case(key))?;
            if bindings[..index].contains(&binding) {
                return None;
            }
            bindings[index] = binding;
        }
        Some(Self(bindings))
    }

    pub(crate) fn get(self, control: Control) -> KeyBinding {
        self.0[ALL
            .iter()
            .position(|&item| item == control)
            .expect("named control")]
    }

    pub(crate) fn rebind(
        &mut self,
        values: &mut PlayerSettings,
        control: Control,
        key: KeyBinding,
    ) {
        let previous = self.get(control);
        if let Some(other) = ALL
            .into_iter()
            .find(|&other| other != control && self.get(other) == key)
        {
            *other.field_mut(values) = previous.label().to_owned();
        }
        *control.field_mut(values) = key.label().to_owned();
        *self = Self::parse(values).expect("swap keeps bindings unique");
    }
}

const OPTIONS: &[KeyBinding] = {
    use KeyCode::*;
    &[
        KeyBinding("A", KeyA, None),
        KeyBinding("B", KeyB, None),
        KeyBinding("C", KeyC, None),
        KeyBinding("D", KeyD, None),
        KeyBinding("E", KeyE, None),
        KeyBinding("F", KeyF, None),
        KeyBinding("G", KeyG, None),
        KeyBinding("H", KeyH, None),
        KeyBinding("I", KeyI, None),
        KeyBinding("J", KeyJ, None),
        KeyBinding("K", KeyK, None),
        KeyBinding("L", KeyL, None),
        KeyBinding("M", KeyM, None),
        KeyBinding("N", KeyN, None),
        KeyBinding("O", KeyO, None),
        KeyBinding("P", KeyP, None),
        KeyBinding("Q", KeyQ, None),
        KeyBinding("R", KeyR, None),
        KeyBinding("S", KeyS, None),
        KeyBinding("T", KeyT, None),
        KeyBinding("U", KeyU, None),
        KeyBinding("V", KeyV, None),
        KeyBinding("W", KeyW, None),
        KeyBinding("X", KeyX, None),
        KeyBinding("Y", KeyY, None),
        KeyBinding("Z", KeyZ, None),
        KeyBinding("0", Digit0, Some(Numpad0)),
        KeyBinding("1", Digit1, Some(Numpad1)),
        KeyBinding("2", Digit2, Some(Numpad2)),
        KeyBinding("3", Digit3, Some(Numpad3)),
        KeyBinding("4", Digit4, Some(Numpad4)),
        KeyBinding("5", Digit5, Some(Numpad5)),
        KeyBinding("6", Digit6, Some(Numpad6)),
        KeyBinding("7", Digit7, Some(Numpad7)),
        KeyBinding("8", Digit8, Some(Numpad8)),
        KeyBinding("9", Digit9, Some(Numpad9)),
        KeyBinding("F1", F1, None),
        KeyBinding("F2", F2, None),
        KeyBinding("F3", F3, None),
        KeyBinding("F4", F4, None),
        KeyBinding("F5", F5, None),
        KeyBinding("F12", F12, None),
        KeyBinding("Up", ArrowUp, None),
        KeyBinding("Down", ArrowDown, None),
        KeyBinding("Left", ArrowLeft, None),
        KeyBinding("Right", ArrowRight, None),
        KeyBinding("Space", Space, None),
        KeyBinding("Left Shift", ShiftLeft, None),
        KeyBinding("Right Shift", ShiftRight, None),
        KeyBinding("Left Ctrl", ControlLeft, None),
        KeyBinding("Right Ctrl", ControlRight, None),
        KeyBinding("[", BracketLeft, None),
        KeyBinding("]", BracketRight, None),
        KeyBinding(";", Semicolon, None),
        KeyBinding("'", Quote, None),
        KeyBinding(",", Comma, None),
        KeyBinding(".", Period, None),
        KeyBinding("/", Slash, None),
        KeyBinding("-", Minus, None),
        KeyBinding("=", Equal, None),
    ]
};
