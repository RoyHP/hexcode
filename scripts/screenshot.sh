#!/bin/sh
# Make the picture in the README: docs/screenshot.png.
#
# Nothing here is a real session. The app is run offscreen (no window) on a
# made-up workspace, with a stand-in for Claude Code that prints a session's
# worth of text and reports a title, model and context use the way Claude
# Code does. The three buttons a real window has at its top left are painted
# on afterwards, and the star by one project is clicked to make it a
# favorite. Needs a debug build (cargo build), python3 and ffmpeg.
set -eu
cd "$(dirname "$0")/.."

bin="$PWD/target/debug/hexcode"
out="$PWD/docs/screenshot.png"
[ -x "$bin" ] || { echo "build first: cargo build" >&2; exit 1; }
command -v ffmpeg >/dev/null || { echo "ffmpeg is needed" >&2; exit 1; }
lights="$PWD/scripts/lights.py"

# In /tmp, not the long per-user temporary folder: the stand-in for another
# Mac keeps sockets under here, and a socket's path may not be long.
work=$(mktemp -d /tmp/hexshot.XXXXXX)
trap 'rm -rf "$work"' EXIT
# Its real path: sessions are started in folders named in full.
work=$(cd "$work" && pwd -P)
mkdir -p "$work/bin" "$work/work/storefront" "$work/work/ios-app"
# One session runs "on another Mac", which here is a folder: a stand-in for
# ssh runs what it is asked to with that folder as its home.
mkdir -p "$work/mini/work/billing-api"
# (Claude Code is started there through a login shell, which must find
# nothing to ask a new user about.)
: > "$work/mini/.zshrc"
cat > "$work/bin/ssh" <<SSH
#!/bin/sh
for last; do :; done
export HOME="$work/mini" HEXCODE_AGENT_STATE="$work/mini/a" HEXCODE_AGENT_NO_LAUNCHD=1 PATH="$work/bin:\$PATH"
cd "$work/mini" || exit 255
exec /bin/sh -c "\$last"
SSH
chmod +x "$work/bin/ssh"
export HOME="$work/home"
mkdir -p "$HOME"
# The picture is the same whatever the time of year: no snow.
export HEXCODE_MONTH=6

cat > "$work/bin/claude" <<'CLAUDE'
#!/bin/sh
settings=""
while [ $# -gt 0 ]; do
  [ "$1" = "--settings" ] && settings="$2"
  shift
done
name=$(basename "$PWD")
# The status-line command ends with the session's number in the app.
cmd=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["statusLine"]["command"])' "$settings")
id=${cmd##* }
case "$name-$id" in
  storefront-1) title="Fix cart total rounding"; ctx=38; model="Opus 5.5"; effort=high ;;
  storefront-*) title="Add gift-card checkout"; ctx=74; model="Opus 5.5"; effort=high ;;
  billing-api-*) title="Migrate invoices to v2 schema"; ctx=21; model="Sonnet 5.5"; effort=medium ;;
  *) title="Flaky login UI test"; ctx=57; model="Opus 5.5"; effort=high ;;
esac
# How much of the plan is used, and when the two windows reset: the same
# for every session on one Mac. The other Mac has an account of its own.
case "$name" in
  billing-api) five=3; week=71 ;;
  *) five=20; week=52 ;;
esac
now=$(date +%s)
five_at=$((now + 7800))
week_at=$((now + 273600))
report() {
  printf '{"session_id":"demo-%s","session_name":"%s","model":{"display_name":"%s"},"effort":{"level":"%s"},"context_window":{"used_percentage":%s},"workspace":{"project_dir":"%s"},"rate_limits":{"five_hour":{"used_percentage":%s,"resets_at":%s},"seven_day":{"used_percentage":%s,"resets_at":%s}},"prompt_cache":{"ttl":"1h"}}' \
    "$id" "$title" "$model" "$effort" "$ctx" "$PWD" "$five" "$five_at" "$week" "$week_at" | sh -c "$cmd" >/dev/null 2>&1 || true
}
b=$(printf '\033[1m'); d=$(printf '\033[2m'); x=$(printf '\033[0m')
g=$(printf '\033[38;5;114m'); o=$(printf '\033[38;5;215m')
r=$(printf '\033[38;5;203m'); c=$(printf '\033[38;5;117m')
printf '%s\n' "${o}✻${x} ${b}Claude Code${x}  ${d}${model} · ~/work/${name}${x}" ""
case "$name-$id" in
  storefront-1) cat <<T
${d}>${x} the cart total is off by a cent when a percentage discount and tax both apply

${g}●${x} I'll reproduce it first, then look at where the rounding happens.

${g}●${x} ${b}Read${x}(src/cart/totals.ts)
  ${d}⎿  Read 212 lines${x}

${g}●${x} ${b}Bash${x}(npm test -- totals)
  ${d}⎿  ${r}FAIL${x}${d} src/cart/totals.test.ts
       ✓ sums line items (3 ms)
       ✓ applies a fixed discount (1 ms)
       ${r}✕ applies a percentage discount before tax (4 ms)${x}${d}
         Expected: 107.99   Received: 108.00${x}

${g}●${x} The discount is rounded to cents per line and the tax is then worked out
  on the rounded lines, so the two roundings add up. The total should be
  rounded once, at the end.

${g}●${x} ${b}Update${x}(src/cart/totals.ts)
  ${d}⎿  Updated with 2 additions and 2 removals${x}
     ${d}41${x} ${r}-   const discounted = lines.map((l) => round(l.price * (1 - rate)));${x}
     ${d}42${x} ${r}-   const taxed = discounted.map((l) => round(l * (1 + tax)));${x}
     ${d}41${x} ${g}+   const subtotal = sum(lines.map((l) => l.price * l.quantity));${x}
     ${d}42${x} ${g}+   const total = round(subtotal * (1 - rate) * (1 + tax));${x}

${g}●${x} ${b}Bash${x}(npm test -- totals)
  ${d}⎿  Running…${x}

${o}✢${x} ${o}Checking the other callers…${x} ${d}(48s · esc to interrupt)${x}
T
  ;;
  storefront-*) cat <<T
${d}>${x} add gift cards as a payment method at checkout

${g}●${x} ${b}Update${x}(src/checkout/PaymentMethods.tsx)
  ${d}⎿  Updated with 46 additions and 3 removals${x}

${g}●${x} Gift cards are in. A card can cover part of an order, with the rest
  charged to the saved payment method. Two things for you to decide:

  1. Should a gift card be usable on subscriptions?
  2. What happens to the balance when an order is refunded?
T
  ;;
  billing-api-*) cat <<T
${d}>${x} migrate the invoices table to the v2 schema, with a backfill

${g}●${x} ${b}Bash${x}(cargo test -p billing migrations)
  ${d}⎿  test result: ok. 31 passed; 0 failed${x}

${o}✢${x} ${o}Backfilling in batches of 5,000…${x} ${d}(3m 12s · esc to interrupt)${x}
T
  ;;
  *) cat <<T
${d}>${x} the login UI test fails about one run in five on CI

${g}●${x} It is a race: the test taps Sign In before the keyboard has gone, so
  the tap sometimes lands on the keyboard. Waiting for the button to be
  hittable fixes it; 40 runs in a row pass now.

${c}Do you want me to open a pull request?${x}
T
  ;;
esac
report
while :; do sleep 2; report; done
CLAUDE
chmod +x "$work/bin/claude"

cd "$work/work"
"$bin" --headless --size 1440x900 --scale 2 --top-inset 28 --state "$work/state" \
  --claude-bin "$work/bin/claude" --ssh "$work/bin/ssh" --machine mini=mini \
  storefront storefront ios-app --remote "mini:$work/mini/work/billing-api" \
  --do wait:4000 \
  --do hook:1:UserPromptSubmit --do hook:2:Stop --do hook:4:UserPromptSubmit \
  --do hook:1:SubagentStart:a1 --do hook:1:SubagentStart:a2 \
  --do hook:3:Notification:permission_prompt \
  --do age:2:170 --do age:3:45 \
  --do move:42,82 --do click:42,82 --do move:700,500 \
  --do wait:3500 --do "shot:$work/shot.png" \
  --do activate:4 --do key:cmd+w --do wait:2500 >/dev/null
python3 "$lights" "$work/lights.rgba" 2
ffmpeg -loglevel error -y -i "$work/shot.png" \
  -f rawvideo -pixel_format rgba -video_size 160x56 -i "$work/lights.rgba" \
  -filter_complex "[0:v][1:v]overlay=0:0:format=auto" -frames:v 1 -update 1 "$out"
echo "wrote $out"
