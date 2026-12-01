#!/bin/bash
set -euo pipefail
app=$(find src-tauri/target -type d -name 'MyTip.app' -print -quit)
test -x "$app/Contents/MacOS/mytip"
scratch=$(mktemp -d)
export MYTIP_RENDER_REPORT="$scratch/rendered"
had_style=false
if previous=$(defaults read -g AppleInterfaceStyle 2>/dev/null); then had_style=true; fi
pid=
stop_app() {
  if [[ -n $pid ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" || true; pid=; fi
}
restore() {
  stop_app
  if [[ $had_style == true ]]; then defaults write -g AppleInterfaceStyle -string "$previous"
  else defaults delete -g AppleInterfaceStyle >/dev/null 2>&1 || true
  fi
}
trap restore EXIT
start_app() {
  rm -f "$MYTIP_RENDER_REPORT"
  "$app/Contents/MacOS/mytip" >> "$scratch/app.log" 2>&1 &
  pid=$!
}
expect_colors() {
  for ((i=0;i<100;i++)); do
    if [[ -e "$MYTIP_RENDER_REPORT" ]] && [[ $(cat "$MYTIP_RENDER_REPORT") == "$1" ]]; then
      echo "$2: $1" | tee -a "$GITHUB_STEP_SUMMARY"
      return
    fi
    if ! kill -0 "$pid" 2>/dev/null; then break; fi
    sleep 0.4
  done
  echo "::error::$2 failed, expected $1, observed $(cat "$MYTIP_RENDER_REPORT" 2>/dev/null || echo 'no calendar rendered')"
  tail -n 12 "$scratch/app.log" | while IFS= read -r line; do echo "::error::$line"; done
  return 1
}
dark='#24231f|rgb(242, 238, 228)'
light='#faf8f3|rgb(41, 39, 34)'
defaults write -g AppleInterfaceStyle -string Dark
start_app
expect_colors "$dark" 'Cold startup in dark'
defaults delete -g AppleInterfaceStyle
expect_colors "$light" 'Running calendar switched to light'
stop_app
start_app
expect_colors "$light" 'Cold startup in light'
defaults write -g AppleInterfaceStyle -string Dark
expect_colors "$dark" 'Running calendar switched to dark'
