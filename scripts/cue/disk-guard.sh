#!/bin/sh
# Keeps 16 GiB free on the machine of the self-hosted cue runners between jobs, the floor
# .github/actions/setup/action.yml applies when a job starts. Installed as root with the
# cataly-ci-disk-guard service and timer beside this file (see CONTRIBUTING.md), it runs every
# 5 minutes:
#
#   sh disk-guard.sh [--dry-run]
#
# Below the floor it removes the least recently used Cargo target folders under
# ~runner/.cache/cataly-ci/targets, never one in use: a folder a process builds into
# (CARGO_TARGET_DIR) or works in, or the newest folder of a runner whose job is running. While
# still below the floor, it removes the runner user's entries in /tmp older than 6 hours (a job
# ends within 2). Above the floor it does nothing.
#
# --dry-run removes nothing: it prints what it would remove.
#
# CATALY_DISK_FLOOR_GIB overrides the floor (for a dry run).
set -eu
export LC_ALL=C

RUNNER_HOME=/home/runner
ROOT=$RUNNER_HOME/.cache/cataly-ci/targets
FLOOR_KIB=$((${CATALY_DISK_FLOOR_GIB:-16} * 1024 * 1024))

dry=
[ "${1:-}" = --dry-run ] && dry=1
[ -d "$ROOT" ] || exit 0

free_kib() { df -Pk "$ROOT" | awk 'NR == 2 { print $4 }'; }
low() { [ "$(free_kib)" -lt "$FLOOR_KIB" ]; }
remove() {
	echo "$(df -Ph "$ROOT" | awk 'NR == 2 { print $4 }') free: removing $1"
	[ -n "$dry" ] || rm -rf "$1"
}

low || exit 0

busy=$(
	for p in /proc/[0-9]*; do
		readlink "$p/cwd" 2>/dev/null || true
		tr '\0' '\n' 2>/dev/null <"$p/environ" | sed -n 's/^CARGO_TARGET_DIR=//p' || true
	done
	for r in "$RUNNER_HOME"/actions-runner*; do
		name=$(jq -r .agentName "$r/.runner" 2>/dev/null) || continue
		pgrep -f "^$r/bin/Runner.Worker" >/dev/null || continue
		name=$(printf '%s' "$name" | tr -c 'A-Za-z0-9._-' '_')
		find "$ROOT/$name" -mindepth 1 -maxdepth 1 -type d -printf '%T@ %p\n' 2>/dev/null |
			sort -rn | head -n 1 | cut -d ' ' -f 2-
	done
)
in_use() {
	printf '%s\n' "$busy" | sed 's:/*$::' | awk -v f="$1" '$0 == f || index($0, f "/") == 1 { found = 1 } END { exit !found }'
}

find "$ROOT" -mindepth 2 -maxdepth 2 -type d -printf '%T@ %p\n' | sort -n | cut -d ' ' -f 2- |
	while IFS= read -r dir; do
		low || break
		in_use "$dir" && continue
		remove "$dir"
	done

if low; then
	find /tmp -mindepth 1 -maxdepth 1 -user runner ! -type s -mmin +360 |
		while IFS= read -r entry; do
			low || break
			remove "$entry"
		done
fi

low && echo "still below the floor: $(df -Ph "$ROOT" | awk 'NR == 2 { print $4 }') free" >&2
exit 0
