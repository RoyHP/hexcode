# Building and developing HexCode

How to build it, how releases are made, and how the parts work. For what
the app does, see the [guide](guide.md).

## Build and run

Requires Rust, by way of [rustup](https://rustup.rs), and Zig 0.15 (the Ghostty
terminal core is built from source, and that version of it takes no other
Zig):

```sh
brew install zig@0.15
cargo run --release -- [DIR]...
```

The Rust it is built with is named in `rust-toolchain.toml`, and rustup
fetches it: the same here as where a release is made, so that nothing changes
under a release by itself. To take a newer one, change it there and
`rust-version` in `Cargo.toml` with it (which is what `cargo update` goes by:
it passes over what needs a newer Rust than that). After a `cargo update` run
`scripts/packages.py`: it writes `THIRD-PARTY-PACKAGES.md`, which goes with the
app and has the licence of every package in it.

`hexcode --help` lists the options. A development build keeps its settings
apart from the installed app's (see [Configuration](guide.md#configuration)).

The app's dictation is a small Swift program built along with it (see
[The app's own dictation](#the-apps-own-dictation)). That needs a Swift
compiler and a macOS SDK of 26 or later: Xcode 26, or its command line
tools. Without them the build still works and says, in a warning, that
dictation is not built in; the app then says the same where dictation
would be.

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

The bundle holds the dictation helper too
(`Contents/MacOS/hexcode-dictate`), signed with an identifier of its own
(`<bundle id>.dictate`) and, for distribution, with the one entitlement it
needs, the microphone (`packaging/dictate-entitlements.plist`; the app's
own are in `packaging/entitlements.plist`, and both are given to
`codesign` by `scripts/bundle.sh`, nowhere else). A bundle is refused if
the helper was not built, unless `NO_DICTATION=1` says one without
dictation is wanted. On GitHub the image the release is built on has
Xcode 16 as its usual Xcode, which has no macOS 26 SDK, and Xcode 26
beside it: the workflow names that one in `HEXCODE_SWIFT_DEVELOPER_DIR`,
which `build.rs` uses for the helper alone. The app itself is built and
linked with the usual Xcode as before, so nothing else about it changes
(an app linked with a newer SDK is treated differently by macOS in ways
that have nothing to do with dictation).

Once it is signed the script has the app in the bundle decode a small
picture of each kind (`hexcode decode-picture check`: see
[Decoding in a process apart](#decoding-in-a-process-apart)), and refuses
a bundle in which that does not work, or in which no kind is decoded shut in:
what a signed program may do is not what a freshly built one may. HEICs are
left out, and that is said, unless it is told `check all`, as the script does
on GitHub's machines (where `GITHUB_ACTIONS` is `true`) and nowhere else; and
there too, whether they are decoded is the Mac's affair (a virtual
machine may have no way to), and is only said. So is it if some kinds are
decoded shut in and others are not, which the last lines name. The same
goes for videos (`hexcode decode-film check`: see
[Playing a film in a process apart](#playing-a-film-in-a-process-apart)).
By itself that has a GIF that moves played, and reads the indexes of the
other two. On GitHub's machines the script asks for `check all` here as well:
H.264 with its sound and HEVC are played too, each by a
process that is shut in and by one that is not, and the bundle is refused if
anything comes out of the second that does not of the first, or if H.264
comes out of neither. On a macOS from before the one the rules were tried on
(27) that is only said, but for a GIF.

`scripts/release.sh` does all of that and publishes the result as a GitHub
release: the disk image (also as `<Name>.dmg`, so that
`https://github.com/<owner>/<repo>/releases/latest/download/<Name>.dmg` is
always the newest), the archive installed copies update from, and
`latest.json`, the feed naming the newest version. Raise the version in
`Cargo.toml` first and write its entry in `changelog.txt`: that entry is
published as the release's notes, and a version without one is refused. Pushing a tag `v<version>` does the same on GitHub
(`.github/workflows/release.yml`), given the secrets listed there. There it is
two jobs, the tests and then the release: if the second stops, for want of a
Mac or of an answer from Apple, `gh run rerun --failed` runs that one again
and not the tests. What has been sent to Apple is asked after for up to an
hour, and not sent again meanwhile (`scripts/notarize.sh`); a job that is run
again builds and sends it anew. `master` goes to GitHub before the tag, never
after: GitHub does not let a workflow publish a commit whose workflows are not
those of the default branch. For the same reason changed workflows are not to be
pushed to `master` while a release is still being made, and an old tag's job is
not to be run again after they have been.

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
and cache expiry arrive), run on every change and every five seconds. A report
that says what the last one said is passed on every twenty seconds only
(`protocol::STATUS_SAME_EVERY`).
Claude Code does not say outright how a session is billed or whether remote
control is on, so the helper works those out: billing from the usage windows
only subscribers are sent and from the cache lifetime (an hour within a
plan, five minutes on usage credits; if you have fixed the cache lifetime
yourself, from a usage window being used up instead), remote control from
the `CLAUDE_CODE_BRIDGE_SESSION_ID` variable Claude Code (2.1.199 and later)
gives its hooks and status line while it is connected, and otherwise from
the notices it writes into the conversation's transcript.

A conversation put in the background from a session (`/fork`, `/bg`) is gone on
with by another process, which Claude Code starts with the same `--settings`: it
reports to the same session for as long as it runs. So a helper looks for whoever
listens to it among the processes it comes from, and marks what it sends as from
`outside` where that is none of them, or where it is but another terminal than the
session's is in between: what runs the conversations in the background may be a
child of the session's own Claude Code. That is heard only once the session's own
has been silent for half a minute, or if it never spoke; from one conversation at a
time; and not while a question is open in the session (`src/whose.rs`).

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
first only where the `pbcopy` on the PATH would otherwise be the system's and
the session's is there: a script of the user's own ahead of it is left alone,
and a function or an alias of that name (Claude Code defines such a function)
is looked past and still runs first. Nothing else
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
is more than a minute old (`sort_out` in `src/workspace/pumping.rs`), and
acts on nothing a program copied through its terminal in output that is
being replayed. A copy that is made is said on the session's label for a few
seconds (`copied_note`), and `dump` has it as `note=` on the session's
line.

## One ssh connection to a machine

Everything the app says to another machine goes over one ssh connection to
it, its link: the sessions there, and the errands (looking at the machine,
listing folders and past conversations, taking sessions in, ending them).
Until 0.14 each of those had a connection of its own. Two things still do:
a file dropped on a session, and the agent when it is installed.

### Why this way

Two ways were weighed. **OpenSSH's own sharing**: a master (`ssh -M -N`)
that the app starts, owns and watches, on a socket of its own, with each
session and errand a channel on it (`ssh -S`). **One agent relay** that
carries all the sessions of a machine over one ssh, with framing, flow
control and cancelling of our own. The first was taken. A channel is the
same command as before with other options, so whatever goes wrong with
sharing, the way back is the connection of its own there was before; an
errand needs no agent there at all; one session's trouble is one process's
trouble; and ssh has had the years of use that a relay of ours would not.
What the relay would do better (hold back a busy session for the sake of a
quiet one) is had by a small addition to `attach`, below.

What was measured, on OpenSSH 10.5 at both ends, before anything was
built. How long a command on the other machine takes to say its first word
(another Mac on the local network, 12 tries, median):

| | |
| --- | --- |
| a connection of its own | 167 ms |
| the link made first, then over it | 187 ms |
| over a link that is up | 42 ms |

And what sharing does to typing. Everything on one connection waits its
turn, and sshd reads up to 2 MB ahead for each channel, so a session whose
output floods (one that is being joined does: up to 8 MB is replayed)
stands in front of every other session's echo. The echo of a key in one
session, in milliseconds (median, and the 95th of a hundred), while others
flood, over a line of 30 ms there and back with 50 ms of queue, one queue
for all as in a plain router:

| line | busy | own connections | shared, as ssh does it | shared, held back |
| --- | --- | --- | --- | --- |
| 5 Mbit/s | 1 | 98 (110) | 2046 (2150) | 55 (101) |
| 5 Mbit/s | 7 | 137 (223) | 2359 (2399) | 100 (243) |
| 20 Mbit/s | 1 | 154 (417) | 556 (588) | 78 (85) |
| 20 Mbit/s | 7 | 94 (95) | 585 (592) | 78 (80) |
| 100 Mbit/s | 1 | 82 (82) | 160 (167) | 81 (83) |
| 100 Mbit/s | 7 | 84 (84) | 183 (205) | 81 (83) |
| local network | 1 | 1-2 (12) | 1-4 (24) | |

Shared as ssh does it is out of the question on a line of 20 Mbit/s or
less. "Held back" is each busy session's agent sending no more than its
part of what the line carries in 80 ms before the app has said that it
arrived: that is as good as connections of their own, and it is what was
built. (Where the router keeps a queue for each connection, connections of
their own do better than any sharing: 33 to 42 ms against 80 to 97. That
is the price: a key typed beside a flood is some fiftieth of a second
later there.)

A file going up does the same to the keys going up, with nothing at this
end to hold it back: 2111 ms at 5 Mbit/s, 538 at 20, 160 at 100, against
97, 84 and 82 with the file on a connection of its own. So files and the
agent's own program go up on one of their own.

As built, the app's own code from end to end (the medians of three rounds
each, taken in turn, on a Mac that was busy with other builds, which adds
to all of them alike; the last two columns are what the busy sessions were
sent):

| line | busy | echo, own | echo, link | all sessions up, own | link | sent, own | link |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 5 Mbit/s | 1 | 147 ms | 174 ms | 954 ms | 337 ms | 4.2 Mbit/s | 4.5 |
| 5 Mbit/s | 7 | 210 | 114 | 816 | 367 | 3.9 | 4.2 |
| 20 Mbit/s | 1 | 127 | 113 | 1022 | 300 | 16.1 | 15.5 |
| 20 Mbit/s | 7 | 161 | 111 | 862 | 618 | 15.2 | 13.4 |
| 100 Mbit/s | 1 | 57 | 72 | 590 | 331 | 40.5 | 16.4 |
| 100 Mbit/s | 7 | 105 | 89 | 688 | 310 | 73.8 | 65.8 |

That was as it was first built. Afterwards it was measured again beside
0.14.2, by turns, over a line in user space that keeps better time, with a
flood that is the same for both (a key's echo, median and 95th of 240):

| line, there and back | nothing busy | link | beside one flood | link |
| --- | --- | --- | --- | --- |
| 600 Mbit/s, 3 ms; 64 Mbit/s of flood | 6.7 (11) ms | 6.7 (11) | 6.1 (10) | 6.4 (16) |
| 100 Mbit/s, 1 ms, full | | | 22.5 (24) | 14.7 (21) |
| 20 Mbit/s, 45 ms, full | 55.0 (62) | 54.8 (63) | 106 (119) | 115 (152) |

A session after the first on a machine is there in 120 ms and not 171 over
the first of these lines, and in 215 and not 572 over the last. On a way
that became longer under the link, from 3 ms to 100 at 100 Mbit/s, 3 MB
come in 0.36 s, as over a connection made there; before that was seen to,
it took 2.6 to 7.

On another Mac on the local network a session was up in 144 ms and not 244,
the last of eight in 157 and not 304; the first after a while, for which
the link has to be made, takes some 50 to 100 ms longer than with a
connection of its own. What sharing costs that nothing here gives back:
one ssh does the work that one for each session did, and has one share of
a Mac's processors to do it with, and what a busy session may send has to
be said by an app that is waiting for its turn too. So on a Mac that is
many times over busy, and a line of 100 Mbit/s or more, sessions that flood
are sent less than they would be on their own.

### How it works

`src/remote/link.rs` has all of it but the pacing. Whoever has something
to say to a machine asks for a way (`link::ask`, or `link::way`, which
waits): a session's worker for each of its connections, and every errand
(`errand` in `src/remote.rs`). The answer is one of:

- **over the link** (`Way::Over`), with a place on it (`Lease`) that is
  given back when it is dropped. `Lease::command` is an `ssh -S` that can
  do nothing but ask the link's master for a channel: left to itself ssh
  would connect on its own when that fails, and nobody here would know
  which it was (`ProxyCommand=/usr/bin/false` keeps it from that);
- **over a connection of its own** (`Way::Own`), as before there were
  links: `ssh_command`;
- **not now** (`Way::Down`), with what ssh said, which is explained as
  ever;
- or a link is being made, and word comes when it is worth asking again.

What is known of a machine's links is in `Place`, which knows nothing of
processes and is told the time. A link is *being made*, then *up*, and may
be *left to those on it*: nobody new is given a place, and it ends with
the last who has one. That happens when

- nothing is heard over it. A new channel that has had no word for a
  second and a half, on a link over which nobody else has heard anything
  for as long either, finds it hanging (`Lease::silent`) and asks again,
  and another is made. (An errand's first word is one of its own,
  `UNDER_WAY`, and a session's is that its agent has begun, so that a
  machine slow to answer a question, or to start a session, is not taken
  for a link that hangs. A link that has just been let in is given all the
  time a connection ever was, and a machine that takes long gets four
  times what the slowest of its last eight first words took.) If it was
  the machine that stood still, and not the link, the first attempt goes
  on there when the machine does, beside the second: see
  [One daemon to a session](#one-daemon-to-a-session). The link is not
  ended, since it may only be slow, and
  those on it may be getting on well enough; if it is dead, its own ssh
  finds that out, as each session's did before;
- `~/.ssh/config` or `/etc/ssh/ssh_config` is not as it was when the link
  was made: the name may be another machine's by now;
- it takes no requests, its socket having been cleared away.

A link with nobody on it ends after a minute, which is as long as it takes
to pick a folder on a machine and start a session there.

What goes wrong, and what comes of it:

| what | what happens |
| --- | --- |
| the machine cannot be reached | one ssh tries for all who wait, and all are told why; each asks again in its own time (0.3 s to 8 s), and the first of them has the next try made |
| it can be again, while an attempt is under way that was begun too early | when that is two and a half seconds old, one of those somebody waits for (a new session, a list) goes ahead with a connection of its own. As soon as anybody gets through, over a link or not, all are told, also those that found no way and were waiting to try again (`link::reached`, `link::when_reached`); the old attempt is let be |
| the link dies, or its ssh is killed | every channel ends at once; the sessions ask again 0.3 s later, the first has a link made and the rest wait for that |
| it hangs | its ssh notices in ten to fifteen seconds (`ServerAliveInterval`), as before. Nobody new waits for that: see above |
| the machine refuses another channel (`MaxSessions`, 10 unless it is set) | that one has a connection of its own, and so has any other until somebody leaves the link (for five minutes; then it is tried again) |
| the link is let in and ends at once, each time | no more than two are made for whoever asks, who then has a connection of its own; a session that four times found nothing at the end of a link has its own from then on, until it is reached |
| the session cannot be started or joined there (the disk is full, the agent will not run) | it says why, and is tried again, after longer each time, up to 8 s. That others get through is no news to it |
| sharing cannot be had at all (an ssh that does not know it, no place for a socket) | each has its own connection, and it is tried again after five minutes |
| one session or errand ends, fails or is given up | its own `ssh -S` ends, and with it its channel; the others never hear of it |
| the app quits, crashes or is killed | the link's ssh is ended (below); the sessions carry on under their agents |

A session that fails waits before it tries again (`src/remote/retry.rs`):
0.3, 1, 2, 4 and then 8 seconds, from the beginning again after a connection
that held for half a minute. Word that somebody got through to the machine
ends a wait early, and is somebody's: it may come as often as it likes and
be wrong for this session each time. So each word is for one wait and never
for a later one (waits are numbered, and `link::when_reached` is a wish that
ends with the wait), and after a wait was ended by one, the next is not until
as long as that is has gone by. That is at the most two tries for each there
would be with no word at all, whoever says what: `retry.rs` is held to it by
a clock of its own, and the tests of `remote::link` count the connections.
(Once it was said by whoever heard anything at all over a connection of their
own, be it that the disk is full there. A session that heard that ended its
own wait with it, and was tried up to twenty times a second.)

Whether an ssh that could not make a link failed for the machine's sake or
for sharing's is told by what it said (`unmade`): only what is known to be
about reaching a machine is taken for that, and for anything else a
connection of one's own is the test.

Two copies of the app have a link each: a link is numbered and its socket
is in a folder of its own. Two entries in the list of machines for one
host are one place (`same_host`), and share. A machine that is renamed
changes nothing; one given another address, or taken off the list, keeps
its link for as long as there are sessions on it, at the address they were
started at.

### What becomes of a link when the app goes

An ssh for each session ended when the app did, however that was: its
input was a pipe from the app. A master has no input to lose. So it is
started by a few lines of shell (`KEEP`), one half of which becomes ssh
while the other waits for the end of a pipe that only the app holds. When
that comes, it ends the process group the two are in (ssh, a
`ProxyCommand` it may have started, a wrapper in ssh's place), with
SIGKILL if that takes over a second and a half, and removes the socket and
its folder. The app itself has no other way of ending a link than to let
go of the pipe: so there is one way, and it is tried every time. So a link
outlives the app by a moment, two seconds at the most, however the app
went; it would stay only if that half were killed by itself. A setting of
the user's that has ssh go on by itself once it is let in
(`ForkAfterAuthentication`) is overridden, for that ssh would be in no
group of ours. One too old to know the word (before 8.7) would not run with
it, so it is asked first, once in the app's life and as the app starts, with
`ssh -G` (`link::stay`). It is asked with `-F /dev/null`: the user's settings
may have programs run (`Match exec`), which is not to be done once more for
this. Something in ssh's place that knows no `-G` may do anything: it is
given no way to connect, nobody waits for it for more than a second, and
after five, or when the app goes, it is ended with all that it has started.
If it did not say, it is taken not to know.

The socket is `hexcode-ssh-<pid>-<number>-<random>/s` in the user's own
temporary folder (mode 700), or in `/tmp` where that path would be longer
than a socket's may be (104 bytes, of which ssh wants 17 for the name it
first makes it under) or has something in it that ssh reads as its own.
Folders left by an app that is no more (only the whole machine going down
leaves one) are cleared away the first time a link is made.

### Security

A link is made with the same settings as each connection was, and reads
the same `~/.ssh/config`: keys, agent, `ProxyJump`, host key checks and
`BatchMode` are what they were, only once for all and not once for each.
`ControlMaster`, `ControlPath`, `ControlPersist` and
`ForkAfterAuthentication` there are overridden:
the app neither uses nor touches a connection the user shares. One thing
is different. While a link is up, any program run by the user can have a
channel on it through its socket, without the key; with a key that has to
be confirmed or touched for each use, that is a little more than such a
program had before. It is what `ControlMaster` always means, and
`share_connections` in the settings file turns it off.

### One daemon to a session

A session is started by the first `attach` that finds it not there. Two may
at once: the app has given up on the first, or two copies of it ask. Until
the app shared connections that was rare; a machine that stands still for
longer than the app waits over a link makes it common. Two daemons would
each run Claude Code, and only the one whose socket came last could ever be
seen. So (`src/agent/single.rs`):

- `attach` holds a lock on `<id>.start` from before it looks a second time
  until the session answers. Another that comes meanwhile joins what the
  first starts. One whose app has hung up starts nothing and joins
  nothing;
- the daemon holds a lock on `<id>.lock` for as long as it lives, taken
  before anything else. One that finds it held leaves, having touched
  nothing. The locks are the system's (`flock`) and go with whoever held
  them;
- its socket is bound under another name, listened on, and only then given
  its own, with a hard link, which takes nobody's place. A socket that can
  be seen answers, or its daemon is dead; clearing away what dead sessions
  left (`sweep_dead_sessions`) goes by that, looks at none younger than a
  minute, and takes the lock first;
- a session is over only when nobody holds either lock. Its socket may be
  gone for some seconds though its daemon lives (cleared away; see below):
  an app that comes back just then, or asks for the session to be started or
  ended, waits until it is there again (`find`), and `attach` goes without a
  word if it does not come, which the app takes for a connection lost and
  not for the end of the session.

An agent from before all this may be starting the same session: it takes no
lock, removes the socket it finds and binds its own, and clears all of the
session's files away if it cannot. So `attach` waits where a description of
the session (`<id>.spec`) was written within the last ten seconds and no
daemon answers; a daemon looks whether its socket is still its own, four
times a second for its first minute and every five seconds after that,
puts everything back if it is gone, and in that first minute leaves if
another answers there; and since all builds run sessions under
one copy of the agent, `attach` sees to it afterwards that what it launched
was this build. Under launchd a session's job is one by its label, and
starting it ends one that was there: only whoever holds the lock for the
start does that, and only once nobody holds the daemon's.

This was tried by holding `attach`, or the daemon, at each call of the
system it makes on the way, for 1 to 30 seconds, with a second start 3
seconds later or just as the first went on; by killing it there; and with
two apps at once: with this build at both ends, and with 0.14.2 at either.

### Holding a busy session back

ssh gives each channel a window of 2 MB and no way to change it, so it is
done in `attach`, which is always the app's own build. One frame was added
to the wire format, `G` (`Frame::Go`), JSON: from the app, `upto`, how many
bytes of output may be sent over this connection in all, and `ping`, a
number to be said back; from the agent, `pong`. `attach` answers it
itself, as it does requests for pictures, and sends output no further than
it was told, in frames of 16 KB at the most; a word asked for goes ahead of
what is held (`Gate` and `send_as_let` in `src/agent/relay.rs`). What the
session's daemon says meanwhile is taken from it and kept, up to 2 MB
(`Hold`), as sshd did: the daemon takes an `attach` that reads nothing for
two seconds for gone. Told nothing, `attach` holds nothing back, so a
connection that is not shared is as it was, and so are an older app and an
older agent (each skips the frame).

How far to let each go is worked out in `src/remote/pace.rs`, from how long
a word takes there and back while output is coming. The quickest there has
been is what it must take; half as long again on top of that (10 ms at the
least, 50 at the most) is what it may wait behind other things. Longer, and
too much is on its way; not so long, with all of it used, and there may be
more. A word that is late while a good deal less comes than the link has
lately carried was kept waiting by something else, a machine busy at
either end, and is not counted, unless it is so late (a quarter of a
second) that it would be felt. (Without that, a Mac at work on a build
had a quarter of its link.)

What it must take can change under a link that stays up: a VPN that goes
by another machine now, a Mac that was taken elsewhere with its address
kept. So if six words in a row are late, and what was let go does not
explain it at the best the link has ever done, the quickest of the six is
what it must take from then on. (On a slow line even the least that is let
go makes every word late; that is explained.) It falls again with the
first word that is quicker, and since none is while a flood fills the
longer way, it is looked at with next to nothing on its way after every ten
seconds of a flood without a pause, once it has risen.

The sum is shared out among the sessions that are busy. A picture being
fetched is no part of it, being held to 128 KB ahead by a window of its
own; its bytes are counted among what the link carries, or a link busy
with one would be taken for one that something else keeps waiting. The module's tests run it on a model of a line, at speeds from 5
to 900 Mbit/s, with machines that are prompt and machines that are not.

## How a picture on another machine gets here

A picture's path in a session's terminal is a link (`Session::picture_link`
in `src/session.rs`, by `pictures::find`): in a session on this Mac one
that names a file there is, as any path is, and in one on another machine
every path named as a picture, since nothing there can be looked at from
here without asking. The link's target is `picture:` and the path, which
no program can declare (`links::valid_target` takes web and mail
addresses only). A click on one, once it is seen not to be the first of
two, opens the viewer (`src/workspace/viewer.rs`), and the pointer resting
on one for 350 ms asks for its preview. Nothing is read, here or there,
before one of the two.

On this Mac the file is read by a thread of its own
(`pictures::read_checked`). On another machine it is asked for over the
connection the session has. Three frames were added to the wire format
for that:

- `C` (`Frame::Can`), agent to app, JSON: what the connection can be
  asked besides the session itself, now
  `{"pictures":true,"joins":true,"films":true,"texts":true}`
  (`joins`: it finds the file of a path that was cut off on the app's
  screen, see below; `films`: see
  [the section on those](#playing-a-film-in-a-process-apart); `texts`:
  [Markdown files](#how-a-markdown-file-is-shown)). It is the first frame of a connection, before the
  daemon's welcome.
- `F` (`Frame::Fetch`), app to agent, JSON: a number of the app's
  choosing, the path as written, the folders the session works in there
  (where Claude Code reports, then where it was started), the most bytes
  wanted, under `unless` the size and time of change of a copy the app
  holds already, and under `preview` the longest side in pixels of the
  small copy wanted in the file's place (nothing for the file itself);
  or the number and `"cancel":true`; or the number and under `got` how
  many of the picture's bytes have arrived so far. Of a film the first and
  the last say under `window` how many may be on their way.
- `P` (`Frame::Picture`), agent to app: the number as eight bytes, one
  byte for the part, and the part. `b` begins (JSON: how many bytes
  follow, where the file was found, when it was last changed, in
  milliseconds since 1970, and under `whole` how long the file is where
  what follows is a small copy of it, and under `film` how large and long
  the film is that it stands for, of which nothing need follow), `d` is bytes (32 KiB at most,
  `pictures::PIECE`), `e` ends, `s` says the file is still the one the
  app holds and nothing follows, `x` refuses (a word and what goes with
  it: `pictures::Refusal::code`).

They are answered by `attach`, the process ssh runs, and not by the
session's daemon (`src/agent/relay.rs`). `attach` was a pipe of bytes
between ssh and the daemon's socket; it now passes whole frames on, both
ways and untouched, and keeps `F` for itself. Each way it reads as much
as there is to read at once and passes on all the whole frames in that
in one write (`Frames`: a run of 64 KiB, so a flood of small frames costs
what the pipe of bytes did), and there is one writer to the app, taken
in turn (`Turns`: whoever asked first writes next, so a picture's piece
waits for at most one run of the session's output and the session's
output for at most one piece). Neither is ever cut by the other. Since
the app runs its own build's `attach` on every connection, a session
started by any earlier build can be asked for pictures, and its daemon
never hears of it. `relay::pipe` is the whole of it over any four ends,
which is how the tests run it between real pipes and a socket pair.

Taking turns at `attach`'s writer is not enough over a link that is not
fast: what `attach` has written is not yet with the app, and sshd reads
up to two megabytes ahead of the link, so a picture written as fast as
the pipe takes it stood in front of every echo for as long as those two
megabytes took to cross (1.3 s at 20 Mbit/s). So the app says what has
arrived, with an `F` carrying `got` for every piece of bytes
(`fetch::Fetches::piece`), and the agent never has more than
`pictures::WINDOW` (128 KiB) sent and not yet said to have arrived
(`serve::Flow::room`): an echo then waits for that much and a piece at
the most, some 70 ms at 20 Mbit/s. A picture nothing is heard of for thirty seconds is given
up. A cancel stops it at once (`Flow::stop`): no piece is written after
it, and a small copy that is being made is made no further. For a preview
the agent sends no more than such a copy (`decode::preview`, by way of
`apart::preview`: 900 pixels on the longer side, a JPEG, or a PNG
where the picture is see-through anywhere; the file itself where that is
no larger), so that pointing at a path costs some tens of kilobytes
whatever the picture is.

Both ways round stay as they were. A build from before skips a kind of
frame it does not know if its payload is no more than 64 KiB
(`Frame::Unknown`), and every new frame is that small: an older app that
met a newer `attach` would skip its `C` and never ask. An older `attach`
says no `C`, and the app then sends it no `F` and says at once that the
agent is older (`fetch::Line::Old`); the session itself is untouched. A
test holds the new frames to those two rules
(`what_is_new_for_pictures_is_skipped_by_a_build_from_before_it`).

What the agent will send (`pictures::serve`, by `pictures::open_checked`,
which the app uses for its own disk too): a path whose name ends as a
picture's does; resolved from the home folder if it starts with `~`, as
it stands if it is a full path, and otherwise in each folder the app
named (those named in full or from `~`; a diff's `a/` and `b/` are tried
without); opened without waiting (a pipe is not sat at); a regular file,
whatever links lead to it; no more than 25 MB (`pictures::MAX_BYTES`, and
no more than the app asked for); whose first bytes are a PNG's, JPEG's,
GIF's, TIFF's, WebP's, BMP's or HEIF's (`pictures::begins_as_picture`). It
sends no more bytes than the file had when it was opened, and says so if
it had fewer by the end. What a path names is looked at before it is
opened and again after (`fs::metadata`, then the opened file's own): a
device or a pipe under a picture's name is refused without being opened,
and what was swapped in between the two is refused by the second. For a
preview a file that is in iCloud and not on the disk is refused too
(`Refusal::Away`: reading it would fetch it, and pointing at a path is
not asking for that). At most four are read at once for a connection;
refusals are said by one thread of their own, which holds eight at the
most and lets the rest go unsaid (the app gives those up itself), and
never by the thread that passes on what the app types. The place one has
among the four is given back however its thread ends (`serve::Place`),
and one whose decoding came to nothing is refused. Nothing is ever done
with the file but that.

What the app accepts (`src/remote/fetch.rs`): bytes only after a
beginning, no more than the beginning said, and no more than 25 MB
whatever it said; anything else is given up and the agent told to stop.
Two are fetched at a time over a link and the latest asked for goes
next. One of which no more bytes come for twenty seconds is given up (a
piece with nothing in it is not bytes), and so is one that takes more
than ten minutes in all. One that whoever asked no longer wants is given
up too (`fetch::Ask::stop`, looked at with every frame that arrives and
at least once a second), and the agent told to send no more of it. When
a connection goes, or the link does, whoever asked is told (a reply that
is dropped unanswered says the picture was lost).

The viewer reads two pictures at a time at the most, from the disk or
from other machines, and keeps six more waiting, the latest wanted
first; one that is no longer shown anywhere when its turn comes is not
read (`Reads` in `src/workspace/viewer.rs`), so holding an arrow key
down reads only where it stops. The bytes are checked again for how they
begin and decoded, in a process apart
([the next section](#decoding-in-a-process-apart)), by `pictures::decode`:
ImageIO and Accelerate, by a handful of functions declared in that file,
so no crate was added. What the system itself takes the bytes for is
asked first (`CGImageSourceGetType`), and only the kinds that are shown are decoded
(`pictures::DECODED`): a file begins as a TIFF does and is a camera's
raw picture to the system, and those are not decoded, whatever they are
called. A picture is decoded to at most 4096 pixels on its longer side
(900 for a preview), the right way up, in sRGB, over a chequered ground
where it is see-through; one that states more than 120 million pixels is
refused before it is decoded.

The pixels are taken straight from the system's decoder into memory of
the process's own (`decode::straight`: `vImageBuffer_InitWithCGImage`, then
scaled and turned here), and the picture is not drawn to get them. What
CoreGraphics draws it keeps a decoded copy of, in memory it marks as
free to be taken back but gives up only when the system runs short: two
blocks of 64 MB for each large picture, up to two gigabytes, which `ps`
counts against the app. A test holds the two ways to the same pixels,
whichever of the eight ways up the picture lies
(`the_pixels_taken_straight_are_the_picture_as_it_is_drawn_whichever_way_up`);
drawing remains for a picture the first way makes nothing of, such as a
HEIC of ten bits to the colour: the system scales it
(`CGImageSourceCreateThumbnailAtIndex`) and that is drawn. The system
makes nothing of one so thin that its shorter side would come to less than
two pixels (5000 by 8, at 900), so that one is drawn as large as it is and
scaled here (`decode::too_thin`, `drawn_whole`). Any of the system's
functions may give nothing for a file it does not like, and to let go of
nothing (`CFRelease` of null) ends the process: `decode::Held::of` is the
one place what they give is taken, and holds nothing where there is
nothing. The tests of that run themselves again in a process of their own
(`alone`), so that a trap is a test that failed and not the end of the
run. The pixels
are held in memory mapped for them and unmapped when they are let go
(`pictures::Pixels`), not in the allocator's, which keeps what is freed
to it.

Halved copies are made for drawing it small (`Scene::create_image`). The
last sixteen pictures are kept (`pictures::Kept`), or 192 MB of them
counting what is drawn (a picture drawn is held once more, by the GPU),
each with its file's size and time of change: one that is asked for
again more than a second and a half after its file was last seen to be
the same is shown at once and asked after (`read_checked` with what is
held, or `unless`), and replaced if the file is another now. Whatever
stays on screen is asked after again (`After`, a deadline of the frame's
and no timer): a second and a half after it was read or its file last
seen, and with nothing new coming of that, 3, 6 and 12 seconds after each
time before, and then no more; a file that has changed begins that anew,
so one still being written ends up whole. The same goes for one that could
not be shown, where a moment may change that (`may_pass`), and a file
that was read and made nothing of is known by its size and time and not
read again while it is the same. Where there is no asking (the connection
is down, the session has ended), the one shown stays, and it is asked
after when the connection is back (`After::next`). Word that the file is
still the one held, come after that one was let go, has it read
(`Came::Unread`). A preview's small picture is kept apart from the picture itself
(`Named::small`); the picture itself does for a preview where it is
kept, and the small one is shown in the viewer while the picture itself
is on its way. Ten seconds after the last viewer and preview closed,
everything kept is let go (`Viewer::forget_when_idle`, a deadline too).

A preview is asked for only when the pointer has moved onto a path
(`Viewer::stirred`, from the windows' pointer moves) and then rested
there. A path that comes to be under a pointer lying still, because a
program printed it there or the text scrolled, is a link like any other
but starts nothing: what is on screen is not the user's doing, and
nothing is read or decoded on its word alone.

`attach` reads the file, so it is read as a process started over Remote
Login: macOS keeps the Desktop, Documents and Downloads folders and other
disks from those unless "Allow full disk access for remote users" is on,
whatever leave the session's own process (`hexcode-agent`) has been
given. The refusal says so.

Where a path is in a terminal's text is `pictures::find`'s to say: all
there is between `[image]` and the size on a line Claude Code writes of
a picture, over the rows the terminal wrapped it onto and over the rows
the program broke it onto itself (below); elsewhere, and after an
`[image]` with no size and more than one word after it,
a run of a path's characters, and of a run with colons in it
(`src/app.rs:12:shots/a.png`, `label:shots/a.png`) the first part named
as a picture, with nothing taken from an address (`//`). A web address
is found before any of this (`Session::find_link`).

Claude Code sets the line out in columns (the mark, the path, the size, or
two of them as one text), and in a narrow window each goes on below itself.
`src/pictures/broken.rs` reads the rows back: the path goes on in every row
from the same cell, with what there is of the size taken off its end, until
it has a picture's name. A window made narrower since wraps those rows, so
they are first put together as they were written (`src/pictures/lines.rs`),
and the cells of what is found are mapped back to where they are now.

What is written at a cell is then one of four things (`pictures::Written`): a
path in such a line, a run of text named as a picture, *part* of a broken line
of which no path comes there, or nothing of a picture. Only of the second and
the last is it asked whether it is some other file's path (`Session::look_at`).
So the rows under an unfinished marked row are part of it and of nothing else,
and there is never a link to the end of a broken path, not even to a file that
is called so: not when no path comes of the rows, not when there is no such
picture, and not before that is known. The one thing that cannot always be
told is the first row the terminal has kept, as the rest of a line whose
beginning is gone. It is taken for that if it ends in a picture's name with
something of a size after it, or is set in like a column
(`Broken::cut`); a bare name at the very edge is read as what it says.

Neighbouring columns can overlap by a cell, so that the last letter of a row is
under the size, and a space at which a row was broken is gone in any case; the
screen does not show either. Such a path therefore has a mark at each place
where the rows meet (`src/pictures/gaps.rs`), and is a file's only once that
has been found: `gaps::find` goes through the folders for names that are the
same but for a letter or a space there, no more than so many of them and for
two seconds at the most, and takes the only one there is, or the only one as
large as the size says. One that takes a letter nobody saw has to be as large
as that, as far as the size can be read. (One with nothing missing need not
be: a picture is often written again after its line was.)

In a session on this Mac the looking is `src/pictures/sought.rs`'s: in a
thread, once the pointer has rested on the path for as long as a preview waits
(it lists folders, and macOS may ask the user about some), or at a press, which
waits for it for up to 40 ms. Nothing is looked for because it is on the
screen. A session has one search at a time; when the pointer has gone on it is
told to stop, and the path the pointer is on then is the next. The app has four
at the most, so that a disk that does not answer costs no more than those. On
another machine the path is sent marks and all, and the agent looks when the
picture is asked for. An agent that does not say `joins` is not asked for such
a path.

`src/pictures/laid_out.rs` lays such lines out in all the ways Ink has, in
windows of every width, with files called nearly as the pictures are and as
every row of their paths, and holds the reader to the picture's own file or
none. `src/session/picture_lines.rs` puts them through a session, with a
terminal, files on the disk, and a window made narrower, wider and shorter.

Return in the viewer hands the file to what opens any clicked file
(`links::open_command`: Preview, by name). For a fetched picture that is
a copy, written then to `hexcode-pictures-<pid>` under the system's
temporary folder (mode 700), in a folder for the machine and folder it
came from, under its own name with nothing in it that could lead out;
`Workspace::shutdown` and the viewer's own end remove the folder, and
the folders of runs that are no more are cleared away when the app
starts. Cmd+C puts the file itself on the clipboard, under the system's
name for its kind, if it is a PNG, JPEG, GIF or TIFF
(`pictures::kind_of`); for the other kinds, and beside a JPEG, an
uncompressed TIFF of the picture as it is kept (`pictures::pasteboard`).
The bytes copied are the fetched ones where the picture was fetched; a
picture on this Mac is read again for it, off the main thread, by the
same checked read and only if the file is still the one shown (its size
and time of change), and failing that the TIFF alone is copied.

A picture can also be opened from the panel of a project's files
(`Workspace::viewer_look`): at once, over the main window, whichever session
has the focus. What it is open over is kept apart from who fetches it (`Over`
and `Open::session`): one opened from a terminal goes when another session
takes that terminal's place, one from the panel goes with the panel, and is
fetched by any session on its Mac (`lending`), another if that one is closed.

The viewer asks for a frame when a click has waited long enough, when the
pointer has rested long enough, and when a picture arrives
(`Workspace::viewer_pump`, by the app's ordinary wake-up); it asks for
none while it is open and nothing changes.

## How a Markdown file is shown

A Markdown file is a picture to the viewer until it is there: its path is found
by the same reading (`pictures::named_to_be_seen`), it is read by the same
checks (`pictures::open_checked`, with a most of its own, 2 MB, and no byte 0 in
it) or fetched by the same frames, and is kept, asked after and let go as one
(`Picture::text`). Only an agent that says `texts` is asked for one
(`fetch::Line::Seen`); for a preview it sends the first 16 KB. What stands after
the path as its line (`:120`) goes with the link's target
(`pictures::to_target_at`).

`src/reading.rs` and what is under it know nothing of windows. `blocks.rs` takes
the file apart with pulldown-cmark (no default features: a reader, and nothing
that writes HTML), on the thread that read it: what it makes is one string with
all that is said on the page, the runs in it that are written one way, each with
where it begins in the file, and a list of blocks, each in a quote or an item
that is known by its number. Nothing there or later calls itself, so no depth is
too deep for the stack. HTML, and what a file says of itself between two lines
of dashes at its top, are text. If the crate should ever panic over a file, or
something in it is in more than 250 quotes or lists (for which the crate takes as
long as there are lines times how deep they are), it is shown as it is written
and not laid out. So is one whose tables come to more than two million cells: the
crate fills a short row up to as many as the first has, and limits that for each
table, not for the file.

`lay.rs` lays it out for a width: rows of pieces that say which bytes of that
string they are, and in which cell. No text is copied, so two megabytes of
whatever takes the most (a heading of one letter, over and over) come to about
110 MB, and ordinary text to a few. It is done on a thread of its own
(`workspace::viewer::reading::Page::tend`), for each width once; until it is
done the page as it was stays, and one that is no longer wanted is told to stop.
`sheet.rs` is what is open of it: the first row in sight, what is selected and
found, the keys. It draws the rows in sight and no others, as cells, by the same
canvas the panel of a project's changes has (`changes::canvas`), into a
texture that is written again only when something on it changes. Where one is in
it is kept as a place in the file and not as a row, so that it stays through
another width, the text as it is written, and a file that has changed before or
after it (`reading::moved`).

The colours are worked out of the terminals' theme (`colours.rs`): its ground,
its text and its sixteen colours, each moved towards the colour of the text for
as long as it does not stand out from what is behind it by 4.5 to 1. A test goes
through every theme there is, and two light ones.

Where a link leads is told by its words alone (`reading::leads`), and nothing is
looked for or asked before it is clicked: what passes `links::valid_target` is
opened as a link in a session is; a path that is named as something the viewer
shows is opened there; `#name` is a heading of the same file; and all else,
`file:` and any other scheme among it, does nothing. A path is looked for from
the folder the file is in, on the machine the file is on: a file on one Mac
cannot name one on another.

Return gives the editor the file itself, or for a fetched one a copy beside
those of pictures, with mode 400.

The tests are in `src/reading/tests.rs` and at the end of
`src/workspace/viewer/reading.rs`. One lays out a file with everything in it
(`src/reading/everything.md`) in every width from 12 to 40 and some more, and
holds it to nothing left out and nothing over the edge; another goes through two
megabytes each of what is hardest to read, and fails if one of them does not
come to an end within twenty minutes or takes more than 400 MB, which has
nothing to do with how fast the machine is. In `dump` the rows in sight of a
page that is open are printed under `viewer page:`, and those of a preview under
`preview page:`.

The panel of a project's files shows such a file as it is written, with its
numbers and the marks by what has changed, and Return lays it out in the viewer
over the panel. To have it laid out in the panel itself a `Sheet` would have to
stand in for the page there (`changes::view::Content`), with its own scrolling,
selection and bar beside those the panel has for rows of a file, and the marks by
changed lines brought over to rows that are not lines.

## Decoding in a process apart

The system's decoders are given files nobody has looked at, at times only
because the pointer rested on a path, and one that traps or overruns takes
its process with it. So they are never called in the app, nor in `attach`:
`pictures::decode` is called by the child alone, and for each picture this
program is started once more, as `hexcode decode-picture show|small|over
KIND close|wide|out prove|at-once`, which `main` looks for before anything
else. A test reads the source, the dictation helper's too, and fails if any
of the system's names for decoding is used anywhere else, or if anything of
`pictures::decode` but `Decoded` is named by anyone else, under whatever
name (`the_systems_decoders_are_called_in_the_child_and_nowhere_else`; the
app's icon in the Dock is an `NSImage`, made of a picture of the app's
own).

Three things are done so (`apart::Work`). The viewer has a picture's
pixels to *show* (`apart::decode_to`). The agent has a *small* one made for
a preview (`apart::preview`). And a picture pasted into a session on another
Mac that is of a kind Claude Code does not take from a file is written out
as another kind, *over*, as large as it is (`apart::made_over`):
`pictures::convert` says which of the pictures in a file is taken, that a
HEIC becomes a JPEG and all else a PNG, and what is too large, and
`decode::made_over` does it. (A HEIC in greys with ten bits to each becomes
a PNG too: the system writes the white of those as green in a JPEG, on
macOS 27.)

**What passes.** One end of a socket pair is the child's standard input,
and both speak over it (`src/pictures/apart/wire.rs`); its standard output
and error go nowhere, since the system's frameworks print to them. The
child begins: a fixed word, the version of the format, which build it is,
whether it is shut in, and what it could still decode then, if it was to
find out. Only then is it sent what is wanted (which of the three, how many
pixels on the longer side at the most, how many bytes follow) and the file:
up to 25 MB of it, or 200 MB for one to be made over. It answers with one
head of seventeen bytes, the pixels or the file it made after it, and the
end of the stream. The size it gives is held to what was asked for (and to
4096 a side, 120 million pixels, and 200 MB for a file) before room is made
for it, and so is the size the picture is kept at to that: no larger, and of
the same shape. The length is worked out from it, and anything else at any
point is no answer. With 256 KB of room in
the socket 64 MB of pixels cross in 4 ms (a pipe takes 9, a socket pair as
it comes 38, and shared memory copied out of, as it has to be, 5), so
nothing is shared.

**Which program.** The build that is running, wherever its file is by now
(`src/pictures/apart/program.rs`). As the app or `attach` starts it opens
its own file (in the bundle the copy that stands alone, `hexcode-agent`,
which has none of the app's entitlements) and keeps it open: `F_GETPATH`
says where that file has been moved or renamed to, and when it is nowhere,
because an update took its place, what is held is copied to
`hexcode-decoder-<pid>` under the temporary folder (mode 700, gone when
the app quits, or when the next is made) and started from there. (The app's
own program, started to read the clipboard, is held and copied the same way,
to `hexcode-itself-<pid>`: the two are not the same file.) A build
is known by its Mach-O file's `LC_UUID`, which the linker makes from what
is in it and signing leaves alone. It is looked at in the file before that
is started and said by the child after, so another version is sent
nothing.

**One child for each picture**, ended when it has answered: starting one and
shutting it in costs 10 to 20 ms over decoding in the app, and a HEIC's 60
to 100 (it has to reach the system's video decoder anew). One kept for the
next picture would save that, and would let one file have a say in how
another is decoded. The viewer reads two pictures at a time and a connection
four. A pasted one is made ready on a thread of its own, up to eight of them
at once, but they are made over one at a time in the whole of the app, in
the order they came (`convert::Turns`): each may take gigabytes on the way.
Where one takes more than half a minute, the next goes beside it, so that a
file its decoder hangs on does not hold up what is pasted elsewhere.
The one who waits looks up every 20 ms, and ends the child (SIGKILL, and it
is waited for) when the picture is no longer wanted (`Reads::keep_only`,
`Flow::stop`, a lot's `wanted`: a pasted one whose session has closed is
given up while it is made over, or waits for its turn), when it has taken
twenty seconds, and when it has 3 GB of memory (`proc_pid_rusage`; macOS
refuses any useful `RLIMIT_AS`, `RLIMIT_DATA` or `RLIMIT_RSS`). One to be
made over has three minutes and 5 GB (`Work::limits`). A picture's time
begins when the child has said that it is there, for which it has a minute:
how long a busy Mac takes to start it is not the picture's doing. The child
has a thread that waits for the process that started it to go (`kqueue`,
`NOTE_EXIT`) and ends it then, however that went, or some time after it
would have been given up. It may write no file, start no process and leave
no core (`setrlimit`), and a trap or a bad address ends it by a handler that
only exits, so that macOS writes no crash report for a picture made to do
that.

A child that came to nothing is a picture that could not be decoded
(`Refusal::Undecoded`), and says in the log how (`RUST_LOG` as ever). The
same bytes asked for again within a minute are refused with no child
started (`Fallen`): the viewer knows a file it could not show by its size
and time, but `attach` is asked again for a preview that stays up, and
would otherwise run into it four more times. One that only took too long is
refused for ten seconds: it may have been the Mac that was busy. A file that
has changed is another file.

**Shut in.** Before it says it is ready the child gives up what it can do
besides decoding, by the system's sandbox (`sandbox_init` with a profile
of its own, `child::rules`; it needs no entitlement), and sees for itself
that it has: `/` is then not to be read. Where it is all sums (`only_sums`:
every kind but HEIC, except for a TIFF that is made over) nothing is left
but reading what is under `/System/Library` and `/usr/lib`, what the
processor is (`sysctl hw.*`), and two drivers: no other file is read, none
written, no network, socket, service of the system's or other process
reached, and nothing started. The drivers are the one that shares memory
through the kernel (IOSurface) and the one that has a JPEG decoded by what
the Mac has for that. A JPEG with a map with it of what is brighter than
white, as phones and Lightroom write them, one in the colours of films (PQ,
HLG) and one of twelve bits to the colour are decoded by way of the first or
not at all: refused it, the system hands over a picture with nothing in it.

What one thing that is let does to another is not to be foreseen. With the
first of those drivers and no `sysctl hw.*` every ordinary JPEG of a million
pixels or more came out black, and was said to be fine: it is decoded in
strips then, as many as there are processors, and there were none. With the
driver for JPEGs and no leave to look at its properties
(`iokit-get-properties`) all came out, but by other sums, and not quite as
in the app. So the rules were held to some 800 pictures of every kind and
flavour, decoded by them and by nothing held. All came out the same to the
last bit, but for one sort: a JPEG that is decoded to a million pixels or
more is a step off here and there, one in the colours of films (PQ, HLG) two
or three on the whole but some forty in a strong red, and either more at the
edges of strong colours where those are kept at half the size (as most are).
The system has a third driver
(`IOSurfaceAcceleratorClient`) turn those into red, green and blue, and does
it itself without. It is not let: a driver is a way out of such a process,
and what is lost is seen in those of films alone, beside the other.

A HEIC is decoded by the system's video decoder, a service of its own, by
way of IOSurface and the graphics processor. Rules that name what is let
were tried for it and given up: refused something it wants a decoder does
not say so, and a HEIC came out black for want of `sysctl hw.*`, blank for
want of the graphics processor, or took seconds and now and then all of its
twenty. So its rules name what is refused: every file but the system's own,
writing, the network, programs, other processes, memory shared by a name,
the user's settings, the microphone and camera, sending Apple events,
opening apps, and every one of the system's services but two that are part
of the frameworks that ask for them: the video decoder, and what compiles
programs for the graphics processor. (Without that one, HEICs of ten bits
came out a little off, and TIFFs of real numbers ended the process.) A TIFF
that is made over has the same rules: one of real numbers (what an app may
leave of a picture brighter than white) is turned into whole ones by the
graphics processor, and without it the system does that and forgets the
colour space the file is in. The graphics processor's driver, and others,
can be reached by whoever takes over one of those decoders, and by no
other's.

No child, whatever it decodes, can look at another process. macOS tells any
process of the user's what any other was started with and what is in its
environment (`sysctl kern.procargs2`), where there may be a key, and lets a
sandbox that refuses all else do so too, unless that is named. A test has a
child of either sort try each thing
(`a_child_that_is_shut_in_can_do_nothing_but_decode`), and one has it try by
the way every picture goes
(`whoever_asks_for_a_picture_has_it_from_a_child_that_is_shut_in`).

What another macOS needs is not known here, so the first child for each work
and kind proves it (`child::able`): shut in, it does what is wanted to small
pictures of the app's own of that kind (`Kind::proof`: one for each way
there is known to be of decoding it), and tells which of them came out as
they are known to be. If all did, it is sent the picture. If not (`settle`),
nothing is let go of on the word of one child: one that is not shut in tells
what this Mac makes of those pictures at all (two, if the first cannot do
all), and it is tried once more, and then twice by wider rules
(`Rules::Wide`), which leave a decoder the system's services but for those
that keep the clipboard, the screen, the keychain and the user's
permissions, or that fetch things for others. Only if a child that is not
shut in makes something of them that none that is does is that work on that
kind, and no other, done by one that is not, for ten minutes (`KNOWN`), and
then it is tried again; the log says so. Where a Mac does not decode a kind
either way, or some of it, that is all there is to say, and it stays shut
in. A child that cannot be shut in, of a kind that is known to be decoded
so, is no reason to let it out either. No file has a part in any of that.

`hexcode decode-picture check all` goes the same way with the app's own pictures,
and says for each kind whether it is shown and made over on a Mac, and whether
shut in, and by which rules. It fails if a kind other than HEIC is not done at
all, which every Mac can do, and if nothing is done shut in, by which it is
the build that is wrong. HEICs have a minute in all: a Mac without a way to
decode them may wait for ever. Without `all` they are left out.

**In a test** the child is the tests' own program, told to run one test
that is the child and never returns (`apart/tests.rs`: `told`,
`the_child`), so what is tested is the build that is tested, wherever
cargo puts it. A picture that has the words `HEXCODE-TEST:trap` after its
last byte makes that child do as it says: trap, hang, answer with too
much, and so on (`misbehave`, which is in no other build); and `plant` has
something amiss with the children a test starts next, before they are given a
picture: other rules, a proof that fails, or one that hangs. Where a test is
not about how long something takes, nothing in it is held to a clock that a
slow machine could lose to: a child has ten times its time there, and that
one was ended and did not run its course is told by what became of it
(`was_given_up`), not by how soon. By which rules each kind is decoded is
asserted on macOS 27 and later, where they were tried, and only said on an
older one; that some kind is decoded shut in, and that no child that is
reads, writes, reaches or starts anything, is asserted on any.

## Playing a film in a process apart

A film (the guide says video) is found, named, opened and fetched by what
does that for a picture. What differs is that it is never read whole: whoever
plays it has a `film::Source` (`src/pictures/film/source.rs`), which is an
open file on this Mac or what has come so far of one from another, and gives
parts of that to a process that decodes. All of what is here is in
`src/pictures/film.rs` and `src/pictures/film/`; the viewer's part is
`src/workspace/viewer/films.rs`.

**The process.** `hexcode decode-film movie|gif close|wide prove|at-once` is
this program started once more, one for each film, as `decode-picture` is for
a picture, and by the same functions: found again the same way, shut in by
the same two sets of rules, ended with whoever started it, no core, no file,
no other process (`film/start.rs`, `film/child.rs`). The rules are not
widened for films. `SERVICES`, what a HEIC has, does for them: the system's
video decoder is the same service. A GIF has `SUMS`. Two things follow from
being shut in:

- The system's own readers of films (AVFoundation) want files, or services
  that are refused. So the index of a film is read here
  (`film/index.rs`: nothing but sums on bytes), and the system
  is asked only to decode one picture after another
  (`VTDecompressionSession`, in `decode/moving.rs`). A film whose index is
  not in one place, as for streaming, is not played.
- Which decoders of sound there are the system finds out from a service that
  is refused too. It asks that once. So before it is shut in the child
  decodes a little sound of the app's own film, and has the answer by then. It
  has a decoder for pictures made as well, and gives it none.

The first child for each kind proves itself by that same film once it is shut
in (`Hello::able`): its pictures are looked at and its sound is not silence.
Where the closer rules do not do, the wider are tried; and where neither
does, no film is played. There is no third way as there is for pictures, by a
process that is not shut in: a film has another player to be opened in.

A click on a film's path waits a moment to be seen not to be the first of
two. Meanwhile a process is started (`start::ahead`), and is told what film it
has once there is one; with no film within five seconds it ends.

**A film is whole, or it is not played.** Its index is read and checked by
`film/open.rs` before a decoder is asked for: every sample has to lie in the
file. Each picture is looked at before the decoder has it (`open::Parts`: it is
made of whole parts, from its beginning to its end), and one that cannot be
decoded where the film was begun, because it follows from what is before that,
is left out (`Track::lost_after`): so are those at the beginning of a film that
was cut out of a longer one, which is played from the first picture it has all
of. At the first picture the decoder refuses, or hands nothing over for
(`moving::what_came`), its session is ended and it is given no other. It is
waited for by `film/watch.rs`, for two seconds over a picture and five to be
there at all: then the film is said to be given up, the call is given three
seconds more to come back, the session is ended from another thread, and the
process ends, with a number that says how it went (`child::GAVE_UP`). The app
ends a child by shutting the socket, and by force only ten seconds after that
(`start::GRACE`). A film that was given up is known for as long as the app
runs, by its machine and its place there (`film/fell.rs`): the viewer does not
begin it again unless it is clicked, whatever becomes of its file. A film on
this Mac whose file has changed since it was opened is read no further
(`source::Read::Changed`), and is asked after as any file is that changed.

**What passes** (`film/wire.rs`). The child is told how long the file is and
asks for what it wants (`Want`), 256 KB at a time while it plays. It answers
with what the film is (`About`), its pictures (`Frame`, blue, green, red and a
byte more, already as large as they are drawn and never over four million
pixels) and its sound (`Heard`, whole numbers of two bytes, left and right).
Each message has a head of 33 bytes. `wire::Held` is what the app holds the
child to: no picture that there was not said to be room for, none larger than
the room or the film, none before the one before it or further off than the
film is long, no sound of a time that was not asked for, no part of the file
that there is none of. Anything else is a decoder that was taken over, and the
film is given up.

The pictures cross by the socket, as a picture's pixels do and for the same
reason (see above): 8 MB, one of 1080p, take about half a millisecond each
way, 250 MB a second at thirty of them. Shared memory would save one copy of
two, and be memory that a process nobody trusts can change while the app
reads it.

**The app's side** is a `Player` (`film/player.rs`), with two threads. One
hears the child. The other tells it what to do, gives it the parts of the
file it asked for as soon as they are there, and ends it when something is
owed and does not come for twenty seconds, or when it has 2 GB. What is owed
is known: pictures there is room for, of which there are never more than
five ahead. (On its way to a place far from any that can be begun with, the
child says every second how many pictures it has decoded, `AtIt`: it is not
late while that goes on.) So nothing is timed while a film is paused, nor while the child
waits for a part of the file that is still on its way. A child that dies,
hangs, floods or lies is `Refusal::Undecoded`, and no more than that.

The clock is the player's own (`sound::Clock`): a frame of the window has the
picture shown that is due (`Player::tend`) and is told when the next is. A
picture whose time went by unseen is left out. When there is none to show the
clock stands where the last one ends and goes on when the next comes, so a
film that catches up with what has been fetched, or a Mac that has too much
to do, never makes it run on or hurry. (One that has caught up with what was
fetched goes on once there are some three seconds more, `RESERVE`, and not
picture by picture.) Moving in a film is a new *turn*:
everything the child sends carries the number of the one it is of, and what
is of another is let go. While one is on its way only the last place asked
for is remembered, so a line that is dragged along shows something as it
goes.

**Sound** is decoded where the pictures are and played by the app
(`film/sound.rs`), by the system's audio queue. The process apart has no way
to be heard, and needs none: what comes of it is numbers, of which any is a
place a loudspeaker can be. The queue asks for what is to be heard in 80 ms
and is given what belongs to the picture there will be then; where the two
are off by more than 60 ms, the sound is what gives. It plays nothing unless
the app was given a way to (`Workspace::let_films_be_heard`, which only the
app with a window calls), so neither `--headless` nor a test can be heard,
whatever is asked of it. The tests play the queue into memory
(`AudioQueueOfflineRender`).

**From another Mac.** An `F` for a film is one like any other, for up to 200 MB
(`film::MAX_BYTES`: it is all in memory, one at a time, as much as the app ever
has of pictures), and may take an hour. How much of it may be on its way goes
by what the connection is seen to carry (`remote/window.rs`): what that takes
in the time of a word there and back and 50 ms more, 6 KB at the least, and at
the most the 128 KB a picture has. A key typed meanwhile waits about those 50
ms at the most, and the line stays full. How long a word takes may change, and
is looked at anew every six seconds, or once the window has become half of what
it was. The agent sends no more of a file that is written over while it is sent
(`film::Same`), though the new one be as long. What is new is that a film is
handed over as it begins (`fetch::News::Begins`) and filled as it comes. An
index at the front is read at once, and one at the end when the last of it is
here, which is the child's own doing: it asks for the part, and is given it
when there is one. For the preview the agent reads the index, and what that
says the film is, is all that crosses (`film/still.rs`). That takes no more
than some 300 ms in all, here or there: it is asked between any two tracks, and
of all of them together no more samples are looked at than two may have
(`index::MOST_IN_ALL`). A still picture can be made there too, by a child, of
the first picture that is not black: that is behind one switch
(`still::PICTURED`), which is off, so that no decoder is asked for anything
unless somebody has a film played. An agent that does not say `films` is not
asked for either (`Line::Still`), and the viewer says that it is older.

**What it costs**, for one of 1080p at 30 to the second, in a release build:
the process apart takes some 4% of one processor and 30 MB, and the app 8%
and 60 MB more than it did; the system's decoder does its part in a service
of its own, which takes 3%. Its first picture is there a tenth of a second
after it is begun, and for the first film of a run, whose process proves
itself, after some 0.4 seconds, less what `start::ahead` had of that. Paused or unseen, neither takes anything. How many pictures were
shown, how many missed and how often the clock had to stand is in `dump`'s
`viewer film:` line. A picture is due every 33 ms, and a Mac that is building
something has ten times as much to do as it has processors: the child and the
two threads say that they are urgent (`start::in_haste`), without which one of
4K at 60 to the second fell behind there and with which it does not.

**In a test** the child is the tests' own program, as for pictures
(`film/tests.rs`), and what goes wrong in it is said in a box of its own at
the beginning of a film (`that_makes_it`). No clock on the wall is asserted
by: a `Watch` has its own, and the pictures of the samples say which of them
each is. In the place of the system's decoder there is one that says of each
picture which it is (`StandIn`). `cargo test` hands no film and no HEIC to the
system on anybody's own Mac: the few tests that need the decoder itself, and
those of HEICs, are for the build machines, where `GITHUB_ACTIONS` is `true`,
and say anywhere else that they are skipped (`pictures::on_a_build_machine`).
There too the system's decoder is handed whole films and no others
(`may_be_handed`). It is
also asked where a file is opened to be decoded and where a decoder is begun,
and a test holds that there are no other places.

## How a folder typed on another machine is completed

Choosing a machine in the new-session panel has its agent list what it has to
offer (`list-dirs`): the directories last used there, and up to 200 in each of
the folders in the settings, none that begin with a dot. A path typed into one
of those is completed from that. Any other folder is asked about by itself, as
soon as its slash is typed (`list-dirs … inside`, `dirs::Inside`), and so is
one of those when 200 were listed, or a dot is typed. The answer has all the
directories there are among the folder's first 20,000 entries, and whether
that was all of them; or that there is no such folder, that it is a file, that
macOS keeps it from what comes over ssh (`EPERM`) or its owner does (`EACCES`),
or why else it could not be read.

What is asked when is the panel's to say (`Launcher::pending_folder`, looked at
after every input and every answer), and `workspace/panels.rs` does it, on a
thread for each question; no key waits for one. Only the folder in the field is
waited for. A question about any other is given up at once, and so is the one
that is out when the panel closes: its `ssh` is ended. As that takes a few
hundredths of a second, those on their way out are counted, and no more than
three are out at a time. Names are kept while the panel is open. What came to
nothing, a missing folder as well as a machine that did not answer, stays as
long as its folder is in the field, and is asked again when that is gone back
to or Tab is pressed. The line under the field says how it stands
(`Launcher::folder_news`), that the machine is being asked only after a third
of a second. The app waits 45 seconds for an answer; the agent ends by itself
a little after that, should the disk it looks at never answer.

When more names come while one of those shown is marked, the mark goes with the
name, and the row with the mark. A start reads the folder again, and goes to
what was marked before that or nowhere: a name that has gone is said to have.

A directory's name may end in a space. `dirs::expand_path` keeps it, so what a
person types is trimmed where it is typed. In the field a known path like that
is written with a slash after it, which tells it from one with a space typed
after it.

## How a project's changes are read

The panel with a project's files (Cmd+B) and the tag that counts them are
`src/changes.rs` and what is under it, and `src/workspace/changes.rs`. A
question about a project (`changes::wire::Ask`: its folder, and what is
wanted) is answered on the Mac the files are on (`changes::read`): in a
thread of the app's, or by the agent, which is the same program and runs the
same function. To another Mac a question goes as

```
hexcode-agent changes HEX
```

where HEX is a line of JSON (`{"v":1,"dir":"~/work/x","what":"status"}`) in
hexadecimal, and the answer is one line of JSON on standard output. It goes by
the way every errand to another Mac does (`errand` in `src/remote.rs`), over the
link where there is one. The folder is said from the root or from `~`: any
other is refused, for it would be looked for where the agent happens to be. Once
nobody wants the answer the ssh it was to come by is ended, and with it the
channel; the agent looks five times a second whether anybody is still there to
be told, and gives up when nobody is. No more is kept of what comes than the
longest answer there may be (64 MB).
`v` is the edition of all this (`wire::VERSION`): an agent asked in one it
does not know answers `{"v":1,"not":{"code":"unknown"}}`, and one from before
there was the command says how it is used, by which the app knows it
(`src/remote/changes.rs`).

| `what` | The answer |
| --- | --- |
| `brief` | Where the repository stands, and how many files and lines have changed, with what it cost to work that out. No names of files: this is what the tag asks for by itself. |
| `status` | The changed files, and where the repository stands. |
| `counts` | The lines of each. Asked for after the list is shown. |
| `diff` | One file's diff, as git writes it, with all of the file in it, so that what is folded is there to be opened. Of one in conflict that git has nothing more to say of (one side deleted it, or it has been settled as this side has it) the file as it is; of one that git-lfs keeps, its sizes. |
| `file` | A file as it is, and which of its lines are not as last committed. |
| `folders` | What is in some folders, one level each, and what of it is ignored. |
| `names` | Every file's name, once something is typed over "All files". |
| `picture` | A picture; from another Mac a smaller one made of it. |

Everything has a limit (in `wire.rs` and `read.rs`): 10,000 changed files,
100,000 names, 2 MB of a file or a diff, or 24 MB when it is asked for in
spite of its length, 38 seconds for an answer and 12 for the tag's. A
repository with so many new files that naming each takes too long is asked for
them again a folder at a time. What another Mac answers is read as another
machine's word: a path that leads out of the project, or into its `.git`, is
no path, on either side.

Files are read by way of the project's folder, held open: every folder on the
path is opened from the one before, and no link is followed on the way or at
the end (`changes::inside`). So nothing outside the project is read here,
whatever is in it, and nothing but a plain file is opened. (Git goes by its own
rules: it reads the two files that a repository's settings may name, wherever
those are, for what is ignored and for what goes through what,
`core.excludesFile` and `core.attributesFile`. Nothing of them is shown.)

A name may be on the disk with its accents apart, as many of a Mac's programs
write them, and git has it with them put together (`core.precomposeUnicode`).
So names are compared and drawn composed (`Name::composed`), and a file is
opened by the bytes the disk has: where a disk does not find it by the other
form, its folder is looked through for the name that is the same.

What takes time is done where the answer comes and not on the main thread:
taking the diff apart, finding what changed within its lines (with a limit on
the work that goes into it) and its colours. A frame lays out the rows in
sight. There is a queue of questions for each Mac for the panel (`Lane`), in
which the page asked for last goes first and one that has been stepped past
is stopped. With the panel closed nothing of it is drawn, and no question of
its is left running.

The figures of the tag have a queue of their own, one at a time over all
projects (`Figures`; one on another Mac, whose work it is, does not hold up one
here). Nobody asked for them, and a project may be large, so:

- they are asked for when a session gets the focus, when its turn ends and
  when the panel closes, and never while something is being typed, nor in the
  1.2 seconds after. What is under way when typing begins is given up;
- one that had no answer (its Mac was not reached, or it took too long) keeps
  the figures it had and is asked again by itself, each time twice as long
  after, up to an hour; and at once when a connection that was lost is back;
- once a project's have come it is left alone for twenty times as long as they
  took, by the clock or by the processor, whichever is more (`AT_REST`), and for
  five seconds at the least;
- git, and what is done here, stands behind everything else in the line for
  the processor (`nice` 10, and the `utility` class);
- one that took too much memory (below) is left alone for an hour.

So however large a project is and however short the turns are, the tag has
at most one part in twenty-one of the time. In a repository of 100,000 files a
count is one second of the processor's: an hour of Claude at work there costs
half a minute of it with a turn ending every two minutes, and never more than
three. (Where 50,000 files have changed a count is 3 seconds, and the
most is the same.)

## How git is run

Most of what the panel shows is git's to say, and a repository is not to be
trusted. Its settings (`.git/config`, and the files that includes, which may
have come with the project) can name programs for git to run, and `git status`
alone runs three kinds of them. The user's shell and Claude Code run git in
these folders as well, but because they were told to; a panel that is only
for looking, and a tag that is brought up to date by itself, must not be what
sets something off. So git is run in one place, `changes::git`, like this:

- **It is told nothing of the app's environment** but the user's home, name
  and path. No variable of git's own gets through.
- **What names a program is set, for each command, to what does nothing**
  (`SETTINGS`): `core.fsmonitor`, `core.hooksPath`, the pager, the editor, `ssh`,
  the programs that ask for a password or sign, `credential.helper`.
- **Nothing that is run writes the index or moves a branch**, and so no hook has
  an occasion: `core.hooksPath` turns off those that are files, but not those
  that the settings name themselves (`hook.<name>.command`, which git has had
  since 2.54).
- **Filters are emptied by name.** There is no switch for filters (`filter.
  <name>.clean`, `smudge`, `process`): git runs them on any file whose time is
  not the one it remembers, with every option there is to run nothing. So the
  settings are listed first with where each comes from (`git config --list
  --show-scope`), and every filter that is mentioned anywhere but among the
  user's own settings or the system's is set to nothing for the commands
  that follow, and `required` to false, or git gives up on the file.
- **The repository's settings are read once.** Each command would read them
  again, and one written in between could name a filter that was not there to
  be seen: with someone writing `.git/config` anew every 12 ms, one got in at
  every third question. So the commands that compare are given a copy in their
  place (`changes::settings`). `GIT_COMMON_DIR` points git at a folder made for
  the one answer, the user's alone, with links to what the repository keeps
  (`refs`, `info` and so on) and a `config` of ours: those of the settings
  just listed that have a say in the answer, by a list of what those are
  (`matters`), and none that names a program or a file with more settings.
  Whatever is written to the repository after that is not read as a setting.
  Where the files are is told as well (`GIT_DIR`, `GIT_WORK_TREE`), once git has
  found them for itself: it is then that it refuses a folder of somebody
  else's. The folder is removed with the answer (and one that was left, by the
  power going, say, by the next app or agent that answers something). It is in
  `TMPDIR`, or where that is no place for it in the user's own temporary folder
  by the system's word, or in `/tmp`.
- **What git writes on the way goes into that folder.** That is nothing, but
  where the index is a sparse one: git then works out the trees of what is not
  checked out, and puts those there are not yet among the repository's objects,
  whatever `GIT_OPTIONAL_LOCKS` says. So `objects` in the folder is an empty one
  of its own, and the repository's are given as others to look among
  (`GIT_ALTERNATE_OBJECT_DIRECTORIES`), with those it names itself, by whole
  paths.
- **That goes in the environment** (`GIT_CONFIG_COUNT` and what goes with it)
  and not as `-c name=value`, which ends the name at the first `=`: a filter
  called `a=b` could not be reached that way, and would be run. This is why
  git has to be 2.31 or later.
- **git-lfs's filter is emptied too, although it is the user's own.** It
  writes what it is given into the repository, and it takes the names of more
  programs from the repository's settings (`lfs.extension`). A file it has is
  compared by the length and the SHA-256 that the repository has in its place
  (`changes::read::lfs`), and shown as kept with git-lfs, by its sizes: its
  lines are not in the repository to be compared. One that was committed
  without it is changed, as git says too, once its time is not the one git
  remembers.
- **Diffs are asked of `git diff-files` and `git diff-index`**, with
  `--no-ext-diff` and `--no-textconv`. Not of `git diff`: that writes the index
  as it goes, and runs the hook for it, with `GIT_OPTIONAL_LOCKS=0` or without.
  And not `git log`, which has a program of the repository's choosing check a
  signature if `log.showSignature` says so: the last commit is read with `git
  cat-file`.
- **Nothing is fetched.** In a clone with parts left out git fetches them when
  they are wanted: `GIT_NO_LAZY_FETCH=1`, and no way of connecting is allowed
  (`GIT_ALLOW_PROTOCOL`) for a git too old to know that.
- **A repository is the folder about its `.git`.** `core.worktree` may say its
  files are in any other: that is refused, and so is one whose `.git` leads to
  a repository that says so. `safe.directory` is git's own refusal of a folder
  that belongs to someone else, and is passed on, never set.
- **Each command has an end**: a limit on its time and on what it prints,
  nothing to read and nobody to ask.
- **And a limit on its memory**, with all that it starts: 1 GB, by what
  `proc_pid_rusage` says of each process in its group every 20 ms (macOS holds
  no process to one by itself). Git reads what says which files go through what
  to its end, and `/dev/zero` has none; a commit of 3 MB can unpack to 3 GB. Once
  it was ended for that, no other command is run for the same answer.
- **Nothing of it outlives the app or the agent.** The commands of an answer
  are run in one process group, led by a few lines of shell (`changes::group`)
  that wait for the end of a pipe which only the app, or the agent, holds: when
  that goes, however it does, the shell ends the group and removes the copy of
  the settings. When a command ends and has left something running, or is given
  up, the group is ended there and then, and the next has another.

`src/changes/hostile.rs` has a repository for each of these, made to run a
program that leaves a mark. Each is looked at by plain git first, to see that
the mark is left, and some by the panel's own questions with the measures above
undone, to see that it is they that hold. Then every question there is is asked
of it, and no mark may be left, nor any file in it (its index too) be written.
A new command, or a new option of one, belongs in `ask_everything`.

What is not done: git itself is trusted, and so are the user's own settings. A
filter of the user's own runs as it does in a terminal, in the project's
folder. A program that git was made to start before this looked would not
be ended by it.

If a filter of the user's own asks git for a setting of the repository's (`git
config my.key`), it has no answer: the copy has only those that git itself goes
by here. Its file may then be said to have changed where a terminal's git says
that it has not. And how long a file is before git takes it for no text is set
here (`core.bigFileThreshold`, 64 MB), so that no more than that is held in
memory at once, whatever the repository or the user has set.

Two times are set to now by looking, in repositories of two kinds, as they are
by any `git status` there. With a split index (`core.splitIndex`) it is that of
`.git/sharedindex.*`, whenever git reads it. With a sparse index it is that of
the objects (or the packs) that have the trees git works out. Git goes by both
to clear away what is no longer used, and has no setting for either. Nothing
else of a repository is changed.

The git that is run is looked for where package managers and Apple's tools put
it (`git::places`), and never is `/usr/bin/git`: that is a stand-in which, where
there are no developer tools, opens a window that offers to install them. The
tools that are chosen are found as `xcode-select -p` finds them, by the link at
`/var/db/xcode_select_link`, and so with no program run. A script in git's place
is passed over: a version manager's goes by a file in the project.

(Git's own part could be done without git, by reading the index and the
objects here. The libraries for that are large, gitoxide's some hundred crates,
and would have to be right about everything above: which attributes make which
file go through what. Git, held like this, is the smaller thing to trust.)

What it costs, on an M-series Mac that was busy with other builds: in a
project of 300 files, the tag's figures take some 80 ms, of which 40 are the
processor's (five or six short runs of git, and the shell that leads them), the
list 60 and a diff 70. In a
repository of 100,000 files with 2,000 changed, the figures take 1.0 to 1.4
seconds, the list half a second (a plain `git status` there takes a third), the
counts after it 1.3 to 1.6, and every name half. (`cargo test -- --ignored
--nocapture ordinary`, and `large`, which first makes one that size.)

## Reading the clipboard in a process apart

Cmd+V with text on the clipboard and nothing else runs `pbpaste`, as it
always did. Anything else that has to be read (files; a picture for a
session on another Mac) is read by this program started once more, as
`hexcode read-clipboard TAKER COUNT` (`src/clipboard/apart.rs`), which works
out what the paste comes to (`clipboard::paste`), says it over a socket and
ends. The app itself asks only for the kinds of what is there and for how
often it was written to (`changeCount`), which reads nothing.

The reason is that reading may wait. What was copied on an iPhone or
another Mac is fetched when it is asked for, and an app may make its
picture only then; `dataForType:` returns when that is done, and cannot be
told to give up. On the window's thread the window would stand still. On
another thread it would hold the pasteboard for as long: Apple's guide to
threads lists `NSPasteboard` neither among what is safe nor among what is
for the main thread, and says of the rest of AppKit that a class may be used
from any thread but by one at a time, which cannot be had while one waits
and the window asks for the kinds at the next Cmd+V. A process can be ended,
and is: after thirty seconds, or once its session is closed; and it ends by
itself if the app goes.

It is told how often the clipboard had been written to when Cmd+V was
pressed. If that is another number when it begins, or when it has read,
something else was copied meanwhile, and nothing is pasted. The number goes
up before what was copied is there, and the things on a pasteboard arrive one
after another, with nothing to say which is the last: of a thousand files,
half were seen to be there. So the files are read until there are as many a
moment later (`all_there` in `src/pictures/pasteboard.rs`; the moment is
longer where there are many, which can stand still for a seventh of a second
on a busy Mac), and if that never comes it is said.

The window waits for it no longer than 0.3 seconds, and only where files are
pasted into a session on this Mac, so that a path is typed ahead of the next
key; what takes longer goes in when it comes. Everything after that (a
picture made ready, files copied) is on threads too, and each session has
what it is sent in the order it was pasted or dropped in (`Coming` in
`src/workspace/drops.rs`, whose comment says what may hold it up).

`read-clipboard` answers only a process that is the same program, by the hash
the system knows a signed program by (`same_program`), over a socket; and
the agent, which is this program on another Mac, does not know the word. So
the command is of no use to another program that would read the clipboard in
HexCode's name. It does not keep out one that means to: that could start the
app itself with a socket of its own, or read the clipboard in its own name.

The tests read pasteboards of their own by the same way, by name; the
process that reads is then the tests' program (`the_reader`).

## What a program asked of its terminal, for an app that comes late

Claude Code asks for a few things once, as it starts: that pastes be marked,
how keys are to be sent, that it be told of the window's focus, and (in its
full-screen form) of the mouse. The agent keeps the last 8 MB of what a
session prints; an app that joins after more than that is sent those, and
what was asked before them would be lost. Its terminal would not mark a
paste, and each line break in one would be a Return.

So the agent looks through what it lets go of (`src/modes.rs`), and where
there is a gap says in its welcome what the terminal is to be told first
(`modes`). A session goes on under the agent it was started by, which may be
from before this and says nothing: a session of Claude Code's is then given
what Claude Code asks of every terminal (`CLAUDE_ASKS`), and a shell nothing.
What is lost with an agent like that is what cannot be known: that Claude
Code has the whole screen, and the mouse with it.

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

## The app's own dictation

What is said is typed into a session: a button or a key starts it, the
words show at the session's cursor as they are heard, and stopping types
them. The guide says how it behaves ([Dictation](guide.md#dictation));
this is how it is made.

**The engine** is the speech framework that came with macOS 26
(`SpeechAnalyzer` with a `SpeechTranscriber`), which runs its model on
the Mac. It is Swift's alone, so the listening is done by a Swift program
of its own, `hexcode-dictate` (`src/dictation/helper.swift`, one file),
which the app starts for each dictation and ends with
it. A program apart, rather than Swift linked into the app, because: a
line of text at a time is the plainest seam between the two languages;
what it does (opening the microphone, loading a speech model) happens
outside the app's process, where it can neither hold up a frame nor take
the sessions down with it, and stopping it for good is ending it; the
app's program is also the agent that runs on other machines, which then
needs nothing of Swift's; and it can be run by itself on a sound file,
which is how all of it is tested without a microphone.

The helper says what it does on standard output, tab-separated, a line
each (`state listening en-GB`, `level 0.42`, `interim …`, `final …`,
`done`, `error KIND text`; the list is at the top of the file; with
`--readings` an English `final` has the framework's other readings of the
same sound after the first), and takes
`stop` on standard input. Anything else there, or the pipe closing, ends
it at once. It also watches the process that started it (`NOTE_EXIT`) and
leaves when that goes: another program the app started at the same moment
may have been given the pipe's other end by accident, and would keep the
helper, and the microphone, for as long as it ran. So it cannot outlive
the app. `interim` lines are words that
may still change and replace one another; `final` lines are settled and
add up. With the options it asks for (`volatileResults` and
`fastResults`), interim words come about once a second, in a burst, and
a stretch is settled at a pause or when listening stops; without
`fastResults` they came every four seconds or so and read no better on
the sentences tried. Asked to stop, it settles what is left within a
tenth of a second. It is built for the oldest macOS the app runs on
(`MIN_MACOS` in `packaging/app.env`), with everything of the new
framework behind a check for macOS 26 and so weakly linked: on an older
Mac it says `error old` and leaves. `check` and `locales` say what can be
known without asking the user anything (whether the microphone is
allowed, which language would be listened for, whether its model is on
the Mac).

Of a microphone with several channels (an audio interface has one for each
of its inputs) the helper listens to the loudest, and stays with it until
another is clearly louder (`Loudest`). They are not mixed: that would make
a voice on one of eight much quieter, and could cancel one that is on two.

The microphone may change under it, and the system then stops the audio
engine: headphones put on or taken off, and with Bluetooth ones often the
mere starting to listen. The helper (`Ear`, over a `Sound`) then makes a
new engine, with a new tap in the microphone's new form, and goes on
feeding the same transcription. It does so at most five times in ten
seconds, trying again after 0.4 s where the microphone will not start.
After that it settles and says what it heard, and says `error device` in
place of `done`. A sound file can stand in for all of it but
`AVAudioEngine` itself: `--changes 1.5:2` breaks the file's sound off after
each second and a half, twice, and goes on in another form, and `--lost`
has it not start again.

What was found out about the framework, on macOS 27.2: recognition needs
no leave for speech recognition (it worked with that never asked for),
only the microphone's; it knows some forty-five languages (`locales`
lists them; English, French, German, Spanish, Italian, Portuguese,
Japanese, Korean, the Chinese ones and many of India's), and macOS keeps
the models a program has asked for, by the program's code-signing
identifier and five languages at the most, which is why the helper's
identifier in the bundle must stay what it is, and why the helper lets go
of the others when a sixth is wanted. A model that is not on the Mac is
downloaded through the framework (German took fifteen seconds and some
225 MB), with its progress said as `state downloading 0.42`.

**`build.rs`** compiles the helper with `xcrun swiftc` (`-O`, Swift 5
language mode, for the target's architecture) and puts it beside the
app's program, `target/<profile>/hexcode-dictate`, which is the one place
the app looks for it (`dictation::engine::helper`: beside its own
program, wherever that really is, and never by `PATH`). It never fails
the build: without a Swift compiler, or with an SDK older than macOS 26,
it warns and leaves no helper, and the app says dictation was not built
in. `HEXCODE_SWIFT_DEVELOPER_DIR` has it use another Xcode for that one
compilation. (A build that cannot make the helper keeps one made since
the source last changed, so a build in a shell without that variable
does not take away what a build with it made.)

**In the app**, `src/dictation.rs` is everything that needs no window and
no helper: the key (`Chord`: how the settings name it, which keys it may
be) and what holding it means (`key_up`, and `let_go` for one let go
before it listened), the helper's lines (`Line`),
what has been heard (`Heard`, whose `typed` is what goes to the session,
through `compose::typed` like any text that arrives whole), the meter
(`Meter`, which changes by a cell and at most fifteen times a second),
the panel as cells (`panel`), where it goes by the cursor (`place`), and
what becomes of a dictation when things change around it (`tend`). Two
things in that go by whether the session has had the keyboard since they
came, not by how long the dictation has been in its phase: the answer to
macOS's question, after which it has a second and a half to come back
(`SETTLE`), whatever the helper says meanwhile; and a fault, which is kept
until it has been seen, and then for eight seconds at the most.
`Heard` puts a space between two stretches and after the last, but not in
a language written without spaces (`unspaced`).
`src/dictation/engine.rs` runs the helper: a thread reads its lines into
a channel and wakes the app for each as it is woken for what a session
prints (`UserEvent::Wake`), and the app takes them in `Workspace::pump`.
Nothing of it is on the main thread but taking what has arrived, and
ending the helper, which is killed and reaped at once.
`src/workspace/dictating.rs` is what the windows do with it: the
dictation that is on and the session it belongs to, the key and Esc,
Return and Tab while one is on, typing what was heard (`dictated`, straight into
that session through its `Leave`, never into a panel), the words kept for
a session that took no typing just then (`Held`), what else is put into
the session whole while the last words are settled (every way of doing so
goes through `put_in`, which has it wait), the panel's
picture (drawn with the fonts of the window it is in, at the place
`ime_spot_in` gives for the session's cursor, or in the terminal's corner
where that is out of sight), the tags, and what `dump`
says. The main window's tag is one more of its `tags` (`DICTATE_TAG`,
under the window beside the one for the prompts); a session's own window
has one after its other two. No timer runs for it: a window is drawn
again when what it shows of the dictation changes, and the two things
only time brings about (a helper that does not answer `stop`, a fault
that has been said long enough) ride on the frame's deadline, with one
wake-up of the engine's own for the first, so that it is not missed in a
window nobody draws.

Leave to use the microphone is asked by the helper the first time it
listens (`AVCaptureDevice.requestAccess`), never before. macOS asks in
the name of the app that started the helper, with the words of
`NSMicrophoneUsageDescription` in `packaging/Info.plist.in`, and
remembers the answer for the app; under the hardened runtime both the app
and the helper carry the `com.apple.security.device.audio-input`
entitlement. (`NSSpeechRecognitionUsageDescription` is there too, should
a later macOS ask for that after all.)

Whether a dictation is shown in a window is one question with one answer
(`panel_session`: its session has the keyboard there and the window is in
sight). The panel is drawn by it, dictation's keys are taken by it, a
fault's time runs by it, and one that listens stops when it says no: so
nothing listens, and no key does anything, without a panel that says so.

An update does not go in by itself while a dictation is on, however far it
has got, or words are kept (`dictation_pending`, asked by
`Workspace::update_due`). Quitting is not held up (from the menu or the
Dock it could not be: the app is told as it ends): `Workspace::shutdown`
types what has been heard, and gives a session on another machine a moment
to be sent it.

**Paths, names and commands** are written the way they are typed by
`src/dictation/words.rs`, after the recogniser and in plain code: the
framework writes "off slash session.ts" for `auth/session.ts`, and cannot
be told of a name beforehand. One rule goes before all others there: what
was said is typed as it was heard. Nothing is changed for being *like*
something, and nothing where there is doubt; another file, option or number
than the one that was said is the worst there is. (The first version went
by likeness, with a score and thresholds. It got four in five technical
words right and turned "from 150 to 180" into "15.0 to 18.0",
`src/users.ts` into the `src/user.ts` there was, and "Send Jason the docs"
into "Send JSON the docs". The second still had a known file stand in for
one a letter away, and read "version 142" as 14.2.) What is changed has one
of these reasons:

- A sign was said where one is typed. Every spoken form is in the table
  `FORMS` in `words/tests.rs`, with what it needs beside it, an example, and
  sentences of plain English it must leave as they are; all are run. An
  option is written only where it is known (`FLAGS`, or it is on the
  screen; `OPTIONS` for one dash, where only one of the small letter and the
  capital can be meant, for the recogniser writes every letter as a
  capital), and all of it or none.
- A known name was heard to the letter (`known`, `meant`): its letters and
  the signs in it are looked up as they are, with no measure of likeness. A
  name with a sign in it needs the sign to have been said, and where it is
  two plain words with a slash between them, a word before it that says it
  is a path (`path_here`). A folder the app has is written wherever it is
  heard if a word in it was made up; one of everyday words, brands or
  letters needs "folder", "project" or the like beside it (`placed`), and so
  does a branch, whatever it is called, or "merge" before it (`merged`): it
  is mostly named after the very thing that is being talked about. A
  machine ("K one") needs "on" or "to" before it and nothing counted after
  it (`numbered`), and a name in a program (`useSession`) "function" or the
  like.
- What was heard is no English and sounds like a word somebody made up in
  the name of a project or folder (`like`, `words/sounds.rs`), the rest of
  the name being there to the letter: "Kav Engine" for `kov-engine`. It has
  to be the end of what is said of it ("Kav API access" is a colleague's),
  and no more than one vowel off in a word of three sounds (`NEAR`). An
  English word is taken for one only with a capital the recogniser gave it
  and "folder" or another of the same family beside it. And "offslash" is
  `auth/` where all the rest is one known file (`misheard_step`).

Of two names that would do as well neither is written (`one_of`), but for
one that was heard as it is written; the user's own list goes before what
they have, and that before what is built in (`FILES`). What is written as an
address already is left alone (`Kind::Address`). `Lexicon::write` tells
with the text where it is not as it was heard (`Written`): the panel has a
line of dots under those words, and Tab has them back (`Heard::hear`).

Another reading than the recogniser's first (`alternativeTranscriptions`)
is taken only where all it has otherwise is where the first has something
that is no English, and it has a known name there: "until to | until just
| in Tilda" before "slash KW".

What English is, `words/english.rs` knows: the list of words that is on
every Mac (`/usr/share/dict/web2`, Webster's Second International, whose
copyright has lapsed) and the proper names beside it, read where they are
as a dictation begins (some four megabytes in memory from then on), and
`words/common.txt`, this project's own list of everyday and newer words,
of brands, and of what people are called for short; with the endings taken
off. The system's list is of 1934, so whatever is younger and not in
`common.txt` counts as made up: a brand that is missing there, in the name
of a project, is written as that project where it is heard to the letter.
Without the system's list every word counts as English, and only signs and
exact names with signs are written; with another list some names more or
fewer are. No test goes by the list of the Mac it runs on: they are run with
the everyday words only, and the plain and provoking sentences with no list
and with the Mac's own as well. Only English is touched at all, and only
with `dictation_tidy` on.

`src/dictation/names.rs` gathers the names on a thread of its own as a
dictation begins, from what `Workspace::dictation_place` hands it: the
user's list (at any number), up to 200 names the app has (the session's
project first, the other sessions' projects, machines, favorites, folders
used lately, what is in the repository folders), the branches (and the
worktrees sessions are in, which are called like them), up to
150 from the last 200 rows of the session's screen, the lowest first
(only what looks like a name: a sign, a capital or a number in it), and
up to 250 files and folders of the session's folder, those changed last
first. The user's own and those built in are there at once; the others
follow. Files, folders, branches and screens hold what anyone may have
written, and a name is typed for the user: so each goes through one check
(`Known::sound`: letters and digits with `.`, `_`, `-`, `/` and `~`, a
hundred characters at the most, nothing that could not have been said),
and those of the screen and the folder count to the letter only (but for
"offslash", above). A folder
macOS would ask the user about is not read, nor its branches, nor by a link
(`looked_at` follows each step of the way itself). Of a session on another
machine there is its screen and title only. The names are in memory for one
dictation; none is written, logged or handed to the framework. `Heard`
keeps the readings and writes the sentence that is not over yet again as it
grows (one that is over is written once), a third of a millisecond or so of
work for each line, so the panel shows what will be typed. Names are found by their
letters and by their words, never gone through one by one, so that a list of
four thousand costs no more than one of forty.

What was measured, on macOS 27.2.1, before that was chosen: 105
sentences as one dictates them to Claude Code, 67 with paths, names,
versions, commands and the like (104 of them) and 38 with none, each
spoken by `say` in three voices and speeds, the third with a room's noise
18 dB under it. "Right" is the technical word as it is typed, in any
capitals; "plain" is how many of the sentences with none came out word for
word.

| | right | clear | noisy | plain | delay |
| --- | --- | --- | --- | --- | --- |
| `SpeechTranscriber`, as in 0.14.1 | 30% | 35% | 20% | 83% | |
| the same with 20, 100 or 500 `contextualStrings` | 30% | 35% | 20% | 83% | |
| `DictationTranscriber` (its `shortForm` hint: 26%) | 27% | 29% | 23% | 75% | |
| with 20 `contextualStrings` | 32% | 34% | 29% | 75% | 0.16 s to start |
| with 100 | 41% | 42% | 38% | 75% | 0.35 s to start |
| with 500 | 40% | 41% | 38% | 75% | 1.9 s to start |
| with 100, and `words.rs` after it | 46% | 49% | 41% | 75% | 0.35 s to start |
| `SpeechTranscriber`, corrected by Apple's on-device model | 50% | 56% | 38% | 67% | 0.46 s to finish |
| **`SpeechTranscriber` and `words.rs`** | **51%** | **61%** | **32%** | **83%** | under 1 ms |
| that, of the first reading only | 49% | 58% | 32% | 83% | |
| that, with none of the names known | 46% | 55% | 29% | 83% | |
| `words.rs` as it was first, by likeness | 80% | 90% | 60% | 83% | 1 ms |
| Whisper large-v3-turbo (4 bit) | 54% | 55% | 52% | 97% | 0.4 s a sentence |
| the same with 100 words in its prompt | 57% | 57% | 57% | 97% | 0.5 s |
| the same without them, and `words.rs` after it | 76% | 78% | 72% | 97% | |
| Parakeet TDT 0.6b v2, and `words.rs` after it | 75% | 76% | 73% | 98% | 0.9 s, on the processor |

What came of it. `SpeechTranscriber` takes `contextualStrings` without
complaint and gives the same words to the letter with any number of them.
`DictationTranscriber` honours them, and hears everything else worse.
Neither asks for leave to recognise speech. A custom language model
(`SFCustomLanguageModelData`, for `DictationTranscriber`) could not be
measured: the data is written in milliseconds, but the system's service
would not build a model of it for a program outside an app ("Caller lacks
write access to outDirectory"), and the model would have to be kept on
disk. Apple's language model (`FoundationModels`) makes good guesses at
paths and rewrites what was said: "the two pictures" became "the k1 and k2
pictures", and "write me a short summary" was put in other words. The two open
models are no better at the technical words by themselves, and hear the
rest and a noisy room better; either would be a download of half a
gigabyte or so and an engine to keep, and gives its words at the end of a
sentence rather than as they are said.

(Behind the other recognisers and Apple's model `words.rs` was as it was
then, and not measured there again.)

Two more lots of sentences, 45 and 30, have 50% and 52% right where 34%
and 31% were. A voice made by a machine is clearer than a person's: these
numbers compare one way with another, and a person will see lower ones.

Harm was measured by itself, with several lists of names each time (none, a
repository's files, numbers on the screen, a web shop's project, folders
named after everyday words):

| plain English | by likeness, as it was first | the version after that |
| --- | --- | --- |
| 775 sentences typed to provoke it | 73 to 132 changed | none; one with "folder called" before a folder's name |
| 534 clips, spoken by `say`, a part in noise | 29 to 99 | the same one, and "one.5 million" mended to "1.5 million" |
| 20,019 sentences of documentation | 158 to 385 | 2: "Github" and "Postgresql" in their own capitals |
| 337 new sentences about an office, a hospital, a school, a journey and a shop, written after the rules were done | 1 to 9 | none; "rota" as the user had listed it |
| the same spoken, 674 clips | 11 to 30 | 7, all of them numbers the recogniser had left half in words ("2.one%"), mended |

All of those lists had names that nobody was talking about. A reviewer then
took names that somebody was: projects, branches, machines and versions
called after the very things that are said, brands, initials, colleagues.
That version wrote them everywhere, and it was all made stricter:

| typed, each with several lists of names | the version before | now |
| --- | --- | --- |
| 506 plain sentences, ten lists | 43 changed | none |
| 459 sentences to provoke it, with the names for it | 345 | 115: the paths, files, options and versions among them |
| 153 technical ones with a developer's names: right to the letter | 85, and 23 written wrong or by half | 108, and 5 by half |
| 20,019 sentences of documentation, four lists | 9 changed | none |
| 200 new ones about people's own work, written after the rules were done | 29 | 2: "accept dot CSV" as a file, and a project "eval-runner" where it was spoken of |

But for the documentation and the last 200 the sentences are in the
repository: `words/plain.txt`
(some as the recogniser gave them with all its readings),
`words/provoking.txt` with the names of each part, and `words/technical.tsv`.
Tests have every plain and every provoking one go through with each of
seven lists of names, and with three lists of English words: none may
change.

The sentences (`src/dictation/measure.tsv`) and the runner are in the
repository. It makes the sounds with `say`, gives them to the real helper
as files and prints a table like this one's middle, in some minutes
(`HEXCODE_MEASURE=5` takes every fifth sentence):

```sh
cargo test --release --locked measure -- --ignored --nocapture
```

**Testing it** needs no microphone and no window. The helper is run on
sound files made with `say`:

```sh
say -o /tmp/spoken.aiff "Run the tests and tell me what fails."
sleep 30 | target/debug/hexcode-dictate listen --file /tmp/spoken.aiff --realtime --trace
```

(Something must hold its standard input open, or it leaves at once, as it
should. `--realtime` feeds the file no faster than it was spoken, and
`--trace` says on standard error when each line came and how far into the
sound it reaches.) `cargo test` covers the pure parts, drives the engine
with stand-in helpers (shell scripts that say given lines), and runs the
real helper on a file made with `say`, where this build has one, the Mac
is on macOS 26 or later and the English model is on it; nothing is
downloaded by a test. Offscreen, the `dictate:` steps stand in for the
helper (see [Testing](#testing)): the app never starts the helper with
the microphone there. The tests in `src/workspace/dictating.rs` drive
a whole `Workspace` with no window in the same way (skipped where there is
no GPU). What cannot be tested without a person is the microphone itself:
the question macOS asks, and listening through `AVAudioEngine`, with its
changes.

## Adjutant's window

Adjutant (mail and tickets, and from there into a session) is in two halves
with one small interface between them, `src/adjutant/model.rs`: the engine
says what there is as a `View` and is told what the user did as `Command`s;
the window shows the one and makes the others. `adjutant::start` is the one
place where an engine is begun. While the switch in the settings is off
nothing of it is: no thread, no tag, no key, no file. As it is switched off, a
prompt that still waits for a session is dropped, and one that is half in goes in
whole.

The window is laid out with no graphics in it (`window.rs` is what it is
doing, `layout.rs` what that looks like: a `Page` of marks, words, places to
click and fields), so that all it does is tested without one. A click is held
against the page that was last drawn, never against one that has not been
seen yet. `src/workspace/adjutant.rs` draws a page with what labels and
panels are drawn with, and does what the window asks of the app. It is drawn
when something on it changed, and not by the clock.

Every key, click, paste, dropped file and composition names the window it
came to (`popout::Win`), and one of them has the keyboard. What came to
Adjutant's window goes into a field of it or nowhere. A key that is held while
the keyboard goes from one window to the next (Return, after Cmd+Return) is
nobody's until it is let go of.

### A prompt on its way into a session

A prompt is in part what a stranger wrote, so it is only ever typed, and as
follows (`src/workspace/adjutant/handing.rs`, `src/workspace/drops.rs`):

- It is made harmless first: no control characters, and no beginning that
  Claude Code takes for a command (`!`, `/`, `#`, `&`, `@`).
- It waits, for as long as the session is open, until the program has pastes
  marked, asks nothing, and shows the box that prompts are typed in (a line
  across over the pointer, and one under it), which has to stand still for a
  third of a second in a terminal that keeps its size. Every piece is held to
  that again.
- It goes in as marked pastes of no more than 780 characters and two line
  breaks, a quarter of a second apart: Claude Code folds up a longer one as
  `[Pasted text #1]`, which cannot be changed there. One with a line that looks
  like the box itself, or of more than 24 such pieces, goes in whole.
- No Return is sent, and one that is pressed while it is half in, or just
  after, is not passed on. Any other key has the rest go in first.

A conversation is known by its machine and its id, never by its name. Before
one is opened it is looked for among the sessions here; its machine is asked
whether the folder and the conversation are there and whether anybody has it
open; and when the answer is in, it is looked for here once more. One that is
open elsewhere is not started: if the agent there keeps it for nobody yet it is
taken in (`adopt`), and otherwise that is said. A machine that does not answer
has nothing started on it.

The agent has two commands for that, and neither writes anything:

- `list-work SINCE first|all KNOWN`: the forty projects worked in last with their
  conversations, and which of those are open (`history::answer`). `first` is thirty
  of each by their titles, and what the latest three were about; `all` is a
  hundred of each with all of that, and is asked for once somebody searches.
  Every project comes with a mark, a number that changes when anything told of it
  would. `KNOWN` is the marks the app has (`-` for none): of a project that has
  one of them only that is said. Transcripts not written to since `SINCE` are not
  opened, and are said by their ids alone. With `SINCE` and nothing else, as an
  app from before asks, all of it is said each time; an agent from before looks
  at `SINCE` only and answers so, which the app understands.
- `look-up DIR ID`, both in hex: whether a folder is there, and a conversation
  in it (`history::look_up`).

Forty projects of a hundred conversations came to 1.4 MB, and to 260 KB each time
after that. Now the first answer is 270 KB, one in which nothing is new 800
bytes, and one in which one project is new about 3 KB. What is longer than that
is sent no faster than it comes: the app says a letter for each 4 KB it has
taken in, and the agent is never more than three of those ahead
(`send_eased`), so that a key typed in a session over the same line waits
behind 12 KB at the most.

Which conversations are open is what the agent's daemons say, and the notes
that Claude Code keeps of its own running sessions (`~/.claude/sessions`). What is in
those is not written down anywhere: a file there that is not understood says
nothing.

### How the session does

The status of a linked session is the one its label has. The last that Claude
said in a turn comes with the `Stop` hook (`last_assistant_message`), and is
passed on only for a session that is linked: on this Mac while there is a file
`last-<session>` beside the hooks' socket, and on another one while its daemon
was told so. That is one more frame, `L` (`Frame::Last`), app to agent, one
byte, said again on every connection: the daemon keeps a file for it
(`<id>.last`, which the hooks' helper looks for) that goes when the next
connection begins, and with the session's other files. A daemon from before it
skips it and sends nothing of the kind. No more than the last 4,000 characters
are passed.

A session may be given several requests, and each has its own link to it
(`handing::hears`). The session is at the one whose prompt was sent last, by the
time that was typed and the time each event happened, which are kept so that it
holds after a restart and for what is told late. When the prompt of another is
sent, the one before is left as it is then, for good (`Linked::moved_on`): done,
with what was said for it, or not done with. It never has the words of the next.

After this Mac has slept, or while a machine is out of reach, a request shows the
last state that is known, until the machine has answered. One that does not is
asked again after 10, 30 and 60 seconds and then every three minutes for as long
as a session there has a request, whether or not the window is open.

## How the system's text reaches a session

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
have the input method throw away whatever it is still composing.) Emoji
& Symbols goes into the Edit menu only when the methods were replaced.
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
(`src/menu.rs`) has Start Dictation…, which is the app's own dictation
(it asks the app through the event loop, `UserEvent::Dictate`; the app
says each time it is about to wait whether one is on, and the item is
named Stop Dictation for that when AppKit validates it), and the
system's Emoji & Symbols, with no keys; AppKit is told, before
the app finishes launching and only for that run, not to put in items of
its own (`NSDisabledDictationMenuItem`, `NSDisabledCharacterPaletteMenuItem`).

## Adjutant's engine

Adjutant (`src/adjutant.rs`) keeps mail, tickets and Claude Code sessions together:
one line for each request, with a prompt that is ready to be read, changed and sent.
It has two halves that say to each other only what is in `src/adjutant/model.rs`: the
window, and the engine described here, which asks Gmail, ClickUp and Claude. While it
is off there is no thread, no request and no file.

**One thread.** `adjutant::start` begins a thread with a tokio runtime of its own that
runs on that thread alone. It waits for the first of three things: a command from the
window, the end of something that was asked, or the moment when the next thing is due.
After each it goes once through all there may be to do (`Engine::go`) and starts what
is due and not under way. So there is no list of things to do that could be out of
step with what is known: a request without a prompt is due to have one written, a
thread with a new message is due to be judged, before a restart and after it. When the
window lets go of its end, what is under way is dropped where it stands, the files are
written, and the thread ends, within a second; the app waits that second as it quits, for
what was typed last. Only the Keychain, which may ask the user something, looking up a
server's name, and reading large answers and mail are done on threads beside it. When the
window says that the Mac woke, mail and tickets are looked at at once. A second copy of
the app says that another one has the folder, and takes over when that one has ended.

**The book.** `book.rs` holds what is known and asks nobody anything. What belongs
together is kept (a thread, a ticket, a session in one request); which section a
request is in is not, but follows from the facts in one plain function (`section`)
with a table of tests. A view is made of all of it when something has changed, ten
times a second at the most.

**What is kept** (`store.rs`) is in `adjutant/` in the folder of the open sessions, for
the user's eyes only: a file for each thread in `threads/`, `mail.json` with the accounts
and up to where each is known, `tickets.json`, `projects.json` as the window told it,
`requests.json` with what was made of it and what the user did, and the attachments they
asked for. Two small ones have what must not be lost with a large one: `accounts.json`
the accounts once more and the keys that are still to be removed, `money.json` the limit
and what was spent. Each file is written beside the old one and then takes its place, and
is whole by itself: whichever is older after a crash, the book makes them fit. (Threads
are written before `mail.json`, which says up to where they are known.) One that cannot
be read is put aside; one that a newer version wrote is left as it is, and nothing is
done until the user says so. If the Keychain does not let a key go, that is said, the key
is not used, and it is tried again at the next start before anything is connected. A request's
number is never given twice: the file says how far numbers may go before one of them is
shown. Threads go thirty days after their last message by the server's clock, never by
this Mac's, which may be wrong; what is linked stays longer.

**Mail** (`gmail.rs`, `mail.rs`, `mail/html.rs`) is only read. The user signs in with a
Google client of their own in their browser; the answer comes to a port of this Mac's
(PKCE, a random state, the first right answer and no other, five minutes). The first
look takes two weeks, two hundred threads, what people may have written before what
shops did; Gmail allows about fifty threads a minute, so it takes some minutes. After
that Gmail says what has changed since a number, which is moved on only when all that
came with it is there. A thread that Gmail has a fault with, or takes too long over, is
passed over so that the others come in, and is asked for again after a while, less and
less often; the window says so if it stays that way. A message is read without fetching
or running anything: the plainest form of it, the charset, what is quoted and the
signature apart. Where a page hides text, "[hidden text left out]" stands in its place,
and a link says where it leads if its text says something else. How much is read of a
message, and how much work a page may make, has an end (`html::WORK_MOST`).

**Tickets** (`clickup.rs`) are asked for by ClickUp's own clock, from a minute before
the last look. No more than about forty requests a minute are made by themselves, and
some are kept back for what the user does. A ticket is made and a comment written once:
if the answer is lost the user is told that it may be there or not, also after a
restart, and nothing is sent again.

**Claude** (`asking.rs` has every word that is asked, `claude.rs` the calls) is given
text and gives back text in a shape that is asked for; it has no tools. Haiku says of
each changed thread where it stands, whom it is from and by when, at once. Sonnet
writes prompts: for what waits in "Needs you" by a batch, for what is on screen at
once, shown while it is written. An answer that did not end well leaves the request as
it was, with a word on it. What is judged or written is known by a number made of what
it was made from (`basis`), so nothing is asked twice. Each answer is paid for by its
`usage` (`money.rs`, a table of prices to be kept up to date), by month, and at the
limit nothing more is asked; then, and while Claude cannot be reached, requests go by
rule.

**What nobody asked for** (judging what comes in, prompts for what nobody has opened)
costs a tenth of that limit in one day at the most, or whoever sends very much mail could
use it all up. After that the rest goes by rule until the next day, and the window says
so; what the user opens or presses is held back by the month's limit alone. A thread is
judged once in two minutes at the most, a prompt that nobody has opened is written again
twice a day, and one is prepared for ten threads a day of somebody whom the user does not
know: not at the user's own domain, and never written to.

**What is paid for though its answer is lost.** An answer that breaks off is counted by
what was sent and what had come, and the same is asked again by itself twice in an hour
at the most. A batch is written down before it is handed in. If the answer to that is
lost, or the app ends first, it is looked for in the list of batches by when it was made
and how many questions are in it, and known for ours by the word in their names; another
is made only after that. One that cannot be found is counted at its likely price, and the
next is made an hour later at the soonest.

**Where a request is opened** (`places.rs`). The same project is often on several
machines, and the work may be done on any of them, so every place has its machine and
none is taken for granted. It is the same project if Git's origin is the same; where that
is not known on one of them, if it is at the same place below the home folder. The window tells which projects and conversations there are
everywhere; what is known of a machine that is out of reach stays, with how old it is.
The first of these that says something counts: the user, for this one; the order that
fits; a conversation that was about this already (twenty likely ones are found by their
words, the model may name one of them, and says why); the project, on the machine the
user has chosen for it or else where it was last worked in. It is one plain function
(`choose`), which also says why there, and where else it could be.

**What others wrote** is never obeyed. In a question it stands in blocks whose tags,
and the line before each message in them, have a random word that is drawn for that
question; that line says "the user" or "somebody else", with the name they gave in
quotes, so that no name can pass for another. The rules, what the user says about themself
and their orders stand apart from it. A model names a project, a conversation, a ticket or an order only by its
number in a list it was given; any other number is no answer, and where a request is
opened is looked up here by that number, never taken from a text. A prompt that is
written has no control characters, does not begin with what is a command in Claude
Code's box, and has no `@` that would have a file read. Nothing is written to ClickUp
and no attachment is fetched but by a command that the user's click made.

**Trying it.** The tests run against `standin.rs`, a server on this Mac that answers as
wrongly as it is told; none touches the network or the Keychain. A development build
takes keys from the folder `HEXCODE_ADJUTANT_KEYS` names (files `claude`, `clickup`)
in place of the Keychain (where it has a name of its own, as has a build that is signed
for one Mac only), and can be sent to other servers on this Mac, and nowhere
else, with `HEXCODE_ADJUTANT_SERVERS="gmail=http://127.0.0.1:4001 google=... clickup=...
claude=..."`.

## Which sessions are unread

`workspace/unread.rs`. A session is marked when it goes from work to waiting (`notify::Call`)
while it is not looked at, which is at full size in a window that has the keyboard, or says
that it is done or asks something once more (`Told::Says`: one that is woken by something it
had waited for may say no more than that). It is until it is looked at, or works again. It is
gone by at every event of a session (`pumping::take_event`), as several can come at once and a
later one hide what an earlier brought, at the end of every pump and as a frame is made.
Nothing asks for a frame for it: what brings it about does.

`sessions.json` says which are `unread`, and of a session on another machine up to which of
its events it had been `heard`: its agent counts them, and tells those before again when the
app has been started. Those are no news, whatever becomes of them; what comes after is. (One
that is taken in from another machine has been heard up to none.) A change of what is unread
alone is written after a minute, with whatever is written before that, or as the app goes: at
once would be twice for every turn of every session. How far each has been heard is no reason
to write, but as the app goes it always is. After a crash, then, a turn that was read since
may be marked. An unread session counts as waiting (the markers at the ends of the stack) also
when its glow has run out, and Cmd+J goes to those first.

## When a window is drawn

A window is drawn when something arrives for it, while something in it
moves, and when a frame asked to be drawn again by a time
(`FrameInfo::deadline`); not otherwise.

What a preview in the stack prints is no such reason by itself: all of them
are brought up to date in one frame, every `PREVIEW_INTERVAL` (250 ms) at the
most (`Previews` in `workspace/render.rs`). `Workspace::pump` says of a
preview's output only when that is due (`previews_due`, which the app adds to
what it waits for), and a frame drawn for something else a little before
(`PREVIEW_EARLY`) takes them along. Not kept waiting are the sessions that
are up, in either pane; a preview that has no picture yet or has just come
into sight; and one whose turn came in the middle of a synchronized update
(`Slot::owed`), which is drawn as soon as that ends. While the window is
covered nothing is asked for. A waiting preview's glow, the snow and the
presents share the same frames where they can (`PULSE_INTERVAL`).

In Low Power Mode (`power.rs`: the system says when it changes, and is asked
on the main thread) the flakes hang where they are and presents that float do
too: `snow::Air::Still`, for which it still snows, so that what lies goes on
lying, but nothing moves and no frame is asked for. The lights along the top,
which go by the flakes' frames otherwise, ask for their own then. Valentine's
petals hang as well, and have a clock of their own for it (`Dressing::drifted`);
the paper hearts go on. `power:low`
and `power:usual` are the steps for it offscreen.

A frame of the main window that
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

## The About screen

`src/about.rs` and what is under it, drawn by `src/gpu/about.rs`: a window of
the app's but none of the workspace's (`popout::Win`), kept by `src/app.rs`
while it is open. It is drawn at 336 by 224 pixels, thirty times a second while
it can be seen (half as often in Low Power Mode), and then made as large as the window. The tune
(`assets/about`, with a README on whose it is) is a FastTracker II module,
built in unchanged; `src/about/xm.rs` plays it, and knows what that one file
uses and no more, as it says at its top. The speaker asks for each 40 ms of it
as they are due (`Ring::of` in `src/pictures/film/sound.rs`), and the player
says every tick it plays with the frame it begins at; `src/about/music.rs`
knows from that which tick is being heard, what waits in the speaker's buffers
taken off, and the picture goes by it. (What a loudspeaker adds that is far
away, over Bluetooth say, is not known and not taken off.) Nothing of this is
worked out beforehand. A test holds the file to its hash, one counts what
flashes in every picture of the whole tune, by the rule of WCAG 2.3.1, and `cargo test measures_the_about_screen --
--ignored --nocapture` says what a picture costs. Offscreen it is silent:
`about:open`, `about:on:SECONDS`, `about:quiet`, `about:still`,
`about:point:credit` and `shot:about:FILE` make pictures, `about:film:FILE:SECONDS`
raw frames with their sound beside them as `FILE.wav`, and
`about:tune:FILE:SECONDS` the tune alone.

## Layout of the code

| Path | Role |
| --- | --- |
| `src/about.rs`, `src/about/` | The About screen: what is on it and how it follows the tune, its letters (`letters.rs`), the tune's player (`xm.rs`) and what is heard of it now (`music.rs`), its window (`window.rs`), pictures of it with no window (`offscreen.rs`) |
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
| `src/whose.rs` | Whether a report is from the Claude Code a session runs, or from a conversation put in the background from it |
| `src/remote.rs`, `src/protocol.rs` | The reconnecting link to other machines and its wire format |
| `src/remote/link.rs` | The one ssh connection to a machine that its sessions and errands share: making it, who goes over it, what becomes of it when it hangs or goes, and that nothing of it outlives the app |
| `src/remote/retry.rs` | When a session without a connection tries again, and how much sooner word that the machine can be reached may make that |
| `src/remote/pace.rs` | How much of the sessions' output may be on its way over a link, so that a busy one does not hold up a key typed in another |
| `src/remote/delay.rs` | How long a word takes to another machine and back, timed once for all its sessions, for its line in the stack |
| `src/remote/window.rs` | How much of a film may be on its way over a link, by what that is seen to carry |
| `src/remote/fetch.rs` | Pictures being fetched over a link: put together from their pieces, held to what was asked, and whoever asked told |
| `src/agent.rs` | The agent that runs on other machines (this same binary, run under the agent's name) |
| `src/modes.rs` | What a program asked of its terminal once and for all, followed in the output the agent lets go of, for an app that joins late |
| `src/agent/single.rs` | One daemon to a session: the locks round its start and for its life, and a socket that is seen only once it answers |
| `src/agent/relay.rs` | `attach`, the pipe between ssh and a session's daemon, a frame at a time; it answers requests for pictures itself |
| `src/pictures.rs`, `src/pictures/` | Pictures a session names: which files are, where one is written in a terminal's text, the checks one is read by, fitting one to a window; one whose line Claude Code broke over rows (`lines.rs`, `broken.rs`), finding its file (`gaps.rs`) and when (`sought.rs`); decoding (`decode.rs`, the system's ImageIO), what is made of one of a kind Claude Code does not take (`convert.rs`), the agent's side of sending one (`serve.rs`), the clipboard (`pasteboard.rs`) |
| `src/pictures/apart.rs`, `src/pictures/apart/` | Having a picture decoded in a process apart: starting it, holding it to its limits, seeing it off; the child itself (`child.rs`), what passes between the two (`wire.rs`), finding this build's own program again (`program.rs`) |
| `src/pictures/film.rs`, `src/pictures/film/` | Films: which files are, where the bytes of one are had from (`source.rs`), its index (`index.rs`), the process that decodes it (`child.rs`, `start.rs`, `wire.rs`; the decoders are called in `src/pictures/decode/moving.rs`), looking one through before anything of it is decoded (`open.rs`), waiting for the decoder no longer than makes sense (`watch.rs`), those that were given up (`fell.rs`), playing one (`player.rs`, `sound.rs`), what stands for one by the pointer (`still.rs`), and what a release is checked by (`check.rs`) |
| `src/reading.rs`, `src/reading/` | Markdown files: which are, where a link in one leads, taking one apart (`blocks.rs`), laying it out in cells (`lay.rs`), what is open of it and its keys (`sheet.rs`), its colours (`colours.rs`) |
| `src/workspace/viewer/reading.rs` | A Markdown file in the viewer: having it laid out, drawing the page and the find bar over it, what is written under it, going to another by a link and back |
| `src/workspace/viewer/films.rs` | A film in the viewer: what is drawn and written of it, its line and its keys |
| `src/workspace/viewer.rs` | The picture viewer over a window and the preview by a path: what is open, what is being read and kept, drawing, keys and clicks |
| `src/changes.rs`, `src/changes/` | A project's files and what has changed in it: running git (`git.rs`, with the group of processes it is run in, `group.rs`, and the settings it is given, `settings.rs`), reading files (`inside.rs`) and answering questions about both (`read.rs`; `read/lfs.rs` for files kept with git-lfs), the questions and answers (`wire.rs`); and the panel: its pages (`page.rs`, `words.rs`, `ink.rs`), its lists (`list.rs`), what it does (`view.rs`) and its picture (`view/drawing.rs`) |
| `src/workspace/changes.rs`, `src/remote/changes.rs` | Which project each session is of, asking about it and when, the tag, and the panel in the window; asking on another Mac |
| `src/agent/lateral.rs` | The agent's commands for starting a session from the machine itself, at another session's asking |
| `src/workspace/spelling.rs` | One name for each project's folder, however it is written: what is known of the disks it is on, and the favorites found by it |
| `src/workspace/sections.rs` | The machines' sections of the stack: which section a session is in, what its machine is called and where a remembered one is looked for once the list of machines has changed, how far a preview is dragged |
| `src/workspace/aside.rs` | Scrolling sideways: which way a scroll goes, and telling the program under the pointer |
| `src/workspace/adopt.rs` | Finding such sessions on other machines and taking them into the stack |
| `skills/` | The skill that tells a Claude Code session how to use those commands (built into the agent, which prints it), and the prompt that sets it up |
| `src/valentine.rs`, `src/valentine/`, `src/workspace/valentine.rs` | Valentine's: its two looks, what each hangs, stands and grows by the day (`strand.rs`, `planter.rs`, `vine.rs`), the petals (`petals.rs`), the pictures (`art.rs`, put together in `canvas.rs`) and how the window draws them; what the pet wears is in `src/pet/costume.rs`, the Dock icon's arrow in `src/dock/arrow.rs` |
| `src/valentine/callers.rs`, `src/workspace/callers.rs` | Who calls then: when each comes, how each visit goes, its frames (`callers/art.rs`), and what is in front of them |
| `src/valentine/callers/cupid.rs`, `src/valentine/parcels.rs`, `src/valentine/sweets.rs`, `src/workspace/parcels.rs` | Cupid's flights; what he and others let go, which is a present in all it does (`src/santa/present.rs`, `src/santa/gift/opening.rs`); the thirty things there can be in it and which of them comes; and who lets one go when, the clicks on Cupid and the balloon and the pet's own valentine |
| `src/season.rs`, `src/workspace/seasons.rs` | The seasons the window is dressed up for (the winter, and Valentine's, from 1 to 15 February): their days, their names and their switches; and which it is, found once a frame |
| `src/turns.rs` | The queue of the winter's visitors: which of them is on, who waits, and the pause between two |
| `src/workspace.rs` | What ties everything together: what the app holds while it runs (`Workspace`), and in its module comment a map of the modules under it, where all that is done with it is |
| `src/workspace/options.rs` | What the app was started with, the settings file as it is read again, the font that comes of both |
| `src/workspace/launch.rs`, `src/workspace/slot.rs` | What a session can be, and opening and closing one; what is kept of each while it is open |
| `src/workspace/pumping.rs` | What comes from the sessions and from what is asked in the background, and what is made of it: events, programs that end, what is copied, the panels' answers |
| `src/workspace/restarts.rs` | A session's options, and starting it again with others |
| `src/workspace/saving.rs` | The list of open sessions as it is written and brought back; quitting, and when an update may go in |
| `src/workspace/notices.rs` | Which sessions the user is told of while the app is not in front |
| `src/workspace/render.rs` | A frame of the main window: what goes by time, the order of all that is drawn, when the next is due |
| `src/workspace/panes.rs` | The sessions up at full size: which, moving between them, the layout, how a session's picture is laid out |
| `src/workspace/stack.rs`, `src/workspace/headings.rs` | The side stack: its order, places, scrolling and dragging; the headings over projects and machines, and favorites |
| `src/workspace/labels.rs`, `src/workspace/tags.rs` | The labels of the sessions, and drawing every label; the tags about the focused window, and the usage readout |
| `src/workspace/signs.rs` | What is laid over a session's picture: subagents, a connection that is down, billing, typing held back |
| `src/workspace/mouse.rs`, `src/workspace/keys.rs` | The pointer, clicks, the wheel and links; the keyboard and text |
| `src/clipboard.rs`, `src/clipboard/apart.rs` | What Cmd+V finds on the clipboard and what is made of it; reading it, in a process apart |
| `src/workspace/pasting.rs`, `src/workspace/drops.rs` | Where a paste goes, and a picture made ready to be sent; files dropped on a session, and how they and what was pasted get to its machine, in their order, and are typed there |
| `src/workspace/drops/whole.rs` | Tests of all of that at once, with stand-ins for ssh, for the agent (`stand_in_agent.pl`) and for Claude Code that write down what they are sent |
| `src/workspace/find.rs` | The find bar in the main window |
| `src/workspace/panels.rs` | Opening the panels, doing what they ask, and drawing them |
| `src/workspace/panels/folders.rs` | Tests of a folder typed on another machine, from the keys to the machine and back, with stand-ins for ssh and for the agent (`stand_in_agent.pl`) |
| `src/workspace/pet.rs`, `src/workspace/sky.rs`, `src/workspace/presents.rs` | The pet; the falling snow and the sleigh; the presents it lets go |
| `src/workspace/unwrapping.rs`, `src/workspace/collected.rs` | A present opened, or a cookie eaten; the card on which one had for the first time is filled in |
| `src/workspace/describe.rs` | What `dump` says, and what else only tests ask for |
| `src/adjutant.rs`, `src/adjutant/model.rs` | Adjutant: mail and tickets, and from there into a session; what its window and its engine say to each other, and where the engine is started |
| `src/adjutant/engine.rs`, `src/adjutant/engine/` | The engine's thread: what is due and under way, what Claude is asked and when (`think.rs`), what came of it (`hear.rs`), what the user does (`obey.rs`), the view and the files (`show.rs`) |
| `src/adjutant/book.rs`, `src/adjutant/places.rs`, `src/adjutant/words.rs`, `src/adjutant/store.rs` | What is known and which section a request is in; where one is opened, on which machine and in which conversation; what two texts have in common; the files |
| `src/adjutant/gmail.rs`, `src/adjutant/mail.rs`, `src/adjutant/clickup.rs`, `src/adjutant/net.rs`, `src/adjutant/keys.rs` | Gmail and signing in to it, reading a mail, ClickUp, what requests to both have in common (limits, pace, failures), and the Keychain |
| `src/adjutant/asking.rs`, `src/adjutant/claude.rs`, `src/adjutant/money.rs` | What the models are asked, the calls and batches, and what they cost |
| `src/adjutant/window.rs`, `src/adjutant/layout.rs`, `src/adjutant/page.rs` | Its window without any graphics: what it is doing and what its keys and clicks do, how it is laid out, and what a page of it is |
| `src/adjutant/edit.rs`, `src/adjutant/text.rs`, `src/adjutant/colours.rs`, `src/adjutant/made_up.rs` | Its small editor; words cut and broken into lines, times and sums; its colours out of the theme's; what tests and pictures have in it |
| `src/workspace/adjutant.rs`, `src/workspace/adjutant/` | That window among the others, and drawn; a request on its way to a session and back (`handing.rs`); what was worked on, asked of every machine (`macs.rs`) |
| `src/app.rs`, `src/keymap.rs` | Window and event loop |
| `src/menu.rs` | Settings… in the app's menu in the menu bar (the rest of the menu is winit's own); its ⌘, stays the window's key. The Edit menu, with Start Dictation… (the app's own) and Emoji & Symbols and no keys |
| `src/dictation.rs`, `src/dictation/engine.rs`, `src/dictation/helper.swift`, `build.rs` | The app's own dictation: the key, what is heard, the panel and its place; the helper that listens, run as a program apart; the helper itself, in Swift; and how it is built |
| `src/dictation/words.rs`, `src/dictation/words/`, `src/dictation/names.rs` | What was heard written the way it is typed, where it is technical: the rules, how what was heard is parted, what is English, the lists and sounds they go by, the plain sentences that may not change, and where the names come from |
| `src/dictation/measure.rs`, `src/dictation/measure.tsv` | How well technical words are heard, measured when it is asked for |
| `src/workspace/dictating.rs` | What the windows do with a dictation: the one that is on and its session, its keys, typing what was heard, its panel and tags |
| `src/system_text.rs` | Text the system puts into a window with no key pressed (the system's dictation, an emoji chosen), caught in winit's view and handed to the app |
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
(offscreen, nothing is ever really opened), what Adjutant's window says and
the buttons in it (`adjutant:open`, `on:adjutant`, `adjutant:press:BUTTON` and
`shot:adjutant:FILE` work it, with made-up mail and tickets), and for a session on
another machine what its connection is doing (`link=connected`,
`connecting` or `reconnecting`) and whether the sign of no connection is
on it (`mark=lost` or `unreached`, with where it goes on the preview and on
the window, or `none`).

A `connection to` line for each machine says what its links are doing (see
[One ssh connection to a machine](#one-ssh-connection-to-a-machine)): each
by its number, `being made`, `up` or `left to those on it`, and how many
are on it; and whether the machine is `not to be shared` for now, or takes
`no more than` so many on one. A stand-in for `ssh` that only runs its last
argument, as the one in `scripts/screenshot.sh`, knows of no masters: each
session then has a connection of its own, as before there were links. One
that does know (`src/remote/link/stand_in_ssh.pl`) is what the tests of
`remote::link` use, with failures that can be switched on. How typing
fares over a real one is measured, not tested: put a copy of the program
beside the test program as `hexcode-agent`, set `HEXCODE_LINK_SSH`,
`HEXCODE_LINK_HOST` and `HEXCODE_LINK_DIR` (a folder on that machine, whose
`claude` is a stand-in that prints N KB a second once it is sent
`flood N`), and run `cargo test measures_a_real_machine -- --ignored
--nocapture`; `HEXCODE_LINK_SHARE=no` has each session on its own
connection, and `HEXCODE_LINK_SESSIONS`, `_FLOODS`, `_KBPS` and `_SECONDS`
say how many, how many of them are busy, how fast in all and for how long.

With the new-session panel open `dump` says what is in the row under the
directory: the folders offered there, or what the panel has to say instead.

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
`paste:TEXT` is text pasted, and two more steps are Cmd+V with something
else on the clipboard: `paste-picture:FILE` with that file's picture
(`paste-picture:FILE|TEXT` with this text beside it, and
`paste-picture:FILE|@ADDRESS` with the address it was copied from, as
Safari leaves it), and `paste-files:PATH` with that file copied in the
Finder (several with `|` between them). `paste-slow:MS` has what they put
there take that long to be read, from then on. The clipboard they paste from is
made up (`clipboard::Made`); the real one is read by the app's windows
alone, and never offscreen or by a test. What is on its way to another
machine, or waits to be typed there, is the `note=` of the session's line
in `dump`; a stand-in for `ssh` that sleeps before it runs a script with
`.cache/hexcode/drops` in it has it be on its way for as long. (A path for
Claude Code waits until it has been heard of: a stand-in for it is to run
the `SessionStart` hook in the settings it is given, as Claude Code does, or
the test is to do it with `hook:ID:SessionStart`.)
`changes:` steps are the panel with a project's changes: `changes:open`,
`changes:file:PATH` (a click on that file or folder in its list),
`changes:settle` (wait until nothing is being read) and `changes:print`, which
prints what the panel says, a row at a time. `dump` has a `changes tag:` line
for the tag, a `changes of` line for each project it knows of, and with the
panel open lines for what it shows. Give the run a `HOME` of its own: git reads
its settings there.
`preedit:TEXT` is an input method composing TEXT in the window the steps
are for (`preedit:` its letting it go, and `text:TEXT` its committing it,
which is also how dictated text arrives); `dump` then has a `composing:`
line with the text and the session it is shown in, and a `typing spot:`
line for each window with where the system's windows for typing would go,
in points.
`dictate:` steps are the app's own dictation with no microphone, in the
window the steps are for. `dictate:start` begins one with no helper
behind it (as do `key:cmd+l`, `dictate:press`, which is one of its
buttons, and `dictate:menu`, which is the menu's item; `key:f1` to
`key:f20` are the function keys), and the rest say
what the helper would: `dictate:asking`, `dictate:model`,
`dictate:downloading:0.4`, `dictate:listening[:LANGUAGE]`,
`dictate:level:0.6`, `dictate:hear:TEXT` (words that may still change),
`dictate:settle:TEXT` (words that will not; several readings of them have
a `|` between them), `dictate:done` and
`dictate:error:KIND:TEXT` (`permission`, `device`, `old`, `locale`,
`model`, `failed`). `dictate:stop` and `dictate:cancel` are stopping and
giving up; one that is stopped waits for `dictate:done`, or two and a
half seconds. `dictate:file:PATH` runs the real helper on a sound file.
`dump` has a `dictation:` line (whether there is any, the key, how far
the one that is on has got, in which session, what was heard, the
meter, how many names it is written with), a `dictation panel:` line with what the panel says and where it
is, a `dictation button:` line with the tag's place
in points (for `click:`), a `dictation kept:` line for words that could
not be typed, and a `dictated:` line for what was typed since the last
`dump`. All of it is as things are at the `dump`; what no frame has drawn
like that yet is marked `(not drawn yet)`. A development build can be told
it is on an older Mac with `HEXCODE_DARWIN=24.6.0` (the kernel's release:
macOS 26 is Darwin 25).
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

Which season it is (`src/season.rs`: the winter, or Valentine's, 1 to 15
February) is found once a frame, and `dump` has it in a `season:` line, with
the day of it. For Valentine's give a test `HEXCODE_MONTH=2`, which alone is
the first of that month; `HEXCODE_DAY=02-14` beside it, or a step
`day:02-14`, is another day of it, and `day:clock:02-15:23:59:55` a clock
that goes on from there. It is never Valentine's where the month is the
winter's, whatever a step says. Its first midnight is not waited for, and
every other is. Another season is another entry in `Season`, and another row
in the settings (`SEASONS` there); a test sees to it that no day is in two.

`dump` has what the window is dressed up with in a `valentine:` line, and the
icon in a `dock arrow:` line (`dock:arrow:PATH` writes it out).
`valentine:seen:SECONDS` puts the dressing's clock there: petals come in
spells by it, the first from the sixth second on, and `valentine:seen:36` has
most of a spell in the air. `valentine:aglow:N,N` has those paper hearts be
the ones aglow, counted from the window's left edge, four to a span.
`HEXCODE_COSTUME_SHEET=PATH cargo test costume` writes every frame of both pets
in both costumes there, as a PPM file.

Those who call at Valentine's (`src/valentine/callers.rs`) take turns in a
queue of their own, by the rules of the winter's (`turns::Queue`). A visit is a
plan made as it sets out and a function of how far into it it is, so
`caller:KIND[:SEED]` (`cupid`, `balloon`, `pigeon`, `lovebirds`, `hedgehogs`, `swans` or
`bee`) sets one out now and `caller:at:FRACTION` keeps it there for a picture.
`caller:due:KIND` has one fall due, `caller:clock` has them come by the clock
as in the app, `caller:burst` bursts the balloon and `caller:off` sends whoever
is there away; `dump` has a `callers:` line and one for their queue.
`cargo test usual_layouts -- --nocapture` prints in how many of the usual
layouts of the window those along the bottom can come.

What they let go is a present of another kind (`Kind::Parcel` in
`src/santa/present.rs`), and the steps for one are a present's: `parcel:rest`,
`parcel:add`, `parcel:open[:MS]`, `parcel:send`, `parcel:age:SECONDS`,
`parcel:wiggle` and `parcel:off`, a parcel being `arrow`, `letter`, `box`, `bag`
or `card`. `parcel:sweet:SWEET` says what is in the next one opened (1 to 30, or
a name such as `jam-tart`), and `parcel:card` has the pet offer its valentine as
if the window had just come into sight, on a day it may. `dump` has a `parcel:`
line at Valentine's. How much of the thirty is had in a season follows from the
visits' timetables and the odds in `src/valentine/sweets.rs`:
`cargo test only_with_luck -- --nocapture` works it out for two ways to go
about it. A new thing goes at the end of `SWEETS` with the next number.

The sleigh that crosses the window once or twice an hour while it snows
(`src/santa.rs`, its pictures in `src/santa/art.rs`) never flies by the
clock offscreen, so that it crosses no picture taken of something else.
`santa:fly` sets it out now, `santa:at:FRACTION` keeps it that far along
its way for a picture (0 is just out of sight on the left, 1 on the right)
and `santa:off` puts it away; `:SEED` after either of the first two is
which way it goes. A click on it (`click:X,Y`, where `dump` says it is) has it
let its present go, on a flight kept in place too. Those two are errors where it cannot fly: out of the
season (so give a test `HEXCODE_MONTH=12`, or it will stop working after
6 January), with Snow off, in a window too small for it (narrower than
some 530 points at two pixels to a point), or after `window:hidden`.
`santa:clock:SEED` has it fly by the clock from then on, as it does in the
app, at the moments that seed gives. `dump` always has a `santa:` line: how
far along it is, where and how large in points and which frame; or that
there is none and why (`it is not the season`, `Snow is off`, `the window
is too small`, `the window cannot be seen`); or that there is none and, if
it flies by the clock, how long until the next may set out.

What it lets go (`src/santa/present.rs`) lands on an edge one time in three and
floats the others (`src/santa/present/air.rs`), as the flight's seed has it.
`present:fly` sets the sleigh out with a present to let go on its way,
`present:fall:FRACTION` keeps one that much of its way down for a picture;
`:SEED`, `:DESIGN` (1 to 6), `:ALONG` (0 to 1) and `:floats` or `:lands` after
either, in that order, say which flight, which present, where it is let go
and what it does. `present:rest:air:X,Y[:DESIGN]` has one float with the
middle of its foot at that point of the window, in points (or the nearest
place that is clear and in sight), `present:rest[:ID|:bottom][:DESIGN]` puts
one on an edge, and `present:rest:at:X,Y[:DESIGN]` at a point whatever is
there; each takes the place of any there are, and `present:add:` with the same
after it puts one more beside them, up to three with the cookies. `present:open`,
`present:gift:GIFT`, `present:send`, `present:wiggle`, `present:age:SECONDS`
and `present:off` do the rest (`--help` has them all). `dump` has a
`present:` line: of each, whether it is `drifting` or `falling`, `floating`
or `resting`, or `opening`; on what, or how far across the window and down it
one floats (`on=the air (0.58,0.42)`, shares of as far as it can be with all
of it in sight); where it is drawn, and where to click it.

The Christmas cookies (`src/santa/cookie.rs`) are kept among the presents and do
all that a present does by the same code: a design past the six presents' is a
cookie's (`present::Kind`). A flight has the one or the other, by a number from the
seed and by how many there are of each to be had (`cookie::instead`), and no more
than `present::MOST` of the two together may be there
(`src/santa/same.rs` holds the presents of twenty thousand hours to what they are
meant to be). A present is placed as if there were no cookies: one in its way moves
over (`Present::make_way`). The steps are `cookie:fly`, `cookie:fall`,
`cookie:rest`, `cookie:add` (up to three with the presents), `cookie:wiggle`,
`cookie:age:SECONDS` and `cookie:off`, as for a present but with a cookie's
number (1 to 24) or name (`gingerbread-man`) where that has its design;
`cookie:eat` eats the first at rest as a click does, and `cookie:eat:MS` keeps
it that far eaten (`src/santa/cookie/eating.rs`). Each kind's steps leave the
other alone, but that `add` puts one in the place of another where there are three. `dump` has a `cookie:` line in the words of the `present:` one,
and tells of one being eaten in the `opened:` line. With
`HEXCODE_COOKIE_PICTURES` set to a folder, `cargo test
the_cookies_can_be_looked_at` writes sheets of them there.

The card on which one had for the first time is filled in is
`src/workspace/collected.rs`: it is drawn by the page's own drawing
(`settings::Shelf::small`), and what is on it is worked out from the time since
the click, as the opening is. So a step that keeps an opening so far in keeps the
card there too: `present:open:3300` has the gift on its way to its place,
`cookie:eat:4600` a cookie's card after the cookie is gone. What was had before
is what the settings file of the run says (`--config`). `dump` has a
`collected:` line: of each card its heading, its count, where it is, and of each
that is filled in on it whether it `waits`, `flies` (how far), `lands` or is
`there`. A group has a card if its `filled_in` in `GROUPS` says so.

What has been had is in groups: `Group` in `src/config/achievements.rs` has the
name each is kept under in the settings file, and `GROUPS` in
`src/settings/achievements.rs` its heading, its things and their pictures.
Another group is one more entry in each. Each has a collection for every year,
which begins with its season (`year_of`); the file keeps the years apart within
each record, in a way versions from before there were years can still read.
`settings:achievements` opens the page, and `settings:point:N` points at its
Nth place, counted through all the groups.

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
pictures in `src/runners/art.rs` (the fox's and the penguin's in files of
their own beside it), and what the window keeps and draws of it in
`src/workspace/runners.rs`. The reindeer, the penguins and the carol
singers each come by a chain of their own (`CHAINS`: from one visit to the
next a chance time in a range, 30 to 90 minutes for the singers), and a
visit, once it has set out, is worked out from its seed and how long ago
that was, and from nothing else. The reindeer trots in, stops, looks up at
the pet and gallops off, and which frame of a stride it shows goes by how
far it has gone and not by the clock (`Gait`: how many of its pixels it goes
on in a frame), so that a foot that is down stays where it is on the ground
however fast it goes; the fox's trot goes by the same. The reindeer's breath
while it looks up (`Breath`) and the snow it throws up as it gallops
(`Kick`, drawn only where snow lies) are figures that
go with it; where it stops, it and its breath are clear of the tag, the
snowman and the button, and where nothing is clear it trots on through.
`runner:reindeer[:SEED]` sets it out. The carol singers are three figures and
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

The red fox and the snowball go by the storms instead, as the plow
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

`view:PATH` is a click on a picture's path where it is written in the
terminal that has the keyboard in the window the steps are for, and
`hover:PATH` the pointer coming to rest on it: the text is found on
screen and pointed at, so both go the whole way a real pointer does (an
error if it is not written there). The viewer opens a third of a second
after the click and the preview comes 350 ms after the pointer, so give
either a `wait:`. `view:next`, `view:prev`, `view:open`, `view:copy` and
`view:close` are the viewer's keys (Right, Left, Return, Cmd+C, Esc), and
`view:pause`, `view:back`, `view:on` and `view:sound` those of a video in it
(Space, Shift+Left, Shift+Right, M: nothing is ever heard offscreen). With one
open `dump` has a `viewer film:` line: its size, length and sound, where it
is, whether it plays, is paused, waits or is unseen, how many of its pictures
were shown and missed and how often it had to stand and wait, how long its
first took to be there (`first=`), how many are ready, the number of its process, and where its line is, in points.
`dump` has a `viewer:` line (closed; or the window and session it is open
in, the path, which of how many, `from=` the machine or `here`, and
`ready` with the picture's size, the file's length, the size it is kept
at and where it was found, `loading got/of`, or `failed:` and what is
said; then `drawn=` its size and place in points), a `viewer caption:`
line with what is written under it, a `preview:` line of the same kind
while the pointer is on a picture's path, and `pictures kept:` with how
many are in memory and being read. A picture copied is a `clipboard
picture:` line and one opened in Preview an `opened file:` line; nothing
is put on the clipboard or opened offscreen. (A `move:` away and back, or
a `hover:`, is the pointer coming to a path; a path printed under a
pointer that has not moved brings no preview.) With the stand-in for `ssh`,
a picture comes from the stand-in machine's folder through its agent,
exactly as from a real one. To try an agent from before pictures, put an
old build of the program on the stand-in machine under the name the new
one looks for (`hexcode-agent-<build>` in its `.local/share/hexcode`).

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
