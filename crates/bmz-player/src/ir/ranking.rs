//! Screen-independent ranking transport. UI caches and submission attempts stay in screens.
use super::bmz_official::{BmzOfficialIrClient, IrCourseRankingRequest, IrRankingRequest};
use super::sync::ensure_fresh_credentials;
use super::types::{IrCourseRankingResult, IrRankingResult, IrRankingScope};
use crate::ln_policy::LnScorePolicy;
use crate::select_options::DoubleOptionScoreBucket;
use bmz_gameplay::rule::RuleMode;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ChartRankingQuery {
    pub(crate) local_score_id: Option<i64>,
    pub profile_root: PathBuf,
    pub provider: String,
    pub base_url: String,
    pub chart_sha256_hex: String,
    /// Lowercase 32-digit MD5 of the chart file, including BMSON. `None` only when
    /// the file MD5 is unknown, e.g. a select row outside the library whose table
    /// data has no MD5.
    pub chart_md5_hex: Option<String>,
    pub ln_policy: LnScorePolicy,
    pub double_option: DoubleOptionScoreBucket,
    pub rule_mode: RuleMode,
    pub bokutachi_game: Option<super::bokutachi::Game>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CourseRankingTarget {
    pub(crate) library_course_id: Option<i64>,
    pub(crate) local_course_score_id: Option<i64>,
    pub course_hash: String,
    pub rian_course_hash_v1: String,
    pub bms_ir_course_key: Option<String>,
    pub gauge: String,
    pub ln_policy: String,
    pub rule_mode: RuleMode,
}

pub(crate) async fn fetch_course_ranking(
    profile_root: &Path,
    provider: &str,
    base_url: &str,
    target: &CourseRankingTarget,
) -> anyhow::Result<IrCourseRankingResult> {
    let check = || {
        super::folder_privacy::check_course(
            profile_root,
            target.library_course_id,
            target.local_course_score_id,
        )
    };
    check()?;
    if crate::ir::bokutachi::is_provider(provider) {
        return Err(crate::ir::bokutachi::unsupported());
    }
    let now = now_unix_seconds();
    if crate::ir::rian_ir::is_rian_ir_provider(provider) {
        let credentials =
            ensure_fresh_credentials(profile_root, provider, base_url, now).await.ok();
        check()?;
        return crate::ir::rian_ir::RianIrClient::new(base_url)?
            .fetch_course_ranking(
                &target.rian_course_hash_v1,
                crate::ir::rian_ir::body_for_rule_mode(target.rule_mode),
                crate::ir::rian_ir::RIAN_IR_RANKING_LIMIT,
                credentials.as_ref().map(|credentials| credentials.account_id.as_str()),
            )
            .await;
    }
    if crate::ir::bms_ir::is_bms_ir_provider(provider) {
        let credentials = ensure_fresh_credentials(profile_root, provider, base_url, now).await?;
        return crate::ir::bms_ir::BmsIrClient::new(base_url)?
            .with_privacy(super::folder_privacy::RequestPrivacy::Course {
                profile_root: profile_root.to_owned(),
                library_course_id: target.library_course_id,
                local_course_score_id: target.local_course_score_id,
            })
            .fetch_course_ranking(
                &target.course_hash,
                target.bms_ir_course_key.as_deref().unwrap_or(""),
                &IrCourseRankingRequest {
                    gauge: target.gauge.clone(),
                    ln_policy: target.ln_policy.clone(),
                    limit: 20,
                },
                target.rule_mode,
                &credentials.account_id,
                &credentials.access_token,
            )
            .await;
    }
    let mut client = BmzOfficialIrClient::anonymous(base_url)?;
    // Global course ranking works anonymously; a signed-in request also returns
    // the player's own rank and the total.
    if let Ok(credentials) = ensure_fresh_credentials(profile_root, provider, base_url, now).await {
        client.set_access_token(credentials.access_token);
    }
    check()?;
    client
        .fetch_course_ranking(
            &target.course_hash,
            &IrCourseRankingRequest {
                gauge: target.gauge.clone(),
                ln_policy: target.ln_policy.clone(),
                limit: 20,
            },
        )
        .await
}

pub(crate) async fn fetch_ranking(
    query: &ChartRankingQuery,
    scope: IrRankingScope,
) -> anyhow::Result<IrRankingResult> {
    let limit = result_ranking_limit(&query.provider);
    fetch_ranking_with_limit(query, scope, limit).await
}

pub(crate) fn result_ranking_limit(provider: &str) -> u32 {
    if crate::ir::rian_ir::is_rian_ir_provider(provider) {
        crate::ir::rian_ir::RIAN_IR_RANKING_LIMIT
    } else if super::bokutachi::is_provider(provider) {
        super::bokutachi::RANKING_LIMIT
    } else {
        crate::ir::types::default_ranking_limit()
    }
}

pub(crate) async fn fetch_ranking_with_limit(
    query: &ChartRankingQuery,
    scope: IrRankingScope,
    limit: u32,
) -> anyhow::Result<IrRankingResult> {
    fetch_ranking_page(query, scope, limit, 0, crate::ir::rian_ir::RIAN_IR_RANKING_LIMIT).await
}

/// Fetches the whole global ranking of a chart in one BMS-IR request, without a row
/// limit.
///
/// `Ok(None)`: this IR cannot serve it (or the answer was unusable); page with
/// [`fetch_full_ranking`]. `Err`: the IR refused in a way that more requests would not
/// help (not signed in, rate limited, busy), so nothing else should be sent.
pub(crate) async fn fetch_ranking_list(
    query: &ChartRankingQuery,
    support: &super::bms_ir::RankingListSupport,
) -> anyhow::Result<Option<bmz_render::snapshot::PlayIrRanking>> {
    if !crate::ir::bms_ir::is_bms_ir_provider(&query.provider) {
        return Ok(None);
    }
    let guard = chart_privacy(query);
    guard.check()?;
    let credentials = ensure_fresh_credentials(
        &query.profile_root,
        &query.provider,
        &query.base_url,
        now_unix_seconds(),
    )
    .await?;
    crate::ir::bms_ir::BmsIrClient::new(&query.base_url)?
        .with_privacy(guard)
        .try_ranking_list(
            &query.chart_sha256_hex,
            query.chart_md5_hex.as_deref(),
            &IrRankingRequest {
                scope: IrRankingScope::Global,
                ln_policy: query.ln_policy.as_str().to_string(),
                double_option: query.double_option,
                rule_mode: query.rule_mode,
                limit: 0,
                offset: 0,
            },
            &credentials.account_id,
            &credentials.access_token,
            support,
        )
        .await
}

fn chart_privacy(query: &ChartRankingQuery) -> super::folder_privacy::RequestPrivacy {
    super::folder_privacy::RequestPrivacy::Chart {
        profile_root: query.profile_root.clone(),
        local_score_id: query.local_score_id,
        sha256: Some(query.chart_sha256_hex.clone()),
        md5: query.chart_md5_hex.clone(),
    }
}

/// The most rows asked per request. The BMZ IR server clamps `limit` to 200.
pub(crate) const FULL_RANKING_PAGE_SIZE: u32 = 200;
/// The most rows [`fetch_full_ranking`] collects, however many players the IR has.
/// 25 requests at the page size. It keeps the pre-play fetch and the list bounded.
pub(crate) const FULL_RANKING_MAX_ROWS: u32 = 5_000;
/// The most requests [`fetch_full_ranking`] sends. Guards against a server that keeps
/// answering `has_more` or repeats rows.
const FULL_RANKING_MAX_PAGES: u32 = 40;

/// Fetches the whole global ranking of a chart, paging while the IR reports more rows.
///
/// Read only (GET, or the read-only ranking POST of BMS-IR). It follows the rows the IR
/// returns (not the requested size) so a server with a smaller page limit still works, and
/// stops at [`FULL_RANKING_MAX_ROWS`] rows. rianIR returns every row in one response and
/// Bokutachi caps at its own limit, so those are one request.
pub(crate) async fn fetch_full_ranking(
    query: &ChartRankingQuery,
) -> anyhow::Result<IrRankingResult> {
    let single_response = crate::ir::rian_ir::is_rian_ir_provider(&query.provider)
        || crate::ir::bokutachi::is_provider(&query.provider);
    let page_size = if single_response {
        // rianIR: the response holds every row; Bokutachi clamps this to its own limit.
        FULL_RANKING_MAX_ROWS
    } else {
        FULL_RANKING_PAGE_SIZE
    };
    collect_full_ranking(!single_response, |offset| {
        fetch_ranking_page(query, IrRankingScope::Global, page_size, offset, FULL_RANKING_MAX_ROWS)
    })
    .await
}

/// Joins pages from `fetch_page(offset)` into one result. See [`fetch_full_ranking`].
pub(crate) async fn collect_full_ranking<F, Fut>(
    paged: bool,
    mut fetch_page: F,
) -> anyhow::Result<IrRankingResult>
where
    F: FnMut(u32) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<IrRankingResult>>,
{
    let mut merged = fetch_page(0).await?;
    if !paged {
        return Ok(merged);
    }
    let mut seen: std::collections::HashSet<String> =
        merged.ranking.entries.iter().map(|entry| entry.player.id.clone()).collect();
    let mut pages = 1;
    let mut next_offset = next_page_offset(&merged, 0);
    let mut more = next_offset > 0 && page_has_more(&merged, next_offset);
    while more && pages < FULL_RANKING_MAX_PAGES && next_offset < FULL_RANKING_MAX_ROWS {
        let page = fetch_page(next_offset).await?;
        pages += 1;
        let advanced = next_page_offset(&page, next_offset);
        more = advanced > next_offset && page_has_more(&page, advanced);
        next_offset = advanced;
        if merged.ranking.self_summary.is_none() {
            merged.ranking.self_summary = page.ranking.self_summary;
        }
        // The IR appends the player's own row to every page; keep one row per player.
        merged
            .ranking
            .entries
            .extend(page.ranking.entries.into_iter().filter(|e| seen.insert(e.player.id.clone())));
    }
    // Rows stay in rank order; the own row the IR appended to an early page moves to its place.
    merged.ranking.entries.sort_by_key(|entry| entry.rank);
    merged.ranking.entries.truncate(FULL_RANKING_MAX_ROWS as usize);
    if let Some(pagination) = merged.ranking.pagination.as_mut() {
        pagination.offset = 0;
        pagination.limit = merged.ranking.entries.len() as u32;
        pagination.has_more =
            pagination.total.is_some_and(|total| (merged.ranking.entries.len() as u32) < total);
    }
    Ok(merged)
}

/// The offset after `page`, which was requested at `offset`. Uses the page size the IR
/// applied (it may be smaller than asked); without one, the rows returned. An extra row
/// the IR appends for the player's own record does not move the offset.
fn next_page_offset(page: &IrRankingResult, offset: u32) -> u32 {
    let applied = page
        .ranking
        .pagination
        .map(|pagination| pagination.limit)
        .filter(|limit| *limit > 0)
        .unwrap_or(page.ranking.entries.len() as u32);
    let rows = (page.ranking.entries.len() as u32).min(applied);
    offset.saturating_add(rows)
}

/// Whether rows remain after the first `fetched` rows, by what the IR reported.
fn page_has_more(page: &IrRankingResult, fetched: u32) -> bool {
    match page.ranking.pagination {
        Some(pagination) => match pagination.total {
            Some(total) => fetched < total,
            None => pagination.has_more,
        },
        None => false,
    }
}

/// One page, with the signed-in account's ID added to the IR's `self`.
async fn fetch_ranking_page(
    query: &ChartRankingQuery,
    scope: IrRankingScope,
    limit: u32,
    offset: u32,
    rian_cap: u32,
) -> anyhow::Result<IrRankingResult> {
    let mut result = request_ranking_page(query, scope, limit, offset, rian_cap).await?;
    if let Some(own) = result.ranking.self_summary.as_mut()
        && let Ok(Some(credentials)) = super::credentials::load_credentials(
            &query.profile_root,
            &query.provider,
            &query.base_url,
        )
        && !credentials.account_id.is_empty()
    {
        own.player_id = Some(credentials.account_id);
    }
    Ok(result)
}

async fn request_ranking_page(
    query: &ChartRankingQuery,
    scope: IrRankingScope,
    limit: u32,
    offset: u32,
    rian_cap: u32,
) -> anyhow::Result<IrRankingResult> {
    let guard = chart_privacy(query);
    guard.check()?;
    if crate::ir::bokutachi::is_provider(&query.provider) {
        anyhow::ensure!(scope == IrRankingScope::Global, "{}", super::bokutachi::unsupported());
        let Some(game) = query.bokutachi_game else {
            return Err(super::bokutachi::unsupported());
        };
        let account_id = super::credentials::load_credentials(
            &query.profile_root,
            &query.provider,
            &query.base_url,
        )
        .ok()
        .flatten()
        .and_then(|credentials| credentials.account_id.parse().ok());
        return super::bokutachi::BokutachiClient::new(&query.base_url)?
            .with_privacy(guard)
            .fetch_chart_ranking(game, &query.chart_sha256_hex, limit, account_id)
            .await;
    }
    let now = now_unix_seconds();
    if crate::ir::rian_ir::is_rian_ir_provider(&query.provider) {
        let credentials =
            ensure_fresh_credentials(&query.profile_root, &query.provider, &query.base_url, now)
                .await
                .ok();
        guard.check()?;
        return crate::ir::rian_ir::RianIrClient::new(&query.base_url)?
            .fetch_ranking(
                &query.chart_sha256_hex,
                crate::ir::rian_ir::body_for_rule_mode(query.rule_mode),
                scope,
                limit.min(rian_cap),
                credentials.as_ref().map(|credentials| credentials.account_id.as_str()),
            )
            .await;
    }
    if crate::ir::bms_ir::is_bms_ir_provider(&query.provider) {
        let credentials =
            ensure_fresh_credentials(&query.profile_root, &query.provider, &query.base_url, now)
                .await?;
        return crate::ir::bms_ir::BmsIrClient::new(&query.base_url)?
            .with_privacy(guard)
            .fetch_ranking(
                &query.chart_sha256_hex,
                query.chart_md5_hex.as_deref(),
                &IrRankingRequest {
                    scope,
                    ln_policy: query.ln_policy.as_str().to_string(),
                    double_option: query.double_option,
                    rule_mode: query.rule_mode,
                    limit,
                    offset,
                },
                &credentials.account_id,
                &credentials.access_token,
            )
            .await;
    }
    let mut client = BmzOfficialIrClient::anonymous(&query.base_url)?;
    // self / rivals scope は認証必須。global は匿名でも可。
    match ensure_fresh_credentials(&query.profile_root, &query.provider, &query.base_url, now).await
    {
        Ok(credentials) => client.set_access_token(credentials.access_token),
        Err(error) if scope != IrRankingScope::Global => return Err(error),
        Err(_) => {}
    }
    guard.check()?;
    client
        .fetch_ranking(
            &query.chart_sha256_hex,
            &IrRankingRequest {
                scope,
                ln_policy: query.ln_policy.as_str().to_string(),
                double_option: query.double_option,
                rule_mode: query.rule_mode,
                limit,
                offset,
            },
        )
        .await
}

pub(crate) async fn fetch_bms_ir_battle_ghost(
    profile_root: &Path,
    provider: &str,
    base_url: &str,
    score_id: &str,
    chart_sha256: &[u8; 32],
) -> anyhow::Result<Option<Vec<bmz_core::judge::Judge>>> {
    let credentials =
        ensure_fresh_credentials(profile_root, provider, base_url, now_unix_seconds()).await?;
    super::folder_privacy::check_chart(
        profile_root,
        None,
        Some(&crate::storage::common::hash_to_hex(chart_sha256)),
        None,
    )?;
    super::bms_ir::BmsIrClient::new(base_url)?
        .fetch_battle_ghost(score_id, &credentials.account_id, &credentials.access_token)
        .await
}

fn now_unix_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod full_ranking_tests {
    use super::*;
    use crate::ir::types::{
        IrRankingBody, IrRankingChartRef, IrRankingEntry, IrRankingPagination, IrRankingPlayer,
        IrRankingScore, IrRankingSelfRef,
    };
    use std::cell::RefCell;

    fn entry(rank: u32) -> IrRankingEntry {
        IrRankingEntry {
            rank,
            scope_rank: None,
            player: IrRankingPlayer {
                id: format!("p{rank}"),
                display_name: format!("player {rank}"),
            },
            score: IrRankingScore {
                score_id: None,
                clear: "Hard".to_string(),
                ex_score: 10_000u32.saturating_sub(rank),
                max_combo: 1,
                min_bp: 0,
                min_cb: 0,
                gauge: None,
                arrange_1p: None,
                arrange_2p: None,
                random_seed: None,
                seed_scheme: None,
                double_option: None,
                verification: None,
                judges: None,
                device_type: None,
                played_at: None,
            },
        }
    }

    /// A server with `total` rows that serves at most `server_max` rows per page and, like
    /// the BMZ IR, appends the player's own row (rank `self_rank`) when it is off the page.
    fn page(
        total: u32,
        offset: u32,
        requested: u32,
        server_max: u32,
        self_rank: Option<u32>,
    ) -> IrRankingResult {
        let limit = requested.min(server_max);
        let end = (offset + limit).min(total);
        let mut entries: Vec<_> = (offset + 1..=end).map(entry).collect();
        if let Some(rank) = self_rank.filter(|rank| *rank > end || *rank <= offset) {
            entries.push(entry(rank));
        }
        IrRankingResult {
            chart: IrRankingChartRef { sha256: "00".repeat(32) },
            ranking: IrRankingBody {
                scope: IrRankingScope::Global,
                entries,
                clear_rate: None,
                self_summary: self_rank.map(|rank| IrRankingSelfRef {
                    rank,
                    score_id: None,
                    player_id: None,
                }),
                pagination: Some(IrRankingPagination {
                    limit,
                    offset,
                    total: Some(total),
                    has_more: offset + limit < total,
                }),
            },
        }
    }

    async fn collect(
        total: u32,
        server_max: u32,
        self_rank: Option<u32>,
    ) -> (IrRankingResult, Vec<u32>) {
        let offsets = RefCell::new(Vec::new());
        let result = collect_full_ranking(true, |offset| {
            offsets.borrow_mut().push(offset);
            let result = page(total, offset, FULL_RANKING_PAGE_SIZE, server_max, self_rank);
            async move { Ok(result) }
        })
        .await
        .unwrap();
        (result, offsets.into_inner())
    }

    fn ranks(result: &IrRankingResult) -> Vec<u32> {
        result.ranking.entries.iter().map(|entry| entry.rank).collect()
    }

    #[tokio::test]
    async fn pages_until_every_row_is_collected() {
        let (result, offsets) = collect(450, 200, None).await;
        assert_eq!(offsets, [0, 200, 400]);
        assert_eq!(ranks(&result), (1..=450).collect::<Vec<_>>());
        let pagination = result.ranking.pagination.unwrap();
        assert_eq!((pagination.total, pagination.has_more), (Some(450), false));
    }

    #[tokio::test]
    async fn a_short_ranking_is_one_request() {
        let (result, offsets) = collect(37, 200, None).await;
        assert_eq!(offsets, [0]);
        assert_eq!(result.ranking.entries.len(), 37);
    }

    #[tokio::test]
    async fn a_smaller_server_page_limit_is_followed() {
        let (result, offsets) = collect(250, 100, None).await;
        assert_eq!(offsets, [0, 100, 200]);
        assert_eq!(ranks(&result), (1..=250).collect::<Vec<_>>());
    }

    #[tokio::test]
    async fn the_appended_own_row_is_kept_once_and_does_not_shift_pages() {
        let (result, offsets) = collect(450, 200, Some(430)).await;
        assert_eq!(offsets, [0, 200, 400]);
        assert_eq!(ranks(&result), (1..=450).collect::<Vec<_>>());
        assert_eq!(result.ranking.self_summary.unwrap().rank, 430);
        // A player ranked below the first page is on it exactly once.
        let (low, _) = collect(450, 200, Some(449)).await;
        assert_eq!(low.ranking.entries.iter().filter(|e| e.player.id == "p449").count(), 1);
    }

    #[tokio::test]
    async fn collection_stops_at_the_row_cap() {
        let (result, offsets) = collect(FULL_RANKING_MAX_ROWS * 2, 200, None).await;
        assert_eq!(result.ranking.entries.len(), FULL_RANKING_MAX_ROWS as usize);
        assert_eq!(offsets.len(), (FULL_RANKING_MAX_ROWS / FULL_RANKING_PAGE_SIZE) as usize);
        let pagination = result.ranking.pagination.unwrap();
        assert!(pagination.has_more);
    }

    #[tokio::test]
    async fn a_server_that_never_advances_does_not_loop() {
        // Always the same empty page that claims more rows exist.
        let calls = RefCell::new(0);
        let result = collect_full_ranking(true, |_| {
            *calls.borrow_mut() += 1;
            let mut result = page(1000, 0, 200, 200, None);
            result.ranking.entries.clear();
            async move { Ok(result) }
        })
        .await
        .unwrap();
        assert!(result.ranking.entries.is_empty());
        assert_eq!(calls.into_inner(), 1);
    }

    #[tokio::test]
    async fn unpaged_providers_make_one_request() {
        let calls = RefCell::new(0);
        let result = collect_full_ranking(false, |_| {
            *calls.borrow_mut() += 1;
            let result = page(300, 0, 100, 100, None);
            async move { Ok(result) }
        })
        .await
        .unwrap();
        assert_eq!(calls.into_inner(), 1);
        assert_eq!(result.ranking.entries.len(), 100);
    }

    #[tokio::test]
    async fn a_failed_page_fails_the_whole_fetch() {
        let result = collect_full_ranking(true, |offset| async move {
            if offset == 0 {
                Ok(page(450, 0, 200, 200, None))
            } else {
                Err(anyhow::anyhow!("offline"))
            }
        })
        .await;
        assert!(result.is_err());
    }
}
