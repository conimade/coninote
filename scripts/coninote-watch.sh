#!/usr/bin/env bash
# ConiNote SSH Real-Time Remote Linux Directory Watcher
# Place in your Linux server and run over SSH or systemd:
#   ./coninote-watch.sh ~/coninote
# Emits CHANGE|<filename>|<mtime> lines whenever any .md note is modified.

set -euo pipefail
TARGET_DIR="${1:-$HOME/coninote}"
NOTES_DIR="$TARGET_DIR/notes"
mkdir -p "$NOTES_DIR" "$TARGET_DIR/attachments"

echo "READY|$NOTES_DIR"
if command -v inotifywait >/dev/null 2>&1; then
  inotifywait -m -e close_write,moved_to,create,delete --format '%e|%f' "$NOTES_DIR" | while IFS='|' read -r evt file; do
    [[ "$file" == *.md ]] || continue
    mtime=$(stat -c %Y "$NOTES_DIR/$file" 2>/dev/null || echo 0)
    echo "CHANGE|$file|$mtime|$evt"
  done
else
  # Portable polling fallback if inotify-tools is not installed
  declare -A LAST
  while true; do
    for f in "$NOTES_DIR"/*.md; do
      [ -f "$f" ] || continue
      base=$(basename "$f")
      mtime=$(stat -c %Y "$f" 2>/dev/null || echo 0)
      if [[ "${LAST[$base]:-}" != "$mtime" ]]; then
        LAST["$base"]="$mtime"
        echo "CHANGE|$base|$mtime|POLL"
      fi
    done
    sleep 1
  done
fi
