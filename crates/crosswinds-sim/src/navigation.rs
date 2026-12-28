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
    secondary_bridge_open: bool,
    points: VecDeque<Vec3>,
}

impl Navigator {
    pub(crate) fn planned_points(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.plan
            .iter()
            .flat_map(|path| path.points.iter().copied())
    }

    /// Compute a planned path using the map's lanes, junctions, one-way drop ledges,
    /// upward WindLift vents, and open Storm Bridges.
    pub fn plan_path(
        map: &Terrain,
        from: Vec3,
        goal: Vec3,
        bridge_open: bool,
    ) -> Option<Vec<Vec3>> {
        Self::plan_path_with_bridges(map, from, goal, bridge_open, false)
    }

    pub fn plan_path_with_bridges(
        map: &Terrain,
        from: Vec3,
        goal: Vec3,
        bridge_open: bool,
        secondary_bridge_open: bool,
    ) -> Option<Vec<Vec3>> {
        path_graph(map, from, goal, bridge_open, secondary_bridge_open).map(Vec::from)
    }

    pub(crate) fn heading(
        &mut self,
        map: &Terrain,
        from: Vec3,
        goal: Vec3,
        bridge_open: bool,
    ) -> Vec3 {
        self.heading_with_tolerance(map, from, goal, bridge_open, false, 0.1, false)
    }

    /// Steer a fixed-speed hero toward a ground coordinate using the map and its cover.
    pub fn walking_heading(
        &mut self,
        map: &Terrain,
        from: Vec3,
        destination: Vec2,
        bridge_open: bool,
    ) -> Vec3 {
        self.walking_heading_with_bridges(map, from, destination, bridge_open, false)
    }

    pub fn walking_heading_with_bridges(
        &mut self,
        map: &Terrain,
        from: Vec3,
        destination: Vec2,
        bridge_open: bool,
        secondary_bridge_open: bool,
    ) -> Vec3 {
        let point = Vec3::new(destination.x, from.y, destination.y);
        if map.arena_site().is_none()
            && ((!bridge_open && map.on_bridge(from))
                || (!secondary_bridge_open && map.on_secondary_bridge(from)))
        {
            return self.heading_with_tolerance(
                map,
                from,
                point,
                bridge_open,
                secondary_bridge_open,
                0.38,
                true,
            );
        }
        if let Some(path) = &self.plan
            && path.bridge_open == bridge_open
            && path.secondary_bridge_open == secondary_bridge_open
            && path.goal.with_y(0.0) == point.with_y(0.0)
        {
            return self.heading_with_tolerance(
                map,
                from,
                path.goal,
                bridge_open,
                secondary_bridge_open,
                0.38,
                true,
            );
        }
        if map.arena_site().is_some() {
            return if map.on_arena_floor(point, crate::HERO_CAPSULE_RADIUS) {
                self.heading_with_tolerance(map, from, point.with_y(1.0), false, false, 0.38, true)
            } else {
                Vec3::ZERO
            };
        }
        let height = map
            .decks()
            .iter()
            .chain(bridge_open.then(|| map.shortcut()))
            .chain(
                secondary_bridge_open
                    .then(|| map.secondary_shortcut())
                    .flatten(),
            )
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
                secondary_bridge_open,
                points: VecDeque::new(),
            });
            return Vec3::ZERO;
        };
        let goal = point.with_y(height + 1.0);
        // A player walks at a full fixed step, so it may step over a small waypoint.
        self.heading_with_tolerance(
            map,
            from,
            goal,
            bridge_open,
            secondary_bridge_open,
            0.38,
            true,
        )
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

    #[allow(clippy::too_many_arguments)]
    fn heading_with_tolerance(
        &mut self,
        map: &Terrain,
        from: Vec3,
        goal: Vec3,
        bridge_open: bool,
        secondary_bridge_open: bool,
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
        if map.arena_site().is_none()
            && !secondary_bridge_open
            && map.on_secondary_bridge(from)
            && let Some([a, b]) = map
                .secondary_shortcut_endpoints()
                .map(|pair| pair.map(|point| point + Vec3::Y))
        {
            self.plan = None;
            let exit = |point: Vec3| from.distance(point) + point.distance(goal);
            return if exit(a) <= exit(b) {
                a - from
            } else {
                b - from
            };
        }
        if !direct_path
            && from.distance_squared(goal) < GRAPH_CONNECTION_RANGE.powi(2)
            && clear_with_bridges(map, from, goal, bridge_open, secondary_bridge_open)
        {
            self.plan = None;
            return goal - from;
        }
        let stale = self.plan.as_ref().is_none_or(|path| {
            path.goal.distance_squared(goal) > 1.2 * 1.2
                || path.bridge_open != bridge_open
                || path.secondary_bridge_open != secondary_bridge_open
        });
        if stale {
            let points = if direct_path
                && clear_with_bridges(map, from, goal, bridge_open, secondary_bridge_open)
            {
                VecDeque::from([goal])
            } else {
                path_graph(map, from, goal, bridge_open, secondary_bridge_open)
                    .unwrap_or_else(|| route(map, from, goal, bridge_open))
            };
            self.plan = Some(Path {
                goal,
                bridge_open,
                secondary_bridge_open,
                points,
            });
        }
        let Some(path) = &mut self.plan else {
            return Vec3::ZERO;
        };
        while path
            .points
            .front()
            .is_some_and(|point| from.distance_squared(*point) <= tolerance * tolerance)
        {
            path.points.pop_front();
        }
        path.points
            .front()
            .map_or(Vec3::ZERO, |point| *point - from)
    }
}

fn intern_node(
    nodes: &mut Vec<Vec3>,
    neighbors: &mut Vec<Vec<(usize, u32)>>,
    point: Vec3,
) -> usize {
    nodes
        .iter()
        .enumerate()
        .skip(2)
        .find(|(_, node)| **node == point)
        .map(|(index, _)| index)
        .unwrap_or_else(|| {
            nodes.push(point);
            neighbors.push(Vec::new());
            nodes.len() - 1
        })
}

fn path_graph(
    map: &Terrain,
    from: Vec3,
    goal: Vec3,
    bridge_open: bool,
    secondary_bridge_open: bool,
) -> Option<VecDeque<Vec3>> {
    let mut nodes = vec![from, goal];
    let mut neighbors = vec![Vec::new(), Vec::new()];
    let lane_paths =
        (0..map.lanes.len()).map(|lane| map.lane_route(lane, Team::Tide).collect::<Vec<_>>());
    let junction_paths = map
        .connections
        .iter()
        .map(|path| path.iter().copied().map(Vec3::from_array).collect());
    let shortcut = bridge_open.then(|| map.shortcut_endpoints().to_vec());
    let secondary = secondary_bridge_open
        .then(|| map.secondary_shortcut_endpoints().map(|pair| pair.to_vec()))
        .flatten();
    for path in lane_paths
        .chain(junction_paths)
        .chain(shortcut)
        .chain(secondary)
    {
        let mut previous = None;
        // Leave attachment points along long causeways so a bot can replan midway.
        let steps = path.windows(2).flat_map(|edge| {
            let [start, end] = [edge[0], edge[1]];
            let segments = (start.distance(end) / GRAPH_CONNECTION_RANGE).ceil() as u32;
            (0..segments).map(move |step| start.lerp(end, step as f32 / segments as f32))
        });
        for position in steps.chain(path.last().copied()) {
            let index = intern_node(&mut nodes, &mut neighbors, position + Vec3::Y);
            if let Some(last) = previous {
                connect(&mut neighbors, &nodes, last, index);
            }
            previous = Some(index);
        }
    }
    let road_node_count = nodes.len();
    let mut special_nodes = Vec::new();
    for drop in &map.drop_edges {
        let top = intern_node(
            &mut nodes,
            &mut neighbors,
            Vec3::from_array(drop.from) + Vec3::Y,
        );
        let bottom = intern_node(
            &mut nodes,
            &mut neighbors,
            Vec3::from_array(drop.to) + Vec3::Y,
        );
        // Navigable downward only (Basalt Crags -> junction, Overlook balcony -> Tempest Eye).
        connect_one_way(&mut neighbors, &nodes, top, bottom, 0);
        special_nodes.push(top);
        special_nodes.push(bottom);
    }
    for lift in &map.wind_lifts {
        let origin = intern_node(
            &mut nodes,
            &mut neighbors,
            Vec3::from_array(lift.origin) + Vec3::Y,
        );
        let landing = intern_node(
            &mut nodes,
            &mut neighbors,
            Vec3::from_array(lift.landing) + Vec3::Y,
        );
        // Navigable upward only; slight penalty reflects travel time + audio chime reveal.
        connect_one_way(&mut neighbors, &nodes, origin, landing, 150);
        special_nodes.push(origin);
        special_nodes.push(landing);
    }
    // Attach drop-edge and WindLift endpoints to reachable nearby nodes.
    let attach_range_sq = (GRAPH_CONNECTION_RANGE * 1.4).powi(2);
    for &special in &special_nodes {
        for other in 2..nodes.len() {
            if other == special
                || (other >= road_node_count && special >= road_node_count && other < special)
            {
                continue;
            }
            if nodes[special].distance_squared(nodes[other]) <= attach_range_sq {
                if clear_with_bridges(
                    map,
                    nodes[other],
                    nodes[special],
                    bridge_open,
                    secondary_bridge_open,
                ) {
                    connect_one_way(&mut neighbors, &nodes, other, special, 0);
                }
                if clear_with_bridges(
                    map,
                    nodes[special],
                    nodes[other],
                    bridge_open,
                    secondary_bridge_open,
                ) {
                    connect_one_way(&mut neighbors, &nodes, special, other, 0);
                }
            }
        }
    }
    for index in 2..nodes.len() {
        if nodes[0].distance_squared(nodes[index]) <= GRAPH_CONNECTION_RANGE.powi(2)
            && clear_with_bridges(
                map,
                nodes[0],
                nodes[index],
                bridge_open,
                secondary_bridge_open,
            )
        {
            connect_one_way(&mut neighbors, &nodes, 0, index, 0);
        }
        if nodes[index].distance_squared(nodes[1]) <= GRAPH_CONNECTION_RANGE.powi(2)
            && clear_with_bridges(
                map,
                nodes[index],
                nodes[1],
                bridge_open,
                secondary_bridge_open,
            )
        {
            connect_one_way(&mut neighbors, &nodes, index, 1, 0);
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

fn connect_one_way(
    neighbors: &mut [Vec<(usize, u32)>],
    nodes: &[Vec3],
    from: usize,
    to: usize,
    penalty: u32,
) {
    let cost = (nodes[from].distance(nodes[to]) * 100.0).ceil() as u32 + penalty;
    neighbors[from].push((to, cost));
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
    clear_with_bridges(map, from, to, bridge, false)
}

fn clear_with_bridges(
    map: &Terrain,
    from: Vec3,
    to: Vec3,
    bridge: bool,
    secondary_bridge: bool,
) -> bool {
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
            .move_capsule_with_bridges(from, to - from, false, bridge, secondary_bridge)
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
