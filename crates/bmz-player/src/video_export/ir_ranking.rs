//! `--ir-ranking`: the IR list a Play skin shows, fetched once before the video starts.
//!
//! Read only. Nothing is sent to the IR besides the ranking request, and IR / rival
//! targets and ghosts are not resolved from it.

use std::sync::Arc;

use bmz_core::time::TimeUs;
use bmz_render::snapshot::{PlayIrDisplay, PlayIrError, PlayIrRanking, PlayIrState};

use super::*;
use crate::{
    config::{load::load_profile_config, profile_config::IrConfig},
    ir::{folder_privacy::check_chart, provider_key, ranking::ChartRankingQuery},
    screens::select_ir::{fetch_play_ir_ranking, play_ir_failure, play_ir_status},
    storage::common::hash_to_hex,
};

/// What the skin sees for the whole video. A failure leaves the video exporting, with the
/// same state a skin shows in live play.
pub(super) fn load(
    paths: &AppPaths,
    chart_path: &Path,
    prepared: &prepare::Prepared,
    judge_plugin: bool,
) -> PlayIrDisplay {
    let locale = prepared.profile.ui.locale();
    let (state, error, ranking) = match fetch(paths, chart_path, prepared, judge_plugin) {
        Ok(Some(ranking)) => {
            crate::stdio::stderr_line(format_args!("IR ranking: {} rows", ranking.entries.len()));
            (PlayIrState::Ready, PlayIrError::None, Some(Arc::new(ranking)))
        }
        Ok(None) => (PlayIrState::Off, PlayIrError::None, None),
        Err(error) => match play_ir_failure(&error) {
            Some(kind) => {
                crate::stdio::stderr_line(format_args!(
                    "Warning: IR ranking could not be fetched; exporting without it: {error:#}"
                ));
                (PlayIrState::Failed, kind, None)
            }
            None => {
                crate::stdio::stderr_line(format_args!(
                    "IR ranking: IR is disabled for this chart's folder"
                ));
                (PlayIrState::Off, PlayIrError::None, None)
            }
        },
    };
    let resolved_at = (state != PlayIrState::Off).then_some(TimeUs(0));
    PlayIrDisplay {
        ranking,
        ghosts: Default::default(),
        status: play_ir_status(state, error, resolved_at, locale),
    }
}

/// `Ok(None)`: this export has no IR list (no usable IR, or a judge plugin play).
fn fetch(
    paths: &AppPaths,
    chart_path: &Path,
    prepared: &prepare::Prepared,
    judge_plugin: bool,
) -> Result<Option<PlayIrRanking>> {
    if judge_plugin {
        crate::stdio::stderr_line(format_args!("IR ranking: not used for judge plugin plays"));
        return Ok(None);
    }
    // Queued exports carry a profile without IR settings, so read them from disk.
    let profile_paths = crate::paths::resolve_profile_paths(paths, &prepared.profile.id)?;
    let ir = load_profile_config(&profile_paths.profile_toml)?.ir;
    let identity = &prepared.play.session.chart.identity;
    let Some(query) = query(
        &ir,
        &profile_paths.root_dir,
        prepared.play.score_key,
        hash_to_hex(&identity.file_md5),
        prepared.play.session.scored_total_notes,
    ) else {
        crate::stdio::stderr_line(format_args!(
            "IR ranking: the profile has no IR that video export can use"
        ));
        return Ok(None);
    };
    check_chart(
        &profile_paths.root_dir,
        Some(chart_path),
        Some(&query.chart_sha256_hex),
        query.chart_md5_hex.as_deref(),
    )?;
    crate::stdio::stderr_line(format_args!("Fetching IR ranking..."));
    // Export runs synchronously, possibly on a thread that already drives a runtime.
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?
                    .block_on(fetch_play_ir_ranking(&query))
            })
            .join()
            .map_err(|_| anyhow::anyhow!("IR ranking fetch stopped unexpectedly"))?
    })
    .map(Some)
}

fn query(
    ir: &IrConfig,
    profile_root: &Path,
    key: crate::storage::score_db::ScoreKey,
    chart_md5_hex: String,
    total_notes: u32,
) -> Option<ChartRankingQuery> {
    let provider = provider_key::primary_provider_config(ir)?;
    let name = provider_key::configured_provider_key(provider)?;
    Some(ChartRankingQuery {
        bms_ir_session: crate::ir::bms_ir::RankingSession::for_provider(provider),
        total_notes: Some(total_notes),
        local_score_id: None,
        profile_root: profile_root.to_path_buf(),
        provider: name.to_string(),
        base_url: provider.base_url.clone(),
        chart_sha256_hex: hash_to_hex(&key.chart_sha256),
        chart_md5_hex: Some(chart_md5_hex),
        ln_policy: key.ln_policy,
        double_option: key.double_option,
        rule_mode: key.rule_mode,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_without_ir_has_no_query() {
        let key = crate::storage::score_db::ScoreKey::with_options(
            [1; 32],
            crate::ln_policy::LnScorePolicy::AutoLn,
            Default::default(),
            bmz_gameplay::rule::RuleMode::Beatoraja,
        );
        assert!(query(&IrConfig::default(), Path::new("profile"), key, String::new(), 0).is_none());
    }
}
