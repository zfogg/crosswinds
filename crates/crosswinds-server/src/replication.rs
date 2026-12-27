use crosswinds_protocol::{
    AbilityFrame, ArenaFrame, CastFrame, CoreFrame, GameplayEvent, HeroFrame, HeroVitals,
    ImpactFeedbackRecipient, ImpactMarkRecipient, MinionFrame, NetEntityId, PlayerId,
    ProjectileFrame, ServerTick, ShockwaveFrame, Snapshot, TowerFrame, ZoneFrame,
    sim::ability_slot,
};
use crosswinds_sim::{
    AttackOutcome, CombatBody, Combatant, Friend, MatchOutcome, Player, SimEvent, Slowable, Team,
    ZoneKind,
};

use crate::match_host::LiveRound;

pub(crate) struct Visibility {
    visible: fn(PlayerId, NetEntityId) -> bool,
}

impl Default for Visibility {
    fn default() -> Self {
        Self {
            visible: |_, _| true,
        }
    }
}

impl Visibility {
    pub fn snapshot(
        &self,
        round: &LiveRound,
        player: PlayerId,
        tick: ServerTick,
        last_input: Option<u32>,
    ) -> Snapshot {
        self.build_snapshot(round, Some(player), tick, last_input)
    }

    /// Omniscient snapshot for read-only spectators (never leaks any player's `last_input`
    /// acknowledgment or hides team-scoped objectives/vitals).
    pub fn spectator_snapshot(&self, round: &LiveRound, tick: ServerTick) -> Snapshot {
        self.build_snapshot(round, None, tick, None)
    }

    fn build_snapshot(
        &self,
        round: &LiveRound,
        viewer: Option<PlayerId>,
        tick: ServerTick,
        last_input: Option<u32>,
    ) -> Snapshot {
        let sim = &round.sim;
        let omniscient = viewer.is_none();
        let viewer_team =
            viewer.and_then(|player| sim.hero_instance(player.into()).map(Friend::team));
        let visible = |entity| viewer.is_none_or(|player| (self.visible)(player, entity));
        let event_visible = |entity| {
            visible(entity)
                && match entity {
                    NetEntityId::Hero(id) => viewer_team.is_none_or(|team| {
                        sim.hero_instance(id.into())
                            .is_none_or(|hero| !sim.hero_hidden_in_bush(team, hero))
                    }),
                    _ => true,
                }
        };
        let walls: Vec<_> = sim
            .pushable_walls()
            .iter()
            .filter(|wall| {
                omniscient
                    || wall.folding_screen().is_none()
                    || viewer_team.is_some_and(|team| sim.can_scout_screen(team, wall))
            })
            .collect();
        let dynamic_pushables = sim
            .dynamic_pushables()
            .filter(|frame| walls.iter().any(|wall| wall.id() == frame.id))
            .collect();
        let delivery_zones: Vec<_> = sim
            .delivery_zones()
            .iter()
            .filter(|zone| {
                omniscient
                    || viewer_team.is_some_and(|team| sim.can_scout_delivery_zone(team, zone))
            })
            .map(Into::into)
            .collect();
        let tempest_moorings: Vec<_> = sim
            .tempest_moorings()
            .iter()
            .filter(|zone| {
                omniscient
                    || viewer_team.is_some_and(|team| sim.can_scout_tempest_mooring(team, zone))
            })
            .map(crosswinds_sim::TempestMooring::frame)
            .collect();
        let team_index = viewer_team.map(|team| match team {
            Team::Tide => 0,
            Team::Gale => 1,
        });
        Snapshot {
            match_id: round.id,
            tick,
            simulation_rate: round.script_rate as f32,
            scripted_seats: round.scripted_seats(),
            last_input,
            time: sim.time,
            pushable_walls: walls.iter().map(|wall| wall.bounds().center).collect(),
            dynamic_pushables,
            wind_ribbons: sim
                .wind_ribbons()
                .iter()
                .filter(|ribbon| {
                    omniscient
                        || viewer_team.is_some_and(|team| sim.can_scout_wind_ribbon(team, ribbon))
                })
                .map(Into::into)
                .collect(),
            delivery_zones: delivery_zones.clone(),
            tempest_moorings,
            pushable_latched: walls.iter().map(|wall| wall.is_latched()).collect(),
            pushable_cooldowns: walls.iter().map(|wall| wall.is_cooling_down()).collect(),
            arena: sim.arena_tickets().map(|tickets| ArenaFrame {
                cover_seed: sim.arena_cover_seed().expect("Arena has a cover schedule"),
                push_event: sim.terrain().is_push_event(),
                tickets,
                barge: sim.arena_barge(),
                winner: match sim.outcome {
                    MatchOutcome::InProgress => None,
                    MatchOutcome::TideVictory => Some(Team::Tide.into()),
                    MatchOutcome::GaleVictory => Some(Team::Gale.into()),
                },
            }),
            objectives: if sim.outcome == crosswinds_sim::MatchOutcome::InProgress {
                Vec::new()
            } else {
                sim.objective_events().to_vec()
            },
            heroes: sim
                .heroes()
                .filter(|hero| visible(NetEntityId::Hero(hero.instance_id().into())))
                .map(|hero| {
                    let hidden_in_bush = viewer_team.is_some_and(|team| sim.hero_hidden_in_bush(team, hero));
                    let mut abilities = [AbilityFrame::default(); 4];
                    for ((_, state), output) in hero.abilities().zip(&mut abilities) {
                        *output = AbilityFrame {
                            rank: state.rank as u8,
                            cooldown: state.cooldown,
                        };
                    }
                    let cast = sim.cast_view_for(hero.instance_id(), 0.0).and_then(|cast| {
                        Some(CastFrame {
                            slot: ability_slot(hero, cast.ability)?,
                            direction: cast.direction.to_array(),
                            pose: cast.pose,
                            windup: cast.windup,
                            ground: cast
                                .ground
                                .map(|ground| (ground.center.to_array(), ground.radius)),
                        })
                    });
                    let mut frame = HeroFrame {
                        player: hero.instance_id().into(),
                        pick: hero.definition().id.into(),
                        team: hero.team().into(),
                        position: hero.position().to_array(),
                        facing: hero.facing().to_array(),
                        alive: hero.is_alive(),
                        priority_parcel_ready: hero.skill_is_ready(
                            crosswinds_sim::SkillId::PipPriorityParcel,
                            crosswinds_sim::SkillType::SkillPassive,
                        ),
                        revealed_to_viewer: viewer_team.is_some_and(|team| hero.statuses().iter().any(|status| matches!(status, crosswinds_sim::StatusEffect::Revealed { to, remaining } if *to == team && *remaining > 0.0))),
                        hidden_in_bush,
                        vitals: if omniscient
                            || viewer_team.is_some_and(|team| sim.can_scout_hero(team, hero))
                        {
                            Some(HeroVitals {
                                health: hero.health(),
                                mana: hero.current_mana(),
                                shield: hero.shield_amount(),
                            })
                        } else {
                            None
                        },
                        stats: hero.stats(),
                        level: hero.level(),
                        xp: hero.xp(),
                        skill_points: hero.skill_points(),
                        attack_cooldown: hero.attack_cooldown(),
                        attack_pose: hero.attack_pose(0.0),
                        attack_serial: hero.attack_serial,
                        respawn_seconds: hero.respawn_time_remaining(sim.time),
                        slowed: hero.is_slowed(),
                        speed_multiplier: hero.speed_multiplier(),
                        dashing: sim.is_express_dashing(hero.instance_id()),
                        abilities,
                        cast,
                    };
                    frame.scrub_concealed();
                    frame
                })
                .collect(),
            minions: sim
                .minions()
                .iter()
                .filter(|unit| visible(NetEntityId::Minion(unit.id())))
                .map(|unit| MinionFrame {
                    kind: unit.kind,
                    id: unit.id(),
                    team: unit.team.into(),
                    position: unit.position.to_array(),
                    facing: unit.facing.to_array(),
                    health: unit.health,
                    attack_pose: unit.attack_pose(0.0),
                    slowed: unit.is_slowed(),
                })
                .collect(),
            towers: sim
                .towers()
                .iter()
                .filter(|tower| visible(NetEntityId::Tower(tower.id)))
                .map(|tower| TowerFrame {
                    id: tower.id,
                    health: tower.health,
                    telegraph: tower
                        .attack_telegraph()
                        .map(|(target, pose)| (target.to_array(), pose)),
                })
                .collect(),
            cores: [(Team::Tide, sim.tide_core), (Team::Gale, sim.gale_core)].map(
                |(team, health)| CoreFrame {
                    team: team.into(),
                    health,
                    protected: sim.core_is_protected(team),
                },
            ),
            anchor: sim.anchor.into(),
            bridge_effective_tick: round.bridge_effective_tick,
            projectiles: sim
                .projectile_frames()
                .filter(|frame| visible(NetEntityId::Projectile(frame.id)))
                .map(|frame| ProjectileFrame {
                    id: frame.id,
                    team: frame.team.into(),
                    position: frame.position,
                    direction: frame.direction,
                    kind: frame.kind,
                })
                .collect(),
            zones: sim
                .zones()
                .iter()
                .filter_map(|zone| {
                    let Combatant::Hero { id, .. } = zone.owner else {
                        return None;
                    };
                    visible(NetEntityId::Zone(zone.id)).then_some(ZoneFrame {
                        id: zone.id,
                        owner: id.into(),
                        center: zone.center.to_array(),
                        radius: zone.radius,
                        remaining: zone.remaining,
                        storm: zone.kind == ZoneKind::Storm,
                    })
                })
                .collect(),
            shockwaves: sim
                .shockwaves()
                .iter()
                .filter_map(|wave| {
                    let Combatant::Hero { id, .. } = wave.owner() else {
                        return None;
                    };
                    visible(NetEntityId::Shockwave(wave.id)).then_some(ShockwaveFrame {
                        id: wave.id,
                        owner: id.into(),
                        origin: wave.origin.to_array(),
                        radius: wave.radius,
                        max_radius: wave.max_radius,
                    })
                })
                .collect(),
            events: round
                .events
                .iter()
                .filter_map(|recorded| {
                    if team_index.is_some_and(|i| !recorded.visible_to_team[i]) {
                        return None;
                    }
                    let mut event = recorded.event.clone();
                    let keep = match &mut event.effect {
                        GameplayEvent::Attack { source, .. }
                        | GameplayEvent::Impact { source, .. } => event_visible(*source),
                        GameplayEvent::Death {
                            source,
                            victim,
                            position,
                            ..
                        } => {
                            let show = visible(*source) && visible(*victim);
                            let death_pos_hidden =
                                team_index.is_some_and(|i| !recorded.death_position_visible[i]);
                            if show && (!event_visible(*victim) || death_pos_hidden) {
                                *position = [0.0; 3];
                            }
                            show
                        }
                        GameplayEvent::Damage { source, target, .. } => {
                            visible(*source) && event_visible(*target)
                        }
                        GameplayEvent::CastRequest { player: caster, .. }
                        | GameplayEvent::CastEnded { player: caster, .. } => {
                            omniscient || viewer == Some(*caster)
                        }
                        GameplayEvent::AbilityStarted { player: caster, .. }
                        | GameplayEvent::AbilityReleased { player: caster, .. }
                        | GameplayEvent::PriorityParcelReady { player: caster, .. } => {
                            event_visible(NetEntityId::Hero(*caster))
                        }
                        GameplayEvent::PassiveTriggered {
                            player: caster,
                            position,
                            ..
                        } => {
                            event_visible(NetEntityId::Hero(*caster))
                                && viewer_team.is_none_or(|team| {
                                    sim.can_scout_point_for_team(
                                        team,
                                        glam::Vec3::from_array(*position),
                                    )
                                })
                        }
                        GameplayEvent::ImpactFeedback { target, .. } => match *target {
                            ImpactFeedbackRecipient::Body { id, .. } => event_visible(id),
                            ImpactFeedbackRecipient::Movable(id) => {
                                walls.iter().any(|wall| wall.id() == id)
                            }
                        },
                        GameplayEvent::ImpactMark { source, target, .. } => {
                            event_visible(*source)
                                && match *target {
                                    ImpactMarkRecipient::Body { id, .. } => event_visible(id),
                                    ImpactMarkRecipient::Movable(id) => {
                                        walls.iter().any(|wall| wall.id() == id)
                                    }
                                    ImpactMarkRecipient::Banner(id) => {
                                        delivery_zones.iter().any(|zone| u32::from(zone.owner) == id)
                                    }
                                    ImpactMarkRecipient::StaticTerrain { .. }
                                    | ImpactMarkRecipient::ArenaCover(_)
                                    | ImpactMarkRecipient::Core(_) => true,
                                }
                        }
                        GameplayEvent::Bridge { .. } => true,
                        GameplayEvent::MinionStrike { id, .. } => visible(NetEntityId::Minion(*id)),
                    };
                    keep.then_some(event)
                })
                .collect(),
        }
    }
}

pub(crate) fn event(event: SimEvent) -> Option<GameplayEvent> {
    match event {
        SimEvent::ImpactMark {
            source,
            target,
            point,
            normal,
            tick_fraction,
        } => Some(GameplayEvent::ImpactMark {
            source: source.into(),
            source_team: source.team().into(),
            target: match target {
                crosswinds_sim::ImpactMarkTarget::Body(body) => ImpactMarkRecipient::Body {
                    id: body.into(),
                    team: body.team().into(),
                },
                crosswinds_sim::ImpactMarkTarget::Movable(id) => ImpactMarkRecipient::Movable(id),
                crosswinds_sim::ImpactMarkTarget::Terrain(
                    crosswinds_sim::TerrainSurface::Static(id),
                ) => ImpactMarkRecipient::StaticTerrain(id),
                crosswinds_sim::ImpactMarkTarget::Terrain(
                    crosswinds_sim::TerrainSurface::ArenaCover(id),
                ) => ImpactMarkRecipient::ArenaCover(id),
                crosswinds_sim::ImpactMarkTarget::Core(team) => {
                    ImpactMarkRecipient::Core(team.into())
                }
                crosswinds_sim::ImpactMarkTarget::Banner(id) => ImpactMarkRecipient::Banner(id),
            },
            point: point.to_array(),
            normal: normal.to_array(),
            tick_fraction,
        }),
        SimEvent::ImpactFeedback {
            target,
            friendly,
            tick_fraction,
        } => Some(GameplayEvent::ImpactFeedback {
            target: match target {
                crosswinds_sim::ImpactFeedbackTarget::Body(body) => ImpactFeedbackRecipient::Body {
                    id: body.into(),
                    team: body.team().into(),
                },
                crosswinds_sim::ImpactFeedbackTarget::Movable(id) => {
                    ImpactFeedbackRecipient::Movable(id)
                }
            },
            friendly,
            tick_fraction,
        }),
        SimEvent::PriorityParcel {
            owner,
            position,
            transition: crosswinds_sim::DeliveryTransition::Ready,
        } => Some(GameplayEvent::PriorityParcelReady {
            player: owner.into(),
            position: position.to_array(),
        }),
        SimEvent::PassiveTriggered {
            owner,
            kind,
            position,
        } => Some(GameplayEvent::PassiveTriggered {
            player: owner.into(),
            kind,
            position: position.to_array(),
        }),
        SimEvent::AttackStarted { source, position } => Some(GameplayEvent::Attack {
            source: source.into(),
            team: source.team().into(),
            position: position.to_array(),
        }),
        SimEvent::Death(death) => Some(GameplayEvent::Death {
            source: death.killer.into(),
            victim: death.victim.into(),
            teams: [death.killer.team().into(), death.victim.team().into()],
            position: death.position.to_array(),
        }),
        SimEvent::Damage(hit) => Some(GameplayEvent::Damage {
            source: hit.source.into(),
            target: hit.target.into(),
            teams: [hit.source.team().into(), hit.target.team().into()],
            position: hit.position.to_array(),
            amount: hit.amount,
            tick_fraction: hit.tick_fraction,
        }),
        SimEvent::ProjectileImpact(hit) => Some(GameplayEvent::Impact {
            source: hit.source.into(),
            from: hit.from.to_array(),
            position: hit.center.to_array(),
            direction: hit.direction.to_array(),
            team: hit.team.into(),
            kind: hit.kind,
            hit: hit.outcome == AttackOutcome::Hit,
            blocked: hit.outcome == AttackOutcome::Blocked,
            stopped: hit.stopped,
            tick_fraction: hit.tick_fraction,
        }),
        SimEvent::AnchorOpened => Some(GameplayEvent::Bridge { open: true }),
        SimEvent::AnchorClosed => Some(GameplayEvent::Bridge { open: false }),
        SimEvent::MinionStrike {
            id,
            position,
            landed,
            tick_fraction,
        } => Some(GameplayEvent::MinionStrike {
            id,
            position: position.to_array(),
            landed,
            tick_fraction,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lobby::{Lobby, SEAT_COUNT};
    use crosswinds_protocol::{AbilitySlot, HeroPick, MatchEvent, MatchId};

    #[test]
    fn impact_mark_and_flash_preserve_target_and_tick_fraction() {
        let hero = Combatant::Hero {
            id: crosswinds_sim::HeroInstanceId(0),
            team: Team::Tide,
            hero: crosswinds_sim::HeroId::Pip,
        };
        let target = Combatant::Minion {
            team: Team::Gale,
            id: 7,
        };
        let mark = event(SimEvent::ImpactMark {
            source: hero,
            target: crosswinds_sim::ImpactMarkTarget::Body(target),
            point: glam::Vec3::new(1.0, 2.0, 3.0),
            normal: glam::Vec3::Y,
            tick_fraction: 0.25,
        })
        .unwrap();
        assert!(matches!(
            mark,
            GameplayEvent::ImpactMark {
                target: ImpactMarkRecipient::Body {
                    id: NetEntityId::Minion(7),
                    ..
                },
                point: [1.0, 2.0, 3.0],
                normal: [0.0, 1.0, 0.0],
                tick_fraction: 0.25,
                ..
            }
        ));
        let flash = event(SimEvent::ImpactFeedback {
            target: crosswinds_sim::ImpactFeedbackTarget::Body(target),
            friendly: false,
            tick_fraction: 0.5,
        })
        .unwrap();
        assert!(matches!(
            flash,
            GameplayEvent::ImpactFeedback {
                target: ImpactFeedbackRecipient::Body {
                    id: NetEntityId::Minion(7),
                    ..
                },
                friendly: false,
                tick_fraction: 0.5
            }
        ));
    }

    #[test]
    fn contested_push_uses_real_server_ticks_and_reports_transitions() {
        use crosswinds_sim::{
            AbilityId, ContestedPushTransition, HeroId, MatchCommand, MatchState, TerrainBox,
        };
        let _telemetry = std::env::var_os("CROSSWINDS_TEST_TELEMETRY").map(|_| {
            let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-server");
            crate::logging::init();
            telemetry
        });
        let mut game = MatchState::arena_practice_with_seed(HeroId::Pip, 0);
        let seats: Vec<_> = game.heroes().map(|hero| hero.instance).collect();
        for seat in seats {
            game.take_control_from_bot(seat);
        }
        let owner = game.hero.instance;
        let enemy = game.enemy.instance;
        game.hero.position = glam::Vec3::new(0.0, 1.0, -2.0);
        game.hero.level = 6;
        game.hero.skill_points = 1;
        let ability = AbilityId::PipGrandOpening;
        let outcomes = game.step_campaign([
            (owner, MatchCommand::RankUp { ability }),
            (
                owner,
                MatchCommand::AimAt {
                    point: [0.0, 0.0, 0.0],
                },
            ),
            (owner, MatchCommand::Cast { ability }),
        ]);
        assert!(
            outcomes.iter().all(|(_, _, accepted)| *accepted),
            "{outcomes:?}"
        );
        for _ in 0..45 {
            game.step_campaign([]);
        }
        assert!(
            !game.delivery_zones().is_empty(),
            "the real cast should create the zone"
        );
        let wall = game
            .add_pushable_wall(
                TerrainBox {
                    center: [0.0, 1.0, 4.0],
                    size: [2.0, 2.0, 0.4],
                },
                0.3,
            )
            .unwrap();
        game.hero.position = glam::Vec3::new(0.0, 1.0, 3.599);
        game.enemy.position = glam::Vec3::new(0.0, 1.0, 4.511);
        game.hero.facing = glam::Vec3::NEG_Z;
        game.enemy.facing = glam::Vec3::NEG_Z;
        let start = game.pushable_walls()[wall].bounds().center[2];
        let mut started = false;
        let mut ended = false;
        for tick in 0..36 {
            if tick < 30 {
                game.step_campaign([
                    (
                        enemy,
                        MatchCommand::Move {
                            direction: [0.0, 0.0, -1.0],
                        },
                    ),
                    (
                        owner,
                        MatchCommand::Move {
                            direction: [0.0, 0.0, 1.0],
                        },
                    ),
                ]);
            } else {
                game.step_campaign([]);
            }
            for event in &game.events {
                started |= matches!(
                    event,
                    SimEvent::ContestedPush(ContestedPushTransition::Started)
                );
                ended |= matches!(
                    event,
                    SimEvent::ContestedPush(ContestedPushTransition::Ended)
                );
                crate::play_telemetry::match_event(
                    event,
                    game.time,
                    gotel::opentelemetry::Context::current,
                );
            }
        }
        assert!(
            started && ended,
            "the server should observe both ends of the push"
        );
        assert!(game.pushable_walls()[wall].bounds().center[2] > start + 0.5);
    }

    #[test]
    fn bush_concealment_scrubs_enemy_position_until_a_reveal() {
        let mut lobby = Lobby::new(60);
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(MatchId(1), lobby.roster(), None);
        let bush = crosswinds_sim::concealment_bushes(round.sim.terrain())
            .next()
            .unwrap();
        round.sim.enemy.position = bush.center + glam::Vec3::Y;
        round.sim.hero.position = round.sim.enemy.position + glam::Vec3::X * (bush.radius + 2.0);
        let actual = round.sim.enemy.position.to_array();
        round
            .events
            .push_back(crate::match_host::RecordedEvent::visible(MatchEvent {
                tick: 1,
                ordinal: 0,
                effect: GameplayEvent::PriorityParcelReady {
                    player: PlayerId(5),
                    position: actual,
                },
            }));
        round.events.extend(
            [
                MatchEvent {
                    tick: 1,
                    ordinal: 1,
                    effect: GameplayEvent::ImpactMark {
                        source: NetEntityId::Hero(PlayerId(5)),
                        source_team: crosswinds_protocol::Team::Gale,
                        target: ImpactMarkRecipient::StaticTerrain(42),
                        point: actual,
                        normal: [0.0, 1.0, 0.0],
                        tick_fraction: 0.5,
                    },
                },
                MatchEvent {
                    tick: 1,
                    ordinal: 2,
                    effect: GameplayEvent::ImpactMark {
                        source: NetEntityId::Hero(PlayerId(0)),
                        source_team: crosswinds_protocol::Team::Tide,
                        target: ImpactMarkRecipient::Body {
                            id: NetEntityId::Hero(PlayerId(5)),
                            team: crosswinds_protocol::Team::Gale,
                        },
                        point: actual,
                        normal: [0.0, 1.0, 0.0],
                        tick_fraction: 0.5,
                    },
                },
                MatchEvent {
                    tick: 1,
                    ordinal: 3,
                    effect: GameplayEvent::ImpactFeedback {
                        target: ImpactFeedbackRecipient::Body {
                            id: NetEntityId::Hero(PlayerId(5)),
                            team: crosswinds_protocol::Team::Gale,
                        },
                        friendly: false,
                        tick_fraction: 0.5,
                    },
                },
            ]
            .into_iter()
            .map(crate::match_host::RecordedEvent::visible),
        );
        let snapshot = Visibility::default().snapshot(&round, PlayerId(0), 1, None);
        let enemy = snapshot
            .heroes
            .iter()
            .find(|hero| hero.player == PlayerId(5))
            .unwrap();
        assert!(enemy.hidden_in_bush);
        assert_eq!(enemy.position, [0.0; 3]);
        assert_eq!(enemy.vitals, None);
        assert!(
            snapshot.events.is_empty(),
            "the ready event must not disclose the hidden position"
        );
        assert!(
            snapshot
                .heroes
                .iter()
                .any(|hero| hero.player == PlayerId(5)),
            "the roster remains visible"
        );
        round
            .sim
            .enemy
            .statuses
            .push(crosswinds_sim::StatusEffect::Revealed {
                to: round.sim.hero.team,
                remaining: 1.0,
            });
        let snapshot = Visibility::default().snapshot(&round, PlayerId(0), 2, None);
        let enemy = snapshot
            .heroes
            .iter()
            .find(|hero| hero.player == PlayerId(5))
            .unwrap();
        assert!(!enemy.hidden_in_bush);
        assert_eq!(enemy.position, actual);
        assert!(enemy.vitals.is_some());
        assert_eq!(snapshot.events.len(), 4);
    }

    #[test]
    fn bush_visibility_transitions_are_instrumented_from_real_ticks() {
        let _telemetry = std::env::var_os("CROSSWINDS_TEST_TELEMETRY").map(|_| {
            let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-server");
            crate::logging::init();
            telemetry
        });
        let mut game = crosswinds_sim::MatchState::new(crosswinds_sim::HeroId::Pip);
        let bush = crosswinds_sim::concealment_bushes(game.terrain())
            .next()
            .unwrap();
        game.enemy.position = bush.center + glam::Vec3::Y;
        game.hero.position = game.enemy.position + glam::Vec3::X * (bush.radius + 2.0);
        game.tick(crosswinds_sim::MATCH_TICK_SECONDS);
        game.hero.position = game.enemy.position;
        game.tick(crosswinds_sim::MATCH_TICK_SECONDS);
        assert!(
            game.events
                .contains(&SimEvent::BushVisibility { hidden: false })
        );
        for event in &game.events {
            crate::play_telemetry::match_event(
                event,
                game.time,
                gotel::opentelemetry::Context::current,
            );
        }
        game.hero.position = game.enemy.position + glam::Vec3::X * (bush.radius + 2.0);
        game.tick(crosswinds_sim::MATCH_TICK_SECONDS);
        assert!(
            game.events
                .contains(&SimEvent::BushVisibility { hidden: true })
        );
        for event in &game.events {
            crate::play_telemetry::match_event(
                event,
                game.time,
                gotel::opentelemetry::Context::current,
            );
        }
    }

    #[test]
    fn snapshots_publish_the_authoritative_movable_wall_position() {
        let mut lobby = Lobby::new(60);
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(MatchId(1), lobby.roster(), None);
        let baseline = Visibility::default().snapshot(&round, PlayerId(0), 1, None);
        assert_eq!(baseline.pushable_walls.len(), 1);
        assert_eq!(baseline.pushable_latched, [false]);
        assert_eq!(baseline.pushable_cooldowns, [false]);
        round.sim.hero.position = glam::Vec3::new(-158.5, -1.0, 19.0);
        round.sim.hero.facing = -glam::Vec3::X;
        for _ in 0..2400 {
            round.sim.apply_command(crosswinds_sim::MatchCommand::Move {
                direction: (-glam::Vec3::X).to_array(),
            });
            round.sim.tick(crosswinds_sim::MATCH_TICK_SECONDS);
            if round.sim.pushable_walls()[0].is_latched() {
                break;
            }
        }
        let update = Visibility::default().snapshot(&round, PlayerId(0), 2, None);
        assert!(update.pushable_walls[0][0] < baseline.pushable_walls[0][0] - 7.9);
        assert_eq!(update.pushable_latched, [true]);
        let other_player = Visibility::default().snapshot(&round, PlayerId(1), 2, None);
        assert_eq!(other_player.pushable_latched, [true]);
        round.sim.hero.position = glam::Vec3::new(-155.0, -1.0, 19.0);
        round.sim.tick(90.1);
        let released = Visibility::default().snapshot(&round, PlayerId(1), 3, None);
        assert_eq!(released.pushable_latched, [false]);
        round.sim.tick(4.0);
        let cooling = Visibility::default().snapshot(&round, PlayerId(1), 4, None);
        assert_eq!(cooling.pushable_cooldowns, [true]);
    }

    #[test]
    fn private_event_round_publishes_its_map_and_all_movable_scenery() {
        use crosswinds_protocol::{RoomMap, RoomMode, RoomRules};
        let mut lobby = Lobby::new(60).with_rules(RoomRules {
            mode: RoomMode::Arena,
            map: RoomMap::BellringPushEvent,
        });
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(MatchId(1), lobby.roster(), None);
        let snapshot = Visibility::default().snapshot(&round, PlayerId(0), 1, None);
        assert!(snapshot.arena.unwrap().push_event);
        assert_eq!(snapshot.pushable_walls.len(), 7);
        assert!(snapshot.dynamic_pushables.is_empty());
        let index = round
            .sim
            .add_pushable_wall(
                crosswinds_sim::TerrainBox {
                    center: [0.0, 1.0, 6.0],
                    size: [2.0, 2.0, 1.0],
                },
                0.25,
            )
            .expect("open event arena placement");
        let id = round.sim.pushable_walls()[index].id();
        for player in [PlayerId(0), PlayerId(5)] {
            let snapshot = Visibility::default().snapshot(&round, player, 2, None);
            assert_eq!(snapshot.pushable_walls.len(), 8);
            assert_eq!(snapshot.dynamic_pushables.len(), 1);
            assert_eq!(snapshot.dynamic_pushables[0].id, id);
            assert_eq!(
                snapshot.dynamic_pushables[0].bounds.center,
                snapshot.pushable_walls[index]
            );
        }
    }

    #[test]
    fn folding_screen_is_not_sent_to_an_unaware_enemy_team() {
        let _telemetry = std::env::var_os("CROSSWINDS_TEST_TELEMETRY").map(|_| {
            let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-server");
            crate::logging::init();
            telemetry
        });
        use crosswinds_protocol::{RoomMap, RoomMode, RoomRules};
        let mut lobby = Lobby::new(60).with_rules(RoomRules {
            mode: RoomMode::Arena,
            map: RoomMap::BellringPushEvent,
        });
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(MatchId(1), lobby.roster(), None);
        round.sim.hero.position = glam::Vec3::new(0.0, 1.0, 0.0);
        let id = round
            .sim
            .deploy_folding_screen(round.sim.hero.instance, glam::Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        for event in &round.sim.events {
            crate::play_telemetry::match_event(
                event,
                round.sim.time,
                gotel::opentelemetry::Context::current,
            );
        }
        round.sim.tick(0.2);
        let own = Visibility::default().snapshot(&round, PlayerId(0), 1, None);
        let hidden = Visibility::default().snapshot(&round, PlayerId(5), 1, None);
        assert!(own.dynamic_pushables.iter().any(|frame| frame.id == id));
        assert!(!hidden.dynamic_pushables.iter().any(|frame| frame.id == id));
        assert_eq!(own.pushable_walls.len(), hidden.pushable_walls.len() + 1);
        round.sim.enemy.position = glam::Vec3::new(0.0, 1.0, 10.0);
        let seen = Visibility::default().snapshot(&round, PlayerId(5), 2, None);
        let screen = seen
            .dynamic_pushables
            .iter()
            .find(|frame| frame.id == id)
            .unwrap()
            .screen
            .as_ref()
            .unwrap();
        assert!((screen.openness - 0.5).abs() < 0.001);
        round.sim.tick(0.2);
        assert!(round.sim.events.iter().any(|event| matches!(
            event,
            crosswinds_sim::SimEvent::FoldingScreen(crosswinds_sim::ScreenTransition::Opened)
        )));
        for event in &round.sim.events {
            crate::play_telemetry::match_event(
                event,
                round.sim.time,
                gotel::opentelemetry::Context::current,
            );
        }
        round.sim.events.clear();
        assert_eq!(
            round.sim.recall_folding_screen(round.sim.hero.instance),
            crosswinds_sim::ScreenRecall::Folded
        );
        for event in &round.sim.events {
            crate::play_telemetry::match_event(
                event,
                round.sim.time,
                gotel::opentelemetry::Context::current,
            );
        }
        round.sim.tick(0.4);
        round.sim.enemy.position = glam::Vec3::new(0.0, 1.0, 10.0);
        round
            .sim
            .deploy_folding_screen(round.sim.hero.instance, glam::Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        round.sim.enemy.position = glam::Vec3::new(0.0, 1.0, 6.0);
        round.sim.tick(0.4);
        assert!(round.sim.events.iter().any(|event| matches!(
            event,
            crosswinds_sim::SimEvent::FoldingScreen(crosswinds_sim::ScreenTransition::Blocked)
        )));
        for event in &round.sim.events {
            crate::play_telemetry::match_event(
                event,
                round.sim.time,
                gotel::opentelemetry::Context::current,
            );
        }
    }

    #[test]
    fn snapshots_scope_hero_state_and_cast_responses_before_sending() {
        let viewer = PlayerId(0);
        let enemy = PlayerId(5);
        let mut lobby = Lobby::new(60);
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(MatchId(1), lobby.roster(), None);
        round.events.extend(
            [
                MatchEvent {
                    tick: 1,
                    ordinal: 0,
                    effect: GameplayEvent::Attack {
                        source: NetEntityId::Hero(enemy),
                        team: crosswinds_protocol::Team::Gale,
                        position: [5.0, 1.0, 2.0],
                    },
                },
                MatchEvent {
                    tick: 1,
                    ordinal: 1,
                    effect: GameplayEvent::CastRequest {
                        player: enemy,
                        sequence: 7,
                        slot: AbilitySlot::First,
                        accepted: false,
                    },
                },
                MatchEvent {
                    tick: 1,
                    ordinal: 2,
                    effect: GameplayEvent::Bridge { open: true },
                },
                MatchEvent {
                    tick: 1,
                    ordinal: 3,
                    effect: GameplayEvent::AbilityReleased {
                        player: enemy,
                        slot: AbilitySlot::First,
                    },
                },
                MatchEvent {
                    tick: 1,
                    ordinal: 4,
                    effect: GameplayEvent::AbilityStarted {
                        player: enemy,
                        slot: AbilitySlot::First,
                    },
                },
            ]
            .into_iter()
            .map(crate::match_host::RecordedEvent::visible),
        );
        let visibility = Visibility {
            visible: |viewer, entity| {
                viewer != PlayerId(0) || entity != NetEntityId::Hero(PlayerId(5))
            },
        };
        let own = visibility.snapshot(&round, viewer, 1, None);
        assert!(own.heroes.iter().any(|hero| hero.player == viewer));
        assert!(!own.heroes.iter().any(|hero| hero.player == enemy));
        assert_eq!(
            own.events
                .iter()
                .map(|event| event.ordinal)
                .collect::<Vec<_>>(),
            [2]
        );
        let enemy_view = visibility.snapshot(&round, enemy, 1, None);
        assert!(enemy_view.heroes.iter().any(|hero| hero.player == enemy));
        assert_eq!(enemy_view.events.len(), 5);
    }

    #[test]
    fn scoreboard_visibility_uses_the_viewers_team_at_each_snapshot() {
        let mut lobby = Lobby::new(60);
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(MatchId(1), lobby.roster(), None);
        let team = crosswinds_sim::Team::Tide;
        let ally = crosswinds_sim::TeamRole::Support.hero(team);
        let enemy = round.sim.enemy.instance.into();
        let viewer = round.sim.hero.instance.into();
        let visibility = Visibility::default();
        let enemy_vitals = |round: &LiveRound, tick| {
            visibility
                .snapshot(round, viewer, tick, None)
                .heroes
                .into_iter()
                .find(|hero| hero.player == enemy)
                .unwrap()
                .vitals
        };
        let opposing_base = round.sim.enemy.position;
        round.sim.enemy.health = 233.0;
        round.sim.enemy.mana = 77.0;
        assert_eq!(enemy_vitals(&round, 1), None);
        round.sim.hero.position.x += 100.0;
        round.sim.enemy.position = round.sim.hero_instance(ally).unwrap().position;
        assert_eq!(
            enemy_vitals(&round, 2),
            Some(HeroVitals {
                health: 233.0,
                mana: 77.0,
                shield: 0.0,
            })
        );
        round.sim.enemy.position = opposing_base;
        assert_eq!(enemy_vitals(&round, 3), None);
    }

    #[test]
    fn snapshots_carry_composed_haste_and_slow_for_client_prediction() {
        let mut lobby = Lobby::new(60);
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(MatchId(1), lobby.roster(), None);
        round
            .sim
            .hero
            .statuses
            .push(crosswinds_sim::StatusEffect::Haste {
                multiplier: 1.4,
                remaining: 2.0,
            });
        let viewer = PlayerId(0);
        let frame = Visibility::default()
            .snapshot(&round, viewer, 1, None)
            .heroes
            .into_iter()
            .find(|hero| hero.player == viewer)
            .unwrap();
        assert!((frame.speed_multiplier - 1.4).abs() < 0.0001);
        assert!(!frame.slowed);
        round
            .sim
            .hero
            .statuses
            .push(crosswinds_sim::StatusEffect::Slowed {
                multiplier: 0.5,
                remaining: 1.0,
            });
        let frame = Visibility::default()
            .snapshot(&round, viewer, 2, None)
            .heroes
            .into_iter()
            .find(|hero| hero.player == viewer)
            .unwrap();
        assert!((frame.speed_multiplier - 0.7).abs() < 0.0001);
        assert!(frame.slowed);
    }

    #[test]
    fn minion_movable_mode_reports_real_state_changes() {
        let _telemetry = std::env::var_os("CROSSWINDS_TEST_TELEMETRY").map(|_| {
            let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-server");
            crate::logging::init();
            telemetry
        });
        let mut game = crosswinds_sim::MatchState::new(crosswinds_sim::HeroId::Sable);
        for enabled in [true, false] {
            game.set_minions_can_push_movables(enabled);
            let event = game.events.last().expect("mode transition");
            assert!(
                matches!(event, crosswinds_sim::SimEvent::MinionMovableMode { enabled: actual } if *actual == enabled)
            );
            crate::play_telemetry::match_event(
                event,
                game.time,
                gotel::opentelemetry::Context::current,
            );
        }
        let count = game.events.len();
        game.set_minions_can_push_movables(false);
        assert_eq!(game.events.len(), count);
    }

    #[test]
    fn unowned_body_impulse_runs_on_server_ticks() {
        let _telemetry = std::env::var_os("CROSSWINDS_TEST_TELEMETRY").map(|_| {
            let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-server");
            crate::logging::init();
            telemetry
        });
        let mut game =
            crosswinds_sim::MatchState::arena_practice_with_seed(crosswinds_sim::HeroId::Sable, 0);
        let index = game
            .add_pushable_wall(
                crosswinds_sim::TerrainBox {
                    center: [0.0, 1.0, 5.0],
                    size: [2.0, 2.0, 0.5],
                },
                0.3,
            )
            .unwrap();
        let id = game.pushable_walls()[index].id();
        assert!(!game.request_movable_impulse(
            id,
            glam::Vec3::ZERO,
            None,
            crosswinds_sim::TerrainImpulseSource::BodyInteraction,
            0.9
        ));
        for event in &game.events {
            crate::play_telemetry::match_event(
                event,
                game.time,
                gotel::opentelemetry::Context::current,
            );
        }
        game.events.clear();
        assert!(game.request_movable_impulse(
            id,
            glam::Vec3::Z,
            None,
            crosswinds_sim::TerrainImpulseSource::BodyInteraction,
            0.9
        ));
        for event in &game.events {
            crate::play_telemetry::match_event(
                event,
                game.time,
                gotel::opentelemetry::Context::current,
            );
        }
        let mut completed = false;
        for _ in 0..30 {
            game.step_campaign([]);
            for event in &game.events {
                crate::play_telemetry::match_event(
                    event,
                    game.time,
                    gotel::opentelemetry::Context::current,
                );
                completed |= matches!(
                    event,
                    crosswinds_sim::SimEvent::TerrainImpulse(
                        crosswinds_sim::TerrainImpulseTransition::Completed,
                        crosswinds_sim::TerrainImpulseSource::BodyInteraction
                    )
                );
            }
            if completed {
                break;
            }
        }
        assert!(completed);
        assert!(game.pushable_walls()[index].bounds().center[2] > 5.5);
    }

    #[test]
    fn removed_movable_cancels_pending_body_impulse() {
        let _telemetry = std::env::var_os("CROSSWINDS_TEST_TELEMETRY").map(|_| {
            let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-server");
            crate::logging::init();
            telemetry
        });
        let mut game =
            crosswinds_sim::MatchState::arena_practice_with_seed(crosswinds_sim::HeroId::Sable, 0);
        game.hero.position = glam::Vec3::new(0.0, 1.0, 0.0);
        let owner = game.hero.instance;
        let id = game
            .deploy_folding_screen(owner, glam::Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        for _ in 0..30 {
            game.step_campaign([]);
        }
        assert!(game.request_movable_impulse(
            id,
            glam::Vec3::Z,
            None,
            crosswinds_sim::TerrainImpulseSource::BodyInteraction,
            0.9
        ));
        assert_eq!(
            game.recall_folding_screen(owner),
            crosswinds_sim::ScreenRecall::Folded
        );
        game.step_campaign([]);
        let mut cancelled = false;
        for event in &game.events {
            crate::play_telemetry::match_event(
                event,
                game.time,
                gotel::opentelemetry::Context::current,
            );
            cancelled |= matches!(
                event,
                crosswinds_sim::SimEvent::TerrainImpulse(
                    crosswinds_sim::TerrainImpulseTransition::Cancelled,
                    crosswinds_sim::TerrainImpulseSource::BodyInteraction
                )
            );
        }
        assert!(cancelled);
    }

    #[test]
    fn delivery_zone_snapshots_follow_team_sight() {
        let _telemetry = std::env::var_os("CROSSWINDS_TEST_TELEMETRY").map(|_| {
            let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-server");
            crate::logging::init();
            telemetry
        });
        fn record(round: &LiveRound) {
            for event in &round.sim.events {
                crate::play_telemetry::match_event(
                    event,
                    round.sim.time,
                    gotel::opentelemetry::Context::current,
                );
            }
        }
        let mut lobby = Lobby::new(60).with_rules(crosswinds_protocol::RoomRules::for_mode(
            crosswinds_protocol::RoomMode::Arena,
        ));
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(MatchId(1), lobby.roster(), None);
        round.sim.hero.position = glam::Vec3::new(0.0, 1.0, 0.0);
        let hero = round.sim.hero.instance;
        let ability = &mut round.sim.hero.definition.abilities[2];
        ability.id = crosswinds_sim::AbilityId::PipGrandOpening;
        ability.windup = 0.1;
        let commands = [
            (
                hero,
                crosswinds_sim::MatchCommand::RankUp {
                    ability: crosswinds_sim::AbilityId::PipGrandOpening,
                },
            ),
            (
                hero,
                crosswinds_sim::MatchCommand::AimAt {
                    point: [0.0, 0.0, 5.0],
                },
            ),
            (
                hero,
                crosswinds_sim::MatchCommand::Cast {
                    ability: crosswinds_sim::AbilityId::PipGrandOpening,
                },
            ),
        ];
        assert!(
            round
                .sim
                .step_campaign(commands)
                .iter()
                .all(|(_, _, accepted)| *accepted)
        );
        record(&round);
        for _ in 0..10 {
            round.sim.step_campaign([]);
            record(&round);
        }
        let own = Visibility::default().snapshot(&round, PlayerId(0), 1, None);
        let hidden = Visibility::default().snapshot(&round, PlayerId(5), 1, None);
        assert_eq!(own.delivery_zones.len(), 1);
        assert!(hidden.delivery_zones.is_empty());
        round.sim.enemy.position = glam::Vec3::new(0.0, 1.0, 6.0);
        let seen = Visibility::default().snapshot(&round, PlayerId(5), 2, None);
        assert_eq!(seen.delivery_zones.len(), 1);
        for _ in 0..60 {
            round.sim.step_campaign([]);
            record(&round);
        }
        let health = round.sim.enemy.health;
        let recast = [
            (
                hero,
                crosswinds_sim::MatchCommand::Aim {
                    direction: [0.0, 0.0, 1.0],
                },
            ),
            (
                hero,
                crosswinds_sim::MatchCommand::Cast {
                    ability: crosswinds_sim::AbilityId::PipGrandOpening,
                },
            ),
        ];
        assert!(
            round
                .sim
                .step_campaign(recast)
                .iter()
                .all(|(_, _, accepted)| *accepted)
        );
        record(&round);
        // The gust travels from the back of the seven-meter zone; allow its
        // windup and wavefront to reach the enemy beyond the banner.
        for _ in 0..70 {
            round.sim.step_campaign([]);
            record(&round);
        }
        assert!(round.sim.enemy.health < health);
        let after = Visibility::default().snapshot(&round, PlayerId(5), 3, None);
        assert!(!after.delivery_zones[0].gust_available);
        let banner_health = after.delivery_zones[0].health;
        let enemy = round.sim.enemy.instance;
        let attack = [
            (
                enemy,
                crosswinds_sim::MatchCommand::AimAt {
                    point: [0.0, 1.0, 5.0],
                },
            ),
            (enemy, crosswinds_sim::MatchCommand::BasicAttack),
        ];
        assert!(
            round
                .sim
                .step_campaign(attack)
                .iter()
                .all(|(_, _, accepted)| *accepted)
        );
        record(&round);
        for _ in 0..30 {
            round.sim.step_campaign([]);
            record(&round);
        }
        let damaged = Visibility::default().snapshot(&round, PlayerId(5), 4, None);
        assert!(damaged.delivery_zones[0].health < banner_health);
        let mut destroyed = false;
        for _ in 0..8 {
            round.sim.step_campaign(attack);
            record(&round);
            for _ in 0..40 {
                round.sim.step_campaign([]);
                record(&round);
                destroyed |= round.sim.events.iter().any(|event| {
                    matches!(
                        event,
                        crosswinds_sim::SimEvent::DeliveryZone(
                            crosswinds_sim::DeliveryZoneTransition::Destroyed
                        )
                    )
                });
                if destroyed {
                    break;
                }
            }
            if destroyed {
                break;
            }
        }
        assert!(destroyed);
        assert!(
            Visibility::default()
                .snapshot(&round, PlayerId(5), 5, None)
                .delivery_zones
                .is_empty()
        );
    }

    #[test]
    fn wind_ribbon_snapshots_follow_team_sight() {
        let mut lobby = Lobby::new(60).with_rules(crosswinds_protocol::RoomRules::for_mode(
            crosswinds_protocol::RoomMode::Arena,
        ));
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(MatchId(1), lobby.roster(), None);
        round.sim.hero.position = glam::Vec3::new(0.0, 1.0, 0.0);
        assert!(round.sim.leave_wind_ribbon(
            round.sim.hero.instance,
            glam::Vec3::new(0.0, 1.0, 0.0),
            glam::Vec3::new(6.0, 1.0, 0.0)
        ));
        let own = Visibility::default().snapshot(&round, PlayerId(0), 1, None);
        let hidden = Visibility::default().snapshot(&round, PlayerId(5), 1, None);
        assert_eq!(own.wind_ribbons.len(), 1);
        assert!(hidden.wind_ribbons.is_empty());
        round.sim.enemy.position = glam::Vec3::new(0.0, 1.0, 6.0);
        let seen = Visibility::default().snapshot(&round, PlayerId(5), 2, None);
        assert_eq!(seen.wind_ribbons.len(), 1);
    }

    #[test]
    fn authoritative_ticks_activate_a_crossed_ribbon_and_export_its_lifecycle() {
        let _telemetry = std::env::var_os("CROSSWINDS_TEST_TELEMETRY").map(|_| {
            let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-server");
            crate::logging::init();
            telemetry
        });
        let mut lobby = Lobby::new(60).with_rules(crosswinds_protocol::RoomRules::for_mode(
            crosswinds_protocol::RoomMode::Arena,
        ));
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(MatchId(1), lobby.roster(), None);
        round.sim.hero.position = glam::Vec3::new(-2.0, 1.0, 0.0);
        let owner = crosswinds_sim::HeroInstanceId(1);
        assert!(round.sim.leave_wind_ribbon(
            owner,
            glam::Vec3::new(0.0, 1.0, -3.0),
            glam::Vec3::new(0.0, 1.0, 3.0)
        ));
        for event in &round.sim.events {
            crate::play_telemetry::match_event(
                event,
                round.sim.time,
                gotel::opentelemetry::Context::current,
            );
        }
        let mut activated = false;
        for _ in 0..20 {
            round.sim.step_campaign([(
                round.sim.hero.instance,
                crosswinds_sim::MatchCommand::Move {
                    direction: [1.0, 0.0, 0.0],
                },
            )]);
            for event in &round.sim.events {
                crate::play_telemetry::match_event(
                    event,
                    round.sim.time,
                    gotel::opentelemetry::Context::current,
                );
                activated |= matches!(
                    event,
                    crosswinds_sim::SimEvent::WindRibbon(
                        crosswinds_sim::WindRibbonTransition::Activated
                    )
                );
            }
            if activated {
                break;
            }
        }
        assert!(activated);
        assert!(round.sim.wind_ribbons().is_empty());
        use crosswinds_sim::Player;
        assert!(round.sim.hero.speed_multiplier() > 1.0);
        round.sim.events.clear();
        assert!(round.sim.leave_wind_ribbon(
            owner,
            glam::Vec3::new(10.0, 1.0, 0.0),
            glam::Vec3::new(14.0, 1.0, 0.0)
        ));
        for event in &round.sim.events {
            crate::play_telemetry::match_event(
                event,
                round.sim.time,
                gotel::opentelemetry::Context::current,
            );
        }
        let mut expired = false;
        for _ in 0..125 {
            round.sim.step_campaign([]);
            for event in &round.sim.events {
                crate::play_telemetry::match_event(
                    event,
                    round.sim.time,
                    gotel::opentelemetry::Context::current,
                );
                expired |= matches!(
                    event,
                    crosswinds_sim::SimEvent::WindRibbon(
                        crosswinds_sim::WindRibbonTransition::Expired
                    )
                );
            }
            if expired {
                break;
            }
        }
        assert!(expired);
    }

    #[test]
    fn authoritative_dash_snapshots_and_lifecycle_are_tick_driven() {
        let _telemetry = std::env::var_os("CROSSWINDS_TEST_TELEMETRY").map(|_| {
            let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-server");
            crate::logging::init();
            telemetry
        });
        let mut lobby = Lobby::new(60).with_rules(crosswinds_protocol::RoomRules::for_mode(
            crosswinds_protocol::RoomMode::Arena,
        ));
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(MatchId(1), lobby.roster(), None);
        let hero = round.sim.hero.instance;
        round.sim.hero.position = glam::Vec3::new(0.0, 1.0, 0.0);
        assert!(round.sim.start_express_dash(hero, glam::Vec3::Z));
        for event in &round.sim.events {
            crate::play_telemetry::match_event(
                event,
                round.sim.time,
                gotel::opentelemetry::Context::current,
            );
        }
        let before = Visibility::default().snapshot(&round, PlayerId(0), 1, None);
        assert!(
            before
                .heroes
                .iter()
                .find(|frame| frame.player == PlayerId(0))
                .unwrap()
                .dashing
        );
        for _ in 0..30 {
            round.sim.step_campaign([]);
            for event in &round.sim.events {
                crate::play_telemetry::match_event(
                    event,
                    round.sim.time,
                    gotel::opentelemetry::Context::current,
                );
            }
            if !round.sim.is_express_dashing(hero) {
                break;
            }
        }
        let after = Visibility::default().snapshot(&round, PlayerId(0), 2, None);
        assert!(
            !after
                .heroes
                .iter()
                .find(|frame| frame.player == PlayerId(0))
                .unwrap()
                .dashing
        );
        assert!(round.sim.hero.position.z > 4.0);
        assert_eq!(round.sim.wind_ribbons().len(), 1);
        round.sim.hero.position = glam::Vec3::new(0.0, 1.0, 0.0);
        assert!(round.sim.start_express_dash(hero, glam::Vec3::Z));
        round
            .sim
            .add_pushable_wall(
                crosswinds_sim::TerrainBox {
                    center: [0.0, 1.0, 3.0],
                    size: [2.0, 2.0, 0.5],
                },
                0.2,
            )
            .unwrap();
        round
            .sim
            .add_pushable_wall(
                crosswinds_sim::TerrainBox {
                    center: [0.0, 1.0, 3.9],
                    size: [2.0, 2.0, 0.5],
                },
                0.2,
            )
            .unwrap();
        let mut blocked = false;
        let mut shove_started = false;
        for _ in 0..30 {
            round.sim.step_campaign([]);
            for event in &round.sim.events {
                crate::play_telemetry::match_event(
                    event,
                    round.sim.time,
                    gotel::opentelemetry::Context::current,
                );
                blocked |= matches!(
                    event,
                    crosswinds_sim::SimEvent::ExpressDash(
                        crosswinds_sim::ExpressDashTransition::Blocked
                    )
                );
                shove_started |= matches!(
                    event,
                    crosswinds_sim::SimEvent::TerrainImpulse(
                        crosswinds_sim::TerrainImpulseTransition::Started,
                        _
                    )
                );
            }
            if blocked {
                break;
            }
        }
        assert!(blocked);
        assert!(shove_started);
        let mut shove_blocked = false;
        for _ in 0..30 {
            round.sim.step_campaign([]);
            for event in &round.sim.events {
                crate::play_telemetry::match_event(
                    event,
                    round.sim.time,
                    gotel::opentelemetry::Context::current,
                );
                shove_blocked |= matches!(
                    event,
                    crosswinds_sim::SimEvent::TerrainImpulse(
                        crosswinds_sim::TerrainImpulseTransition::Blocked,
                        _
                    )
                );
            }
            if shove_blocked {
                break;
            }
        }
        assert!(shove_blocked);
        round.sim.hero.position = glam::Vec3::new(10.0, 1.0, 0.0);
        assert!(round.sim.start_express_dash(hero, glam::Vec3::X));
        round.sim.hero.health = 0.0;
        round.sim.step_campaign([]);
        for event in &round.sim.events {
            crate::play_telemetry::match_event(
                event,
                round.sim.time,
                gotel::opentelemetry::Context::current,
            );
        }
        assert!(round.sim.events.iter().any(|event| matches!(
            event,
            crosswinds_sim::SimEvent::ExpressDash(crosswinds_sim::ExpressDashTransition::Cancelled)
        )));
    }

    #[test]
    fn shove_telemetry_covers_completion_and_target_cancellation() {
        let _telemetry = std::env::var_os("CROSSWINDS_TEST_TELEMETRY").map(|_| {
            let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-server");
            crate::logging::init();
            telemetry
        });
        let mut lobby = Lobby::new(60).with_rules(crosswinds_protocol::RoomRules::for_mode(
            crosswinds_protocol::RoomMode::Arena,
        ));
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(MatchId(1), lobby.roster(), None);
        let hero = round.sim.hero.instance;
        round.sim.hero.position = glam::Vec3::new(0.0, 1.0, 0.0);
        round
            .sim
            .add_pushable_wall(
                crosswinds_sim::TerrainBox {
                    center: [0.0, 1.0, 3.0],
                    size: [2.0, 2.0, 0.5],
                },
                0.2,
            )
            .unwrap();
        assert!(round.sim.start_express_dash(hero, glam::Vec3::Z));
        let mut completed = false;
        for _ in 0..60 {
            round.sim.step_campaign([]);
            for event in &round.sim.events {
                crate::play_telemetry::match_event(
                    event,
                    round.sim.time,
                    gotel::opentelemetry::Context::current,
                );
                completed |= matches!(
                    event,
                    crosswinds_sim::SimEvent::TerrainImpulse(
                        crosswinds_sim::TerrainImpulseTransition::Completed,
                        _
                    )
                );
            }
            if completed {
                break;
            }
        }
        assert!(completed);
        round.sim.hero.position = glam::Vec3::new(10.0, 1.0, 0.0);
        round.sim.enemy.position = glam::Vec3::new(10.0, 1.0, 6.0);
        let enemy = round.sim.enemy.instance;
        round
            .sim
            .deploy_folding_screen(enemy, glam::Vec3::new(10.0, 0.0, 3.0))
            .unwrap();
        round.sim.tick(0.4);
        round.sim.enemy.position = glam::Vec3::new(20.0, 1.0, 6.0);
        assert!(round.sim.start_express_dash(hero, glam::Vec3::Z));
        let mut queued = false;
        for _ in 0..30 {
            round.sim.step_campaign([]);
            for event in &round.sim.events {
                crate::play_telemetry::match_event(
                    event,
                    round.sim.time,
                    gotel::opentelemetry::Context::current,
                );
                queued |= matches!(
                    event,
                    crosswinds_sim::SimEvent::TerrainImpulse(
                        crosswinds_sim::TerrainImpulseTransition::Started,
                        _
                    )
                );
            }
            if queued {
                break;
            }
        }
        assert!(queued);
        assert_eq!(
            round.sim.recall_folding_screen(enemy),
            crosswinds_sim::ScreenRecall::Folded
        );
        round.sim.step_campaign([]);
        for event in &round.sim.events {
            crate::play_telemetry::match_event(
                event,
                round.sim.time,
                gotel::opentelemetry::Context::current,
            );
        }
        assert!(round.sim.events.iter().any(|event| matches!(
            event,
            crosswinds_sim::SimEvent::TerrainImpulse(
                crosswinds_sim::TerrainImpulseTransition::Cancelled,
                _
            )
        )));
    }

    #[test]
    fn express_route_cast_uses_server_tick_aim_and_emits_a_ribbon() {
        let mut lobby = Lobby::new(60).with_rules(crosswinds_protocol::RoomRules::for_mode(
            crosswinds_protocol::RoomMode::Arena,
        ));
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(MatchId(1), lobby.roster(), None);
        let hero = round.sim.hero.instance;
        round.sim.hero.position = glam::Vec3::new(0.0, 1.0, 0.0);
        let definition = &mut round.sim.hero.definition.abilities[1];
        definition.id = crosswinds_sim::AbilityId::PipExpressRoute;
        definition.windup = 0.15;
        definition.mana = 45.0;
        let commands = [
            (
                hero,
                crosswinds_sim::MatchCommand::RankUp {
                    ability: crosswinds_sim::AbilityId::PipExpressRoute,
                },
            ),
            (
                hero,
                crosswinds_sim::MatchCommand::Aim {
                    direction: [0.0, 0.0, 1.0],
                },
            ),
            (
                hero,
                crosswinds_sim::MatchCommand::Cast {
                    ability: crosswinds_sim::AbilityId::PipExpressRoute,
                },
            ),
        ];
        assert!(
            round
                .sim
                .step_campaign(commands)
                .iter()
                .all(|(_, _, accepted)| *accepted)
        );
        for _ in 0..5 {
            round.sim.step_campaign([]);
        }
        round.sim.step_campaign([(
            hero,
            crosswinds_sim::MatchCommand::Aim {
                direction: [1.0, 0.0, 0.0],
            },
        )]);
        for _ in 0..20 {
            round.sim.step_campaign([]);
            if round.sim.is_express_dashing(hero) {
                break;
            }
        }
        assert!(round.sim.is_express_dashing(hero));
        assert!(
            Visibility::default()
                .snapshot(&round, PlayerId(0), 1, None)
                .heroes
                .iter()
                .find(|frame| frame.player == PlayerId(0))
                .unwrap()
                .dashing
        );
        for _ in 0..60 {
            round.sim.step_campaign([]);
            if !round.sim.is_express_dashing(hero) {
                break;
            }
        }
        assert!(!round.sim.is_express_dashing(hero));
        assert!(round.sim.hero.position.x > 4.0);
        assert_eq!(round.sim.wind_ribbons().len(), 1);
    }

    #[test]
    fn parcel_projectile_and_impact_keep_their_kind_in_server_frames() {
        let _telemetry = std::env::var_os("CROSSWINDS_TEST_TELEMETRY").map(|_| {
            let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-server");
            crate::logging::init();
            telemetry
        });
        fn record(round: &LiveRound) {
            for event in &round.sim.events {
                crate::play_telemetry::match_event(
                    event,
                    round.sim.time,
                    gotel::opentelemetry::Context::current,
                );
            }
        }
        let mut lobby = Lobby::new(60).with_rules(crosswinds_protocol::RoomRules::for_mode(
            crosswinds_protocol::RoomMode::Arena,
        ));
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(MatchId(1), lobby.roster(), None);
        let hero = round.sim.hero.instance;
        round.sim.hero.position = glam::Vec3::new(0.0, 1.0, 0.0);
        round.sim.enemy.position = glam::Vec3::new(0.0, 1.0, 8.0);
        let definition = &mut round.sim.hero.definition.abilities[2];
        definition.id = crosswinds_sim::AbilityId::PipParcelPost;
        definition.windup = 0.25;
        definition.mana = 55.0;
        let commands = [
            (
                hero,
                crosswinds_sim::MatchCommand::RankUp {
                    ability: crosswinds_sim::AbilityId::PipParcelPost,
                },
            ),
            (
                hero,
                crosswinds_sim::MatchCommand::AimAt {
                    point: [0.0, 1.0, 10.0],
                },
            ),
            (
                hero,
                crosswinds_sim::MatchCommand::Cast {
                    ability: crosswinds_sim::AbilityId::PipParcelPost,
                },
            ),
        ];
        assert!(
            round
                .sim
                .step_campaign(commands)
                .iter()
                .all(|(_, _, accepted)| *accepted)
        );
        record(&round);
        for _ in 0..25 {
            round.sim.step_campaign([]);
            record(&round);
            if round.sim.projectile_frames().next().is_some() {
                break;
            }
        }
        let frame = Visibility::default().snapshot(&round, PlayerId(0), 1, None);
        assert_eq!(
            frame.projectiles[0].kind,
            crosswinds_sim::ProjectileKind::ParcelPost
        );
        let mut impact = false;
        for _ in 0..40 {
            round.sim.step_campaign([]);
            record(&round);
            impact |= round
                .sim
                .events
                .iter()
                .filter_map(|event| super::event(*event))
                .any(|event| {
                    matches!(
                        event,
                        GameplayEvent::Impact {
                            kind: crosswinds_sim::ProjectileKind::ParcelPost,
                            ..
                        }
                    )
                });
            if impact {
                break;
            }
        }
        assert!(impact);
        let rejected = round.sim.step_campaign([(
            hero,
            crosswinds_sim::MatchCommand::Cast {
                ability: crosswinds_sim::AbilityId::PipParcelPost,
            },
        )]);
        assert!(!rejected[0].2);
        record(&round);
        let enemy = round.sim.enemy.instance;
        let definition = &mut round.sim.enemy.definition.abilities[2];
        definition.id = crosswinds_sim::AbilityId::PipParcelPost;
        definition.windup = 0.25;
        assert!(
            round
                .sim
                .step_campaign([
                    (
                        enemy,
                        crosswinds_sim::MatchCommand::RankUp {
                            ability: crosswinds_sim::AbilityId::PipParcelPost,
                        },
                    ),
                    (
                        enemy,
                        crosswinds_sim::MatchCommand::Cast {
                            ability: crosswinds_sim::AbilityId::PipParcelPost,
                        },
                    ),
                ])
                .iter()
                .all(|(_, _, accepted)| *accepted)
        );
        record(&round);
        round.sim.enemy.health = 0.0;
        round.sim.step_campaign([]);
        assert!(round.sim.events.iter().any(|event| matches!(
            event,
            crosswinds_sim::SimEvent::AbilityCanceled(crosswinds_sim::AbilityId::PipParcelPost)
        )));
        record(&round);
    }

    #[test]
    fn parcel_shove_is_simulated_and_replicated_on_server_ticks() {
        let _telemetry = std::env::var_os("CROSSWINDS_TEST_TELEMETRY").map(|_| {
            let telemetry = crate::telemetry_config::Telemetry::start("crosswinds-server");
            crate::logging::init();
            telemetry
        });
        let mut lobby = Lobby::new(60).with_rules(crosswinds_protocol::RoomRules::for_mode(
            crosswinds_protocol::RoomMode::Arena,
        ));
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(MatchId(1), lobby.roster(), None);
        let hero = round.sim.hero.instance;
        round.sim.hero.position = glam::Vec3::new(0.0, 1.0, 0.0);
        let wall = round
            .sim
            .add_pushable_wall(
                crosswinds_sim::TerrainBox {
                    center: [0.0, 1.0, 5.0],
                    size: [2.0, 2.0, 0.5],
                },
                0.2,
            )
            .unwrap();
        let definition = &mut round.sim.hero.definition.abilities[2];
        definition.id = crosswinds_sim::AbilityId::PipParcelPost;
        definition.windup = 0.25;
        let commands = [
            (
                hero,
                crosswinds_sim::MatchCommand::RankUp {
                    ability: crosswinds_sim::AbilityId::PipParcelPost,
                },
            ),
            (
                hero,
                crosswinds_sim::MatchCommand::AimAt {
                    point: [0.0, 1.0, 10.0],
                },
            ),
            (
                hero,
                crosswinds_sim::MatchCommand::Cast {
                    ability: crosswinds_sim::AbilityId::PipParcelPost,
                },
            ),
        ];
        assert!(
            round
                .sim
                .step_campaign(commands)
                .iter()
                .all(|(_, _, accepted)| *accepted)
        );
        let mut completed = false;
        for _ in 0..80 {
            round.sim.step_campaign([]);
            for event in &round.sim.events {
                crate::play_telemetry::match_event(
                    event,
                    round.sim.time,
                    gotel::opentelemetry::Context::current,
                );
                completed |= matches!(
                    event,
                    crosswinds_sim::SimEvent::TerrainImpulse(
                        crosswinds_sim::TerrainImpulseTransition::Completed,
                        crosswinds_sim::TerrainImpulseSource::Ability(
                            crosswinds_sim::AbilityId::PipParcelPost,
                        )
                    )
                );
            }
            if completed {
                break;
            }
        }
        assert!(completed);
        let snapshot = Visibility::default().snapshot(&round, PlayerId(0), 1, None);
        assert!(snapshot.pushable_walls[wall][2] > 5.5);
    }

    #[test]
    fn delivery_zone_telemetry_accepts_all_lifecycle_states() {
        use crosswinds_sim::{DeliveryZoneTransition, SimEvent};
        for state in [
            DeliveryZoneTransition::Created,
            DeliveryZoneTransition::Replaced,
            DeliveryZoneTransition::Expired,
            DeliveryZoneTransition::Destroyed,
        ] {
            crate::play_telemetry::match_event(
                &SimEvent::DeliveryZone(state),
                0.0,
                gotel::opentelemetry::Context::current,
            );
        }
    }

    #[test]
    fn impact_visibility_tracks_exact_target_across_history_replay() {
        use crate::lobby::{Lobby, SEAT_COUNT};
        use crate::match_host::LiveRound;
        use crosswinds_protocol::{HeroPick, MatchId, PlayerId};

        let mut lobby = Lobby::new(60);
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(MatchId(77), lobby.roster(), None);
        let bush = crosswinds_sim::concealment_bushes(round.sim.terrain())
            .next()
            .expect("campaign bush");
        round.sim.enemy.position = bush.center + glam::Vec3::Y;
        round.sim.hero.position = round.sim.enemy.position + glam::Vec3::X * (bush.radius + 3.0);
        let dir = (round.sim.enemy.position - round.sim.hero.position)
            .with_y(0.0)
            .normalize();
        let mut inputs = [None; SEAT_COUNT];
        inputs[0] = Some(crosswinds_protocol::InputFrame {
            match_id: MatchId(77),
            tick: 1,
            sequence: 1,
            movement: [0.0; 2],
            facing: [dir.x, dir.z],
            aim: crosswinds_protocol::Aim::Direction(dir.to_array()),
            attack_held: true,
            action: None,
        });
        let mut hit_tick = None;
        for tick in 1..=25 {
            round.step(
                tick,
                if tick == 1 {
                    inputs
                } else {
                    [None; SEAT_COUNT]
                },
            );
            if round.events.iter().any(|recorded| {
                matches!(
                    recorded.event.effect,
                    GameplayEvent::Impact { hit: true, .. }
                )
            }) {
                hit_tick = Some(tick);
                break;
            }
        }
        let tick = hit_tick.expect("shot hits concealed enemy");
        let snap1 = Visibility::default().snapshot(&round, PlayerId(0), tick, None);
        assert!(
            !snap1
                .events
                .iter()
                .any(|e| matches!(e.effect, GameplayEvent::Impact { hit: true, .. })),
            "concealed impact must be hidden on hit tick"
        );
        round.sim.enemy.position += glam::Vec3::X * 20.0;
        let snap2 = Visibility::default().snapshot(&round, PlayerId(0), tick + 1, None);
        assert!(
            !snap2
                .events
                .iter()
                .any(|e| matches!(e.effect, GameplayEvent::Impact { hit: true, .. })),
            "retained concealed impact must not flip visible after target moves"
        );
        assert!(
            !snap2.events.iter().any(|e| matches!(
                e.effect,
                GameplayEvent::ImpactMark { .. } | GameplayEvent::ImpactFeedback { .. }
            )),
            "retained concealed impact marks/feedback must not flip visible after target moves"
        );
    }

    #[test]
    fn concealed_hero_frame_scrubs_all_live_state_to_neutral_defaults() {
        use crate::lobby::{Lobby, SEAT_COUNT};
        use crate::match_host::LiveRound;
        use crosswinds_protocol::{HeroPick, MatchId, PlayerId};

        let mut lobby = Lobby::new(60);
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Pip));
        }
        let mut round = LiveRound::new(MatchId(78), lobby.roster(), None);
        let bush = crosswinds_sim::concealment_bushes(round.sim.terrain())
            .next()
            .expect("campaign bush");
        round.sim.enemy.position = bush.center + glam::Vec3::Y;
        round.sim.enemy.facing = glam::Vec3::X;
        round.sim.enemy.attack_cooldown = 0.42;
        round.sim.enemy.attack_serial = 7;
        round.sim.hero.position = round.sim.enemy.position + glam::Vec3::X * (bush.radius + 4.0);
        let mut inputs = [None; SEAT_COUNT];
        inputs[5] = Some(crosswinds_protocol::InputFrame {
            match_id: MatchId(78),
            tick: 1,
            sequence: 1,
            movement: [0.0; 2],
            facing: [1.0, 0.0],
            aim: crosswinds_protocol::Aim::Direction([1.0, 0.0, 0.0]),
            attack_held: false,
            action: Some(crosswinds_protocol::Action::RankUp(
                crosswinds_protocol::AbilitySlot::First,
            )),
        });
        round.step(1, inputs);
        round.sim.enemy.position = bush.center + glam::Vec3::Y;
        round.sim.enemy.facing = glam::Vec3::X;
        round.sim.enemy.attack_cooldown = 0.42;
        round.sim.enemy.attack_serial = 7;

        let snap = Visibility::default().snapshot(&round, PlayerId(0), 1, None);
        let frame = snap
            .heroes
            .iter()
            .find(|h| h.player == PlayerId(5))
            .expect("concealed enemy remains in scoreboard roster");
        assert!(frame.hidden_in_bush);
        assert_eq!(frame.position, [0.0; 3]);
        assert_eq!(frame.facing, [0.0, 0.0, -1.0]);
        assert!(!frame.priority_parcel_ready);
        assert!(frame.vitals.is_none());
        assert_eq!(frame.attack_cooldown, 0.0);
        assert_eq!(frame.attack_pose, 0.0);
        assert_eq!(frame.attack_serial, 0);
        assert!(!frame.slowed);
        assert_eq!(frame.speed_multiplier, 1.0);
        assert!(!frame.dashing);
        assert_eq!(frame.abilities, [AbilityFrame::default(); 4]);
        assert!(frame.cast.is_none());
    }

    #[test]
    fn tempest_moorings_and_passive_events_replicate_and_respect_bush_concealment() {
        use crate::lobby::{Lobby, SEAT_COUNT};
        use crate::match_host::LiveRound;
        use crosswinds_protocol::{HeroPick, MatchId, PlayerId};

        let mut lobby = Lobby::new(60);
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(
                player,
                if i == 5 {
                    HeroPick::Kestral
                } else {
                    HeroPick::Brann
                }
            ));
        }
        let mut round = LiveRound::new(MatchId(79), lobby.roster(), None);
        let bush = crosswinds_sim::concealment_bushes(round.sim.terrain())
            .next()
            .expect("campaign bush");

        // Conceal Gale Kestral (seat 5) inside a bush and plant a Tempest Mooring there.
        round.sim.enemy.position = bush.center + glam::Vec3::Y;
        round.sim.hero.position = bush.center + glam::Vec3::X * (bush.radius + 6.0);
        assert!(
            round
                .sim
                .set_replica_tempest_moorings(&[crosswinds_sim::TempestMooringFrame {
                    owner: 5,
                    team: Team::Gale,
                    center: bush.center.to_array(),
                    radius: crosswinds_sim::MOORING_RADIUS,
                    health: 220.0,
                    max_health: 220.0,
                    remaining: 7.5,
                }])
        );

        // Owner's team (Gale, seat 5) sees the mooring; Tide (seat 0) outside the bush does not.
        let own_snap = Visibility::default().snapshot(&round, PlayerId(5), 1, None);
        assert_eq!(own_snap.tempest_moorings.len(), 1);
        let hidden_snap = Visibility::default().snapshot(&round, PlayerId(0), 1, None);
        assert!(hidden_snap.tempest_moorings.is_empty());

        // Move Tide hero into the bush to scout the mooring.
        round.sim.hero.position = bush.center + glam::Vec3::Y;
        let seen_snap = Visibility::default().snapshot(&round, PlayerId(0), 1, None);
        assert_eq!(seen_snap.tempest_moorings.len(), 1);

        // Damage and destroy the mooring, verifying both teams see health drop then disappear.
        assert!(
            round
                .sim
                .set_replica_tempest_moorings(&[crosswinds_sim::TempestMooringFrame {
                    owner: 5,
                    team: Team::Gale,
                    center: bush.center.to_array(),
                    radius: crosswinds_sim::MOORING_RADIUS,
                    health: 110.0,
                    max_health: 220.0,
                    remaining: 6.0,
                }])
        );
        for viewer in [PlayerId(0), PlayerId(5)] {
            let damaged = Visibility::default().snapshot(&round, viewer, 2, None);
            assert_eq!(damaged.tempest_moorings.len(), 1);
            assert_eq!(damaged.tempest_moorings[0].health, 110.0);
        }
        assert!(round.sim.set_replica_tempest_moorings(&[]));
        for viewer in [PlayerId(0), PlayerId(5)] {
            let gone = Visibility::default().snapshot(&round, viewer, 3, None);
            assert!(gone.tempest_moorings.is_empty());
        }

        // Verify PassiveTriggered event conversion and bush concealment filtering through Visibility::snapshot.
        let passive_event = event(SimEvent::PassiveTriggered {
            owner: crosswinds_sim::HeroInstanceId(5),
            kind: crosswinds_sim::PassiveTriggerKind::BrannAnchorSlam,
            position: bush.center + glam::Vec3::Y,
        })
        .expect("PassiveTriggered maps to GameplayEvent");
        assert!(matches!(
            passive_event,
            GameplayEvent::PassiveTriggered {
                player: PlayerId(5),
                kind: crosswinds_sim::PassiveTriggerKind::BrannAnchorSlam,
                ..
            }
        ));
        round
            .events
            .push_back(crate::match_host::RecordedEvent::visible(MatchEvent {
                tick: 4,
                ordinal: 0,
                effect: passive_event,
            }));

        // Enemy outside the bush must not receive the concealed hero's PassiveTriggered event.
        round.sim.hero.position = bush.center + glam::Vec3::X * (bush.radius + 6.0);
        let concealed_snap = Visibility::default().snapshot(&round, PlayerId(0), 4, None);
        assert!(
            !concealed_snap
                .events
                .iter()
                .any(|ev| matches!(ev.effect, GameplayEvent::PassiveTriggered { .. }))
        );

        // Owner's team and an enemy inside the bush both receive it.
        let allied_snap = Visibility::default().snapshot(&round, PlayerId(5), 4, None);
        assert_eq!(
            allied_snap
                .events
                .iter()
                .filter(|ev| matches!(ev.effect, GameplayEvent::PassiveTriggered { .. }))
                .count(),
            1
        );
        round.sim.hero.position = bush.center + glam::Vec3::Y;
        let scouted_snap = Visibility::default().snapshot(&round, PlayerId(0), 4, None);
        assert_eq!(
            scouted_snap
                .events
                .iter()
                .filter(|ev| matches!(ev.effect, GameplayEvent::PassiveTriggered { .. }))
                .count(),
            1
        );
    }

    #[test]
    fn passive_event_visibility_is_captured_at_event_tick_including_position() {
        use crate::lobby::{Lobby, SEAT_COUNT};
        use crate::match_host::LiveRound;
        use crosswinds_protocol::{HeroPick, MatchId, PlayerId};

        let mut lobby = Lobby::new(60);
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(
                player,
                if i == 5 {
                    HeroPick::Sable
                } else {
                    HeroPick::Brann
                }
            ));
        }
        let mut round = LiveRound::new(MatchId(80), lobby.roster(), None);
        let bush = crosswinds_sim::concealment_bushes(round.sim.terrain())
            .next()
            .expect("campaign bush");

        // Conceal Gale Sable (seat 5) inside a bush; Tide (seat 0) is outside.
        round.sim.enemy.position = bush.center + glam::Vec3::Y;
        round.sim.hero.position = bush.center + glam::Vec3::X * (bush.radius + 6.0);

        // Rank up and cast Sable's Sidestep inside the bush, triggering SableTwinRigArmed on tick 1.
        let mut rank_inputs = [None; SEAT_COUNT];
        rank_inputs[5] = Some(crosswinds_protocol::InputFrame {
            match_id: MatchId(80),
            tick: 1,
            sequence: 1,
            movement: [0.0; 2],
            facing: [1.0, 0.0],
            aim: crosswinds_protocol::Aim::Direction([1.0, 0.0, 0.0]),
            attack_held: false,
            action: Some(crosswinds_protocol::Action::RankUp(
                crosswinds_protocol::AbilitySlot::Second,
            )),
        });
        round.step(1, rank_inputs);
        round.sim.enemy.position = bush.center + glam::Vec3::Y;
        let mut cast_inputs = [None; SEAT_COUNT];
        cast_inputs[5] = Some(crosswinds_protocol::InputFrame {
            match_id: MatchId(80),
            tick: 2,
            sequence: 2,
            movement: [0.0; 2],
            facing: [1.0, 0.0],
            aim: crosswinds_protocol::Aim::Direction([1.0, 0.0, 0.0]),
            attack_held: false,
            action: Some(crosswinds_protocol::Action::Cast(
                crosswinds_protocol::AbilitySlot::Second,
            )),
        });
        round.step(2, cast_inputs);
        for tick in 3..=20 {
            round.sim.enemy.position = bush.center + glam::Vec3::Y;
            round.step(tick, [None; SEAT_COUNT]);
            if round
                .events
                .iter()
                .any(|rec| matches!(rec.event.effect, GameplayEvent::PassiveTriggered { .. }))
            {
                break;
            }
        }
        assert!(
            round
                .events
                .iter()
                .any(|rec| matches!(rec.event.effect, GameplayEvent::PassiveTriggered { .. })),
            "expected SableTwinRigArmed passive event to be recorded"
        );

        // Now move Gale Sable OUT of the bush into plain sight of Tide.
        round.sim.enemy.position = round.sim.hero.position + glam::Vec3::Z * 3.0;
        let after_reveal = Visibility::default().snapshot(&round, PlayerId(0), 21, None);
        assert!(
            !after_reveal
                .events
                .iter()
                .any(|ev| matches!(ev.effect, GameplayEvent::PassiveTriggered { .. })),
            "retained passive event from a concealed tick must not flip visible after caster leaves bush"
        );

        // Also verify an event whose caster is visible outside a bush but whose position is inside
        // an unscouted bush is hidden from the viewer.
        round.events.clear();
        round
            .events
            .push_back(crate::match_host::RecordedEvent::visible(MatchEvent {
                tick: 22,
                ordinal: 0,
                effect: GameplayEvent::PassiveTriggered {
                    player: PlayerId(5),
                    kind: crosswinds_sim::PassiveTriggerKind::IoneArcFlash,
                    position: (bush.center + glam::Vec3::Y).to_array(),
                },
            }));
        let pos_hidden = Visibility::default().snapshot(&round, PlayerId(0), 22, None);
        assert!(
            !pos_hidden
                .events
                .iter()
                .any(|ev| matches!(ev.effect, GameplayEvent::PassiveTriggered { .. })),
            "passive event at an unscouted bush position must stay hidden even when caster is visible"
        );
    }
}
