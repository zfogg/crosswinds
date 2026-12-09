use std::collections::BTreeMap;

use crosswinds_protocol::{RoomMode, TEAM_SIZE, matchmaking::QueueEntry};
use serde::{Deserialize, Serialize};
use skillratings::weng_lin::{WengLinConfig, WengLinRating, expected_score_two_teams};
use uuid::Uuid;

const MATCH_SIZE: usize = TEAM_SIZE * 2;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Player {
    pub id: Uuid,
    pub rating: f64,
    pub uncertainty: f64,
    pub entry: QueueEntry,
    #[serde(default)]
    pub locked_role: Option<u8>,
}

impl Player {
    pub fn rating(&self) -> WengLinRating {
        WengLinRating {
            rating: self.rating,
            uncertainty: self.uncertainty,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Ticket {
    pub id: Uuid,
    pub queued_at: i64,
    pub players: Vec<Player>,
}

#[derive(Debug, Serialize)]
pub struct Pairing {
    pub mode: RoomMode,
    pub tickets: Vec<Uuid>,
    pub region: String,
    pub seats: [Uuid; MATCH_SIZE],
    pub tide_win_odds: f64,
    pub max_ping_ms: u16,
    pub primary_roles: usize,
    pub secondary_roles: usize,
    pub waits_secs: [i64; MATCH_SIZE],
    #[serde(skip)]
    score: f64,
}

/// Try the oldest ticket first. Move on when its party, skill window or regions
/// cannot produce a match, so a single incompatible ticket cannot stop the queue.
pub fn find(tickets: &[Ticket], now: i64) -> Option<Pairing> {
    let mut ordered: Vec<_> = tickets
        .iter()
        .filter(|ticket| {
            (1..=TEAM_SIZE).contains(&ticket.players.len())
                && ticket
                    .players
                    .iter()
                    .all(|player| player.entry.mode == ticket.players[0].entry.mode)
        })
        .collect();
    ordered.sort_by_key(|ticket| (ticket.queued_at, ticket.id));
    for (index, oldest) in ordered.iter().enumerate() {
        let age = now.saturating_sub(oldest.queued_at).max(0);
        let skill_window = 12.0 + (age as f64 * 0.20).min(48.0);
        let average = average_rating(oldest);
        let mut nearby: Vec<_> = ordered[index + 1..]
            .iter()
            .copied()
            .filter(|candidate| candidate.players[0].entry.mode == oldest.players[0].entry.mode)
            .filter(|candidate| (average_rating(candidate) - average).abs() <= skill_window)
            .filter(|candidate| compatible_region(&[oldest, candidate]).is_some())
            .collect();
        nearby.truncate(20);
        let mut search = CohortSearch {
            now,
            examined: 0,
            visits: 0,
            best: None,
        };
        search.visit(&nearby, &mut vec![oldest], oldest.players.len());
        if search.best.is_some() {
            return search.best;
        }
    }
    None
}

struct CohortSearch {
    now: i64,
    examined: usize,
    visits: usize,
    best: Option<Pairing>,
}

impl CohortSearch {
    fn visit<'a>(&mut self, remaining: &[&'a Ticket], cohort: &mut Vec<&'a Ticket>, count: usize) {
        self.visits += 1;
        if self.examined >= 64 || self.visits >= 4096 {
            return;
        }
        if count == MATCH_SIZE {
            self.examined += 1;
            if let Some(candidate) = balance(cohort, self.now)
                && self
                    .best
                    .as_ref()
                    .is_none_or(|best| candidate.score < best.score)
            {
                self.best = Some(candidate);
            }
            return;
        }
        for (index, ticket) in remaining.iter().enumerate() {
            let count = count + ticket.players.len();
            if count <= MATCH_SIZE {
                cohort.push(ticket);
                if compatible_region(cohort).is_some() {
                    self.visit(&remaining[index + 1..], cohort, count);
                }
                cohort.pop();
                if self.examined >= 64 || self.visits >= 4096 {
                    break;
                }
            }
        }
    }
}

fn average_rating(ticket: &Ticket) -> f64 {
    ticket
        .players
        .iter()
        .map(|player| player.rating)
        .sum::<f64>()
        / ticket.players.len() as f64
}

fn compatible_region(tickets: &[&Ticket]) -> Option<(String, u16)> {
    let mut regions = BTreeMap::new();
    for (index, player) in tickets
        .iter()
        .flat_map(|ticket| &ticket.players)
        .enumerate()
    {
        if index == 0 {
            regions.extend(
                player
                    .entry
                    .region_ping_ms
                    .iter()
                    .filter_map(|(region, &ping)| {
                        (ping <= player.entry.max_ping_ms).then_some((region.clone(), ping))
                    }),
            );
        } else {
            regions.retain(|region, worst| {
                if let Some(&ping) = player.entry.region_ping_ms.get(region)
                    && ping <= player.entry.max_ping_ms
                {
                    *worst = (*worst).max(ping);
                    true
                } else {
                    false
                }
            });
        }
    }
    regions.into_iter().min_by_key(|(_, max_ping)| *max_ping)
}

#[derive(Clone, Copy)]
struct Candidate<'a> {
    player: &'a Player,
    age: i64,
}

struct Roles<'a> {
    seats: [Candidate<'a>; TEAM_SIZE],
    preference_cost: f64,
    primary: usize,
    secondary: usize,
}

fn roles<'a>(team: &[Candidate<'a>]) -> Roles<'a> {
    let mut team: [Candidate<'a>; TEAM_SIZE] = team.try_into().expect("five players per team");
    team.sort_by(|left, right| left.player.rating.total_cmp(&right.player.rating));
    let mut best = role_score(team);
    permutations(&mut team, 0, &mut |seats| {
        let candidate = role_score(*seats);
        if candidate.preference_cost < best.preference_cost {
            best = candidate;
        }
    });
    best
}

fn permutations<T>(
    values: &mut [T; TEAM_SIZE],
    next: usize,
    visit: &mut impl FnMut(&[T; TEAM_SIZE]),
) {
    if next == TEAM_SIZE {
        visit(values);
        return;
    }
    for index in next..TEAM_SIZE {
        values.swap(next, index);
        permutations(values, next + 1, visit);
        values.swap(index, next);
    }
}

fn role_score(seats: [Candidate<'_>; TEAM_SIZE]) -> Roles<'_> {
    let mut preference_cost = 0.0;
    let mut primary = 0;
    let mut secondary = 0;
    for (index, member) in seats.iter().enumerate() {
        let role = index as u8 + 1;
        let entry = &member.player.entry;
        if member
            .player
            .locked_role
            .is_some_and(|locked| locked != role)
        {
            preference_cost = f64::INFINITY;
        }
        if entry.primary.is_none() && entry.secondary.is_none() {
            continue;
        }
        match (entry.primary == Some(role), entry.secondary == Some(role)) {
            (true, _) => primary += 1,
            (_, true) => {
                secondary += 1;
                preference_cost += 1.0 + (1.0 - member.age as f64 / 120.0).clamp(0.0, 1.0) * 3.0;
            }
            _ => preference_cost += 7.0 + (1.0 - member.age as f64 / 180.0).clamp(0.0, 1.0) * 8.0,
        }
    }
    Roles {
        seats,
        preference_cost,
        primary,
        secondary,
    }
}

fn balance(tickets: &[&Ticket], now: i64) -> Option<Pairing> {
    let (region, max_ping_ms) = compatible_region(tickets)?;
    let mut best: Option<Pairing> = None;
    for mask in 0..(1 << (tickets.len() - 1)) {
        let mut teams = [Vec::with_capacity(TEAM_SIZE), Vec::with_capacity(TEAM_SIZE)];
        let mut party_sizes = [[0i32; TEAM_SIZE + 1]; 2];
        for (index, ticket) in tickets.iter().enumerate() {
            // Keep the oldest ticket on Tide since swapping teams is the same split.
            let team = if index == 0 {
                0
            } else {
                (mask >> (index - 1)) & 1
            };
            party_sizes[team][ticket.players.len()] += 1;
            teams[team].extend(ticket.players.iter().map(|player| Candidate {
                player,
                age: now.saturating_sub(ticket.queued_at).max(0),
            }));
        }
        if teams[0].len() != TEAM_SIZE || teams[1].len() != TEAM_SIZE {
            continue;
        }
        let tide = roles(&teams[0]);
        let gale = roles(&teams[1]);
        if !tide.preference_cost.is_finite() || !gale.preference_cost.is_finite() {
            continue;
        }
        let (tide_win_odds, _) = expected_score_two_teams(
            &tide.seats.map(|seat| seat.player.rating()),
            &gale.seats.map(|seat| seat.player.rating()),
            &WengLinConfig::default(),
        );
        let mirrored_gaps: f64 = tide
            .seats
            .iter()
            .zip(gale.seats)
            .map(|(a, b)| (a.player.rating - b.player.rating).abs())
            .sum();
        let premade_gap: i32 = (2..=TEAM_SIZE)
            .map(|size| (party_sizes[0][size] - party_sizes[1][size]).abs() * size as i32)
            .sum();
        let score = (tide_win_odds - 0.5).abs() * 95.0
            + mirrored_gaps * 0.35
            + f64::from(premade_gap) * 2.0
            + tide.preference_cost
            + gale.preference_cost
            + f64::from(max_ping_ms) / 15.0;
        if best.as_ref().is_none_or(|result| score < result.score) {
            let seats = std::array::from_fn(|i| {
                if i < TEAM_SIZE {
                    tide.seats[i]
                } else {
                    gale.seats[i - TEAM_SIZE]
                }
            });
            best = Some(Pairing {
                mode: tickets[0].players[0].entry.mode,
                tickets: tickets.iter().map(|ticket| ticket.id).collect(),
                region: region.clone(),
                seats: seats.map(|seat| seat.player.id),
                tide_win_odds,
                max_ping_ms,
                primary_roles: tide.primary + gale.primary,
                secondary_roles: tide.secondary + gale.secondary,
                waits_secs: seats.map(|seat| seat.age),
                score,
            });
        }
    }
    best
}
