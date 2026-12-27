use bevy::prelude::*;
use crosswinds_protocol::{ClientRoomMessage, PingKind, PlayerId, TeamPing};
use crosswinds_sim::{CombatBody, Player, TeamRole};

use crate::{Game, MatchHud, ShoulderLook, menu::Screen, net::Online, ui_style as style};

const DISPLAY_SECONDS: f64 = 4.0;
const PING_KEYS: [(KeyCode, PingKind); 3] = [
    (KeyCode::KeyZ, PingKind::Contest),
    (KeyCode::KeyX, PingKind::Cross),
    (KeyCode::KeyV, PingKind::Retreat),
];

pub(crate) fn map_ping_kind(keys: &ButtonInput<KeyCode>) -> PingKind {
    PING_KEYS
        .iter()
        .find(|(key, _)| keys.pressed(*key))
        .map_or(PingKind::Attention, |(_, kind)| *kind)
}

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
    received: Option<(PlayerId, TeamPing, f64)>,
}

impl TeamSignals {
    pub(crate) fn visible(&self, now: f64) -> Option<(PlayerId, TeamPing)> {
        self.received
            .filter(|(_, _, at)| now - at < DISPLAY_SECONDS)
            .map(|(player, ping, _)| (player, ping))
    }

    pub(crate) fn send(&mut self, online: &mut Online, player: PlayerId, ping: TeamPing, now: f64) {
        if self.sent_at.is_some_and(|last| now - last < 1.0) {
            return;
        }
        self.sent_at = Some(now);
        if let Some(match_id) = online.round.as_ref().map(|round| round.id) {
            online
                .outgoing
                .push(ClientRoomMessage::Ping { match_id, ping });
        } else {
            self.received = Some((player, ping, now));
        }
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
    look: Res<ShoulderLook>,
) {
    let now = time.elapsed_secs_f64();
    for (player, ping) in online.team_pings.drain(..) {
        signals.received = Some((player, ping, now));
    }
    if transition.blocks_input()
        || !look.captured
        || game.0.hero.health <= 0.0
        || !keys.pressed(KeyCode::AltRight)
    {
        return;
    }
    let Some((_, kind)) = PING_KEYS.into_iter().find(|(key, kind)| {
        keys.just_pressed(*key) && (*kind != PingKind::Cross || game.0.arena_tickets().is_none())
    }) else {
        return;
    };
    signals.send(
        &mut online,
        PlayerId(game.0.hero.instance.0),
        TeamPing {
            kind,
            position: None,
        },
        now,
    );
}

fn refresh(
    game: Res<Game>,
    signals: Res<TeamSignals>,
    time: Res<Time<Real>>,
    spectator: Option<Res<crate::spectator::SpectatorState>>,
    mut allies: Query<(&Ally, &mut Text, &mut TextColor, &mut Node), Without<SignalText>>,
    mut notice: Single<(&mut Text, &mut Node), (With<SignalText>, Without<Ally>)>,
) {
    if spectator.is_some_and(|s| s.active) {
        for (_, _, _, mut node) in &mut allies {
            node.display = Display::None;
        }
        notice.1.display = Display::None;
        return;
    }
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
            match hero.abilities().next_back() {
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
        let label = match ping.kind {
            PingKind::Contest if ping.position.is_none() => "Contest anchor",
            PingKind::Contest => "Contest here",
            PingKind::Cross if ping.position.is_none() => "Cross now",
            PingKind::Cross => "Cross here",
            PingKind::Retreat => "Retreat",
            PingKind::Attention => "Look here",
        };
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
        let ping = TeamPing {
            kind: PingKind::Cross,
            position: Some([10, -20]),
        };
        let signals = TeamSignals {
            sent_at: None,
            received: Some((PlayerId(2), ping, 8.0)),
        };
        assert_eq!(signals.visible(11.9), Some((PlayerId(2), ping)));
        assert_eq!(signals.visible(12.0), None);
    }

    #[test]
    fn held_modifier_selects_map_ping_kind() {
        let mut keys = ButtonInput::default();
        assert_eq!(map_ping_kind(&keys), PingKind::Attention);
        keys.press(KeyCode::KeyZ);
        keys.clear();
        assert_eq!(map_ping_kind(&keys), PingKind::Contest);
        keys.release(KeyCode::KeyZ);
        keys.press(KeyCode::KeyX);
        assert_eq!(map_ping_kind(&keys), PingKind::Cross);
        keys.release(KeyCode::KeyX);
        keys.press(KeyCode::KeyV);
        assert_eq!(map_ping_kind(&keys), PingKind::Retreat);
    }
}
