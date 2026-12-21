# Releases and updates

## Publishing a release

Push to `main`, wait for CI to pass, then run `bash scripts/release/release.sh`. It starts the Release workflow, which chooses
the version from the commit titles (Conventional Commits), builds the app, signs and notarizes it and publishes a GitHub release
with the archive and `SHA256SUMS.txt`.

The workflow runs in four jobs. **Free runners** cancels the queued and running CI runs of other commits, so that the build does
not wait for a macOS runner behind them. **Prepare** (Linux, starts at once) checks the secrets, requires CI to have passed for
this commit, chooses the version, stamps the build inputs and writes the notes. **Build and notarize** (the only job on macOS)
restores the Rust cache, builds, signs, notarizes and packages the app. **Verify and publish** (Linux) checks the archive against
the recorded checksum and creates the release. The Retry workflow runs a job again, up to three times, when GitHub had no hosted
macOS runner to give it; a real failure or a run you cancelled is left alone.

The repository needs these Actions secrets: `APPLE_CERTIFICATE_BASE64` (a Developer ID Application certificate as base64 of the
`.p12`), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_SPECIFIC_PASSWORD`.

## How the app updates itself

Release builds ask GitHub for the latest release at launch and then every six hours while the app stays open (both follow the
launch setting), or from Settings → About. A release found in the background shows as an "Update available" button in the top band,
whichever area is open; a background check that fails says nothing. Downloading shows its steps (downloading, verifying), and the
Ready state says what restarting will end (open shells, sharing, connections). Nothing is downloaded until the
person chooses to. The download is used only when its SHA-256 matches the published list, its code signature is valid, Gatekeeper
accepts it, it is signed by the same developer team, and its bundle identifier and version are the expected ones.

The installer (`crates/updater/src/swap.sh`) waits for the app to quit, swaps the bundle and opens it. It keeps the previous app
and puts it back when the new version does not finish starting; that version is not offered again.

Development builds never update. The repository must be public, because the app asks without an account.
