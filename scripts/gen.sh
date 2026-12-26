#!/usr/bin/env bash
# Writes the lists of files that are collected from their folders. Run it after adding, moving or deleting one.
#
# Usage: scripts/gen.sh
set -euo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.."

put() {
    local new
    new="$(mktemp)"
    rustfmt --edition 2024 --config-path . >"$new"
    [ -s "$new" ] || { echo "nothing to write to $1" >&2; exit 1; }
    if cmp -s "$new" "$1"; then rm "$new"; else cat "$new" >"$1"; rm "$new"; fi
}

names() {
    local path
    for path in "$1"/*; do
        path="${path##*/}"
        case "$path" in
            mod.rs | main.rs) ;;
            *.rs) echo "${path%.rs}" ;;
            *.*) ;;
            *) echo "$path" ;;
        esac
    done
}

entries() {
    local name
    for name in $(names "$1"); do
        if grep -qE "^pub\(.*\) (const|static) $2:" "$1/$name.rs" "$1/$name/mod.rs" 2>/dev/null; then echo "$name::$2,"; fi
    done
}

mods() { names "$1" | sed "s/.*/$2mod &;/"; }

pages=crates/service/src/pages
{
    mods "$pages" 'pub '
    printf '\npub use parts::*;\n\npub(crate) const ENTRIES: &[Doors] = &['
    entries "$pages" ENTRY
    echo '];'
} | put "$pages/mod.rs"

stops=crates/core/src/stops
{
    mods "$stops" ''
    printf '\nuse crate::page::Stop;\n\npub(crate) const STOPS: &[(u16, Stop)] = &['
    entries "$stops" STOP
    echo '];'
} | put "$stops/mod.rs"

features=crates/desktop/src/features
{
    mods "$features" ''
    printf '\nuse crate::base::feature::Feature;\n\npub(crate) static FEATURES: &[Feature] = &['
    entries "$features" FEATURE
    echo '];'
} | put "$features/mod.rs"

tests=crates/service/tests/service
{
    echo '#![expect(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing, reason = "a failed step fails the test")]'
    echo
    mods "$tests" ''
} | put "$tests/main.rs"
