use bevy::prelude::*;
use crosswinds_protocol::{ClientRoomMessage, PingKind, PlayerId};
use crosswinds_sim::{CombatBody, TeamRole};

use crate::{Game, MatchHud, menu::Screen, net::Online, ui_style as style};

const DISPLAY_SECONDS: f64 = 4.0;
const PING_KEYS: [(KeyCode, PingKind, &str); 3] = [
    (KeyCode::KeyZ, PingKind::Contest, "Contest anchor"),
    (KeyCode::KeyX, PingKind::Cross, "Cross now"),
    (KeyCode::KeyV, PingKind::Retreat, "Retreat"),
];

pub(crate) struct TeamHud;

impl Plugin for TeamHud {
    fn build(&self, app: &mut App) {
        app.init_resource::<TeamSignals>()
            .add_systems(Startup, spawn)
            .add_systems(
                OnExit(crate::menu::LiveMatch),
                |mut signals: ResMut<TeamSignals>| {
                    *signals = TeamSignals::default();
                },
            )
            .add_systems(
                Update,
                (update_signals, refresh)
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

#[derive(Default, Resource)]
pub(crate) struct TeamSignals {
    sent_at: Option<f64>,
    received: Option<(PlayerId, PingKind, f64)>,
}

impl TeamSignals {
    pub(crate) fn visible(&self, now: f64) -> Option<(PlayerId, PingKind)> {
        self.received
            .filter(|(_, _, at)| now - at < DISPLAY_SECONDS)
            .map(|(player, kind, _)| (player, kind))
    }
}

#[derive(Component)]
struct Ally(TeamRole);

#[derive(Component)]
struct SignalText;

fn spawn(mut commands: Commands) {
    commands
        .spawn((
            MatchHud,
            Visibility::Hidden,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(12.0),
                left: Val::Px(12.0),
                max_width: Val::Percent(60.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.0),
                ..default()
            },
        ))
        .with_children(|hud| {
            hud.spawn(Node {
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(4.0),
                row_gap: Val::Px(4.0),
                ..default()
            })
            .with_children(|row| {
                for role in TeamRole::ALL {
                    row.spawn((
                        Ally(role),
                        Text::default(),
                        style::heading(12.0),
                        TextColor(style::CREAM),
                        BackgroundColor(style::PANEL),
                        Node {
                            min_width: Val::Px(68.0),
                            padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                            border_radius: BorderRadius::all(Val::Px(6.0)),
                            ..default()
                        },
                    ));
                }
            });
            hud.spawn((
                SignalText,
                Text::default(),
                style::heading(15.0),
                TextColor(style::INK),
                BackgroundColor(style::PINK),
                Node {
                    display: Display::None,
                    align_self: AlignSelf::Start,
                    padding: UiRect::axes(Val::Px(9.0), Val::Px(4.0)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
            ));
        });
}

fn update_signals(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Real>>,
    game: Res<Game>,
    mut online: ResMut<Online>,
    mut signals: ResMut<TeamSignals>,
    transition: Res<crate::view_transition::ViewTransition>,
) {
    let now = time.elapsed_secs_f64();
    for (player, kind) in online.team_pings.drain(..) {
        signals.received = Some((player, kind, now));
    }
    if transition.blocks_input()
        || (!keys.pressed(KeyCode::AltLeft) && !keys.pressed(KeyCode::AltRight))
        || signals.sent_at.is_some_and(|last| now - last < 1.0)
    {
        return;
    }
    let Some((_, kind, _)) = PING_KEYS.into_iter().find(|(key, kind, _)| {
        keys.just_pressed(*key) && (*kind != PingKind::Cross || game.0.arena_tickets().is_none())
    }) else {
        return;
    };
    signals.sent_at = Some(now);
    if let Some(match_id) = online.round.as_ref().map(|round| round.id) {
        online
            .outgoing
            .push(ClientRoomMessage::Ping { match_id, kind });
    } else {
        signals.received = Some((PlayerId(game.0.hero.instance.0), kind, now));
    }
}

fn refresh(
    game: Res<Game>,
    signals: Res<TeamSignals>,
    time: Res<Time<Real>>,
    mut allies: Query<(&Ally, &mut Text, &mut TextColor, &mut Node), Without<SignalText>>,
    mut notice: Single<(&mut Text, &mut Node), (With<SignalText>, Without<Ally>)>,
) {
    for (role, mut text, mut color, mut node) in &mut allies {
        let id = role.0.hero(game.0.hero.team);
        let Some(hero) = game.0.hero_instance(id) else {
            node.display = Display::None;
            continue;
        };
        node.display = Display::Flex;
        let (status, ink) = if !hero.is_alive() {
            (
                format!("{:.0}s", hero.respawn_time_remaining(game.0.time).ceil()),
                style::PEACH,
            )
        } else {
            match hero.abilities().last() {
                Some((_, ability)) if ability.rank > 0 && ability.cooldown <= 0.0 => {
                    ("Ult ready".into(), style::MINT)
                }
                Some((_, ability)) if ability.rank > 0 => {
                    (format!("Ult {:.0}s", ability.cooldown.ceil()), style::CREAM)
                }
                _ => ("Ult locked".into(), style::MUTED),
            }
        };
        text.set_if_neq(Text::new(format!("{}\n{status}", role.0.label())));
        color.set_if_neq(TextColor(ink));
    }
    if let Some((player, ping)) = signals.visible(time.elapsed_secs_f64()) {
        let role = crosswinds_sim::HeroInstanceId::from(player)
            .team_role()
            .map_or("Crew", |(_, role)| role.label());
        let label = PING_KEYS
            .iter()
            .find(|(_, kind, _)| *kind == ping)
            .map_or("", |(_, _, label)| *label);
        notice.0.set_if_neq(Text::new(format!("{role} · {label}")));
        notice.1.display = Display::Flex;
    } else {
        notice.1.display = Display::None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signals_expire_on_real_time() {
        let signals = TeamSignals {
            sent_at: None,
            received: Some((PlayerId(2), PingKind::Cross, 8.0)),
        };
        assert_eq!(signals.visible(11.9), Some((PlayerId(2), PingKind::Cross)));
        assert_eq!(signals.visible(12.0), None);
    }
}
