#!/usr/bin/env python3
"""Make THIRD-PARTY-PACKAGES.md: what HexCode is built from that others made.

Every Rust package that is compiled into the app for a Mac, with its version,
its licence and where it comes from, and then the text of every licence as
its package has it. Before them the Ghostty terminal core and what that
brings with it, whose texts are kept in packaging/notices/: they are fetched
as it is built, and are in no Rust package.

A package that may be had under one of several licences is had under MIT
where that is among them, else under Apache-2.0. A package that comes without the text of its
licence is listed with its authors.

    scripts/packages.py          write the file
    scripts/packages.py --check  say whether it is as it would be written

Run it after `cargo update`. Needs cargo, and nothing but Python's own
library.
"""

import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FILE = os.path.join(ROOT, "THIRD-PARTY-PACKAGES.md")
TARGET = "aarch64-apple-darwin"
CORE = [
    ("ghostty", "Ghostty (its terminal core, libghostty-vt)", "MIT",
     "https://github.com/ghostty-org/ghostty"),
    ("simdutf", "simdutf", "MIT", "https://github.com/simdutf/simdutf"),
    ("highway", "Highway", "BSD-3-Clause", "https://github.com/google/highway"),
    ("uucode", "uucode", "MIT, with parts under MIT and Unicode-3.0",
     "https://github.com/jacobsandlund/uucode"),
]
IS_LICENCE = re.compile(r"^(licen[sc]e|copying|notice|unlicense|copyright)", re.I)
MIT = "permission is hereby granted, free of charge"
APACHE = "apache license version 2.0"


def cargo(*args):
    run = subprocess.run(["cargo", *args], cwd=ROOT, check=True, capture_output=True, text=True)
    return run.stdout


def compiled_in():
    """The names and versions of the packages that end up in the app."""
    tree = cargo("tree", "--locked", "--target", TARGET, "-e", "normal,no-proc-macro",
                 "--prefix", "none", "-f", "{p}")
    found = set()
    for line in tree.splitlines():
        words = line.replace("(*)", "").split()
        if len(words) >= 2 and words[0] != "hexcode":
            found.add((words[0], words[1].lstrip("v")))
    return found


def texts(folder):
    """The licence files of a package, by name."""
    out = {}
    for name in sorted(os.listdir(folder)):
        path = os.path.join(folder, name)
        if IS_LICENCE.match(name) and os.path.isfile(path):
            with open(path, encoding="utf-8", errors="replace") as file:
                out[name] = file.read().strip()
        elif IS_LICENCE.match(name) and os.path.isdir(path):
            for inner, text in texts_in(path):
                out[f"{name}/{inner}"] = text
    return out


def texts_in(folder):
    for name in sorted(os.listdir(folder)):
        path = os.path.join(folder, name)
        if os.path.isfile(path):
            with open(path, encoding="utf-8", errors="replace") as file:
                yield name, file.read().strip()


def chosen(licence, found):
    """Of a package's texts those that go with it."""
    if " AND " in licence:
        return found
    for name, words in (("MIT", MIT), ("Apache-2.0", APACHE)):
        if name in re.split(r"[ /()]+", licence):
            its = {file: text for file, text in found.items()
                   if words in " ".join(text.lower().split())}
            if its:
                return its
    return found


def made():
    data = json.loads(cargo("metadata", "--locked", "--format-version", "1",
                            "--filter-platform", TARGET))
    wanted = compiled_in()
    packages = [p for p in data["packages"] if (p["name"], p["version"]) in wanted]
    packages.sort(key=lambda p: (p["name"].lower(), p["version"]))
    assert len(packages) == len(wanted), "a package is missing: run cargo fetch"

    lines = [
        "# What HexCode is built from",
        "",
        "Made by `scripts/packages.py`; not to be edited by hand. The terminal",
        "themes are in `THIRD-PARTY-NOTICES.md`. A package that may be had under",
        "one of several licences is had under MIT where that is among them, and",
        "else under Apache-2.0.",
        "",
        "## The terminal core",
        "",
    ]
    for _, name, licence, home in CORE:
        lines.append(f"- [{name}]({home}): {licence}")
    lines += ["", "## Rust packages", ""]

    by_text, without = {}, []
    for package in packages:
        licence = package["license"] or "see its text"
        home = package["repository"] or f"https://crates.io/crates/{package['name']}"
        label = f"{package['name']} {package['version']}"
        lines.append(f"- [{label}]({home}): {licence}")
        found = chosen(licence, texts(os.path.dirname(package["manifest_path"])))
        if not found:
            authors = ", ".join(re.sub(r"\s*<[^>]*>", "", a) for a in package["authors"])
            without.append(f"- {label}: {licence}" + (f", by {authors}" if authors else ""))
        for text in found.values():
            key = " ".join(text.split())
            by_text.setdefault(key, (text, []))[1].append(label)

    if without:
        lines += ["", "These come without the text of their licence (the MIT License, which",
                  "each may be had under, is among the texts below):", "", *without]
    lines += ["", "## The texts", ""]
    for key, name, _, _ in CORE:
        with open(os.path.join(ROOT, "packaging", "notices", f"{key}.txt"), encoding="utf-8") as file:
            lines += [f"### {name}", "", "~~~", file.read().strip(), "~~~", ""]
    for text, whose in sorted(by_text.values(), key=lambda one: one[1][0].lower()):
        lines += [f"### {', '.join(dict.fromkeys(whose))}", "", "~~~", text, "~~~", ""]
    return "\n".join(line.rstrip() for line in "\n".join(lines).split("\n")).rstrip() + "\n"


def main():
    text = made()
    if sys.argv[1:] == ["--check"]:
        with open(FILE, encoding="utf-8") as file:
            if file.read() != text:
                sys.exit("THIRD-PARTY-PACKAGES.md is not up to date: run scripts/packages.py")
        return
    with open(FILE, "w", encoding="utf-8") as file:
        file.write(text)
    print(f"wrote {FILE}")


main()
