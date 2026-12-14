#!/bin/bash
# Tests of the release helpers: version choice, stamping and release notes. Nothing is published.

set -euo pipefail

project_dir="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck disable=SC1091
source "$project_dir/scripts/release/release.sh"

# Fail with both values when they differ.
expect() {
  [[ "$1" == "$2" ]] || fail "Release test failed: expected '$2', got '$1'."
}

# The bump follows the commit titles.
expect "$(printf 'fix: a\0chore: b\0' | release_bump)" patch
expect "$(printf 'fix: a\0feat(ui): b\0' | release_bump)" minor
expect "$(printf 'feat!: a\0' | release_bump)" major
expect "$(next_version 0.1.0 minor)" 0.2.0
expect "$(next_version 1.2.3 major)" 2.0.0

# Stamping writes the version into every build input of a copy of the repository.
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/apps/$slug-desktop/resources"
cp "$project_dir/Cargo.toml" "$project_dir/Cargo.lock" "$project_dir/package.json" "$work/"
cp "$project_dir/apps/$slug-desktop/resources/Info.plist" "$work/apps/$slug-desktop/resources/"
stamp_version "$work" 9.8.7 42
grep -q '^version = "9.8.7"$' "$work/Cargo.toml" || fail "Cargo.toml was not stamped."
grep -A1 '^name = "ws-updater"$' "$work/Cargo.lock" | grep -q '"9.8.7"' || fail "Cargo.lock was not stamped."
grep -q '"version": "9.8.7"' "$work/package.json" || fail "package.json was not stamped."
grep -q '<key>CFBundleShortVersionString</key><string>9.8.7</string>' "$work/apps/$slug-desktop/resources/Info.plist" ||
  fail "Info.plist was not stamped."

# The archive name is the one the updater looks for.
expect "$(asset_name v1.2.3)" "$product_name-v1.2.3-macos-arm64.zip"
notes="$(printf 'abcdef0123\tfeat: a\n' | render_notes owner/project v1.0.0 "")"
[[ "$notes" == *"## New Features"* ]] || fail "Release notes lost a section."
echo "Release helpers pass."
