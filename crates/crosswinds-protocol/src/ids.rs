use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct PlayerId(pub u8);

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct MatchId(pub u64);

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum NetEntityId {
    Hero(PlayerId),
    Minion(u32),
    Neutral(u32),
    Tower(u32),
    Core(crate::Team),
    Projectile(u32),
    Zone(u32),
    Shockwave(u32),
    Barge(u32),
}

pub type ServerTick = u64;
