use crate::*;

#[derive(Resource, Default)]
pub(crate) struct PlayerInput {
    pub(crate) movement: Vec3,
    pub(crate) facing: Vec3,
    pub(crate) pending: Vec<MatchCommand>,
    pub(crate) held_ground_slots: [bool; 4],
    pub(crate) selected_cast: Option<usize>,
    pub(crate) placement: Option<AbilityId>,
}

pub(crate) fn clear_cast_target(mut input: ResMut<PlayerInput>) {
    input.selected_cast = None;
    input.held_ground_slots = [false; 4];
    input.placement = None;
}

pub(crate) fn sample_input(
    (keys, mouse): (Res<ButtonInput<KeyCode>>, Res<ButtonInput<MouseButton>>),
    look: Res<ShoulderLook>,
    game: Res<Game>,
    settings: Res<settings::ClientSettings>,
    mut input: ResMut<PlayerInput>,
    (seats, device, spectator, signals): (
        Option<Res<script::ScriptSeats>>,
        Option<Res<script::ScriptDevice>>,
        Option<Res<spectator::SpectatorState>>,
        Option<Res<team_hud::TeamSignals>>,
    ),
    (previous, fixed): (Res<PreviousPositions>, Res<Time<Fixed>>),
) {
    if spectator.is_some_and(|s| s.active) {
        input.movement = Vec3::ZERO;
        input.held_ground_slots = [false; 4];
        input.selected_cast = None;
        input.placement = None;
        input.pending.clear();
        return;
    }
    let (keys, mouse) = device
        .as_deref()
        .filter(|device| device.fixed)
        .map_or((&*keys, &*mouse), |device| (&device.keys, &device.mouse));
    if !look.captured {
        input.movement = Vec3::ZERO;
        input.held_ground_slots = [false; 4];
        input.selected_cast = None;
        input.placement = None;
        input.pending.retain(|command| {
            look.cursor_mode == hud_input::CursorMode::CombatHud
                && matches!(command, MatchCommand::RankUp { .. })
        });
        return;
    }
    if signals
        .as_deref()
        .is_some_and(team_hud::TeamSignals::vgs_open)
    {
        // Suppress movement, ability casts, ranks, and ward keys while choosing a VGS chord.
        input.movement = Vec3::ZERO;
        input.placement = None;
        return;
    }
    let bindings = settings.bindings();
    let pressed = |control| f32::from(u8::from(bindings.get(control).pressed(keys)));
    input.facing = look.heading() * Vec3::NEG_Z;
    input.movement = look.heading()
        * Vec3::new(
            pressed(Control::Right) - pressed(Control::Left),
            0.0,
            pressed(Control::Back) - pressed(Control::Forward),
        );
    input.placement = None;
    let hero = seats
        .as_ref()
        .map_or(&game.0.hero, |seats| seats.controlled(&game.0));
    if look.orbiting() {
        // Keep the marker visible while a held key is inspected from orbit, but
        // cancel if it is released there so a later click cannot cast it.
        if let Some(index) = input.selected_cast {
            if bindings.get(Control::Ability(index)).pressed(keys) {
                input.placement = Some(hero.definition.abilities[index].id);
            } else {
                input.selected_cast = None;
                input.held_ground_slots = [false; 4];
            }
        }
        return;
    }
    let mut casts = [None; 4];
    let cancel = mouse.just_pressed(MouseButton::Right);
    let confirm = mouse.just_pressed(MouseButton::Left);
    if cancel {
        input.selected_cast = None;
        input.held_ground_slots = [false; 4];
    }
    for (index, ability) in hero
        .definition
        .abilities
        .iter()
        .take(casts.len())
        .enumerate()
    {
        let slot = bindings.get(Control::Ability(index));
        if slot.reserved_for_role_camera(keys) {
            input.held_ground_slots[index] = false;
            if input.selected_cast == Some(index) {
                input.selected_cast = None;
            }
            continue;
        }
        if slot.just_pressed(keys) && !cancel {
            input.selected_cast = Some(index);
            input.held_ground_slots = [false; 4];
            input.held_ground_slots[index] = true;
            if settings.values().cast_mode == settings::CastMode::Instant {
                casts[index] = Some(ability.id);
                input.selected_cast = None;
                input.held_ground_slots[index] = false;
            }
        }
    }
    let mut confirmed_cast = false;
    if let Some(index) = input.selected_cast {
        let slot = bindings.get(Control::Ability(index));
        let quick_release = settings.values().cast_mode == settings::CastMode::Quick
            && input.held_ground_slots[index]
            && !slot.pressed(keys);
        if confirm || quick_release {
            casts[index] = Some(hero.definition.abilities[index].id);
            input.selected_cast = None;
            input.held_ground_slots[index] = false;
            confirmed_cast = confirm;
        } else {
            input.placement = Some(hero.definition.abilities[index].id);
        }
    }
    for (slot, ability) in hero.definition.abilities.iter().enumerate() {
        if bindings.get(Control::Rank(slot)).just_pressed(keys) {
            input.pending.push(MatchCommand::RankUp {
                ability: ability.id,
            });
        }
    }
    let mouse_attack = mouse.just_pressed(MouseButton::Left) && !confirmed_cast && !cancel;
    let keyboard_attack = bindings.get(Control::Attack).just_pressed(keys);
    let position = if device.as_ref().is_some_and(|device| device.fixed) {
        Vec3::from_array(hero.position.to_array())
    } else {
        camera_subject_position(&game.0, hero, &previous, fixed.overstep_fraction())
    };
    let target = aim_at_position(&game.0, position, &look);
    // Keep one current aim sample ahead of queued actions until the next game tick.
    input.pending.retain(|command| {
        !matches!(
            command,
            MatchCommand::Aim { .. } | MatchCommand::AimAt { .. }
        )
    });
    input.pending.insert(
        0,
        MatchCommand::AimAt {
            point: target.point.to_array(),
        },
    );
    for ability in casts.into_iter().flatten() {
        input.pending.push(MatchCommand::Cast { ability });
    }
    if keys.just_pressed(KeyCode::KeyT) && !keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight])
    {
        let kind = if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
            crosswinds_sim::WardKind::Sentry
        } else {
            crosswinds_sim::WardKind::Sight
        };
        input.pending.push(MatchCommand::PlaceWard {
            kind,
            target: Some(target.point.to_array()),
        });
    }
    if keyboard_attack || mouse_attack {
        input.pending.push(MatchCommand::BasicAttack);
    }
}

pub(crate) fn aim_at_reticle(game: &MatchState, look: &ShoulderLook) -> crosswinds_sim::AimContact {
    let origin = Vec3::from_array(game.hero.position.to_array());
    aim_at_position(game, origin, look)
}

pub(crate) fn aim_at_position(
    game: &MatchState,
    origin: Vec3,
    look: &ShoulderLook,
) -> crosswinds_sim::AimContact {
    let camera = look.aim_camera(game.terrain(), origin, game.shortcut_active());
    game.aim_contact(
        camera.translation.to_array(),
        (camera.translation + *camera.forward() * 55.0).to_array(),
    )
}

#[cfg(test)]
mod input_tests {
    use std::time::Duration;

    use bevy::{
        input::{
            ButtonState, InputPlugin,
            keyboard::{Key, KeyboardInput},
            mouse::MouseButtonInput,
        },
        time::TimeUpdateStrategy,
        window::{CursorGrabMode, CursorOptions, PrimaryWindow},
    };

    use super::*;

    #[test]
    fn the_window_cursor_releases_for_alt_and_tab_and_recaptures_afterward() {
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<bevy::input::mouse::AccumulatedMouseMotion>()
            .init_resource::<settings::ClientSettings>()
            .init_resource::<ShoulderLook>()
            .add_message::<bevy::input::mouse::MouseWheel>()
            .insert_resource(Game(MatchState::new(HeroId::Sable)))
            .add_systems(Update, shoulder::update_look);
        let window = app
            .world_mut()
            .spawn((Window::default(), CursorOptions::default(), PrimaryWindow))
            .id();
        for (pressed, expected) in [
            (&[][..], hud_input::CursorMode::Aim),
            (&[KeyCode::AltLeft][..], hud_input::CursorMode::CombatHud),
            (
                &[KeyCode::AltLeft, KeyCode::Tab][..],
                hud_input::CursorMode::Scoreboard,
            ),
            (&[][..], hud_input::CursorMode::Aim),
        ] {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            for &key in pressed {
                keys.press(key);
            }
            app.update();
            assert_eq!(app.world().resource::<ShoulderLook>().cursor_mode, expected);
            let cursor = app.world().get::<CursorOptions>(window).unwrap();
            assert_eq!(cursor.visible, expected.is_hud());
            assert_eq!(cursor.grab_mode == CursorGrabMode::None, expected.is_hud());
        }
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::AltLeft);
        let shop = app.world_mut().spawn(hud_input::MatchModal::ItemShop).id();
        app.update();
        assert_eq!(
            app.world().resource::<ShoulderLook>().cursor_mode,
            hud_input::CursorMode::Menu
        );
        assert!(app.world().get::<CursorOptions>(window).unwrap().visible);
        app.world_mut().despawn(shop);
        app.update();
        assert_eq!(
            app.world().resource::<ShoulderLook>().cursor_mode,
            hud_input::CursorMode::CombatHud
        );
    }

    #[test]
    fn combat_cursor_freezes_the_full_camera_pose_and_resumes_following_on_release() {
        let game = MatchState::new(HeroId::Sable);
        let mut app = App::new();
        app.insert_resource(State::new(Screen::Playing))
            .insert_resource(Time::<Fixed>::from_hz(f64::from(MATCH_TICK_HZ)))
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .init_resource::<ShoulderLook>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, present_camera);
        let camera = app.world_mut().spawn((CameraRig, Transform::IDENTITY)).id();
        app.update();
        let before = *app.world().get::<Transform>(camera).unwrap();
        app.world_mut().resource_mut::<ShoulderLook>().cursor_mode =
            hud_input::CursorMode::CombatHud;
        let game = &mut app.world_mut().resource_mut::<Game>().0;
        game.hero.position += Vec3::Z * 24.0;
        let arrived = positions(game);
        app.insert_resource(arrived);
        app.update();
        assert_eq!(*app.world().get::<Transform>(camera).unwrap(), before);
        app.world_mut().resource_mut::<ShoulderLook>().cursor_mode = hud_input::CursorMode::Aim;
        app.update();
        assert_ne!(*app.world().get::<Transform>(camera).unwrap(), before);
    }

    #[test]
    fn holding_each_role_chord_moves_the_camera_until_either_key_is_released() {
        use crosswinds_sim::TeamRole;

        let game = MatchState::squad_practice(HeroId::Sable);
        let team = game.hero.team;
        let mut app = App::new();
        app.insert_resource(State::new(Screen::Playing))
            .insert_resource(Time::<Fixed>::from_hz(f64::from(MATCH_TICK_HZ)))
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .init_resource::<ShoulderLook>()
            .init_resource::<script::ScriptSeats>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, present_camera);
        let camera = app.world_mut().spawn((CameraRig, Transform::IDENTITY)).id();
        app.update();
        let local = *app.world().get::<Transform>(camera).unwrap();
        for (key, role) in [
            (KeyCode::F1, TeamRole::Top),
            (KeyCode::F2, TeamRole::Jungler),
            (KeyCode::F3, TeamRole::Mid),
            (KeyCode::F4, TeamRole::Support),
            (KeyCode::F5, TeamRole::Adc),
        ] {
            for (modifier, released) in [
                (KeyCode::ControlLeft, key),
                (KeyCode::ControlRight, KeyCode::ControlRight),
            ] {
                app.world_mut().resource_mut::<ShoulderLook>().cursor_mode =
                    if modifier == KeyCode::ControlRight {
                        hud_input::CursorMode::CombatHud
                    } else {
                        hud_input::CursorMode::Aim
                    };
                let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
                keys.reset_all();
                keys.press(key);
                app.update();
                assert_eq!(*app.world().get::<Transform>(camera).unwrap(), local);
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .press(modifier);
                app.update();

                let game = &app.world().resource::<Game>().0;
                let hero = game.hero_instance(role.hero(team)).unwrap();
                let expected = if role == TeamRole::Top {
                    local
                } else {
                    ShoulderLook::for_spawn(hero.facing.to_array()).camera(
                        game.terrain(),
                        render_hero_position(hero, 0.0),
                        game.shortcut_active(),
                    )
                };
                assert_eq!(
                    *app.world().get::<Transform>(camera).unwrap(),
                    expected,
                    "{role:?}"
                );

                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .release(released);
                app.update();
                assert_eq!(*app.world().get::<Transform>(camera).unwrap(), local);
            }
        }
    }

    #[test]
    fn a_stormway_wall_pulls_the_camera_in_without_blocking_the_view_with_the_hero() {
        let mut game = MatchState::new(HeroId::Sable);
        let near_wall = Vec3::new(-12.0, 1.0, 2.35);
        game.hero.position = near_wall.to_array().into();
        // Place enemy within team vision so the test verifies camera-pull-in only hides the player.
        game.enemy.position = (near_wall + Vec3::X * 4.0).to_array().into();
        let pivot = near_wall + Vec3::Y * shoulder::CAMERA_FOCUS_HEIGHT;
        let mut app = App::new();
        app.insert_resource(State::new(Screen::Playing))
            .insert_resource(Time::<Fixed>::from_hz(f64::from(MATCH_TICK_HZ)))
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .insert_resource(ShoulderLook::for_spawn(Vec3::Z.to_array()))
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, (present_camera, present_actors).chain());
        let camera = app.world_mut().spawn((CameraRig, Transform::IDENTITY)).id();
        let player = app
            .world_mut()
            .spawn((
                Actor::Player,
                avatar::Avatar(HeroId::Sable),
                Transform::IDENTITY,
                Visibility::Inherited,
            ))
            .id();
        let enemy = app
            .world_mut()
            .spawn((
                Actor::Enemy,
                avatar::Avatar(HeroId::Sable),
                Transform::IDENTITY,
                Visibility::Inherited,
            ))
            .id();
        app.update();
        let near_camera = app.world().get::<Transform>(camera).unwrap().translation;
        assert!(pivot.distance(near_camera) < 1.0, "camera at {near_camera}");
        assert!(
            Terrain::gale_reach()
                .sphere_cast(pivot.to_array(), near_camera.to_array(), 0.22)
                .is_none()
        );
        assert_eq!(
            app.world().get::<Visibility>(player),
            Some(&Visibility::Hidden)
        );
        assert_eq!(
            app.world().get::<Visibility>(enemy),
            Some(&Visibility::Inherited)
        );

        *app.world_mut().resource_mut::<ShoulderLook>() =
            ShoulderLook::for_spawn(Vec3::NEG_Z.to_array());
        app.update();
        let clear_camera = app.world().get::<Transform>(camera).unwrap().translation;
        assert!(
            pivot.distance(clear_camera) > 4.5,
            "camera at {clear_camera}"
        );
        assert_eq!(
            app.world().get::<Visibility>(player),
            Some(&Visibility::Inherited)
        );
    }

    #[test]
    fn respawn_starts_a_new_interpolation_sample_at_spawn() {
        let map = Terrain::gale_reach();
        let mut game = MatchState::new(HeroId::Sable);
        game.hero.position = Vec3::Y;
        game.hero.health = 0.0;
        let mut app = App::new();
        app.insert_resource(positions(&game))
            .insert_resource(Game(game))
            .insert_resource(State::new(Screen::Playing))
            .init_resource::<PlayerInput>()
            .init_resource::<NextState<Screen>>()
            .add_systems(FixedUpdate, tick);
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(app.world().resource::<PreviousPositions>().hero, Vec3::Y);
        for _ in 0..3 * MATCH_TICK_HZ {
            app.world_mut().run_schedule(FixedUpdate);
        }
        let spawn = Vec3::from_array(map.hero_spawn(Team::Tide).to_array());
        assert_eq!(
            app.world().resource::<Game>().0.hero.position.to_array(),
            spawn.to_array()
        );
        assert_eq!(app.world().resource::<PreviousPositions>().hero, spawn);
    }

    #[test]
    fn match_input_uses_rebound_movement_cast_and_rank_keys() {
        let mut app = App::new();
        let mut look = ShoulderLook::default();
        look.captured = true;
        let mut settings = settings::ClientSettings::default();
        settings.change(|values| values.cast_mode = settings::CastMode::Instant);
        settings.rebind(
            Control::Forward,
            bindings::KeyBinding::from_key(KeyCode::KeyE).unwrap(),
        );
        settings.rebind(
            Control::Ability(0),
            bindings::KeyBinding::from_key(KeyCode::KeyQ).unwrap(),
        );
        settings.rebind(
            Control::Rank(1),
            bindings::KeyBinding::from_key(KeyCode::F5).unwrap(),
        );
        let game = MatchState::new(HeroId::Sable);
        app.insert_resource(look)
            .insert_resource(settings)
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .init_resource::<Time<Fixed>>()
            .init_resource::<PlayerInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_systems(Update, sample_input);
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyE);
        keys.press(KeyCode::KeyQ);
        keys.press(KeyCode::F5);
        keys.press(KeyCode::F2);
        keys.press(KeyCode::F3);
        app.update();
        let input = app.world().resource::<PlayerInput>();
        assert!(input.movement.x > 0.99);
        assert!(input.pending.iter().any(|command| matches!(
            command,
            MatchCommand::Cast {
                ability: AbilityId::SablePiercingShot
            }
        )));
        let upgrades: Vec<_> = input
            .pending
            .iter()
            .filter_map(|command| match *command {
                MatchCommand::RankUp { ability } => Some(ability),
                _ => None,
            })
            .collect();
        assert_eq!(
            upgrades,
            [AbilityId::SableSidestep, AbilityId::SableSnaringLine]
        );

        app.world_mut()
            .resource_mut::<PlayerInput>()
            .pending
            .clear();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::F2);
        keys.press(KeyCode::F5);
        app.update();
        assert!(
            app.world()
                .resource::<PlayerInput>()
                .pending
                .iter()
                .all(|command| matches!(command, MatchCommand::AimAt { .. }))
        );
    }

    #[test]
    fn ground_skill_waits_for_release_while_the_preview_is_held() {
        let mut app = App::new();
        let mut look = ShoulderLook::default();
        look.captured = true;
        let game = MatchState::new(HeroId::Ione);
        let mut settings = settings::ClientSettings::default();
        settings.rebind(
            Control::Ability(1),
            bindings::KeyBinding::from_key(KeyCode::F5).unwrap(),
        );
        app.insert_resource(look)
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .init_resource::<Time<Fixed>>()
            .insert_resource(settings)
            .init_resource::<PlayerInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_systems(Update, sample_input);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F5);
        app.update();
        let input = app.world().resource::<PlayerInput>();
        assert_eq!(input.placement, Some(AbilityId::IoneGroundSlow));
        assert!(
            input
                .pending
                .iter()
                .all(|command| matches!(command, MatchCommand::AimAt { .. }))
        );

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ControlLeft);
        app.update();
        let input = app.world().resource::<PlayerInput>();
        assert_eq!(input.placement, None);
        assert!(
            input
                .pending
                .iter()
                .all(|command| matches!(command, MatchCommand::AimAt { .. }))
        );

        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::F5);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::F5);
        app.update();
        let input = app.world().resource::<PlayerInput>();
        assert_eq!(input.placement, None);
        assert!(matches!(
            input.pending.as_slice(),
            [
                MatchCommand::AimAt { .. },
                MatchCommand::Cast {
                    ability: AbilityId::IoneGroundSlow
                }
            ]
        ));
    }

    #[test]
    fn casting_modes_confirm_cancel_and_fire_on_the_correct_input() {
        for mode in [
            settings::CastMode::Regular,
            settings::CastMode::Quick,
            settings::CastMode::Instant,
        ] {
            let mut app = App::new();
            let mut look = ShoulderLook::default();
            look.captured = true;
            let game = MatchState::new(HeroId::Sable);
            let mut settings = settings::ClientSettings::default();
            settings.change(|values| values.cast_mode = mode);
            app.insert_resource(look)
                .insert_resource(positions(&game))
                .insert_resource(Game(game))
                .init_resource::<Time<Fixed>>()
                .insert_resource(settings)
                .init_resource::<PlayerInput>()
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<ButtonInput<MouseButton>>()
                .add_systems(Update, sample_input);
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Digit1);
            app.update();
            let casts = |app: &App| {
                app.world()
                    .resource::<PlayerInput>()
                    .pending
                    .iter()
                    .filter(|command| matches!(command, MatchCommand::Cast { .. }))
                    .count()
            };
            assert_eq!(
                casts(&app),
                usize::from(mode == settings::CastMode::Instant)
            );
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .release(KeyCode::Digit1);
            app.update();
            assert_eq!(
                casts(&app),
                usize::from(mode != settings::CastMode::Regular)
            );
            if mode == settings::CastMode::Regular {
                app.world_mut()
                    .resource_mut::<ButtonInput<MouseButton>>()
                    .press(MouseButton::Left);
                app.update();
                assert_eq!(casts(&app), 1);
                assert!(
                    !app.world()
                        .resource::<PlayerInput>()
                        .pending
                        .iter()
                        .any(|command| matches!(command, MatchCommand::BasicAttack))
                );
            }
        }
    }

    #[test]
    fn releasing_a_quick_cast_in_orbit_cancels_the_selection() {
        let mut look = ShoulderLook::default();
        look.captured = true;
        let game = MatchState::new(HeroId::Sable);
        let mut app = App::new();
        app.insert_resource(look)
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .init_resource::<Time<Fixed>>()
            .init_resource::<settings::ClientSettings>()
            .init_resource::<PlayerInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_systems(Update, sample_input);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Digit1);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut()
            .resource_mut::<ShoulderLook>()
            .set_test_orbit(true);
        app.update();
        assert!(app.world().resource::<PlayerInput>().placement.is_some());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::Digit1);
        app.update();
        assert!(
            app.world()
                .resource::<PlayerInput>()
                .selected_cast
                .is_none()
        );
        app.world_mut()
            .resource_mut::<ShoulderLook>()
            .set_test_orbit(false);
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        let input = app.world().resource::<PlayerInput>();
        assert!(
            !input
                .pending
                .iter()
                .any(|command| matches!(command, MatchCommand::Cast { .. }))
        );
        assert!(
            input
                .pending
                .iter()
                .any(|command| matches!(command, MatchCommand::BasicAttack))
        );
    }

    #[test]
    fn right_click_cancels_a_held_quick_cast_without_casting_on_release() {
        let mut app = App::new();
        let mut look = ShoulderLook::default();
        look.captured = true;
        let game = MatchState::new(HeroId::Sable);
        app.insert_resource(look)
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .init_resource::<Time<Fixed>>()
            .init_resource::<settings::ClientSettings>()
            .init_resource::<PlayerInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_systems(Update, sample_input);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Digit1);
        app.update();
        assert!(app.world().resource::<PlayerInput>().placement.is_some());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::Digit1);
        app.update();
        let input = app.world().resource::<PlayerInput>();
        assert!(input.placement.is_none());
        assert!(
            input
                .pending
                .iter()
                .all(|command| !matches!(command, MatchCommand::Cast { .. }))
        );
    }

    #[test]
    fn quick_cast_click_confirms_once_and_simultaneous_cancel_wins() {
        for cancel in [false, true] {
            let mut app = App::new();
            let mut look = ShoulderLook::default();
            look.captured = true;
            let game = MatchState::new(HeroId::Sable);
            app.insert_resource(look)
                .insert_resource(positions(&game))
                .insert_resource(Game(game))
                .init_resource::<Time<Fixed>>()
                .init_resource::<settings::ClientSettings>()
                .init_resource::<PlayerInput>()
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<ButtonInput<MouseButton>>()
                .add_systems(Update, sample_input);
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Digit1);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear();
            let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Left);
            if cancel {
                mouse.press(MouseButton::Right);
            }
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .clear();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .release(KeyCode::Digit1);
            app.update();
            let input = app.world().resource::<PlayerInput>();
            assert!(input.placement.is_none());
            assert_eq!(
                input
                    .pending
                    .iter()
                    .filter(|command| matches!(command, MatchCommand::Cast { .. }))
                    .count(),
                usize::from(!cancel)
            );
            assert!(
                !input
                    .pending
                    .iter()
                    .any(|command| matches!(command, MatchCommand::BasicAttack))
            );
        }
    }

    #[test]
    fn cancelled_cast_emits_telemetry_from_the_simulation() {
        let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-client");
        let mut game = MatchState::new(HeroId::Sable);
        let ability = AbilityId::SablePiercingShot;
        assert!(game.apply_command(MatchCommand::RankUp { ability }));
        assert!(game.cast(ability));
        for event in &game.events {
            crate::play_telemetry::match_event(
                event,
                game.time,
                gotel::opentelemetry::Context::current,
            );
        }
        game.hero.health = 0.0;
        game.tick(1.0 / 60.0);
        assert!(
            game.events
                .contains(&crosswinds_sim::SimEvent::AbilityCanceled(ability))
        );
        for event in &game.events {
            crate::play_telemetry::match_event(
                event,
                game.time,
                gotel::opentelemetry::Context::current,
            );
        }
        drop(telemetry);
    }

    #[test]
    fn focused_match_accepts_first_click_and_both_number_rows() {
        let mut game = MatchState::new(HeroId::Sable);
        game.grant_xp(100.0);
        assert!(game.apply_command(MatchCommand::RankUp {
            ability: AbilityId::SablePiercingShot,
        }));
        assert!(game.apply_command(MatchCommand::RankUp {
            ability: AbilityId::SableSidestep,
        }));
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, InputPlugin))
            .insert_resource(Time::<Fixed>::from_hz(f64::from(MATCH_TICK_HZ)))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                17,
            )))
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .insert_resource(State::new(Screen::Playing))
            .init_resource::<settings::ClientSettings>()
            .init_resource::<ShoulderLook>()
            .init_resource::<PlayerInput>()
            .init_resource::<NextState<Screen>>()
            .add_systems(
                PreUpdate,
                (shoulder::update_look, sample_input)
                    .chain()
                    .after(InputSystems),
            )
            .add_systems(FixedUpdate, tick);
        let window = app
            .world_mut()
            .spawn((
                Window {
                    resolution: (1280, 720).into(),
                    ..default()
                },
                CursorOptions::default(),
                PrimaryWindow,
            ))
            .id();
        app.update();
        let game_window = app.world().get::<Window>(window).unwrap();
        assert_eq!(
            game_window.physical_cursor_position(),
            Some(Vec2::new(640.0, 360.0))
        );
        assert_eq!(
            app.world().get::<CursorOptions>(window).unwrap().grab_mode,
            if cfg!(windows) {
                CursorGrabMode::Confined
            } else {
                CursorGrabMode::Locked
            }
        );

        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window,
        });
        app.update();
        assert!(
            app.world()
                .resource::<Game>()
                .0
                .basic_windup(Team::Tide, 0.0)
                .is_some()
        );
        for (key_code, label, ability) in [
            (KeyCode::Digit1, "1", AbilityId::SablePiercingShot),
            (KeyCode::Numpad2, "2", AbilityId::SableSidestep),
        ] {
            for _ in 0..40 {
                app.update();
            }
            app.world_mut().write_message(KeyboardInput {
                key_code,
                logical_key: Key::Character(label.into()),
                state: ButtonState::Pressed,
                text: Some(label.into()),
                repeat: false,
                window,
            });
            app.update();
            assert_eq!(
                app.world().resource::<PlayerInput>().placement,
                Some(ability)
            );
            app.world_mut().write_message(KeyboardInput {
                key_code,
                logical_key: Key::Character(label.into()),
                state: ButtonState::Released,
                text: None,
                repeat: false,
                window,
            });
            app.update();
            let view = app.world().resource::<Game>().0.cast_view(0.0).unwrap();
            assert_eq!(view.ability, ability);
            assert!(view.windup);
        }
        for _ in 0..25 {
            app.update();
        }
        let game = &app.world().resource::<Game>().0;
        assert!(
            game.hero
                .abilities()
                .take(2)
                .all(|(_, state)| state.cooldown > 0.0)
        );

        {
            let mut game_window = app.world_mut().get_mut::<Window>(window).unwrap();
            game_window.focused = false;
            game_window.set_physical_cursor_position(None);
        }
        app.update();
        assert!(
            app.world()
                .get::<Window>(window)
                .unwrap()
                .physical_cursor_position()
                .is_none()
        );
        assert!(app.world().get::<CursorOptions>(window).unwrap().visible);
        app.world_mut().get_mut::<Window>(window).unwrap().focused = true;
        app.update();
        assert_eq!(
            app.world()
                .get::<Window>(window)
                .unwrap()
                .physical_cursor_position(),
            Some(Vec2::new(640.0, 360.0))
        );
    }

    #[test]
    fn vgs_chord_menu_suppresses_ability_and_movement_input() {
        let mut app = App::new();
        let game = MatchState::new(HeroId::Sable);
        let mut look = ShoulderLook::default();
        look.captured = true;
        look.cursor_mode = hud_input::CursorMode::Aim;
        let mut signals = team_hud::TeamSignals::default();
        signals.set_vgs_open_for_test(true);
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<settings::ClientSettings>()
            .init_resource::<PlayerInput>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(positions(&game))
            .insert_resource(Game(game))
            .insert_resource(look)
            .insert_resource(signals)
            .add_systems(Update, sample_input);
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::Digit1);
            keys.press(KeyCode::KeyA);
        }
        app.update();
        let input = app.world().resource::<PlayerInput>();
        assert_eq!(input.movement, Vec3::ZERO);
        assert!(input.selected_cast.is_none());
        assert!(
            !input
                .pending
                .iter()
                .any(|cmd| matches!(cmd, MatchCommand::Cast { .. }))
        );
    }
}
