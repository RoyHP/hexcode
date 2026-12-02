<p align="center"><img src="logo.png" width="128" alt="HexCode"></p>

# HexCode

A native macOS app for running many [Claude Code](https://claude.com/claude-code)
sessions at once: one or two at full size, every other one live in a stack at
the side, grouped by project, so you can see at a glance which are working
and which are waiting for you. Sessions can also run on other Macs you can
reach over ssh, and keep running there while this one sleeps.

## Install

1. Download **[HexCode.dmg](https://github.com/RoyHP/hexcode/releases/latest/download/HexCode.dmg)**.
2. Open it and drag HexCode onto Applications.
3. Open HexCode from Applications.

It needs a Mac with Apple silicon, macOS 13 or later, and Claude Code
installed (the `claude` command).

## Updates

HexCode keeps itself up to date. When a newer version is out, a green
**update to …** tag appears at the top of the window: click it, and the app
downloads the update, checks that it is genuine, and restarts into it once
no session is in the middle of working. Your sessions come back as they
were.

This repository holds the releases; the source is not published yet.
