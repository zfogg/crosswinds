use crate::MatchOutcome;

pub(crate) const fn victory(tide_core: f32, gale_core: f32) -> MatchOutcome {
    if gale_core <= 0.0 {
        MatchOutcome::TideVictory
    } else if tide_core <= 0.0 {
        MatchOutcome::GaleVictory
    } else {
        MatchOutcome::InProgress
    }
}
