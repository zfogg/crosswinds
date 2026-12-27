use crosswinds_protocol::{
    AbilitySlot, Action, Aim, AnchorFrame, HeroPick, InputFrame, PlayerId, ServerTick, Snapshot,
    TEAM_SIZE, Team,
};
use crosswinds_sim::{Terrain, TowerLine};
use glam::{Vec2, Vec3};

pub const SEAT_COUNT: usize = TEAM_SIZE * 2;

pub fn hero_for_seat(seat: u8) -> HeroPick {
    match seat % 5 {
        0 => HeroPick::Brann,
        1 => HeroPick::Kestral,
        2 => HeroPick::Ione,
        3 => HeroPick::Pip,
        _ => HeroPick::Sable,
    }
}

fn is_melee(pick: HeroPick) -> bool {
    matches!(pick, HeroPick::Brann | HeroPick::Kestral)
}

fn team_for_seat(seat: usize) -> Team {
    if seat < TEAM_SIZE {
        Team::Tide
    } else {
        Team::Gale
    }
}

pub struct LiveMatchDriver {
    navigators: [crosswinds_sim::Navigator; SEAT_COUNT],
    push_team: Team,
    skirmish_secs: f32,
    anchor: Vec3,
    enemy_core: Vec3,
    enemy_core_approach: Vec3,
    enemy_defense: Vec<(u32, Vec3)>,
    defender_fallback: Vec3,
    took_anchor: bool,
}

impl LiveMatchDriver {
    pub fn new(push_team: Team, skirmish_secs: f32) -> Self {
        let terrain = Terrain::gale_reach();
        let anchor = Vec3::from_array(terrain.anchor().position) + Vec3::Y;

        let enemy_sim_team = match push_team {
            Team::Tide => crosswinds_sim::Team::Gale,
            Team::Gale => crosswinds_sim::Team::Tide,
        };
        let enemy_core =
            terrain.core_position(enemy_sim_team) + Vec3::Y * crosswinds_sim::CORE_RADIUS;
        let core_entry = terrain
            .lane_route(terrain.lanes.len() / 2, enemy_sim_team)
            .nth(1)
            .expect("the middle lane enters the enemy court");
        let enemy_core_approach =
            enemy_core + (core_entry - enemy_core).with_y(0.0).normalize() * 4.0;
        let enemy_defense: Vec<_> = terrain
            .towers
            .iter()
            .enumerate()
            .filter(|(_, site)| {
                site.team == enemy_sim_team
                    && (site.lane.as_deref() == Some("stormway")
                        || site.line == TowerLine::CoreGuard)
            })
            .map(|(id, site)| {
                (
                    id as u32,
                    Vec3::from_array(site.position) + Vec3::Y * crosswinds_sim::TOWER_RADIUS,
                )
            })
            .collect();

        // After the opening skirmish, defenders pull toward a side lane near their spawn so
        // the pushing team reliably breaks the middle lane and core without stalling forever.
        let defender_fallback = terrain
            .lane_route(0, enemy_sim_team)
            .nth(2)
            .unwrap_or_else(|| terrain.hero_spawn(enemy_sim_team));

        Self {
            navigators: std::array::from_fn(|_| crosswinds_sim::Navigator::default()),
            push_team,
            skirmish_secs,
            anchor,
            enemy_core,
            enemy_core_approach,
            enemy_defense,
            defender_fallback,
            took_anchor: false,
        }
    }

    pub fn input(
        &mut self,
        seat: usize,
        frame: &Snapshot,
        sequence: u32,
        tick: ServerTick,
    ) -> InputFrame {
        if frame.arena.is_some() {
            return self.arena_input(seat, frame, sequence, tick);
        }
        self.campaign_input(seat, frame, sequence, tick)
    }

    fn campaign_input(
        &mut self,
        seat: usize,
        frame: &Snapshot,
        sequence: u32,
        tick: ServerTick,
    ) -> InputFrame {
        let terrain = Terrain::gale_reach();
        let Some(hero) = frame
            .heroes
            .iter()
            .find(|hero| hero.player == PlayerId(seat as u8))
        else {
            return idle_input(frame.match_id, sequence, tick);
        };
        let position = Vec3::from_array(hero.position);
        let melee = is_melee(hero.pick);
        let attack_range = if melee { 4.2f32 } else { 17.0f32 };
        let structure_range = if melee { 5.8f32 } else { 17.0f32 };
        let stop_distance = if melee { 2.4f32 } else { 15.0f32 };
        let bridge_open = matches!(frame.anchor, AnchorFrame::Open { .. });
        self.took_anchor |= bridge_open;

        let visible = |target: Vec3, range: f32| {
            position.distance_squared(target) < range.powi(2)
                && terrain
                    .sphere_cast_in_match(position.to_array(), target.to_array(), 0.12, bridge_open)
                    .is_none()
        };

        let my_team = team_for_seat(seat);
        let enemy_team = match my_team {
            Team::Tide => Team::Gale,
            Team::Gale => Team::Tide,
        };
        let is_pusher = my_team == self.push_team;
        let in_skirmish = frame.time < self.skirmish_secs;

        let role_offset = match seat % TEAM_SIZE {
            0 => Vec3::new(-3.0, 0.0, -3.0),
            1 => Vec3::new(3.0, 0.0, -2.5),
            2 => Vec3::ZERO,
            3 => Vec3::new(-2.5, 0.0, 3.0),
            _ => Vec3::new(3.0, 0.0, 2.5),
        };

        let mut destination = self.anchor + role_offset;
        let mut target: Option<Vec3> = None;
        let mut flanking = false;

        if in_skirmish {
            // Contested 5v5 skirmish around the Storm Anchor and central Stormway court.
            if let Some(enemy_hero) = nearest_visible_enemy_hero(frame, enemy_team, position, 26.0)
            {
                destination = enemy_hero;
                if visible(enemy_hero, attack_range) {
                    target = Some(enemy_hero);
                }
            } else if let Some(enemy_minion) =
                nearest_visible_minion(frame, enemy_team, position, |p| visible(p, attack_range))
            {
                target = Some(enemy_minion);
            }
        } else if is_pusher {
            if !self.took_anchor {
                destination = self.anchor;
                target = nearest_visible_enemy_hero(frame, enemy_team, position, attack_range)
                    .filter(|p| visible(*p, attack_range))
                    .or_else(|| {
                        nearest_visible_minion(frame, enemy_team, position, |p| {
                            visible(p, attack_range)
                        })
                    });
            } else {
                let remaining = |id| {
                    frame
                        .towers
                        .iter()
                        .any(|tower| tower.id == id && tower.health > 0.0)
                };
                let tower = self
                    .enemy_defense
                    .iter()
                    .filter(|(id, _)| remaining(*id))
                    .map(|(_, pos)| *pos)
                    .min_by(|a, b| {
                        a.distance_squared(position)
                            .total_cmp(&b.distance_squared(position))
                    });
                destination = tower.unwrap_or(self.enemy_core_approach).with_y(position.y);
                let attack = tower.unwrap_or(self.enemy_core);
                if tower.is_some() {
                    let ray = attack - position;
                    let denom = ray.length_squared();
                    if denom > 1e-4 {
                        let along = ((self.enemy_core - position).dot(ray) / denom).clamp(0.0, 1.0);
                        flanking = (position + ray * along).distance_squared(self.enemy_core)
                            < 1.6f32.powi(2);
                        if flanking {
                            let x_sign = -self.enemy_core.x.signum();
                            let z_sign = (attack.z - self.enemy_core.z).signum();
                            destination = (self.enemy_core
                                + Vec3::new(x_sign * 10.0, 0.0, z_sign * 12.0))
                            .with_y(position.y);
                        }
                    }
                }
                let objective_range = if tower.is_some() {
                    structure_range
                } else {
                    structure_range + 1.0
                };
                target = (!flanking && visible(attack, objective_range))
                    .then_some(attack)
                    .or_else(|| {
                        nearest_visible_enemy_hero(frame, enemy_team, position, attack_range)
                            .filter(|p| visible(*p, attack_range))
                    })
                    .or_else(|| {
                        nearest_visible_minion(frame, enemy_team, position, |p| {
                            visible(p, attack_range)
                        })
                    });
            }
        } else {
            // Defending team skirmishes in mid briefly, then shifts to side-lane farming so
            // matches produce combat telemetry while always completing cleanly.
            if frame.time < self.skirmish_secs + 15.0 {
                destination = self.anchor + role_offset * 1.4;
                target = nearest_visible_enemy_hero(frame, enemy_team, position, attack_range)
                    .filter(|p| visible(*p, attack_range))
                    .or_else(|| {
                        nearest_visible_minion(frame, enemy_team, position, |p| {
                            visible(p, attack_range)
                        })
                    });
            } else {
                destination = self.defender_fallback + role_offset;
                target = nearest_visible_minion(frame, enemy_team, position, |p| {
                    visible(p, attack_range)
                });
            }
        }

        let need_move = hero.alive
            && position.distance_squared(destination) > 1.2f32.powi(2)
            && (flanking
                || target.is_none()
                || destination.distance_squared(position) > stop_distance.powi(2));

        let steer = if need_move {
            self.navigators[seat]
                .walking_heading(
                    terrain,
                    position,
                    Vec2::new(destination.x, destination.z),
                    bridge_open,
                )
                .with_y(0.0)
                .normalize_or_zero()
        } else {
            Vec3::ZERO
        };

        let facing = target
            .and_then(|t| (t - position).with_y(0.0).try_normalize())
            .or_else(|| steer.try_normalize())
            .unwrap_or_else(|| Vec3::from_array(hero.facing));

        let aim = target.map_or(Aim::Direction(facing.to_array()), |point| {
            Aim::GroundPoint(point.to_array())
        });

        let action = choose_action(hero, target.is_some(), sequence);

        InputFrame {
            match_id: frame.match_id,
            sequence,
            tick,
            movement: [steer.x, steer.z],
            facing: [facing.x, facing.z],
            aim,
            attack_held: target.is_some(),
            action,
        }
    }

    fn arena_input(
        &mut self,
        seat: usize,
        frame: &Snapshot,
        sequence: u32,
        tick: ServerTick,
    ) -> InputFrame {
        let Some(hero) = frame
            .heroes
            .iter()
            .find(|hero| hero.player == PlayerId(seat as u8))
        else {
            return idle_input(frame.match_id, sequence, tick);
        };
        let position = Vec3::from_array(hero.position);
        let enemy_team = match team_for_seat(seat) {
            Team::Tide => Team::Gale,
            Team::Gale => Team::Tide,
        };
        let melee = is_melee(hero.pick);
        let range = if melee { 4.2f32 } else { 17.0f32 };
        let target = nearest_visible_enemy_hero(frame, enemy_team, position, 30.0);
        let destination = target.unwrap_or(Vec3::new(0.0, position.y, 0.0));
        let in_range = target.filter(|p| p.distance_squared(position) <= range.powi(2));
        let steer = if hero.alive
            && in_range.is_none()
            && destination.distance_squared(position) > 2.0f32.powi(2)
        {
            (destination - position).with_y(0.0).normalize_or_zero()
        } else {
            Vec3::ZERO
        };
        let facing = in_range
            .and_then(|p| (p - position).with_y(0.0).try_normalize())
            .or_else(|| steer.try_normalize())
            .unwrap_or_else(|| Vec3::from_array(hero.facing));
        let aim = in_range.map_or(Aim::Direction(facing.to_array()), |p| {
            Aim::GroundPoint(p.to_array())
        });

        InputFrame {
            match_id: frame.match_id,
            sequence,
            tick,
            movement: [steer.x, steer.z],
            facing: [facing.x, facing.z],
            aim,
            attack_held: in_range.is_some(),
            action: choose_action(hero, in_range.is_some(), sequence),
        }
    }
}

fn nearest_visible_enemy_hero(
    frame: &Snapshot,
    enemy_team: Team,
    position: Vec3,
    max_dist: f32,
) -> Option<Vec3> {
    let max_sq = max_dist.powi(2);
    frame
        .heroes
        .iter()
        .filter(|h| h.team == enemy_team && h.alive && !h.hidden_in_bush)
        .map(|h| Vec3::from_array(h.position) + Vec3::Y)
        .filter(|p| p.distance_squared(position) <= max_sq)
        .min_by(|a, b| {
            a.distance_squared(position)
                .total_cmp(&b.distance_squared(position))
        })
}

fn nearest_visible_minion(
    frame: &Snapshot,
    enemy_team: Team,
    position: Vec3,
    visible: impl Fn(Vec3) -> bool,
) -> Option<Vec3> {
    frame
        .minions
        .iter()
        .filter(|unit| unit.team == enemy_team)
        .map(|unit| Vec3::from_array(unit.position) + Vec3::Y * crosswinds_sim::MINION_MODEL_LIFT)
        .filter(|point| visible(*point))
        .min_by(|a, b| {
            a.distance_squared(position)
                .total_cmp(&b.distance_squared(position))
        })
}

fn choose_action(
    hero: &crosswinds_protocol::HeroFrame,
    has_target: bool,
    sequence: u32,
) -> Option<Action> {
    if hero.skill_points > 0 {
        let slot = if hero.level >= 6 && hero.abilities[3].rank == 0 {
            AbilitySlot::Ultimate
        } else {
            match (hero.level as usize) % 3 {
                0 => AbilitySlot::First,
                1 => AbilitySlot::Second,
                _ => AbilitySlot::Third,
            }
        };
        return Some(Action::RankUp(slot));
    }
    if !has_target || !sequence.is_multiple_of(5) {
        return None;
    }
    for (index, slot) in [
        (3, AbilitySlot::Ultimate),
        (0, AbilitySlot::First),
        (1, AbilitySlot::Second),
        (2, AbilitySlot::Third),
    ] {
        if hero.abilities[index].rank > 0 && hero.abilities[index].cooldown <= 0.0 {
            return Some(Action::Cast(slot));
        }
    }
    None
}

fn idle_input(
    match_id: crosswinds_protocol::MatchId,
    sequence: u32,
    tick: ServerTick,
) -> InputFrame {
    InputFrame {
        match_id,
        sequence,
        tick,
        movement: [0.0, 0.0],
        facing: [1.0, 0.0],
        aim: Aim::Direction([1.0, 0.0, 0.0]),
        attack_held: false,
        action: None,
    }
}
