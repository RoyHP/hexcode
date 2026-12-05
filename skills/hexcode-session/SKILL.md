---
name: hexcode-session
description: Start one more Claude Code session on this machine, or on another of the owner's machines, through HexCode's agent, so that the owner can reach it from Claude Remote and finds it in HexCode. Use only when the owner asks for a session to be started, or for a past conversation to be opened in a session of its own.
---

# Starting a session through HexCode's agent

HexCode's agent can start one more Claude Code session on the machine it is
on. The session runs by itself, with remote control on, and HexCode shows
it in its stack the next time it looks at that machine.

## Before anything

- Use this only when the owner asks for it. Never start a session on your
  own idea, and never start more than the owner asked for.
- A session started this way **skips permission prompts** and has remote
  control on. Neither can be turned off here. If the owner seems not to
  know that, say so before you start it.
- Start nothing until you know the machine and the folder. If either is
  unclear, ask.

The agent is `"$HOME/.local/share/hexcode/hexcode-agent"` on every machine
that has it. Below it is written `AGENT`.

## How a command is written

Every value goes inside single quotes, as it stands, on this machine and on
another alike: `--dir '~/work/storefront'` (the agent reads the `~` itself).
A value with a quote of either kind, a dollar sign, a backtick, a backslash
or a line break in it is not passed at all, in any form: tell the owner, and
ask for a plainer name, or for the folder under another name.

## 1. Which machine

No machine named means this one, and the command is run as written. The
owner's other machines are listed in `${CLAUDE_SKILL_DIR}/machines.txt`, one
to a line: a name, then what to give `ssh`. If the owner names a machine
that is not there, ask; do not guess an address. An address is used only as
it stands there, and only if it has no space in it and does not begin with
a dash. On another machine a command is run as

    ssh -o BatchMode=yes -o ConnectTimeout=8 ADDRESS "~/.local/share/hexcode/hexcode-agent …"

with the whole command for that machine inside double quotes, and the values
inside it in single quotes as ever. A folder is written as the owner would
write it there; `~` is that machine's home.

## 2. What model and effort

Unless the owner names a model or an effort, the new session has yours.
Find them here, on this machine, even when the session is for another:

    AGENT whoami --json

That says `model` and `effort` when it can. Where it cannot (`"known":
false`, or there is no agent here), use the model you are, by its exact id,
and this effort: `${CLAUDE_EFFORT}` (if that still reads as a dollar sign
and a name in braces, it was not filled in: say nothing of effort). Where
`whoami` gives no model or no effort, leave that one out.

What the owner says goes before all of that. Say nothing of the
auto-compact window unless the owner named one: it is then the model's
largest.

## 3. A past conversation, if one is asked for

A new conversation is the default. Only when the owner asks for an earlier
one, list that folder's conversations on the machine the session is for:

    AGENT conversations --dir 'FOLDER' --json

Each has an `id`, and up to four short lines: `name`, `summary`, `first`
(the first thing asked) and `last`, with `ago` for when it was last used and
`open` if a session has it open now. Match what the owner said against
those. Add `--limit 300` if it is not among the newest.

- Exactly one fits clearly: use its `id`.
- None fits, or several do: show the owner the likely ones (what each is
  called and how long ago) and ask which. Never pick one for them.
- One that is `open` cannot be opened again: say which session has it.

## 4. Start it

    AGENT start --dir 'FOLDER' --model 'MODEL' --effort 'EFFORT' --json

and as wanted: `--name 'NAME'` (what the session is called, in Claude Remote
too; left out, it is the folder's name), `--resume 'ID'` (the conversation
from step 3), `--autocompact '400k'`. Nothing else is taken.

It waits up to half a minute for Claude Code to come up, and prints what it
started.

## 5. Tell the owner

Always say, from what was printed: the session's **name** (that is what to
look for in Claude Remote), the **machine**, the **folder**, the **model**
and the **effort**, and where a model or effort was left to Claude Code's
own choice, that. If there is a `note`, pass it on in full: it says when
Claude Code has not answered yet, or remote control is not on yet, and what
to do about it.

## When it does not work

- `usage: hexcode-agent …`, or the program is not there: the agent on that
  machine is missing or from before this could be done. The owner brings it
  up to date from HexCode (the machines view, Cmd+M).
- `no such folder`: ask the owner for the folder.
- `no past conversation with that id in that folder`: go back to step 3.
- `that conversation is open …`: tell the owner where.
- `… sessions started this way are already running here`: do not work
  round it. `AGENT started` lists them and `AGENT end --id ID` ends one;
  ask the owner which to end, if any.
- `ssh` could not connect: say what it said. Do not try other addresses.
