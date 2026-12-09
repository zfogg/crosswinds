use bevy::prelude::*;
use crosswinds_sim::HeroId;

use crate::menu::{Screen, keyboard_destination};

use super::{Button, Gesture, Instruction};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum MatchMode {
    BotMatch,
    Campaign,
    Arena(Option<u64>),
}

impl MatchMode {
    pub(super) fn parse(value: &str) -> Result<Self, String> {
        let mut words = value.split_whitespace();
        match (
            words.next().map(str::to_ascii_lowercase).as_deref(),
            words.next(),
            words.next(),
        ) {
            (Some("bot-match"), None, None) => Ok(Self::BotMatch),
            (Some("campaign"), None, None) => Ok(Self::Campaign),
            (Some("arena"), None, None) => Ok(Self::Arena(None)),
            (Some("arena"), Some(option), None) => option
                .strip_prefix("seed=")
                .and_then(|seed| seed.parse().ok())
                .map(|seed| Self::Arena(Some(seed)))
                .ok_or_else(|| "Arena seed must be an unsigned integer".into()),
            _ => Err("expected bot-match, campaign, or arena with an optional seed".into()),
        }
    }

    pub(super) fn starting_hero(self) -> Result<HeroId, &'static str> {
        match self {
            Self::BotMatch | Self::Arena(_) => Ok(HeroId::Sable),
            Self::Campaign => Err("campaign is not available yet"),
        }
    }
}

pub(super) fn validate(
    commands: &[(usize, Instruction)],
    initial: Screen,
    require_new_game: bool,
) -> Result<(), String> {
    let (first_line, first) = &commands[0];
    if require_new_game && initial == Screen::Title && !matches!(first, Instruction::NewGame(_)) {
        return Err(format!(
            "{first_line}: scripts launched at the title screen must begin with a new game command"
        ));
    }
    let mut screens = vec![initial];
    let mut held = Vec::new();
    let mut rebind_possible = false;
    let mut recording = false;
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
                recording = false;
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
            Instruction::RecordStart(_) => {
                if recording {
                    return Err(invalid("a recording is already running"));
                }
                if !screens.iter().any(|screen| screen.match_is_live()) {
                    return Err(invalid("recording requires an active match"));
                }
                recording = true;
            }
            Instruction::RecordStop => {
                if !recording {
                    return Err(invalid("record stop requires an earlier record start"));
                }
                recording = false;
            }
            Instruction::Speed(_) if !screens.contains(&Screen::Playing) => {
                return Err(invalid("speed requires an offline match during gameplay"));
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
    matches!(screen, Screen::TitleSettings(_) | Screen::MatchSettings(_))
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
                    include(if matches!(screen, Screen::TitleSettings(_)) {
                        Screen::Title
                    } else {
                        Screen::EscMenu
                    });
                } else {
                    include(keyboard_destination(screen, key));
                }
            }
            Button::Mouse(MouseButton::Left) => {
                for destination in mouse_destinations(screen) {
                    include(destination);
                }
            }
            Button::Mouse(_) => include(screen),
        }
    }
    *screens = next;
}

fn mouse_destinations(screen: Screen) -> Vec<Screen> {
    match screen {
        Screen::Title => vec![
            Screen::Title,
            Screen::TITLE_SETTINGS,
            Screen::Heroes,
            Screen::CampaignQueue,
            Screen::Leaderboard(false),
        ],
        Screen::TitleSettings(_) => vec![
            Screen::Title,
            Screen::TITLE_SETTINGS,
            Screen::TitleSettings(crate::menu::SettingsTab::Controls),
            Screen::TitleSettings(crate::menu::SettingsTab::AimAudio),
        ],
        Screen::Heroes => vec![Screen::Heroes, Screen::Title, Screen::Playing],
        Screen::EscMenu => vec![
            Screen::EscMenu,
            Screen::MATCH_SETTINGS,
            Screen::Playing,
            Screen::Title,
            Screen::Exiting,
        ],
        Screen::MatchSettings(_) => vec![
            Screen::EscMenu,
            Screen::MATCH_SETTINGS,
            Screen::MatchSettings(crate::menu::SettingsTab::Controls),
            Screen::MatchSettings(crate::menu::SettingsTab::AimAudio),
        ],
        Screen::LeaveConfirm => vec![
            Screen::LeaveConfirm,
            Screen::EscMenu,
            Screen::Title,
            Screen::Exiting,
        ],
        Screen::Results => vec![
            Screen::Results,
            Screen::Leaderboard(true),
            Screen::Heroes,
            Screen::Playing,
            Screen::CampaignQueue,
            Screen::Title,
        ],
        Screen::Leaderboard(result) => vec![
            screen,
            if result {
                Screen::Results
            } else {
                Screen::Title
            },
        ],
        Screen::Playing => vec![Screen::Playing],
        Screen::Debug(origin, _) => {
            use crate::menu::DebugPage;
            vec![
                origin.resume(),
                Screen::Debug(origin, DebugPage::Home),
                Screen::Debug(origin, DebugPage::History),
                Screen::Debug(origin, DebugPage::Scripts),
            ]
        }
        Screen::Loading => vec![Screen::Loading],
        Screen::LoadFailed => vec![Screen::LoadFailed],
        Screen::Exiting => vec![Screen::Exiting],
        Screen::Social => vec![Screen::Social, Screen::Title, Screen::CampaignQueue],
        Screen::CampaignQueue => vec![Screen::CampaignQueue, Screen::Title, Screen::OnlineRoom],
        Screen::OnlineRoom => vec![Screen::OnlineRoom, Screen::Title],
        Screen::OnlineLoading => vec![Screen::OnlineLoading, Screen::OnlineRoom, Screen::Title],
    }
}

pub(super) fn online_interactive(command: &Instruction) -> bool {
    matches!(
        command,
        Instruction::Button(..)
            | Instruction::MouseMove(_)
            | Instruction::MouseDelta(_)
            | Instruction::Scroll(_)
            | Instruction::Sleep(_)
            | Instruction::Screenshot
            | Instruction::QuitGame
            | Instruction::QuitCrosswinds
    )
}

fn allow_results(screens: &mut Vec<Screen>) {
    if screens.iter().any(|screen| screen.match_is_live()) && !screens.contains(&Screen::Results) {
        screens.push(Screen::Results);
    }
}
