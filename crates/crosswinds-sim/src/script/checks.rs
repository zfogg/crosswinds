use std::collections::BTreeMap;

use crate::{
    CombatBody, Combatant, HeroState, MatchState, MinionKind, SimEvent, Team, TeamRole, TowerLine,
};
#[cfg(test)]
use glam::Vec3;
use glam::{Vec2, Vec3Swizzles};

use super::parse_point;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Player,
    Tower,
    Minion,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Selection {
    SelfPlayer,
    Role(TeamRole),
    Id(u32),
    Near(Option<Vec2>, usize),
    LaneTower(&'static str, TowerLine),
    Guard(bool),
    LastKilled,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    Either,
    Ally,
    Enemy,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    kind: Kind,
    side: Side,
    selector: Selection,
    predicate: Predicate,
}

#[derive(Clone, Debug, PartialEq)]
enum Predicate {
    Alive(bool),
    MinionKind(MinionKind),
    Position {
        point: Vec2,
        within: f32,
    },
    Value {
        mana: bool,
        groups: Vec<Vec<(Comparison, f32)>>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Comparison {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Comparison {
    fn parse(text: &str) -> Result<(Self, f32), String> {
        let text = text.trim();
        for (prefix, operator) in [
            ("<=", Self::Le),
            (">=", Self::Ge),
            ("==", Self::Eq),
            ("!=", Self::Ne),
            ("<", Self::Lt),
            (">", Self::Gt),
        ] {
            if let Some(number) = text.strip_prefix(prefix) {
                return number
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|number| number.is_finite())
                    .map(|number| (operator, number))
                    .ok_or_else(|| "comparison needs a finite number".into());
            }
        }
        Err("comparison needs <=, ==, <, >, >= or !=".into())
    }

    fn matches(self, actual: f32, expected: f32) -> bool {
        match self {
            Self::Eq => actual == expected,
            Self::Ne => actual != expected,
            Self::Lt => actual < expected,
            Self::Le => actual <= expected,
            Self::Gt => actual > expected,
            Self::Ge => actual >= expected,
        }
    }
}

impl Condition {
    pub fn parse(text: &str) -> Result<Self, String> {
        let (target, rule) = text
            .split_once(':')
            .ok_or("expected a target and condition, such as player=self: dead")?;
        let (kind, selector) = target.split_once('=').ok_or("expected a target selector")?;
        let kind = match normalized(kind).as_str() {
            "player" => Kind::Player,
            "tower" => Kind::Tower,
            "minion" => Kind::Minion,
            _ => return Err("expected player, tower or minion".into()),
        };
        let selector = normalized(selector);
        let (side, selector) = match selector.split_once('/') {
            Some(("ally" | "friendly", selector)) => (Side::Ally, selector),
            Some(("enemy" | "opponent", selector)) => (Side::Enemy, selector),
            Some(("any", selector)) => (Side::Either, selector),
            Some(_) => return Err("expected ally/, enemy/ or any/ before the selector".into()),
            None if selector == "enemy" || selector == "ally" => (
                if selector == "enemy" {
                    Side::Enemy
                } else {
                    Side::Ally
                },
                "nearest",
            ),
            None if kind == Kind::Player
                && (selector.starts_with("x=")
                    || selector.starts_with("y=")
                    || selector == "nearest") =>
            {
                (Side::Either, selector.as_str())
            }
            None if kind == Kind::Player => (Side::Ally, selector.as_str()),
            None => (Side::Enemy, selector.as_str()),
        };
        let selector = parse_selection(kind, selector)?;
        let predicate = parse_predicate(rule)?;
        if kind != Kind::Player && matches!(predicate, Predicate::Value { mana: true, .. }) {
            return Err("only players currently have mana".into());
        }
        if kind != Kind::Minion && matches!(predicate, Predicate::MinionKind(_)) {
            return Err("only minions have a warrior, mage or archer kind".into());
        }
        Ok(Self {
            kind,
            side,
            selector,
            predicate,
        })
    }

    pub fn parse_wait(text: &str) -> Result<(Self, f32), String> {
        let (text, timeout) = if let Some((text, tail)) =
            text.trim().rsplit_once(char::is_whitespace)
            && let Some(value) = tail.strip_prefix("timeout=")
        {
            let timeout = value
                .parse::<f32>()
                .ok()
                .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
                .ok_or("timeout must be a positive finite number of seconds")?;
            (text, timeout)
        } else {
            (text, 30.0)
        };
        let mut shorthand = String::new();
        let text = if !text.contains(':') {
            let (target, state) = text
                .trim()
                .rsplit_once(char::is_whitespace)
                .ok_or("expected player death, or a target followed by a condition")?;
            if target.eq_ignore_ascii_case("player") {
                shorthand.push_str("player=self");
            } else {
                shorthand.push_str(target);
            }
            shorthand.push_str(": ");
            shorthand.push_str(state);
            &shorthand
        } else {
            text
        };
        Ok((Self::parse(text)?, timeout))
    }

    pub fn needs_squad(&self) -> bool {
        self.kind == Kind::Player
            && matches!(self.selector, Selection::Role(role) if role != TeamRole::Top)
    }

    fn accepts_side(&self, team: Team, source: Team) -> bool {
        match self.side {
            Side::Either => true,
            Side::Ally => source == team,
            Side::Enemy => source != team,
        }
    }

    pub fn observe(
        &self,
        game: &MatchState,
        actor: &HeroState,
        state: &CheckState,
        locked: Option<Identity>,
    ) -> Option<Observed> {
        let source = actor.position.xz();
        let mut bodies = Vec::new();
        match self.kind {
            Kind::Player => bodies.extend(game.heroes().map(Observed::from_body)),
            Kind::Tower => bodies.extend(game.towers().iter().map(Observed::from_body)),
            Kind::Minion => {
                bodies.extend(game.minions().iter().map(|minion| Observed {
                    minion_kind: Some(minion.kind),
                    ..Observed::from_body(minion)
                }));
                if locked.is_some()
                    || matches!(self.selector, Selection::Id(_) | Selection::LastKilled)
                {
                    bodies.extend(state.dead_minions.values().copied());
                }
            }
        }
        if let Some(locked) = locked {
            return bodies.into_iter().find(|body| body.identity() == locked);
        }
        bodies.retain(|body| self.accepts_side(body.team, actor.team));
        match self.selector {
            Selection::SelfPlayer => bodies
                .into_iter()
                .find(|body| body.id == u32::from(actor.instance.0)),
            Selection::Role(role) => bodies
                .into_iter()
                .find(|body| body.id == u32::from(role.hero(body.team).0)),
            Selection::Id(id) => bodies.into_iter().find(|body| body.id == id),
            Selection::Near(point, rank) => {
                let point = point.unwrap_or(source);
                bodies.sort_by(|a, b| {
                    a.point
                        .distance_squared(point)
                        .total_cmp(&b.point.distance_squared(point))
                        .then_with(|| a.id.cmp(&b.id))
                });
                bodies.get(rank - 1).copied()
            }
            Selection::LaneTower(lane, line) => bodies.into_iter().find(|body| {
                game.terrain()
                    .towers
                    .get(body.id as usize)
                    .is_some_and(|site| site.lane.as_deref() == Some(lane) && site.line == line)
            }),
            Selection::Guard(left) => {
                let mut guards: Vec<_> = bodies
                    .into_iter()
                    .filter(|body| {
                        game.terrain()
                            .towers
                            .get(body.id as usize)
                            .is_some_and(|site| site.line == TowerLine::CoreGuard)
                    })
                    .collect();
                guards.sort_by(|a, b| {
                    let lane_side = |body: &Observed| {
                        body.point.y * if body.team == Team::Tide { 1.0 } else { -1.0 }
                    };
                    lane_side(a).total_cmp(&lane_side(b))
                });
                if left {
                    guards.first().copied()
                } else {
                    guards.last().copied()
                }
            }
            Selection::LastKilled => state
                .last_killed
                .get(&actor.instance.0)
                .and_then(|id| bodies.into_iter().find(|body| body.id == *id)),
        }
    }

    pub fn matches(&self, body: Observed) -> bool {
        match &self.predicate {
            Predicate::Alive(expected) => body.alive == *expected,
            Predicate::MinionKind(expected) => body.minion_kind == Some(*expected),
            Predicate::Position { point, within } => body.point.distance(*point) <= *within,
            Predicate::Value { mana, groups } => {
                let actual = if *mana { body.mana } else { Some(body.health) };
                actual.is_some_and(|actual| {
                    groups.iter().any(|group| {
                        group
                            .iter()
                            .all(|&(comparison, expected)| comparison.matches(actual, expected))
                    })
                })
            }
        }
    }

    pub fn actual(&self, body: Option<Observed>) -> String {
        let Some(body) = body else {
            return "target not found".into();
        };
        let value = match self.predicate {
            Predicate::Alive(_) => {
                if body.alive {
                    "alive".into()
                } else {
                    "dead".into()
                }
            }
            Predicate::MinionKind(_) => format!("kind={:?}", body.minion_kind),
            Predicate::Position { .. } => format!("x={:.3} y={:.3}", body.point.x, body.point.y),
            Predicate::Value { mana: false, .. } => format!("health={:.3}", body.health),
            Predicate::Value { mana: true, .. } => body.mana.map_or_else(
                || "mana unavailable".into(),
                |value| format!("mana={value:.3}"),
            ),
        };
        format!("{:?} id={} {value}", self.kind, body.id)
    }
}

fn normalized(value: &str) -> String {
    value
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .to_ascii_lowercase()
}

fn parse_selection(kind: Kind, value: &str) -> Result<Selection, String> {
    if value == "self" && kind == Kind::Player {
        return Ok(Selection::SelfPlayer);
    }
    if value == "nearest" {
        return Ok(Selection::Near(None, 1));
    }
    if let Some(rank) = value.strip_prefix("nth=") {
        return rank
            .parse::<usize>()
            .ok()
            .filter(|n| *n > 0)
            .map(|rank| Selection::Near(None, rank))
            .ok_or_else(|| "nth needs a positive number".into());
    }
    if value.starts_with("x=") || value.starts_with("y=") {
        return parse_point(value, ["x", "y"]).map(|point| Selection::Near(Some(point), 1));
    }
    if kind == Kind::Player {
        let role = match value {
            "top" => Some(TeamRole::Top),
            "jungle" | "jungler" => Some(TeamRole::Jungler),
            "mid" => Some(TeamRole::Mid),
            "support" => Some(TeamRole::Support),
            "adc" => Some(TeamRole::Adc),
            _ => value.parse().ok().and_then(TeamRole::from_number),
        };
        if let Some(role) = role {
            return Ok(Selection::Role(role));
        }
    }
    if kind != Kind::Player || value.starts_with("id=") {
        let id = value.strip_prefix("id=").unwrap_or(value);
        if let Ok(id) = id.parse() {
            return Ok(Selection::Id(id));
        }
    }
    if kind == Kind::Tower {
        match value {
            "baseleft" => return Ok(Selection::Guard(true)),
            "baseright" => return Ok(Selection::Guard(false)),
            _ => {}
        }
        for (name, lane) in [
            ("left", "high_road"),
            ("mid", "stormway"),
            ("right", "low_docks"),
        ] {
            if let Some(number) = value.strip_prefix(name) {
                let line = match number {
                    "1" => TowerLine::Inner,
                    "2" => TowerLine::Middle,
                    "3" => TowerLine::Outer,
                    _ => return Err("lane towers are numbered 1 to 3 from the base".into()),
                };
                return Ok(Selection::LaneTower(lane, line));
            }
        }
    }
    if kind == Kind::Minion && value == "last-killed" {
        return Ok(Selection::LastKilled);
    }
    Err(format!("unknown {kind:?} selector {value:?}"))
}

fn parse_predicate(text: &str) -> Result<Predicate, String> {
    let text = text.trim();
    match text.to_ascii_lowercase().as_str() {
        "alive" | "respawn" => return Ok(Predicate::Alive(true)),
        "dead" | "death" => return Ok(Predicate::Alive(false)),
        _ => {}
    }
    let (kind, value) = text
        .split_once(':')
        .ok_or("expected dead, alive, position, health, mana or kind")?;
    match normalized(kind).as_str() {
        "position" => {
            let (value, within) = if let Some((value, suffix)) =
                value.trim().rsplit_once(char::is_whitespace)
                && let Some(tolerance) = suffix.strip_prefix("within=")
            {
                let tolerance = tolerance
                    .parse::<f32>()
                    .ok()
                    .filter(|value| value.is_finite() && *value >= 0.0)
                    .ok_or("within must be a finite non-negative distance")?;
                (value, tolerance)
            } else {
                (value, 0.45)
            };
            Ok(Predicate::Position {
                point: parse_point(value, ["x", "y"])?,
                within,
            })
        }
        "kind" => {
            let kind = match normalized(value).as_str() {
                "warrior" | "melee" => MinionKind::Warrior,
                "mage" => MinionKind::Mage,
                "archer" => MinionKind::Archer,
                _ => return Err("expected warrior, mage or archer".into()),
            };
            Ok(Predicate::MinionKind(kind))
        }
        "health" | "mana" => {
            let groups = value
                .split("||")
                .map(|group| group.split("&&").map(Comparison::parse).collect())
                .collect::<Result<Vec<Vec<_>>, _>>()?;
            Ok(Predicate::Value {
                mana: normalized(kind) == "mana",
                groups,
            })
        }
        _ => Err("expected dead, alive, position, health, mana or kind".into()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity(Team, u32);

#[derive(Clone, Copy)]
pub struct Observed {
    team: Team,
    id: u32,
    point: Vec2,
    alive: bool,
    health: f32,
    mana: Option<f32>,
    minion_kind: Option<MinionKind>,
}

impl Observed {
    fn from_body(body: &impl CombatBody) -> Self {
        let id = match body.combatant() {
            Combatant::Hero { id, .. } => u32::from(id.0),
            Combatant::Minion { id, .. }
            | Combatant::Neutral { id, .. }
            | Combatant::Tower { id, .. }
            | Combatant::Barge { id, .. } => id,
        };
        let hurtbox = body.hurtbox();
        Self {
            team: body.combatant().team(),
            id,
            point: hurtbox.position.xz(),
            alive: body.is_alive(),
            health: body.health(),
            mana: body.mana(),
            minion_kind: None,
        }
    }

    pub fn identity(self) -> Identity {
        Identity(self.team, self.id)
    }
}

#[derive(Default)]
pub struct CheckState {
    dead_minions: BTreeMap<u32, Observed>,
    last_killed: BTreeMap<u8, u32>,
}

impl CheckState {
    pub fn record(&mut self, game: &MatchState) {
        for event in &game.events {
            let SimEvent::Death(death) = event else {
                continue;
            };
            let Combatant::Minion { team, id } = death.victim else {
                continue;
            };
            self.dead_minions.insert(
                id,
                Observed {
                    team,
                    id,
                    point: death.position.xz(),
                    alive: false,
                    health: 0.0,
                    mana: None,
                    minion_kind: None,
                },
            );
            if let Combatant::Hero { id: hero, .. } = death.killer {
                self.last_killed.insert(hero.0, id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HeroId;

    #[test]
    fn comparisons_use_all_operators_and_and_binds_before_or() {
        let game = MatchState::new(HeroId::Sable);
        let state = CheckState::default();
        for (rule, expected) in [
            ("== 340 || < 20 && > 40", true),
            ("!= 340 || < 340", false),
            ("<= 340 && >= 340", true),
            ("> 340 || >= 340 && < 340", false),
        ] {
            let check = Condition::parse(&format!("player=self: mana: {rule}")).unwrap();
            let value = check.observe(&game, &game.hero, &state, None).unwrap();
            assert_eq!(check.matches(value), expected, "{rule}");
        }
    }

    #[test]
    fn role_numbers_names_and_quotes_select_the_same_seat() {
        assert_eq!(
            Condition::parse("player=5: alive"),
            Condition::parse("player=\"adc\": alive")
        );
        assert_eq!(
            Condition::parse("player=enemy/2: alive"),
            Condition::parse("player=enemy/jungler: alive")
        );
        assert!(Condition::parse("player=3: alive").unwrap().needs_squad());
    }

    #[test]
    fn warrior_is_the_name_used_for_current_and_legacy_minion_checks() {
        let warrior = Condition::parse("minion=nearest: kind: warrior").unwrap();
        assert_eq!(
            Condition::parse("minion=nearest: kind: melee").unwrap(),
            warrior
        );
        assert!(matches!(
            warrior.predicate,
            Predicate::MinionKind(MinionKind::Warrior)
        ));
    }

    #[test]
    fn rejects_bad_selectors_comparisons_and_distances() {
        for source in [
            "player=6: alive",
            "tower=Left4: dead",
            "minion=nth=0: alive",
            "minion=nearest: mana: >= 2",
            "minion=nearest: kind: cannon",
            "player=self: kind: warrior",
            "player=self: mana: > NaN",
            "player=self: health: == 800 ||",
            "player=self: position: x=1 y=2 within=-1",
        ] {
            assert!(Condition::parse(source).is_err(), "{source}");
        }
        assert!(Condition::parse_wait("player death timeout=0").is_err());
        assert_eq!(
            Condition::parse_wait("player death").unwrap(),
            (Condition::parse("player=self: dead").unwrap(), 30.0)
        );
    }

    #[test]
    fn positions_and_nearest_share_world_coordinates() {
        let game = MatchState::new(HeroId::Sable);
        let state = CheckState::default();
        let point = game.hero.position.xz();
        let check = Condition::parse(&format!(
            "player=x={} y={}: position: x={} y={} within=0.1",
            point.x,
            point.y,
            point.x + 0.08,
            point.y
        ))
        .unwrap();
        let actual = check.observe(&game, &game.hero, &state, None).unwrap();
        assert_eq!(actual.id, u32::from(game.hero.instance.0));
        assert!(check.matches(actual));
    }

    #[test]
    fn minion_id_and_locked_wait_follow_a_death_after_despawn() {
        let mut game = MatchState::new(HeroId::Sable);
        let mut state = CheckState::default();
        let team = game.enemy.team;
        let id = 42;
        let position = Vec3::new(5.0, 0.0, 10.0);
        game.events.push(SimEvent::Death(crate::Death {
            killer: game.hero.combatant(),
            victim: Combatant::Minion { team, id },
            position,
        }));
        state.record(&game);
        game.events.clear();
        for selector in ["42", "id=42", "last-killed"] {
            let check = Condition::parse(&format!("minion={selector}: dead")).unwrap();
            let body = check.observe(&game, &game.hero, &state, None).unwrap();
            assert!(check.matches(body));
            assert_eq!(body.identity(), Identity(team, id));
            assert_eq!(body.point, position.xz());
        }
        let nearest = Condition::parse("minion=nearest: dead").unwrap();
        assert!(nearest.observe(&game, &game.hero, &state, None).is_none());
        let locked = nearest.observe(&game, &game.hero, &state, Some(Identity(team, id)));
        assert!(nearest.matches(locked.unwrap()));
    }

    #[test]
    fn lane_towers_are_numbered_from_base_and_guards_are_distinct() {
        let game = MatchState::new(HeroId::Sable);
        let state = CheckState::default();
        let lookup = |selector| {
            let check = Condition::parse(&format!("tower={selector}: alive")).unwrap();
            let actual = check.observe(&game, &game.hero, &state, None).unwrap();
            assert!(check.matches(actual));
            actual
        };
        let base = game.hero.position.xz();
        assert!(
            lookup("ally/Mid1").point.distance(base) < lookup("ally/Mid3").point.distance(base)
        );
        assert_ne!(lookup("BaseLeft").id, lookup("BaseRight").id);
        assert_ne!(lookup("Left3").id, lookup("Right3").id);
        assert_ne!(lookup("ally/Mid3").team, lookup("Mid3").team);
    }
}
