<p align="center"><img src="docs/logo.png" width="112" alt="HexCode"></p>

<h1 align="center">HexCode</h1>

<p align="center"><b>Run many Claude Code sessions at once, and see at a glance which ones need you.</b></p>

HexCode is a free, native macOS app for working with several
[Claude Code](https://claude.com/claude-code) sessions side by side. One or
two are shown at full size; all the others stay live in a stack at the side,
glowing orange while they work and green when they are waiting for you.

![HexCode with four sessions in three projects](docs/screenshot.png)

<p align="center"><sub>The sessions in this picture are made up.</sub></p>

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
- **Shows who needs you.** A preview glows orange while Claude is working
  and green when it is waiting for you. Cmd+J jumps to the session that has
  waited longest.
- **Counts down the prompt cache.** The green glow shrinks as the
  conversation's cache runs out, so you can tell which session to answer
  first.
- **Runs sessions on other Macs.** Start a session on a Mac you reach over
  ssh, such as a Mac mini. It keeps working while your laptop sleeps or the
  app is shut, and picks up exactly where it was when you come back.
- **Remembers everything.** Quit and reopen, and your sessions are back in
  the same layout, each with its conversation.
- **Finds past conversations.** Browse earlier conversations by project,
  search them, and resume one with Enter.
- **Starts a session quickly.** Recent folders, your repositories, paths
  completed as you type, and Claude Code's options (model, effort,
  permission mode, worktree, remote control), remembered for next time.
- **Labels that say something.** Each session shows its title, how full its
  context window is, its model and effort, and its cost when it is not
  covered by your plan.
- **Saved prompts.** Keep the prompts you type often and drop one into any
  session.
- **A real terminal.** Shift+Enter, true colour, mouse support, and text
  selection all work as they do in Ghostty.

## How it is built

- **Rust, fully native.** No Electron and no web view: one small program
  that starts at once.
- **Ghostty's terminal core.** The terminal is
  [libghostty](https://ghostty.org), so Claude Code behaves exactly as it
  does in Ghostty.
- **Drawn on the GPU.** Every session is rendered with Metal (through
  [wgpu](https://wgpu.rs)) and the previews are the live sessions, not
  snapshots.
- **Claude Code's own hooks and status line.** Session status comes from
  Claude Code itself, not from reading the screen, and nothing is written
  to your Claude settings.
- **Its own agent for other Macs.** The same program is copied over ssh and
  keeps each remote session running; the link resumes from the exact byte
  it had reached.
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
| Cmd+T | New shell |
| Cmd+W | Close the session |
| Cmd+J | Jump to the session that has waited longest |
| Cmd+1 … Cmd+9 | Show that session at full size |
| Cmd+D | One window, or two side by side |
| Cmd+R | Past conversations |
| Cmd+P | Saved prompts |
| Cmd+M | Other machines |

## More

- **[Guide](docs/guide.md)**: everything the app does, in detail.
- **[Releases](https://github.com/RoyHP/hexcode/releases)**: every version,
  with what changed in it.

This repository holds the releases. The source is not published here yet.

## Not built yet

- Notifications and a Dock badge when a session starts waiting.
- Search in the scrollback (Cmd+F), and clickable links and file paths.

## License

HexCode is free to use, for anything, including your paid work. You may
read the code, change it and share it. You may not sell it, or turn it or a
modified version of it into a product or service that is charged for.

That is the [Apache License 2.0 with the Commons Clause](LICENSE). The
source is available, but because of that one restriction it is not "open
source" in the official sense. Copyright 2026 HexTech Systems LLC.

HexCode is an independent project. It is not affiliated with Anthropic or
with the Ghostty project; Claude and Claude Code are trademarks of
Anthropic.
