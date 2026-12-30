# Using HexCode

Everything the app does, in detail. For the short version see the
[README](../README.md); for building and how it works inside, see
[development.md](development.md).

## The stack

One session (or two, side by side) is shown at full size. Every session,
those included, has a live preview in a stack at the
side. The stack is grouped by project: each directory with sessions open
has a heading, with its sessions under it (a session in one of Claude Code's
worktrees belongs to the project the worktree was made in). The star before
a heading makes that project a favorite: click it and it fills in gold, and
the project is offered first whenever you start a session; click it again
to take it off the list. A directory is one project however it is written:
`~/Work/app` and `~/work/app` have one heading and one star, on this Mac and
on another, unless they are on a disk that tells capitals apart. Within that the
stack keeps the order things were opened in, so a session is always where
you left it; drag a preview up or down to move it, and past another project
to move its whole project.

Projects on this Mac come first. After them each other Mac that has
sessions open has a section of its own, in the order the machines are
listed in the machines view (Cmd+M). A section starts with a line for the
machine: its name on a chip, a thin rule, the delay to it (`28 ms`), how many
sessions it has (`3 sessions`, or just `3` on every such line where the stack is
too narrow for the words on one of them) and a **+** that opens the
new-session panel with that machine already chosen. The delay is how long a
key you type there takes to reach that Mac and be answered, before Claude Code has
done anything with it. It is measured every five seconds while the window can
be seen, once for each machine: its sessions share a connection (of any that have one
of their own, the longest is said). It is amber from 50 ms on, where typing begins to
feel slow. While the connection is down there is none. The chip is blue, and
amber while a connection to the machine is down: while one of its previews
carries the sign for no connection, that is, and not while a new session
there is only being connected to. Where the stack is narrower still, or
the text very large, the delay goes first, then the name is cut short with an
ellipsis, then the count goes, and last the **+**: something of the name is always there.
Under the line are that machine's projects, each with its heading as on
this Mac. A machine that has been given another name in the settings is
the same machine, and its open sessions are called by the new name: what
tells one machine from another is where it is reached (its `host`), so if
two machines swap names, or an old name is given to another Mac, each
session stays with the Mac it runs on. A machine that is no longer in the
settings at all keeps its section while it has sessions open, after the
sections of the machines that are; its line has no **+**, and its projects
no star, since there is no saved machine for either to mean.

A new session goes into its machine's section: under its project's heading
if the project is open, and otherwise as a new project at the end of the
section (at the end of this Mac's projects, for one here). A project is
dragged within its own section, or among this Mac's projects, and never
into another machine's: the preview you hold goes no further than its
section does (and waits at the edge of the stack if you scroll its section
out of sight). The sections themselves are not dragged; a machine's goes
when its last session is closed. A stack saved by an earlier version is
sorted into sections when it is opened, each project keeping its place
among those of its machine.

A blue card behind a preview and its title marks a session that is on
screen (brightest for the window that has the keyboard), and each preview
says what its session needs:

- **Awaiting input** (Claude finished, or is asking a question): a pulsing
  green aura. The aura is a countdown to the moment
  the conversation's prompt cache expires — it retracts clockwise around the
  tile's edge and is gone when the cache is. Claude Code reports the real
  expiry time (an hour on a Claude subscription, five minutes on API
  billing); five minutes is assumed until it has.
- **Working**: an orange aura.
- **Idle**: dimmed.

A session that has finished, or asked something, while you did not have it
open is **unread**: a white dot sits on the corner of its preview and its
title is white. Open it (in either pane, or in a window of its own) and the
dot is gone; so it is when the session goes back to work. It stays when the
green aura runs out, and when the app is started again: it is there for as
long as you have not looked, and Cmd+J goes to those first. A session counts as open while its window has
the keyboard, so what ends in front while you are in another app is unread
until you are back.

A session's own turn can end while subagents it started are still running
in the background. While a session has subagents running, its preview
carries a small orange marker in its bottom-left corner with their number
(`2 agents`; on a shrunken preview the number alone, then a dot), and the number is said
after the title above a full-size window where there is room. If the session is
awaiting input meanwhile, its green aura is dimmer and steady and the
preview's edge is orange: you can type to it, but it will carry on by
itself when the subagents report, and Cmd+J goes to it only when no other
session is waiting. (Not so while a subagent is asking you for permission:
that is a question for you, and nothing is dimmed or put last.)

The number is as good as what Claude Code reports. It follows each
subagent's start and stop, and is put right at the end of each of the
session's turns, when Claude Code lists what is still running. A subagent
with no word of it for fifteen minutes is forgotten until it is heard from
again, whether it ended unreported or is only busy with one long step.
When Escape interrupts a turn, the subagents the turn was waiting for end
with it, so each is counted again only once it does something. A session
on another Mac that was started before this version does not say when its
subagents start and stop: its number is known only from the end of each
turn, until the session is restarted.

Clicking a preview shows that session at full size, in place of the focused
window; nothing in the stack moves. Hovering a preview shows two buttons in its top right corner: a close button
and, under it (beside it on a low preview), one that takes the session out
into a window of its own (see [A session in a window of its
own](#a-session-in-a-window-of-its-own)). The close button takes two
presses: the first turns it red and puts "close?" beside it, and a second,
within three seconds (a quick double click will do), ends the session. A
flurry of clicks closes only one session, and a key, a click elsewhere or moving off
the preview puts the button back. (Cmd+W closes the focused session with
one press, as before.) Both buttons act when the press is let go on them; a
press that moves is a drag of the preview. On a small preview they are
smaller, and on the very smallest only the close button is there. A
full-size window has no buttons of its own. A session that ends cleanly closes
its tile; one that fails stays on screen with its last output until you
press a key.

Previews never lie over one another. When there are more sessions than the
stack has room for, it makes room in three steps:

1. The previews get smaller, all together, down to about half size.
2. They go two to a row: each project's sessions side by side under its
   heading, and two projects with one session each side by side as well, if one
   comes right after the other (on the same Mac). The order stays as it was, read left
   to right and then down. A heading that shares its row has only the name; point at it
   for the star and the **+** button. (In a narrow window, or with very large
   letters, each project keeps a row of its own.)
   Dragging, Cmd+1 … Cmd+9 and Cmd+J all follow that order, from the top
   of the stack down through each machine's section. Labels are
   shorter here: the title is cut, and the context meter stays.
3. The stack scrolls, with two fingers or the mouse wheel while the pointer
   is over it. The **+** button stays at the foot.

A scrolled stack follows you: whichever session becomes active, by a click
or a shortcut, is brought into view, and a preview dragged to the top or
bottom edge takes the stack along, as far as the first and the last place
it can go (those of its own section) and no further; let go, it is
brought into view where it has come to rest. Sessions that are waiting for you or
working are never lost out of sight: a small marker at that edge counts them
(`↓ 2 waiting · 1 working`, or just the numbers in green and orange where
the stack is narrow), and a click on it scrolls to the nearest, the waiting
ones first. (A session on another Mac whose connection is down is not
counted until it is back: see
[Sessions on other machines](#sessions-on-other-machines).)

## Notifications

While HexCode is not the app in front, a session that begins to wait for
you is told of with a notification: one that has finished its work
("Finished, and waiting for you."), or one that has stopped to ask you
something (whether it may use a tool, a question, a plan to look at). The
notification is headed with the session's name, the Mac it is on if that is
not this one, and the conversation's title. The Dock icon counts the
sessions that wait and that you have not yet come back to.

A click on a notification brings HexCode to the front with that session
shown. Coming back to HexCode in any way clears the count and takes the
notifications away. So does a session going on without you (answered from
your phone with Remote Control, say): its notification goes, and it is
counted no more. A session whose turn has ended while its subagents work on
is not waiting for you yet, and is told of when they are done; one whose
turn ended on an error says so. Nothing is told of while HexCode is in
front with its window in use: there the green glow says it. Nor of what a
session did before the app was opened: only of what happens while it runs.

While sessions wait that you have been told of and have not come back to,
an update that is ready is not put in (see [Updates](#updates)): it would
take their notifications away. It goes in once you have been back.

macOS asks once whether HexCode may send notifications. How they are shown
(banners or none, the count on the Dock icon) is yours to set in System
Settings > Notifications > HexCode; HexCode asks for no sound.
"Notifications" in the settings (Cmd+,) turns all of it off. Quitting
HexCode takes its notifications and the count away.

## The pet

Pixel, a small pixel creature, lives above the stack, just over the first
project's heading. Mostly it stands there and breathes. Now and then it
blinks, looks around, takes a few steps along the column, sits down or
yawns. It cheers when a session finishes, and it works alongside sessions
that are working. If nobody touches the app for a few minutes (sooner late
at night), it naps. It wakes when you come back or click it. Click it and it
does something: it is pleased, hops, waves or dances; click it many times
quickly and it gets dizzy. Until Christmas is over (from November to 6 January) it
wears a red hat, unless the winter theme is off in the settings; and from 1 to 15 February it is dressed up for
Valentine's (see [Valentine's](#valentines)).

Now and then (every one to ten minutes) it says a short line in a
small bubble above it, in the title bar, where it covers nothing. It walks a few steps now and then. A line stays up for thirty seconds; a click on the
bubble or on the pet makes it go. It never needs anything and never asks for anything. It carries on while
the app is not the one in use, as long as the window can be seen, and stops while it is covered or minimized, and while a panel is open over it. "Pet" in the settings
turns it off. Its moods are kept in `pet.json` beside the list of open
sessions.

It has two looks, shown side by side in the settings (Cmd+,), each going
through a round of what it does: Pixel, and Cosmo, a small black and tan
German Shepherd that faces you as Pixel does, ears up, with its tail at its
side.
A click on one chooses it, as does Enter with it selected (the left and
right arrows go from one to the other); the one chosen has a green frame
and a tick. It is the same pet underneath. It does all the same things at
the same moments, keeps its moods and its place when you switch, and wears
the red hat in the same months. What it says is its own, though: as a
German Shepherd it keeps watch over the corner, counts the sessions as its
flock, thinks about sticks, and now and then just barks.

## Valentine's

From 1 to 15 February, by the Mac's own calendar, the window is dressed up for Valentine's. "Valentine's theme"
under "Seasons" in the settings (`valentine` in the file, on to begin with) turns all of it on and off; the row is there from
the first of February on that you have the app, and stays. "Look" (`valentine_look`) is how it is dressed up:

- "paper hearts" (`hearts`): hearts of folded paper on a string along the top, where the winter's lights would hang, a
  few of them aglow; and a flower box under the session's window that gets a rose a day. The pet has two hearts on springs on its head.
- "climbing roses" (`roses`): a rose that climbs along the top and down both sides, a piece further each day, with some of its
  petals along the bottom. The pet wears a crown of roses.

All the roses are open on the 14th, when the pet has wings too, and on the 15th their petals are on the ground. In
both looks a few petals drift down behind the windows for a minute or so in every five (and hang still while the Mac is in Low Power Mode). With another look chosen the
window behind the settings shows it at once. A look the file names that this version does not know is the paper hearts.

Every five to ten minutes or so somebody calls: Cupid (see below), a pair of lovebirds that land on the edge of a session's window, two hedgehogs hand in hand, a
pigeon with a letter in its beak, two swans, a heart balloon, or a bee that flies a heart in the air and brings the pet a
flower. They come one at a time, with half a minute to a minute between them. Nothing of all this is ever over the line you type at, over a question Claude is
asking or over anything there is to click or read there and then: whoever passes there passes behind it, and what stands or hangs is where nothing else is. Nobody
sets out while you type, or while Claude asks something; the last who would have comes after, if that is not too long. The lovebirds fly off when the pointer comes near.

Cupid flies across the window every half an hour to an hour. Two times in five he is your own pet, in a wig and wings: its place is empty
while it flies, and it is back after with a word about it. (With the pet put away it never is.) On about every second flight he lets
something go, a letter on his arrow or a heart-shaped box; click him and he lets it go there and then, once a flight. The
pigeon puts its letter down on every second visit. Click the balloon and it bursts, and the bag on its string comes down.

What is let go does as one of the winter's presents does (see [Configuration](#configuration)), but that up to five can be there at once: it floats or lands, keeps off the same things and off the flower box, and is
gone after thirty-two minutes if nobody opens it. Click it and out comes what is in it, with its name: one of ten candy
hearts in a letter, one of eight chocolates in a box, one of ten things from the baker's in the bag. One you have not had yet
is more likely than one you have, and two of each kind are seldom seen. All you have had is kept
under "Achievements" in the settings, for each year by itself, thirty in all: most of it can be had in one season, all of it only with luck.

On the 14th Cupid comes every ten minutes, always with something, and mostly on a cloud drawn by two doves. And your pet has made you a
valentine ("Pixel's valentine", or "Cosmo's"): it is given once a year, some seconds after you first look at the window from the 14th on. Left unopened it is offered again the next day, until the
21st, though all the rest is over with the 15th. On the 15th everything is at half price: there are two things in whatever you open,
the first time with the half-price cookie, and the first parcel of that day is there within ten minutes of your looking.

While the app runs in those days its icon in the Dock has Cupid's arrow through it: "Dock arrow" (`dock_arrow`, on to
begin with) takes it out. The pet has more to say then, about a line in five.

## Labels

Each session is labelled with its folder and, once Claude has given the
conversation a title (after the first prompt, or with `/rename`), that title
too. In the stack the folder is said once, in the project's heading, and
each preview has its title under it (after the worktree's name, or `shell`,
where that applies). Claude sessions also show a status line: how full the context window
is (amber from 70%, red from 90%) and, above a full-size window, the model
and effort. In the stack that is said on the preview itself, in a small
badge in its bottom right corner, with "RC" before it while remote control
is on, so that the line under the preview is the title's alone; a preview
too small for a badge that would say all of it keeps them at the end of
its line, as before. The preview of a session on another machine can
also have that machine's name in its bottom-left corner (see
[Sessions on other machines](#sessions-on-other-machines)). The
percentage is of the session's auto-compact window, the
point at which Claude Code compacts the conversation by itself, and where
that window is known it is said too: "37%·500k". It is known at once
wherever a number is set for it, read from where Claude Code itself takes
it, on the Mac where the session runs: the `CLAUDE_CODE_AUTO_COMPACT_WINDOW`
variable, a number for "Auto-compact" when the session was started (see
[Session options](#session-options)), or Claude Code's settings files (the
managed one, the project's, then yours, where `/autocompact` saves the
window for a model; a model's own entry counts before a file's general
one). A change there, `/autocompact` in the session included, shows within
a few seconds. With auto-compact turned off the percentage is of the
model's whole window, and that is said. Where nothing is set, Claude Code
uses a window of its own choosing for the model, which is written nowhere:
that one is worked out from what Claude Code reports as the conversation
grows, and said once that pins it down, as an estimate with a mark
("of ~400k") that is within two percent. Until then the percentage stands
alone. What is read is checked against the same reports: a number that is
set but that the session plainly does not go by (a setting Claude Code
resolves in a way the app cannot see, such as a model's short name in a
settings file) is not said, the worked-out one takes its place, and the log
notes it once. A session that is doing nothing is not checked until it
next reports. Where a label is short of
room the effort goes first, then the model, then the window; under a
preview the window is said only where the title keeps room. Two marks appear only when they apply:

- **RC** in green while remote control is on, however it was turned on
  (with the session, with `/remote-control` or `/rc`, or by Claude Code
  itself, from a setting or when it reconnects), and gone again when it is
  disconnected. Turned on later, it shows within a few seconds, or at the
  latest with the session's next prompt or tool. (With Claude Code before
  2.1.199, only remote control started with the session, or switched on
  with a notice in the conversation, is seen.)
- **The cost so far on a red chip** when the session is not covered by a
  subscription plan: `credits` when a subscription has run into paid usage
  credits, `API` when it is billed per token (an API key or a cloud
  provider). A session within its plan shows no cost at all. A session
  nobody is signed in to says `not signed in` on an amber chip.

A session in any of those states says so in larger letters too: see
[Billing](#billing).

## Billing

Claude Code can end up paying for a session in a way you did not mean. A
Mac whose subscription login has ended falls back on an API key if it finds
one. And an API key in a session's environment (`ANTHROPIC_API_KEY`) is
used in place of the subscription once you have told Claude Code that it
may use it. Either way every token is then billed. So a session that is
not within your Claude plan is marked where it cannot be missed:

- **Billed per token** (an API key, a key fetched by a helper, or a cloud
  provider such as Bedrock or Vertex): a red band across the top of its
  preview in the stack, `billed per token`, and a red line above its
  terminal: `Billed per token: this session is using an API key, not your
  Claude plan.`
- **On paid credits** (a subscription past its plan's limits): the same in
  violet, `on paid credits`, and above the terminal `On paid credits: this
  session is past your plan's limits. If credits are off for the account,
  it will not answer until the limits reset.` With usage credits switched
  on for the account the session carries on and they are spent; with them
  switched off it spends nothing and stops answering until a limit resets.
- **Not signed in**: the same in amber, `not signed in`, and above the
  terminal `Not signed in: run /login in this session.`
- **Not on your plan, it seems**: in red, `not on your plan?`, and above
  the terminal `This session does not seem to be on your Claude plan: it
  may be billed per token.` This is a guess, made when Claude Code could
  not be asked how it is signed in (see below), and it is worded as one.

For a session on another Mac the line names the Mac (`Billed per token on
mini: …`). A narrow window or a small preview says it in fewer words, and
a preview too small for any has the band alone, in its colour. The line
has a row of the window to itself (two where it takes two lines): the
terminal is that much shorter while the line is there, so nothing the
program draws is under it. The chip in the session's label, with the cost,
is there as before.

**Typing into a session billed per token is held back.** Over the middle
of its window is a box that says so, and nothing you do there reaches the
program: not keys, not text from an input method, not a paste, not a
dropped file's path, not a saved prompt, not a click or the wheel that the
program would have been told of. Two keys do pass, Escape and Ctrl+C, so
that work already under way there can always be stopped. (Shortcuts with
Cmd work as ever: other sessions, closing this one, the settings, find.
Text can be selected and copied, links opened, and the wheel scrolls the
terminal's own scrollback.) The box's edge lights up when something was
held back, so that it is plain why nothing happened. To go on, press
**Cmd+Return** or click **Type here anyway**: a key pressed by itself
never does it, so it cannot happen to someone typing without looking.

Saying so is for that session, for as long as it stays billed per token.
If it goes back to the plan and is later billed per token again, you are
asked again; so you are after HexCode restarts. Only a session that Claude
Code itself says is billed per token is held back. One on paid credits,
one not signed in and one that only seems to be off the plan are marked
and nothing more: credits may be switched on to be used, `/login` has to
be typed, and a guess may be wrong. "Billing check" in the settings
(Cmd+,) turns the holding back off, for someone who means to use an API
key; the marks stay.

What is held back is what goes through HexCode. A session with Remote
Control on can still be sent things from claude.ai or the phone app:
those go to Claude Code directly, and HexCode neither sees nor stops them.

How HexCode knows: it asks Claude Code how it is signed in (`claude auth
status`), from inside the session, so with the session's own environment,
when the session starts and every three minutes after that. Of the answer
only the kind of sign-in is passed on, never the account. That is put
together with what Claude Code reports with each answer, of which the
usage of a subscription (the figures of [Plan usage](#plan-usage)) is the
part that tells:

- Signed in with a subscription: on the plan. Whether it is within the
  plan or on credits Claude Code does not say; that is worked out from
  its reports, and so known only once the session has had an answer.
- An API key or a cloud provider, in a session that was signed in with a
  subscription earlier: billed per token. It changed part way, and what
  its reports still show of the subscription is old.
- An API key or a cloud provider from the start: billed per token, until
  a report shows a subscription's usage. Then the session is on the plan
  after all, and stays so.
- An API key in the environment that you have told Claude Code not to
  use: nothing is said about it. Claude Code reports such a key whether
  or not it uses it, and keeps a note of the keys you declined; HexCode
  reads that note, so a key you keep about for other tools brings no
  warning. Until the session has had an answer that shows the
  subscription, nothing is known of it and nothing is marked.
- Nobody signed in: that, if Claude Code says so outright.

If Claude Code cannot be asked (the `claude` program is not found where
the session would find it, or it does not answer within two seconds), all
there is to go on is the reports, as it was before any of this: a session
with no sign of a subscription in them is then marked as seeming not to
be on the plan, after its first answer, and is never held back. That is
also how it is for a session on another Mac started by an older version of
HexCode, until this version has joined it.

## Plan usage

At the right of the title bar, just left of the version, is how much of
your Claude subscription is used: `5h 20% · week 52%` is a fifth of the
five-hour limit and about half of the weekly one. Every Mac with sessions
has figures of its own, as it may be signed in to another account, so you
can see a remote Mac's usage without logging in to it:
`this Mac 5h 20% · week 52%    mini 5h 3% · week 71%`. A limit is amber
from 80% and red from 95%. Point at a Mac's figures to see when each limit
resets. In a narrow window the wording gets shorter (`5h 20 · wk 52`) and
there may be no room to say when the limits reset; in a narrower one, Macs
are left out and counted (`+1`).

If another Mac is signed in to the same Claude plan as this one, say so
in the settings (Cmd+,): each machine there is on "its own plan" until
you click that, or press Enter on it, to make it "this Mac's plan". The
usage is then shown once for both, `this Mac / mini 5h 20% · week 52%`,
and is the newest figure heard from either: a Mac you have not used for
a while no longer shows the plan as it was when you last did. A Mac on
an account of its own is left as it is, and keeps its own figures.

What the figures are, and are not:

- They are what Claude Code reports to its status line, which it does only
  for a Claude subscription. With an API key or a cloud provider there are
  none, and nothing is shown.
- They are as fresh as the last reply any session on that Mac received.
  Claude Code learns them with each answer: there are none until a session
  has had its first, and they stand still while every session on the Mac is
  idle.
- A Mac whose sessions have stopped reporting (they were closed, or the Mac
  is out of reach) keeps its figures, dimmed after two minutes, until each
  limit's reset time passes.
- On a remote Mac, the sessions must have been started by a version of
  HexCode that shows these figures. They come from a helper installed with
  the agent, and sessions already running keep the helper they started
  with.
- There is no figure for each model, because Claude Code does not report
  one. Whatever other limit it does report is shown beside these two, such
  as `spend 3%` for a monthly spend limit.
- One account for each Mac is assumed.

## The window

The strip along the top is the window's title bar: drag it to move the
window, and double-click an empty part of it to make the window fill the
screen (again to go back), as in other apps. If you chose **Minimize** or
**Do Nothing** for a title bar's double click in System Settings, it does
that instead.

The window opens where it was last and at the size it had, after an update
as after a quit. One that filled its screen from a double click on the title
bar does so again, and goes back to the window it was before on the next. If
the screen it was on is not there, or is not the size it was, the window
keeps its size (no larger than the main screen) and opens in the middle of
the main screen; its usual place is not forgotten for that unless you move
or resize it there. A window in full screen (the green button) comes back
as the ordinary window it was before. Its place is kept in
`~/.config/hexcode/window.json`; remove that file to start from the first
size again.

**HexCode > About HexCode** in the menu bar opens a small window with the
version, the credits and a tune, "Unreal Superhero 3" by Rez & Kenët (click
its credit for its page). The tunnel behind them is the tune itself: a lit
hexagon is a note, and it is heard where the bright ring is. **M**, or the
loudspeaker in the corner, turns the tune off and on, which is remembered. It
gives way by itself to a dictation and to a video with its sound on, and
stops when the window is closed or cannot be seen. **Esc** or **Cmd+W** closes
the window. With **Reduce motion** on in System Settings the picture stands
still, with all of its words there to be read.

## A session in a window of its own

A session can be taken out of the app's window into a small window of its
own on the desktop: to put on another display, say, a narrow upright one
beside a laptop. Point at the session's preview in the stack: under its
close button is a button that pops the session out (or press Cmd+Shift+O
for the focused one). The new window opens beside the app's, on
the same display. Drag it where you want it; double-click its top to make
it fill the screen, or use the green button for full screen.

That window shows just the one session. Along its top is one bar in the
colour its preview glows in, orange while Claude works and green while it
waits for you, drawing back as the prompt cache runs out. Under the bar are
the session's title and its label, as in the app's window, and how many
other sessions are waiting. At the bottom is "prompts ⌘P", which works
there and lays itself out to the window however narrow it is. Typing,
pasting, selecting, links and dropped files all go to that session, and
search (Cmd+F, Cmd+G, Cmd+E), the session's options (Cmd+I, or the
"options ⌘I" tag beside the prompts) and dictation (Cmd+L, or the
"dictate ⌘L" tag after those; see [Dictation](#dictation)) work there as
in the app's window, each window with a find bar of its own. There is no snow there, and no
pet.

While a session is out it keeps its place in the stack, greyed, with its
label and glow still live. Click it there, or press its Cmd+number, to go
to its window; the button under its close button brings it back. (Coming
from its window, the first click on that preview only brings the app's
window forward, so that the buttons can show.) Its close button in the
stack ends the session, with two presses as always.
Cmd+J passes it by while its window can be seen, and Cmd+O goes round the
full-size sessions and then the windows of their own. If every session is
out, the app's window says so.

Closing the window brings the session back into the app's window: the red
button, Cmd+W, or Cmd+Shift+O again. None of them ends the session, and
Cmd+W there never does, even pressed twice. Other keys pressed in such a
window act in the app's window, which comes forward: Cmd+N, Cmd+M, Cmd+R,
Cmd+, Cmd+D, Cmd+J and Cmd+1 … 9; Cmd+T and Cmd+Shift+N start the new
session in that session's folder, and Cmd+B shows the
[changes](#a-projects-files-and-changes) of its project.

Several sessions can be out at once. Which were out, and where their
windows stood, is not remembered when the app quits: they come back in the
app's window. So that this does not happen under you, an update does not
restart the app by itself while a session is out (see [Updates](#updates)).

## Starting sessions

The **+** button under the stack (or Cmd+N) opens the new-session panel:

- **Machine**: your Mac ("This Mac") or a saved machine. "+ add machine" saves another
  (a name, and what you would give `ssh`).
- **Directory**: type a path, or type a few letters to search the lists
  below and press Enter to take the best match. A path is completed as you
  type it: the folders inside the one typed so far that go with the letters
  after it are listed under the field (those starting that way first, then
  those with it anywhere in the name, in either case), and the first is
  suggested faintly after the cursor. The right arrow takes the suggestion,
  and you carry on typing inside it. Tab completes as a shell does: as far
  as the names that start this way agree, and then the suggestion. The
  others can be clicked, or reached with the down arrow. Enter on a path
  typed part of the way starts in the folder that is marked, which is one
  whose name begins with what you typed; if no name begins that way, Enter
  moves to the first that contains it and a second Enter starts there.
  Folders whose names begin with a dot are offered once you type the dot. On
  another machine it is that machine which is asked what is in the folder, so
  the names may take a moment, and a path is always used as typed. Where
  none of them goes with what you have typed, the line under the field stays
  empty until you press Tab. Where there are none at all it says why: the
  machine is still being asked, or could not be; there is no such folder, or
  no folder in it; or it may not be looked into. The last is so of Desktop,
  Documents and Downloads on most Macs: macOS keeps them from what comes over
  ssh. Type the rest of the path yourself, or let them be read: on that Mac,
  System Settings > General > Sharing > Remote Login (the ⓘ) > "Allow full
  disk access for remote users". (A session started in one of them is another
  matter: see [Sessions on other machines](#sessions-on-other-machines).)
- **Favorites**, in gold: the projects you have starred in the stack (or
  listed in Settings), whichever machine they are on. One on another
  machine has that machine's name before it, and choosing it switches to
  that machine. At most nine are shown; type a few letters to find the
  rest.
- **Recent** directories, and a grid of the repositories inside your usual
  parent folders. Click one to choose it.
- **Options**, each mapping to a `claude` flag: remote control, skipping
  permission prompts, a new git worktree, permission mode, model, effort,
  and "Auto-compact" (how
  full the conversation may get before Claude Code compacts it by itself:
  its own choice, `auto`, or a number of tokens from 100k up, passed as
  `--autocompact`). None is switched on to
  begin with. Choices are remembered in
  `~/.config/hexcode/launcher.json`, and sessions opened without the panel
  (at launch, or with Cmd+Shift+N) use them too.
- **Conversation**, under the directory: the folder's past conversations on
  the chosen machine, newest first, each with its name, the worktree it ran
  in if any, "open" if a session has it open now, and how long ago it was
  last used. The list follows the directory: a folder picked from the lists
  is shown at once, and one being typed once you pause (a moment longer on
  another machine, which is asked for it). The first row, "New
  conversation", is marked to begin with, so Enter starts a new one. The
  second, "Continue the last one", takes up the folder's most recent
  conversation (on this Mac, if a session already has that one open, you
  are taken to that session instead). Down from the directory field goes
  into the list (after any completions); the arrows and the mouse wheel
  move through it, typing narrows it down, Space marks a row, Enter or a
  double click starts the row, and Tab leaves it. The button then says
  "Resume session" and resumes the conversation with the options chosen in
  the panel (a new worktree is not among them: a conversation is resumed
  where it ran), or "Go to session" if it is open already. Which row was
  marked is not remembered: the panel always opens on "New conversation",
  and sessions opened without the panel (at launch, or with Cmd+Shift+N)
  always start a new conversation.

Starting the app brings back the sessions of the last run. From a terminal,
`hexcode [DIR]...` also opens one Claude Code session per directory given. With neither, no session is started unasked: the
new-session panel opens, at the current directory or, when the app was
opened from the Dock, at the project most recently used. It stays until the
first session is open.
`hexcode --help` lists the other options.

## Sessions survive the app

Sessions survive the app: quit and start it again and the same sessions are
back, in the same layout. A session on another machine never stopped (its
agent kept it running) and is rejoined with its screen as it was (on a
machine given another `host` in the settings since, under the same name, it
is looked for at the new one; if both its name and its `host` were changed,
or it was removed, the session is looked for where it was started); a local
Claude session resumes its conversation (`claude --resume`); a shell reopens
in its directory. The list is kept in `~/.config/hexcode/sessions.json` and
is rewritten as sessions come and go, so a crash loses nothing either.
If a conversation cannot be resumed, the session starts afresh in the same
folder with the same options; if its folder is not there (a disk not plugged
in, a removed worktree), a notice takes its place and the session is tried
again next time unless you close the notice. A Claude session whose program
ended in a failure stays on screen with its last output (Enter or Escape
closes it); until it is closed it is remembered, and resumed next time.
`hexcode --fresh` starts clean instead, ending the remembered sessions that
are still running on other machines. Closing a session (Cmd+W) ends it for
good. If two copies of the app run at once, only the first remembers
sessions.

## Past conversations

A project's heading does two things. The **+** at its end starts another
Claude session in that project, with the remembered options. (The **+** on
a machine's line, over its projects, opens the new-session panel on that
machine instead, for a session in any folder there.) The project's name
opens its **past conversations** (the ones Claude Code keeps, whoever
started them): title, the worktree if it ran in one, and how long ago, most
recent first. Type to search, Enter resumes the one chosen as a new session
under that heading, and one that is already open is shown rather than opened
twice. Cmd+R (or the "history" tag) opens the same panel on the list of
projects with conversations, on your Mac or, with Tab, on a saved machine
(those whose directory still exists, leaving out temporary folders); a
project there leads to its conversations. Of a large transcript only the
two ends are read, so a long history lists at once. A conversation nobody
named goes by the first thing asked in it, and a worktree's conversation is
offered only while the worktree is still there to resume in.

Enter resumes a conversation with the remembered options. Cmd+Return, or a
click on "options" at the end of its row, opens its
[session options](#session-options) first, to resume it with others.

## Session options

Claude Code takes its options when it starts: how full the conversation may
get before it is compacted, the model, the effort, the permission mode,
remote control. To change them for a conversation that is already going,
it has to be started again with them, and that is what this panel does.
Cmd+I, or the "options" tag above the active window, opens it for the
focused Claude session (a shell has none), showing what that session was
started with: remote control, skipping permission prompts, permission mode,
model, effort and "Auto-compact". Change what you like and press
**Restart**: Claude Code is ended in that session and started again with
the new options, resuming the same conversation, in the same place, with
the same title. What you choose is for that session only. It is remembered
with the session, so it comes back that way next time, and what new
sessions start with (the choices of the new-session panel) stays as it is.
Arguments the panel has no row for are passed on as they were.

A restart stops whatever Claude Code is doing. If the session is working,
has subagents running or has a question open, the panel says so and the
button reads **Stop and restart**. If nothing was changed the button does
nothing. A session in which nothing has been asked yet has no conversation
to resume and simply starts afresh. While it restarts, its label says so
and what you type is not taken.

The new program is never started before the old one has gone. On this Mac
the old one is asked to end, and ended after five seconds if it has not;
"gone" means the program itself, also where your shell starts it through a
function of its own. On another Mac the app's helper there does the same
and says when it is done. If that Mac cannot be reached to be asked, the
restart is given up after half a minute, the session stays as it was, and
its label says so. Once it has been asked, the restart is not given up: the
label says it waits for that Mac, and it is finished when the Mac answers,
however long that is. If you quit the app meanwhile, it is finished the
next time the app starts. (To call it off, close the session with Cmd+W.)
Whatever the program left running in its own process group that ignores
being asked to end is ended with it after those five seconds, when a
session is restarted or closed; what was started to outlive it, in a group
or session of its own, is left alone. (A session on another Mac that was started before
version 0.7.1 is looked after by the helper of that time, which cannot say
when the program has gone: for those the app waits five seconds after
asking. From their first restart on they have the new one.) If Claude Code
cannot resume the conversation after all, the session stays on screen with
what Claude Code said, its label says the restart failed, and the
conversation is still among the
[past conversations](#past-conversations).

From the list of past conversations the same panel resumes one with options
of your choosing: it starts from the remembered ones, and its button reads
**Resume**. Escape goes back to the list.

## A project's files and changes

Under the focused window, at its right, a tag says how much has changed in
the session's project and is not committed: "changes 7 +182 −46 ⌘B", for
seven files, 182 lines put in and 46 taken out (fewer words where the window
is narrow, and no tag where the folder is in no git repository). A + after a
number is that there is more than could be counted: more files ("changes
7+"), or only more lines of them ("changes 7 +182+", or "+…" with none
counted), as where a new file is very long. Click it, or
press Cmd+B, and a panel opens over the window with the project's files and
what has changed in them. Esc, Cmd+B again or a click beside it closes it.

**It is only for looking.** Nothing in it stages, commits, discards or writes
anything, in your files or in the repository. (In a repository with a sparse or
a split index, git sets the time of some of its own files to now when it reads
them, here as in a terminal. What is in them stays as it is.)

At the top is a row of the projects that have a session open, each with its
branch and how many of its files have changed, and the name of its Mac if it
is on another: click one, or press Option+Left and Option+Right, to look at
it. Two sessions in one folder are one project, and a worktree is one of its
own. Under the row is where the project's repository stands: the branch (or
the commit, if one is checked out by itself), how many commits it is ahead of
and behind the one it is pushed to (↑2 ↓1), and a merge or a rebase that is
under way.

**Changes** lists the files: those staged, those that are not and new ones,
each in a group; with nothing staged there is one group. A letter says what
became of each: **M** modified, **A** added, **D** deleted, **R** renamed,
**T** become another kind of file, **U** new and not known to git, and **!** a
conflict, those first, with what each side did ("deleted on this side, changed
on the other"). A folder with very many changed files is one row that
opens. Beside the list is the diff of the file that is chosen: the line's
number before and now, what was taken out and what was put in, and within a
line that became another, the words that changed. What has not changed is
folded away; click a fold to open it, or press Cmd+Return for all of them.
A picture is shown as one. Return, or a double click, shows it by itself over
the panel; one on another Mac is fetched by a session there, and if you have
closed the last of them the panel says so.

**All files** (press Tab, and Tab again to go back) is the whole project as a
tree, read a folder at a time as you open it: what has changed is marked, and
what git ignores is dim. Beside it is the file as it is now, with a mark by
the lines that are not as they were last committed.

- **Type** to narrow either list, by any part of a path; several words must
  all be in it. The first that is left is shown, if the file that was is not
  among them.
- **Up and Down** go through the files, Left and Right shut and open folders.
  Option+Up and Option+Down go from change to change, Shift+Up and Shift+Down
  scroll, as Page Up and Page Down and the wheel do.
- **Return, or a double click,** opens the file in your editor, as a click on
  its path in a session does, for a project on this Mac. A
  [Markdown file](#markdown-files) it lays out over the panel, to be read, at
  the first place that has changed, for a project on any Mac; Return once more
  opens that in the editor.
- **Drag** over the text to select it (a double click takes a word) and press
  Cmd+C to copy it, without the numbers and the signs. With nothing selected,
  Cmd+C copies the file's path.
- **Cmd+R** reads it all again. In this panel that is what it does; anywhere
  else it is past conversations.

The panel reads the project when it opens, when you come back to the app with
it open, when you choose another project and when you press Cmd+R, and says
how long ago that was ("read just now"). It watches nothing in between. The
tag's figures are read when you go to a session, when its turn ends and when
the panel closes, never while you are typing, and never twice within five
seconds, nor before twenty times as long has gone by as it took to read them: in
a very large project they may be a minute or two behind.

What would not be seen in a file or in its name, or would make it seem to be
another, is shown: a control character as its picture (␛), and one that turns
the direction of the text around it or takes no room by its number (‹202E›).
Lines that end as Windows has them are said to in the line over the file
(CRLF), or, where only some do, marked ␍. A file that is not in UTF-8 is said
not to be. A file or a diff of more than 2 MB is shown when you say so (Return),
up to 24 MB; of a longer file with little changed in it, only what is about
the changes. A repository with more than 10,000 changed files has the first
10,000 listed and the rest counted.

Folders that are in no repository have their files all the same. If there are
repositories one level down in one, the panel lists them, with how much has
changed in each: choose one to look at it. A submodule is one row, when it is
at another commit than the project says; what has changed inside it is not
looked at. A file kept with git-lfs is said to be, with how large it was and is:
its lines are not in the repository to be compared. If the folder you keep your settings under git in is your home
folder itself, new files in it are not looked for, and a project within it is
its own folder and no more.

**Git** has to be on the Mac for what has changed; without it there is "All
files". HexCode uses the git it finds (Homebrew's, MacPorts', Nix's, or the one
in Apple's developer tools; 2.31 or later) and never sets off macOS's offer to
install the tools: the panel says how to do that. If git does not trust a
folder because it belongs to another user of the Mac, HexCode does not either.

A repository's own settings can name programs for git to run. None of them is
run by looking at it here: not its filters, its hooks, its monitor, nor its
own programs for diffs, and nothing is fetched. (How, and how it is tested,
is in [Building and developing](development.md#how-git-is-run).) A filter
from your own settings still is, as in a terminal. A file that would have gone
through one of the repository's own is compared without it, and the line over
it says so. Files kept with git-lfs are compared by what the repository knows
of them.

**On another Mac** all of this is the same: HexCode's helper there reads the
project and sends what you look at, and nothing else. A session's tag asks it
for figures and the branch's name only. If the Mac cannot be reached, what was
read last stays, and the panel says from when it is. If the panel says that
**the helper is older**, which is not expected (HexCode brings its own along
as it connects), update it in the machines view (Cmd+M).

## The terminal

Each session is a real terminal (a PTY plus Ghostty's terminal core)
running the ordinary `claude` command, with the kitty keyboard protocol
(Shift+Enter), synchronized output, mouse reporting and true colour. Drag to
select text (double-click a word, triple-click a line; hold Shift if the
program has taken the mouse) and Cmd+C to copy. A program can copy too, by
asking its terminal to (OSC 52): up to 1 MB of text at a time, and more
than that is not copied at all. For what a session on another Mac copies,
see [Copying from a session on another Mac](#copying-from-a-session-on-another-mac).

Click a link to open it in your browser. A link is text a program marked as
one (as Claude Code does with every URL it prints, however many rows it
runs over) or a web address written out in the text: one that begins
`http://` or `https://`, or one written the short way, beginning `www.`
(`www.example.org`), which is opened over `https`. Pointing at one
underlines all of it and turns the pointer into
a hand, and a note in the bottom-left corner of the terminal says for as long
as you point that a right click copies it; when a link's text is not the
address it goes to, the note has the address first.
The link opens when you let go, at once, and the click goes no further: a
program that has taken the mouse is not told of it. Dragging from a link
selects text as it would anywhere else, and so does a click with Shift
held, which never opens anything. A double click opens the link once and
then selects the word. The click that brings the window to the front opens
nothing.

**Click a link with the right button** (two fingers on a trackpad) to copy it.
A note by the pointer says what was copied, for a moment: the address a link
goes to, whatever words it is under; the mail address of a `mailto:`; the whole
path of a file, without the line after it. What is not a link can be copied in
the same way, as it is written: a path in a session on another Mac or over
`ssh`, or of a file that is not there, and an address no click opens
(`ssh://studio/work`, `git@example.com:shop/web.git`, `localhost:8080/cart`).
All of it is copied or nothing: a path is followed over the rows it was broken
over at the window's edge, and where some of it may be cut off, the note says
that it was not copied. (A path ends at a space, though its file's name may not,
and at the edge of a table or a frame.) The program in the
terminal is told nothing of such a click. One that has taken the mouse, an
editor say, keeps the right button on what is no link; hold Shift to copy
there.

Only web addresses (`http`, `https`) and `mailto:` addresses are ever
opened, whatever a link claims to be; anything else is not treated as a
link, and neither is an address with a user name in front of the host.
Links work in the focused full-size window, and a session on another Mac
opens its links on this one.

The path of a file is a link too, where the file is there: `src/main.rs`,
`./docs`, `~/notes.txt`, `/etc/hosts`, and with the place in the file after
it, as programs write it: `src/main.rs:42`, `src/main.rs:42:7`,
`src/main.rs:42:fn main` (a search's output), `src/app.ts(12,5)`. A path
that does not start at the top or at your home is looked for where the
shell or the program in the terminal is working now, and then in the
folder the session was started in. Words that only look like a path, and
name nothing, are not links. A click opens the file in the system's text
editor, or in the one you name as `editor` in the
[settings file](#configuration), at that line if the editor can be told
one. It opens a moment after the click, not at once: a double click
selects the word as it does anywhere, and opens nothing. A folder is shown
in the Finder, a PDF in Preview, and a film or a sound in QuickTime
Player; a picture and a Markdown file open in the app itself (see
[Looking at pictures](#looking-at-pictures) and
[Markdown files](#markdown-files)). A file is never run by a
click, whatever kind it is and whatever it says of itself. Paths are links
only in sessions on this Mac, and not while `ssh` has the terminal: a path
printed on another Mac names a file there. The one exception is the path
of a picture, a video or a Markdown file, which is a link in a session on
another Mac too.

### Scrolling sideways

Two fingers to the left or right on a trackpad, a wheel that tilts, or a wheel
turned with Shift held scroll a program sideways that can do that. Claude Code
does it in its full-screen view, with a table or some code that is wider than
the window: what goes past the edge is cut off with a `…` until you scroll it
into view. A scroll goes one way or the other, so reading down a page never
slides a table aside. (To have such tables wrapped instead, set
`CLAUDE_CODE_HORIZONTAL_SCROLL` to `0` in the `env` of Claude Code's own
settings, on the Mac the session runs on.)

### Looking at pictures

Click the path of a picture and the picture opens over the window, inside
the app: fitted to the window, with the rest dimmed behind it, and under
it its name, its size in pixels and how long the file is. Esc closes it,
and so do Cmd+W (the picture, not the session under it) and a click beside
it. As with any path, it opens a moment after the click, and a double
click selects the word and opens nothing.

A picture is a file whose name ends in `.png`, `.jpg`, `.jpeg`, `.gif`
(one that moves plays), `.webp`, `.bmp`, `.tif`, `.tiff`, `.heic` or
`.heif`. Videos open the same way, and play: see
[Videos](#videos). The line Claude Code writes of a picture it was sent or has made,
`[image] /tmp/shots/before.png (478.1KB)`, is read whole, so a path there
may have spaces in it: it ends where the size begins. Anywhere else, and
after `[image]` with no size at the end, a path ends at a space, as it
does for any file, and in something like
`src/app.rs:12:shots/after.png` it is the part named as a picture. A path
the terminal wrapped onto the next row is followed, and so is one in an
`[image]` line that Claude Code itself broke over rows, as it does in a
narrow window, and in a window made narrower or wider since. A space at which
it was broken is then gone from the screen, and the last letter of a row can
be, under the size beside it: so when the pointer rests on such a path (or you
click it) the file is looked for, with and without a letter or a space where
the rows meet, and the path becomes a link to the one it can be. Of several it
is the one as large as the size says, and one that takes a letter which is not
on the screen has to be that large. If that does not settle it there is no
link (on another Mac the picture says `its path is cut off on the screen, and
several files could be it`), nor is any part of such a path a link to a file
that happens to be called so. A web address that ends in `.png` stays a web address.

Left and Right step through the other pictures, videos and Markdown files
named near that one in the session: whatever is on screen and within 200 rows above and below it,
each once, in the order they are written (`2 of 5` under the picture says
which it is). In a session on this Mac a file written in several ways
(`shots/a.png`, and the whole path of it) is one picture. Return opens the picture in Preview, and Cmd+C copies it, to
be pasted elsewhere: the file itself if it is a PNG, a JPEG, a GIF or a
TIFF, and otherwise the picture as it is shown. While a picture is open
the keys are its own: nothing is typed, pasted or dropped into the session
under it.

Rest the pointer on a picture's path and a small preview of it comes up
under the path, a line clear of it (or over it, near the bottom of the
window), after a moment, and goes when the pointer leaves. It comes of
the pointer coming to a path, never of a path being printed under a
pointer that lies still.

A picture written again under the same name is shown as it is now: each
time one is opened, stepped to or pointed at, the file is asked after,
and read again only if it has changed. One that stays open is asked after
again a moment later, and a few times more over the twenty seconds or so
after that, and from the beginning each time it has changed: a picture
that was still being written when you opened it ends up whole. Once
nothing has changed for that long it is left alone, and opening it again
is what asks.

**In a session on another Mac** the picture is fetched over the connection
the session already has, when its path is clicked or the pointer rests on
it and not before, and `on mini` under it says where it came from. A path
that does not start at the top is looked for where Claude Code says the
session is working there and in the folder it was started in, and `~` is
the home folder there. It works for sessions already running, whichever
version started them, as soon as this version of the app has reached that
Mac once. A picture that is no longer wanted (the pointer has left, the
viewer has moved on) stops coming.

Over a slow connection a picture takes its time, and the session is not
held up by it: what you type and what the session prints go on as before
while it comes (the picture is sent a little at a time, and no more of it
than the app has said it has room for). For the preview the other Mac
sends a small copy it makes there, not the file, so pointing at a path
costs little however large the picture is; the file itself comes when the
path is clicked, the caption says how much of it has come, and the small
copy is shown meanwhile if the path was pointed at first.

Nothing fetched is written to this Mac's disk: the last few pictures
looked at are kept in memory (sixteen at most, and no more than 192 MB
with what is being drawn) and are let go ten seconds after the last of
them was closed. The
one exception is Return, since Preview needs a file: a copy is then
written to a folder of the app's own under the system's temporary folder,
which only you can read and which goes when the app quits (or, if the app
was ended and did not quit, when it next starts).

A file is shown only if it is named as a picture, is a regular file, and
begins the way a picture does; it is then decoded by the system's own
decoders, and only if the system too takes it for one of those kinds (a
camera's raw picture under a picture's name is not decoded). That is done
in a process of its own, here and on another Mac, so a file that crashes
the decoder is a picture that cannot be shown and nothing else: neither
the app nor a session's connection notices. It is never opened or run.
What cannot be shown says why under its name:

- `no such file on mini`, or `not a picture, whatever it is called` for a
  file that is something else under a picture's name.
- `too large to show`: a file over 25 MB is not read, here or there. Nor
  is one of more than 120 million pixels decoded.
- `could not be decoded: broken, or not a picture`. Rarely, `the decoder
  crashed on it`, `it takes too long` (over twenty seconds) or `it takes
  too much memory` (over 3 GB) stands in the place of the last words.
- `no connection to mini`, while the session's connection is down, or
  `no answer from mini` when nothing comes for twenty seconds. (A picture
  looked at before is still shown then, as it was.) When the connection is
  back while the picture is still open, it is asked for again.
- `mini would not let it be read`: macOS keeps some folders (Desktop,
  Documents, Downloads, iCloud Drive, other disks) from programs started
  over Remote Login, and the picture is read by one. On that Mac, System
  Settings > General > Sharing > Remote Login (the ⓘ) > "Allow full disk
  access for remote users" lifts that. Pictures in a project's folder or
  under `/tmp` need nothing.
- `the agent on mini is older than this: update its agent from the
  machines view`, should the agent there be from before pictures could be
  asked of it (the app puts its own there when it connects, so this is
  not expected).

A picture more than 4096 pixels along its longer side is scaled down to
that as it is decoded, so a very large one is less sharp here than in
Preview; one smaller than the window is shown at its own size, not blown
up. Where a picture is see-through, a chequered ground shows. In a session
on this Mac a picture's path is a link only if the file is there, as with
any file; on another Mac every path named as a picture is one, since what
is there cannot be seen from here. All of this works in the focused
full-size window, in either of two, and in a session's own window.

#### Videos

The path of a video opens it as a picture's does, on this Mac and on
another: a file whose name ends in `.mp4`, `.m4v` or `.mov`. It is found in
the same places, the line Claude Code writes of any file it was sent or has
made among them (`[file] /tmp/out/film.mp4 (3.2MB)`, however it is broken
over rows), and in the panel of a project's files, where it is said how long
it is and Return plays it. Left and Right step through
pictures and videos alike, in the order they are written.

It is fitted to the window as a picture is, starts by itself, and starts
over when it ends. Under it are its name, its size in pixels, where it is
and how long it is (`0:07 / 0:27`), and how long the file is; and between
the two a thin line, to click on or drag along.

| With a video open | |
| --- | --- |
| Space, or a click on it | Pause it, and go on |
| Shift+Left / Shift+Right | Five seconds back / on |
| M | Its sound on, or off again |
| Left / Right | The picture or video before / after it |
| Return | Open it in QuickTime Player |
| Cmd+C | Copy the file, to be pasted in the Finder or a message |
| Esc / Cmd+W, or a click beside it | Close it |

A video is silent when it opens. If it has sound, `sound off` stands under
it, and M turns it on for as long as that video is open.

Rest the pointer on its path and a sign comes up that it is a video, with how
long it is (`▶ 0:27`). There is no picture of it, and nothing plays for that.

**In a session on another Mac** a video is fetched as a picture is, a little
at a time, behind whatever the session prints, and the caption says how much
of it has come. It begins to play as soon as there is enough of it, if the
file has its index at the front (what `ffmpeg` writes with `-movflags
+faststart`); if the index is at the end, as many programs leave it, it
begins when all of it is here. Should it catch up with what has come, it
waits until there is enough to go on for a few seconds. Over a slow
connection less of it is let be on its way at a time, so that what you type
meanwhile is not kept waiting. For the sign by the pointer nothing of the
video crosses. Return and Cmd+C work once all of it has come: a copy is then
written to the app's own temporary folder, as for a picture.

A video of up to 200 MB is fetched: all of it is held in memory while it is
open, never on the disk, and let go as soon as the viewer closes or steps on.
From this Mac's own disk one of up to 16 GB is played, of which no more is
read than is being shown.

It plays only while it can be seen: in a window that is hidden, minimised or
wholly covered it stands still, and goes on when the window is back. Paused,
it costs nothing.

What this Mac's own decoders play is played: H.264 and HEVC on any, and on
some others besides. A 4K video is shown with fewer pixels than it has (four
million at the most), and one filmed with a brighter light than a window
shows is made over for it. What cannot be played says so (`not played here:
AV1 video is not decoded on this Mac`, or `it is stored in pieces, as for
streaming`, or `it is broken, or no video`), and Return still opens it in
QuickTime Player, which may know better. `too large to play` is one over those
bounds, and `not a video, whatever it is called` a file that is something else
under a video's name.

An animated GIF is a picture that plays: the same keys pause it and go back
and on in it, Return opens it in Preview, and Cmd+C copies it as the picture
it is.

Like pictures, videos are decoded in a process of their own that can do nothing
else: it has no files, no network and no other program, and is not even given
the file, but asks for the parts of it that it wants. (The decoder itself is
the Mac's own, in a service of the system's.) What a video says of itself is
looked through first, and one in which that does not fit together is not
played. At the first picture the decoder makes nothing of, or takes longer than
two seconds over, playing stops, and the viewer says so (`could not be decoded:
…`). Such a video is not started again by itself, not by stepping back to it
nor when there is a new file in its place; click its path to try it once more.
A good one whose file is written over while it plays stops, and the new one is
played. Unlike a picture, a video is never decoded outside of that process: on
a Mac where it does not work, it says so.

#### Markdown files

The path of a Markdown file (`.md` or `.markdown`) opens it as a picture's
does, on this Mac and on another, laid out to be read: headings, lists, quotes,
code and tables as they are meant, in the terminal's own font and the colours of
your theme, on lines of 96 letters at the most, or as many as the window has
room for. It is found in the same places, the line Claude Code writes of a file
it has made among them (`[file] /tmp/out/the plan.md (4.8KB)`, however it is
broken over rows). With a line of the file after it, as in `docs/guide.md:120`,
it opens at that line. Left and Right step through it with the pictures and
videos about it.

| With a Markdown file open | |
| --- | --- |
| Up / Down, the trackpad or the wheel | Scroll |
| Space, Page Down / Shift+Space, Page Up | A page on / back |
| Home / End, or Cmd+Up / Cmd+Down | To the beginning / the end |
| R | The text as it is written, and laid out again |
| Cmd+F | Find in it: Return goes to the next, Shift+Return to the one before |
| Drag, or a double click | Select text, or a word |
| Cmd+C | Copy what is selected; with nothing selected, the whole file as it is written |
| Cmd+A | Select all of it |
| Return | Open it in your editor, at the line that is at the top |
| Backspace, or Cmd+[ | Back to the file you came from by a link |
| Left / Right | The file before / after it |
| Esc / Cmd+W, or a click beside it | Close it |

Under it are its name, how long the file is and how far down you are; or, while
you point at a link, where that goes. A click on a link opens a web address in
your browser, as in a session, and another Markdown file, a picture or a video
in the viewer, looked for from the folder this file is in, on the Mac it is on;
a link to a heading of the file goes there. Any other link does nothing, and says
that it is not opened from here. Nothing is opened, fetched or run until you
click it. A picture named in the file is a line that says so (`▣ The home
screen  shots/home.png`), and a click opens it; one on the web is not loaded.

Nothing is cut off. A cell of a table goes on over rows, and a table with more
columns than there is room for is written out as a list; a long line of code
goes on in the next row, with a ↪ there that it does, and is copied as the one
line it is. HTML is shown as it is written, and so is whatever else is not
Markdown, and a control character is shown as its picture (␛).

Rest the pointer on its path and the beginning of it comes up, laid out. A file
that is written again while it is open is shown as it is now, at the same place:
it is asked after as a picture is, and once more when you go on reading.

**In a session on another Mac** the file is fetched as a picture is, and only
its beginning for the preview. Return opens a copy of it in the editor, which
cannot be written to: what you change in it would not reach that Mac. The copy
is in the app's own temporary folder and goes when the app quits.

One of more than 2 MB is not laid out, and says so; on this Mac Return still
opens it in the editor. `not text, whatever it is called` is a file with
something else in it. A file that is not all UTF-8 is shown as well as it can be,
and says that it is not. One whose quotes or lists are hundreds deep in each
other is shown as it is written.

### Dropping files

Drag a file, a folder or a screenshot from the Finder onto a session and
its path is typed there, as if you had typed it: nothing is sent until you
press Enter, and a name with spaces or other odd characters in it is typed
so that it reads as one word. Several dropped together are typed one after
another. Claude Code attaches a picture given to it this way. Drop on
either window, or on a preview in the stack, and that session takes the
keyboard.

Dropped on a session on another Mac, a file is copied there first, and it
is the copy's path that is typed, when the copy is done; the session's
title says `copying…` meanwhile, and why if it could not be done. What is
dropped first is copied and typed first. The copies go in
`~/.cache/hexcode/drops` on that Mac, where only your account there can
read them, and whatever is over a week old there is cleared out each time
something new is dropped. A folder is not copied, nor a file over 200 MB,
and if one of several dropped together is either, none of them is. A copy
cut off part way leaves nothing behind.

No more than 100 files are copied to another Mac at once: of more than that
none is, and the title says in how many goes they can be. (Or put them in one
zip file, and ask Claude to unpack it there.) On this Mac no more than 1,000
paths are typed at once; for the whole of a folder, drop the folder itself.

You can go on typing while a copy is on its way: what you type goes in at
once, and the path comes after it, in one piece (in a shell with a space
before it, where one is needed). Wait for it before you press Enter, or your
message goes without it.

A path is no answer to a question, and is not typed while Claude asks you
one. If a session takes no typing when a path is there, on this Mac or on
another, the title says what it waits for (`waits for your answer: 1 file
copied`), and it is typed as soon as that is over: Claude is asking you
something, or is still starting (its first question, whether to trust the
folder, is part of that), the connection is down, or typing is held back (see
[Billing](#billing)). While the session is being restarted it waits too.

If you refused what Claude asked from your phone, HexCode does not know until
you type there: type on, and a path that waits goes in before what you type.
After ten minutes it is not typed any more, and the title says so until you
type there (or for ten minutes); a file that was copied is still in the folder
above. If the session is closed first, nothing is typed, and the copying stops
where it is.

A folder dropped on the new-session panel becomes the directory to start
in, in place of what the field held; a file dropped there puts in the
folder it is in.

Option acts as Alt on US keyboard layouts (as in Ghostty) and types symbols
on others; `--option-as-alt on|off` overrides that.

### Pasting

Cmd+V pastes what is on the clipboard into the session that has the
keyboard, in either window or in a session's own. Nothing is sent until you
press Enter.

**Text** is pasted as text, also when there is a picture beside it on the
clipboard, as there is when cells are copied in a spreadsheet. A link you
copied is pasted as a link. (A browser may put a picture's own address
beside the picture as text. If that is all the text there is, and plainly a
picture's, a session on another Mac is given the picture; one on this Mac is
given the address, and Ctrl+V gives Claude the picture.)

**Files copied in the Finder** are pasted as if you had dropped them: their
paths are typed, not their names as in versions before this, and for a
session on another Mac they are copied there first (see
[Dropping files](#dropping-files)).

**A picture** (a screenshot taken to the clipboard, "Copy Image" in a
browser, a picture copied in HexCode's own viewer) is attached by Claude
Code:

- In a Claude session on this Mac, HexCode tells Claude Code that something
  was pasted that is no text, and Claude Code reads the picture from the
  clipboard itself, as it does on Ctrl+V. (Not while you have its prompt in
  an editor, with Ctrl+G. And in a shell session where you started `claude`
  yourself, Cmd+V with a picture does nothing: HexCode sees a shell. Ctrl+V
  works there.)
- In a session on another Mac there is nothing on that Mac's clipboard to
  read. The picture is sent there, and its path is typed when it has
  arrived, as a dropped file's is; Claude Code attaches a picture given to
  it that way. The session's title says `sending picture…` meanwhile, and
  why if it could not be sent: wait for it before you press Enter, or your
  message goes without it. In a shell session there the path is typed
  too.

The picture is sent as it is if it is a PNG, a JPEG, a GIF or a WebP, which
are the kinds Claude Code takes from a file. A HEIC photograph is sent as a
JPEG, and anything else (many apps leave a TIFF) as a PNG, as large as it
was: Claude Code itself makes one smaller that is larger than it needs.
That is done in a process of its own, as pictures are decoded to be looked
at: one that crashes the system's decoder is a picture that is `not
pasted`, and nothing else. A picture over 200 MB as it lies on the
clipboard is not sent, nor is one of more than 120 million pixels that
would have to be made into a PNG. (The largest screen there is comes to
130 MB as a TIFF, and to a small part of that as it is sent.)

It is called `pasted-1.png` and so on, with the time before it, and is kept
on the other Mac with the dropped files, for a week. On this Mac it is
written to a folder of the app's own under the system's temporary folder,
which only you can read, and is removed as soon as it has been sent; if the
app was ended meanwhile and did not quit, when it next starts.

What is on the clipboard need not be there yet: a picture or a file copied
on an iPhone, or on another Mac beside this one, is fetched as you paste it.
Nothing stands still meanwhile (`reading clipboard…` in the title, or
`sending picture…`), and it is given up after 30 seconds. What is pasted is
what was on the clipboard when you pressed Cmd+V: if you copy something else
before it has been read, or it is gone by then, the title says so, and
nothing is pasted.

The clipboard is looked at when you press Cmd+V and never otherwise. In a
panel's field and in the find bar only text is pasted, and nothing is while
a picture is open over the window (but into the find bar of an open Markdown
file).

Ctrl+V is left to the program in the session. In Claude Code it is the key
for pasting a picture, and Claude Code looks at the clipboard of the Mac it
runs on: in a session on another Mac that is the other Mac's, so press
Cmd+V there.

### Dictation

HexCode has dictation of its own: say what you want typed into a session.
It needs macOS 26 or later, and nothing depends on the Mac's microphone
key or on dictation being turned on in System Settings.

Start it in any of three ways, for the session that has the keyboard:

- the **🎙 dictate ⌘L** tag under the focused window, beside "prompts ⌘P"
  (in a session's own window it is there too, after the other tags);
- **Cmd+L**. Tap it to start and tap it again to stop; or hold it down,
  talk, and let go (held for a third of a second or longer, letting go
  stops it);
- **Edit → Start Dictation…** in the menu bar (while one is on, it is
  **Stop Dictation**).

While it listens, a small panel sits at the session's cursor: a red dot,
the language, a meter that moves with your voice, and the words as they
come, the ones that may still change dimmer than the ones that are
settled, and the ones that are not written as they were heard with a line
of dots under them. (With the terminal scrolled up, so that the cursor is out of
sight, the panel is in the terminal's bottom left corner.) The tags turn red and say "● listening". Press the tag, the key
or **Return** to stop: the last words are settled (a tenth of a second or
so) and everything is typed into the session, with a space after it
(none in Japanese, Chinese and other languages written without them).
**Esc** gives it up, and nothing is typed. Neither that Return nor that
Esc reaches the session's program (Return before it has begun to listen
gives it up too, and is not passed on either), and in the moment the last
words are being settled nothing you type gets in ahead of them; nor does
Esc take them back then: you have asked for them to be typed. A paste, an
emoji, text from an input method, a prompt or a dropped file that comes in
that moment goes in after them.

If you hold the key to talk, wait until the panel says "listening". Let go
before that, nothing can have been heard, and the dictation ends and says
so, rather than listen on to whatever is said next. (While a speech model
is being downloaded, letting go does not break that off; it ends when the
model is there.)

Nothing dictated is ever sent for you. What is typed never holds a line
break (a dictated "new line" is a space) or any other control character:
only you press Return. Read it over, change it, dictate some more, and
send it when it says what you mean.

**Paths, names and commands** are written the way they are typed, in
English, where that is plainly what you said: the panel shows them so as
you speak, with a line of dots under each, and so they go in. **Tab**, while
there is one, has everything as it was heard instead (and Tab again has the
names back); it is for this dictation only.

| You say | It types |
| --- | --- |
| "look in tilde slash work slash app" | `look in ~/work/app` |
| "open source slash main dot R S" | `open src/main.rs`, if there is a folder `src` (`source/main.rs` if not) |
| "update the package dot jason" | `update the package.json` |
| "add dot env to dot git ignore" | `add .env to .gitignore` |
| "run cargo test dash dash locked" | `run cargo test --locked` |
| "git commit dash M" | `git commit -m` |
| "rename load underscore config" | `rename load_config` |
| "tag zero dot nine dot one" | `tag 0.9.1` |
| "restart it on K one" | `restart it on k1`, if you have a machine `k1` |
| "delete the landing page folder" | `delete the landing-page folder`, if there is one |

Everything else is typed as it was heard. That comes first: a name it
misses you will see, and a plain word changed behind your back you might
send. So "a slash in the budget" and "a writer slash director" stay as they
are; so does "the landing page is slow", whatever a folder is called, since
nothing in it says that you mean the folder; and so do "Jason", "150", "the
old dot PNG files" and "get checkout working". An option is written where
HexCode knows it, or has seen it on the session's screen, and a dash with a
letter where only one of the small and the capital can be meant ("git
branch dash D" could be either, and stays).

HexCode knows the names it already has: your projects, repository folders,
favorites and machines, the branches and files in the session's folder, the
session's title, and what is written on its screen. Whether one is written
depends on what else it could be:

- **A path or a file** where you said its slashes and dots, to the letter. (One
  of two plain words, `client/server`, also needs "open", "look in" or the
  like before it. And one guess is made: "offslash session.ts" is
  `auth/session.ts` where that is the only file it can be.)
- **A project or folder with a made-up word in it** (`kov-api`) wherever you
  said it to the letter ("kov API"), and also where what was heard is no
  English word and sounds like it ("Kav Engine" for `kov-engine`), unless
  more comes after it ("Kav API access") or somebody could be called so.
- **One named after everyday words, a brand or initials** (`landing-page`,
  `linux-server`, `gdpr-policy`) only where a word beside it says that it is
  one: "the landing page folder", "open the Linux server project".
- **A branch** only beside "branch", or after git's own words: "delete the
  dark mode branch", "merge dark mode into main".
- **A machine** called by a letter and a number after "on", "to", "from" or the
  like, with nothing after it that is counted: not "in R one can plot this".

Of two names that would do as well (`user-card.tsx` and `usercard.tsx`)
neither is written. For a session on another machine it goes by the screen,
the title and the names the app has; nothing is asked of that machine. The
names are gathered when you begin, kept in memory for as long as you
dictate, and are not stored, logged or sent. What English is, it knows from
the list of words that comes with macOS and one of its own.

It will miss some. For a name it keeps getting wrong, add it in the
settings under **Words dictation should know**: the word as it is typed,
and beside it, if it is not said as it is written, how you say it
(`kubectl`, said "cube cuttle"). Those are written as you have them
whenever they are heard to the letter, everyday words too, so list one of
those only if you want that (and one with a made-up word in it also where it
is heard as `kov-engine` is above). To have everything typed as it was heard, turn
off "Written as typed" there.

A dictation belongs to the session it was begun in. If the keyboard goes
somewhere else while it listens (you focus another session, open a panel,
the find bar or a picture, switch to another window or another app, or
hide HexCode or cover its window whole), it stops there and then, and what it had heard is typed into the
session it belongs to, not into whatever has the keyboard now, and never
into a panel. If that session is closed or its program ends, what was
heard is dropped. While a panel, the find bar or a picture is open over a
window no dictation can be begun there: the key is theirs, and the item in
the Edit menu does nothing until you close them.

A session that typing is held back from (see [Billing](#billing)) is not
dictated into until you let typing through, and neither is one that is
being restarted, or one on another machine while its connection is down.
If one of those comes about while you are talking, what was heard is not
lost: the panel at that session's cursor says "not typed" and why, with
the words, and stays (whenever that session has the keyboard) until you
have dealt with them. **Cmd+L**, or the tag, types them, once the session
can be typed into again; **Cmd+C** copies them, and keeps them (with
something selected in the terminal it copies that, as ever); **Esc** drops
them. They go with the session if it is closed, and are written nowhere.

A new version of HexCode that is ready waits while you dictate, and while
there are such words. Quitting (Cmd+Q, or closing the window) and pressing
"restart to update" do not: what has been heard so far is typed into its
session first, which is of use to one on another machine, since that goes
on without HexCode; words that could not be typed are gone.

Everything happens on this Mac. The sound is heard by a small helper
inside the app and turned into text by the speech model macOS itself
keeps; no sound and no text is sent to Apple, to Anthropic or anywhere
else, and HexCode stores neither. Only the finished text goes to the
session, the way your typing does, so a session on another machine is
dictated into exactly like one here: the microphone is always this Mac's.

The first time, macOS asks whether HexCode may use the microphone; it asks
once. (That leave is the app's, so a program in one of your sessions that
wants the microphone has it too, as before.) If the language's speech
model is not on the Mac yet, it is downloaded first, with its progress in
the panel: a couple of hundred megabytes, some seconds on a fast line.
If something is in the way, the panel says what, for a few seconds from
when you can see it: the microphone is not allowed (System Settings,
Privacy & Security, Microphone), the Mac has none, or the language is not
one macOS can dictate. If the microphone changes while you talk
(headphones put on or taken off), HexCode listens on with the one there is
then, after a moment in which nothing is heard; if it cannot, what was
heard is typed and the panel says why it stopped.

On a Mac older than macOS 26 there are no tags. The settings say that
dictation needs macOS 26, and so does the panel if you press the key or
choose the item in the menu.

In the settings (Cmd+,), under "Dictation": a switch that puts all of it
away (`dictation` in the file), the language it listens for, its key, and
whether paths and names are written as they are typed (`dictation_tidy`).
The language is the Mac's own unless you choose another (Enter or the left
and right arrows go through them; `dictation_language` in the file, such
as `"en-GB"` or `"fr-FR"`). To change the key, press Enter on it and then
the key you want: a function key, or a key held with Cmd or Option (Ctrl
too, but not Ctrl alone, which is how the programs in a terminal are told
things); but not Cmd with a key HexCode or macOS uses for something else
(such as Cmd+Space), nor Option alone with E, U, I, N or the backquote,
which begin an accent (`dictation_key` in the file, written like
`"cmd+l"`, `"ctrl+alt+space"` or `"f5"`; one named there that cannot be
the key is not used, and its row in the settings says why).

### Input methods, and the system's own dictation

Edit → Emoji & Symbols opens the system's viewer, and what you pick there
is typed into the focused session, in the main window and in a session's
own window. So is what macOS's own dictation hears, if you use that (the
microphone key, or whatever shortcut is set under Keyboard in System
Settings). No item of the Edit menu has a key of its own in the menu:
every key with Cmd stays the window's.

Text that arrives this way is never sent for you either: a line break
becomes a space, as a tab does, and any other control character is left
out. The same goes for text an input method commits.

What an input method is composing (an accent from a long press, Japanese,
Chinese or Korean before you choose, and the system's dictation's words,
where it shows them before it is done) is shown underlined at the
session's cursor, in its colours, and is not sent until it is committed.
Too long for the row, it moves left and shows its end. The system's
candidate window appears by the cursor. Composed text is shown in sessions
only: the panels (new session, settings, prompts and the rest) and the
find bar take what is committed, but show nothing while it is composed.

### Search

Cmd+F opens a find bar in the top right corner of the focused window. Type,
and every place the text occurs is lit in yellow, in everything the
terminal holds: what is on screen and all of its scrollback. The bar says
how many there are (`41 matches`).

Enter goes to a match: the newest one on screen or, if none is there, the
nearest above. It is lit in orange, and the bar says which it is, counted
from the newest (`3 of 41`). Enter again goes to the one before it, and so
on back; after the oldest comes the newest again. Shift+Enter goes the
other way. Cmd+G and Cmd+Shift+G do the same, as do the up and down arrow
keys and the arrows on the bar. What you are looking at moves only when you
step, and then only if the match is not already on screen, or is under the
bar.

Esc closes the bar; so do Cmd+W and the cross on it. While the bar is open
it has the keyboard: what you type, paste (one line of it) or compose goes
into it, and none of it reaches the session, Esc included. Nor do keys
pressed with Ctrl: to interrupt a program with Ctrl+C, close the bar
first. Cmd+F again selects what is in the bar, so that typing replaces it;
Cmd+Backspace empties it. Cmd+E looks for the text selected in the
terminal. The other
Cmd shortcuts do what they always do, and so does the mouse: links open
with a click, and text can be selected (what is selected shows through the
highlights). The next time the bar is opened it offers what was last
looked for, and Cmd+G with the bar closed opens it and goes straight to a
match.

Matching is literal: there are no patterns. Capital and small letters from
A to Z count as the same (`needle` finds `Needle`); anything else has to be
the same, character for character, so an `é` typed as one character does
not find an `e` followed by a combining accent. A match may run from the
end of one row onto the next where the terminal wrapped a long line, but
not over a line break: a program that breaks its own lines, as Claude Code
does with a long paragraph, has made separate lines of them. Blanks at the
end of a line are not found. At most the newest 100,000 matches are
counted (`100000+ matches`), and the bar takes 256 characters.

As the program prints, the highlights are right in every frame, the count
catches up within a tenth of a second, and the match you went to stays the
same match, renumbered as newer ones arrive. It stays the same one when
the window changes width and the text is wrapped anew. When its text is
cleared away, written over, or falls out of the scrollback, no match is
the current one until you step again.

The search belongs to the session in the focused window. Showing another
session there, moving focus to the other window with Cmd+O, or closing the
session ends it, and so does a window too narrow to hold the bar. The
previews in the stack are never highlighted.

A full-screen program (an editor, a pager, Claude Code when it draws the
whole screen itself) keeps no scrollback in the terminal, so there is only
what is on screen to search: the bar then says `screen only`. For a Claude
Code session it adds a line naming Claude Code's own search of the
conversation (Ctrl+O, then `/`); that search is Claude Code's, not
HexCode's. When such a program starts or ends while the bar is open, the
search starts again in what is now there.

## Sessions on other machines

A session can run on another Mac reached over SSH (key-based login). Its
label carries the machine's name on a coloured chip. In the stack its
projects are together in the machine's own section, under a line that
names the machine (see [The stack](#the-stack)), and each preview names it
too where there is room: on the same chip in the bottom-left corner
(amber while the connection is down), with the subagents marker beside
it and the badge in the other corner. On a narrow preview the badge makes
way for the name and goes back to the line under the preview, but only
where that line has room for the percentage; where it has not, or where
the name would leave no room for the subagents marker, the name is left
out. A name too long to fit whole is never shown on a preview (the
machine's line over its projects may cut it short). Otherwise it behaves
like a local one: same status auras, countdown and keys. What it looks like
while its connection is down is said further on.

Setting a machine up, once:

1. On the other Mac, turn on Remote Login (System Settings > General >
   Sharing), install Claude Code and sign in to it at that Mac's desktop,
   and stay logged in there.
2. On your Mac, make key-based login work: `ssh-copy-id user@mini.local`
   (after `ssh-keygen -t ed25519` if you have no key yet). It asks for the
   other Mac's password once. `ssh user@mini.local true` should then ask
   for nothing.
3. Add the machine: Cmd+N, "+ add machine", with a name and the host; or
   add it to `machines` in the config file (see Configuration), which is
   read again whenever the new-session panel or the machines view opens.

The app connects with `ssh` and never asks for a password or anything else,
so a machine that is not ready says why instead: Remote Login is off, there
is no key login yet (`ssh-copy-id`), its host key is not known yet (run
`ssh` to it once in a terminal), or it does not answer.

All that HexCode does on one Mac goes over one ssh connection to it: every
session there, and looking at its folders and past conversations. So a
second session on a Mac starts at once, with no signing in again, and
there is one connection to lose and not one for each session. It is made
when it is first needed, kept while there is a session on that Mac and for
a minute after, and ends when HexCode does, however it ends. It is
HexCode's own: your `~/.ssh/config` says how the Mac is reached, as ever,
but a connection you share yourself (`ControlMaster`) is neither used nor
touched. A session whose output floods does not hold up the typing in the
others; files dropped on a session go over a connection of their own, for
the same reason. Where a Mac allows only so many sessions on one
connection (ten, unless its `sshd` is told otherwise), any more have
connections of their own, and there is nothing to do about it.
`"share_connections": false` in the [settings file](#configuration) gives
every session a connection of its own again.

The program runs under an agent on the other machine, which the app
installs there itself (`~/.local/share/hexcode/`). The agent is a copy of
the app's own binary run under another name, so there is nothing else to
build or keep in step. Each version of the app looks for its own build of
the agent and copies it over when the machine does not have it: after the
app updates, the first thing it does on a machine brings the agent up to
date as well. Sessions already running stay under the agent that started
them, and builds no session uses are cleared away after a week.

A session itself runs under a copy of the agent whose path never changes,
`~/.local/share/hexcode/hexcode-agent` on the other Mac; each build puts
itself there when it starts a session. That is the program macOS means
when it asks, on the other Mac's screen, whether "hexcode-agent" may reach
the Downloads, Documents or Desktop folder, and it is the one to give
leave to if a session there is to work with files in those folders
unasked: on that Mac, System Settings > Privacy & Security > Full Disk
Access, the plus button, then Cmd+Shift+G and
`~/.local/share/hexcode/hexcode-agent`. Leave given once stays through
updates of the app, since the path stays and every build is signed alike.
It takes effect at once, for sessions already running too (start a new
one if a session still gets asked). (The switch for remote users under
Remote Login is not the one: a session is started by
the other Mac's own desktop session, not by ssh.)

The agent keeps the session running whatever happens to the network. If the
connection drops, the session stays where it is in the stack and says so:
its chip turns amber, as does the one on its machine's line in the stack,
its preview and its window dim, and both carry a sign
for no connection, an amber signal with a stroke through it. On the preview
the sign is in the middle (above the subagents marker, where that is in the
way). On the window it is larger, with a line under it that says what is
happening and, once a try at reconnecting has failed, why (in a window too
narrow for the line, the sign is alone):
`connection to mini lost · reconnecting…`, and under that, say,
`no answer: is it awake and on this network?`. The sign is only a sign: a
click on it is a click on what is under it.

Sessions on one Mac share its connection, so when it goes it goes for all
of them, and they are back together too. A connection that dies without a
word (your Mac slept, the Wi-Fi changed, a cable was pulled) is noticed
after ten to fifteen seconds. A session you start in the meantime does not
wait for that: after a second or two of silence it has a new connection
made. And when the Mac can be reached again, the first session to get
through brings the others with it.

The app reconnects on its own, trying again every few seconds for as long
as it takes. The moment it is back the sign goes, the terminal resumes from
the exact byte it had reached, and any status changes that happened
meanwhile arrive with their real times. Keys typed while disconnected are
not sent. The agent keeps the last 8 MB of output; if more than that is
produced while disconnected, the terminal says how much was skipped and
resumes with what was kept.

Nothing can be done about a disconnected session from here, so it does not
ask for attention meanwhile. Its aura is faint and steady, in the colour of
what it was doing when last heard from (the countdown still runs); the
markers at the edges of a scrolled stack do not count it; and Cmd+J does
not go to it ahead of a session that has just begun to wait, only in its
turn among those that have waited a long time. All of that is as before
once it is back.

A session being connected to for the first time has lost nothing, and
while the first try is under way its chip says `connecting` and nothing
more (a Mac that does not answer is given eight seconds). If that try
fails, it carries the same sign, and the line on its window says
`cannot connect to mini yet · still trying…` with the reason under it.

Closing a remote session ends it on the other machine; quitting the app
does not (see above), so Claude keeps working there while the app is shut,
for up to a week if never rejoined. If an ending cannot be
confirmed (the network is down, say), the app keeps trying in the background
and, failing that, finishes the job the next time it starts.

On a Mac with someone logged in at the desktop, the agent starts sessions in
that desktop session. This matters because Claude Code keeps its login in the
Keychain, which an SSH session cannot read; no password or extra login is
needed.

If the login on the other Mac ends (its sessions say `Not signed in`, or
`Billed per token` if there is an API key for Claude Code to fall back on:
see [Billing](#billing)), it can be put right from here. Type `/login` in a
HexCode session on that Mac. Claude Code shows a link to open in a browser:
press `c` to copy it, and open it in a browser on your own Mac. Sign in
there, and paste the code the browser shows back into the session. The
session runs in the other Mac's desktop login, so the login is kept where
it would be if you had sat at that Mac to do it.

Cmd+M (or the "machines" tag) lists the saved machines: whether each can be
reached, what it runs, how many sessions are running there, and whether its
agent matches this build of the app, with a button to install or update it.
Starting a session installs the agent when needed anyway; the view is for
checking on machines and updating them ahead of time.

### Sessions started from another session

Away from the Mac that runs HexCode, what you have of your machines is
Claude Remote: the sessions that have remote control on. There is no app
there to start another session with. So a session on one of the Macs
HexCode reaches as another machine can be asked to start one, on the Mac
it runs on or on another of those:

> start a session in ~/work/storefront on mini
>
> open last week's conversation about gift cards in billing-api, in a
> session of its own, on opus

The session that is asked runs a command of HexCode's agent on that Mac
(`hexcode-agent start`), which starts one more Claude Code session there,
kept running by the agent as every session HexCode starts on another
machine is. It then tells you the new session's name, machine, folder,
model and effort. The name is what to look for in Claude Remote.

What a session started this way is like:

- **Remote control is on, and permission prompts are skipped.** Always:
  nobody sits at its terminal, so without the first nobody could reach it,
  and the first permission prompt would hold it for ever. Nothing given to
  the command turns either off. Think of it as a session you started with
  `--dangerously-skip-permissions` yourself, and ask for one only where
  you would do that.
- **Its model and effort are those of the session you asked**, unless you
  name others. Where the asking session's cannot be found out and you
  named none, it is left to Claude Code's own choice, and you are told
  so.
- **It compacts as late as its model allows** (`--autocompact 1M`, which
  Claude Code holds to the model's own window), unless you name a
  smaller window.
- **It is a new conversation**, unless you ask for an earlier one. The
  asking session then looks through that folder's past conversations
  (what each is called, its summary, the first and the last thing said in
  it, and when), and asks you when none fits what you said or several
  do. A conversation that one of HexCode's sessions on that Mac has open
  is not opened a second time. One that belongs to another worktree of
  the same project is opened in that worktree.
- **It is called after its folder** (`storefront`, then `storefront 2`),
  or what you ask it to be called, in Claude Remote and in HexCode alike.

In HexCode such a session turns up in the stack by itself: when the app
starts (it asks each saved machine once, in the background; a machine
that does not answer is given eight seconds and not asked again until
there is a reason to), when the machines view (Cmd+M) checks a machine,
and at once when the app has a session open on that machine already. It
goes into that machine's section of the stack, under its project's heading
or as a new project at the section's end, and takes nothing from the
session you are typing in. From then on it is a session like the others there: closing it
ends it, quitting the app does not. If two Macs run HexCode, the first to
look at the machine has the session and the other is not shown it.

This is for the other machines only. The Mac HexCode itself runs on has
no agent: sessions there are started in the app.

Until it is in an app, and whenever no app is connected, a session
started this way is kept for a week from when it was last attended to,
where a turn in it, from Claude Remote say, counts as attending.

If such a session's Mac restarts, HexCode starts the session again when it
next starts, as it does its other sessions there, on the same conversation;
it is still a session of this kind (remote control on, permission prompts
skipped, counted among the twelve). One that was ended on its Mac with
`end` is not started again: HexCode shows it as over, with a line that
says it was ended there, until you close it.

Setting it up, once on each Mac that is to be asked: paste the prompt in
[`skills/setup-prompt.md`](../skills/setup-prompt.md) into a Claude Code
session there. It installs a skill, `hexcode-session`, which is what
tells a session how to do all this (the agent prints it:
`hexcode-agent skill`), and writes down your other machines beside it.
The Mac needs HexCode's agent from 0.9.1 or later, which it has once this
version of the app has started a session there or updated it from the
machines view. A machine a session is started on from another needs key
login from that other Mac, as in the steps above.

Start Claude Code once at each Mac's own desk, in bypass mode
(`claude --dangerously-skip-permissions`), before asking for sessions
there: the first time, Claude Code asks whether you accept that mode, and
in a folder it has not been in, whether you trust the folder. A session
started this way that is waiting at such a question cannot be answered
from Claude Remote. The start says when Claude Code has not answered, and
the session can then be opened in HexCode and answered there.

The commands, for looking yourself (on the Mac in question, as
`~/.local/share/hexcode/hexcode-agent`):

| Command | What it does |
| --- | --- |
| `start --dir FOLDER` | Starts a session there. Also takes `--name`, `--model`, `--effort`, `--autocompact`, `--resume ID` (a past conversation of that folder's), `--wait SECONDS` and `--json`, and nothing else. |
| `conversations --dir FOLDER` | Lists the folder's past conversations, newest first, fifty unless `--limit` says more (300 at the most), with which are open in a session now. Only the four short lines said above are ever printed of a conversation. |
| `whoami` | Run by a session, says that session's model and effort. |
| `started` | Lists the sessions started this way that are running. |
| `end --id ID` | Ends one of them, for good: HexCode does not start it again. |
| `skill` | Prints the skill. |

No more than twelve sessions started this way run on one machine at a
time: a thirteenth is refused, with how to see and end the others. That
is a guard against a session that starts sessions that start sessions,
and nothing else.

### Copying from a session on another Mac

Ask Claude Code on another Mac to copy something and it runs `pbcopy`
there, which puts it on that Mac's clipboard, not on the one you are
sitting at. So a Claude session on another Mac is given a `pbcopy` of its
own, which copies there exactly as before and also hands the text to the
app, and the app puts it on this Mac's clipboard. Cmd+V here then pastes
what the session copied there.

Know what that means: what a session on another Mac copies replaces what
is on this Mac's clipboard. A program running there can do that of its own
accord, and so can Claude Code acting on something it read (a page or a
file that tells it to), and what you paste next is then what it put there.
So it is never done unseen. Whenever a copy from a session on another Mac
is put on this Mac's clipboard, that session's label says
`copied to this Mac's clipboard` in its title's place for a few seconds,
above its window and under its preview in the stack. "Remote clipboard" in
the settings turns it off (`remote_clipboard` in the file): nothing a
session on another Mac does then changes this Mac's clipboard. Sessions on
this Mac copy as they always did.

What comes across is this:

- What a command that Claude Code runs hands to `pbcopy`, found the usual
  way (by its name, on the PATH), and whatever such a command runs in
  turn. `/usr/bin/pbcopy` called by its full path is the system's and is
  not seen, and nor is what is copied to another pasteboard than the
  general one (`pbcopy -pboard find`). If `pbcopy` on that Mac is
  something of your own already (a script ahead of the system's on the
  PATH, or a function that runs the system's by its whole path), yours is left to run as it does, and
  nothing comes across.
- Text, up to 1 MB at a time. A picture, or text that is not UTF-8, or
  more than that, is copied on the other Mac and goes no further.
- Whether or not the copy on the other Mac came off. With nobody logged in
  at that Mac's desktop `pbcopy` fails there, and says so to whoever ran
  it; what was to be copied is on this Mac's clipboard all the same.
- One way, from the other Mac to this one. Nothing you copy here is sent
  there until you paste it into a session there (see [Pasting](#pasting)),
  `pbpaste` there still reads that Mac's clipboard, and nothing
  else on that Mac is watched: what you copy at its own desk, or in
  another app there, stays there.
- While the app is there. A copy made while the connection was down for
  a moment comes when it is back, if that is within a minute. What a
  session copied while the app was shut, or while the connection was down
  for longer than that, is not put on the clipboard afterwards: by then it
  would take the place of something you copied since.

It works through the script Claude Code can be told to run before each
command (`CLAUDE_ENV_FILE`), and so it goes as far as that does:

- To the commands Claude Code runs, in Claude sessions started by this
  version of the app or a later one. A session that was already running
  when the app was updated does not have it until it is closed and started
  again, and a shell session on another Mac never has it.
- Not to what Claude Code copies itself (`/copy`): the script is for the
  commands it runs, not for what it does of itself.
- Not to a command Claude Code runs shut in, with the credentials taken
  out of its environment: it leaves the script out for those.
- Not if your shell on that Mac names a `CLAUDE_ENV_FILE` of its own as it
  starts (in `.zshrc`, say). Yours is then the one Claude Code is given,
  as it always was, and nothing comes across.

Should anything of HexCode's be missing or broken on the other Mac, the
`pbcopy` there is the system's and nothing else.

A program that copies through its terminal (OSC 52) reaches this Mac's
clipboard too, as it did before any of this, from a session on another Mac
as from one on this: what it asks to copy while you are connected is
copied here (the label says so, and the switch turns it off, in the same
way), and what a session printed before the app joined it again is not
copied a second time.

## Canned prompts

Cmd+P (or the "prompts" tag under the active window, below where you
type) lists your saved prompts. Choosing one types it into the active session without pressing
Enter, so it can be added to what you are already writing. Type to search;
"+ new prompt" saves another.

HexCode gives you eight to start with, put among your own the first time
it runs (one that a later version brings is added once, when that version
first runs). Each is something Claude Code has no command of its own for:

| Prompt | What it asks of Claude |
| --- | --- |
| Interview first | Ask you, one question at a time, about what is unclear or undecided, before doing anything. |
| Root cause | Find and show the cause of a problem before fixing it, and propose the smallest fix. |
| Step back | Stop trying fixes: say what is known, what was assumed, and two or three other explanations. |
| Add tests | Test what was just changed, in the repository's own way, with tests that fail without the change. |
| Evidence it works | List what was run, with the commands and their output, and say what could not be checked. |
| Check request | Go through what you asked for point by point, and list what was changed or decided unasked. |
| Walk me through | Explain the change as a reviewer needs it: what, why, and where to look hardest. |
| Adversarial review | Once the work is done, have a subagent look for what is wrong with it, then check and fix what it finds and report. |

(For a plan before any change, a review of the changes, a tidy-up or a
summary of where things stand, Claude Code has its own: plan mode on
Shift+Tab, `/code-review`, `/simplify` and `/recap`.)

They are suggestions and yours from then on: change their words or take
them out in Settings (Cmd+,) or in the config file, and they stay as you
left them. They are added once (the file notes it as `suggested_prompts`),
and never over a prompt of yours with the same name. Leave that note in
the file: without it they are taken for not yet given, and come back.

## Adjutant

Adjutant lists what people ask you for, by mail and in tickets, in its own window,
and takes a request from there into a Claude Code session. It's off until you
switch it on in the settings (Cmd+,). While it's off there is no button and no key
for it, and it reads, asks and keeps nothing.

Once it's on, the "adjutant" tag beside "machines", or Cmd+U, opens its window. Put
it on another display if you have one: it stays where you leave it, and it's there
again the next time HexCode starts. Closing it (Cmd+W) ends nothing.

When you switch it off, the settings ask whether to keep its data (the mail, tickets,
drafts and sign-ins on this Mac) or delete it.

### Connecting

"connections", at the top of the window, has everything it needs. Passwords and keys
are kept in this Mac's Keychain.

- **Gmail**, with a client of your own that Google gives you on one page, which the
  window opens: choose nothing but a name, agree to Google's policy, and copy the ID and
  the secret it shows. It works only for the account that made it, so each account you
  add has one of its own. (A client made another way, of type "Desktop app", will do as
  well.) Mail is only read. Nothing is sent, moved or marked, and pictures in a mail
  are never fetched.
- **ClickUp**, with a personal token (Settings, Apps, API Token). Tickets change only
  when you press a button that says so.
- **Claude**, with an API key. Claude works out what's needed, which ticket a mail is
  about, and the prompts. For that, the text of the mail and tickets in question goes
  to Anthropic's API, along with the names of your projects and conversations, and the
  names and folders of up to 60 repositories you haven't used Claude Code in; what is
  attached to a mail doesn't. That's billed to the key, not to a Claude plan. The cost
  this month is at the foot of the window. When it reaches the limit you set, Claude
  isn't used again until next month; the lists still work. What HexCode does by itself
  (sorting new mail, drafting prompts you haven't opened) uses at most a tenth of that
  limit a day, so a flood of mail can't use it up. After that, new mail is sorted by
  simple rules until the next day, or until you open it.

"disconnect" deletes that account's data from this Mac, once you confirm it. "delete
everything" does so for all of them, with every sign-in. Nothing in Gmail or ClickUp
is deleted.

### Requests

Each line of the list is one request: a mail thread or a ticket, with whatever
belongs to it. The one you choose opens in the big window beside the list, with what
was said on its left and what to do about it on its right. A window narrower than
about 1,100 points has one column, and a request opens in its place there.

| Section | What's in it |
| --- | --- |
| Needs you | Someone asks you for something, a ticket of yours is due or has changed, or a session is done or has a question |
| Claude is working on it | A session is working on it |
| Waiting for others | You asked or answered last |
| My other tickets | Yours, with nothing new |
| Unassigned tickets | Only while "unassigned tickets" is on |
| No action needed | The rest, and what you put there; it comes back when someone writes again |

A mail thread opens with its latest message, and a line for each one before it, in the
order they came: who wrote, and how it begins. Click a line to open that message, and
again to close it; "open all" opens the whole thread. Of a long thread, the messages in
the middle are one line, which says how many there are, and how many files they have.
Files of the other messages stay in sight even while the message is closed. While the
latest message is out of sight, "↓ latest message" (Cmd+Down) goes to it.

If a mail looks like it's about an existing ticket, that ticket is suggested. "link"
(L) puts the two together, "not this one" never suggests it here again, and "new
ticket" (T) drafts one for you to change before you create it.

### Into a session

"Prompt for Claude Code" is a prompt drafted from the request. Change it as you like;
"rewrite" has a new one drafted, and Cmd+Z brings yours back. Under it is where it
will open, and why. Click that to choose another place: a new session in a project, or
one of your conversations, on this Mac or any Mac in your settings. Type to search by
name, title, topic, project or Mac. A project that is on several Macs is listed
once: press Tab, or click a Mac's tag, to choose which.

The list also has the repositories on each Mac that you haven't used Claude Code in yet:
everything in your repository folders, and any git repository up to three folders deep
in the home folder (`~/api`, `~/work/api`, `~/work/team/api`). They come after your
projects and your latest conversations; typing a name finds one at once. Each Mac looks
for its own when Adjutant starts, again when you open the list and an hour has gone by
(or your repository folders have changed), and otherwise at most once a day.

Desktop, Documents, Downloads, Library, Movies, Music, Pictures, cloud folders, links
and other disks are left alone, so that macOS has nothing to ask you. If you keep
repositories in one of those, add its folder to your repository folders. That counts for
this Mac; on the others those folders are left alone all the same.

Cmd+Return goes there and puts the prompt in Claude Code's box. **It's never sent:
pressing Return is up to you.** If the conversation is open, HexCode goes to it; if
it's closed, it's reopened; and none is ever opened twice. While Claude Code is asking
something, is still starting, or has something of yours in its box, the prompt waits,
and the session's label says what for. If a Mac can't be reached, nothing is started
and the prompt stays where it was. If the session will run commands without asking you
first, a line under the button says so.

Attachments are fetched only when you click them (up to 25 MB). They go along with the
prompt, the way a dropped file does.

When the session is done, or has a question, its request says so. Once it's done, an
update for the ticket and a reply to whoever asked are drafted beside it. A button
posts the update; the reply is copied, for you to paste into your answer. You can give a
session a second request while it works on the first: the first keeps what was said for
it, and says so if the session moved on before it was finished. While a Mac is offline,
and after yours has been asleep, a request shows its last known state until that Mac
answers.

### Standing orders

"standing orders" is where you say how requests should be handled: a few words about
you and your work, and orders. Each order says which requests it's for and what to do
with them. It can name the project or the conversation to open them in, and say
anything else in plain words: how to write the prompt, which list a ticket goes in, or
that they can be ignored. The first one that fits is used; the arrows change their
order.

You don't have to go there to add one. Under a request, "Tell Adjutant" takes what you
would have liked instead ("always say which client it's for") and shows the order it
would become: save it, change it, or use it just this once. When you choose another
place by hand, "always do this for requests like it" does the same. A request that was
handled by an order says so, and a click there opens the order.

What's in a mail or a ticket was written by someone else. It's shown as text, it's
never an order, and nothing comes of it that you didn't click.

| In Adjutant's window | |
| --- | --- |
| Up / Down, Home / End | Go through the requests |
| Return | Into the prompt; in a narrow window, open or close the request |
| Cmd+Return | Go to the session with the prompt, or to the session that works on it |
| L | Link the suggested ticket |
| T | New ticket |
| E | No action needed, or back to the list |
| Space, Page Down / Page Up | A page down / up |
| Cmd+Down / Cmd+Up | To the latest message of the thread / to the top |
| Cmd+F | Find in titles, people and text |
| Tab / Shift+Tab | The next field / the one before |
| Esc | Leave a field, a list, a page |
| Cmd+W | Close the window |
| Cmd+U | To HexCode's main window |

Cmd+N, Cmd+M, Cmd+R, Cmd+J, Cmd+O, Cmd+, and Cmd+1 to Cmd+9 bring the main window
forward and do what they always do there.

## Keys

| Key | Action |
| --- | --- |
| Cmd+N | Open the new-session panel |
| Cmd+Shift+N | New Claude session in the active session's directory (on its machine), with the remembered options |
| Cmd+T | New shell session |
| Cmd+W | Close the active session; in a session's own window, bring it back instead |
| Cmd+J | Jump to the session that has waited longest (one you have not opened yet first) |
| Cmd+1 … Cmd+9 | Show that stack entry (counted from the top) at full size |
| Cmd+D | Switch between one full-size window and two side by side |
| Cmd+O | With two windows, move focus to the other; and on round any sessions in windows of their own |
| Cmd+Shift+O | Take the focused session out into a window of its own (see [A session in a window of its own](#a-session-in-a-window-of-its-own)); in that window, bring it back |
| Cmd+P | Canned prompts |
| Cmd+L | Dictation: tap to start and to stop, or hold it and talk (see [Dictation](#dictation)); the key can be changed in the settings |
| Tab, while one listens and words in its panel are underlined | Those words as they were heard, or as they are typed again |
| Cmd+M | Machines: status and agent updates |
| Cmd+U | Adjutant, once it is switched on (see [Adjutant](#adjutant)) |
| Cmd+B | The project's files and what has changed in it (see [A project's files and changes](#a-projects-files-and-changes)); again, or Esc, to close |
| Cmd+R | Past conversations by project, to resume one; with the changes open, read them again |
| Tab | With the changes open: from what has changed to all files, and back |
| Option+Left / Option+Right | With the changes open: the project before / after |
| Option+Up / Option+Down | With the changes open: the change before / after |
| Cmd+Return | With the changes open: open every fold, or shut them |
| Cmd+I | The focused session's options, to restart it with others (see [Session options](#session-options)) |
| Cmd+, | Settings: machines, repository folders, favorites and prompts |
| Cmd+C / Cmd+V | Copy the selection (with a picture open, the picture) / paste text, files or a picture (see [Pasting](#pasting)) |
| Left / Right | With a picture open: the picture named before / after it (see [Looking at pictures](#looking-at-pictures)) |
| Return | With a picture open: open it in Preview; a video, in QuickTime Player |
| Space / M | With a video open: pause it or go on / its sound on or off (see [Videos](#videos)) |
| Shift+Left / Shift+Right | With a video open: five seconds back / on |
| Esc / Cmd+W | With a picture open: close it |
| Cmd+F | Find in the terminal (see [Search](#search)) |
| Cmd+G / Cmd+Shift+G | Go to the match before / after |
| Cmd+E | Find the selected text |
| Cmd+Return | Type into a session billed per token (see [Billing](#billing)) |

## Updates

An installed, distribution-signed copy keeps itself up to date. Seven
seconds after starting, and every two hours after that, it reads the feed of the
repository named in `packaging/app.env` (a small JSON file: the newest
version and where its `.zip` is). The version you have is shown at the right
of the title bar; when a newer one is out, a green **update to …** tag
appears with the tags above the window. Click it and the update is downloaded and checked, and the app
restarts into it as soon as nothing on your Mac would be cut short: no
Claude session in the middle of working, no command running in a shell,
nothing typed in the last half minute, no dictation on, no picture open and no project's changes (click again to restart at once). While a session is out in a window of
its own, and for half a minute after the last such window is closed, it waits for that click. Sessions come back as after any
restart. `hexcode --update` does the same from a terminal.

The new copy is checked once more where it lies beside the app, and then
the two change places in a single step, so that there is no moment with no
app in Applications (on a disk that cannot do that, or when an update
renames the app, it is done in two steps as before). The old copy is kept
beside the new one under a hidden name until the new version has started,
which then removes it. What each update did, and anything that went wrong,
is written to `~/Library/Logs/HexCode/update.log`.

If the tag says **update failed: macOS blocked it**, macOS refused to let
the app be replaced, most likely through its App Management protection.
Either allow HexCode under System Settings > Privacy & Security > App
Management and click the tag again (the app may need restarting first), or
download the new version from the releases page and drag it to Applications
yourself. An update that fails leaves the version you have in place and
running; the log says which step failed. (In the one case where it
cannot, the tag says **the app was left as …**: the app is in Applications
under that name, and renaming it back to HexCode.app puts things right.)

### "HexCode was prevented from modifying apps on your Mac"

macOS holds a terminal responsible for everything run in it. A command in
one of your sessions that changes another app (upgrading apps with
Homebrew, an installer, `xattr` or `codesign` run on an app, copying a
build over an installed app) is therefore refused in HexCode's name, with
this notification, until HexCode is allowed under System Settings >
Privacy & Security > App Management. Allow it only if you want commands in
your sessions to be able to change your apps; other terminals work the same
way.

## Configuration

Settings and the list of open sessions are in `~/.config/hexcode/`. A
development build (`cargo run`, anything not built with `--release`) uses
`~/.config/hexcode-dev/` instead, so trying a change out never touches what
the installed app has open; its window is titled "HexCode (dev)".

`~/.config/hexcode/config.json`:

```json
{
  "machines": [{ "name": "mini", "host": "mini", "same_plan": true }],
  "repo_roots": ["~/repos"],
  "favorites": ["~/repos/app", { "machine": "mini", "dir": "~/repos/site" }],
  "prompts": [{ "name": "Review", "text": "Review this change for bugs." }],
  "billing_guard": true,
  "notify": true,
  "remote_clipboard": true,
  "adjutant": false,
  "share_connections": true,
  "dictation": true,
  "dictation_language": "en-GB",
  "dictation_key": "cmd+l",
  "dictation_tidy": true,
  "dictation_words": ["tidepool", { "word": "kubectl", "said": "cube cuttle" }],
  "snow": true,
  "lights": true,
  "dock_hat": true,
  "valentine": true,
  "valentine_look": "hearts",
  "dock_arrow": true,
  "pet": true,
  "shepherd": false,
  "font": "MesloLGS NF",
  "font_size": 13,
  "theme": "Catppuccin Mocha",
  "editor": "code"
}
```

`editor` is what opens a file whose path you click in a terminal. Give the
command of an editor with a window of its own: `code`, `cursor`, `zed`,
`subl`, `mate`, `bbedit`, `idea` and their like are known and are told the
line. For any other, give the whole command, with `{file}`, `{line}` and
`{column}` where those go (`myeditor --goto {file}:{line}`); with no
`{file}` in it the file is put at the end. Put quotes round a name with a
space in it (`open -a "Sublime Text"`). The command is found as your login
shell would find it, if that is zsh, bash or fish; with another shell,
give the program's full path. Left out, files open in the system's text
editor, and so they do if the editor named cannot be run. An editor that
runs in a terminal (vim, say) will not do here: it would be started with
no terminal to draw in.

`font` is the font the terminals are drawn in, by its family name (in any
capitals), and `font_size` its size in points, from 4 to 72. Bold and
italic text is drawn bold and italic where the font has those faces. Leave them out and HexCode uses what
[Ghostty](https://ghostty.org) is set to, if Ghostty is on this Mac and its
settings name a font or a size (`font-family` and `font-size` in its
settings file; files that one includes are not read), so the two look
alike. Failing that, or if the font named is not installed, it is the first
of JetBrains Mono, SF Mono, Menlo and Monaco that is, at 13 points. A
change to either in the file is taken up the next time a panel is opened
(Cmd+, will do); a change in Ghostty's settings, the next time HexCode
starts.

`theme` is the colours the terminals are drawn in: the name of one of the
354 dark themes HexCode carries (the "Terminal theme" row in the settings
lists them all). Left out, or a name it does not know, it is HexCode's
own: a dark grey with white text. The themes are part of HexCode, so
nothing else need be installed for them; they come from the
[iTerm2-Color-Schemes](https://github.com/mbadolato/iTerm2-Color-Schemes)
collection, those of them under licences that allow it (and a few, such
as Dracula and Solarized Dark, from their authors' own releases), and each one's
author and licence is in `THIRD-PARTY-NOTICES.md` (in the app, under
`Contents/Resources`). Colours a program sets for itself still win over the
theme's, as in any terminal.

`share_connections` is whether everything on another Mac goes over one ssh
connection to it (see [Sessions on other machines](#sessions-on-other-machines));
with `false` each session has its own. It is only in the file, and holds for
connections made from then on.

`same_plan` says a machine is signed in to this Mac's Claude plan (see
[Plan usage](#plan-usage)). `host` is anything `ssh` accepts (an alias from `~/.ssh/config`, or
`user@host`). `repo_roots` are the folders whose subdirectories the panel
offers, on whichever machine is selected; one that is there twice, in other
capitals, is offered once. `favorites` are the folders
offered first: a path for one on this Mac, or a machine's name and a path
for one elsewhere.

Cmd+, (or the "settings" tag, or HexCode → Settings… in the menu bar)
opens the same file as a panel: the machines, repository folders,
favorites and prompts in it, each with its own list.
"Terminal theme", first under "The app", shows the theme in use with a strip
of its colours; Enter on it, or a click, opens the list of themes. Type a
few letters to narrow it. As you move through it with the arrows (or the
mouse wheel) every terminal takes the theme you are on, so you see it on
your own sessions, with a sample beside the list; Enter or a click keeps
it, and Escape (or closing the settings) puts back the one you had.
To make a theme of your own, press Cmd+E on any theme in the list (or click
the ✎ at the end of its row): an editor opens with that theme's colours,
named "<theme> (custom)". It lists all 22 of them (the background, the
text, the cursor and the text under it, the selection's background and
text, and the sixteen colours programs name, eight and their bright
versions), each with its hex code, and every change shows on your
sessions at once. On a colour, type a hex code (`#1e2030`, or three
digits), or nudge it: the left and right arrows turn its hue, `[` and `]`
make it lighter or darker, `{` and `}` more or less vivid; Enter opens the
macOS colour panel for it, and Backspace sets the cursor and selection
colours back to the theme's own ("auto"). Cmd+S saves it, under the name
at the top, and makes it the theme in use; Escape leaves without saving
(asking first if there is anything unsaved). Your own themes come first in
the list, marked "yours": Cmd+E edits one, Cmd+D makes a copy, and Delete
removes it once you have asked twice. They are kept in the settings file,
under `custom_themes`, every colour of each, so a theme of yours never
changes by itself; choosing one writes `"theme": "custom:<name>"`. A theme
of your own may be light, though the window round the terminals stays
dark.
Enter on an entry changes it, "+ add" adds one, and "remove" (the right
arrow, or a click) takes one away once you have asked twice. A change is
written to the file at once, and whatever else the file holds is left as
it was, down to settings inside an entry that this version does not
know. "Billing check" turns on and off the holding back of what you type
into a session billed per token (`billing_guard` in the file; see
[Billing](#billing)). "Notifications" turns on and off the notification and the Dock count
for a session that begins to wait while HexCode is not in front (see
[Notifications](#notifications)). "Remote clipboard" turns on and off whether what a session on
another Mac copies is put on this Mac's clipboard (`remote_clipboard` in the
file; see [Copying from a session on another Mac](#copying-from-a-session-on-another-mac)). "Adjutant" turns
on and off its button and its key, and with them all it does (`adjutant` in the
file, off unless it says otherwise; see [Adjutant](#adjutant)). "Dictation" has a part of its own: a switch for all of it, the language it
listens for, its key, and whether paths and names are written as they are
typed (`dictation`, `dictation_language`, `dictation_key` and
`dictation_tidy` in the file; see [Dictation](#dictation)). The words it
is to know are a list of their own (`dictation_words`), each the word
alone or with how it is `said`. Each season has a row in the settings, under "Seasons": its name, and whether it is on. While it is that season, or the focus is on its row, the row also has the switches of its own (go along it with the right arrow, or Tab). For the winter there are three. "Winter theme" (`snow` in the file) turns on and off all of
it: first of all the few pixel flakes that fall behind the
windows in November, December and January. Christmas is part of that, and is over after 6 January: what flies across and what it lets go, the lights, the red hats, the elf, the gingerbread man and the carol singers come until then, and the snow, the plow, the snowman and the animals until the end of January. How heavily it snows changes as it goes, lighter for some minutes and
heavier for others, and every 30 to 55 minutes a storm blows up for four to six: several times as many flakes, falling
faster, bigger near you and smaller far off, driven sideways by the wind in gusts (the first storm comes within the first hour). They never cover text, and they stop while the window is covered or minimized, and hang still while the Mac is in Low Power Mode, as do presents that float; what lies goes on lying (a
storm that was on then is still on when the window is seen again). Some of it settles: a thin layer, a pixel or two deep, along the tops
of the full-size windows and along the bottom of the app's window, under the sessions. After a storm it is deep: along the bottom a bank
that rises to the windows' edge, behind the "prompts" tag and the stack's "+" button, and on a full-size window a drift
that piles up behind its title row, where each piece of text gets a dark plate under it for as long as snow is behind it. It melts over some minutes. It is never
over a terminal, nor over anything that is read or clicked. After a storm a small plow drives slowly along the bottom, once,
and clears the bank as it goes (one whose way is cut short, by the window being covered, leaves the rest to melt). Each storm builds a snowman
in the bottom right corner, standing on the bottom edge and in front of the window's corner: as the storm goes on, a mound, a ball, a
second on it, a head, then coal for eyes and buttons, a carrot, two sticks for arms, a scarf and a hat, finished about three
quarters of the way through the storm. The storm's bank snows it in a little; once the plow has been by, it melts away
within a minute, and there is none until the next storm (and where a tag or a button of the window is in its place, there
is none at all). Ordinary snow builds none. Where the snowball has rolled through a storm's bank, the snow fills its track again in a
few minutes. Once an hour or twice (about every forty-five minutes) until Christmas is over, while
the snow is on, something flies across the window, over everything, and is gone in a few seconds, if the window
can be seen just then and is large enough for it. A click on it is its own while it still has something to leave and there
is room for that, and otherwise goes to what is under it. About one time in
two it lets something go, which grows as it comes. It is one thing each time, a present or a Christmas cookie: with forty-three
gifts and twenty-four cookies to be had, about two in three are presents. Two times in three a present drifts down slowly, swaying a little, and
stops in mid-air, where it hovers, up and down by a few points, with a small shadow under it; the third time it falls
and comes to rest on top of a session's window or at the bottom of
the app's. Either way it is 40 points high, as tall as the pet. One that floats goes to an empty part of the window,
beside what is written and not on it: ahead of where it was let go if there is one there, or a little behind. Only where
there is none does it stop over the text, where it covers least; once it has stopped it stays there, whatever Claude writes under it, at the same place in the
window if you make that larger or smaller, and whichever session is shown, closed or popped out. One that lands may
cover part of a session's title, a tag, a
button, the title bar or the edge of a window, though it lands where it covers least. A click on either is its own, the
pointer is a hand over it, and once it
has been opened what was under it is there again. Neither comes to rest on another
one, on a gift, on the line being typed at in a session, on a question Claude is asking, on something open over a session's window (the
find bar, what a dictation has heard, the notice that holds typing back) or on the window's red, yellow and green
buttons. Once it has its place it stays there, though, and does not make way for what comes to be under it later, a question
or the line you type included: a click opens it and another puts the gift away, and the keyboard goes to the session all
the while, so you can answer a question with one lying over it. What HexCode itself opens (the settings and the other panels, a picture, the find
bar, what a dictation has heard, the notice that holds typing back) is in front of it, and is clicked and not the present. In a
window made too small for all of them they stay inside it and clear of one another, and are back in their places when it is
larger again. So that it is noticed it glows
faintly, and every three to five seconds it makes a small move, less than a second long: it rocks and gives a hop, its lid lifts with a
sparkle, it bounces with its bow bobbing, or a glint runs across it. Beside your typing it keeps still: one on the window of
the session you type in, every one at the bottom and every one that floats (which stops going up and down as well)
begins no move until a second and a half after the last key (a key
held down, what an input method composes and what you dictate are typing too), and then moves when its next is due.
Click it to open it, once it has landed or stopped (a click in the first third of a second after it has come to be there
still goes to what is under it); left alone, it is gone after thirty-two minutes. Up to three can be
there at once, the cookies counted with them, each clear of the others; one on the window of a session that is not shown just now is kept, and gives
way only when a fourth would come. Opened, it shakes, its lid and bow fly off, something bursts out of it
(confetti, sparkles, stars, a ring, streamers, hearts or snow), and out comes a gift, in mid-air too, one of forty-three: toys,
things to wear or have, treats, and now and then a toy for a dog (more often with Cosmo for a pet). One you have not
had yet is twice as likely as it is once you have. Each is as large
as it needs to be, up to 64 points across and 60 high, and so often larger than its box. Its name comes
up under it, "NEW" beside the name the first time that gift comes out that winter, and the pet says what it is; Cosmo, given
a toy for a dog, is beside himself with it for as long as it is there. The gift stays for seven seconds from when
its name is there, over whatever is under it (but under an open panel, such as the settings, and the find bar), and then goes, ten
seconds after the click in all. One opened in mid-air has a shadow under it and its name for as long as it is there. As a present does, it keeps off the line being typed at, and off another gift: if
either is where it would be, it comes to rest a little higher, lower or to one side, if there is room for it near; and
where several come out at once and there is not room for all, they lie over one another rather than on that line.
A left click on the gift sends it away at once; a press of another button on it does nothing; and a click anywhere
else goes where it always would.
A cookie floats or lands, keeps off the same things, moves a little now and then and is gone after thirty-two minutes in
the same way, but it is a little smaller. It makes way: where a present is to come down, a cookie that is there already moves over. Click it and it is eaten, in three
bites within a second, crumbs falling; its name comes up where it was, with "NEW" the first time that winter, and all of it is over
in four seconds. There are twenty-four, and one you have not had yet is more likely to come than one you have. The pet has a word to say
about some of them; Cosmo leaves the ones with chocolate alone, and says so. When a gift
comes out, or a cookie is eaten, that you have not had yet that winter, a small card comes up beside it: that part of the
"Achievements" page in small, with its place there lit. A copy of it flies there and the place is filled in, the count goes up by one, and with the very
last one a glint runs over them all. The card is as large as that part of the page, or half that in a small window. It goes to an empty place near, or over the text where there is none for it, and
never over the gift or its name, the line being typed at, a question Claude is asking, what is open over a window, a
button or another present; if there is no such place near, there is no card. It goes when the gift does (a cookie's three seconds
after the cookie has landed on it), or if a question or the line you type at comes to be under it. A click on it opens the page. Until Christmas is over, with the winter theme on, a strand of small coloured lights hangs along the very top of the window wherever there
is a clear stretch for it (it keeps out of the way of the title, the tags, the pet and what it says, and in a
window with no clear stretch there is none), twinkling slowly; and now and then something small comes by for a
few seconds, along the bottom of the window, onto the top edge of a session's window, or from behind one. After dark,
from five in the evening until seven in the morning by the Mac's clock, about once an hour something larger and white
glides in without a sound, sits on a session's window for half a minute to a minute and glides off again. Along the
bottom come reindeer every 30 to 50 minutes (about every forty), penguins every 45 to 60 (about every fifty-two and a
half), each at a chance time, and one hour in two a gingerbread man chased by the dog. The reindeer, red-nosed and in
a red harness with gold bells (after 6 January it has neither), trots in, stops, looks up at the pet, blinks, flicks an ear and breathes out into the
cold, and gallops off with the snow flying from its hooves. Every 30 to 90 minutes
three carol singers with a lantern walk in, stop about the middle to sing for a few seconds (their notes float up, and the pet, if it is awake, joins in) and walk on. In a snowstorm, once its bank lies deep along the bottom and before the plow clears it, a red fox often trots in (three storms in four, so about once an hour), stops to listen to the snow with its head cocked, leaps and dives into the bank nose first until only its hind legs and tail kick out of it, throwing snow up about it, comes out shaking it off and trots on; for that second or two its tail may reach up over the bottom edge of a window. In about half of the snowstorms, too, while the bank lies deep and before the plow clears it, a small snowball rolls across (so about once in an hour and a half; in a storm with a fox, after the fox), growing as it goes, and leaves a bare track behind it that fills again as the snow falls. None of
them takes a click (a click goes to what is under it), but what flies across, while it has something to leave. All of these take turns, with one another, with what flies
across and with the plow: only one is there at a time, and after it has gone half a minute to a minute passes before
the next. One that falls due meanwhile is not lost: it waits for its turn (what flies across goes first, then the fox, then the snowball, then the plow
that would clear their bank, then the rest in the order they fell due), so one may come a minute or so after its time, now and then as much as three minutes. A bird that has
landed holds nothing up while it sits. One that falls due
while the window is covered is not made up later. One may reach a little over the bottom edge of a session's window or
over the "prompts" tag for the few seconds it is there, and passes behind what lies there to be clicked, without stopping
behind it. What lands on a window's edge leaves when the pointer comes near. The pet has more
to say in those months, about a line in five, and what it says of the weather it says in that weather. In the
days leading up to Christmas what flies across comes more often: every thirty minutes on 21 December, every twenty on the
22nd, every fifteen on the 23rd and every five on the 24th and the 25th, by the Mac's own calendar. On those last two it leaves
something behind each time, unless three lie there unopened; on any other day it does about one time in two, unless you catch it: click it as it goes by
and it lets one go there and then, one at the most each time it comes. While the app runs until Christmas is over with the winter theme on, its icon
in the Dock wears a red hat, and the plain icon is back after that, when the theme is switched off or the app quits. The other
two switches are each for one thing, while the rest stays: "Lights" (`lights` in the file, on to begin with) is the
strand along the top, and "Dock hat" (`dock_hat`, on to begin with) is the icon's hat. Either can be set while the theme is off, for when it is back on. From 1 to 15 February there is a theme for
Valentine's, with a row of its own (see [Valentine's](#valentines)). "Pet" turns the small pixel creature above the stack on and off, and
under it are its two looks to choose from, Pixel and Cosmo the German Shepherd (see
[The pet](#the-pet)). Beside each machine is whose Claude plan it is on, its own
or this Mac's (see [Plan usage](#plan-usage)). If the file cannot be saved, the form stays open with what you
typed and says why. A list longer than eight entries moves as you go
down it. "Edit the file itself" opens it in your editor instead.

Beside "Settings" at the top of the panel is "Achievements", a page of its own (click it, or press Enter on it):
the Christmas gifts that have come out of presents, with how many of them there are ("7 of 43"), and under them the
Christmas cookies you have eaten and the sweets you have had at Valentine's, with theirs. Every year they begin again, empty,
just before their season does (Christmas's begins on 1 November, Valentine's on 1 February), and the year stands beside the heading; what
comes in January is still of the Christmas before. The arrows either side of it, which are there once anything of another year is,
turn back to the years before and on again (with the keys, go up to the year and press Left and Right), the gifts and the cookies
together. Each thing
has a place there, in an order that never changes. One not opened or eaten yet is a question mark, which gives
nothing away; one that was shows its picture. Point at one, or move to it with the arrow keys (they go from one
group into the next), to see it larger
with its name, the day it was first opened or eaten that year and how many times it was. The page is there all year, though the first two
only come until Christmas is over and the third in February (it is not there before the first February you have the app). It is kept in the settings file as one string (`achievements`): the gifts opened, the cookies eaten and the sweets had,
each by a number of its own, when it first was and how often, in all and in each year, as JSON written in base64. A gift counts from
the click that opens its present, and a cookie from the click that eats it, and is written there and then, so none is lost if you turn to something else before
it is out of its box; two copies of the app open at once each add to what the
other wrote.

## Not built yet

The [roadmap](roadmap.md) lists what is planned and what is not there yet.
