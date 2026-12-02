#!/bin/sh
# Looks after the open pull requests. `.github/workflows/ci-watch.yml` runs it when a ci or provenance
# run finishes, when a pull request gets the label `automerge`, every 15 minutes and on dispatch:
#
#   sh scripts/ci-watch.sh [--dry-run]
#
# For each open pull request:
#   - rerun: when the newest ci run on its head commit ended in failure or timed out on its first or
#     second attempt, the failed jobs run again. A third failure stays for a person to read.
#   - merge: when it carries the label `automerge`, is not a draft, and GitHub reports it mergeable
#     with every check passed (merge state CLEAN), it is merged with a merge commit, pinned to the
#     head commit that passed. A merge by the workflow token starts no push run, so ci and provenance
#     are then dispatched on main to give main the runs a push would have.
#
# The 15-minute sweep is what follows a rerun: a run started with the workflow token does not start
# this workflow again when it finishes.
#
# --dry-run changes nothing: it prints each rerun, merge and dispatch it would do.
#
# Needs gh (authenticated through GH_TOKEN), jq and GITHUB_REPOSITORY=<owner>/<name>.
set -eu
export LC_ALL=C

LABEL=automerge
ATTEMPTS=3

dry=
[ "${1:-}" = --dry-run ] && dry=1
repo=${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is not set}

act() {
	if [ -n "$dry" ]; then
		echo "dry run: $*"
	else
		"$@"
	fi
}

tab=$(printf '\t')
merged=0
prs=$(gh pr list -R "$repo" --state open --limit 200 \
	--json number,headRefOid,isDraft,labels,mergeStateStatus \
	--jq ".[] | [.number, .headRefOid, .isDraft, ([.labels[].name] | index(\"$LABEL\") != null), .mergeStateStatus] | @tsv")

while IFS=$tab read -r pr sha draft auto state; do
	[ -n "$pr" ] || continue

	run=$(gh api "repos/$repo/actions/workflows/ci.yml/runs?head_sha=$sha&per_page=1" \
		--jq '.workflow_runs[0] // empty | [.id, .status, (.conclusion // "-"), .run_attempt] | @tsv')
	if [ -n "$run" ]; then
		IFS=$tab read -r id status conclusion attempt <<-RUN
			$run
		RUN
		if [ "$status" = completed ] && [ "$attempt" -lt "$ATTEMPTS" ]; then
			case $conclusion in
			failure | timed_out)
				echo "#$pr: ci run $id attempt $attempt $conclusion; running its failed jobs again"
				act gh run rerun "$id" -R "$repo" --failed
				continue
				;;
			esac
		fi
	fi

	if [ "$auto" = true ] && [ "$draft" = false ] && [ "$state" = CLEAN ]; then
		echo "#$pr: $LABEL, every check passed; merging $sha"
		if act gh pr merge "$pr" -R "$repo" --merge --match-head-commit "$sha"; then
			merged=$((merged + 1))
		else
			echo "#$pr: merge refused; left open" >&2
		fi
	fi
done <<EOF
$prs
EOF

if [ "$merged" -gt 0 ]; then
	echo "dispatching ci and provenance on main after $merged merge(s)"
	act gh workflow run ci.yml -R "$repo" --ref main
	act gh workflow run provenance.yml -R "$repo" --ref main
fi
