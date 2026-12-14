//! 編集画面の文言。確認の一覧・結果・断られた操作を、画面の言語の文章にする。

use bmz_nonstop::{EditError, Issue, IssueKind, RecipeError};

use super::super::{FluentArgs, Localizer};
use crate::nonstop_editor::session::Status;

/// `1:23.456`（分:秒.ミリ秒）。負の値は 0 として扱う。
pub(super) fn fmt_ms(ms: i64) -> String {
    let ms = ms.max(0);
    format!("{}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

/// `1:23`（分:秒）。長さの表示用。
pub(super) fn fmt_len(ms: i64) -> String {
    let secs = ms.max(0) / 1000;
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn with(text: Localizer, key: &str, set: impl FnOnce(&mut FluentArgs<'static>)) -> String {
    let mut args = FluentArgs::new();
    set(&mut args);
    text.format(key, &args)
}

/// 確認の一覧の1項目の文章。
pub(super) fn issue_text(issue: &Issue, text: Localizer) -> String {
    let at = |text: Localizer, key: &str| {
        with(text, key, |args| {
            args.set("time", fmt_ms(issue.set_time_ms.unwrap_or(0)));
        })
    };
    match &issue.kind {
        IssueKind::SongMissing => text.text("nonstop-editor-issue-song-missing"),
        IssueKind::RangeOutsideChart { in_ms, chart_end_ms } => {
            with(text, "nonstop-editor-issue-range-outside", |args| {
                args.set("start", fmt_ms(*in_ms));
                args.set("end", fmt_ms(*chart_end_ms));
            })
        }
        IssueKind::LongNoteCrossesHandoff => at(text, "nonstop-editor-issue-long-handoff"),
        IssueKind::LongNoteCrossesRange => at(text, "nonstop-editor-issue-long-range"),
        IssueKind::EmptySet => text.text("nonstop-editor-issue-empty-set"),
        IssueKind::EmptyRange { .. } => text.text("nonstop-editor-issue-empty-range"),
        IssueKind::KeyModeMismatch { .. } => text.text("nonstop-editor-issue-key-mode"),
        IssueKind::NoPlayableNotes => text.text("nonstop-editor-issue-no-notes"),
        IssueKind::JudgeRankApproximated => text.text("nonstop-editor-issue-rank-approximated"),
        IssueKind::UnsupportedFreeZone => text.text("nonstop-editor-issue-free-zone"),
        IssueKind::UnsupportedConditional => text.text("nonstop-editor-issue-conditional"),
        IssueKind::HandoffOutsideOverlap { .. } => {
            text.text("nonstop-editor-issue-handoff-outside")
        }
        other => with(text, "nonstop-editor-issue-other", |args| {
            args.set("detail", other.to_string());
        }),
    }
}

fn edit_error_text(error: &EditError, text: Localizer) -> String {
    match error {
        EditError::KeyModeMismatch { .. } => text.text("nonstop-editor-error-key-mode"),
        EditError::TooManyTracks(max) => with(text, "nonstop-editor-error-too-many", |args| {
            args.set("max", *max as i64);
        }),
        EditError::InvalidRange => text.text("nonstop-editor-error-range"),
        EditError::GainOutOfRange => text.text("nonstop-editor-error-gain"),
        EditError::TotalScaleOutOfRange => text.text("nonstop-editor-error-total"),
        EditError::LengthOutOfRange => text.text("nonstop-editor-error-length"),
        EditError::HandoffOutsideOverlap => text.text("nonstop-editor-error-handoff"),
        EditError::InvalidChart | EditError::NoSuchTrack(_) | EditError::NoSuchJoin(_) => {
            text.text("nonstop-editor-error-chart")
        }
    }
}

fn recipe_error_text(error: &RecipeError, text: Localizer) -> String {
    match error {
        RecipeError::NotARecipe(_) => text.text("nonstop-editor-recipe-not-recipe"),
        RecipeError::UnsupportedVersion { .. } => text.text("nonstop-editor-recipe-newer"),
        RecipeError::Empty => text.text("nonstop-editor-recipe-empty"),
        RecipeError::TooLarge { .. }
        | RecipeError::TooManyTracks { .. }
        | RecipeError::InvalidSha256 { .. }
        | RecipeError::JoinCountMismatch { .. } => {
            with(text, "nonstop-editor-recipe-invalid", |args| {
                args.set("detail", error.to_string());
            })
        }
    }
}

/// 結果の文章と、失敗かどうか。
pub(super) fn status_text(status: &Status, text: Localizer) -> (String, bool) {
    match status {
        Status::Saved => (text.text("nonstop-editor-status-saved"), false),
        Status::Deleted => (text.text("nonstop-editor-status-deleted"), false),
        Status::Duplicated => (text.text("nonstop-editor-status-duplicated"), false),
        Status::RecipeCopied => (text.text("nonstop-editor-status-recipe-copied"), false),
        Status::RecipeImported { missing } => (
            with(text, "nonstop-editor-status-recipe-imported", |args| {
                args.set("missing", *missing as i64);
            }),
            false,
        ),
        Status::DraftRestored => (text.text("nonstop-editor-status-draft-restored"), false),
        Status::Rejected(error) => (edit_error_text(error, text), true),
        Status::RecipeRejected(error) => (recipe_error_text(error, text), true),
        Status::Failed(message) => (
            with(text, "nonstop-editor-status-failed", |args| {
                args.set("error", message.clone());
            }),
            true,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_shown_as_minutes_seconds_and_milliseconds() {
        assert_eq!(fmt_ms(0), "0:00.000");
        assert_eq!(fmt_ms(83_456), "1:23.456");
        assert_eq!(fmt_ms(-5), "0:00.000");
        assert_eq!(fmt_ms(3_600_000), "60:00.000");
        assert_eq!(fmt_len(83_456), "1:23");
        assert_eq!(fmt_len(-1), "0:00");
    }
}
