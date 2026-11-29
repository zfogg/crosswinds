use std::collections::VecDeque;

use glam::{IVec2, Vec3};
use pathfinding::prelude::astar;

use crate::Terrain;

#[derive(Debug, Default)]
pub(crate) struct Navigator {
    plan: Option<Path>,
}

#[derive(Debug)]
struct Path {
    goal: Vec3,
    bridge_open: bool,
    points: VecDeque<Vec3>,
}

impl Navigator {
    pub(crate) fn heading(
        &mut self,
        map: &Terrain,
        from: Vec3,
        goal: Vec3,
        bridge_open: bool,
    ) -> Vec3 {
        let goal = goal.with_y(from.y);
        if clear(map, from, goal, bridge_open) {
            self.plan = None;
            return goal - from;
        }
        let stale = self.plan.as_ref().is_none_or(|path| {
            path.goal.distance_squared(goal) > 1.2 * 1.2 || path.bridge_open != bridge_open
        });
        if stale {
            self.plan = Some(Path {
                goal,
                bridge_open,
                points: route(map, from, goal, bridge_open),
            });
        }
        let Some(path) = &mut self.plan else {
            return Vec3::ZERO;
        };
        while path
            .points
            .front()
            .is_some_and(|point| from.distance_squared(*point) <= 0.1 * 0.1)
        {
            path.points.pop_front();
        }
        path.points
            .front()
            .map_or(Vec3::ZERO, |point| *point - from)
    }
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
    map.move_capsule(from, to - from, false, bridge)
        .distance_squared(to)
        <= 0.001 * 0.001
}

fn route(map: &Terrain, start: Vec3, goal: Vec3, bridge: bool) -> VecDeque<Vec3> {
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
                    clear(map, from, to, bridge)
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
    fn astar_routes_around_cover_and_the_closed_bridge() {
        let map = Terrain::gale_reach();
        for (start, goal) in [
            (Vec3::new(-7.0, 1.0, -2.6), Vec3::new(-2.5, 1.0, -2.6)),
            (Vec3::new(-7.0, 1.0, 0.0), Vec3::new(7.0, 1.0, 0.0)),
        ] {
            assert!(!clear(map, start, goal, false));
            let points = route(map, start, goal, false);
            assert_eq!(points.back(), Some(&goal));
            let mut previous = start;
            for point in points {
                assert!(clear(map, previous, point, false));
                previous = point;
            }
        }
        assert!(clear(
            map,
            Vec3::new(-7.0, 1.0, 0.0),
            Vec3::new(7.0, 1.0, 0.0),
            true
        ));
    }
}
