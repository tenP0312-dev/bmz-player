#!/usr/bin/env bash
# Show what takes space in this checkout. Nothing is deleted unless a --clean-*
# option is given, and data/ (scores, settings, songs, videos) is never deleted.
# Works with the bash and the du that ship with macOS. See docs/development.md.
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: scripts/dev-disk-usage.sh [--clean-debug | --clean-all]

  (no option)    show sizes only
  --clean-debug  show sizes, then run `cargo clean --profile dev`
                 (development and test builds; the release build stays)
  --clean-all    show sizes, then run `cargo clean`
                 (the whole target directory; the next build starts over)
EOF
}

mode=show
case "${1:-}" in
  "") ;;
  --clean-debug) mode=debug ;;
  --clean-all) mode=all ;;
  -h | --help) usage; exit 0 ;;
  *) usage >&2; exit 2 ;;
esac
if [ "$#" -gt 1 ]; then
  usage >&2
  exit 2
fi

cd "$(dirname "$0")/.."

# Sizes of the given paths, largest first. Missing paths are skipped.
sizes() {
  local path
  for path in "$@"; do
    if [ -e "$path" ]; then
      du -sk "$path" 2>/dev/null || true
    fi
  done | sort -rn | awk -F '\t' '{ printf "%9.1f MB  %s\n", $1 / 1024, $2 }'
}

target="${CARGO_TARGET_DIR:-target}"

echo "== Build output: $target (safe to delete; rebuilt by cargo)"
sizes "$target"
sizes "$target"/* "$target"/*/incremental "$target"/*/deps "$target"/*/build

echo
echo "== data/ (your scores, settings and songs; this script never deletes it)"
sizes data
sizes data/*

echo
echo "== Other local folders"
sizes .git .local .cache node_modules .nuxt .output .wrangler

if command -v git >/dev/null 2>&1; then
  worktrees="$(git worktree list --porcelain 2>/dev/null | sed -n 's/^worktree //p' || true)"
  if [ "$(printf '%s\n' "$worktrees" | wc -l)" -gt 1 ]; then
    echo
    echo "== Git worktrees (each one can have its own target/)"
    printf '%s\n' "$worktrees" | while IFS= read -r worktree; do
      sizes "$worktree" "$worktree/target"
    done
  fi
fi

case "$mode" in
  debug)
    echo
    cargo clean --profile dev
    ;;
  all)
    echo
    cargo clean
    ;;
  show)
    echo
    echo "Nothing was deleted. To free space: --clean-debug or --clean-all."
    ;;
esac
