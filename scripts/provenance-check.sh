#!/bin/sh
# Keeps what enters Cataly within docs/provenance.md ("How new code stays clean").
# `.github/workflows/provenance.yml` runs it on every pull request and every push to main:
#
#   sh scripts/provenance-check.sh <base> <head>
#
# It fails when
#   - <head> shares no history with <base>: a tree grown from another project's history cannot
#     enter, whatever its files say;
#   - a line that <head> adds carries a name or a record key of a project Cataly takes nothing
#     from. The names are kept here only as SHA-256 prefixes, so this file does not carry them
#     either; each added word, and each part of it split at `-`, `.` and `_`, is hashed and looked
#     up;
#   - in a pull request (CATALY_PR_AUTHOR and CATALY_PR_BODY set): an author other than the owner
#     has not accepted CLA.md in the pull request text, or the owner's pull request carries commits
#     by someone else without a line `CLA accepted: <their commit e-mail>` for each of them, which
#     the owner adds only once that person has accepted CLA.md. Bot accounts are not asked.
#
# Needs git, sha256sum, grep, sort and tr.
set -eu
export LC_ALL=C

OWNER=vntrevx
OWNER_EMAILS='20063774+vntrevx@users.noreply.github.com diskalqkka@gmail.com'
# SHA-256 prefixes (16 hex digits) of the lowercased marks.
MARKS='447f75a8ebdbdb79
7714e166518e5a8d
8dd8e859f209c325
b0cc6893d48c794f
14ee706c7e9f5a3f
91e4bc16d3d80ed0
12f6ca484e92ba95
89926611fe499b13
52e3d2c012756ae4
8b78bcadc64966cc
8537811c7d36ee8e
ba7ab0dd765bc8a4
72a95222531c16ef
a9781899c375056f
ef4b628606de2808
facbe714675f30f2
a208ee81ff22545e
a62bf91d21ffe46e
a209a4087ee1415c
78193ef266c1e3c2'

failed=0
fail() {
	echo "provenance: $*" >&2
	failed=1
}

[ $# -eq 2 ] || {
	echo "usage: sh scripts/provenance-check.sh <base> <head>" >&2
	exit 2
}
base=$1
head=$2
git rev-parse --verify --quiet "$head^{commit}" >/dev/null || {
	echo "provenance: $head is not a commit" >&2
	exit 2
}

# A push that creates the branch has no base; only its own commit is checked then. The added lines
# are those since the branch point, so changes main made meanwhile are not counted.
case $base in
'' | 0000000000000000000000000000000000000000)
	if git rev-parse --verify --quiet "$head^" >/dev/null; then from=$head^; else from=$(git hash-object -t tree /dev/null); fi
	;;
*)
	git rev-parse --verify --quiet "$base^{commit}" >/dev/null || {
		echo "provenance: $base is not a commit" >&2
		exit 2
	}
	if from=$(git merge-base "$base" "$head" 2>/dev/null); then
		:
	else
		fail "$head shares no history with $base. Rebuild the change on main instead of bringing in another history."
		from=$base
	fi
	;;
esac

diff=$(git diff --no-color --no-ext-diff -U0 "$from" "$head" -- . ':(exclude)scripts/provenance-check.sh')
added=$(printf '%s\n' "$diff" | grep '^+' | grep -v '^+++ ' || true)
if [ -n "$added" ]; then
	words=$(printf '%s\n' "$added" | tr '[:upper:]' '[:lower:]' | tr -cs 'a-z0-9_.-' '\n' | sort -u)
	parts=$(printf '%s\n' "$words" | tr -cs 'a-z0-9' '\n' | sort -u)
	for word in $(printf '%s\n%s\n' "$words" "$parts" | sort -u); do
		hash=$(printf '%s' "$word" | sha256sum | cut -c1-16)
		if printf '%s\n' "$MARKS" | grep -qx "$hash"; then
			fail "an added line carries \"$word\", a name or record key Cataly does not take:"
			printf '%s\n' "$diff" | awk -v w="$word" '
				/^\+\+\+ / { file = substr($0, 7); next }
				/^\+/ && index(tolower($0), w) { print "  " file ": " substr($0, 2) }' | head -20 >&2
		fi
	done
fi

author=${CATALY_PR_AUTHOR:-}
if [ -n "$author" ]; then
	body=${CATALY_PR_BODY:-}
	case $author in
	*'[bot]') ;;
	"$OWNER")
		for email in $(git log --format='%aE' "$base..$head" | tr '[:upper:]' '[:lower:]' | sort -u); do
			case " $OWNER_EMAILS " in *" $email "*) continue ;; esac
			printf '%s\n' "$body" | tr '[:upper:]' '[:lower:]' | grep -q -F "cla accepted: $email" ||
				fail "commits by $email need that person's acceptance of CLA.md; once you have it, add the line \"CLA accepted: $email\" to the pull request text."
		done
		;;
	*)
		printf '%s\n' "$body" | grep -q -i -E '\[x\][[:space:]]*I accept the CLA in CLA\.md|I have read CLA\.md and agree to its terms' ||
			fail "@$author has not accepted CLA.md. Tick \"I accept the CLA in CLA.md\" in the pull request text, or write the sentence from CLA.md there."
		;;
	esac
fi

[ "$failed" -eq 0 ] || exit 1
echo "provenance: ok"
