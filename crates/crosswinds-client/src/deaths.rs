use std::collections::{HashMap, VecDeque};

use bevy::{prelude::*, text::FontSize};
use crosswinds_sim::{Combatant, Death, HeroDefinition, HeroInstanceId, SimEvent, Team};

use crate::{
    Game,
    menu::{LiveMatch, Screen},
    tick,
};

const FEED_SECONDS: f64 = 60.0;
const ANNOUNCEMENT_SECONDS: f64 = 2.6;
const MULTIKILL_SECONDS: f32 = 10.0;
const PAGE_SIZE: usize = 8;
pub(crate) const MINION_FALL_SECONDS: f32 = 0.72;

pub(crate) struct DeathFeedback;

impl Plugin for DeathFeedback {
    fn build(&self, app: &mut App) {
        app.init_resource::<DeathLog>()
            .add_systems(Startup, spawn_labels)
            .add_systems(OnEnter(LiveMatch), reset_for_new_match)
            .add_systems(FixedUpdate, record.after(tick).run_if(in_state(LiveMatch)))
            .add_systems(Update, present);
    }
}

#[derive(Default, Resource)]
pub(crate) struct DeathLog {
    feed: VecDeque<(Death, f64)>,
    corpses: Vec<(Death, f32)>,
    streaks: HashMap<HeroInstanceId, (f32, u32)>,
    announcements: VecDeque<String>,
    showing: Option<(String, f64)>,
    page: usize,
}

impl DeathLog {
    fn add(&mut self, death: Death, now: f64, match_time: f32) {
        self.feed.push_back((death, now + FEED_SECONDS));
        if matches!(death.victim, Combatant::Minion { .. }) {
            self.corpses.push((death, match_time));
        }
        if let (Combatant::Hero { id, .. }, Combatant::Hero { .. }) = (death.killer, death.victim) {
            let streak = self.streaks.entry(id).or_insert((match_time, 0));
            let (previous, count) = *streak;
            let count = if match_time - previous <= MULTIKILL_SECONDS {
                count + 1
            } else {
                1
            };
            *streak = (match_time, count);
            let title = match count {
                1 => return,
                2 => "DOUBLE KILL".into(),
                3 => "TRIPLE KILL".into(),
                4 => "QUADRA KILL".into(),
                5 => "PENTA KILL".into(),
                _ => format!("{count} KILLS"),
            };
            self.announcements
                .push_back(format!("{}  /  {title}", name(death.killer)));
        }
    }

    fn advance(&mut self, now: f64) {
        while self.feed.front().is_some_and(|(_, ends)| *ends <= now) {
            self.feed.pop_front();
        }
        if self.showing.as_ref().is_some_and(|(_, ends)| *ends <= now) {
            self.showing = None;
        }
        if self.showing.is_none() {
            self.showing = self
                .announcements
                .pop_front()
                .map(|label| (label, now + ANNOUNCEMENT_SECONDS));
        }
    }

    pub(crate) fn minion_death(&self, id: u32) -> Option<(Vec3, f32)> {
        self.corpses
            .iter()
            .find_map(|(death, started)| match death.victim {
                Combatant::Minion { id: victim, .. } if victim == id => {
                    Some((Vec3::from_array(death.position.to_array()), *started))
                }
                _ => None,
            })
    }
}

fn record(mut log: ResMut<DeathLog>, game: Res<Game>, real: Res<Time<Real>>) {
    log.corpses
        .retain(|(_, started)| game.0.time - started < MINION_FALL_SECONDS);
    for event in &game.0.events {
        if let SimEvent::Death(death) = *event {
            log.add(death, real.elapsed_secs_f64(), game.0.time);
        }
    }
}

fn reset_for_new_match(mut log: ResMut<DeathLog>, game: Res<Game>) {
    if game.0.time == 0.0 {
        *log = DeathLog::default();
    }
}

fn name(combatant: Combatant) -> String {
    if let Combatant::Neutral { kind, .. } = combatant {
        return kind.display_name().to_owned();
    }
    let team = match combatant.team() {
        Team::Tide => "Tide",
        Team::Gale => "Gale",
    };
    match combatant {
        Combatant::Hero { hero, .. } => {
            let definition = HeroDefinition::roster()
                .iter()
                .find(|definition| definition.id == hero);
            format!(
                "{team} {}",
                definition.map_or("hero", |definition| definition
                    .name
                    .split(',')
                    .next()
                    .unwrap_or(&definition.name))
            )
        }
        Combatant::Minion { id, .. } => format!("{team} minion {}", id + 1),
        Combatant::Tower { .. } => format!("{team} tower"),
        Combatant::Barge { .. } => format!("{team} barge"),
        Combatant::Neutral { kind, .. } => kind.display_name().to_owned(),
    }
}

#[derive(Component)]
enum DeathLabel {
    Feed,
    Announcement,
}

fn spawn_labels(mut commands: Commands) {
    commands.spawn((
        DeathLabel::Feed,
        Text::default(),
        TextFont {
            font_size: FontSize::Px(14.0),
            ..default()
        },
        TextColor(Color::srgb(0.86, 0.95, 0.98)),
        BackgroundColor(Color::srgba(0.01, 0.035, 0.06, 0.82)),
        GlobalZIndex(21),
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(14.0),
            top: Val::Px(20.0),
            max_width: Val::Percent(55.0),
            padding: UiRect::all(Val::Px(9.0)),
            ..default()
        },
    ));
    commands.spawn((
        DeathLabel::Announcement,
        Text::default(),
        TextFont {
            font_size: FontSize::Px(26.0),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.76, 0.38)),
        TextLayout::justify(Justify::Center),
        GlobalZIndex(22),
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Percent(23.0),
            ..default()
        },
    ));
}

fn present(
    real: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<State<Screen>>,
    mut log: ResMut<DeathLog>,
    mut labels: Query<(&DeathLabel, &mut Text, &mut Visibility)>,
) {
    let visible = matches!(
        screen.get(),
        Screen::Playing | Screen::EscMenu | Screen::Results
    );
    log.advance(real.elapsed_secs_f64());
    let pages = log.feed.len().div_ceil(PAGE_SIZE).max(1);
    if keys.just_pressed(KeyCode::PageUp) {
        log.page += 1;
    }
    if keys.just_pressed(KeyCode::PageDown) {
        log.page = log.page.saturating_sub(1);
    }
    log.page = log.page.min(pages - 1);
    for (label, mut text, mut visibility) in &mut labels {
        let content = if !visible {
            String::new()
        } else {
            match label {
                DeathLabel::Feed if !log.feed.is_empty() => {
                    let mut rows = log
                        .feed
                        .iter()
                        .rev()
                        .skip(log.page * PAGE_SIZE)
                        .take(PAGE_SIZE)
                        .map(|(death, _)| {
                            format!("{} defeated {}", name(death.killer), name(death.victim))
                        })
                        .collect::<Vec<_>>();
                    if pages > 1 {
                        rows.push(format!("PgUp/PgDn  {}/{}", log.page + 1, pages));
                    }
                    rows.join("\n")
                }
                DeathLabel::Announcement => log
                    .showing
                    .as_ref()
                    .map_or_else(String::new, |(label, _)| label.clone()),
                DeathLabel::Feed => String::new(),
            }
        };
        visibility.set_if_neq(if content.is_empty() {
            Visibility::Hidden
        } else {
            Visibility::Visible
        });
        if **text != content {
            **text = content;
        }
    }
}

#[cfg(test)]
mod tests {
    use crosswinds_sim::HeroId;

    use super::*;

    #[test]
    fn simultaneous_streak_announcements_wait_for_the_active_banner() {
        let mut log = DeathLog::default();
        let death = Death {
            killer: Combatant::Hero {
                id: crosswinds_sim::HeroInstanceId(0),
                team: Team::Tide,
                hero: HeroId::Brann,
            },
            victim: Combatant::Hero {
                id: crosswinds_sim::HeroInstanceId(1),
                team: Team::Gale,
                hero: HeroId::Sable,
            },
            position: Default::default(),
        };
        for time in [1.0, 2.0, 2.0, 2.0, 2.0] {
            log.add(death, time, time as f32);
            log.advance(time);
        }
        assert!(log.showing.as_ref().unwrap().0.contains("DOUBLE"));
        log.advance(4.6);
        assert!(log.showing.as_ref().unwrap().0.contains("TRIPLE"));
        log.advance(7.3);
        assert!(log.showing.as_ref().unwrap().0.contains("QUADRA"));
        log.advance(10.0);
        assert!(log.showing.as_ref().unwrap().0.contains("PENTA"));
        log.advance(61.0);
        assert_eq!(log.feed.len(), 4);
        log.advance(62.0);
        assert!(log.feed.is_empty());
    }
}
