#!/usr/bin/env bash
# Sign the reproducible macOS build before the release job records its final digest.
set -euo pipefail

fail() { printf 'macOS signing: %s\n' "$*" >&2; exit 1; }
[[ $# == 1 && -f $1 ]] || fail 'expected one Mach-O executable'

team=${CATALY_MACOS_TEAM_ID:-}
certificate=${CATALY_MACOS_CERTIFICATE:-}
password=${CATALY_MACOS_CERTIFICATE_PASSWORD:-}
unset CATALY_MACOS_CERTIFICATE CATALY_MACOS_CERTIFICATE_PASSWORD
if [[ -z $team && -z $certificate && -z $password ]]; then
    echo '::warning::No macOS Developer ID configured; privacy grants may need renewal after upgrades.'
    exit 0
fi
[[ $team =~ ^[A-Z0-9]{10}$ && -n $certificate ]] || fail 'configure the 10-character team ID and PKCS#12 certificate together'
[[ $(uname -s) == Darwin ]] || fail 'requires macOS'

umask 077
work=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/cataly-codesign.XXXXXX")
keychain="$work/signing.keychain-db"
cleanup() {
    local failed=0
    if [[ -e $keychain ]]; then
        /usr/bin/security delete-keychain "$keychain" || failed=$?
    fi
    rm -rf -- "$work" || failed=$?
    return "$failed"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

key_password=$(/usr/bin/openssl rand -hex 32)
printf '%s' "$certificate" | /usr/bin/base64 -D -o "$work/signing.p12"
/usr/bin/security create-keychain -p "$key_password" "$keychain"
/usr/bin/security unlock-keychain -p "$key_password" "$keychain"
/usr/bin/security import "$work/signing.p12" -f pkcs12 -P "$password" -k "$keychain" -T /usr/bin/codesign
rm -f -- "$work/signing.p12"
/usr/bin/security set-key-partition-list -S apple-tool:,apple: -s -k "$key_password" "$keychain" >/dev/null
identity=$(/usr/bin/security find-identity -v -p codesigning "$keychain" | awk '/"Developer ID Application: / {print $2}')
[[ $identity =~ ^[A-Fa-f0-9]{40}$ ]] || fail 'expected exactly one valid Developer ID Application identity'

identifier=dev.cataly.hub
/usr/bin/codesign --force --sign "$identity" --keychain "$keychain" --identifier "$identifier" --timestamp -- "$1"
requirement="identifier \"$identifier\" and anchor apple generic and certificate leaf[subject.OU] = \"$team\" and certificate leaf[field.1.2.840.113635.100.6.1.13] exists"
/usr/bin/codesign --verify --strict --test-requirement "=$requirement" -- "$1"
