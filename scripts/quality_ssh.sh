#!/usr/bin/env bash
# Keep full Cargo output and report both successful and unsuccessful runs.
set -euo pipefail
export DUCKTERM_REQUIRE_SSHD=1
for tool in /usr/sbin/sshd ssh-keygen ssh-agent ssh-add; do
  command -v "$tool" >/dev/null || { echo "Missing required SSH fixture: $tool" >&2; exit 1; }
done
args=()
if [[ $OSTYPE == darwin* ]]; then
  echo 'N/A: Linux-only sftp_comes_back_and_cleans_up.' >> "${GITHUB_STEP_SUMMARY:-/dev/stderr}"
  if ! command -v xauth >/dev/null; then
    echo 'Skipped: X11 cookie test (no XQuartz xauth).' >> "${GITHUB_STEP_SUMMARY:-/dev/stderr}"
    args+=(--skip windows_come_back_only_with_the_right_cookie)
  fi
fi
# Keep each integration suite separate so duplicate test names cannot hide missing coverage.
other=()
for file in tests/*.rs; do
  case $file in tests/ssh.rs|tests/roads.rs) continue;; esac
  other+=(--test "$(basename "$file" .rs)")
done
cargo test --locked --lib --bins "${other[@]}"
cargo test --locked --doc
for suite in ssh roads; do
  echo "### $suite" >> "${GITHUB_STEP_SUMMARY:-/dev/stderr}"
  cargo test --locked --test "$suite" -- --show-output --format pretty "${args[@]}" | tee /dev/stderr | python3 scripts/quality.py report
done
