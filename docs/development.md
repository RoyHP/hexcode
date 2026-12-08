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
the `CLAUDE_CODE_BRIDGE_SESSION_ID` variable Claude Code (2.1.199 and later)
gives its hooks and status line while it is connected, and otherwise from
the notices it writes into the conversation's transcript.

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

## How a copy on another machine gets here

A Claude session on another machine is given a `pbcopy` of its own (see
`offer_pbcopy` in `src/agent.rs`): a small script in a folder of the
session's, `<id>.bin/pbcopy` beside its other files. The folder has to be
put first on the PATH of each command Claude Code runs, and the PATH that
Claude Code is started with does not decide that. What follows is from
reading the code of Claude Code 2.1.337, not from running it. For each
command the Bash tool gives a shell (`/bin/zsh -c …`, or bash; not a login
shell) one line made of these, joined with `&&`: `source` of a picture it
took of the user's shell when the session began, which sets the PATH; the
text of the file `CLAUDE_ENV_FILE` names, if one is named, followed by a
line with `:`; an `export` that adds a folder of its own to the end of the
PATH; and `eval` of the command. It reads the file once, trims it, and
keeps the text for the session. It leaves the text out of a command it
runs sandboxed with credentials scrubbed.

So the session is started with `CLAUDE_ENV_FILE=<id>.env` in its
environment, and `<id>.env` (see `env_script`) is written to be a piece of
that line, not a script that is run: valid in zsh and in bash, printing
nothing whatever happens, ending and returning from nothing, and leaving
no variable but PATH, no function and no option behind. It puts the folder
first only where `pbcopy` would otherwise be the system's and the
session's is there: one of the user's own is left alone. Nothing else
about how Claude Code is started is changed; the shell runs the one
command it always ran. If the user's shell names a `CLAUDE_ENV_FILE` of
its own as it starts, that is the one Claude Code gets and the session's
`pbcopy` is never found. A script named in the environment the session's
daemon itself was given is run first by the session's.

The `pbcopy` script hands the copying to the agent
(`hexcode-agent-pbcopy-<id> pbcopy`), which runs `/usr/bin/pbcopy` with
the same arguments, passes its input through untouched, and ends as it
ends; then, if what was copied is text for the general pasteboard and no
more than 1 MiB, tells the session's daemon over the socket the hooks use,
waiting two seconds at most. (Asked for another pasteboard, it gives the
real one its own input and reads none of it.) If the agent is missing or
does not answer when the script asks it (`pbcopy-check`), the script is
`/usr/bin/pbcopy` and nothing more. Unlike the hooks' link, the link the
script runs the agent through always names the build that started the
session, which is the daemon's own build: an older build of the app
joining the session cannot leave `pbcopy` running an agent that knows
nothing of it.

Word of a copy travels to the app as a hook event with a name of its own
(`Clipboard`, the text in hex: see `clipboard_event` in `src/protocol.rs`),
so a build of the app without this takes it for an event it has no use
for. It is the one event the daemon reads past 64 KiB of. The daemon holds
only the latest, beside its backlog of other events and never in the place
of one, and for a minute at most, counted by the clock on the wall as well
as the one ages are told by, which stands still while a Mac sleeps. The
app, for its part, passes on none made before it first reached the session
(`passed_on` in `src/remote.rs`), takes word of a copy out from among a
session's events before its status is told by them and acts on none that
is more than a minute old (`sort_out` in `src/workspace.rs`), and acts on
nothing a program copied through its terminal in output that is being
replayed. A copy that is made is said on the session's label for a few
seconds (`copied_note`), and `dump` has it as `note=` on the session's
line.

## How a session started on the machine reaches the app

`hexcode-agent start` (`src/agent/lateral.rs`) is run on a machine by a
session there, or over ssh by a session elsewhere. There is no agent for
the whole machine: `start` does what the app's first `attach --spawn`
does, writing a session's description (`<id>.spec` in the agent's state
folder) and starting that session's daemon, and then waits for Claude
Code to report. What it writes carries one thing more than the app's
does, `"asked"`: when the session was asked for, by which conversation
(where a session asked and could tell), what it was called, and which
conversation it was started on (`protocol::Asked`). A daemon
whose description has that does not pass the description's arguments on
as they stand. It reads them for the few options such a session may have
(`protocol::AskedArgs`: the name remote control goes by, `--model`,
`--effort`, `--autocompact`, `--name`, and `--resume` or `--session-id`,
each with a value that passes for it) and writes them out again with
remote control on and permission prompts skipped. Any other option, and
every word that stands by itself, which Claude Code would take for
something to do, is not passed on, whatever has been written into the
file since. Such a daemon also never replaces the session with a fresh
one for a client that says it is new, and counts a turn as attendance
for the week it keeps an unattended session.

Two frames were added to the wire format for it, both sent as a
connection's first and only frame. `Q` asks a daemon about its session
without joining it; `A` answers with what the daemon knows
(`protocol::About`: the conversation, its name, model, effort, whether
remote control is on, whether Claude Code has reported or exited, the
last lines of the terminal as plain text, whether an app is connected).
A daemon from before hangs up on `Q`, which is read as "cannot say". The
session that asks is known by `CLAUDE_CODE_SESSION_ID`, which Claude Code
sets for the commands it runs: `start` and `whoami` ask each daemon and
take the model and effort of the one that has that conversation. The
status line's `model.id` is passed on for this as `model_id`.

No app started such a session, so the app asks for them
(`remote::adoptable`, `src/workspace/adopt.rs`): `hexcode-agent adopt --by
<app>`, where `<app>` is a name the app makes once and keeps beside its
sessions (`app-id` in its state folder). The agent answers with the
running sessions that have `"asked"` and no owner, or that owner, and
writes the owner down for each (`<id>.owner`, made whole and put in place
with a hard link, so of two apps asking at once exactly one has it). The
app takes each in as it would a session of its own found running: joined
by its id, never started, saved at once. Everything in the answer is text
from another machine, and at most 64 KB of it is read. A session is taken
only if all of it is what `start` would have made: an id of letters and
figures, a folder with nothing in it that cannot be shown, and arguments
that read as exactly such a session's by the same `AskedArgs` the daemon
goes by, with both flags there. One that says anything else is left out
whole, so that nothing a machine made up is ever kept to be given to
Claude Code at a later start. The `--session-id` a new conversation was
started with is kept as the session's conversation and not as an
argument. The agent, for its part, offers (and so marks as taken) only
sessions whose folder can be shown, and says their arguments as the
daemon passes them on: nothing the app would have to leave is ever marked
as the app's. The app holds no more than twelve of one machine's
sessions taken in this way at a time (it keeps note of which those are
in `adopted.json` beside its sessions); one more is left on the machine,
still this copy's, until there is room.

The app asks when it starts, when the machines view checks a machine, and
when it hears of a session: `start` hands every other daemon on the
machine a hook event, `SessionAdded` with the new session's id
(`protocol::added_event`), which a daemon passes on as it does any hook
event. An app from before makes nothing of that event; a daemon from
before passes it on all the same. Word of sessions makes the app look at
a machine at most once in five seconds, however much of it comes: what
comes sooner waits, and is seen to with one look. Asking is one `ssh` in batch mode with
the usual eight seconds to connect and twenty in all, sends nothing to the
machine, and uses this build's agent if it is there or else the copy
sessions run under; an agent that does not know the question exits with
2, which is read as no sessions.

Whatever runs `start` may carry things in its environment that are for
itself (Claude Code's own variables, keys, a session's helper folder in
`PATH`). Where the daemon is started directly, it is given only what a
login would have (`lateral::KEPT`); where launchd starts it, launchd's
environment is what it has, as for the app's sessions. The state folder
must be the user's alone (mode 700, not a link) or every one of these
commands refuses. In the app as it is released they also refuse a state
folder named by `HEXCODE_AGENT_STATE` that is not the usual one, so that
sessions cannot be kept where neither the count of them nor the app
looks; a development build goes by the variable, as the tests and the
offscreen scenes need. The daemons on a machine are asked what their
sessions are side by side and given two and a half seconds between them,
so that ones that take a connection and say nothing cost that once.

A session's own files go when the session does, whatever ended it, and
the app starts a remembered session whose daemon is gone again under the
same id (`attach --id … --spawn`), with a description that says nothing
of how the session first came about. So `start` also keeps a small file
that outlasts the session, `<id>.asked`: how it came to be started, which
copy of the app took it, and whether it was ended with `end` (noted
before the session is told to end). When the app asks for an id that has
one, the agent gives the description that trail back, so the daemon holds
the session to what such a session may have and it is listed, counted
and ended like the others; the app's copy is its owner again. If the file
says the session was ended, or as many as may run are running, the
session is not started, and the agent's answer begins with
`protocol::REFUSED`, on which the app does not try again: the session is
shown as over with that line. The file is cleared away ninety days after
it was last written, where no session of that id runs.

In the app, a session it takes in whose machine then says no such session
is running, before anything of it was ever shown, is taken out of the
stack and of what is remembered (a machine that names sessions it does
not have leaves nothing behind); one that connected and exited later is
shown as any other. `adopted.json` loses a session when it is closed.

The commands exit with 0, or: 2 for a command that was not understood
(an unknown flag, a value that is refused), 3 for something that is not
there (the folder, the conversation, the session), 4 where the session
could not be started or the state folder is refused, 5 where Claude Code
ended at once (with what it said), 6 where the answer is no (the most
there may be are running; the conversation is open in a session). With
`--json` the same is said as one line on standard output.

## How dictation reaches a session

The app's windows are winit's, and winit's view takes text from the
system through `insertText:replacementRange:` (the `NSTextInputClient`
method every input method, dictation and the Emoji & Symbols viewer
use). It passes the text on only as the end of something an input
method composed: with text marked as being composed, as `Ime::Commit`.
Text inserted with nothing marked is dropped, on the grounds that it is
a key's, which `KeyboardInput` carries already. That holds while a key
is being pressed; but dictation and the viewer insert their text with
nothing marked and no key down, and it went nowhere.

`src/system_text.rs` replaces that method at run time, in winit's view
class only (the class `src/menu.rs` learns from the main window's view),
with one that calls winit's own first, exactly as before, and then hands
on the text if nothing was marked when it came and no key was going
down. To know the second for certain it wraps `keyDown:` too, with one
that only counts the keys being dealt with while winit's runs: winit
asks the system to interpret a key from inside `keyDown:`, and the text
that comes of it arrives within that call. So a typed key arrives once,
as `KeyboardInput`; an input method's text once, as `Ime::Commit`; and
anything else once, through `UserEvent::Inserted`, to the window whose
view it was put into, the same way as a commit (`Workspace::text_in`).
Two kinds are kept back all the same, so that nothing comes twice: text
that is to replace text there already (a terminal cannot take back what
it has sent), and text that comes within a tenth of a second of a key
going down, outside that key's `keyDown:` (an input method that commits
a moment late). (The app's current event is the last one taken from the
queue, which may be a key pressed long before: its time is looked at
too, or dictation after typing would be lost.)

The replacement also puts right one thing in winit: it commits what was
marked without unmarking it and then swallows the next key, which is
right only when a key did the committing. After a commit with no key (a
candidate clicked, the keyboard lost while composing) the view is sent
an empty `setMarkedText:`, as an input method would, and so the next
Return or Backspace is not lost. (Not `unmarkText`, which would also
have the input method throw away whatever it is still composing.) The
Edit menu goes in only when the methods were replaced.
Both methods are found by name in the class's own list and checked
against the arguments they are expected to take; if either is not there
as expected (another winit), neither is replaced and a warning is
logged. A unit test replaces the same two methods in a stand-in class
and drives it as the system would. Nothing of this can run offscreen:
`text:` stands in for what it hands on.

All text that arrives whole goes through `compose::typed` first: a line
break or a tab becomes a space and every other control character goes,
so that a dictated "new line" never sends a prompt and nothing typed
this way can start an escape sequence.

`Ime::Preedit` is what is being composed: `src/workspace/composing.rs`
shows it in the session that has the keyboard in that window, drawn
into the terminal's picture at the cursor (`Frame::composing`), and
`set_ime_cursor_area` puts the system's own windows by that cell: told
again only when it moves, at once while something is composed and
otherwise at most every quarter of a second, the last place held back
told when the app wakes for it, with nothing drawn. The Edit menu
(`src/menu.rs`) has the system's
Start Dictation… and Emoji & Symbols with no keys; AppKit is told, before
the app finishes launching and only for that run, not to put in items of
its own (`NSDisabledDictationMenuItem`, `NSDisabledCharacterPaletteMenuItem`).

## When a window is drawn

A window is drawn when something arrives for it, while something in it
moves, and when a frame asked to be drawn again by a time
(`FrameInfo::deadline`); not otherwise. A frame of the main window that
would come out the same as the one it shows (the same tiles drawn the
same way, the same size and colour, and no picture changed since:
`Gpu::pictures`) is neither drawn nor shown (`Scene::draw`). Every write
to a texture goes through `Gpu::write_texture`, which counts it, and a
test reads the source for any write, pass or copy into a texture that
goes around the count: a pass or a copy anywhere but where it is counted,
and a `.write_texture(` called on anything but a name that ends in `gpu`
(or `gpu()`), save the one in `Gpu::write_texture` itself. (It goes by
the names, so a queue kept under a name ending in `gpu` would pass.)
Should a frame
ever be taken for the same wrongly all the same, the window is not left
that way for long: once it has shown the same for a second while frames
came, it is drawn whatever it shows (`SHOWN_AT_MOST`). A frame not drawn
asks for one a second after the window was last drawn, and a frame drawn
asks for nothing, so this costs one frame after a run of frames not
drawn and nothing while nothing happens.

A session's picture is built from its terminal's rows, each built again
when the terminal marks it changed. The colours of text and of what is
behind it, where a cell gives none of its own, are in every row as it was
built, and a program may change them (OSC 10 and 11, and 110 and 111),
or turn the screen about (CSI ?5h and ?5l, which swaps the two), without
a row being marked: when they are not those the last picture was built
with, every row is built again (`Session::take_frame`). The palette
(OSC 4) needs nothing of the kind: the terminal marks every row changed
with it.

What a session in a window of its own prints draws that window, and not
the main one, where its preview keeps the picture it had. Its label is in
the main window all the same, so a change in what the label shows of its
title (while the label is in sight) and its program ending and leaving it
on screen draw the main window (`popout::output_draws`). A spinner turning
in the title, as Claude Code's does ten times a second while it works, is
no such change: the label leaves it out.

A frame that finds no surface to draw on (`Timeout`: Metal gave none,
and it is not asked to wait for one) is tried again after a quarter of a
second, then after twice as long each time in a row, up to four seconds,
until a frame gets one (`popout::retry_frame`, kept for each window). Not
at once: a refusal that comes at once, as this does, would have the main
thread spin, and one that waited would hold up the app. A frame that was
due by a time has had that time cleared by then, and without this
nothing would draw the window until something else happened. A window
that cannot be seen is not drawn, and is drawn when it is seen again.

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
| `src/agent/lateral.rs` | The agent's commands for starting a session from the machine itself, at another session's asking |
| `src/workspace/adopt.rs` | Finding such sessions on other machines and taking them into the stack |
| `skills/` | The skill that tells a Claude Code session how to use those commands (built into the agent, which prints it), and the prompt that sets it up |
| `src/turns.rs` | The queue of the winter's visitors: which of them is on, who waits, and the pause between two |
| `src/workspace.rs` | Sessions, input routing, per-frame rendering |
| `src/app.rs`, `src/keymap.rs` | Window and event loop |
| `src/menu.rs` | Settings… in the app's menu in the menu bar (the rest of the menu is winit's own); its ⌘, stays the window's key. The Edit menu, with Start Dictation… and Emoji & Symbols and no keys |
| `src/system_text.rs` | Text the system puts into a window with no key pressed (dictation, an emoji chosen), caught in winit's view and handed to the app |
| `src/compose.rs`, `src/workspace/composing.rs` | What is done with line breaks and control characters in text that arrives whole; what an input method is composing, laid out and shown at the cursor, and where the system's windows for typing go |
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

`dump` also has a `clipboard:` line for what would have been put on the
system clipboard since the last one, whichever way it was asked for: a
selection copied, a program's OSC 52, or the `pbcopy` of a session on
another machine. Offscreen, nothing is ever put there. A session reached
through a stand-in for `ssh` runs on this Mac all the same, and its
`pbcopy` would copy for real: give the stand-in's environment
`HEXCODE_PBCOPY`, the path of a program to run in the place of
`/usr/bin/pbcopy` (one that writes what it is handed to a file, say), and
no clipboard is touched at either end. Only a development build heeds
that variable; the app as it is released runs `/usr/bin/pbcopy` whatever
the environment says.

A session the app took in from another machine, started there by a
command and not by the app (see above), has an `adopted:` line in `dump`
with its name on that machine, the machine, and which session it is here
(or `closed since`). With the same stand-in for `ssh`, `sh:` can run the
agent's `start` on the stand-in machine while the app runs. Give that
stand-in's environment `HEXCODE_AGENT_NO_LAUNCHD=1` and a state folder of
its own (`HEXCODE_AGENT_STATE`), so that the session is started under the
stand-in's home and not by launchd under yours, and end each session so
started by its id (`hexcode-agent end --id`).

Two steps are for what goes on around the app. `sh:COMMAND` runs a command
between steps: with a stand-in for `ssh` like the one in
`scripts/screenshot.sh`, a test can end the stand-in's processes and have
it refuse new connections for a while, and the app then goes through a lost
connection and its reconnecting exactly as it does with a real one.
`drop:X,Y:PATH` is a file dropped at that point of the window (several
with `|` between them; `drop::PATH` when the pointer's place is not known,
which goes to the focused session).
`preedit:TEXT` is an input method composing TEXT in the window the steps
are for (`preedit:` its letting it go, and `text:TEXT` its committing it,
which is also how dictated text arrives); `dump` then has a `composing:`
line with the text and the session it is shown in, and a `typing spot:`
line for each window with where the system's windows for typing would go,
in points.
`window:unfocused` and `window:focused` are the window going out of use and
coming back into it, and `window:hidden` and `window:shown` its being covered
whole (or minimized) and seen again.
`frames:MS` runs for that long as the window does (a frame when something
arrives, moves or is due, and none in between) and says how many frames
were drawn, which is what a state costs to show. It is the only step
that draws a frame only when one is asked for, and so the only one that
shows a frame that should have been asked for and was not: `shot:` and
`texture:` draw one frame whether or not one was, `wait:` one every few
milliseconds, and `record:` thirty a second.

The snow falls offscreen too, in its months (a development build takes the
month from `HEXCODE_MONTH`, 1 to 12, when that is set), and its weather is
always the same there: that of seed 1, from its start. `snow:seed:N` has
the weather of another seed, `snow:at:SECONDS` puts it where it has snowed
that far (the weather goes by how far it has snowed, in seconds of an
ordinary fall, not by the time of day), and `snow:light`, `snow:usual`,
`snow:heavy`, `snow:building`, `snow:storm` and `snow:easing` put it at the
next moment it is that: a fall that has been so for a while, a storm a
second before its wind rises, at its height, or a second before it thins.
`dump` has a `snow:` line while it snows: how heavily (`amount`, 1 being an
ordinary fall), whether a storm is on (`storm=none`, `building`, `height` or
`easing`) with how fast the flakes fall and how far they lean, how many
flakes are falling (`flakes`: those above and below the window too, and in
a wind those still to be blown into it), how many of those are in the
window (`in_view`), how many an ordinary fall has in this window (`usual`),
and how often they move (`tick`).

The sleigh that crosses the window once or twice an hour while it snows
(`src/santa.rs`, its pictures in `src/santa/art.rs`) never flies by the
clock offscreen, so that it crosses no picture taken of something else.
`santa:fly` sets it out now, `santa:at:FRACTION` keeps it that far along
its way for a picture (0 is just out of sight on the left, 1 on the right)
and `santa:off` puts it away; `:SEED` after either of the first two is
which way it goes. Those two are errors where it cannot fly: out of the
season (so give a test `HEXCODE_MONTH=12`, or it will stop working in
February), with Snow off, in a window too small for it (narrower than
some 530 points at two pixels to a point), or after `window:hidden`.
`santa:clock:SEED` has it fly by the clock from then on, as it does in the
app, at the moments that seed gives. `dump` always has a `santa:` line: how
far along it is, where and how large in points and which frame; or that
there is none and why (`it is not the season`, `Snow is off`, `the window
is too small`, `the window cannot be seen`); or that there is none and, if
it flies by the clock, how long until the next may set out.

The sleigh, the plow, the bird, the elf, the owl and what crosses the bottom each
have a timetable of their own, a function of a seed and the clock that
knows nothing of the others. Which of them is on is decided in one place,
`src/turns.rs`: what falls due sets out at once if nothing is on, and
otherwise waits; only one is on at a time, and a pause of 30 to 60 seconds
follows each before the next is let go (the sleigh first, then the fox,
then the snowball, then the plow, then the rest in the order they fell
due: the fox and the snowball come while a storm's bank lies, and go
before the plow that would clear it).
What has waited ten minutes is dropped, and nothing is queued while the
window cannot be seen. The steps that set one out at once (`santa:fly`, `plow:go`, `perch:bird`,
`perch:elf`, `runner:reindeer` and the like) still do, whatever is on, and
what they set out is on for the queue. `turn:due:KIND[:SEED]` has one fall
due now, as its timetable would (`sleigh`, `plow`, `bird`, `elf`, `owl`,
`reindeer`, `penguins`, `chase`, `carols`, `fox`, `snowball`), so that it comes when it is
its turn;
`turn:pause:SECONDS` has the pause that runs end that soon, so that a test
need not sit through it, and `turn:off` empties the queue. `dump` has a
`turns:` line: who is on, for how long and for how long at the most, who
waits and for how long, who is next, when the pause ends, and when each
timetable next has something fall due. `cargo test turns::season --
--nocapture` prints how a whole winter goes through the queue: how often
each kind falls due and sets out, and how long those that waited did.

The snowy owl (`src/perch/owl.rs`, its pictures in `src/perch/owl/art.rs`)
is the bird's night counterpart: once in each hour from 17:00 to 07:00 by
the Mac's clock (`HEXCODE_HOUR=22` tells a development build the hour), it
glides in, lands on a window's top edge as the bird does, blinks, turns its
head right round, and glides off after 30 to 60 seconds or when the pointer
comes near; it does not come while a bird is here, and a bird that comes
while it sits keeps clear of it. `perch:owl[:SEED]` sends it at once,
whatever the hour, and `dump` has it in the `perch:` line.

What crosses the bottom is in `src/runners.rs` (the reindeer, the
penguins, the gingerbread man and the dog, the carol singers, the fox, the snowball), its
pictures in `src/runners/art.rs`, and what the window keeps and draws of
it in `src/workspace/runners.rs`. The reindeer, the penguins and the carol
singers each come by a chain of their own (`CHAINS`: from one visit to the
next a chance time in a range, 30 to 90 minutes for the singers), and a
visit, once it has set out, is worked out from its seed and how long ago
that was, and from nothing else. The carol singers are three figures and
what goes with them: the light of the lantern, drawn behind the one who
carries it, and the notes, each a figure with how far it has risen and how
much of it still shows. They stop about the middle of the window, or as
near it as is clear of the "prompts" tag, the snowman and (in a small
window, where it comes down to the bottom) the button below the stack,
lantern light and all; where nothing is clear, they walk on through. They
sing for a little over four seconds, and are gone within twenty however
wide the window. A note rises from its singer's hat through the room under the
window's last row of text and fades out over that row; it goes no higher.
`runner:carols[:SEED]` sets them out at once, `runner:at:FRACTION` keeps
them where they are for a picture, and `dump` has them in its `runner:`
line, with how many notes are in the air.

The arctic fox and the snowball go by the storms instead, as the plow
does (`src/runners/deep.rs`): each storm of the weather has a deep spell,
from when as much snow lies as `DEEPLY` (2.8, an ordinary fall that has
gone on for long leaving 1: a bank of 9.6 to 11.3 of the snow's pixels on
a lump in every window) until the plow falls due or less lies again; three
storms in four (`COMES`) have a fox and one in two (`ROLLS`) a snowball,
each by a chance of its own and due at a chance moment of the spell short
of its last eighty seconds of fall (`CLEAR`), so a fox about once an hour
and a snowball about once in an hour and a half. In a storm with both the
fox comes first, and the snowball at least the fox's visit and the
longest pause after it (`APART`), since its track leaves bare ground
where the fox would find nothing to dive into; in a spell too short for
that, only the fox comes. Neither needs a wake-up of its own (the flakes
have frames while it snows), and they come only where they come by the
clock (`hourly`). Both are told how much snow lies
along the bottom (`runners::Snowfall`, from the bank as the last frame drew
it, or as it will be drawn where none has been at this size yet): whether a
proper layer lies all along (`runners::LAYER`, three of the snow's pixels
on the whole: no ordinary fall leaves that, a storm's snow does a minute
or so in), which is for the snowball, and where along it the bank is not
deep enough for the fox (`bare`, by `deep::DEEP`, eight pixels on a lump:
behind the plow, in a snowball's track, or all of it). A fox or a snowball
that falls due without its snow does not come and is not queued
(`Stage::free_for`), and one that waited and has lost it when it is let go
does not set out, which the queue sees (no pause follows). The fox
stops where it and its leap are clear of what is to be kept clear of and
of what is bare (`spot`; nowhere, and it does not come), listens with its
head cocked one way and the other, crouches, leaps (rising no higher than
it may stand), is in the bank with its hind legs and tail up, comes out
shaking the snow off (`Puff`) and trots on: `HUNT` in `src/runners.rs`, six
seconds. How deep it goes in is the window's to say, by the bank where it
lands (`runners::dive`, kept from when it goes in until it comes out):
`SINKS` (7) of its rows go into the bank itself, drawn behind the bank's
own snow (the lip of `src/workspace/runners.rs`, as deep as that), and it
stands as high as the rest of the bank is, its tail reaching up over the
strip under the windows for that second or two; where the bank is
shallower than that it stands on the bottom edge and what it threw up
(`Plunge`, three pictures: a rim, a low heap, a heap up to its middle) is
heaped on the bank over the rest. A leap cut short goes on from as far as
it got (`leapt`). The snowball
rolls on the bottom edge itself, through the bank, growing through nine
sizes and turning an eighth at a frame (its frames are worked out in the
palette's letters, `art::SNOWBALL`), and leaves a `runners::Track`: how
far across it rolled and how far it had snowed when it set out. The bank
is told of it as of the plow's clearing (`Workspace::runner_tracks`, and
the `tracks` of `Asked` in `src/workspace/drift.rs`): in the track lies
what has fallen since, so it is bare and fills again as the plow's stretch
does. A track stays when its snowball is cut short, and is forgotten once
it has filled as full as the rest. `runner:fox[:SEED]` and
`runner:snowball[:SEED]` set them out at once (an error where no storm's
bank, or too little snow, lies; `snow:at:3836 frames:100` has a deep bank
and `snow:at:3340 frames:100` a layer), `turn:due:fox` and
`turn:due:snowball` have them fall due, `runner:due:fox[:SECONDS]` (or
`runner:due:snowball`) puts the snow that many seconds of fall (2 if not
said) short of the next fox's moment (or snowball's) and has them come by
the clock and the snow, and `dump` has them in its `runner:` line, with
the snowball's size, each track that may still show and when the next fox
and snowball are due (`turns:` has the next of them too).

The snowman in the bottom right corner (`src/snow/snowman.rs`, its pictures
in `src/snow/snowman/art.rs`, the window's side of it in
`src/workspace/snowman.rs`) takes no turn: it stands there, as the drift
lies, and is worked out from the same seed and clock, so `snow:at:SECONDS`
moves it too. `snowman:mound`, `ball`, `two`, `head`, `coal`, `carrot`,
`arms` and `scarf` have it built that far whatever the weather (`:hat`
after one with a head, with its hat; `snowman:finished` is all of it),
`snowman:slumped`, `tilted` and `heap` have it melted that far,
`snowman:none` has nothing of it and `snowman:auto` leaves it to the
weather again; a look asked for where there can be none is an error.
Only a storm builds one, finished three quarters of the way through it,
and it melts over a minute once the plow after that storm has crossed (a
plow waiting its turn is waited for, up to the queue's own bound; one that
cannot come is not). `snowman:next:waiting`, `building`, `finished`,
`thawing` and `gone` put the snow where its life next comes to that.
`dump` has a `snowman:` line: what it is, its place or why it has none (the
strip under the windows is too low for it), its stage, how many of its
parts are built and when the next change comes, and what the last frame drew (none, where something of the
window was in its place: such a frame is drawn without it).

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
