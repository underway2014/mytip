#!/usr/bin/env bash
set -euo pipefail

# This test changes the real global preference of a disposable macOS runner.
[[ ${RUNNER_ENVIRONMENT:-} == github-hosted && ${RUNNER_OS:-} == macOS ]] || exit 2
fixture=$(mktemp -d)
cp -R dist/. "$fixture/"
# Allow the WKWebView to load the packaged HTML and assets under a local file URL.
sed -e 's|href="/|href="|g' -e 's|src="/|src="|g' dist/index.html > "$fixture/index.html"
clang -fobjc-arc -framework Cocoa -framework WebKit \
  scripts/test-macos-appearance.m src-tauri/src/macos_appearance.m -o "$fixture/test"

had_style=false
if previous=$(defaults read -g AppleInterfaceStyle 2>/dev/null); then had_style=true; fi
restore() {
  if [[ $had_style == true ]]; then defaults write -g AppleInterfaceStyle -string "$previous"
  else defaults delete -g AppleInterfaceStyle >/dev/null 2>&1 || true
  fi
}
trap restore EXIT
defaults write -g AppleInterfaceStyle -string Dark
"$fixture/test" "$fixture/index.html"
