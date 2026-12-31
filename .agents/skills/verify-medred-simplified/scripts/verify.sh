#!/usr/bin/env bash
# Builds, starts, drives and removes a separate copy of the Mac app. SKILL.md explains the commands.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
root="$(git -C "$here" rev-parse --show-toplevel)"
# Its own data folders, so that the settings of an installed or development app stay as they are.
id="io.github.jorj-pineda.medred-simplified.verify"
work="$root/.audit/verify"
run="$work/run"         # Scratch. `cleanup` removes it.
evidence="$work/evidence" # Proof. Nothing here removes it.
app="$work/build/MedRed Simplified.app"
program="$app/Contents/MacOS/medred-simplified"
papers="$run/papers"

fail() { echo "verify: $*" >&2; exit 1; }

# Changes when any file that the app is built from changes.
source_hash() {
  (cd "$root" && git ls-files -coz --exclude-standard -- \
    src src-tauri index.html package.json package-lock.json tsconfig.json vite.config.ts |
    sort -z | xargs -0 shasum 2>&1 | shasum | cut -d' ' -f1)
}

# The process must still be the one that `launch` started, because macOS reuses numbers.
pid() {
  local number
  number="$(cat "$run/pid" 2>/dev/null)" || fail "nothing is running. Use: verify.sh launch"
  [[ "$(ps -p "$number" -o command=)" == "$program" ]] || fail "the app that launch started is gone"
  echo "$number"
}

readers() { pgrep -P "$1" -f -- --read-pdfs || true; }
ui() { local number; number="$(pid)"; "$work/build/ui" "$number" "$@"; }

build() {
  [[ "$(uname -sm)" == "Darwin arm64" ]] || fail "this needs an Apple Silicon Mac"
  [[ ! -e "$run" ]] || fail "clean up first. Use: verify.sh cleanup"
  cd "$root"
  [[ -d node_modules ]] || npm ci
  node scripts/fetch-pdfium.js
  local before; before="$(source_hash)"
  npm run tauri build -- --bundles app --config "{\"identifier\":\"$id\"}"
  rm -rf "$work/build"
  mkdir -p "$work/build"
  # Moved, not copied, so that scripts/package-macos.sh can never package this copy.
  mv "src-tauri/target/release/bundle/macos/MedRed Simplified.app" "$app"
  swiftc "$here/ui.swift" -o "$work/build/ui"
  echo "$before" > "$work/build/source"
}

forget_data() {
  local folder
  for folder in WebKit Caches "Application Support" HTTPStorages "Saved Application State"; do
    rm -rf "$HOME/Library/$folder/$id" "$HOME/Library/$folder/$id.savedState"
  done
  defaults delete "$id" >/dev/null 2>&1 || true
  rm -f "$HOME/Library/Preferences/$id.plist"
}

launch() {
  [[ -f "$work/build/source" ]] || fail "build first. Use: verify.sh build"
  [[ ! -e "$run" ]] || fail "clean up first. Use: verify.sh cleanup"
  # Other worktrees use the same data folders.
  ! pgrep -fl "/\.audit/verify/build/MedRed Simplified\.app/" || fail "another verification is running"
  forget_data
  mkdir -p "$papers" "$evidence"
  cp "$root"/tests/fixtures/*.pdf "$root"/tests/development/*.pdf "$papers"
  nohup "$program" >"$run/app.log" 2>&1 </dev/null &
  echo $! > "$run/pid"
  ui wait "Choose a PDF"
  echo "ready, process $(pid)"
}

doctor() {
  local number; number="$(pid)"
  [[ "$(cat "$work/build/source")" == "$(source_hash)" ]] || fail "the source changed after the build"
  [[ "$("$program" --languages)" == en ]] || fail "this is not the public English build"
  ui check
  ui wait "This is not medical advice."
  echo "ok: process $number, built from this source, English only, window and permissions work"
}

# Presses a button that opens the file picker, and picks an invented document in it.
choose() {
  local button="${1:?choose needs a button and a file name}" file="${2:?choose needs a file name}"
  [[ -f "$papers/$file" ]] || fail "$file is not in $papers"
  # The picker starts in this folder as a list. It forgets the list after each use, and without it
  # the file names are out of reach.
  defaults write "$id" NSNavLastRootDirectory "$papers"
  defaults write "$id" NSNavPanelFileListModeForOpenMode2 -int 2
  ui press "$button"
  ui pick "$file"
}

# Everything that shows the state: what the window holds, how it looks, and what runs behind it.
capture() {
  local name="${1:?capture needs a name, such as open-document/opened}" number
  number="$(pid)"
  mkdir -p "$(dirname "$evidence/$name")"
  ui tree > "$evidence/$name.txt"
  screencapture -x -o -l "$(ui window-number)" "$evidence/$name.png"
  {
    echo "commit: $(git -C "$root" rev-parse HEAD)"
    echo "source: $(cat "$work/build/source")"
    echo "app: $number"
    echo "PDF readers: $(readers "$number" | xargs)"
    echo "network connections:"
    lsof -nP -a -i -p "$(echo "$number" $(readers "$number") | tr ' ' ,)" || true
  } > "$evidence/$name.process.txt"
  echo "$evidence/$name.{txt,png,process.txt}"
}

# After the window closed. The app and its PDF readers must end on their own.
ended() {
  local name="${1:?ended needs a name, such as close-document/ended}" number
  number="$(cat "$run/pid")"
  for _ in $(seq 100); do
    pgrep -f "^$program" >/dev/null || break
    sleep 0.1
  done
  ! pgrep -fl "^$program" || fail "still running after 10 s"
  mkdir -p "$(dirname "$evidence/$name")"
  echo "process $number and its PDF readers ended" | tee "$evidence/$name.txt"
}

cleanup() {
  local number left
  if number="$(pid 2>/dev/null)"; then
    left="$(readers "$number")"
    kill "$number"
    for _ in $(seq 50); do
      kill -0 "$number" 2>/dev/null || break
      sleep 0.1
    done
    ! kill -0 "$number" 2>/dev/null || fail "process $number did not end"
    for number in $left; do
      ! kill -0 "$number" 2>/dev/null || fail "PDF reader $number did not end"
    done
  fi
  forget_data
  rm -rf "$run"
  echo "removed the app process and its data. Evidence: $evidence"
}

command="${1:-}"
[[ $# -eq 0 ]] || shift
case "$command" in
  build | launch | doctor | choose | capture | ended | cleanup | ui) "$command" "$@" ;;
  *) fail "commands: build, launch, doctor, choose <button> <file>, ui <command>, capture <name>, ended <name>, cleanup" ;;
esac
