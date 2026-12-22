//! The IR list and ghost 2 / ghost 3 targets a skin sees for the whole play.

use super::*;
use crate::select_options::{ResolvedTarget, TargetOption};

/// What `play_ir_display` needs, gathered when the play starts.
pub(in crate::app) struct PlayIrInputs<'a> {
    /// The IR list from the Select cache, already left out when the IR must not be used.
    pub ranking: Option<std::sync::Arc<bmz_render::snapshot::PlayIrRanking>>,
    /// The IR / rival candidates are unusable (judge plugin, blocked chart).
    pub ir_blocked: bool,
    pub ghost_targets: [crate::config::profile_config::GhostTargetConfig; 2],
    pub effective_target: Option<&'a ResolvedTarget>,
    /// The player's best EX, or None when this play does not use it (nothing is saved).
    pub best_ex_score: Option<u32>,
    pub total_notes: u32,
    /// IR TOP / IR NEXT / RIVAL * from the Select cache. Never fetches.
    pub resolve_ir: &'a dyn Fn(TargetOption, Option<u32>) -> Option<ResolvedTarget>,
}

/// The IR list and the ghost 2 / ghost 3 targets a skin sees for the whole play.
pub(in crate::app) fn play_ir_display(
    inputs: &PlayIrInputs<'_>,
) -> bmz_render::snapshot::PlayIrDisplay {
    use crate::config::profile_config::GhostTargetConfig;
    use bmz_render::snapshot::{PlayGhostTarget, PlayIrDisplay};

    let resolve = |config: GhostTargetConfig| -> Option<PlayGhostTarget> {
        let target = match config {
            GhostTargetConfig::Off => return None,
            GhostTargetConfig::Target => {
                inputs.effective_target.filter(|target| target.has_adopted_score()).cloned()
            }
            GhostTargetConfig::MyBest => {
                inputs.best_ex_score.map(|ex| ResolvedTarget::new("MY BEST", ex))
            }
            GhostTargetConfig::Option(option) => {
                let option = target_option_from_profile(option);
                if option.uses_ir_ranking() {
                    if inputs.ir_blocked {
                        return None;
                    }
                    (inputs.resolve_ir)(option, inputs.best_ex_score)
                } else {
                    option.resolve_local_target(inputs.total_notes, inputs.best_ex_score)
                }
            }
        }?;
        Some(PlayGhostTarget { name: target.display_name().to_string(), ex_score: target.ex_score })
    };
    PlayIrDisplay {
        ranking: inputs.ranking.clone(),
        ghosts: inputs.ghost_targets.map(resolve),
        // The fetch state is set by the caller, which knows about the request.
        status: Default::default(),
    }
}

#[cfg(test)]
mod play_ir_display_tests {
    use super::*;
    use crate::config::profile_config::{GhostTargetConfig, TargetOptionConfig};
    use bmz_render::snapshot::{PlayIrRanking, PlayIrRankingEntry};

    fn ranking() -> PlayIrRanking {
        PlayIrRanking::new(
            vec![PlayIrRankingEntry {
                rank: 1,
                name: "Alpha".to_string(),
                ex_score: 1800,
                is_self: false,
            }],
            1,
            false,
        )
    }

    fn display(
        ghost_targets: [GhostTargetConfig; 2],
        ir_blocked: bool,
        best: Option<u32>,
        effective: Option<&ResolvedTarget>,
    ) -> bmz_render::snapshot::PlayIrDisplay {
        let top = ResolvedTarget::new("Alpha", 1800);
        play_ir_display(&PlayIrInputs {
            ranking: (!ir_blocked).then(|| std::sync::Arc::new(ranking())),
            ir_blocked,
            ghost_targets,
            effective_target: effective,
            best_ex_score: best,
            total_notes: 1000,
            resolve_ir: &|option, _| (option == TargetOption::IrTop).then(|| top.clone()),
        })
    }

    fn ghost(display: &bmz_render::snapshot::PlayIrDisplay, slot: usize) -> Option<(&str, u32)> {
        display.ghosts[slot].as_ref().map(|ghost| (ghost.name.as_str(), ghost.ex_score))
    }

    #[test]
    fn ghosts_follow_the_profile_choices() {
        let result = display(
            [
                GhostTargetConfig::Option(TargetOptionConfig::IrTop),
                GhostTargetConfig::Option(TargetOptionConfig::RankAaa),
            ],
            false,
            Some(1500),
            None,
        );
        assert_eq!(ghost(&result, 0), Some(("Alpha", 1800)));
        // AAA is 16/18 of the 2000 maximum.
        assert_eq!(ghost(&result, 1), Some(("RANK AAA", 1778)));
        assert_eq!(result.ranking.as_ref().map(|ranking| ranking.entries.len()), Some(1));

        let result = display(
            [GhostTargetConfig::MyBest, GhostTargetConfig::Target],
            false,
            Some(1500),
            Some(&ResolvedTarget::new("RANK AA", 1556)),
        );
        assert_eq!(ghost(&result, 0), Some(("MY BEST", 1500)));
        assert_eq!(ghost(&result, 1), Some(("RANK AA", 1556)));
    }

    #[test]
    fn missing_data_leaves_the_ghost_empty() {
        // Off, no best, a TARGET that never got a score, IR targets that were not fetched.
        let fallback = ResolvedTarget::ranking_fallback(TargetOption::IrTop, 0).unwrap();
        let result = display(
            [GhostTargetConfig::Off, GhostTargetConfig::MyBest],
            false,
            None,
            Some(&fallback),
        );
        assert_eq!(result.ghosts, [None, None]);
        let result = display(
            [GhostTargetConfig::Target, GhostTargetConfig::Option(TargetOptionConfig::IrNext)],
            false,
            None,
            Some(&fallback),
        );
        assert_eq!(result.ghosts, [None, None]);
    }

    #[test]
    fn a_blocked_ir_keeps_only_fixed_ranks() {
        // Judge plugin plays: no IR list, no IR / rival target, no best; fixed ranks stay.
        let result = display(
            [
                GhostTargetConfig::Option(TargetOptionConfig::IrTop),
                GhostTargetConfig::Option(TargetOptionConfig::Max),
            ],
            true,
            None,
            None,
        );
        assert!(result.ranking.is_none());
        assert_eq!(ghost(&result, 0), None);
        assert_eq!(ghost(&result, 1), Some(("MAX", 2000)));
    }

    #[test]
    fn rank_next_uses_the_best_it_is_given() {
        let result = display(
            [GhostTargetConfig::Option(TargetOptionConfig::RankNext), GhostTargetConfig::Off],
            false,
            Some(1500),
            None,
        );
        assert_eq!(
            result.ghosts[0].as_ref().map(|ghost| ghost.ex_score),
            Some(TargetOption::rank_next_ex_score(1000, 1500))
        );
    }
}
