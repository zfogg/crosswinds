use crate::{MatchId, ServerTick};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct InputFrame {
    pub match_id: MatchId,
    pub sequence: u32,
    pub tick: ServerTick,
    pub movement: [f32; 2],
    pub facing: [f32; 2],
    pub aim: Aim,
    pub attack_held: bool,
    pub action: Option<Action>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub enum Aim {
    Direction([f32; 3]),
    GroundPoint([f32; 3]),
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Action {
    Cast(AbilitySlot),
    RankUp(AbilitySlot),
    PlaceWard(crosswinds_sim::WardKind),
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum AbilitySlot {
    First,
    Second,
    Third,
    Ultimate,
}

impl AbilitySlot {
    pub fn index(self) -> usize {
        match self {
            Self::First => 0,
            Self::Second => 1,
            Self::Third => 2,
            Self::Ultimate => 3,
        }
    }
}
