#!/bin/bash
# Select the newest Xcode 26 on a macOS runner. Some of the interface's dependencies compile Swift against the macOS 26 SDK, which
# the runner's default Xcode lacks.
set -euo pipefail

# The newest Xcode 26 the runner image carries, if any.
xcode="$(ls -d /Applications/Xcode_26*.app 2>/dev/null | sort -V | tail -n 1 || true)"
if [[ -n "$xcode" ]]; then
  sudo xcode-select -s "$xcode"
fi

# Show what the build will use, so that a failure in a Swift build script is easy to explain.
xcodebuild -version
xcrun --sdk macosx --show-sdk-version
