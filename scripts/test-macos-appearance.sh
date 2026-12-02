#!/usr/bin/env bash
set -euo pipefail

[[ $(uname -s) == Darwin ]] || exit 2
fixture=$(mktemp -d)
server_pid=
cleanup() {
  if [[ -n $server_pid ]]; then kill "$server_pid" 2>/dev/null || true; fi
  rm -rf "$fixture"
}
trap cleanup EXIT
clang -fobjc-arc -framework Cocoa -framework WebKit \
  scripts/test-macos-appearance.m src-tauri/src/macos_appearance.m -o "$fixture/test"

python3 -m http.server 17489 --bind 127.0.0.1 --directory dist > "$fixture/server.log" 2>&1 &
server_pid=$!
url=http://127.0.0.1:17489/
curl --silent --fail --retry 5 --retry-connrefused "$url" >/dev/null
"$fixture/test" "$url"
