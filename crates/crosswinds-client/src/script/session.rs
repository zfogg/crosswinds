use bevy::prelude::*;
use crosswinds_sim::HeroId;

use crate::menu::{Screen, keyboard_destination};

use super::{Button, Gesture, Instruction};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum MatchMode {
    BotMatch,
    Campaign,
    Arena,
}

impl MatchMode {
    pub(super) fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "bot-match" => Ok(Self::BotMatch),
            "campaign" => Ok(Self::Campaign),
            "arena" => Ok(Self::Arena),
            _ => Err("expected bot-match, campaign, or arena".into()),
        }
    }

    pub(super) fn starting_hero(self) -> Result<HeroId, &'static str> {
        match self {
            Self::BotMatch => Ok(HeroId::Sable),
            Self::Campaign => Err("campaign is not available yet"),
            Self::Arena => Err("arena is not available yet"),
        }
    }
}

pub(super) fn validate(commands: &[(usize, Instruction)], initial: Screen) -> Result<(), String> {
    let (first_line, first) = &commands[0];
    if initial == Screen::Title && !matches!(first, Instruction::NewGame(_)) {
        return Err(format!(
            "{first_line}: scripts launched at the title screen must begin with new game: bot-match"
        ));
    }
    let mut screens = vec![initial];
    let mut held = Vec::new();
    let mut rebind_possible = false;
    for (index, (line, instruction)) in commands.iter().cloned().enumerate() {
        let invalid = |reason| format!("{line}: {reason}");
        match instruction {
            Instruction::NewGame(mode) => {
                if screens != [Screen::Title] {
                    return Err(invalid("a new game can only start from the title screen"));
                }
                mode.starting_hero().map_err(invalid)?;
                screens = vec![Screen::Playing];
                held.clear();
                rebind_possible = false;
            }
            Instruction::QuitGame => {
                screens = vec![Screen::Title];
                held.clear();
                rebind_possible = false;
            }
            Instruction::QuitCrosswinds if index + 1 != commands.len() => {
                return Err(invalid("quit: crosswinds must be the final command"));
            }
            Instruction::SelectCamera(_)
            | Instruction::SelectPlayer(_)
            | Instruction::ResetCameraPlayer
            | Instruction::ResetCameraView
                if !screens.iter().any(|screen| screen.match_is_live()) =>
            {
                return Err(invalid("seat and camera commands require an active match"));
            }
            Instruction::Button(button, Gesture::Up) => held.retain(|&key| key != button),
            Instruction::Button(button, gesture) => {
                if !held.contains(&button) {
                    rebind_possible |= button == Button::Mouse(MouseButton::Left)
                        && screens.iter().any(|&screen| settings(screen));
                    update_screens(&mut screens, button, rebind_possible);
                }
                if gesture == Gesture::Down && !held.contains(&button) {
                    held.push(button);
                } else if gesture == Gesture::Tap {
                    held.retain(|&key| key != button);
                }
            }
            Instruction::Speed(_) if !screens.contains(&Screen::Playing) => {
                return Err(invalid("speed requires a local Bot Match during gameplay"));
            }
            Instruction::Assert(_) | Instruction::Wait(_, _)
                if !screens
                    .iter()
                    .any(|screen| screen.match_is_live() || *screen == Screen::Results) =>
            {
                return Err(invalid("a combat-body check requires a match"));
            }
            Instruction::Sleep(seconds) if seconds > 0.0 => allow_results(&mut screens),
            Instruction::Wait(_, _) => allow_results(&mut screens),
            Instruction::Objective(_)
            | Instruction::Navigate { wait: true, .. }
            | Instruction::JoinNavigation => allow_results(&mut screens),
            _ => {}
        }
    }
    Ok(())
}

fn settings(screen: Screen) -> bool {
    matches!(screen, Screen::TitleSettings | Screen::MatchSettings)
}

fn update_screens(screens: &mut Vec<Screen>, button: Button, rebind_possible: bool) {
    let mut next = Vec::new();
    let mut include = |screen| {
        if !next.contains(&screen) {
            next.push(screen);
        }
    };
    for screen in screens.drain(..) {
        match button {
            Button::Key(key) => {
                // Escape can go back from settings or cancel a pending key binding.
                if key == KeyCode::Escape && settings(screen) {
                    if rebind_possible {
                        include(screen);
                    }
                    include(if screen == Screen::TitleSettings {
                        Screen::Title
                    } else {
                        Screen::EscMenu
                    });
                } else {
                    include(keyboard_destination(screen, key));
                }
            }
            Button::Mouse(MouseButton::Left) => {
                for &destination in mouse_destinations(screen) {
                    include(destination);
                }
            }
            Button::Mouse(_) => include(screen),
        }
    }
    *screens = next;
}

fn mouse_destinations(screen: Screen) -> &'static [Screen] {
    match screen {
        Screen::Title => &[
            Screen::Title,
            Screen::TitleSettings,
            Screen::Heroes,
            Screen::CampaignQueue,
        ],
        Screen::TitleSettings => &[Screen::Title, Screen::TitleSettings],
        Screen::Heroes => &[Screen::Heroes, Screen::Title, Screen::Playing],
        Screen::EscMenu => &[
            Screen::EscMenu,
            Screen::MatchSettings,
            Screen::Playing,
            Screen::Title,
        ],
        Screen::MatchSettings => &[Screen::MatchSettings, Screen::EscMenu],
        Screen::LeaveConfirm => &[Screen::LeaveConfirm, Screen::EscMenu, Screen::Title],
        Screen::Results => &[
            Screen::Results,
            Screen::Heroes,
            Screen::Playing,
            Screen::CampaignQueue,
            Screen::Title,
        ],
        Screen::Playing => &[Screen::Playing],
        Screen::DebugTitle => &[Screen::DebugTitle, Screen::Title],
        Screen::DebugMatch => &[Screen::DebugMatch, Screen::Playing],
        Screen::DebugResults => &[Screen::DebugResults, Screen::Results],
        Screen::Loading => &[Screen::Loading],
        Screen::LoadFailed => &[Screen::LoadFailed],
        Screen::CampaignQueue => &[Screen::CampaignQueue, Screen::Title, Screen::OnlineRoom],
        Screen::OnlineRoom => &[Screen::OnlineRoom, Screen::Title],
        Screen::OnlineLoading => &[Screen::OnlineLoading, Screen::OnlineRoom, Screen::Title],
    }
}

fn allow_results(screens: &mut Vec<Screen>) {
    if screens.iter().any(|screen| screen.match_is_live()) && !screens.contains(&Screen::Results) {
        screens.push(Screen::Results);
    }
}
