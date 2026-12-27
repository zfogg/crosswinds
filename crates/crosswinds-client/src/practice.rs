use bevy::{prelude::*, ui::Pressed, ui_widgets::Button};
use crosswinds_sim::{Combatant, HeroId, MatchState, PracticeDrill, SimEvent, Terrain};

use crate::{
    Game, MatchHud, PlayerInput, PreviousPositions, ShoulderLook, menu::Screen, positions,
    ui_style as style,
};

pub(crate) struct Practice;

impl Plugin for Practice {
    fn build(&self, app: &mut App) {
        app.init_resource::<PracticeSession>()
            .add_systems(Startup, spawn)
            .add_systems(OnEnter(Screen::Title), clear)
            .add_systems(OnEnter(Screen::Heroes), clear)
            .add_systems(OnEnter(Screen::CampaignQueue), clear)
            .add_systems(OnEnter(Screen::Playing), apply_drill)
            .add_systems(
                Update,
                (choose, refresh).chain().run_if(in_state(Screen::Playing)),
            );
    }
}

#[derive(Default, Resource)]
pub(crate) struct PracticeSession {
    hero: Option<HeroId>,
    drill: PracticeDrill,
    crossed_deck: bool,
    completed: bool,
    pending: Option<PracticeDrill>,
}

impl PracticeSession {
    pub(crate) fn is_active(&self) -> bool {
        self.hero.is_some()
    }

    pub(crate) fn begin(
        &mut self,
        hero: HeroId,
        seed: crosswinds_sim::RandomSeed,
        game: &mut Game,
    ) {
        self.hero = Some(hero);
        self.restart(PracticeDrill::Kit, seed, game);
    }

    fn restart(&mut self, drill: PracticeDrill, seed: crosswinds_sim::RandomSeed, game: &mut Game) {
        let Some(hero) = self.hero else { return };
        self.drill = drill;
        self.crossed_deck = false;
        self.completed = false;
        game.0 = MatchState::practice_with_seed(hero, drill, seed);
    }
}

#[derive(Component)]
struct PracticePanel;

#[derive(Component)]
struct Goal;

#[derive(Clone, Copy, Component)]
enum Choice {
    Drill(PracticeDrill),
    Reset,
}

fn clear(mut practice: ResMut<PracticeSession>) {
    *practice = PracticeSession::default();
}

fn spawn(mut commands: Commands) {
    commands
        .spawn((
            MatchHud,
            PracticePanel,
            Visibility::Hidden,
            BackgroundColor(style::PANEL),
            Node {
                display: Display::None,
                position_type: PositionType::Absolute,
                top: Val::Px(12.0),
                right: Val::Px(12.0),
                width: Val::Px(315.0),
                max_width: Val::Percent(40.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                padding: UiRect::all(Val::Px(10.0)),
                border_radius: BorderRadius::all(Val::Px(11.0)),
                ..default()
            },
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new("Practice"),
                style::heading(21.0),
                TextColor(style::PINK),
            ));
            panel.spawn((
                Goal,
                Text::default(),
                style::text(14.0),
                TextColor(style::CREAM),
            ));
            panel
                .spawn(Node {
                    flex_wrap: FlexWrap::Wrap,
                    row_gap: Val::Px(4.0),
                    column_gap: Val::Px(4.0),
                    ..default()
                })
                .with_children(|row| {
                    for (choice, label) in [
                        (Choice::Drill(PracticeDrill::Kit), "Kit  Alt+7"),
                        (Choice::Drill(PracticeDrill::LastHit), "Last hits  Alt+8"),
                        (Choice::Drill(PracticeDrill::Bridge), "Crossing  Alt+9"),
                        (Choice::Reset, "Reset  Alt+R"),
                    ] {
                        row.spawn((
                            choice,
                            Button,
                            style::HoverMotion::button(false),
                            BackgroundColor(style::SURFACE),
                            Node {
                                padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                                border_radius: BorderRadius::all(Val::Px(5.0)),
                                ..default()
                            },
                        ))
                        .with_child((Text::new(label), style::heading(12.0)));
                    }
                });
        });
}

fn choose(
    mut practice: ResMut<PracticeSession>,
    keys: Res<ButtonInput<KeyCode>>,
    transition: Res<crate::view_transition::ViewTransition>,
    mut controls: Query<(&Choice, Option<Ref<Pressed>>)>,
    mut next: ResMut<NextState<Screen>>,
) {
    if practice.hero.is_none() || transition.blocks_input() {
        return;
    }
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    let keyboard = alt
        .then(|| {
            [
                (KeyCode::Digit7, Choice::Drill(PracticeDrill::Kit)),
                (KeyCode::Digit8, Choice::Drill(PracticeDrill::LastHit)),
                (KeyCode::Digit9, Choice::Drill(PracticeDrill::Bridge)),
                (KeyCode::KeyR, Choice::Reset),
            ]
            .into_iter()
            .find_map(|(key, choice)| keys.just_pressed(key).then_some(choice))
        })
        .flatten();
    let mut clicked = None;
    for (&choice, pressed) in &mut controls {
        if pressed.is_some_and(|pressed| pressed.is_added()) {
            clicked = Some(choice);
        }
    }
    let Some(choice) = keyboard.or(clicked) else {
        return;
    };
    practice.pending = Some(match choice {
        Choice::Drill(drill) => drill,
        Choice::Reset => practice.drill,
    });
    next.set(Screen::Playing);
}

fn apply_drill(
    mut practice: ResMut<PracticeSession>,
    mut game: ResMut<Game>,
    mut look: ResMut<ShoulderLook>,
    mut previous: ResMut<PreviousPositions>,
    mut input: ResMut<PlayerInput>,
    random_seed: Option<Res<crate::RandomSeedConfig>>,
) {
    let Some(drill) = practice.pending.take() else {
        return;
    };
    let seed = random_seed
        .as_deref()
        .copied()
        .unwrap_or_default()
        .seed_for_match();
    practice.restart(drill, seed, &mut game);
    *look = ShoulderLook::for_spawn(game.0.hero.facing.to_array());
    *previous = positions(&game.0);
    *input = PlayerInput::default();
}

fn refresh(
    mut practice: ResMut<PracticeSession>,
    game: Res<Game>,
    mut panel: Single<&mut Node, With<PracticePanel>>,
    mut goal: Single<(&mut Text, &mut TextColor), With<Goal>>,
) {
    let active = practice.hero.is_some();
    panel.display = if active { Display::Flex } else { Display::None };
    if !active {
        return;
    }
    let hero = &game.0.hero;
    let map = Terrain::gale_reach();
    let complete = match practice.drill {
        PracticeDrill::Kit => game.0.events.iter().any(|event| matches!(event,
            SimEvent::Damage(damage) if matches!(damage.source, Combatant::Hero { id, .. } if id == hero.instance)
                && matches!(damage.target, Combatant::Hero { .. })
        )),
        PracticeDrill::LastHit => hero.stats.minion_kills >= 3,
        PracticeDrill::Bridge => {
            practice.crossed_deck |= map.on_bridge(hero.position);
            practice.crossed_deck && !map.on_bridge(hero.position)
                && hero.position.distance(map.shortcut_endpoints()[1]) < 7.0
                && game.0.anchor.is_open()
        }
    };
    practice.completed |= complete;
    let (message, color) = if practice.completed {
        ("Drill complete. Try another or reset.".into(), style::MINT)
    } else {
        match practice.drill {
            PracticeDrill::Kit => (
                "Your full kit is ready. Land a hit on the rival hero.".into(),
                style::CREAM,
            ),
            PracticeDrill::LastHit => (
                format!(
                    "Last-hit three enemy minions · {}/3",
                    hero.stats.minion_kills
                ),
                style::CREAM,
            ),
            PracticeDrill::Bridge if game.0.anchor.is_open() => (
                format!(
                    "Reach the far landing before the bridge closes · {:.0}s",
                    game.0.anchor.seconds_remaining().ceil()
                ),
                style::CREAM,
            ),
            PracticeDrill::Bridge => ("The bridge closed. Reset with Alt+R.".into(), style::PEACH),
        }
    };
    goal.0.set_if_neq(Text::new(message));
    goal.1.set_if_neq(TextColor(color));
}
