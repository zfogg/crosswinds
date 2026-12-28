//! Server-authoritative simulation for Kestral, the Rig-Dancer.

pub mod ambush_lash;
pub mod belay_line;
pub mod cross_cut;
pub mod leeward_vault;
pub mod tempest_mooring;

use serde::{Deserialize, Serialize};

use crate::{AttackStyle, HeroId, HeroKit, MatchState, PassiveMeta, SkillId};

pub use ambush_lash::KestralState;
pub(crate) use belay_line::BelayZip;
pub(crate) use cross_cut::WallSpark;
pub use tempest_mooring::{
    MOORING_CAPSTAN_RADIUS, MOORING_RADIUS, TempestMooring, TempestMooringBehavior,
    TempestMooringFrame,
};

pub struct KestralKit;

impl HeroKit for KestralKit {
    fn id(&self) -> HeroId {
        HeroId::Kestral
    }
    fn slug(&self) -> &'static str {
        "kestral"
    }
    fn attack_style(&self) -> AttackStyle {
        AttackStyle::Melee
    }
    fn collision_radii(&self) -> (f32, f32) {
        (0.50, 0.24)
    }
    fn passive_skill(&self) -> SkillId {
        SkillId::KestralAmbushLash
    }
    fn passive(&self) -> &'static PassiveMeta {
        &ambush_lash::PASSIVE
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub enum KestralTransition {
    AmbushPrimed,
    BelayZipStarted,
    BelayVaulted,
    BelayYankedCover,
    BelayClashed,
    CrossCutWallSpark,
    LeewardCoverVault,
    LeewardBushSlip,
    MooringPlanted,
    MooringLineSnapped,
    MooringTethered,
    MooringDestroyed,
}

impl MatchState {
    pub(crate) fn step_kestral(&mut self, dt: f32) {
        self.update_kestral_passives();
        self.step_wall_sparks(dt);
        self.step_tempest_moorings(dt);
    }
}
