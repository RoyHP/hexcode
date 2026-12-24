# Roadmap

What is planned for HexCode and how far along it is. Nothing here is a
promise or has a date. What has shipped is in the
[changelog](../changelog.txt).

**Status:** *planned* (not started), *in progress* or *built* (with the
version it is meant for, not yet released), *done* (in the version named).

## The terminal

| | Feature | Status | Notes |
| --- | --- | --- | --- |
| T1 | Text size from the keyboard | planned | Cmd+plus, Cmd+minus, and Cmd+0 to go back. The size can be set in the config file today. |
| T2 | Drop a file or a screenshot on a session | done, in 0.5.1 | Types its path into the session, as other terminals do; Claude Code attaches a picture given that way. On a remote Mac the file is copied over first. |
| T3 | Click a file path to open it | done, in 0.5.1 | `src/main.rs`, `src/main.rs:42`, `~/notes.txt`: opened in your editor, at the line if there is one. Sessions on this Mac only: a path on another Mac is not a file here (but for a picture's: T12). |
| T4 | Typing with an input method | done, in 0.12.7 | Accents from a long press, and Chinese, Japanese and Korean input: the text being composed is shown underlined at the cursor, in sessions (not yet in the panels), and the system's candidate window opens by it. Emoji & Symbols, from the new Edit menu, and the system's dictation, from the microphone key, type into the focused session; a dictated new line is a space, never Return. (The Edit menu's own dictation is T13.) |
| T5 | Clear the screen and the scrollback | planned | Cmd+K. |
| T6 | Colour themes | done, in 0.11.1 | 354 dark themes since 0.11.2 built in, picked and previewed in the settings; nothing read from Ghostty. Light themes wait for the rest of the window to follow. |
| T7 | Secure keyboard entry | planned | Keep other apps from reading the keys while a password is typed. |
| T8 | Pictures pasted into sessions on remote Macs | done, in 0.15.1 | Cmd+V with a picture on the clipboard (a screenshot, "Copy Image" in a browser) sends it to the session's Mac and types its path there, as for a dropped file (T2), and Claude Code attaches it. Files copied in the Finder are pasted as if dropped, on any Mac. In a Claude session on this Mac, Cmd+V with a picture now has Claude Code read it, as Ctrl+V does. What is slow to come (copied on an iPhone) holds nothing up. |
| T9 | Stroke weight like Ghostty's | planned | The same font comes out a little lighter here: HexCode draws glyphs itself, Ghostty with the system's text renderer. |
| T10 | Pictures in the terminal | planned | The kitty graphics protocol. Low priority: Claude Code does not use it. |
| T11 | Ligatures | planned | Low priority. |
| T12 | Look at a picture a session names | done, in 0.14.1 | Click the path of a picture (`[image] /tmp/shots/before.png (478.1KB)`, or any path ending `.png`, `.jpg`, `.gif`, `.webp`, `.bmp`, `.tiff`, `.heic`) and it opens over the window, fitted to it; Left and Right step through the others named near it, Return opens it in Preview, Cmd+C copies it. Resting the pointer on the path shows a small preview. In a session on another Mac the picture is fetched over the session's own connection, only then, and kept in memory: up to 25 MB. No zooming yet. |
| T13 | Dictation of its own | done, in 0.14.1 | A microphone tag under the focused window, and a key (Cmd+L: tap, or hold and talk). The words show at the session's cursor as they are heard and are typed in on stopping; never Return. It uses the speech model that came with macOS 26, on the Mac: no sound or text leaves it, and sessions on other machines are dictated into the same way. Language and key in the settings. Needs macOS 26 or later. |
| T14 | Dictated paths, names and versions as they are typed | done, in 0.15.1 | "Tilde slash work" is `~/work`, "dash dash locked" is `--locked`, "K one" is the machine `k1`, and a project's name is written where it is said; a list of words of your own in the settings. Everything else is typed as it was heard, which goes before finding every name. English only, in plain code on the Mac. On spoken test sentences it gets a little over half of the technical words right where three in ten were before. Another speech model on the Mac would do better, in a noisy room most of all; none is planned yet. |

## The app

| | Feature | Status | Notes |
| --- | --- | --- | --- |
| A1 | Notifications and a Dock badge | done, in 0.6.1 | A notification when a session finishes or asks something while the app is not in front, and a count of them on the Dock icon. A click on one goes to that session. |
| A2 | Font and size in the settings panel | planned | They are in the config file today. |
| A3 | Reopen a closed session | planned | Cmd+Shift+T. Closing a session ends it for good today. |
| A4 | Quick switcher | planned | Type a few letters of a project or a title to go to that session. |
| A5 | Git branch on a session's label | planned | To tell worktrees and branches apart. (The panel with a project's changes has it: A15.) |
| A6 | Linux machines | planned | The agent that keeps remote sessions running is built for Apple silicon Macs only. |
| A7 | More than two windows at once | planned | A grid of four, say. |
| A8 | A German Shepherd form for the pet | done, in 0.5.2; drawn anew and chosen from pictures in 0.5.4; lines of its own in 0.6.1 | The settings show the pet's two looks, moving, to choose from: Pixel, and a small German Shepherd with everything Pixel does and its own things to say. |
| A9 | A session not on the Claude plan cannot be missed | done, in 0.6.2 | A session billed per token (an API key, a cloud provider), on paid credits or not signed in says so above its terminal and on its preview. Typing into one billed per token is held back until you say to go on. |
| A10 | What a session on another Mac copies is on this Mac's clipboard | done, in 0.6.3 | Ask Claude Code on another Mac to copy something and it can be pasted here: what a command it runs there hands to `pbcopy` comes across, one way, and nothing else on that Mac is watched. The session's label says when it happens, and "Remote clipboard" in the settings turns it off. |
| A11 | Change a session's options without losing it | done, in 0.7.1 | Cmd+I restarts the focused session's Claude Code with another auto-compact window, model, effort, permission mode or remote control, on the same conversation and in the same place; a past conversation can be resumed with options of its own. |
| A12 | The size of the window beside how full it is | done, in 0.7.1 and 0.7.2 | A session's label says what its percentage is of ("37%·500k", which said "37% of 500k" until 0.8.2): exactly where it is known, as a marked estimate where it has to be worked out, and not at all until then. From 0.7.2 it is read from where Claude Code takes it (the variable, the flag, the settings files) and said at once, and worked out only where nothing is set. |
| A13 | A session in a window of its own | done, in 0.8.1 and 0.8.2 | Cmd+Shift+O, or a button under a preview's close button (since 0.8.2; in 0.8.1 it was in the full-size session's corner), takes it out of the app's window into a small one of its own, for another display: just that session, with one bar across the top for its status and the prompt cache's countdown. It stays greyed in the stack and comes back when its window is closed. Find and the session's options work in that window since 0.8.2. Which sessions were out is not remembered across a restart, and is not meant to be. |
| A14 | Start a session from another session | done, in 0.9.1 | Ask a session reached through Claude Remote to start one more, on its Mac or another of yours, new or on a past conversation: `hexcode-agent start`, with a skill that tells a session how. Such a session has remote control on and skips permission prompts, has the asking session's model and effort unless others are named, and is in HexCode's stack the next time the app looks at that machine. |
| A15 | One connection to each other Mac | done, in 0.15.1 | All sessions on another Mac, and what goes with them, share one ssh connection to it: another session there starts in a fraction of the time, and there is one connection to lose and get back. A session whose output floods does not hold up typing in the others. |
| A16 | A project's files, and what has changed in it | done, in 0.15.1 | Cmd+B, or a tag under the focused window that counts the changes: the files that are staged, changed and new, with their diffs, and all files as a tree, for the project of any open session, on another Mac too. Only for looking: nothing in it changes anything. |
| A17 | Mail and tickets, and from there into a session | done, in 0.17.1 | Adjutant: a window of its own, off until switched on, with what is asked for in Gmail and ClickUp, a prompt drafted for each and put into a session on any Mac, unsent. Mail is read and not answered from there, and it looks only while HexCode is open. Other mail and ticket systems are not planned yet. |

## Decided against

- **Queueing a prompt for when a session finishes.** Claude Code does this
  itself: what is typed while it works is sent when the turn ends.
