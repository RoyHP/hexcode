#!/bin/sh
# Make the moving pictures in the README: docs/demo-*.gif.
#
# Nothing here is a real session. The app is run offscreen (no window) with
# a made-up home folder, and with a stand-in for Claude Code that prints a
# session's worth of text, carries on "working", answers what is typed at
# it, and reports a title, model and context use the way Claude Code does
# (with its auto-compact window, and for two of them remote control); one
# folder has past conversations to pick up. The app films itself (the
# offscreen `record` step) and ffmpeg turns the film into a GIF, with the
# three buttons a real window has at its top left painted on. Needs a debug
# build (cargo build), python3 and ffmpeg.
#
#   scripts/demos.sh            all of them
#   scripts/demos.sh switch     only docs/demo-switch.gif
set -eu
cd "$(dirname "$0")/.."

bin=${HEXCODE_BIN:-$PWD/target/debug/hexcode}
docs="$PWD/docs"
[ -x "$bin" ] || { echo "build first: cargo build" >&2; exit 1; }
command -v ffmpeg >/dev/null || { echo "ffmpeg is needed" >&2; exit 1; }

# The size of the window being filmed, in points; filmed at one pixel a
# point so the pictures stay small.
W=1200
H=750

work=${HEXCODE_DEMO_DIR:-$(mktemp -d)}
[ -n "${HEXCODE_DEMO_DIR:-}" ] || trap 'rm -rf "$work"' EXIT
# Its real path, so that the app sees its folders as inside the home folder
# and shows them as ~/repos/…, not as a path through a link.
work=$(cd "$work" && pwd -P)
export HOME="$work/home"
# The films are the same whatever the time of year: no snow.
export HEXCODE_MONTH=6
repos="$HOME/repos"
mkdir -p "$work/bin"
for name in storefront billing-api ios-app infra docs-site design-system; do
  mkdir -p "$repos/$name"
done
# Past conversations in one folder, kept as Claude Code keeps them (a file
# for each, in a folder named after the directory, last written some while
# ago): the new-session panel lists them under the directory.
python3 - "$HOME/.claude/projects" "$repos/design-system" <<'PY'
import json, os, sys, time
folders, project = sys.argv[1], sys.argv[2]
folder = os.path.join(folders, "".join(c if c.isascii() and c.isalnum() else "-" for c in project))
os.makedirs(folder, exist_ok=True)
now = time.time()
for n, (title, asked, ago) in enumerate([
    ("Dark mode colour tokens", "add dark mode colour tokens alongside the light ones", 2 * 3600),
    ("Button focus ring contrast", "the focus ring is hard to see on the primary button", 26 * 3600),
    ("Storybook build on CI", "storybook fails to build on CI but not locally", 3 * 86400),
    ("Rename the spacing scale", "rename the spacing scale to t-shirt sizes", 8 * 86400),
]):
    cid = f"0d5c1e7a-0000-4000-8000-{n + 1:012d}"
    path = os.path.join(folder, cid + ".jsonl")
    with open(path, "w") as f:
        f.write(json.dumps({"type": "user", "cwd": project, "sessionId": cid,
                            "message": {"role": "user", "content": asked}}) + "\n")
        f.write(json.dumps({"type": "ai-title", "aiTitle": title, "sessionId": cid}) + "\n")
    os.utime(path, (now - ago, now - ago))
PY

cat > "$work/bin/claude" <<'CLAUDE'
#!/bin/sh
settings=""
resumed=""
while [ $# -gt 0 ]; do
  [ "$1" = "--settings" ] && settings="$2"
  [ "$1" = "--resume" ] && resumed="$2"
  shift
done
name=$(basename "$PWD")
# The status-line command ends with the session's number in the app.
cmd=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["statusLine"]["command"])' "$settings")
id=${cmd##* }
# Each has an auto-compact window set (what its percentage is of, said
# beside it: "38%·500k"), and two have remote control on ("RC").
rc=""
window=500000
case "$name" in
  storefront)
    if [ "$id" = 1 ]; then title="Fix cart total rounding"; ctx=38; model="Opus 5.5"; effort=high
    else title="Add gift-card checkout"; ctx=74; model="Opus 5.5"; effort=high; fi ;;
  billing-api) title="Migrate invoices to v2 schema"; ctx=21; model="Sonnet 5.5"; effort=medium; window=200000; rc=on ;;
  ios-app) title="Flaky login UI test"; ctx=57; model="Opus 5.5"; effort=high; rc=on ;;
  design-system) title="Dark mode colour tokens"; ctx=31; model="Opus 5.5"; effort=high ;;
  *) title=""; ctx=2; model="Opus 5.5"; effort=high ;;
esac
[ -n "$resumed" ] || [ "$name" != design-system ] || { title=""; ctx=2; }
tokens=$((window * ctx / 100))
# When the plan's two usage windows reset: some way off.
now=$(date +%s)
five_at=$((now + 7800))
week_at=$((now + 273600))
# The status-line helper reads the window from the variable Claude Code
# takes it from, and that remote control is on from the variable Claude
# Code names its connection in, as in a real session.
report() {
  printf '{"session_id":"demo-%s","session_name":"%s","model":{"display_name":"%s"},"effort":{"level":"%s"},"context_window":{"used_percentage":%s,"context_window_size":1000000,"total_input_tokens":%s},"workspace":{"project_dir":"%s"},"rate_limits":{"five_hour":{"used_percentage":20,"resets_at":%s},"seven_day":{"used_percentage":52,"resets_at":%s}},"prompt_cache":{"ttl":"1h"}}' \
    "$id" "$title" "$model" "$effort" "$ctx" "$tokens" "$PWD" "$five_at" "$week_at" |
    CLAUDE_CODE_AUTO_COMPACT_WINDOW=$window CLAUDE_CODE_BRIDGE_SESSION_ID=${rc:+demo-$id} \
      sh -c "$cmd" >/dev/null 2>&1 || true
}
b=$(printf '\033[1m'); d=$(printf '\033[2m'); x=$(printf '\033[0m')
g=$(printf '\033[38;5;114m'); o=$(printf '\033[38;5;215m')
r=$(printf '\033[38;5;203m'); c=$(printf '\033[38;5;117m')
say() { printf '%s\n' "$@"; }
# Lines that arrive one at a time, as a turn under way prints them.
slowly() { while IFS= read -r line; do sleep "$pace"; printf '%s\n' "$line"; done; }
say "${o}✻${x} ${b}Claude Code${x}  ${d}${model} · ~/repos/${name}${x}" ""
( while :; do report; sleep 2; done ) &
case "$name-$id" in
  storefront-1)
    say "${d}>${x} cart total is off by a cent with a discount plus tax" "" \
        "${g}●${x} I'll reproduce it, then find where it rounds." "" \
        "${g}●${x} ${b}Read${x}(src/cart/totals.ts)" "  ${d}⎿  Read 212 lines${x}" "" \
        "${g}●${x} ${b}Bash${x}(npm test -- totals)" \
        "  ${d}⎿  ${r}FAIL${x}${d} src/cart/totals.test.ts" \
        "       ${r}✕ applies a discount before tax (4 ms)${x}${d}" \
        "         Expected: 107.99   Received: 108.00${x}" ""
    pace=1.1 slowly <<T
${g}●${x} Each line is rounded, then taxed and rounded again,
  so the errors add up. Rounding once, at the end.

${g}●${x} ${b}Update${x}(src/cart/totals.ts)
  ${d}⎿  Updated with 2 additions and 2 removals${x}
     ${d}41${x} ${r}-  const net = lines.map((l) => round(l.net));${x}
     ${d}42${x} ${r}-  const total = sum(net.map((n) => round(n * tax)));${x}
     ${d}41${x} ${g}+  const net = sum(lines.map((l) => l.net));${x}
     ${d}42${x} ${g}+  const total = round(net * tax);${x}

${g}●${x} ${b}Bash${x}(npm test -- totals)
  ${d}⎿  ${g}PASS${x}${d} src/cart/totals.test.ts (14 tests)${x}

${g}●${x} ${b}Grep${x}(round\\()
  ${d}⎿  Found 9 matches in 4 files${x}

${g}●${x} ${b}Read${x}(src/cart/shipping.ts)
  ${d}⎿  Read 88 lines${x}

${g}●${x} ${b}Read${x}(src/orders/refund.ts)
  ${d}⎿  Read 140 lines${x}

${o}✢${x} ${o}Checking the other callers…${x} ${d}(1m 12s)${x}
T
    ;;
  storefront-*)
    say "${d}>${x} add gift cards as a payment method at checkout" "" \
        "${g}●${x} ${b}Update${x}(src/checkout/PaymentMethods.tsx)" \
        "  ${d}⎿  Updated with 46 additions and 3 removals${x}" "" \
        "${g}●${x} ${b}Bash${x}(npm test -- checkout)" \
        "  ${d}⎿  ${g}PASS${x}${d} 3 suites, 41 tests${x}" "" \
        "${g}●${x} Gift cards are in. A card can cover part of an" \
        "  order; the rest goes on the saved card." \
        "  Two things for you to decide:" "" \
        "  1. Should a gift card be usable on subscriptions?" \
        "  2. Where does the balance go on a refund?" ""
    printf '%s>%s ' "$d" "$x"
    ;;
  billing-api-*)
    say "${d}>${x} migrate invoices to the v2 schema, with a backfill" "" \
        "${g}●${x} ${b}Bash${x}(cargo test -p billing migrations)" \
        "  ${d}⎿  test result: ok. 31 passed; 0 failed${x}" "" \
        "${g}●${x} ${b}Bash${x}(cargo run -p backfill -- --batch 5000)"
    n=0
    while [ $n -lt 60 ]; do
      n=$((n + 1)); sleep 0.9
      printf '  %s⎿  batch %3d  %7d rows  ok%s\n' "$d" "$n" $((n * 5000)) "$x"
    done
    ;;
  ios-app-*)
    say "${d}>${x} the login UI test fails about one run in five on CI" "" \
        "${g}●${x} ${b}Bash${x}(xcodebuild test -only-testing LoginUITests)" \
        "  ${d}⎿  Executed 40 tests, with 0 failures${x}" "" \
        "${g}●${x} It was a race: the test tapped Sign In before the" \
        "  keyboard had gone. Waiting for the button to be" \
        "  hittable fixes it; 40 runs in a row pass now." "" \
        "${c}Do you want me to open a pull request?${x}" ""
    printf '%s>%s ' "$d" "$x"
    IFS= read -r answer || exit 0
    pace=0.45 slowly <<T

${g}●${x} ${b}Bash${x}(git push -u origin fix/login-test-race)
  ${d}⎿  branch 'fix/login-test-race' pushed${x}

${g}●${x} ${b}Bash${x}(gh pr create --fill)
  ${d}⎿  https://github.com/example/ios-app/pull/128${x}

${o}✢${x} ${o}Waiting for checks…${x} ${d}(6s)${x}
T
    ;;
  design-system-*)
    if [ -n "$resumed" ]; then
      say "${d}>${x} add dark mode colour tokens alongside the light ones" "" \
          "${g}●${x} ${b}Write${x}(tokens/color.dark.json)" \
          "  ${d}⎿  Wrote 64 lines${x}" "" \
          "${g}●${x} ${b}Bash${x}(npm run check:contrast)" \
          "  ${d}⎿  ${g}PASS${x}${d} 48 pairs, all at AA or better${x}" "" \
          "${g}●${x} Every light token now has a dark one, and text" \
          "  passes the contrast checks on every surface." \
          "  Next: the charts' palette, or the focus ring?" ""
      printf '%s>%s ' "$d" "$x"
    else
      say "${d}Ask Claude to do something, or type / for commands.${x}" "" "${d}>${x} "
    fi
    ;;
  *)
    say "${d}Ask Claude to do something, or type / for commands.${x}" "" "${d}>${x} "
    ;;
esac
while :; do sleep 60; done
CLAUDE
chmod +x "$work/bin/claude"

# The close, minimise and zoom buttons of a window's title bar, which the
# app does not draw itself: a small picture laid over each frame.
python3 scripts/lights.py "$work/lights.rgba"

# Steps are gathered one to a line, since some hold spaces.
steps="$work/steps"
step() { printf '%s\n' "$@" >> "$steps"; }
film() { step "record:$work/film.rgba:$1"; }
# Type something a key at a time.
typed() {
  { printf '%s' "$1" | fold -w 1; echo; } | while IFS= read -r char; do
    step "text:$char" "record:$work/film.rgba:70"
  done
}
# Run the app on the gathered steps and turn the film into docs/<name>.gif.
make() {
  name=$1; shift
  rm -f "$work/film.rgba"; rm -rf "$work/state"
  old_ifs=$IFS; IFS='
'
  set -f
  # shellcheck disable=SC2046
  set -- "$@" $(sed 's/^/--do\n/' "$steps")
  set +f; IFS=$old_ifs
  (cd "$repos" && "$bin" --headless --size "${W}x${H}" --scale 1 --top-inset 28 \
      --state "$work/state" --claude-bin "$work/bin/claude" "$@" >/dev/null)
  ffmpeg -loglevel error -y -f rawvideo -pixel_format rgba -video_size "${W}x${H}" \
    -framerate 30 -i "$work/film.rgba" \
    -f rawvideo -pixel_format rgba -video_size 80x28 -i "$work/lights.rgba" \
    -filter_complex "[0:v][1:v]overlay=0:0:format=auto,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle" \
    "$docs/$name.gif"
  rm -f "$work/film.rgba" "$steps"
  echo "wrote docs/$name.gif ($(($(wc -c < "$docs/$name.gif") / 1024)) KB)"
}

# What every film starts from: four sessions in three projects, two at
# work, two waiting.
settle() {
  step wait:1800 \
    hook:1:UserPromptSubmit hook:2:Stop hook:3:UserPromptSubmit \
    hook:4:Notification:permission_prompt \
    age:2:170 age:4:45 wait:700
}

want=${1:-all}

# Jumping to whoever is waiting, answering, and going back.
if [ "$want" = all ] || [ "$want" = switch ]; then
  : > "$steps"; settle
  film 1800
  step key:cmd+j; film 2200
  step key:cmd+j; film 1500
  typed "yes, open it"; film 350
  step key:enter hook:4:UserPromptSubmit; film 3200
  step key:cmd+1; film 2200
  make demo-switch storefront storefront billing-api ios-app
fi

# Two windows side by side.
if [ "$want" = all ] || [ "$want" = split ]; then
  : > "$steps"; settle
  film 1300
  step key:cmd+d; film 2200
  step key:cmd+j; film 2200
  step key:cmd+d; film 1500
  make demo-split storefront storefront billing-api ios-app
fi

# Starting a session: a favorite, the panel, a path completed as it is
# typed, and a past conversation of that folder picked up from the list
# under it.
if [ "$want" = all ] || [ "$want" = new ]; then
  : > "$steps"
  step wait:1800 hook:1:UserPromptSubmit hook:2:Stop age:2:60 wait:500
  film 900
  # The star by a project makes it a favorite, offered first in the panel.
  step move:42,82 click:42,82 move:600,420; film 1100
  step key:cmd+n; film 1900
  typed "~/repos/de"; film 900
  # Tab completes the folder, and its past conversations are listed, "New
  # conversation" first and marked.
  step key:tab; film 1800
  step key:down; film 700
  step key:down; film 700
  step key:down; film 1300
  step key:enter; film 2600
  make demo-new --recent "$repos/ios-app" --recent "$repos/infra" --recent "$repos/docs-site" \
    storefront billing-api
fi
