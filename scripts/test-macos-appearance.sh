#!/usr/bin/env bash
set -euo pipefail

# This test changes the real global preference of a disposable macOS runner.
[[ ${RUNNER_ENVIRONMENT:-} == github-hosted && ${RUNNER_OS:-} == macOS ]] || exit 2
fixture=$(mktemp -d)
clang -fobjc-arc -framework Cocoa -framework WebKit \
  scripts/test-macos-appearance.m src-tauri/src/macos_appearance.m -o "$fixture/test"

had_style=false
if previous=$(defaults read -g AppleInterfaceStyle 2>/dev/null); then had_style=true; fi
python3 -m http.server 17489 --bind 127.0.0.1 --directory dist > "$fixture/server.log" 2>&1 &
server_pid=$!
restore() {
  kill "$server_pid" 2>/dev/null || true
  if [[ $had_style == true ]]; then defaults write -g AppleInterfaceStyle -string "$previous"
  else defaults delete -g AppleInterfaceStyle >/dev/null 2>&1 || true
  fi
}
trap restore EXIT
url=http://127.0.0.1:17489/
curl --silent --fail --retry 5 --retry-connrefused "$url" >/dev/null
defaults write -g AppleInterfaceStyle -string Dark
"$fixture/test" "$url"
