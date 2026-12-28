use std::collections::VecDeque;

use glam::{IVec2, Vec2, Vec3};
use pathfinding::prelude::astar;

use crate::{Team, Terrain};

const GRAPH_CONNECTION_RANGE: f32 = 14.0;

#[derive(Debug, Default)]
pub struct Navigator {
    plan: Option<Path>,
}

#[derive(Debug)]
struct Path {
    goal: Vec3,
    bridge_open: bool,
    points: VecDeque<Vec3>,
}

impl Navigator {
    pub(crate) fn planned_points(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.plan
            .iter()
            .flat_map(|path| path.points.iter().copied())
    }

    pub(crate) fn heading(
        &mut self,
        map: &Terrain,
        from: Vec3,
        goal: Vec3,
        bridge_open: bool,
    ) -> Vec3 {
        self.heading_with_tolerance(map, from, goal, bridge_open, 0.1, false)
    }

    /// Steer a fixed-speed hero toward a ground coordinate using the map and its cover.
    pub fn walking_heading(
        &mut self,
        map: &Terrain,
        from: Vec3,
        destination: Vec2,
        bridge_open: bool,
    ) -> Vec3 {
        let point = Vec3::new(destination.x, from.y, destination.y);
        if map.arena_site().is_none() && !bridge_open && map.on_bridge(from) {
            return self.heading_with_tolerance(map, from, point, bridge_open, 0.38, true);
        }
        if let Some(path) = &self.plan
            && path.bridge_open == bridge_open
            && path.goal.with_y(0.0) == point.with_y(0.0)
        {
            return self.heading_with_tolerance(map, from, path.goal, bridge_open, 0.38, true);
        }
        if map.arena_site().is_some() {
            return if map.on_arena_floor(point, crate::HERO_CAPSULE_RADIUS) {
                self.heading_with_tolerance(map, from, point.with_y(1.0), false, 0.38, true)
            } else {
                Vec3::ZERO
            };
        }
        let height = map
            .decks()
            .iter()
            .chain(bridge_open.then(|| map.shortcut()))
            .filter_map(|deck| deck.height_at(point))
            .min_by(|a, b| {
                (a + 1.0 - from.y)
                    .abs()
                    .total_cmp(&(b + 1.0 - from.y).abs())
            });
        let Some(height) = height else {
            self.plan = Some(Path {
                goal: point,
                bridge_open,
                points: VecDeque::new(),
            });
            return Vec3::ZERO;
        };
        let goal = point.with_y(height + 1.0);
        // A player walks at a full fixed step, so it may step over a small waypoint.
        self.heading_with_tolerance(map, from, goal, bridge_open, 0.38, true)
    }

    /// Recover locally where possible, then let the next heading rebuild the full route.
    pub fn replan_walking(&mut self, map: &Terrain, from: Vec3, bridge_open: bool) {
        if let Some(path) = &mut self.plan
            && path.bridge_open == bridge_open
        {
            for (index, &waypoint) in path.points.iter().take(3).enumerate() {
                let mut detour = route(map, from, waypoint, bridge_open);
                if !detour.is_empty() {
                    detour.extend(path.points.drain(index + 1..));
                    path.points = detour;
                    return;
                }
            }
        }
        self.plan = None;
    }

    fn heading_with_tolerance(
        &mut self,
        map: &Terrain,
        from: Vec3,
        goal: Vec3,
        bridge_open: bool,
        tolerance: f32,
        direct_path: bool,
    ) -> Vec3 {
        if map.arena_site().is_none() && !bridge_open && map.on_bridge(from) {
            self.plan = None;
            let [a, b] = map.shortcut_endpoints().map(|point| point + Vec3::Y);
            let exit = |point: Vec3| from.distance(point) + point.distance(goal);
            return if exit(a) <= exit(b) {
                a - from
            } else {
                b - from
            };
        }
        if !direct_path
            && from.distance_squared(goal) < GRAPH_CONNECTION_RANGE.powi(2)
            && clear(map, from, goal, bridge_open)
        {
            self.plan = None;
            return goal - from;
        }
        let stale = self.plan.as_ref().is_none_or(|path| {
            path.goal.distance_squared(goal) > 1.2 * 1.2 || path.bridge_open != bridge_open
        });
        if stale {
            let points = if direct_path && clear(map, from, goal, bridge_open) {
                VecDeque::from([goal])
            } else {
                path_graph(map, from, goal, bridge_open)
                    .unwrap_or_else(|| route(map, from, goal, bridge_open))
            };
            self.plan = Some(Path {
                goal,
                bridge_open,
                points,
            });
        }
        let Some(path) = &mut self.plan else {
            return Vec3::ZERO;
        };
        while path.points.front().is_some_and(|point| {
            let delta = *point - from;
            delta.y.abs() <= 1.5 && delta.with_y(0.0).length_squared() <= tolerance * tolerance
        }) {
            path.points.pop_front();
        }
        path.points
            .front()
            .map_or(Vec3::ZERO, |point| *point - from)
    }
}

fn path_graph(map: &Terrain, from: Vec3, goal: Vec3, bridge_open: bool) -> Option<VecDeque<Vec3>> {
    let mut nodes = vec![from, goal];
    let mut neighbors = vec![Vec::new(), Vec::new()];
    // Use each lane's actual waypoints (not the solid core pedestal center) and connect
    // each team's spawn to every lane entrance and its core healing perimeter so bots
    // never route through the solid core collider when deploying to side lanes.
    let lane_paths = map.lanes.iter().map(|lane| {
        lane.waypoints
            .iter()
            .copied()
            .map(Vec3::from_array)
            .collect::<Vec<_>>()
    });
    let headland_paths = (map.arena_site().is_none()).then(|| {
        let mut paths = Vec::new();
        for team in [Team::Tide, Team::Gale] {
            let spawn = map.hero_spawn(team).with_y(0.0);
            let core = map.core_position(team);
            let outward = (spawn - core).with_y(0.0).normalize_or(Vec3::X);
            let core_rim =
                core + outward * (crate::CORE_RADIUS + crate::HERO_CAPSULE_RADIUS + 0.15);
            paths.push(vec![core_rim, spawn]);
            for lane in &map.lanes {
                let entry = match team {
                    Team::Tide => lane.waypoints.first(),
                    Team::Gale => lane.waypoints.last(),
                };
                if let Some(&point) = entry {
                    let entry_pt = Vec3::from_array(point);
                    paths.push(vec![spawn, entry_pt]);
                    paths.push(vec![core_rim, entry_pt]);
                }
            }
        }
        paths
    });
    let junction_paths = map
        .connections
        .iter()
        .map(|path| path.iter().copied().map(Vec3::from_array).collect());
    let shortcut = bridge_open.then(|| map.shortcut_endpoints().to_vec());
    for path in lane_paths
        .chain(headland_paths.into_iter().flatten())
        .chain(junction_paths)
        .chain(shortcut)
    {
        let mut previous = None;
        // Leave attachment points along long causeways so a bot can replan midway.
        let steps = path.windows(2).flat_map(|edge| {
            let [start, end] = [edge[0], edge[1]];
            let segments = (start.distance(end) / GRAPH_CONNECTION_RANGE).ceil() as u32;
            (0..segments).map(move |step| start.lerp(end, step as f32 / segments as f32))
        });
        for position in steps.chain(path.last().copied()) {
            let point = position + Vec3::Y;
            let index = nodes
                .iter()
                .enumerate()
                .skip(2)
                .find(|(_, node)| **node == point)
                .map(|(index, _)| index)
                .unwrap_or_else(|| {
                    nodes.push(point);
                    neighbors.push(Vec::new());
                    nodes.len() - 1
                });
            if let Some(last) = previous {
                connect(&mut neighbors, &nodes, last, index);
            }
            previous = Some(index);
        }
    }
    for endpoint in [0, 1] {
        for index in 2..nodes.len() {
            if nodes[endpoint].distance_squared(nodes[index]) <= GRAPH_CONNECTION_RANGE.powi(2)
                && clear(map, nodes[endpoint], nodes[index], bridge_open)
            {
                connect(&mut neighbors, &nodes, endpoint, index);
            }
        }
    }
    astar(
        &0usize,
        |&index| neighbors[index].iter().copied(),
        |&index| (nodes[index].distance(goal) * 100.0).floor() as u32,
        |&index| index == 1,
    )
    .map(|(path, _)| path.into_iter().skip(1).map(|index| nodes[index]).collect())
}

fn connect(neighbors: &mut [Vec<(usize, u32)>], nodes: &[Vec3], a: usize, b: usize) {
    let cost = (nodes[a].distance(nodes[b]) * 100.0).ceil() as u32;
    neighbors[a].push((b, cost));
    neighbors[b].push((a, cost));
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Node {
    Start,
    Cell(IVec2),
    Goal,
}

const NEIGHBORS: [IVec2; 8] = [
    IVec2::X,
    IVec2::NEG_X,
    IVec2::Y,
    IVec2::NEG_Y,
    IVec2::new(1, 1),
    IVec2::new(-1, 1),
    IVec2::new(1, -1),
    IVec2::new(-1, -1),
];

fn clear(map: &Terrain, from: Vec3, to: Vec3, bridge: bool) -> bool {
    let tower_blocked = map.arena_site().is_some()
        && map.towers.iter().any(|site| {
            let tower = crate::CollisionFootprint::tower(
                Vec3::from_array(site.position) + Vec3::Y * crate::TOWER_RADIUS,
            );
            crate::CollisionFootprint::terrain_probe(from)
                .sweep(to - from, tower)
                .is_some()
        });
    !tower_blocked
        && map
            .move_capsule(from, to - from, false, bridge)
            .distance_squared(to)
            <= 0.001 * 0.001
}

fn route(map: &Terrain, start: Vec3, goal: Vec3, bridge: bool) -> VecDeque<Vec3> {
    // Arena has no lane graph to bridge long distances, so search its whole floor.
    let search_radius = if map.arena_site().is_some() {
        120.0_f32
    } else {
        25.0_f32
    };
    if start.distance_squared(goal) > (search_radius - 2.0).powi(2)
        || (start.y - goal.y).abs() > 0.5
    {
        return VecDeque::new();
    }
    let cell_at = |p: Vec3| IVec2::new(p.x.round() as i32, p.z.round() as i32);
    let point = |node: Node| match node {
        Node::Start => start,
        Node::Cell(cell) => Vec3::new(cell.x as f32, start.y, cell.y as f32),
        Node::Goal => goal,
    };
    let search = astar(
        &Node::Start,
        |&node| {
            let from = point(node);
            let cell = cell_at(from);
            let neighbors = NEIGHBORS
                .into_iter()
                .map(move |delta| Node::Cell(cell + delta));
            neighbors
                .chain((node == Node::Start).then_some(Node::Cell(cell)))
                .chain((from.distance_squared(goal) <= 2.25).then_some(Node::Goal))
                .filter_map(move |neighbor| {
                    let to = point(neighbor);
                    (to.distance_squared(start) < search_radius.powi(2)
                        && clear(map, from, to, bridge))
                    .then_some((neighbor, (from.distance(to) * 100.0).ceil() as u32))
                })
        },
        |&node| (point(node).distance(goal) * 100.0).floor() as u32,
        |&node| node == Node::Goal,
    );
    search.map_or_else(VecDeque::new, |(nodes, _)| {
        nodes.into_iter().skip(1).map(point).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arena_spawn_can_plan_a_long_route() {
        let mut game = crate::MatchState::arena_practice_with_seed(crate::HeroId::Sable, 1);
        let start = game.hero.position;
        let mut navigator = Navigator::default();
        let heading =
            navigator.walking_heading(game.terrain(), start, Vec2::new(-12.0, 35.0), false);
        assert!(heading.length_squared() > 0.01, "no route from {start:?}");
        game.step([crate::MatchCommand::Move {
            direction: heading.to_array(),
        }]);
        assert!(
            game.hero.position.distance(start) > 0.01,
            "spawn blocked at {start:?}"
        );
    }

    #[test]
    fn local_steering_routes_around_cover() {
        let map = crate::test_arena();
        let start = Vec3::new(-7.0, 1.0, -2.6);
        let goal = Vec3::new(-2.5, 1.0, -2.6);
        assert!(!clear(map, start, goal, false));
        let points = route(map, start, goal, false);
        assert_eq!(points.back(), Some(&goal));
        let mut previous = start;
        for point in points {
            assert!(clear(map, previous, point, false));
            previous = point;
        }
    }
}
