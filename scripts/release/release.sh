#!/bin/bash
# Usage:
#   scripts/release/release.sh            request a release: dispatches the Release workflow for the default branch
#   scripts/release/release.sh prepare    (CI) choose the next version from commits and stamp the build inputs
#   scripts/release/release.sh notes      (CI) write dist/RELEASE_NOTES.md from commit titles
#   scripts/release/release.sh priority   (CI) cancel the runs of other commits, so the release does not wait for a runner behind them
#   scripts/release/release.sh gate       (CI) require that the CI workflow succeeded for this very commit
#   scripts/release/release.sh retry      (CI) run a workflow's failed jobs again when GitHub never gave them a runner
#   scripts/release/release.sh package    (CI) archive the notarized app as dist/<name>-<tag>-macos-arm64.zip with its checksum
#   scripts/release/release.sh publish    (CI) publish the release; safe to run again after a failure
#
# The version follows Conventional Commits: a breaking change is major, `feat` is minor, anything else is patch.
# The script can be sourced (the tests do) without running anything.

set -euo pipefail

usage="Usage: scripts/release/release.sh [priority|gate|retry|prepare|notes|package|publish]"
# The workflows that must have succeeded on a commit before it can be released.
required_workflows=("ci.yml")
# The workflows that give up their runners to a release.
yielding_workflows=("ci.yml")
# The product's name, from product.toml.
product_name="$("$(dirname "${BASH_SOURCE[0]}")/../lib/product.sh" name)"
slug="$("$(dirname "${BASH_SOURCE[0]}")/../lib/product.sh" slug)"
sections=("New Features" "Bug Fixes" "Documentation" "Chores")

# Report invalid inputs or release preconditions to the caller.
fail() {
  echo "$1" >&2
  exit 1
}

# Pure helpers.

# Read full commit messages separated by NUL bytes on stdin and print major, minor or patch.
release_bump() {
  local message bump="patch"
  while IFS= read -r -d '' message; do
    if printf '%s\n' "$message" | grep -Eiq '^[a-z]+(\([^)]+\))?!:' || printf '%s\n' "$message" | grep -Eq '^BREAKING[ -]CHANGE:[[:space:]]'; then
      echo major
      return
    fi
    if printf '%s\n' "$message" | grep -Eiq '^feat(\([^)]+\))?:'; then
      bump="minor"
    fi
  done
  echo "$bump"
}

# next_version <current> <major|minor|patch>
next_version() {
  local current="$1" bump="$2" major minor patch
  [[ "$current" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] || fail "Invalid stable version: $current"
  IFS=. read -r major minor patch <<<"$current"
  case "$bump" in
    major) echo "$((major + 1)).0.0" ;;
    minor) echo "$major.$((minor + 1)).0" ;;
    patch) echo "$major.$minor.$((patch + 1))" ;;
    *) fail "Release bump must be patch, minor or major." ;;
  esac
}

# asset_name <tag>: the archive of a release. The updater in the app expects exactly this name.
asset_name() {
  [[ "${1:-}" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "Invalid release tag."
  echo "$product_name-$1-macos-arm64.zip"
}

# note_section <subject>: the release notes section a commit title belongs to.
note_section() {
  case "$1" in
    feat:* | feat\(*) echo "New Features" ;;
    fix:* | fix\(*) echo "Bug Fixes" ;;
    docs:* | docs\(*) echo "Documentation" ;;
    *) echo "Chores" ;;
  esac
}

# render_notes <repository> <tag> <previous-tag or empty>: commits as "<sha>TAB<subject>" lines on stdin.
render_notes() {
  local repository="$1" tag="$2" previous="$3" base commits section sha subject printed
  base="https://github.com/$repository"
  commits="$(cat)"
  [[ -n "$commits" ]] || fail "There are no changes to release."
  for section in "${sections[@]}"; do
    printed=""
    while IFS=$'\t' read -r sha subject; do
      [[ "$(note_section "$subject")" == "$section" ]] || continue
      if [[ -z "$printed" ]]; then
        printf '## %s\n\n' "$section"
        printed=1
      fi
      printf -- '- %s ([%s](%s/commit/%s))\n' "$subject" "${sha:0:7}" "$base" "$sha"
    done <<<"$commits"
    [[ -z "$printed" ]] || echo
  done
  printf '## Changelog\n\n'
  if [[ -n "$previous" ]]; then
    printf '[Full Changelog: %s...%s](%s/compare/%s...%s)\n\n' "$previous" "$tag" "$base" "$previous" "$tag"
  else
    printf '[Full Changelog](%s/commits/%s)\n\n' "$base" "$tag"
  fi
}

# Emit only the digest.
sha256_of() {
  shasum -a 256 "$1" | cut -d ' ' -f 1
}

# Replace the first `version = "…"` after a matching header line, or every package whose name matches, in place.
rewrite() {
  local file="$1" tmp
  shift
  tmp="$(mktemp)"
  awk "$@" "$file" >"$tmp"
  cat "$tmp" >"$file"
  rm -f "$tmp"
}

# stamp_version <root> <version> <build-number>: write the version into every build input below <root>.
stamp_version() {
  local root="$1" version="$2" build="$3"
  [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "Invalid version: $version"
  [[ "$build" =~ ^[0-9]+$ ]] || fail "Invalid build number: $build"

  grep -q '^\[workspace\.package\]' "$root/Cargo.toml" || fail "Could not stamp [workspace.package] in Cargo.toml."
  rewrite "$root/Cargo.toml" -v v="$version" '
    /^\[/ { inside = ($0 == "[workspace.package]") }
    inside && !done && /^version = / { print "version = \"" v "\""; done = 1; next }
    { print }'

  grep -Eq '^name = "ws-[a-z-]+"$' "$root/Cargo.lock" || fail "Could not stamp the workspace packages in Cargo.lock."
  rewrite "$root/Cargo.lock" -v v="$version" '
    /^name = "ws-[a-z-]+"$/ { ours = 1; print; next }
    ours && /^version = / { print "version = \"" v "\""; ours = 0; next }
    { ours = 0; print }'

  grep -q '^  "version": ' "$root/package.json" || fail "Could not stamp package.json."
  sed -E -i.bak "s/^(  \"version\": \")[^\"]+/\1$version/" "$root/package.json"

  local plist="$root/apps/$slug-desktop/resources/Info.plist"
  sed -E -i.bak \
    -e "s#(<key>CFBundleShortVersionString</key><string>)[^<]+#\1$version#" \
    -e "s#(<key>CFBundleVersion</key><string>)[^<]+#\1$build#" "$plist"
  rm -f "$root/package.json.bak" "$plist.bak"
}

# Commands.

# Cancel the queued and running runs of other commits, so that a release is not left waiting for a hosted macOS runner behind them.
priority() {
  require_ci
  local repository="${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is required}" sha="${EXPECTED_SHA:?EXPECTED_SHA is required}"
  local workflow status id head
  for workflow in "${yielding_workflows[@]}"; do
    for status in queued pending waiting in_progress; do
      while read -r id head; do
        [[ -n "$id" && "$head" != "$sha" ]] || continue
        if gh run cancel "$id" --repo "$repository"; then
          echo "Cancelled run $id of $workflow."
        fi
      done < <(gh api "repos/$repository/actions/workflows/$workflow/runs?status=$status&per_page=100" \
        --jq '.workflow_runs[] | "\(.id) \(.head_sha)"' || true)
    done
  done
}

# Run the failed jobs of one attempt again, but only when every one of them is a job that GitHub never gave a runner (hosted macOS
# runners are short at times). Such a job has no steps and says so in an annotation; a real failure or a cancel by hand does not.
retry() {
  require_ci
  local repository="${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is required}" run="${RUN_ID:?RUN_ID is required}"
  local attempt="${RUN_ATTEMPT:?RUN_ATTEMPT is required}" jobs id steps annotations
  jobs="$(gh api "repos/$repository/actions/runs/$run/attempts/$attempt/jobs?per_page=100" \
    --jq '.jobs[] | select(.conclusion == "failure" or .conclusion == "cancelled") | "\(.id) \(.steps | length)"')" ||
    fail "Could not read the jobs of run $run."
  if [[ -z "$jobs" ]]; then
    echo "No job to run again."
    return
  fi
  while read -r id steps; do
    annotations="$(gh api "repos/$repository/check-runs/$id/annotations" --jq '.[].message')" || fail "Could not read job $id."
    if [[ "$steps" != 0 || "$annotations" != *"was not acquired by Runner"* ]]; then
      echo "Job $id did not fail for lack of a runner; the run is left as it is."
      return
    fi
  done <<<"$jobs"
  gh run rerun "$run" --failed --repo "$repository" || fail "Could not run the jobs of run $run again."
  echo "Run $run is running again."
}

# Require a successful run of every required workflow for the commit that is about to be released, not for an earlier one.
gate() {
  require_ci
  local repository="${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is required}" sha="${EXPECTED_SHA:?EXPECTED_SHA is required}" workflow count
  for workflow in "${required_workflows[@]}"; do
    count="$(gh api "repos/$repository/actions/workflows/$workflow/runs?head_sha=$sha&event=push&status=success&per_page=1" --jq .total_count)" ||
      fail "Could not read the runs of $workflow."
    [[ "$count" =~ ^[1-9][0-9]*$ ]] || fail "$workflow has not succeeded for $sha. Wait for it (or fix it) and request the release again."
  done
}

# Say what the workflow's token may do, when GitHub refuses it: a refusal says only "not accessible by integration", and this tells
# whether the token can read the repository and the releases, and what it may write.
token_report() {
  echo "What the token may do in $1:" >&2
  gh api "repos/$1" --jq '"  repository permissions: \(.permissions)"' >&2 || echo "  could not read the repository" >&2
  gh api "repos/$1/releases?per_page=1" --jq '"  releases readable: \(length) shown"' >&2 || echo "  could not read the releases" >&2
}

# Publish the release from dist/. Nothing is visible to users until the last step, and every step can be repeated: a draft left by
# an earlier attempt is replaced, a tag already on the right commit is kept, and a tag pushed by a failed attempt is taken back.
publish() {
  require_ci
  local tag="${RELEASE_TAG:-}" sha="${RELEASE_SHA:?RELEASE_SHA is required}" repository="${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is required}"
  local state remote pushed=""
  local archive
  archive="$(asset_name "$tag")"
  [[ -f "dist/$archive" && -f dist/SHA256SUMS.txt ]] || fail "Run package before publish."
  # The archive that arrived here has to be the one the build recorded.
  [[ "$(cut -d ' ' -f 1 dist/SHA256SUMS.txt)" == "$(sha256_of "dist/$archive")" ]] || fail "$archive is not the archive the build produced."
  state="$(gh release view "$tag" --repo "$repository" --json isDraft --jq .isDraft 2>/dev/null || true)"
  [[ "$state" != false ]] || fail "$tag is already published."
  remote="$(git ls-remote origin "refs/tags/$tag" | cut -f1)"
  [[ -z "$remote" || "$remote" == "$sha" ]] || fail "The tag $tag exists on another commit."
  [[ "$state" != true ]] || gh release delete "$tag" --repo "$repository" --yes || fail "Could not replace the draft of $tag."
  # A draft creates no tag, so a failed upload leaves nothing that the next version would be counted from.
  (
    cd dist
    gh release create "$tag" "$archive" SHA256SUMS.txt \
      --repo "$repository" --target "$sha" --title "$product_name ${tag#v}" --notes-file RELEASE_NOTES.md --draft
  ) || {
    token_report "$repository"
    fail "Could not upload $tag. Run the publish job again."
  }
  # The tag is created with git: the release API was refused with a 403 when it had to create it.
  if [[ -z "$remote" ]]; then
    git tag -f "$tag" "$sha" && git push origin "refs/tags/$tag" || fail "Could not push the tag $tag. Run the publish job again."
    pushed=1
  fi
  if ! gh release edit "$tag" --repo "$repository" --verify-tag --draft=false --latest; then
    [[ -z "$pushed" ]] || git push origin ":refs/tags/$tag"
    fail "Could not publish $tag. Run the publish job again."
  fi
}

# Order the stable release tags newest first while excluding prereleases.
stable_tags() {
  git tag --list 'v*' --sort=-version:refname | grep -E '^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$' || true
}

# Keep artifact preparation tied to the release workflow environment.
require_ci() {
  [[ "${GITHUB_ACTIONS:-}" == true ]] || fail "This command runs only in GitHub Actions. Use scripts/release/release.sh without arguments."
}

# Verify that the local branch is published before dispatching the workflow.
request_release() {
  command -v gh >/dev/null 2>&1 || fail "Install GitHub CLI (brew install gh), then run gh auth login."
  [[ -z "$(git status --porcelain)" ]] || fail "Commit and push all changes before releasing."
  local repository branch sha remote_sha previous tag
  repository="$(gh repo view --json nameWithOwner --jq .nameWithOwner)"
  branch="$(gh repo view --json defaultBranchRef --jq .defaultBranchRef.name)"
  [[ "$(git branch --show-current)" == "$branch" ]] || fail "Release from the default branch: $branch."
  sha="$(git rev-parse HEAD)"
  remote_sha="$(gh api "repos/$repository/commits/$branch" --jq .sha)"
  [[ "$sha" == "$remote_sha" ]] || fail "Local HEAD must match the pushed default branch. Push or pull before releasing."
  # The workflow derives the next version from the latest tag and the commits since, so no version is sent. Fetch tags only to
  # preview the version and to fail early when there is nothing to release.
  git fetch --tags
  previous="$(stable_tags | head -n 1)"
  tag="$(next_release_tag "$previous")"
  gh workflow run release.yml --repo "$repository" --ref "$branch"
  echo "Release $tag requested from $branch."
  echo "Follow progress: https://github.com/$repository/actions/workflows/release.yml"
}

# Calculate the next release tag from the same commit history for the CLI and CI.
next_release_tag() {
  local previous="$1" range current bump version
  range="HEAD"
  if [[ -n "$previous" ]]; then
    git merge-base --is-ancestor "$previous" HEAD || fail "The previous release tag is not an ancestor of HEAD."
    range="$previous..HEAD"
  fi
  [[ "$(git rev-list --count "$range")" -gt 0 ]] || fail "There are no changes since the previous release."
  current="${previous#v}"
  [[ -n "$current" ]] || current="$(sed -n 's/^  "version": "\(.*\)",\{0,1\}$/\1/p' package.json | head -n 1)"
  bump="$(git log --format=%B%x00 "$range" | release_bump)"
  version="$(next_version "$current" "$bump")" || return
  printf 'v%s\n' "$version"
}

# Choose the next tag from CI history, continuing from the latest release tag, before stamping any build inputs.
prepare() {
  require_ci
  local sha previous version tag
  sha="$(git rev-parse HEAD)"
  [[ -z "${EXPECTED_SHA:-}" || "$EXPECTED_SHA" == "$sha" ]] || fail "The checkout does not match the workflow source commit. Run the release again."
  previous="$(stable_tags | head -n 1)"
  tag="$(next_release_tag "$previous")"
  version="${tag#v}"
  mkdir -p dist
  printf 'PREVIOUS_TAG=%s\nTAG=%s\n' "$previous" "$tag" >dist/release-context.env
  # Stamp build inputs in the disposable CI checkout. Tags remain the version source of truth.
  stamp_version "$PWD" "$version" "${GITHUB_RUN_NUMBER:?GITHUB_RUN_NUMBER is required to prepare a release.}"
  : "${GITHUB_OUTPUT:?GITHUB_OUTPUT is required to prepare a release.}"
  printf 'version=%s\ntag=%s\nsha=%s\n' "$version" "$tag" "$sha" >>"$GITHUB_OUTPUT"
  echo "Preparing $tag."
}

# Render the changelog from the same version boundaries chosen at preparation.
notes() {
  require_ci
  [[ -f dist/release-context.env ]] || fail "Run prepare before notes."
  local PREVIOUS_TAG TAG range
  # shellcheck disable=SC1091
  source dist/release-context.env
  range="HEAD"
  [[ -z "$PREVIOUS_TAG" ]] || range="$PREVIOUS_TAG..HEAD"
  git log --reverse --format='%H%x09%s' "$range" | render_notes "${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is required}" "$TAG" "$PREVIOUS_TAG" >dist/RELEASE_NOTES.md
}

# Archive the notarized bundle, keeping its resource forks, and record its checksum in the list the updater reads.
package() {
  require_ci
  local archive
  archive="$(asset_name "${RELEASE_TAG:-}")"
  [[ -x "dist/$product_name.app/Contents/MacOS/$product_name" ]] || fail "Build and notarize the macOS application first."
  ditto -c -k --sequesterRsrc --keepParent "dist/$product_name.app" "dist/$archive"
  printf '%s  %s\n' "$(sha256_of "dist/$archive")" "$archive" >dist/SHA256SUMS.txt
}

# Dispatch the selected release operation for CLI and workflow callers.
main() {
  cd "$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
  [[ $# -le 1 ]] || fail "$usage"
  case "${1:-}" in
    "") request_release ;;
    priority) priority ;;
    gate) gate ;;
    retry) retry ;;
    prepare) prepare ;;
    notes) notes ;;
    package) package ;;
    publish) publish ;;
    *) fail "$usage" ;;
  esac
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi
