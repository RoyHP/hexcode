<p align="center"><img src="docs/logo.png" width="112" alt="HexCode"></p>

<h1 align="center">HexCode</h1>

<p align="center"><b>One window for all your Claude Code sessions, on your Mac and on remote Macs. See at a glance which ones need you.</b></p>

<p align="center">
  <a href="https://github.com/RoyHP/hexcode/releases/latest/download/HexCode.dmg"><img src="docs/download.svg" width="260" alt="Download HexCode for macOS"></a><br>
  <sub>Free · Apple silicon · macOS 13 or later · <a href="https://github.com/RoyHP/hexcode/releases/latest">what's new</a></sub>
</p>

HexCode is a free, native macOS app for running many
[Claude Code](https://claude.com/claude-code) sessions at once. One or two
are shown at full size; all the others stay live in a stack at the side,
glowing orange while they work and green when they are waiting for you.

**A real terminal, running the real Claude Code.** HexCode is a
high-performance terminal emulator written in Rust. It uses Ghostty's
terminal core ([libghostty](https://ghostty.org)) and draws on the GPU with
Metal. Each session is the ordinary `claude` command in its own terminal:
no browser, no web view, and no chat window rebuilt from Claude's output.
What you see and type is the Claude Code CLI itself.

**Local and remote sessions, side by side.** A session can run on your Mac
or on any Mac you reach over ssh, such as a Mac mini. Remote sessions sit
in the same stack as local ones, keep working while your Mac sleeps or the
app is shut, and are exactly where they were when you come back.

![HexCode with four sessions in three projects, one of them running on a remote Mac mini, under a line in the stack with that Mac's name; a badge on each preview says how full its context is, and RC where remote control is on](docs/screenshot.png)

<p align="center"><sub>Four sessions; the one marked <b>mini</b> is running on a remote Mac. (The sessions in this picture are made up.)</sub></p>

## Install

1. Download **[HexCode.dmg](https://github.com/RoyHP/hexcode/releases/latest/download/HexCode.dmg)**.
2. Open it and drag HexCode onto Applications.
3. Open HexCode from Applications.

You need a Mac with Apple silicon, macOS 13 or later, and Claude Code
installed (the `claude` command). HexCode keeps itself up to date after
that.

## What it does

- **Every session in view.** One or two sessions at full size, and a live
  preview of every session in a stack at the side, grouped by project.
- **Manages sessions on remote Macs.** Start a session on any Mac you reach
  over ssh, such as a Mac mini. HexCode installs its own small agent there
  and keeps it up to date; the session keeps working while your Mac sleeps
  or the app is shut, and picks up exactly where it was when you come back.
  Each one's preview carries the name of the Mac it runs on, and if the
  connection drops, the session says so until it is back.
  [Setting one up](#sessions-on-remote-macs) takes a few minutes.
- **A session can start another.** Away from your Mac, ask a session you
  reach through Claude Remote to start one more, in any folder on any of
  your Macs, new or on a past conversation; it is in HexCode's stack when
  you are back
  ([how](docs/guide.md#sessions-started-from-another-session)).
- **Shows who needs you.** A preview glows orange while Claude is working
  and green when it is waiting for you, and says how many subagents the
  session still has running. One that has finished and that you have not
  opened since has a white dot. Cmd+J jumps to the session that has waited
  longest, to those first. While HexCode is not in front, a notification says which
  session has finished or is asking you something, and the Dock icon
  counts them.
- **Counts down the prompt cache.** The green glow shrinks as the
  conversation's cache runs out, so you can tell which session to answer
  first.
- **Remembers everything.** Quit and reopen, and your sessions are back in
  the same layout, each with its conversation, in a window where you left
  it and the size you left it.
- **Finds past conversations.** Browse earlier conversations by project,
  search them, and resume one with Enter, on your Mac or a remote one.
- **Changes a session's options without losing it.** Cmd+I restarts a
  session's Claude Code with another auto-compact window, model, effort,
  permission mode or remote control, in the same place and on the same
  conversation, on this Mac or another; a past conversation can be resumed
  with options of its own too.
- **Starts a session quickly.** Your favorites, recent folders, your
  repositories, paths completed as you type, and Claude Code's options
  (model, effort, permission mode, worktree, remote control, how full a
  conversation may get before it is compacted), remembered for next time.
  Under the folder you choose, its past conversations are listed, with
  "New conversation" first: Enter starts a new one, or pick one to take up
  again. Click the star by a project to make it a favorite.
- **Labels that say something.** Each session shows its title, how full its
  context is and of how large a window ("37%·500k", read from where
  Claude Code takes it), "RC" while remote control is on, its model and
  effort, and its cost when it is not covered by your plan. In the stack
  the figures sit in a badge in a corner of the preview, with the Mac's
  name in the other corner for a session on another Mac, so the line under
  it is all title.
- **Says when a session is not on your plan.** A session that is not on
  your Claude plan says so where it cannot be missed, on its preview and
  above its terminal: one billed per token (an API key is in use, or the
  subscription's login ended on that Mac and a key was there to fall back
  on), one that has gone past the plan's limits onto paid credits, one
  that is not signed in. What you type into a session billed per token is
  held back until you say to go on.
  [More in the guide](docs/guide.md#billing).
- **Shows how much of your plan is used.** At the top right: the share of
  your Claude subscription's five-hour and weekly limits used so far, for
  your Mac and for each remote Mac (which may be on another account, or
  share yours and be shown with it), without logging in to it. For
  subscriptions only, and as fresh as the last reply a session on that Mac
  received; there is no figure for each model, as Claude Code reports none.
  [More in the guide](docs/guide.md#plan-usage).
- **A small pet.** Pixel, a pixel creature above the stack, breathes,
  naps when you are away, cheers when a session finishes, and now and then
  says a short line. In the settings you can pick its other look, a
  small German Shepherd called Cosmo with things of its own to say, or
  turn it off.
- **Saved prompts.** Keep the prompts you type often and drop one into any
  session. Eight come with the app to start from (interview me first,
  find the root cause, step back, show the evidence it works, have a
  subagent review it adversarially, and others: ones Claude Code has no
  command of its own for); change them or delete them as you like.
- **Find and links.** Cmd+F finds text on the screen and in the
  scrollback and highlights every match; a click on a link opens it
  (a web address written the short way, `www.example.org`, counts), and
  a click on a file's path (`src/main.rs:42`) opens the file in your
  editor at that line.
- **Pictures and videos, in the app.** Click the path of a picture or a
  video a session names and it opens over the window, from a remote Mac
  as well; rest the pointer on a picture's path for a small preview.
- **What has changed, at a glance.** A tag under the session counts the
  files changed in its project and not yet committed; Cmd+B opens them, with
  their diffs, and the whole project as a tree, for every project you have
  open, on a remote Mac as well. Only for looking: it changes nothing.
  [More in the guide](docs/guide.md#a-projects-files-and-changes).
- **Adjutant: from mail and tickets into a session.** Optional, and off until
  you switch it on. A window of its own, for a second display, lists what
  people ask you for in Gmail and ClickUp. Claude sorts it, suggests which
  ticket a mail belongs to, and drafts a prompt; Cmd+Return puts that prompt
  into a session, new or already open, on any of your Macs, for you to read
  and send. When the session is done, its request says so, with a reply
  drafted. It needs your own Claude API key and your own sign-ins.
  [More below](#from-a-request-to-a-session).
- **Drop files in, or paste them.** Drag a file or a screenshot onto a
  session and its path is typed there, which is how Claude Code is handed a
  picture; Cmd+V does the same with a picture or files on the clipboard. On
  a remote Mac they are copied over first.
- **Copies come to you.** What Claude Code copies with `pbcopy` in a
  session on a remote Mac lands on your own Mac's clipboard, and the
  session's label says so when it does.
  [More below](#sessions-on-remote-macs).
- **Full terminal support.** The kitty keyboard protocol (so Shift+Enter
  works), true colour, mouse support, text selection, bracketed paste,
  copying by programs (OSC 52), and synchronized output for flicker-free
  redraws. It runs an ordinary shell too (Cmd+T). If you use Ghostty, it
  is drawn in the font Ghostty is set to; or name one in the settings
  file.
- **Colour themes.** 354 dark themes are built in, among them Dracula,
  Solarized, Gruvbox and TokyoNight. Pick one in the settings and every
  session takes it as you move through the list. Or make your own from any
  of them, a colour at a time, light ones too.
- **Dictation.** Say it instead of typing it: press the microphone tag
  or Cmd+L (tap, or hold it and talk) and the words appear at the
  session's cursor as you speak, then are typed in when you stop. It is
  HexCode's own, with the on-device speech model that came with macOS 26,
  which it needs: nothing you say leaves your Mac, sessions on other
  machines are dictated into the same way, and nothing dictated presses
  Return for you. It knows the names of your projects, files and Macs, and
  writes paths, options and versions as they are typed where it is sure of
  them; those words are underlined, and Tab has them back as they were heard.
- **Input methods.** Emoji & Symbols types into the session, and text an
  input method is still composing (an accent from a long press, Chinese,
  Japanese, Korean) shows underlined at the cursor.

## See it move

**Jump to whoever is waiting.** Cmd+J goes to the session that has waited
longest; answer it and it goes back to work.

![Jumping between waiting sessions and answering one](docs/demo-switch.gif)

**Two at once.** Cmd+D puts two sessions side by side, and back.

![Two sessions side by side](docs/demo-split.gif)

**A session in a window of its own.** Cmd+Shift+O, or the button under a
preview's close button, pops a session out into a small window to put on
another display, with one bar across the top that shows whether it is
working or waiting, and search and its options as in the app's window.
Close it and the session is back in the stack.

**Start a session anywhere.** Cmd+N, type a path (Tab completes it) or pick
a recent project. The folder's past conversations are listed under it:
Enter starts a new one, or go down the list to take one up again.

![Starting a session from the new-session panel: a path completed with Tab, and a past conversation in that folder picked from the list under it](docs/demo-new.gif)

**See what has changed.** Cmd+B opens the project's changed files with
their diffs, on this Mac or another; Tab goes to the whole of it as a tree.

![A project's changes in a panel over the window: staged, changed and new files at the left, and beside them the diff of one, with the words that changed marked](docs/changes.png)

<p align="center"><sub>The sessions in these are made up too.</sub></p>

## From a request to a session

Adjutant is a window for what people ask of you. It is off until you switch
it on in the settings, and then opens with Cmd+U.

![Adjutant's window: at the left a list of requests under the headings Needs you, Claude is working on it and Waiting for others; the chosen one, a mail about a wrong total, opens into the big window beside it, with the conversation, a ticket it may belong to, and a prompt for Claude Code ready to go into a session on a Mac called mini](docs/adjutant.png)

<p align="center"><sub>The people, mail and tickets in this picture are made up.</sub></p>

- **One line for each request**, with its mail, its ticket and its session
  together.
- **Nothing is sent by itself.** A prompt goes into Claude Code's box and
  waits for you to press Return. Mail is only read, and a ticket changes only
  when you press a button that says so.
- **Standing orders** say how things should be handled: "when somebody asks
  for a security questionnaire, open it in this conversation". If something
  was not what you wanted, say so under the request, and it becomes an order.
- **What goes where.** Your sign-ins stay in this Mac's Keychain, and your mail
  and tickets on this Mac. What Claude is asked about them goes to Anthropic's
  API, billed to your own key, up to a monthly limit that you set.

Gmail needs a client of your own from Google, which takes a few minutes to make;
the window lists the steps. [The guide has the rest](docs/guide.md#adjutant).

## Sessions on remote Macs

A session can run on any other Apple silicon Mac, such as a Mac mini, and
carry on there while your own Mac sleeps. Sessions on other Macs sit in
the stack with the rest, each tagged with its machine, above it and on its
preview. If the connection to one drops, its session stays where it is and
says so, on its preview and on its window, until the connection is back;
nothing running there is lost.

![Sessions on two remote Macs side by side: one at work, the other with its connection lost and reconnecting; in the stack each Mac's sessions are under a line with its name, amber for the one whose connection is lost, and each preview carries its Mac's name](docs/remote.png)

Setting one up takes a few minutes, once.

**On the remote Mac:**

1. Turn on **Remote Login**: System Settings > General > Sharing.
2. Install Claude Code and sign in to it, at that Mac's own desktop.
3. Stay logged in at its desktop (automatic login keeps that true after a
   restart). Claude Code keeps its sign-in in the Keychain, which is only
   open while you are logged in there.

**On your Mac**, in a terminal, give your Mac a key the remote one accepts.
Use the remote Mac's user name, and its name or address on your network:

```sh
ls ~/.ssh/id_ed25519.pub || ssh-keygen -t ed25519   # make a key if you have none
ssh-copy-id user@mini.local                         # asks for that Mac's password, once
ssh user@mini.local true                            # should now ask for nothing
```

**Then tell HexCode about it**, in either of two ways:

- In the app: Settings (Cmd+,) or Cmd+N, then **+ add machine**, and give
  it a name and the host (`user@mini.local` above).
- Or in `~/.config/hexcode/config.json`, which the app reads again each
  time the new-session panel or the machines view opens:

  ```json
  {
    "machines": [{ "name": "mini", "host": "user@mini.local" }]
  }
  ```

  `name` is what the app calls the machine; `host` is whatever you would
  type after `ssh` (an alias from `~/.ssh/config` works too). Keep whatever
  else is in the file.

That is all. HexCode copies its own helper program to the remote Mac the
first time it is needed, and again by itself whenever the app has been
updated, so there is nothing to install or keep up to date there. Cmd+M
shows each machine, whether it can be reached, and if not, what to do.

If sessions on the remote Mac are to work in its Downloads, Documents or
Desktop folder without macOS asking on that Mac's screen, give
`~/.local/share/hexcode/hexcode-agent` Full Disk Access there, once
([how](docs/guide.md#sessions-on-other-machines)).

Ask Claude Code on a remote Mac to copy something and it is on your own
Mac's clipboard, ready to paste: what a command it runs there hands to
`pbcopy` is copied on that Mac as ever, and comes to this one as well (as
does what a program there copies through its terminal). Nothing else on
that Mac is watched, and nothing goes the other way. The session's label
says so whenever it happens, and "Remote clipboard" in the settings turns
it off ([more in the guide](docs/guide.md#copying-from-a-session-on-another-mac)).

## How it is built

- **Rust, fully native.** No Electron and no web view: one small program
  that starts at once.
- **Ghostty's terminal core.** What a program prints, and the keys and
  mouse events it is sent, go through
  [libghostty](https://ghostty.org), the core of the Ghostty terminal. The
  window and the drawing are HexCode's own.
- **Drawn on the GPU.** Every session is rendered with Metal (through
  [wgpu](https://wgpu.rs)) and the previews are the live sessions, not
  snapshots.
- **Claude Code's own hooks and status line.** Session status comes from
  Claude Code itself, not from reading the screen, and nothing is written
  to your Claude settings.
- **Its own agent for remote Macs.** The same program is copied over ssh
  and keeps each remote session running; the link resumes from the exact
  byte it had reached.
- **Signed and notarized.** Releases are signed with a Developer ID and
  notarized by Apple, and an update is installed only if it carries the
  same signature.
- Also: [winit](https://github.com/rust-windowing/winit) for the window,
  [cosmic-text](https://github.com/pop-os/cosmic-text) for text, and
  [portable-pty](https://crates.io/crates/portable-pty) for the terminals'
  processes.

## Keys

| Key | Action |
| --- | --- |
| Cmd+N | New session |
| Cmd+Shift+N | New session in the same folder, with the remembered options |
| Cmd+T | New shell |
| Cmd+W | Close the session |
| Cmd+J | Jump to the session that has waited longest |
| Cmd+1 … Cmd+9 | Show that session at full size |
| Cmd+D | One window, or two side by side |
| Cmd+O | Go round the full-size sessions and those in windows of their own |
| Cmd+Shift+O | Pop the session out into a window of its own, or back |
| Cmd+F | Find in the terminal and its scrollback |
| Cmd+R | Past conversations |
| Cmd+I | The session's options, to restart it with others |
| Cmd+P | Saved prompts |
| Cmd+M | Remote machines |
| Cmd+B | The project's files, and what has changed in it |
| Cmd+, | Settings |

## Documentation

- **[Guide](docs/guide.md)**: everything the app does, in detail.
- **[Building and developing](docs/development.md)**: how the parts work,
  and how releases are made.
- **[Changelog](changelog.txt)**: what changed in each release.
- **[Roadmap](docs/roadmap.md)**: what is planned.

## Building from source

You need a Mac with Apple silicon, [rustup](https://rustup.rs) (it fetches
the Rust that HexCode is built with) and Zig 0.15:

```sh
brew install zig@0.15
git clone https://github.com/RoyHP/hexcode.git
cd hexcode
cargo run --release
```

## Not built yet

- Text size from the keyboard, and the font and its size in the settings
  panel (both can be set in the settings file today).
- Clearing the screen and the scrollback (Cmd+K), and secure keyboard
  entry.
- Reopening a closed session, a quick switcher, and the git branch on a
  session's label.
- More than two windows at once, and remote machines running Linux.
- Pictures in the terminal, and ligatures.

The [roadmap](docs/roadmap.md) has more on each.

## License

HexCode is free to use, for anything, including your paid work. You may
read the code, change it and share it. You may not sell it, or turn it or a
modified version of it into a product or service that is charged for.

That is the [Apache License 2.0 with the Commons Clause](LICENSE). The
source is available, but because of that one restriction it is not "open
source" in the official sense. Copyright 2026 HexTech Systems LLC.

What others made that is in the app, and under which licences, is in
[THIRD-PARTY-PACKAGES.md](THIRD-PARTY-PACKAGES.md) and, for the terminal
themes and the About screen's tune, [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

HexCode is an independent project. It is not affiliated with Anthropic or
with the Ghostty project; Claude and Claude Code are trademarks of
Anthropic.
