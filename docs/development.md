# Building and developing HexCode

How to build it, how releases are made, and how the parts work. For what
the app does, see the [guide](guide.md).

## Build and run

Requires Rust 1.90+ and Zig 0.15 (the Ghostty terminal core is built from
source):

```sh
brew install zig@0.15
cargo run --release -- [DIR]...
```

`hexcode --help` lists the options. A development build keeps its settings
apart from the installed app's (see [Configuration](guide.md#configuration)).

## The app bundle, and releases

`scripts/bundle.sh` builds `target/bundle/<Name>.app` (with its icon), a
`.zip` of it and a `.dmg` to install from: open it and drag the app onto
Applications. What the app is called, its bundle identifier and the GitHub
repository its releases are published in are in `packaging/app.env`. On its
own the script signs the app for the Mac it is built on only; with
`SIGN_IDENTITY="Developer ID Application"` it signs for distribution (with
the hardened runtime), and with `NOTARY_PROFILE=<name>` as well it has Apple
notarize the app and the disk image, using credentials saved once with
`xcrun notarytool store-credentials <name>`.

`scripts/release.sh` does all of that and publishes the result as a GitHub
release: the disk image (also as `<Name>.dmg`, so that
`https://github.com/<owner>/<repo>/releases/latest/download/<Name>.dmg` is
always the newest), the archive installed copies update from, and
`latest.json`, the feed naming the newest version. Raise the version in
`Cargo.toml` first and write its entry in `changelog.txt`: that entry is
published as the release's notes, and a version without one is refused. Pushing a tag `v<version>` does the same on GitHub
(`.github/workflows/release.yml`), given the secrets listed there.

The icon is drawn in `packaging/icon.svg` (`packaging/logo.svg` is the mark
on its own); `scripts/icon.sh` turns it into the `.icns` the bundle uses.

`scripts/screenshot.sh` makes the picture in the README, offscreen, from
made-up sessions. `scripts/demos.sh` makes the moving ones
(`docs/demo-*.gif`) the same way: the app films itself with the offscreen
`record:FILE:MS` step, thirty raw frames a second, and ffmpeg turns the
film into a GIF. Both run under a made-up home folder, so nothing of the
machine they are made on (its name, user, folders, settings) can appear in
them.

## How updates are trusted

A download is only installed if its code signature satisfies the designated
requirement of the copy that is running (the same Developer ID team and
bundle identifier) and it is a newer version. So updates need no key of
their own, a copy built from source or signed only for one Mac never
updates itself, and an update may change the app's name but not its bundle
identifier. An app opened straight from its disk image, or from wherever it
was downloaded to, cannot replace itself and says to move it to
Applications first.

The bundle holds the program twice: the second copy (`hexcode-agent`) is
signed to stand on its own, because that is what is sent to other machines
as the agent, and the copy that belongs to the bundle is not allowed to run
outside it.

On the other machine each build of the agent is a file of its own
(`hexcode-agent-<build>`), and that is what the app runs over ssh. A
session's own process, though, runs under a copy at a path that is the
same for every build (`hexcode-agent`, beside the builds; see
`settled_exe` in `src/agent.rs`): macOS keeps what a bare program may do
by its path and its signer, so leave given to that copy (Full Disk Access,
say) outlasts updates, where leave given to a build would be gone with the
next.

## How session status works

Each Claude session is started with `claude --settings <file>`, where the
file registers a helper for Claude Code's lifecycle hooks and another as
its status line command (which is how the title, model, cost, context use
and cache expiry arrive), run on every change and every five seconds.
Claude Code does not say outright how a session is billed or whether remote
control is on, so the helper works those out: billing from the usage windows
only subscribers are sent and from the cache lifetime (an hour within a
plan, five minutes on usage credits; if you have fixed the cache lifetime
yourself, from a usage window being used up instead), remote control from
the notices
Claude Code writes into the conversation's transcript.

How a session is signed in Claude Code does say, when asked: the helper
runs `claude auth status` in its own environment (the session's), for the
first status line of a session and every three minutes after that, and
keeps the answer in a small file between runs (see `signed_in` in
`src/protocol.rs`). It is run in a process group of its own and given two
seconds: whatever it leaves running is ended with it. Only the kind of
sign-in is kept and sent on. An API key in the environment is reported by
Claude Code whether or not it uses it, so for such a key the helper looks
in Claude Code's settings file for the note of keys the user declined
(`auth_said`), and says so instead.

The app puts that together with what was worked out, in one place
(`Ledger::take` in `src/billing.rs`), which is also where the guard on
typing into a session billed per token is (`Guard`). Every way a session
has of sending its program what the user does takes a `Leave`, which only
the guard gives out. What is said above a session's terminal has rows of
the window to itself: the session's grid is that many rows shorter and
begins that much lower in its texture (`Grid::with_clear_rows`).

Run offscreen, the app sets `HEXCODE_NO_SIGN_IN_CHECK` in its own
environment, which everything it starts is given, and a helper that finds
it there asks nothing. That covers sessions on this Mac, and those reached
through a stand-in for `ssh` that runs the agent here, as the scripts
have. A session started offscreen on a real other Mac is not told: it is
a real session there, and its helper asks as any other does.

A session can outlive the build of the app that started it, so on another
machine its hooks run the agent through a link of the session's own
(`hexcode-agent-helper-<id>` beside the session's other files). Whichever
build of the app joins the session points that link at its own agent, so
what a session reports keeps up with what the app shows. The exception is
how often the status line is refreshed: Claude Code reads that once, when
the session starts. Locally the helper is this binary (`hexcode hook …`)
reporting over a Unix socket; on another machine it is the agent. Nothing is
written to your own Claude settings, and a status line you have configured
yourself still runs and shows as before. Sessions that are not Claude
(shells, other commands) simply show no status.

## Layout of the code

| Path | Role |
| --- | --- |
| `src/pty.rs`, `src/session.rs` | Child process, terminal state, input, selection |
| `src/links.rs` | Links: finding them in a terminal's text, which targets may be opened, what a click on one means |
| `src/search.rs` | Find in the terminal: how text is matched, which cells a match covers, stepping, the find bar's field and what it says (reading the terminal and keeping the current match is in `src/session.rs`) |
| `src/font.rs`, `src/sprite.rs` | Glyph rasterisation; drawn box and block characters |
| `src/gpu/` | Glyph atlas, terminal-to-texture renderer, 3D scene compositor |
| `src/stage.rs` | Status tracking, layout, animation |
| `src/launcher.rs`, `src/picker.rs`, `src/machines.rs`, `src/browser.rs` | The new-session panel; the prompt picker; the machines view; the browser of past conversations |
| `src/config.rs`, `src/dirs.rs`, `src/history.rs` | The config file; finding recent directories and repositories; reading Claude Code's past conversations |
| `src/state.rs` | The open sessions, remembered between runs |
| `src/billing.rs` | What a session is billed as, what is said of it, and the guard on typing into one billed per token |
| `src/usage.rs` | How much of each machine's subscription is used, and the readout of it |
| `src/update.rs` | Finding, checking and installing newer versions of the app |
| `packaging/`, `scripts/` | The app bundle: name and identifier, icon, Info.plist, entitlements; building, signing, notarizing and publishing it |
| `src/hooks.rs` | Hook socket and per-session settings for local sessions |
| `src/remote.rs`, `src/protocol.rs` | The reconnecting link to other machines and its wire format |
| `src/agent.rs` | The agent that runs on other machines (this same binary, run under the agent's name) |
| `src/workspace.rs` | Sessions, input routing, per-frame rendering |
| `src/app.rs`, `src/keymap.rs` | Window and event loop |
| `src/headless.rs` | Offscreen mode for tests |

## Testing

`cargo test` covers the status, layout, animation, panel, protocol, search
and box-drawing logic. Rendering and terminal behaviour are checked offscreen:

```sh
hexcode --headless --exec 'printf "hello\n"; sleep 5' \
  --do wait:500 --do shot:/tmp/out.png
```

`--do` steps can type, press keys, click, drag, scroll, inject hook events
and save screenshots; see `hexcode --help`. `dump` says, among the rest, how
the stack is laid out and how far it is scrolled, the link under the
pointer, an `opened:` line for each link a click would have opened and an
`opened file:` line with the command for each file's path, which comes a
third of a second after the click (a second click in that time means the
word is being selected)
(offscreen, nothing is ever really opened), and for a session on
another machine what its connection is doing (`link=connected`,
`connecting` or `reconnecting`) and whether the sign of no connection is
on it (`mark=lost` or `unreached`, with where it goes on the preview and on
the window, or `none`).

Two steps are for what goes on around the app. `sh:COMMAND` runs a command
between steps: with a stand-in for `ssh` like the one in
`scripts/screenshot.sh`, a test can end the stand-in's processes and have
it refuse new connections for a while, and the app then goes through a lost
connection and its reconnecting exactly as it does with a real one.
`drop:X,Y:PATH` is a file dropped at that point of the window (several
with `|` between them; `drop::PATH` when the pointer's place is not known,
which goes to the focused session).
`window:unfocused` and `window:focused` are the window going out of use and
coming back into it, and `window:hidden` and `window:shown` its being covered
whole (or minimized) and seen again.
`frames:MS` runs for that long as the window does (a frame when something
arrives, moves or is due, and none in between) and says how many frames
were drawn, which is what a state costs to show.

`find:TEXT` looks for TEXT in the focused window as if it had been typed
into the find bar (`find:` alone closes the bar), and `key:` steps drive
the bar as the keyboard does; `key:escape:repeat` and `key:escape:release`
are the same key held and let go. While the bar is open `dump` has a
`search:` line (the query; `scope=scrollback` or `scope=screen`; how many
matches; the current one, counted from the newest, and the row and column
it starts at from the top of scrollback; the rows on screen; how many
stretches are highlighted there and the first few as `row:from-to`, the
current match's starred) and a `search bar:` line (what the bar says,
where it is and where its buttons are, in points, for `click:`). The
highlights are drawn over the window rather than into the terminal's
picture, so `texture:` does not show them and `shot:` does. `dump` also
has a `frame:` line: whether the last frame asked for another at once
(`animating`), and otherwise how long after it the next is due (`wake`),
which is how to check that something open and idle costs no frames.
