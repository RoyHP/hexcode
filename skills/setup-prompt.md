# Setting up the `hexcode-session` skill

The skill tells a Claude Code session how to start another session through
HexCode's agent (see "Sessions started from another session" in
`docs/guide.md`). It is set up once on each Mac that is to be asked: the
Macs whose sessions you talk to from Claude Remote, which are Macs HexCode
reaches as other machines. The Mac HexCode itself runs on has no agent,
and is not one of them.

Paste what is below the line into a Claude Code session on such a Mac.
First change the two example lines in step 3 to your own other machines,
a name and what you give `ssh` for each, or take step 3 and step 4 out if
sessions are only ever to be started on the Mac that is asked. The file
that step 3 writes is yours and stays on that Mac; it is no part of
HexCode.

After HexCode has brought a Mac's agent up to date, step 2 again brings
the skill up to date with it. `machines.txt` is left as it is.

---

Set up HexCode's session skill on this machine. Do these steps and no
others, start no session, and tell me what each step printed.

1. Run `"$HOME/.local/share/hexcode/hexcode-agent" skill | head -3`. It
   should print `---` and then a line beginning `name: hexcode-session`.
   If it does not, stop there and tell me: the agent on this machine is
   missing or from before it could do this, and I have to bring it up to
   date from HexCode (the machines view, Cmd+M) first.

2. Put the skill where Claude Code looks for mine:

       mkdir -p ~/.claude/skills/hexcode-session
       "$HOME/.local/share/hexcode/hexcode-agent" skill > ~/.claude/skills/hexcode-session/SKILL.md

3. Write `~/.claude/skills/hexcode-session/machines.txt` with exactly
   these lines, one for each of my other machines: a name, then what to
   give `ssh`.

       mini    user@mini.local
       studio  user@studio.local

4. For each of those lines, run

       ssh -o BatchMode=yes -o ConnectTimeout=8 ADDRESS '"$HOME/.local/share/hexcode/hexcode-agent" started'

   and tell me what it said. `no sessions started this way are running
   here`, or a list of sessions, is the good answer. If a machine does not
   answer, asks for a password, or says `usage:`, do not try to put it
   right: tell me which machine and what it said.

5. Tell me the skill is in place, and that sessions started on this
   machine from now on have it.
