use crosswinds_protocol::{
    DraftStage, HeroPick, MatchId, PlayerId, RoomMode, RoomPhase, RoomProfiles, RoomRoster,
    RoomRules, Seat, SeatPickState, ServerTick, SwapOffer, TEAM_SIZE, Team,
};
use crosswinds_sim::{MATCH_TICK_HZ, TeamRole};

pub use crosswinds_protocol::{DraftError, SwapError};

pub const SEAT_COUNT: usize = TEAM_SIZE * 2;
const START_LEAD_TICKS: u64 = 60;

/// Default simultaneous unique-per-team draft duration (45 seconds at 60 Hz).
pub const DEFAULT_DRAFT_DURATION_TICKS: u64 = 45 * MATCH_TICK_HZ as u64;
/// Default post-lock finalization grace period allowing teammate hero swaps (10 seconds at 60 Hz).
pub const DEFAULT_FINALIZATION_TICKS: u64 = 10 * MATCH_TICK_HZ as u64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Transition {
    DraftFinalization,
    Load(MatchId),
    Scheduled(MatchId),
    Start(MatchId),
    CancelLoad(MatchId),
    Reset,
}

/// Summary captured whenever a draft pick stage finishes so telemetry can record bounded metrics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DraftSummary {
    pub duration_ticks: u64,
    pub hover_auto_picks: u8,
    pub fallback_auto_picks: u8,
    pub timed_out: bool,
}

impl DraftSummary {
    pub const fn total_auto_picks(self) -> u8 {
        self.hover_auto_picks + self.fallback_auto_picks
    }
}

pub trait DraftPolicy: Send + Sync {
    fn initial_stage(&self) -> Option<DraftStage>;
    fn draft_duration_ticks(&self) -> u64;
    fn finalization_duration_ticks(&self) -> u64 {
        DEFAULT_FINALIZATION_TICKS
    }
    fn validate_lock(
        &self,
        roster: &RoomRoster,
        player: PlayerId,
        hero: HeroPick,
    ) -> Result<(), DraftError>;

    /// Validates whether `player` may hover `hero`. Defaults to `validate_lock` so custom
    /// ban and uniqueness policies apply consistently to hovers as well as locks.
    fn validate_hover(
        &self,
        roster: &RoomRoster,
        player: PlayerId,
        hero: HeroPick,
    ) -> Result<(), DraftError> {
        self.validate_lock(roster, player, hero)
    }

    /// Deterministic fallback hero selection when the draft clock expires.
    fn fallback_pick(&self, roster: &RoomRoster, player: PlayerId) -> HeroPick;
}

/// Unrestricted simultaneous blind-pick policy used by `RoomMode::Arena`.
#[derive(Clone, Copy, Debug, Default)]
pub struct BlindPickPolicy;

impl DraftPolicy for BlindPickPolicy {
    fn initial_stage(&self) -> Option<DraftStage> {
        None
    }

    fn draft_duration_ticks(&self) -> u64 {
        0
    }

    fn finalization_duration_ticks(&self) -> u64 {
        0
    }

    fn validate_lock(
        &self,
        roster: &RoomRoster,
        player: PlayerId,
        hero: HeroPick,
    ) -> Result<(), DraftError> {
        match roster.phase {
            RoomPhase::ReadyUp => {}
            RoomPhase::Draft { bans, .. } => {
                if bans.contains(&Some(hero)) {
                    return Err(DraftError::HeroBanned(hero));
                }
            }
            _ => return Err(DraftError::WrongPhase),
        }
        let Some(seat) = roster.seats.get(usize::from(player.0)) else {
            return Err(DraftError::SeatNotConnected);
        };
        if !seat.connected {
            return Err(DraftError::SeatNotConnected);
        }
        Ok(())
    }

    fn fallback_pick(&self, roster: &RoomRoster, player: PlayerId) -> HeroPick {
        let bans = draft_bans(roster.phase);
        if let Some(hero) = roster
            .seats
            .get(usize::from(player.0))
            .and_then(Seat::hero)
            .filter(|hero| !bans.contains(&Some(*hero)))
        {
            return hero;
        }
        let preferred = preferred_hero_for_player(player);
        if !bans.contains(&Some(preferred)) {
            return preferred;
        }
        HeroPick::ALL
            .into_iter()
            .find(|hero| !bans.contains(&Some(*hero)))
            .unwrap_or(preferred)
    }
}

/// Unique-per-team draft policy used by `RoomMode::Campaign` and `RoomMode::Coop`.
#[derive(Clone, Copy, Debug)]
pub struct UniqueTeamDraftPolicy {
    draft_duration_ticks: u64,
    finalization_duration_ticks: u64,
}

impl Default for UniqueTeamDraftPolicy {
    fn default() -> Self {
        Self {
            draft_duration_ticks: DEFAULT_DRAFT_DURATION_TICKS,
            finalization_duration_ticks: DEFAULT_FINALIZATION_TICKS,
        }
    }
}

impl UniqueTeamDraftPolicy {
    pub const fn new(draft_duration_ticks: u64, finalization_duration_ticks: u64) -> Self {
        Self {
            draft_duration_ticks,
            finalization_duration_ticks,
        }
    }
}

impl DraftPolicy for UniqueTeamDraftPolicy {
    fn initial_stage(&self) -> Option<DraftStage> {
        Some(DraftStage::TeamUniquePick)
    }

    fn draft_duration_ticks(&self) -> u64 {
        self.draft_duration_ticks
    }

    fn finalization_duration_ticks(&self) -> u64 {
        self.finalization_duration_ticks
    }

    fn validate_lock(
        &self,
        roster: &RoomRoster,
        player: PlayerId,
        hero: HeroPick,
    ) -> Result<(), DraftError> {
        let RoomPhase::Draft {
            stage: DraftStage::TeamUniquePick,
            bans,
            ..
        } = roster.phase
        else {
            return Err(DraftError::WrongPhase);
        };
        let Some(seat) = roster.seats.get(usize::from(player.0)) else {
            return Err(DraftError::SeatNotConnected);
        };
        if !seat.connected {
            return Err(DraftError::SeatNotConnected);
        }
        if seat.is_locked() {
            return Err(DraftError::AlreadyLocked);
        }
        if bans.contains(&Some(hero)) {
            return Err(DraftError::HeroBanned(hero));
        }
        if team_has_locked(roster, seat.team, Some(player), hero) {
            return Err(DraftError::DuplicateOnTeam(hero));
        }
        Ok(())
    }

    fn fallback_pick(&self, roster: &RoomRoster, player: PlayerId) -> HeroPick {
        let bans = draft_bans(roster.phase);
        let team = roster
            .seats
            .get(usize::from(player.0))
            .map_or(Team::Tide, |seat| seat.team);
        let available = |hero: HeroPick| {
            !bans.contains(&Some(hero)) && !team_has_locked(roster, team, Some(player), hero)
        };
        let preferred = preferred_hero_for_player(player);
        if available(preferred) {
            return preferred;
        }
        HeroPick::ALL
            .into_iter()
            .find(|&hero| available(hero))
            .unwrap_or(preferred)
    }
}

pub fn policy_for_mode(mode: RoomMode) -> Box<dyn DraftPolicy> {
    match mode {
        RoomMode::Arena => Box::new(BlindPickPolicy),
        RoomMode::Campaign | RoomMode::Coop => Box::new(UniqueTeamDraftPolicy::default()),
    }
}

pub const fn preferred_hero_for_role(role: TeamRole) -> HeroPick {
    match role {
        TeamRole::Top => HeroPick::Brann,
        TeamRole::Jungler => HeroPick::Kestral,
        TeamRole::Mid => HeroPick::Ione,
        TeamRole::Support => HeroPick::Pip,
        TeamRole::Adc => HeroPick::Sable,
    }
}

fn preferred_hero_for_player(player: PlayerId) -> HeroPick {
    crosswinds_sim::HeroInstanceId(player.0)
        .team_role()
        .map_or(HeroPick::Brann, |(_, role)| preferred_hero_for_role(role))
}

const fn draft_bans(phase: RoomPhase) -> [Option<HeroPick>; 4] {
    match phase {
        RoomPhase::Draft { bans, .. } => bans,
        _ => [None; 4],
    }
}

fn team_has_locked(
    roster: &RoomRoster,
    team: Team,
    exclude: Option<PlayerId>,
    hero: HeroPick,
) -> bool {
    roster.seats.iter().any(|other| {
        other.team == team
            && Some(other.player) != exclude
            && other.pick == SeatPickState::Locked(hero)
    })
}

pub struct Lobby {
    roster: RoomRoster,
    policy: Box<dyn DraftPolicy>,
    next_match_id: u64,
    load_timeout_ticks: u64,
    load_deadline: ServerTick,
    draft_clock_active: bool,
    draft_started_tick: Option<ServerTick>,
    last_draft_summary: Option<DraftSummary>,
    returned: [bool; SEAT_COUNT],
    permanent_bots: [bool; SEAT_COUNT],
}

impl Lobby {
    pub fn new(load_timeout_ticks: u64) -> Self {
        let rules = RoomRules::default();
        let policy = policy_for_mode(rules.mode);
        let phase = initial_phase(policy.as_ref(), 0);
        Self {
            roster: RoomRoster {
                phase,
                rules,
                profiles: RoomProfiles::default(),
                seats: std::array::from_fn(|i| Seat {
                    player: PlayerId(i as u8),
                    team: crosswinds_sim::HeroInstanceId(i as u8)
                        .team_role()
                        .expect("valid Campaign seat")
                        .0
                        .into(),
                    connected: false,
                    pick: SeatPickState::Unpicked,
                    ready: false,
                    loaded: false,
                    bot: false,
                }),
                server_tick: 0,
                pending_swaps: Vec::new(),
            },
            policy,
            next_match_id: 1,
            load_timeout_ticks,
            load_deadline: 0,
            draft_clock_active: false,
            draft_started_tick: None,
            last_draft_summary: None,
            returned: [false; SEAT_COUNT],
            permanent_bots: [false; SEAT_COUNT],
        }
    }

    pub fn roster(&self) -> &RoomRoster {
        &self.roster
    }

    /// Returns a viewer-scoped roster that keeps enemy draft picks and enemy swap offers hidden
    /// during `RoomPhase::Draft` while exposing full allied team hovers/locks and roles.
    pub fn roster_for(&self, viewer: PlayerId) -> RoomRoster {
        let mut view = self.roster.clone();
        if matches!(view.phase, RoomPhase::Draft { .. }) {
            let viewer_team = view.seats.get(usize::from(viewer.0)).map(|seat| seat.team);
            for seat in &mut view.seats {
                if Some(seat.team) != viewer_team {
                    let locked = seat.is_locked();
                    seat.pick = SeatPickState::Unpicked;
                    seat.ready = locked;
                }
            }
            view.pending_swaps.retain(|offer| {
                view.seats
                    .get(usize::from(offer.from.0))
                    .map(|seat| seat.team)
                    == viewer_team
            });
        }
        view
    }

    /// Returns the authoritative roster for spectators, keeping locked heroes aligned.
    pub fn roster_for_spectator(&self) -> RoomRoster {
        self.roster.clone()
    }

    pub fn take_draft_summary(&mut self) -> Option<DraftSummary> {
        self.last_draft_summary.take()
    }

    /// Returns whether the draft countdown clock is actively running (all non-bot seats connected).
    pub fn draft_clock_active(&self) -> bool {
        self.draft_clock_active
    }

    pub fn sync_tick(&mut self, now: ServerTick) {
        self.roster.server_tick = now;
        if !self.draft_clock_active
            && let RoomPhase::Draft { deadline_tick, .. } = &mut self.roster.phase
        {
            *deadline_tick = now + self.policy.draft_duration_ticks();
        }
    }

    pub fn with_rules(mut self, rules: RoomRules) -> Self {
        self.roster.rules = rules;
        self.policy = policy_for_mode(rules.mode);
        self.reset();
        self
    }

    pub fn with_policy(mut self, policy: Box<dyn DraftPolicy>) -> Self {
        self.policy = policy;
        self.reset();
        self
    }

    pub(crate) fn with_profiles(mut self, profiles: RoomProfiles) -> Self {
        self.roster.profiles = profiles;
        self
    }

    pub fn with_bots(mut self, bots: [bool; SEAT_COUNT]) -> Self {
        self.permanent_bots = bots;
        for (index, seat) in self.roster.seats.iter_mut().enumerate() {
            seat.bot = bots[index];
        }
        self.assign_bot_heroes();
        self
    }

    pub fn connect(&mut self, player: PlayerId) -> bool {
        let Some(seat) = self.roster.seats.get_mut(usize::from(player.0)) else {
            return false;
        };
        if seat.connected || seat.bot {
            return false;
        }
        seat.connected = true;
        if !self.draft_clock_active
            && self.all_humans_connected()
            && let RoomPhase::Draft { deadline_tick, .. } = &mut self.roster.phase
        {
            self.draft_clock_active = true;
            self.draft_started_tick = Some(self.roster.server_tick);
            *deadline_tick = self.roster.server_tick + self.policy.draft_duration_ticks();
        }
        true
    }

    pub fn disconnect(&mut self, player: PlayerId) -> Option<Transition> {
        let seat = self.connected_seat(player)?;
        seat.connected = false;
        seat.ready = false;
        seat.loaded = false;
        self.clear_swaps_for(player);
        match self.roster.phase {
            RoomPhase::Loading { match_id } | RoomPhase::Scheduled { match_id, .. } => {
                self.reset();
                Some(Transition::CancelLoad(match_id))
            }
            RoomPhase::Results { .. } => self.reset_if_returned(),
            RoomPhase::Draft { stage, bans, .. } => {
                if !self.any_human_connected() {
                    self.draft_clock_active = false;
                    self.draft_started_tick = None;
                    if stage == DraftStage::TeamUniquePick {
                        self.roster.phase = RoomPhase::Draft {
                            stage,
                            deadline_tick: self.roster.server_tick
                                + self.policy.draft_duration_ticks(),
                            bans,
                        };
                    }
                }
                None
            }
            // During Draft we preserve the seat's hover/lock so reconnect restores draft state.
            RoomPhase::ReadyUp | RoomPhase::Playing { .. } => None,
        }
    }

    /// Sets a hero pick in `ReadyUp` (Arena blind pick) or hovers a hero in `Draft`.
    pub fn pick(&mut self, player: PlayerId, hero: HeroPick) -> bool {
        match self.roster.phase {
            RoomPhase::ReadyUp => {
                let Some(seat) = self.connected_seat(player) else {
                    return false;
                };
                seat.pick = SeatPickState::Hovered(hero);
                seat.ready = false;
                true
            }
            RoomPhase::Draft { .. } => self.hover_hero(player, hero).is_ok(),
            _ => false,
        }
    }

    /// Updates a player's visible allied hover without locking it in.
    pub fn hover_hero(&mut self, player: PlayerId, hero: HeroPick) -> Result<(), DraftError> {
        self.policy.validate_hover(&self.roster, player, hero)?;
        let slot = usize::from(player.0);
        self.roster.seats[slot].pick = SeatPickState::Hovered(hero);
        if self.roster.phase == RoomPhase::ReadyUp {
            self.roster.seats[slot].ready = false;
        }
        Ok(())
    }

    /// Atomically validates and locks a player's hero according to the active `DraftPolicy`.
    pub fn lock_hero(
        &mut self,
        player: PlayerId,
        hero: HeroPick,
        now: ServerTick,
    ) -> Result<Option<Transition>, DraftError> {
        self.roster.server_tick = now;
        self.policy.validate_lock(&self.roster, player, hero)?;
        let slot = usize::from(player.0);
        self.roster.seats[slot].pick = SeatPickState::Locked(hero);
        match self.roster.phase {
            RoomPhase::ReadyUp => {
                self.roster.seats[slot].ready = false;
                Ok(None)
            }
            RoomPhase::Draft {
                stage: DraftStage::TeamUniquePick,
                ..
            } => {
                self.roster.seats[slot].ready = false;
                if self.all_seats_locked() {
                    Ok(Some(self.finish_pick_stage(now, 0, 0, false)))
                } else {
                    Ok(None)
                }
            }
            _ => Err(DraftError::WrongPhase),
        }
    }

    /// Requests a locked-hero swap with a connected teammate during draft or finalization.
    pub fn request_swap(&mut self, from: PlayerId, target: PlayerId) -> Result<(), SwapError> {
        self.validate_swap_pair(from, target)?;
        self.roster.pending_swaps.retain(|offer| offer.from != from);
        self.roster.pending_swaps.push(SwapOffer { from, target });
        Ok(())
    }

    /// Accepts a pending swap offer from a teammate and atomically exchanges their locked heroes.
    pub fn accept_swap(&mut self, accepter: PlayerId, from: PlayerId) -> Result<(), SwapError> {
        self.validate_swap_pair(from, accepter)?;
        let exists = self
            .roster
            .pending_swaps
            .iter()
            .any(|offer| offer.from == from && offer.target == accepter);
        if !exists {
            return Err(SwapError::NoPendingOffer);
        }
        let from_idx = usize::from(from.0);
        let accepter_idx = usize::from(accepter.0);
        let from_pick = self.roster.seats[from_idx].pick;
        let accepter_pick = self.roster.seats[accepter_idx].pick;
        self.roster.seats[from_idx].pick = accepter_pick;
        self.roster.seats[accepter_idx].pick = from_pick;
        self.roster.seats[from_idx].ready = false;
        self.roster.seats[accepter_idx].ready = false;
        self.clear_swaps_for(from);
        self.clear_swaps_for(accepter);
        Ok(())
    }

    pub fn ready(&mut self, player: PlayerId, ready: bool, now: ServerTick) -> Option<Transition> {
        self.roster.server_tick = now;
        match self.roster.phase {
            RoomPhase::ReadyUp => {
                let seat = self.connected_seat(player)?;
                seat.ready = ready && seat.hero().is_some();
                if !self
                    .roster
                    .seats
                    .iter()
                    .all(|seat| seat.bot || (seat.connected && seat.ready))
                {
                    return None;
                }
                for seat in &mut self.roster.seats {
                    if let SeatPickState::Hovered(hero) = seat.pick {
                        seat.pick = SeatPickState::Locked(hero);
                    }
                }
                Some(self.enter_loading(now))
            }
            RoomPhase::Draft {
                stage: DraftStage::Finalization,
                ..
            } => {
                let seat = self.connected_seat(player)?;
                seat.ready = ready && seat.is_locked();
                if self
                    .roster
                    .seats
                    .iter()
                    .all(|seat| seat.bot || (seat.connected && seat.ready))
                {
                    Some(self.enter_loading(now))
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    pub fn loaded(
        &mut self,
        player: PlayerId,
        match_id: MatchId,
        now: ServerTick,
    ) -> Option<Transition> {
        self.roster.server_tick = now;
        if self.roster.phase != (RoomPhase::Loading { match_id }) || now >= self.load_deadline {
            return None;
        }
        self.connected_seat(player)?.loaded = true;
        if !self.roster.seats.iter().all(|seat| seat.bot || seat.loaded) {
            return None;
        }
        self.roster.phase = RoomPhase::Scheduled {
            match_id,
            start_tick: now + START_LEAD_TICKS,
        };
        Some(Transition::Scheduled(match_id))
    }

    pub fn tick(&mut self, now: ServerTick) -> Option<Transition> {
        self.roster.server_tick = now;
        match self.roster.phase {
            RoomPhase::Draft {
                stage: DraftStage::TeamUniquePick,
                deadline_tick,
                bans,
            } => {
                if self.all_seats_locked() {
                    return Some(self.finish_pick_stage(now, 0, 0, false));
                }
                if !self.draft_clock_active {
                    self.roster.phase = RoomPhase::Draft {
                        stage: DraftStage::TeamUniquePick,
                        deadline_tick: now + self.policy.draft_duration_ticks(),
                        bans,
                    };
                    return None;
                }
                if now < deadline_tick {
                    return None;
                }
                if !self.any_human_connected() {
                    self.draft_clock_active = false;
                    self.draft_started_tick = None;
                    self.roster.phase = RoomPhase::Draft {
                        stage: DraftStage::TeamUniquePick,
                        deadline_tick: now + self.policy.draft_duration_ticks(),
                        bans,
                    };
                    return None;
                }
                if !self.all_humans_connected() {
                    return None;
                }
                Some(self.auto_pick_on_timeout(now))
            }
            RoomPhase::Draft {
                stage: DraftStage::Finalization,
                deadline_tick,
                ..
            } if now >= deadline_tick => {
                if self.all_humans_connected() {
                    Some(self.enter_loading(now))
                } else if !self.any_human_connected() {
                    self.reset();
                    Some(Transition::Reset)
                } else {
                    None
                }
            }
            RoomPhase::Loading { match_id } if now >= self.load_deadline => {
                self.reset();
                Some(Transition::CancelLoad(match_id))
            }
            RoomPhase::Scheduled {
                match_id,
                start_tick,
            } if now >= start_tick => {
                self.roster.phase = RoomPhase::Playing { match_id };
                Some(Transition::Start(match_id))
            }
            _ => None,
        }
    }

    pub fn hand_to_bot(&mut self, player: PlayerId) -> bool {
        if !matches!(self.roster.phase, RoomPhase::Playing { .. }) {
            return false;
        }
        let Some(seat) = self.roster.seats.get_mut(usize::from(player.0)) else {
            return false;
        };
        if seat.connected || seat.bot {
            return false;
        }
        seat.bot = true;
        true
    }

    pub fn finish(&mut self, winner: Team) -> bool {
        let RoomPhase::Playing { match_id } = self.roster.phase else {
            return false;
        };
        self.roster.phase = RoomPhase::Results { match_id, winner };
        true
    }

    pub fn return_to_room(&mut self, player: PlayerId) -> Option<Transition> {
        if !matches!(self.roster.phase, RoomPhase::Results { .. }) {
            return None;
        }
        self.connected_seat(player)?;
        self.returned[usize::from(player.0)] = true;
        self.reset_if_returned()
    }

    fn auto_pick_on_timeout(&mut self, now: ServerTick) -> Transition {
        let mut hover_auto_picks = 0u8;
        let mut fallback_auto_picks = 0u8;

        // Pass 1: lock any valid non-conflicting hover in stable TeamRole order via DraftPolicy.
        for team in [Team::Tide, Team::Gale] {
            for role in TeamRole::ALL {
                let player = PlayerId(role.hero(team.into()).0);
                let slot = usize::from(player.0);
                if let SeatPickState::Hovered(hero) = self.roster.seats[slot].pick
                    && self
                        .policy
                        .validate_lock(&self.roster, player, hero)
                        .is_ok()
                {
                    self.roster.seats[slot].pick = SeatPickState::Locked(hero);
                    hover_auto_picks += 1;
                }
            }
        }

        // Pass 2: assign remaining unlocked seats deterministically via policy fallback_pick.
        for team in [Team::Tide, Team::Gale] {
            for role in TeamRole::ALL {
                let player = PlayerId(role.hero(team.into()).0);
                let slot = usize::from(player.0);
                if !self.roster.seats[slot].is_locked() {
                    let hero = self.policy.fallback_pick(&self.roster, player);
                    self.roster.seats[slot].pick = SeatPickState::Locked(hero);
                    fallback_auto_picks += 1;
                }
            }
        }

        self.finish_pick_stage(now, hover_auto_picks, fallback_auto_picks, true)
    }

    fn finish_pick_stage(
        &mut self,
        now: ServerTick,
        hover_auto_picks: u8,
        fallback_auto_picks: u8,
        timed_out: bool,
    ) -> Transition {
        let started = self.draft_started_tick.unwrap_or(now);
        self.last_draft_summary = Some(DraftSummary {
            duration_ticks: now.saturating_sub(started),
            hover_auto_picks,
            fallback_auto_picks,
            timed_out,
        });
        let grace = self.policy.finalization_duration_ticks();
        if grace > 0 && self.any_team_can_swap() {
            let bans = draft_bans(self.roster.phase);
            for seat in &mut self.roster.seats {
                if !seat.bot {
                    seat.ready = false;
                }
            }
            self.roster.phase = RoomPhase::Draft {
                stage: DraftStage::Finalization,
                deadline_tick: now + grace,
                bans,
            };
            Transition::DraftFinalization
        } else {
            self.enter_loading(now)
        }
    }

    fn enter_loading(&mut self, now: ServerTick) -> Transition {
        let match_id = MatchId(self.next_match_id);
        self.next_match_id += 1;
        self.load_deadline = now + self.load_timeout_ticks;
        self.roster.pending_swaps.clear();
        self.roster.phase = RoomPhase::Loading { match_id };
        Transition::Load(match_id)
    }

    fn validate_swap_pair(&self, a: PlayerId, b: PlayerId) -> Result<(), SwapError> {
        if !matches!(
            self.roster.phase,
            RoomPhase::Draft {
                stage: DraftStage::TeamUniquePick | DraftStage::Finalization,
                ..
            }
        ) {
            return Err(SwapError::WrongPhase);
        }
        if a == b {
            return Err(SwapError::SamePlayer);
        }
        let Some(seat_a) = self.roster.seats.get(usize::from(a.0)) else {
            return Err(SwapError::SeatNotConnected);
        };
        let Some(seat_b) = self.roster.seats.get(usize::from(b.0)) else {
            return Err(SwapError::SeatNotConnected);
        };
        if seat_a.bot || seat_b.bot {
            return Err(SwapError::BotSeat);
        }
        if !seat_a.connected || !seat_b.connected {
            return Err(SwapError::SeatNotConnected);
        }
        if seat_a.team != seat_b.team {
            return Err(SwapError::DifferentTeam);
        }
        if !seat_a.is_locked() || !seat_b.is_locked() {
            return Err(SwapError::NotLocked);
        }
        Ok(())
    }

    fn clear_swaps_for(&mut self, player: PlayerId) {
        self.roster
            .pending_swaps
            .retain(|offer| offer.from != player && offer.target != player);
    }

    fn all_seats_locked(&self) -> bool {
        self.roster
            .seats
            .iter()
            .all(|seat| seat.is_locked() && (seat.bot || seat.connected))
    }

    fn all_humans_connected(&self) -> bool {
        self.roster
            .seats
            .iter()
            .all(|seat| seat.bot || seat.connected)
    }

    fn any_human_connected(&self) -> bool {
        self.roster
            .seats
            .iter()
            .any(|seat| seat.connected && !seat.bot)
    }

    fn any_team_can_swap(&self) -> bool {
        [Team::Tide, Team::Gale].into_iter().any(|team| {
            self.roster
                .seats
                .iter()
                .filter(|seat| seat.team == team && seat.connected && !seat.bot)
                .count()
                >= 2
        })
    }

    fn assign_bot_heroes(&mut self) {
        for seat in &mut self.roster.seats {
            if seat.bot {
                seat.pick = SeatPickState::Unpicked;
            }
        }
        for team in [Team::Tide, Team::Gale] {
            for role in TeamRole::ALL {
                let player = PlayerId(role.hero(team.into()).0);
                let slot = usize::from(player.0);
                if self.roster.seats[slot].bot {
                    let hero = self.policy.fallback_pick(&self.roster, player);
                    self.roster.seats[slot].pick = SeatPickState::Locked(hero);
                    self.roster.seats[slot].ready = true;
                }
            }
        }
    }

    fn connected_seat(&mut self, player: PlayerId) -> Option<&mut Seat> {
        self.roster
            .seats
            .get_mut(usize::from(player.0))
            .filter(|seat| seat.connected)
    }

    fn reset_if_returned(&mut self) -> Option<Transition> {
        if self
            .roster
            .seats
            .iter()
            .zip(self.returned)
            .any(|(seat, returned)| seat.connected && !returned)
        {
            return None;
        }
        self.reset();
        Some(Transition::Reset)
    }

    fn reset(&mut self) {
        self.returned.fill(false);
        self.roster.pending_swaps.clear();
        let in_draft_mode = self.policy.initial_stage().is_some();
        for (seat, bot) in self.roster.seats.iter_mut().zip(self.permanent_bots) {
            seat.ready = false;
            seat.loaded = false;
            seat.bot = bot;
            if in_draft_mode && !bot {
                seat.pick = SeatPickState::Unpicked;
            }
        }
        let now = self.roster.server_tick;
        let ready_to_draft = in_draft_mode && self.all_humans_connected();
        self.roster.phase = initial_phase(self.policy.as_ref(), now);
        self.draft_clock_active = ready_to_draft;
        self.draft_started_tick = ready_to_draft.then_some(now);
        self.assign_bot_heroes();
    }
}

fn initial_phase(policy: &dyn DraftPolicy, now: ServerTick) -> RoomPhase {
    match policy.initial_stage() {
        Some(stage) => RoomPhase::Draft {
            stage,
            deadline_tick: now + policy.draft_duration_ticks(),
            bans: [None; 4],
        },
        None => RoomPhase::ReadyUp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAST: PlayerId = PlayerId((SEAT_COUNT - 1) as u8);

    struct BannedHeroPolicy {
        banned: HeroPick,
    }

    impl DraftPolicy for BannedHeroPolicy {
        fn initial_stage(&self) -> Option<DraftStage> {
            Some(DraftStage::TeamUniquePick)
        }

        fn draft_duration_ticks(&self) -> u64 {
            120
        }

        fn finalization_duration_ticks(&self) -> u64 {
            60
        }

        fn validate_lock(
            &self,
            roster: &RoomRoster,
            player: PlayerId,
            hero: HeroPick,
        ) -> Result<(), DraftError> {
            if hero == self.banned {
                return Err(DraftError::HeroBanned(hero));
            }
            UniqueTeamDraftPolicy::default().validate_lock(roster, player, hero)
        }

        fn fallback_pick(&self, roster: &RoomRoster, player: PlayerId) -> HeroPick {
            let team = roster
                .seats
                .get(usize::from(player.0))
                .map_or(Team::Tide, |seat| seat.team);
            HeroPick::ALL
                .into_iter()
                .find(|&hero| {
                    hero != self.banned && !team_has_locked(roster, team, Some(player), hero)
                })
                .unwrap_or(HeroPick::Brann)
        }
    }

    fn connect_all(lobby: &mut Lobby) {
        for i in 0..SEAT_COUNT {
            assert!(lobby.connect(PlayerId(i as u8)));
        }
    }

    fn lock_unique_teams(lobby: &mut Lobby, now: ServerTick) -> Option<Transition> {
        let mut last_transition = None;
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            let hero = HeroPick::ALL[i % TEAM_SIZE];
            last_transition = lobby
                .lock_hero(player, hero, now)
                .expect("unique hero lock should succeed");
        }
        last_transition
    }

    fn ready_up_arena(lobby: &mut Lobby, now: ServerTick, id: MatchId) {
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.pick(player, HeroPick::Ione));
            assert_eq!(
                lobby.ready(player, true, now),
                (player == LAST).then_some(Transition::Load(id))
            );
        }
    }

    #[test]
    fn coop_bots_need_no_client_and_survive_a_lobby_reset() {
        let human = PlayerId(2); // Tide Mid -> prefers Ione
        let bots = std::array::from_fn(|index| index != usize::from(human.0));
        let mut lobby = Lobby::new(300)
            .with_rules(RoomRules::for_mode(RoomMode::Coop))
            .with_bots(bots);
        assert!(!lobby.connect(PlayerId(0)));
        assert!(lobby.connect(human));

        // Bots on Tide auto-locked Brann, Kestral, Pip, Sable (distinct role picks).
        assert_eq!(
            lobby.lock_hero(human, HeroPick::Sable, 1),
            Err(DraftError::DuplicateOnTeam(HeroPick::Sable))
        );
        // Locking the remaining unique hero skips finalization (single human, no swap target)
        // and enters Loading immediately.
        let Ok(Some(Transition::Load(game))) = lobby.lock_hero(human, HeroPick::Ione, 1) else {
            panic!("human lock did not start load");
        };
        assert_eq!(
            lobby.loaded(human, game, 2),
            Some(Transition::Scheduled(game))
        );
        assert_eq!(lobby.tick(62), Some(Transition::Start(game)));
        assert!(lobby.finish(Team::Tide));
        assert_eq!(lobby.return_to_room(human), Some(Transition::Reset));
        assert!(lobby.roster().seats[0].bot);
        assert!(lobby.roster().seats[0].is_locked());
        assert_eq!(
            lobby.roster().seats.iter().filter(|seat| seat.bot).count(),
            9
        );
    }

    #[test]
    fn reconnect_keeps_the_matchmakers_profile_on_its_original_seat() {
        let seat = PlayerId(8);
        let mut profiles = RoomProfiles::default();
        profiles[8] = Some(crosswinds_protocol::RoomProfile {
            display_name: "Gale".into(),
            public_tag: "004821".into(),
        });
        let mut lobby = Lobby::new(300).with_profiles(profiles);
        assert!(lobby.connect(seat));
        lobby.disconnect(seat);
        assert!(lobby.connect(seat));
        assert_eq!(
            lobby.roster().profile(seat).unwrap().handle(),
            "Gale#004821"
        );
        assert!(lobby.roster().profile(PlayerId(0)).is_none());
    }

    #[test]
    fn arena_blind_pick_allows_duplicate_picks_and_finishes_two_rounds() {
        let mut lobby = Lobby::new(300).with_rules(RoomRules::for_mode(RoomMode::Arena));
        assert_eq!(lobby.roster().phase, RoomPhase::ReadyUp);
        connect_all(&mut lobby);
        assert_eq!(
            lobby
                .roster()
                .seats
                .iter()
                .filter(|seat| seat.team == Team::Gale)
                .count(),
            TEAM_SIZE
        );
        for round in 1..=2 {
            let now = round * 1_000;
            let id = MatchId(round);
            ready_up_arena(&mut lobby, now, id);
            for i in 0..SEAT_COUNT {
                let player = PlayerId(i as u8);
                assert_eq!(
                    lobby.loaded(player, id, now + 5),
                    (player == LAST).then_some(Transition::Scheduled(id))
                );
            }
            let start = now + 5 + START_LEAD_TICKS;
            assert_eq!(lobby.tick(start - 1), None);
            assert_eq!(lobby.tick(start), Some(Transition::Start(id)));
            assert_eq!(lobby.tick(start + 1), None);
            assert!(!lobby.pick(LAST, HeroPick::Brann));
            assert!(lobby.finish(Team::Gale));
            assert!(!lobby.finish(Team::Tide));
            for i in 0..SEAT_COUNT {
                let player = PlayerId(i as u8);
                assert_eq!(
                    lobby.return_to_room(player),
                    (player == LAST).then_some(Transition::Reset)
                );
            }
            assert_eq!(lobby.roster().phase, RoomPhase::ReadyUp);
        }
    }

    #[test]
    fn late_load_and_disconnect_cancel_start_and_allow_reconnect() {
        let mut lobby = Lobby::new(15).with_rules(RoomRules::for_mode(RoomMode::Arena));
        connect_all(&mut lobby);
        ready_up_arena(&mut lobby, 10, MatchId(1));
        assert_eq!(lobby.loaded(LAST, MatchId(1), 25), None);
        assert_eq!(lobby.tick(25), Some(Transition::CancelLoad(MatchId(1))));
        ready_up_arena(&mut lobby, 26, MatchId(2));
        assert_eq!(lobby.loaded(LAST, MatchId(1), 27), None);
        assert_eq!(
            lobby.disconnect(LAST),
            Some(Transition::CancelLoad(MatchId(2)))
        );
        assert!(lobby.connect(LAST));
        assert_eq!(lobby.roster().phase, RoomPhase::ReadyUp);
        assert!(
            lobby
                .roster()
                .seats
                .iter()
                .all(|seat| !seat.loaded && !seat.ready)
        );
    }

    #[test]
    fn campaign_duplicate_lock_race_accepts_first_and_keeps_second_hover_unlocked() {
        let mut lobby = Lobby::new(300).with_rules(RoomRules::for_mode(RoomMode::Campaign));
        connect_all(&mut lobby);
        let p0 = PlayerId(0); // Tide Top
        let p1 = PlayerId(1); // Tide Jungler
        let enemy = PlayerId(5); // Gale Top

        // Both teammates hover Sable simultaneously.
        assert_eq!(lobby.hover_hero(p0, HeroPick::Sable), Ok(()));
        assert_eq!(lobby.hover_hero(p1, HeroPick::Sable), Ok(()));

        // First lock wins atomically.
        assert_eq!(lobby.lock_hero(p0, HeroPick::Sable, 10), Ok(None));
        assert_eq!(
            lobby.roster().seats[0].pick,
            SeatPickState::Locked(HeroPick::Sable)
        );

        // Second teammate's simultaneous lock is rejected and their hover stays unlocked.
        assert_eq!(
            lobby.lock_hero(p1, HeroPick::Sable, 10),
            Err(DraftError::DuplicateOnTeam(HeroPick::Sable))
        );
        assert_eq!(
            lobby.roster().seats[1].pick,
            SeatPickState::Hovered(HeroPick::Sable)
        );

        // First player cannot lock a second time.
        assert_eq!(
            lobby.lock_hero(p0, HeroPick::Brann, 11),
            Err(DraftError::AlreadyLocked)
        );

        // Enemy team can still lock Sable independently (unique per team, not global).
        assert_eq!(lobby.lock_hero(enemy, HeroPick::Sable, 11), Ok(None));
        assert_eq!(
            lobby.roster().seats[5].pick,
            SeatPickState::Locked(HeroPick::Sable)
        );
    }

    #[test]
    fn timeout_auto_pick_locks_valid_hovers_first_then_deterministic_role_fallbacks() {
        let mut lobby = Lobby::new(300)
            .with_rules(RoomRules::for_mode(RoomMode::Campaign))
            .with_policy(Box::new(UniqueTeamDraftPolicy::new(100, 60)));
        connect_all(&mut lobby);

        // Tide Top and Tide ADC both hover Sable -> Top wins Sable in TeamRole order,
        // ADC receives deterministic fallback from remaining heroes.
        assert_eq!(lobby.hover_hero(PlayerId(0), HeroPick::Sable), Ok(()));
        assert_eq!(lobby.hover_hero(PlayerId(4), HeroPick::Sable), Ok(()));
        // Tide Mid already locked Brann manually.
        assert_eq!(lobby.lock_hero(PlayerId(2), HeroPick::Brann, 10), Ok(None));
        // Tide Support hovers Ione (valid non-conflicting hover).
        assert_eq!(lobby.hover_hero(PlayerId(3), HeroPick::Ione), Ok(()));

        assert_eq!(lobby.tick(99), None);
        assert_eq!(lobby.tick(100), Some(Transition::DraftFinalization));

        let summary = lobby.take_draft_summary().expect("draft summary recorded");
        assert!(summary.timed_out);
        assert_eq!(summary.hover_auto_picks, 2); // Tide Top (Sable) + Tide Support (Ione)
        assert_eq!(summary.fallback_auto_picks, 7); // 2 remaining Tide + 5 Gale

        // Verify Tide has all 5 unique locked heroes in deterministic order:
        // Top=Sable (hover), Jungler=Kestral (preferred), Mid=Brann (manual),
        // Support=Ione (hover), Adc=Pip (only remaining hero).
        assert_eq!(
            lobby.roster().seats[0].pick,
            SeatPickState::Locked(HeroPick::Sable)
        );
        assert_eq!(
            lobby.roster().seats[1].pick,
            SeatPickState::Locked(HeroPick::Kestral)
        );
        assert_eq!(
            lobby.roster().seats[2].pick,
            SeatPickState::Locked(HeroPick::Brann)
        );
        assert_eq!(
            lobby.roster().seats[3].pick,
            SeatPickState::Locked(HeroPick::Ione)
        );
        assert_eq!(
            lobby.roster().seats[4].pick,
            SeatPickState::Locked(HeroPick::Pip)
        );

        // Gale had no picks so each role got its preferred hero deterministically.
        for (offset, role) in TeamRole::ALL.into_iter().enumerate() {
            assert_eq!(
                lobby.roster().seats[TEAM_SIZE + offset].pick,
                SeatPickState::Locked(preferred_hero_for_role(role))
            );
        }

        // Finalization grace period expires at 100 + 60 = 160 and enters Loading.
        assert_eq!(lobby.tick(159), None);
        assert_eq!(lobby.tick(160), Some(Transition::Load(MatchId(1))));
    }

    #[test]
    fn reconnect_during_draft_preserves_hover_and_lock_without_cancelling() {
        let mut lobby = Lobby::new(300).with_rules(RoomRules::for_mode(RoomMode::Campaign));
        connect_all(&mut lobby);
        let p0 = PlayerId(0);
        let p1 = PlayerId(1);

        assert_eq!(lobby.hover_hero(p0, HeroPick::Pip), Ok(()));
        assert_eq!(lobby.lock_hero(p1, HeroPick::Kestral, 20), Ok(None));

        // Disconnecting during Draft does not cancel or wipe pick state.
        assert_eq!(lobby.disconnect(p0), None);
        assert_eq!(lobby.disconnect(p1), None);
        assert_eq!(
            lobby.lock_hero(p0, HeroPick::Pip, 21),
            Err(DraftError::SeatNotConnected)
        );

        // Reconnecting restores both seats with their exact pre-disconnect pick state.
        assert!(lobby.connect(p0));
        assert!(lobby.connect(p1));
        assert_eq!(
            lobby.roster().seats[0].pick,
            SeatPickState::Hovered(HeroPick::Pip)
        );
        assert_eq!(
            lobby.roster().seats[1].pick,
            SeatPickState::Locked(HeroPick::Kestral)
        );
        assert_eq!(lobby.lock_hero(p0, HeroPick::Pip, 25), Ok(None));
        assert_eq!(
            lobby.roster().seats[0].pick,
            SeatPickState::Locked(HeroPick::Pip)
        );
    }

    #[test]
    fn swaps_require_same_team_locked_humans_and_work_in_finalization() {
        let mut lobby = Lobby::new(300)
            .with_rules(RoomRules::for_mode(RoomMode::Campaign))
            .with_policy(Box::new(UniqueTeamDraftPolicy::new(300, 600)));
        connect_all(&mut lobby);

        // Cannot swap before locking.
        assert_eq!(
            lobby.request_swap(PlayerId(0), PlayerId(1)),
            Err(SwapError::NotLocked)
        );

        // Lock all 10 seats -> enters Finalization grace period.
        assert_eq!(
            lock_unique_teams(&mut lobby, 50),
            Some(Transition::DraftFinalization)
        );
        assert!(matches!(
            lobby.roster().phase,
            RoomPhase::Draft {
                stage: DraftStage::Finalization,
                deadline_tick: 650,
                ..
            }
        ));

        // Cross-team and self swaps rejected.
        assert_eq!(
            lobby.request_swap(PlayerId(0), PlayerId(5)),
            Err(SwapError::DifferentTeam)
        );
        assert_eq!(
            lobby.request_swap(PlayerId(0), PlayerId(0)),
            Err(SwapError::SamePlayer)
        );
        // Accepting without an offer rejected.
        assert_eq!(
            lobby.accept_swap(PlayerId(1), PlayerId(0)),
            Err(SwapError::NoPendingOffer)
        );

        // Valid same-team swap between Tide Top (Brann) and Tide Jungler (Kestral).
        assert_eq!(lobby.request_swap(PlayerId(0), PlayerId(1)), Ok(()));
        assert_eq!(
            lobby.roster_for(PlayerId(1)).pending_swaps,
            vec![SwapOffer {
                from: PlayerId(0),
                target: PlayerId(1),
            }]
        );
        // Enemy team does not see allied swap offers.
        assert!(lobby.roster_for(PlayerId(5)).pending_swaps.is_empty());

        assert_eq!(lobby.accept_swap(PlayerId(1), PlayerId(0)), Ok(()));
        assert_eq!(
            lobby.roster().seats[0].pick,
            SeatPickState::Locked(HeroPick::Kestral)
        );
        assert_eq!(
            lobby.roster().seats[1].pick,
            SeatPickState::Locked(HeroPick::Brann)
        );
        assert!(lobby.roster().pending_swaps.is_empty());

        // All players confirming Ready during Finalization advances straight to Loading.
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert_eq!(
                lobby.ready(player, true, 70),
                (player == LAST).then_some(Transition::Load(MatchId(1)))
            );
        }
    }

    #[test]
    fn enemy_picks_stay_hidden_during_draft_while_allies_and_spectators_see_locks() {
        let mut lobby = Lobby::new(300).with_rules(RoomRules::for_mode(RoomMode::Campaign));
        connect_all(&mut lobby);

        assert_eq!(lobby.hover_hero(PlayerId(0), HeroPick::Brann), Ok(()));
        assert_eq!(
            lobby.lock_hero(PlayerId(1), HeroPick::Kestral, 10),
            Ok(None)
        );
        assert_eq!(lobby.lock_hero(PlayerId(5), HeroPick::Sable, 10), Ok(None));

        let tide_view = lobby.roster_for(PlayerId(0));
        assert_eq!(
            tide_view.seats[0].pick,
            SeatPickState::Hovered(HeroPick::Brann)
        );
        assert_eq!(
            tide_view.seats[1].pick,
            SeatPickState::Locked(HeroPick::Kestral)
        );
        // Gale seat 5 locked Sable, but Tide view hides the hero while showing readiness.
        assert_eq!(tide_view.seats[5].pick, SeatPickState::Unpicked);
        assert!(tide_view.seats[5].ready);

        // Spectator roster keeps full locked-hero parity.
        let spec_view = lobby.roster_for_spectator();
        assert_eq!(
            spec_view.seats[1].pick,
            SeatPickState::Locked(HeroPick::Kestral)
        );
        assert_eq!(
            spec_view.seats[5].pick,
            SeatPickState::Locked(HeroPick::Sable)
        );
    }

    #[test]
    fn banned_hero_policy_rejects_banned_locks_and_empty_room_does_not_timeout() {
        let mut lobby = Lobby::new(300).with_policy(Box::new(BannedHeroPolicy {
            banned: HeroPick::Sable,
        }));
        // Empty room ticking past duration never fires auto-pick.
        assert_eq!(lobby.tick(500), None);
        assert!(matches!(
            lobby.roster().phase,
            RoomPhase::Draft {
                stage: DraftStage::TeamUniquePick,
                deadline_tick: 620,
                ..
            }
        ));

        assert!(lobby.connect(PlayerId(0)));
        assert_eq!(
            lobby.hover_hero(PlayerId(0), HeroPick::Sable),
            Err(DraftError::HeroBanned(HeroPick::Sable))
        );
        assert_eq!(
            lobby.lock_hero(PlayerId(0), HeroPick::Sable, 505),
            Err(DraftError::HeroBanned(HeroPick::Sable))
        );
        assert_eq!(lobby.lock_hero(PlayerId(0), HeroPick::Brann, 505), Ok(None));

        // Partial room (only 1 of 10 humans connected) never activates draft clock or stalls in Loading.
        assert!(!lobby.draft_clock_active());
        assert_eq!(lobby.tick(10_000), None);
        assert!(matches!(
            lobby.roster().phase,
            RoomPhase::Draft {
                stage: DraftStage::TeamUniquePick,
                ..
            }
        ));
    }

    #[test]
    fn timeout_auto_pick_respects_custom_policy_bans_on_existing_hovers() {
        let mut lobby = Lobby::new(300).with_policy(Box::new(BannedHeroPolicy {
            banned: HeroPick::Sable,
        }));
        connect_all(&mut lobby);
        // Simulate a seat holding a hover that became banned by policy before timeout.
        lobby.roster.seats[0].pick = SeatPickState::Hovered(HeroPick::Sable);
        assert_eq!(lobby.tick(120), Some(Transition::DraftFinalization));
        assert_ne!(
            lobby.roster().seats[0].pick,
            SeatPickState::Locked(HeroPick::Sable)
        );
    }

    #[test]
    fn mid_draft_and_finalization_disconnects_wait_for_reconnect_before_loading() {
        let mut lobby = Lobby::new(300)
            .with_rules(RoomRules::for_mode(RoomMode::Campaign))
            .with_policy(Box::new(UniqueTeamDraftPolicy::new(100, 60)));
        connect_all(&mut lobby);
        assert!(lobby.draft_clock_active());

        // Seat 0 locks then disconnects before seats 1..9 lock.
        assert_eq!(lobby.lock_hero(PlayerId(0), HeroPick::Brann, 10), Ok(None));
        assert_eq!(lobby.disconnect(PlayerId(0)), None);
        for i in 1..SEAT_COUNT {
            let hero = HeroPick::ALL[i % TEAM_SIZE];
            assert_eq!(lobby.lock_hero(PlayerId(i as u8), hero, 15), Ok(None));
        }
        // Still in TeamUniquePick (must NOT enter Finalization/Loading while seat 0 is offline).
        assert!(matches!(
            lobby.roster().phase,
            RoomPhase::Draft {
                stage: DraftStage::TeamUniquePick,
                ..
            }
        ));
        assert_eq!(lobby.tick(120), None);

        // Seat 0 reconnects -> next tick advances cleanly into Finalization!
        assert!(lobby.connect(PlayerId(0)));
        assert_eq!(lobby.tick(121), Some(Transition::DraftFinalization));

        // Seat 1 disconnects during Finalization -> expiry at 181 waits for reconnect instead of stalling Loading.
        assert_eq!(lobby.disconnect(PlayerId(1)), None);
        assert_eq!(lobby.tick(181), None);
        assert!(matches!(
            lobby.roster().phase,
            RoomPhase::Draft {
                stage: DraftStage::Finalization,
                ..
            }
        ));

        // Seat 1 reconnects -> next tick enters Loading cleanly.
        assert!(lobby.connect(PlayerId(1)));
        assert_eq!(lobby.tick(182), Some(Transition::Load(MatchId(1))));
    }
}
