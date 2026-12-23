//! ディスクの空き容量の確認と、容量不足の失敗の見分け。
//!
//! 手元の一時録画は大きいので、スコアや設定の保存に要る分を残して録る。

use std::path::Path;

/// 手元の一時録画が残しておく空き。下回ったら録画を始めず、録画中ならそこで止める。
pub const HANDCAM_RESERVE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// 動画出力を始めるのに要る、出力先の空き。出力中は一時ファイルと完成品の両方を置く。
pub const VIDEO_EXPORT_MIN_FREE_BYTES: u64 = 1024 * 1024 * 1024;

/// 失敗したあとの空きがこれより少なければ、容量不足が原因とみなす。
const EXHAUSTED_BYTES: u64 = 64 * 1024 * 1024;

/// 容量不足で始めない・続けられないときのエラー文。画面ではこの文を翻訳した文に置き換える。
pub const NOT_ENOUGH_SPACE: &str = "not enough free disk space";

/// `path`（まだ無ければ、その上の今あるフォルダ）の空き。分からなければ `None`。
pub fn available(path: &Path) -> Option<u64> {
    let existing = path.ancestors().find(|path| path.exists()).unwrap_or(Path::new("."));
    bmz_updater::process::available_space(existing).ok()
}

/// エラー文が容量不足を示しているか。FFmpeg や子プロセスの出力は文字列でしか受け取れない。
pub fn mentions_disk_full(message: &str) -> bool {
    [
        NOT_ENOUGH_SPACE,
        "No space left on device",
        "There is not enough space on the disk",
        "database or disk is full",
        "(os error 28)",
        "(os error 112)",
    ]
    .iter()
    .any(|sign| message.contains(sign))
}

/// エラーの原因が容量不足か。
pub fn is_disk_full(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|error| error.kind() == std::io::ErrorKind::StorageFull)
            || matches!(
                cause.downcast_ref::<rusqlite::Error>(),
                Some(rusqlite::Error::SqliteFailure(failure, _))
                    if failure.code == rusqlite::ErrorCode::DiskFull
            )
    }) || mentions_disk_full(&format!("{error:#}"))
}

/// `dir` への保存の失敗が、空き容量の不足によるものか。SQLite は容量不足を I/O エラーとして
/// 返すことがあるので、空きも調べる。
pub fn failed_for_space(error: &anyhow::Error, dir: &Path) -> bool {
    is_disk_full(error) || available(dir).is_some_and(|free| free < EXHAUSTED_BYTES)
}

/// 出力先の空きが足りなければ、始めずにエラーを返す。
pub fn ensure_room_for_video(output: &Path) -> anyhow::Result<()> {
    ensure_free(available(output), VIDEO_EXPORT_MIN_FREE_BYTES)
}

fn ensure_free(free: Option<u64>, needed: u64) -> anyhow::Result<()> {
    if let Some(free) = free {
        anyhow::ensure!(
            free >= needed,
            "{NOT_ENOUGH_SPACE}: {} MiB free, {} MiB needed",
            free >> 20,
            needed >> 20
        );
    }
    Ok(())
}

/// 出力の途中の失敗が容量不足なら、それと分かる文を付ける。一時ファイルを消す前に呼ぶ。
pub fn explain_export_error(error: anyhow::Error, output: &Path) -> anyhow::Error {
    if failed_for_space(&error, output) { error.context(NOT_ENOUGH_SPACE) } else { error }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_full_errors_are_recognised_through_context() {
        let io = anyhow::Error::from(std::io::Error::from(std::io::ErrorKind::StorageFull))
            .context("could not write the replay");
        assert!(is_disk_full(&io));
        let sqlite = anyhow::Error::from(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL),
            None,
        ))
        .context("insert score");
        assert!(is_disk_full(&sqlite));
        assert!(is_disk_full(&anyhow::anyhow!(
            "av_interleaved_write_frame(): No space left on device"
        )));
        assert!(!is_disk_full(&anyhow::anyhow!("chart is no longer in the library")));
    }

    #[test]
    fn video_export_needs_free_space() {
        assert!(ensure_free(None, 100).is_ok());
        assert!(ensure_free(Some(100), 100).is_ok());
        let error = ensure_free(Some(99), 100).unwrap_err();
        assert!(mentions_disk_full(&format!("{error:#}")));
    }

    #[test]
    fn free_space_is_read_for_a_folder_that_does_not_exist_yet() {
        let dir = tempfile::tempdir().unwrap();
        assert!(available(&dir.path().join("videos/new")).is_some_and(|free| free > 0));
    }
}
