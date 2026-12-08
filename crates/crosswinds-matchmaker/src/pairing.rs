use std::collections::BTreeMap;

use crosswinds_protocol::{TEAM_SIZE, matchmaking::QueueEntry};
use serde::{Deserialize, Serialize};
use skillratings::weng_lin::{WengLinConfig, WengLinRating, expected_score_two_teams};
use uuid::Uuid;

use crate::ratings::{self, MATCH_SIZE, RoleRating};

const ROLE_SHORTLIST: usize = 4;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Player {
    pub id: Uuid,
    pub rating: f64,
    pub uncertainty: f64,
    pub entry: QueueEntry,
    /// Historical ticket exports can omit this field.
    #[serde(default)]
    pub role_ratings: [Option<RoleRating>; TEAM_SIZE],
}

impl Player {
    pub fn rating(&self) -> WengLinRating {
        WengLinRating {
            rating: self.rating,
            uncertainty: self.uncertainty,
        }
    }

    fn rating_for(&self, role: usize, role_aware: bool) -> WengLinRating {
        if role_aware {
            ratings::effective(self.rating(), self.role_ratings[role])
        } else {
            self.rating()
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
    find_match(tickets, now, true)
}

pub fn find_overall(tickets: &[Ticket], now: i64) -> Option<Pairing> {
    find_match(tickets, now, false)
}

fn find_match(tickets: &[Ticket], now: i64, role_aware: bool) -> Option<Pairing> {
    let mut ordered: Vec<_> = tickets
        .iter()
        .filter(|ticket| (1..=TEAM_SIZE).contains(&ticket.players.len()))
        .map(|ticket| (ticket, skill_range(ticket, role_aware)))
        .collect();
    ordered.sort_by_key(|(ticket, _)| (ticket.queued_at, ticket.id));
    for (index, &(oldest, (low, high))) in ordered.iter().enumerate() {
        let age = now.saturating_sub(oldest.queued_at).max(0);
        let skill_window = 12.0 + (age as f64 * 0.20).min(48.0);
        let mut nearby: Vec<_> = ordered[index + 1..]
            .iter()
            .filter(|(_, (candidate_low, candidate_high))| {
                *candidate_low <= high + skill_window && low <= *candidate_high + skill_window
            })
            .map(|&(ticket, _)| ticket)
            .filter(|candidate| compatible_region(&[oldest, candidate]).is_some())
            .collect();
        nearby.truncate(20);
        let mut search = CohortSearch {
            now,
            role_aware,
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
    role_aware: bool,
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
            if let Some(candidate) = balance(cohort, self.now, self.role_aware)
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

// Soft preferences allow any role. The range conservatively covers every
// assignment (and the overall baseline) without enumerating party seats here.
fn skill_range(ticket: &Ticket, role_aware: bool) -> (f64, f64) {
    let (low, high) = ticket
        .players
        .iter()
        .fold((0.0, 0.0), |(low, high), player| {
            let mut min = player.rating;
            let mut max = player.rating;
            if role_aware {
                for role in 0..TEAM_SIZE {
                    let rating = player.rating_for(role, true).rating;
                    min = min.min(rating);
                    max = max.max(rating);
                }
            }
            (low + min, high + max)
        });
    let count = ticket.players.len() as f64;
    (low / count, high / count)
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
    ratings: [WengLinRating; TEAM_SIZE],
    strongest: f64,
}

impl<'a> Candidate<'a> {
    fn new(player: &'a Player, age: i64, role_aware: bool) -> Self {
        let ratings = std::array::from_fn(|role| player.rating_for(role, role_aware));
        let strongest = ratings
            .iter()
            .map(|rating| rating.rating)
            .fold(f64::NEG_INFINITY, f64::max);
        Self {
            player,
            age,
            ratings,
            strongest,
        }
    }
}

#[derive(Clone, Copy)]
struct Roles<'a> {
    seats: [&'a Candidate<'a>; TEAM_SIZE],
    preference_cost: f64,
    primary: usize,
    secondary: usize,
}

impl Roles<'_> {
    fn ratings(&self) -> [WengLinRating; TEAM_SIZE] {
        std::array::from_fn(|role| self.seats[role].ratings[role])
    }

    fn shortlist_cost(&self) -> f64 {
        let off_role_cost: f64 = self
            .seats
            .iter()
            .enumerate()
            .map(|(role, seat)| seat.strongest - seat.ratings[role].rating)
            .sum();
        self.preference_cost + 0.35 * off_role_cost
    }
}

fn roles<'a>(team: &[&'a Candidate<'a>], shortlist: bool) -> Vec<Roles<'a>> {
    let mut team: [&Candidate<'a>; TEAM_SIZE] = team.try_into().expect("five players per team");
    team.sort_by(|left, right| {
        left.player
            .rating
            .total_cmp(&right.player.rating)
            .then_with(|| left.player.id.cmp(&right.player.id))
    });
    let mut preferred = role_score(team);
    let mut alternatives = Vec::with_capacity(ROLE_SHORTLIST);
    permutations(&mut team, 0, &mut |seats| {
        let candidate = role_score(*seats);
        if candidate.preference_cost < preferred.preference_cost {
            preferred = candidate;
        }
        if shortlist {
            let cost = candidate.shortlist_cost();
            let position = alternatives.partition_point(|(other, _)| *other <= cost);
            if position < ROLE_SHORTLIST {
                if alternatives.len() == ROLE_SHORTLIST {
                    alternatives.pop();
                }
                alternatives.insert(position, (cost, candidate));
            }
        }
    });
    let mut choices = vec![preferred];
    choices.extend(
        alternatives
            .into_iter()
            .filter_map(|(_, candidate)| {
                (candidate.seats.map(|seat| seat.player.id)
                    != preferred.seats.map(|seat| seat.player.id))
                .then_some(candidate)
            })
            .take(ROLE_SHORTLIST - 1),
    );
    choices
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

fn role_score<'a>(seats: [&'a Candidate<'a>; TEAM_SIZE]) -> Roles<'a> {
    let mut preference_cost = 0.0;
    let mut primary = 0;
    let mut secondary = 0;
    for (index, member) in seats.iter().enumerate() {
        let role = index as u8 + 1;
        let entry = &member.player.entry;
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

fn balance(tickets: &[&Ticket], now: i64, role_aware: bool) -> Option<Pairing> {
    let (region, max_ping_ms) = compatible_region(tickets)?;
    let candidates: Vec<Vec<_>> = tickets
        .iter()
        .map(|ticket| {
            let age = now.saturating_sub(ticket.queued_at).max(0);
            ticket
                .players
                .iter()
                .map(|player| Candidate::new(player, age, role_aware))
                .collect()
        })
        .collect();
    let shortlist = role_aware
        && candidates
            .iter()
            .flatten()
            .any(|seat| seat.player.role_ratings.iter().any(Option::is_some));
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
            teams[team].extend(&candidates[index]);
        }
        if teams[0].len() != TEAM_SIZE || teams[1].len() != TEAM_SIZE {
            continue;
        }
        let tide_choices = roles(&teams[0], shortlist);
        let gale_choices = roles(&teams[1], shortlist);
        let premade_gap: i32 = (2..=TEAM_SIZE)
            .map(|size| (party_sizes[0][size] - party_sizes[1][size]).abs() * size as i32)
            .sum();
        let fixed_cost = f64::from(premade_gap) * 2.0 + f64::from(max_ping_ms) / 15.0;
        for tide in tide_choices {
            let tide_ratings = tide.ratings();
            for gale in &gale_choices {
                let (tide_win_odds, mirrored_gaps) = quality(&tide_ratings, &gale.ratings());
                let score = (tide_win_odds - 0.5).abs() * 95.0
                    + mirrored_gaps * 0.35
                    + fixed_cost
                    + tide.preference_cost
                    + gale.preference_cost;
                if best.as_ref().is_none_or(|result| score < result.score) {
                    let seats = std::array::from_fn(|i| {
                        if i < TEAM_SIZE {
                            tide.seats[i]
                        } else {
                            gale.seats[i - TEAM_SIZE]
                        }
                    });
                    best = Some(Pairing {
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
        }
    }
    best
}

fn quality(tide: &[WengLinRating], gale: &[WengLinRating]) -> (f64, f64) {
    let (odds, _) = expected_score_two_teams(tide, gale, &WengLinConfig::default());
    let mirrored_gaps = tide
        .iter()
        .zip(gale)
        .map(|(a, b)| (a.rating - b.rating).abs())
        .sum();
    (odds, mirrored_gaps)
}

/// Evaluate either policy's assignment using the same role ratings.
pub fn role_quality(pair: &Pairing, tickets: &[Ticket]) -> (f64, f64) {
    let players: BTreeMap<_, _> = tickets
        .iter()
        .flat_map(|ticket| &ticket.players)
        .map(|player| (player.id, player))
        .collect();
    let inputs = std::array::from_fn::<_, MATCH_SIZE, _>(|i| {
        players[&pair.seats[i]].rating_for(i % TEAM_SIZE, true)
    });
    quality(&inputs[..TEAM_SIZE], &inputs[TEAM_SIZE..])
}
