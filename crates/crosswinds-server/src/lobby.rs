use crosswinds_protocol::{
    HeroPick, MatchId, PlayerId, RoomPhase, RoomProfiles, RoomRoster, RoomRules, Seat, ServerTick,
    TEAM_SIZE, Team,
};

pub const SEAT_COUNT: usize = TEAM_SIZE * 2;
const START_LEAD_TICKS: u64 = 60;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Transition {
    Load(MatchId),
    Scheduled(MatchId),
    Start(MatchId),
    CancelLoad(MatchId),
    Reset,
}

pub struct Lobby {
    roster: RoomRoster,
    next_match_id: u64,
    load_timeout_ticks: u64,
    load_deadline: ServerTick,
    returned: [bool; SEAT_COUNT],
    permanent_bots: [bool; SEAT_COUNT],
}

impl Lobby {
    pub fn new(load_timeout_ticks: u64) -> Self {
        Self {
            roster: RoomRoster {
                phase: RoomPhase::ReadyUp,
                rules: RoomRules::default(),
                profiles: RoomProfiles::default(),
                seats: std::array::from_fn(|i| Seat {
                    player: PlayerId(i as u8),
                    team: crosswinds_sim::HeroInstanceId(i as u8)
                        .team_role()
                        .expect("valid Campaign seat")
                        .0
                        .into(),
                    connected: false,
                    hero: None,
                    ready: false,
                    loaded: false,
                    bot: false,
                }),
            },
            next_match_id: 1,
            load_timeout_ticks,
            load_deadline: 0,
            returned: [false; SEAT_COUNT],
            permanent_bots: [false; SEAT_COUNT],
        }
    }

    pub fn roster(&self) -> &RoomRoster {
        &self.roster
    }

    pub(crate) fn with_rules(mut self, rules: RoomRules) -> Self {
        self.roster.rules = rules;
        self
    }

    pub(crate) fn with_profiles(mut self, profiles: RoomProfiles) -> Self {
        self.roster.profiles = profiles;
        self
    }

    pub(crate) fn with_bots(mut self, bots: [bool; SEAT_COUNT]) -> Self {
        self.permanent_bots = bots;
        for (index, seat) in self.roster.seats.iter_mut().enumerate() {
            if bots[index] {
                seat.bot = true;
                let roster = crosswinds_sim::HeroDefinition::roster();
                seat.hero = Some(roster[index % roster.len()].id.into());
            }
        }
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
        true
    }

    pub fn disconnect(&mut self, player: PlayerId) -> Option<Transition> {
        let seat = self.connected_seat(player)?;
        seat.connected = false;
        seat.ready = false;
        seat.loaded = false;
        match self.roster.phase {
            RoomPhase::Loading { match_id } | RoomPhase::Scheduled { match_id, .. } => {
                self.reset();
                Some(Transition::CancelLoad(match_id))
            }
            RoomPhase::Results { .. } => self.reset_if_returned(),
            _ => None,
        }
    }

    pub fn pick(&mut self, player: PlayerId, hero: HeroPick) -> bool {
        if self.roster.phase != RoomPhase::ReadyUp {
            return false;
        }
        let Some(seat) = self.connected_seat(player) else {
            return false;
        };
        seat.hero = Some(hero);
        seat.ready = false;
        true
    }

    pub fn ready(&mut self, player: PlayerId, ready: bool, now: ServerTick) -> Option<Transition> {
        if self.roster.phase != RoomPhase::ReadyUp {
            return None;
        }
        let seat = self.connected_seat(player)?;
        seat.ready = ready && seat.hero.is_some();
        if !self
            .roster
            .seats
            .iter()
            .all(|seat| seat.bot || (seat.connected && seat.ready))
        {
            return None;
        }
        let match_id = MatchId(self.next_match_id);
        self.next_match_id += 1;
        self.load_deadline = now + self.load_timeout_ticks;
        self.roster.phase = RoomPhase::Loading { match_id };
        Some(Transition::Load(match_id))
    }

    pub fn loaded(
        &mut self,
        player: PlayerId,
        match_id: MatchId,
        now: ServerTick,
    ) -> Option<Transition> {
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
        match self.roster.phase {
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
        self.roster.phase = RoomPhase::ReadyUp;
        self.returned.fill(false);
        for (seat, bot) in self.roster.seats.iter_mut().zip(self.permanent_bots) {
            seat.ready = false;
            seat.loaded = false;
            seat.bot = bot;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coop_bots_need_no_client_and_survive_a_lobby_reset() {
        let human = PlayerId(2);
        let bots = std::array::from_fn(|index| index != usize::from(human.0));
        let mut lobby = Lobby::new(300).with_bots(bots);
        assert!(!lobby.connect(PlayerId(0)));
        assert!(lobby.connect(human));
        assert!(lobby.pick(human, HeroPick::Sable));
        let Some(Transition::Load(game)) = lobby.ready(human, true, 1) else {
            panic!("human did not start load");
        };
        assert_eq!(
            lobby.loaded(human, game, 2),
            Some(Transition::Scheduled(game))
        );
        assert_eq!(lobby.tick(62), Some(Transition::Start(game)));
        assert!(lobby.finish(Team::Tide));
        assert_eq!(lobby.return_to_room(human), Some(Transition::Reset));
        assert!(lobby.roster().seats[0].bot);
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

    const LAST: PlayerId = PlayerId((SEAT_COUNT - 1) as u8);

    fn ready_up(lobby: &mut Lobby, now: ServerTick, id: MatchId) {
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
    fn ten_players_can_repeat_picks_and_finish_two_rounds() {
        let mut lobby = Lobby::new(300);
        for i in 0..SEAT_COUNT {
            assert!(lobby.connect(PlayerId(i as u8)));
        }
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
            ready_up(&mut lobby, now, id);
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
        }
    }

    #[test]
    fn late_load_and_disconnect_cancel_start_and_allow_reconnect() {
        let mut lobby = Lobby::new(15);
        for i in 0..SEAT_COUNT {
            assert!(lobby.connect(PlayerId(i as u8)));
        }
        ready_up(&mut lobby, 10, MatchId(1));
        assert_eq!(lobby.loaded(LAST, MatchId(1), 25), None);
        assert_eq!(lobby.tick(25), Some(Transition::CancelLoad(MatchId(1))));
        ready_up(&mut lobby, 26, MatchId(2));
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
}
