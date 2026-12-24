#!/bin/sh
# Make the pictures in the README: docs/screenshot.png, docs/changes.png
# (what has changed in a project), docs/remote.png (sessions on two other
# Macs, the connection to one of them lost), and docs/adjutant.png
# (Adjutant's window, with made-up mail and nothing real behind it).
#
# Nothing here is a real session. The app is run offscreen (no window) on a
# made-up workspace, with a stand-in for Claude Code that prints a session's
# worth of text and reports a title, model and context use the way Claude
# Code does (with its auto-compact window, and for two of them remote
# control, so that the badges on the previews say all they can). The three
# buttons a real window has at its top left are painted on afterwards, and
# the star by one project is clicked to make it a favorite. Needs a debug
# build (cargo build), python3 and ffmpeg.
set -eu
cd "$(dirname "$0")/.."

bin="$PWD/target/debug/hexcode"
out="$PWD/docs/screenshot.png"
out_changes="$PWD/docs/changes.png"
out_remote="$PWD/docs/remote.png"
out_adjutant="$PWD/docs/adjutant.png"
[ -x "$bin" ] || { echo "build first: cargo build" >&2; exit 1; }
command -v ffmpeg >/dev/null || { echo "ffmpeg is needed" >&2; exit 1; }
lights="$PWD/scripts/lights.py"

# In /tmp, not the long per-user temporary folder: the stand-in for another
# Mac keeps sockets under here, and a socket's path may not be long.
work=$(mktemp -d /tmp/hexshot.XXXXXX)
# (Whatever the stand-ins leave running is ended too: it is all started
# from under this folder, and found by its name.)
trap 'pkill -f "$work/" 2>/dev/null || true; rm -rf "$work"' EXIT
# Its real path: sessions are started in folders named in full.
work=$(cd "$work" && pwd -P)
mkdir -p "$work/bin" "$work/work/storefront" "$work/work/ios-app"
# Some sessions run "on another Mac", which here is a folder: a stand-in for
# ssh runs what it is asked to with that folder as its home. There are two
# such Macs, and the connection to one can be taken away: with a file
# down-HOST there, the stand-in refuses like a Mac that cannot be reached.
mkdir -p "$work/mini/work/billing-api" "$work/mini/work/docs-site" \
  "$work/studio/work/search-indexer"
# (Claude Code is started there through a login shell, which must find
# nothing to ask a new user about.)
: > "$work/mini/.zshrc"
: > "$work/studio/.zshrc"
cat > "$work/bin/ssh" <<SSH
#!/bin/sh
for last; do :; done
host=mini
for a; do case "\$a" in mini|studio) host="\$a";; esac; done
if [ -e "$work/down-\$host" ]; then
  echo "ssh: connect to host \$host port 22: Operation timed out" >&2
  exit 255
fi
echo \$\$ >> "$work/ssh-pids-\$host"
export HOME="$work/\$host" HEXCODE_AGENT_STATE="$work/\$host/a" HEXCODE_AGENT_NO_LAUNCHD=1 PATH="$work/bin:\$PATH"
cd "$work/\$host" || exit 255
exec /bin/sh -c "\$last"
SSH
# cut HOST: the connection to HOST goes, and stays gone.
cat > "$work/bin/cut" <<CUT
#!/bin/sh
: > "$work/down-\$1"
while read -r pid; do kill "\$pid" 2>/dev/null || true; done < "$work/ssh-pids-\$1"
exit 0
CUT
chmod +x "$work/bin/ssh" "$work/bin/cut"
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
# Each has an auto-compact window set (what its percentage is of, said
# beside it: "38%·500k"), and two have remote control on ("RC").
rc=""
case "$name-$id" in
  storefront-1) title="Fix cart total rounding"; ctx=38; model="Opus 5.5"; effort=high; window=500000 ;;
  storefront-*) title="Add gift-card checkout"; ctx=74; model="Opus 5.5"; effort=high; window=500000 ;;
  billing-api-*) title="Migrate invoices to v2 schema"; ctx=21; model="Sonnet 5.5"; effort=medium; window=200000; rc=on ;;
  docs-site-*) title="Update the API reference"; ctx=33; model="Sonnet 5.5"; effort=medium; window=200000 ;;
  search-indexer-*) title="Rebuild the search index"; ctx=46; model="Opus 5.5"; effort=high; window=1000000 ;;
  *) title="Flaky login UI test"; ctx=57; model="Opus 5.5"; effort=high; window=500000; rc=on ;;
esac
tokens=$((window * ctx / 100))
# How much of the plan is used, and when the two windows reset: the same
# for every session on one Mac. Each other Mac has an account of its own.
case "$name" in
  billing-api|docs-site) five=3; week=71 ;;
  search-indexer) five=41; week=18 ;;
  *) five=20; week=52 ;;
esac
now=$(date +%s)
five_at=$((now + 7800))
week_at=$((now + 273600))
# The status-line helper reads the window from the variable Claude Code
# takes it from, and that remote control is on from the variable Claude
# Code names its connection in, as in a real session.
report() {
  printf '{"session_id":"demo-%s","session_name":"%s","model":{"display_name":"%s"},"effort":{"level":"%s"},"context_window":{"used_percentage":%s,"context_window_size":1000000,"total_input_tokens":%s},"workspace":{"project_dir":"%s"},"rate_limits":{"five_hour":{"used_percentage":%s,"resets_at":%s},"seven_day":{"used_percentage":%s,"resets_at":%s}},"prompt_cache":{"ttl":"1h"}}' \
    "$id" "$title" "$model" "$effort" "$ctx" "$tokens" "$PWD" "$five" "$five_at" "$week" "$week_at" |
    CLAUDE_CODE_AUTO_COMPACT_WINDOW=$window CLAUDE_CODE_BRIDGE_SESSION_ID=${rc:+demo-$id} \
      sh -c "$cmd" >/dev/null 2>&1 || true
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

${g}●${x} I'll write the migration first, then backfill in batches so the
  table is never locked for long.

${g}●${x} ${b}Update${x}(src/billing/invoice.rs)
  ${d}⎿  Updated with 31 additions and 12 removals${x}
     ${d}118${x} ${r}-   let total = lines.iter().map(|l| l.amount).sum();${x}
     ${d}118${x} ${g}+   let total = lines.iter().map(Line::amount_v2).sum();${x}

${g}●${x} ${b}Bash${x}(cargo test -p billing migrations)
  ${d}⎿  test result: ok. 31 passed; 0 failed${x}

${g}●${x} ${b}Bash${x}(cargo run -p billing --bin backfill -- --batch 5000)
  ${d}⎿  batch 37 of 212 · 185,000 rows · 0 errors${x}

${o}✢${x} ${o}Backfilling in batches of 5,000…${x} ${d}(3m 12s · esc to interrupt)${x}
T
  ;;
  docs-site-*) cat <<T
${d}>${x} bring the API reference up to date with the v2 invoice fields

${g}●${x} ${b}Update${x}(docs/api/invoices.md)
  ${d}⎿  Updated with 58 additions and 21 removals${x}

${g}●${x} The reference now covers the v2 fields, with an example for each.

${c}Should the v1 fields stay on the page, marked as deprecated?${x}
T
  ;;
  search-indexer-*) cat <<T
${d}>${x} rebuild the search index with the new tokenizer and compare recall

${g}●${x} ${b}Bash${x}(make index TOKENIZER=v3)
  ${d}⎿  indexed 1,204,331 documents in 6m 41s${x}

${g}●${x} ${b}Bash${x}(python eval/recall.py --against baseline)
  ${d}⎿  recall@10  0.871 -> 0.903
     recall@50  0.942 -> 0.957${x}

${o}✢${x} ${o}Running the latency benchmark…${x} ${d}(1m 05s · esc to interrupt)${x}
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

# One of the projects is in git, with work under way in it.
(
  cd "$work/work/storefront"
  git() { command git -c user.name=Demo -c user.email=demo@example.com "$@"; }
  mkdir -p src/cart src/checkout docs
  cat > src/cart/totals.ts <<'TS'
import { round, sum } from "../money";
import type { Line } from "./lines";

/** What a cart comes to, in cents. */
export function cartTotal(lines: Line[], rate: number, tax: number) {
  const discounted = lines.map((l) => round(l.price * (1 - rate)));
  const taxed = discounted.map((l) => round(l * (1 + tax)));
  return sum(taxed);
}

/** How many things are in it. */
export function cartCount(lines: Line[]) {
  return sum(lines.map((l) => l.quantity));
}
TS
  cat > src/cart/totals.test.ts <<'TS'
import { cartTotal } from "./totals";

test("sums line items", () => {
  expect(cartTotal(lines, 0, 0)).toBe(11999);
});
TS
  cat > src/checkout/payment.ts <<'TS'
export const methods = ["card", "invoice"];
TS
  printf '# Storefront\n\nThe shop.\n' > README.md
  printf 'node_modules/\n' > .gitignore
  git init -q -b main .
  git add . && git commit -q -m "The shop"
  git checkout -q -b fix/cart-rounding
  cat > src/cart/totals.ts <<'TS'
import { round, sum } from "../money";
import type { Line } from "./lines";

/** What a cart comes to, in cents: rounded once, at the end. */
export function cartTotal(lines: Line[], rate: number, tax: number) {
  const subtotal = sum(lines.map((l) => l.price * l.quantity));
  return round(subtotal * (1 - rate) * (1 + tax));
}

/** How many things are in it. */
export function cartCount(lines: Line[]) {
  return sum(lines.map((l) => l.quantity));
}
TS
  cat >> src/cart/totals.test.ts <<'TS'

test("applies a percentage discount before tax", () => {
  expect(cartTotal(lines, 0.1, 0.2)).toBe(10799);
});
TS
  git add src/cart/totals.test.ts
  printf 'export const methods = ["card", "invoice", "gift card"];\n' > src/checkout/payment.ts
  printf '# How totals are rounded\n\nOnce, at the end, to the cent.\n' > docs/rounding.md
)

cd "$work/work"
# The first session on another Mac puts the app's helper there, and says so
# in its terminal. That is done first, in a run of its own whose sessions
# are closed again, so that neither picture shows it.
"$bin" --headless --size 1440x900 --scale 2 --top-inset 28 --state "$work/state-first" \
  --claude-bin "$work/bin/claude" --ssh "$work/bin/ssh" \
  --machine mini=mini --machine studio=studio \
  --remote "mini:$work/mini/work/billing-api" \
  --remote "studio:$work/studio/work/search-indexer" \
  --do wait:5000 --do activate:2 --do key:cmd+w --do activate:1 --do key:cmd+w \
  --do wait:2500 >/dev/null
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
  --do changes:open --do changes:settle --do "changes:file:src/cart/totals.ts" \
  --do changes:settle --do wait:500 --do "shot:$work/changes.png" --do key:escape \
  --do activate:4 --do key:cmd+w --do wait:2500 >/dev/null
python3 "$lights" "$work/lights.rgba" 2
ffmpeg -loglevel error -y -i "$work/shot.png" \
  -f rawvideo -pixel_format rgba -video_size 160x56 -i "$work/lights.rgba" \
  -filter_complex "[0:v][1:v]overlay=0:0:format=auto" -frames:v 1 -update 1 "$out"
echo "wrote $out"
ffmpeg -loglevel error -y -i "$work/changes.png" \
  -f rawvideo -pixel_format rgba -video_size 160x56 -i "$work/lights.rgba" \
  -filter_complex "[0:v][1:v]overlay=0:0:format=auto" -frames:v 1 -update 1 "$out_changes"
echo "wrote $out_changes"

# The second picture: sessions on two other Macs, side by side, with the
# connection to one of them gone.
"$bin" --headless --size 1440x900 --scale 2 --top-inset 28 --state "$work/state-remote" \
  --claude-bin "$work/bin/claude" --ssh "$work/bin/ssh" \
  --machine mini=mini --machine studio=studio \
  storefront --remote "mini:$work/mini/work/billing-api" \
  --remote "mini:$work/mini/work/docs-site" \
  --remote "studio:$work/studio/work/search-indexer" \
  --do wait:6000 \
  --do hook:1:UserPromptSubmit --do hook:2:UserPromptSubmit --do hook:3:Stop \
  --do hook:4:UserPromptSubmit --do age:3:120 \
  --do activate:2 --do key:cmd+d --do wait:600 --do key:cmd+o --do activate:4 \
  --do wait:1200 --do "sh:$work/bin/cut studio" --do wait:6000 \
  --do move:700,860 --do wait:300 --do "shot:$work/remote.png" >/dev/null
ffmpeg -loglevel error -y -i "$work/remote.png" \
  -f rawvideo -pixel_format rgba -video_size 160x56 -i "$work/lights.rgba" \
  -filter_complex "[0:v][1:v]overlay=0:0:format=auto" -frames:v 1 -update 1 "$out_remote"
echo "wrote $out_remote"

# Adjutant's window. (Offscreen its engine is made up as well: nobody is asked for
# anything, and the Keychain is not touched.)
echo '{"adjutant": true}' > "$work/adjutant.json"
HEXCODE_ADJUTANT=usual "$bin" --headless --size 1440x900 --scale 2 --top-inset 28 \
  --state "$work/state-adjutant" --config "$work/adjutant.json" \
  --claude-bin "$work/bin/claude" --ssh "$work/bin/ssh" storefront \
  --do wait:1500 --do adjutant:open:1500x900:2 --do on:adjutant \
  --do window:adjutant:focused --do adjutant:made-up --do key:down --do wait:600 \
  --do "shot:adjutant:$work/adjutant.png" >/dev/null
ffmpeg -loglevel error -y -i "$work/adjutant.png" \
  -f rawvideo -pixel_format rgba -video_size 160x56 -i "$work/lights.rgba" \
  -filter_complex "[0:v][1:v]overlay=0:0:format=auto" -frames:v 1 -update 1 "$out_adjutant"
echo "wrote $out_adjutant"
