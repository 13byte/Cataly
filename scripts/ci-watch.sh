#!/bin/sh
# Runs failed ci jobs of open pull requests again. `.github/workflows/ci-watch.yml` runs it when a
# ci run finishes, every 15 minutes and on dispatch:
#
#   sh scripts/ci-watch.sh [--dry-run]
#
# For each open pull request whose newest ci run on its head commit ended in failure or timed out on
# its first or second attempt, the failed jobs run again. A third failure stays for a person to
# read. It never merges: merging is the owner's decision.
#
# The 15-minute sweep is what follows a rerun: a run started with the workflow token does not start
# this workflow again when it finishes.
#
# --dry-run changes nothing: it prints each rerun it would start.
#
# Needs gh (authenticated through GH_TOKEN), jq and GITHUB_REPOSITORY=<owner>/<name>.
set -eu
export LC_ALL=C

ATTEMPTS=3

dry=
[ "${1:-}" = --dry-run ] && dry=1
repo=${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is not set}

tab=$(printf '\t')
prs=$(gh pr list -R "$repo" --state open --limit 200 --json number,headRefOid --jq '.[] | [.number, .headRefOid] | @tsv')

while IFS=$tab read -r pr sha; do
	[ -n "$pr" ] || continue
	run=$(gh api "repos/$repo/actions/workflows/ci.yml/runs?head_sha=$sha&per_page=1" \
		--jq '.workflow_runs[0] // empty | [.id, .status, (.conclusion // "-"), .run_attempt] | @tsv')
	[ -n "$run" ] || continue
	IFS=$tab read -r id status conclusion attempt <<-RUN
		$run
	RUN
	if [ "$status" != completed ] || [ "$attempt" -ge "$ATTEMPTS" ]; then
		continue
	fi
	case $conclusion in
	failure | timed_out)
		echo "#$pr: ci run $id attempt $attempt $conclusion; running its failed jobs again"
		if [ -n "$dry" ]; then
			echo "dry run: gh run rerun $id -R $repo --failed"
		else
			gh run rerun "$id" -R "$repo" --failed
		fi
		;;
	esac
done <<EOF
$prs
EOF
