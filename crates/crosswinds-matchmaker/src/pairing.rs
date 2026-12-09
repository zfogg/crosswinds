use std::collections::BTreeMap;

use crosswinds_protocol::{RoomMode, TEAM_SIZE, matchmaking::QueueEntry};
use serde::{Deserialize, Serialize};
use skillratings::weng_lin::{WengLinConfig, WengLinRating, expected_score_two_teams};
use uuid::Uuid;

use crate::{
    ratings::{self, MATCH_SIZE, RoleRating},
    teammates::{History, TeamEffect},
};

const ROLE_SHORTLIST: usize = 4;
const CANDIDATE_LIMIT: usize = 20;
const COHORT_LIMIT: usize = 64;
const VISIT_LIMIT: usize = 4096;
const ESTABLISHED_GAMES: i64 = 8;
const RELAX_LIMITS_AFTER_SECONDS: i64 = 180;

#[derive(Clone, Copy, Default)]
pub struct QualityLimits {
    pub win_odds_gap: Option<f64>,
    pub role_rating_gap: Option<f64>,
}

#[derive(Default)]
pub struct SearchStats {
    pub budget_hits: u64,
    pub quality_rejections: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Player {
    pub id: Uuid,
    pub rating: f64,
    pub uncertainty: f64,
    pub entry: QueueEntry,
    #[serde(default)]
    pub locked_role: Option<u8>,
    /// Historical ticket exports can omit this field.
    #[serde(default)]
    pub role_ratings: [Option<RoleRating>; TEAM_SIZE],
    #[serde(default)]
    pub autofill_protected: bool,
}

impl Player {
    pub fn rating(&self) -> WengLinRating {
        WengLinRating {
            rating: self.rating,
            uncertainty: self.uncertainty,
        }
    }

    fn provisional(&self) -> bool {
        self.role_ratings
            .iter()
            .flatten()
            .map(|role| role.games)
            .sum::<i64>()
            < ESTABLISHED_GAMES
            || self.uncertainty >= WengLinRating::new().uncertainty * 0.75
    }

    fn role_established(&self, role: usize) -> bool {
        self.role_ratings[role].is_some_and(|rating| {
            rating.games >= ESTABLISHED_GAMES
                && rating.uncertainty < WengLinRating::new().uncertainty
        })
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
    pub mode: RoomMode,
    pub tickets: Vec<Uuid>,
    pub region: String,
    pub seats: [Uuid; MATCH_SIZE],
    pub tide_win_odds: f64,
    pub max_ping_ms: u16,
    pub primary_roles: usize,
    pub secondary_roles: usize,
    pub autofill_by_team: [usize; 2],
    pub autofill_role_mismatches: usize,
    pub provisional_by_team: [usize; 2],
    pub waits_secs: [i64; MATCH_SIZE],
    #[serde(skip)]
    score: f64,
}

/// Try the oldest ticket first. Move on when its party, skill window or regions
/// cannot produce a match, so a single incompatible ticket cannot stop the queue.
pub fn find(tickets: &[Ticket], now: i64) -> Option<Pairing> {
    find_with_history(tickets, now, &History::default())
}

pub fn find_with_history(tickets: &[Ticket], now: i64, history: &History) -> Option<Pairing> {
    find_with_limits(tickets, now, history, QualityLimits::default()).0
}

pub fn find_with_limits(
    tickets: &[Ticket],
    now: i64,
    history: &History,
    limits: QualityLimits,
) -> (Option<Pairing>, SearchStats) {
    find_match(tickets, now, Some(history), limits)
}

pub fn find_overall(tickets: &[Ticket], now: i64) -> Option<Pairing> {
    find_match(tickets, now, None, QualityLimits::default()).0
}

fn find_match(
    tickets: &[Ticket],
    now: i64,
    history: Option<&History>,
    limits: QualityLimits,
) -> (Option<Pairing>, SearchStats) {
    let mut stats = SearchStats::default();
    let role_aware = history.is_some();
    let mut ordered: Vec<_> = tickets
        .iter()
        .filter(|ticket| {
            (1..=TEAM_SIZE).contains(&ticket.players.len())
                && ticket
                    .players
                    .iter()
                    .all(|player| player.entry.mode == ticket.players[0].entry.mode)
        })
        .map(|ticket| {
            (
                ticket,
                skill_range(
                    ticket,
                    role_aware && ticket.players[0].entry.mode != RoomMode::Arena,
                ),
            )
        })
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
            .filter(|candidate| candidate.players[0].entry.mode == oldest.players[0].entry.mode)
            .filter(|candidate| compatible_region(&[oldest, candidate]).is_some())
            .collect();
        if role_aware {
            nearby = shortlist_candidates(oldest, &nearby);
        } else {
            nearby.truncate(CANDIDATE_LIMIT);
        }
        let mut search = CohortSearch {
            now,
            history,
            limits: limits.after_wait(age),
            stats: &mut stats,
            examined: 0,
            visits: 0,
            best: None,
        };
        let mut packing = [[false; TEAM_SIZE + 1]; TEAM_SIZE + 1];
        packing[oldest.players.len()][0] = true;
        search.visit(&nearby, &mut vec![oldest], oldest.players.len(), packing);
        search.stats.budget_hits += u64::from(search.exhausted());
        if search.best.is_some() {
            return (search.best, stats);
        }
    }
    (None, stats)
}

type TeamPacking = [[bool; TEAM_SIZE + 1]; TEAM_SIZE + 1];

fn add_party(packing: TeamPacking, size: usize) -> TeamPacking {
    std::array::from_fn(|tide| {
        std::array::from_fn(|gale| {
            (tide >= size && packing[tide - size][gale])
                || (gale >= size && packing[tide][gale - size])
        })
    })
}

fn role_supply(ticket: &Ticket) -> [u8; TEAM_SIZE] {
    let mut supply = [0; TEAM_SIZE];
    for player in &ticket.players {
        for role in 1..=TEAM_SIZE as u8 {
            let units = if player.entry.primary == Some(role) {
                3
            } else if player.entry.secondary == Some(role) {
                2
            } else if player.entry.primary.is_none() && player.entry.secondary.is_none() {
                1
            } else {
                0
            };
            supply[usize::from(role - 1)] += units;
        }
    }
    supply
}

fn shortlist_candidates<'a>(oldest: &Ticket, nearby: &[&'a Ticket]) -> Vec<&'a Ticket> {
    if nearby.len() <= CANDIDATE_LIMIT {
        return nearby.to_vec();
    }
    // Keep several of the oldest neighbors, then add role and region coverage.
    // Tie breaking follows the original queue order.
    const OLDEST_NEIGHBORS: usize = 4;
    let mut candidates: Vec<_> = nearby
        .iter()
        .copied()
        .map(|ticket| {
            let (_, ping) = compatible_region(&[oldest, ticket]).expect("compatible neighbors");
            (ticket, role_supply(ticket), i32::from(ping))
        })
        .collect();
    let mut supply = role_supply(oldest);
    let mut shortlist = Vec::with_capacity(CANDIDATE_LIMIT);
    for slot in 0..CANDIDATE_LIMIT {
        let index = if slot < OLDEST_NEIGHBORS {
            0
        } else {
            candidates
                .iter()
                .enumerate()
                .min_by_key(|(index, (ticket, roles, ping))| {
                    let added: i32 = supply
                        .iter()
                        .zip(roles)
                        .map(|(&have, &add)| i32::from(add.min(6u8.saturating_sub(have))))
                        .sum();
                    let size = ticket.players.len();
                    let fits =
                        size == oldest.players.len() || size + oldest.players.len() == TEAM_SIZE;
                    (ping - 18 * added - 15 * i32::from(fits), *index)
                })
                .expect("shortlist fits candidate pool")
                .0
        };
        let (ticket, roles, _) = candidates.remove(index);
        for (have, add) in supply.iter_mut().zip(roles) {
            *have = have.saturating_add(add);
        }
        shortlist.push(ticket);
    }
    shortlist
}

struct CohortSearch<'a> {
    now: i64,
    history: Option<&'a History>,
    limits: QualityLimits,
    stats: &'a mut SearchStats,
    examined: usize,
    visits: usize,
    best: Option<Pairing>,
}

impl CohortSearch<'_> {
    fn exhausted(&self) -> bool {
        self.examined >= COHORT_LIMIT || self.visits >= VISIT_LIMIT
    }

    fn visit<'a>(
        &mut self,
        remaining: &[&'a Ticket],
        cohort: &mut Vec<&'a Ticket>,
        count: usize,
        packing: TeamPacking,
    ) {
        if self.exhausted() {
            return;
        }
        self.visits += 1;
        if count == MATCH_SIZE {
            self.examined += 1;
            if let Some(candidate) =
                balance(cohort, self.now, self.history, self.limits, self.stats)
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
                let packing = add_party(packing, ticket.players.len());
                if self.history.is_some() && !packing.iter().flatten().any(|&fits| fits) {
                    continue;
                }
                cohort.push(ticket);
                if compatible_region(cohort).is_some() {
                    self.visit(&remaining[index + 1..], cohort, count, packing);
                }
                cohort.pop();
                if self.exhausted() {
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
    established: [bool; TEAM_SIZE],
    provisional: bool,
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
            established: std::array::from_fn(|role| player.role_established(role)),
            provisional: player.provisional(),
        }
    }
}

#[derive(Clone, Copy)]
struct Roles<'a> {
    seats: [&'a Candidate<'a>; TEAM_SIZE],
    preference_cost: f64,
    primary: usize,
    secondary: usize,
    autofill: [bool; TEAM_SIZE],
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

fn roles<'a>(team: &[&'a Candidate<'a>], shortlist: bool, protect: bool) -> Vec<Roles<'a>> {
    let mut team: [&Candidate<'a>; TEAM_SIZE] = team.try_into().expect("five players per team");
    team.sort_by(|left, right| {
        left.player
            .rating
            .total_cmp(&right.player.rating)
            .then_with(|| left.player.id.cmp(&right.player.id))
    });
    let mut preferred = role_score(team, protect);
    let mut alternatives = Vec::with_capacity(ROLE_SHORTLIST);
    permutations(&mut team, 0, &mut |seats| {
        let candidate = role_score(*seats, protect);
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

fn role_score<'a>(seats: [&'a Candidate<'a>; TEAM_SIZE], protect: bool) -> Roles<'a> {
    let mut preference_cost = 0.0;
    let mut primary = 0;
    let mut secondary = 0;
    let mut autofill = [false; TEAM_SIZE];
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
        if protect
            && member.player.autofill_protected
            && entry.primary.is_some()
            && entry.primary != Some(role)
        {
            preference_cost += 6.0;
        }
        match (entry.primary == Some(role), entry.secondary == Some(role)) {
            (true, _) => primary += 1,
            (_, true) => {
                secondary += 1;
                preference_cost += 1.0 + (1.0 - member.age as f64 / 120.0).clamp(0.0, 1.0) * 3.0;
            }
            _ => {
                autofill[index] = true;
                preference_cost += 7.0 + (1.0 - member.age as f64 / 180.0).clamp(0.0, 1.0) * 8.0;
            }
        }
    }
    Roles {
        seats,
        preference_cost,
        primary,
        secondary,
        autofill,
    }
}

impl QualityLimits {
    fn after_wait(self, seconds: i64) -> Self {
        if seconds >= RELAX_LIMITS_AFTER_SECONDS {
            return Self::default();
        }
        let progress = seconds as f64 / RELAX_LIMITS_AFTER_SECONDS as f64;
        Self {
            win_odds_gap: self.win_odds_gap.map(|gap| gap + progress * (0.5 - gap)),
            role_rating_gap: self.role_rating_gap.map(|gap| gap * (1.0 + 2.0 * progress)),
        }
    }

    fn rejects(self, odds: f64, tide: &Roles<'_>, gale: &Roles<'_>) -> bool {
        let established =
            |role: usize| tide.seats[role].established[role] && gale.seats[role].established[role];
        if self
            .win_odds_gap
            .is_some_and(|max| (odds - 0.5).abs() > max)
            && (0..TEAM_SIZE).all(established)
        {
            return true;
        }
        self.role_rating_gap.is_some_and(|max| {
            (0..TEAM_SIZE).any(|role| {
                established(role)
                    && (tide.seats[role].ratings[role].rating
                        - gale.seats[role].ratings[role].rating)
                        .abs()
                        > max
            })
        })
    }
}

fn balance(
    tickets: &[&Ticket],
    now: i64,
    history: Option<&History>,
    limits: QualityLimits,
    stats: &mut SearchStats,
) -> Option<Pairing> {
    let history = history.filter(|_| tickets[0].players[0].entry.mode != RoomMode::Arena);
    let role_aware = history.is_some();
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
        && candidates.iter().flatten().any(|seat| {
            seat.player.entry.primary.is_some()
                || seat.player.entry.secondary.is_some()
                || seat.player.role_ratings.iter().any(Option::is_some)
        });
    let mut best: Option<Pairing> = None;
    for mask in 0..(1 << (tickets.len() - 1)) {
        let mut teams: [Vec<&Candidate<'_>>; 2] =
            std::array::from_fn(|_| Vec::with_capacity(TEAM_SIZE));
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
        let effects = teams.each_ref().map(|team| {
            history.map_or(TeamEffect::default(), |history| {
                history.team(std::array::from_fn(|i| team[i].player.id))
            })
        });
        let tide_choices = roles(&teams[0], shortlist, role_aware)
            .into_iter()
            .filter(|choice| choice.preference_cost.is_finite());
        let gale_choices = roles(&teams[1], shortlist, role_aware)
            .into_iter()
            .filter(|choice| choice.preference_cost.is_finite())
            .collect::<Vec<_>>();
        let provisional = teams
            .each_ref()
            .map(|team| team.iter().filter(|seat| seat.provisional).count());
        let premade_gap: i32 = (2..=TEAM_SIZE)
            .map(|size| (party_sizes[0][size] - party_sizes[1][size]).abs() * size as i32)
            .sum();
        let fixed_cost = f64::from(premade_gap) * 2.0 + f64::from(max_ping_ms) / 15.0;
        for tide in tide_choices {
            let tide_ratings = tide.ratings();
            for gale in &gale_choices {
                let (tide_win_odds, mirrored_gaps) = quality(tide_ratings, gale.ratings(), effects);
                if limits.rejects(tide_win_odds, &tide, gale) {
                    stats.quality_rejections += 1;
                    continue;
                }
                let autofill = [tide.autofill, gale.autofill]
                    .map(|roles| roles.into_iter().filter(|&filled| filled).count());
                let mismatches = tide
                    .autofill
                    .iter()
                    .zip(gale.autofill)
                    .filter(|(left, right)| **left != *right)
                    .count();
                let parity_cost = if role_aware {
                    2.0 * mismatches as f64
                        + 2.0 * autofill[0].abs_diff(autofill[1]) as f64
                        + 4.0 * provisional[0].abs_diff(provisional[1]) as f64
                } else {
                    0.0
                };
                let score = (tide_win_odds - 0.5).abs() * 95.0
                    + parity_cost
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
                        mode: tickets[0].players[0].entry.mode,
                        tickets: tickets.iter().map(|ticket| ticket.id).collect(),
                        region: region.clone(),
                        seats: seats.map(|seat| seat.player.id),
                        tide_win_odds,
                        max_ping_ms,
                        primary_roles: tide.primary + gale.primary,
                        secondary_roles: tide.secondary + gale.secondary,
                        autofill_by_team: autofill,
                        autofill_role_mismatches: mismatches,
                        provisional_by_team: provisional,
                        waits_secs: seats.map(|seat| seat.age),
                        score,
                    });
                }
            }
        }
    }
    best
}

fn quality(
    tide: [WengLinRating; TEAM_SIZE],
    gale: [WengLinRating; TEAM_SIZE],
    effects: [TeamEffect; 2],
) -> (f64, f64) {
    let (odds, _) = expected_score_two_teams(
        &effects[0].adjust(tide),
        &effects[1].adjust(gale),
        &WengLinConfig::default(),
    );
    let mirrored_gaps = tide
        .iter()
        .zip(gale)
        .map(|(a, b)| (a.rating - b.rating).abs())
        .sum();
    (odds, mirrored_gaps)
}

pub fn role_quality(pair: &Pairing, tickets: &[Ticket]) -> (f64, f64) {
    quality_with_history(pair, tickets, &History::default())
}

/// Evaluate either policy's assignment using the same roles and teammate history.
pub fn quality_with_history(pair: &Pairing, tickets: &[Ticket], history: &History) -> (f64, f64) {
    let quality = quality_details(pair, tickets, history);
    (quality.odds, quality.total_role_gap)
}

pub struct QualityDetails {
    pub odds: f64,
    pub total_role_gap: f64,
    pub worst_role_gap: f64,
    pub established_role_pairs: usize,
    pub worst_established_role_gap: Option<f64>,
}

pub fn quality_details(pair: &Pairing, tickets: &[Ticket], history: &History) -> QualityDetails {
    let players: BTreeMap<_, _> = tickets
        .iter()
        .flat_map(|ticket| &ticket.players)
        .map(|player| (player.id, player))
        .collect();
    let ids = [
        std::array::from_fn(|i| pair.seats[i]),
        std::array::from_fn(|i| pair.seats[TEAM_SIZE + i]),
    ];
    let [tide, gale] =
        ids.map(|team| std::array::from_fn(|i| players[&team[i]].rating_for(i, true)));
    let (odds, total_role_gap) = quality(tide, gale, ids.map(|team| history.team(team)));
    let mut details = QualityDetails {
        odds,
        total_role_gap,
        worst_role_gap: 0.0,
        established_role_pairs: 0,
        worst_established_role_gap: None,
    };
    for role in 0..TEAM_SIZE {
        let gap = (tide[role].rating - gale[role].rating).abs();
        details.worst_role_gap = details.worst_role_gap.max(gap);
        if ids
            .iter()
            .all(|team| players[&team[role]].role_established(role))
        {
            details.established_role_pairs += 1;
            details.worst_established_role_gap = Some(
                details
                    .worst_established_role_gap
                    .map_or(gap, |worst| worst.max(gap)),
            );
        }
    }
    details
}

pub fn history_gap(pair: &Pairing, history: &History) -> f64 {
    let [tide, gale] = [0, TEAM_SIZE].map(|first| {
        history
            .team(std::array::from_fn(|i| pair.seats[first + i]))
            .bonus
    });
    (tide - gale).abs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learned_teammates_change_how_solo_tickets_are_split() {
        let tickets: Vec<_> = (0..MATCH_SIZE)
            .map(|i| Ticket {
                id: Uuid::from_u128(100 + i as u128),
                queued_at: 0,
                players: vec![Player {
                    id: Uuid::from_u128(1 + i as u128),
                    rating: 25.0,
                    uncertainty: 25.0 / 3.0,
                    locked_role: None,
                    role_ratings: [None; TEAM_SIZE],
                    autofill_protected: false,
                    entry: QueueEntry {
                        primary: Some((i % TEAM_SIZE + 1) as u8),
                        max_ping_ms: 90,
                        region_ping_ms: BTreeMap::from([("near".into(), 30)]),
                        ..QueueEntry::default()
                    },
                }],
            })
            .collect();
        let baseline = find(&tickets, 0).unwrap();
        let recurring = baseline.seats[..TEAM_SIZE].try_into().unwrap();
        let mut history = History::default();
        for _ in 0..30 {
            history.observe(recurring, 0.4);
        }
        let (baseline_odds, baseline_gap) = quality_with_history(&baseline, &tickets, &history);
        assert!(baseline_odds > 0.6);

        let balanced = find_with_history(&tickets, 0, &history).unwrap();
        let (balanced_odds, balanced_gap) = quality_with_history(&balanced, &tickets, &history);
        assert_ne!(baseline.seats, balanced.seats);
        assert!((balanced_odds - 0.5).abs() < (baseline_odds - 0.5).abs());
        assert_eq!(balanced.primary_roles, MATCH_SIZE);
        assert_eq!(balanced_gap, baseline_gap);
    }
}
