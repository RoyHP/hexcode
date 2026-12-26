#!/usr/bin/env python3
"""Make HexCode's built-in terminal themes from the iTerm2-Color-Schemes project.

The themes are the files in that project's ghostty/ folder (the same ones
Ghostty ships), at one fixed commit. This reads them and writes two files
that are committed with the app:

    src/theme/themes.txt     every theme kept, one per line, compiled in
    THIRD-PARTY-NOTICES.md   each theme kept, its licence, where it comes
                             from and its author's copyright line, and the
                             full text of every licence they are under

from a third, also committed, that it makes only when asked (--gather):

    scripts/theme-notices.json   for each theme that could be kept, the
                                 licence file found at its source, and the
                                 copyright lines in it; or why none was

    scripts/themes.py COMMIT             fetch the project at COMMIT from GitHub
    scripts/themes.py COMMIT --from DIR  use a copy of the project already in DIR:
                                         a git checkout must be at COMMIT; any
                                         other copy is taken to be, and the
                                         files made say it was not checked
    ... --gather [--cache DIR]           first look for every theme's licence
                                         at its source, over HTTPS; what is
                                         fetched is kept in DIR, so that a
                                         second run asks for nothing again

Running it again with another commit (and --gather, for themes new since)
is how the themes are brought up to date. Without --gather it needs no
network but to fetch the project, and none with --from. It needs nothing
but Python 3.

Which themes are kept:

  - Only those whose licence, as the project's licenses.yml records it, is
    one of LICENCES, or lets one be chosen ("MIT OR Apache-2.0"): MIT, the
    licences as free as it or freer, and Apache 2.0. The project as a whole
    is MIT, but each theme belongs to its author, and many are under other
    terms or none that are known: those are left out. For a theme under
    Apache 2.0, the NOTICE file at the top of its source, if there is one,
    is passed on as it is, and the notices say the theme was changed: it
    was converted into HexCode's own colour format.
  - Only those whose licence could be confirmed: a licence file at the
    theme's source (its repository, or its author's own site), of the
    licence licenses.yml says. Its copyright lines go into the notices as
    they are written. A theme the project's own maintainer made is under
    the project's own licence, which is his. Where there is no source, no
    licence file there, or another licence in it, the theme is left out;
    a page that only names a licence (a catalogue of themes, say) is not a
    licence file, and neither is the project's own LICENSE found again in a
    fork or an author's copy of the project: it covers the collection and
    leaves each theme to its author.
  - Only dark ones. A theme is light when black text on its background
    stands out more than white text does: when the background's relative
    luminance (as WCAG works it out) is above LIGHT_ABOVE, where the two
    contrasts are equal. Light themes are left out.
  - Only files that can be read fully: a background, a foreground and all of
    palette 0 to 15, every colour a six-digit hex. Any other is left out and
    named.

Besides the collection's, a few themes come from their authors' own
repositories (EXTRAS), where the collection has them under a licence that
cannot be used or none that is known, but their authors publish them under
MIT themselves. Each is pinned to a commit of its repository: the file its
colours come from, and its licence. --gather fetches and checks them, and
keeps their colours in theme-notices.json with the rest; each replaces any
theme of the collection with the same name. The same dark-only rule holds.

Names are shown on screen, so control characters are taken out of them.
What is left out, and why, is printed.
"""
import argparse
import hashlib
import html
import io
import json
import os
import re
import subprocess
import sys
import tarfile
import tempfile
import time
import unicodedata
import urllib.error
import urllib.parse
import urllib.request

REPO = "mbadolato/iTerm2-Color-Schemes"
# Where black and white text contrast equally with a background:
# (L + 0.05) / 0.05 == 1.05 / (L + 0.05).
LIGHT_ABOVE = (1.05 * 0.05) ** 0.5 - 0.05
# Licences a theme may be under to be kept: MIT, and those that ask no
# more of whoever passes the theme on (ISC and Zlib ask the same: their
# notice kept), or nothing at all (0BSD, the Unlicense, CC0). And Apache
# 2.0, which asks two things more, both met in the notices: the source's
# NOTICE file, where it has one, passed on, and a word that the theme was
# changed. WTFPL, as free in spirit, is not here: it is not a licence the
# open-source definitions accept, and says nothing of warranty. Where a
# theme may be had under more than one, the first of these found is used.
LICENCES = ["MIT", "ISC", "Zlib", "0BSD", "Unlicense", "CC0-1.0", "Apache-2.0"]
ALLOWED = set(LICENCES)
# The licence texts the notices give in full, as SPDX keeps them.
SPDX_TEXT = "https://raw.githubusercontent.com/spdx/license-list-data/main/text/{}.txt"
TEXTS = LICENCES
# Where Apache 2.0 has a source keep what must go with the work.
NOTICE_FILES = ["NOTICE", "NOTICE.txt", "NOTICE.md"]
CONVERTED = "converted from the source's files into HexCode's own colour format"
NOTICES = os.path.join(os.path.dirname(os.path.abspath(__file__)), "theme-notices.json")
# The project's maintainer: his themes are under the project's licence.
MAINTAINER = "Mark Badolato"
# Seconds between two requests to a site, when gathering.
GENTLE = 0.4
# The colours of a line after the name, in this order. Background,
# foreground and the 16 are always there; the last four may not be.
OPTIONAL = ["cursor-color", "cursor-text", "selection-background", "selection-foreground"]
NONE = "-"

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)

# Themes taken from their authors' own repositories rather than from the
# collection, which has them under a licence that cannot be used or under
# none that is known. Every one is MIT where its author keeps it, and is
# pinned to a commit there: "colours" is the file its colours are read
# from, "licence" its licence file. Gruvbox's repository has no licence
# file; its package.json says "MIT" and names its author, and for these two
# that is taken as the licence. Their colours are the collection's own
# files, which are made from Gruvbox, checked colour by colour against the
# palette Gruvbox itself sets out.
GRUVBOX = {
    "repo": "morhetz/gruvbox",
    "commit": "697c00291db857ca0af00ec154e5bd514a79191f",
    "declared": "package.json",
    "author": "Pavel Pertsev",
    "copyright": "Copyright (c) Pavel Pertsev",
    "palette": "colors/gruvbox.vim",
}
EXTRAS = [
    {
        "name": "Dracula",
        "repo": "dracula/ghostty",
        "commit": "b0e64590232331d9837c82cc1c5138e11ea39f76",
        "colours": "dracula",
        "licence": "LICENSE",
        "copyright": "Copyright (c) 2023 Dracula Theme",
    },
    {
        "name": "Solarized Dark",
        "repo": "altercation/solarized",
        "commit": "62f656a02f93c5190a8753159e34b385588d5ff3",
        "colours": "README.md",
        "licence": "LICENSE",
        "copyright": "Copyright (c) 2011 Ethan Schoonover",
    },
    {"name": "Gruvbox Dark", "collection": "Gruvbox Dark", **GRUVBOX},
    {"name": "Gruvbox Dark Hard", "collection": "Gruvbox Dark Hard", **GRUVBOX},
]


def fetch(commit):
    """The files wanted from the project at a commit, by their path in it."""
    url = f"https://codeload.github.com/{REPO}/tar.gz/{commit}"
    print(f"fetching {url}", file=sys.stderr)
    request = urllib.request.Request(url, headers={"User-Agent": "themes.py"})
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            data = response.read()
    except (OSError, ValueError) as e:
        raise SystemExit(f"cannot fetch the project at {commit}: {e}")
    files = {}
    try:
        with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as tar:
            for member in tar:
                if not member.isfile():
                    continue
                # The tarball puts everything in one folder named after the commit.
                path = member.name.split("/", 1)[-1]
                if wanted(path):
                    files[path] = tar.extractfile(member).read()
    except (tarfile.TarError, OSError, EOFError) as e:
        raise SystemExit(f"what came for {commit} is not the project: {e}")
    return files


def local(folder):
    """The files wanted from a copy of the project in a folder."""
    if not os.path.isdir(folder):
        raise SystemExit(f"--from {folder}: no such folder")
    files = {}
    try:
        for path in ["LICENSE", "licenses.yml"]:
            with open(os.path.join(folder, path), "rb") as file:
                files[path] = file.read()
        for name in os.listdir(os.path.join(folder, "ghostty")):
            full = os.path.join(folder, "ghostty", name)
            if os.path.isfile(full):
                with open(full, "rb") as file:
                    files["ghostty/" + name] = file.read()
    except OSError as e:
        raise SystemExit(f"--from {folder}: not a copy of the project: {e}")
    return files


def checked_out_at(folder, commit):
    """Whether the copy in a folder is known to be at the commit: True when
    it is a git checkout of it, None when it is not a git checkout (so the
    commit is only as given). A checkout of another commit is refused."""
    if not os.path.exists(os.path.join(folder, ".git")):
        return None
    try:
        head = subprocess.run(
            ["git", "-C", folder, "rev-parse", "HEAD"],
            capture_output=True, text=True, check=True,
        ).stdout.strip()
    except subprocess.CalledProcessError as e:
        said = (e.stderr or "").strip().splitlines() or [f"exit status {e.returncode}"]
        raise SystemExit(f"--from {folder}: a git checkout whose commit cannot be read: {said[-1]}")
    except OSError as e:
        raise SystemExit(f"--from {folder}: a git checkout whose commit cannot be read: {e}")
    if head != commit:
        raise SystemExit(f"--from {folder}: checked out at {head}, not {commit}")
    return True


def wanted(path):
    if path in ("LICENSE", "licenses.yml"):
        return True
    return path.startswith("ghostty/") and "/" not in path[len("ghostty/"):]


def unquote(text):
    """A YAML scalar as licenses.yml writes them: plain, '...' or "..."."""
    text = text.strip()
    if len(text) >= 2 and text[0] == text[-1] == "'":
        return text[1:-1].replace("''", "'")
    if len(text) >= 2 and text[0] == text[-1] == '"':
        return text[1:-1].encode("latin-1", "backslashreplace").decode("unicode_escape")
    return text


def unclosed(value):
    """Whether a value begins a quoted scalar that goes on past its line."""
    value = value.strip()
    if not value or value[0] not in "'\"":
        return False
    body = value[1:]
    if value[0] == "'":
        body = body.replace("''", "")
    else:
        body = body.replace("\\\\", "").replace('\\"', "")
    return value[0] not in body


def licences(text):
    """Each theme's name in licenses.yml, with its licence and source.

    Only what the file holds is read: a name at the start of a line, and
    under it `key: value` lines. A quoted value may go on over the lines
    after it, folded as YAML folds it (a blank line is a line break, any
    other break a space). Anything else stops the script: better than
    reading a licence wrong."""
    out = {}
    name = None
    lines = text.splitlines()
    at = 0
    while at < len(lines):
        line = lines[at]
        at += 1
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        if not line[0].isspace():
            if not line.rstrip().endswith(":"):
                raise SystemExit(f"licenses.yml: cannot read {line!r}")
            name = unquote(line.rstrip()[:-1])
            out[name] = {}
            continue
        if name is None or ":" not in line:
            raise SystemExit(f"licenses.yml: cannot read {line!r}")
        key, value = line.strip().split(":", 1)
        value = value.strip()
        while unclosed(value):
            if at >= len(lines) or (lines[at] and not lines[at][0].isspace()):
                raise SystemExit(f"licenses.yml: a quote is not closed under {name!r}")
            more = lines[at].strip()
            at += 1
            value += "\n" if not more else ("" if value.endswith("\n") else " ") + more
        out[name][key.strip()] = unquote(value)
    return out


def choices(licence):
    """The licences an SPDX expression lets one choose between: one, or
    several for "A OR B". One with AND, or anything else, is none."""
    if not licence or "AND" in licence.split() or "WITH" in licence.split():
        return []
    return [part.strip("() ") for part in licence.split(" OR ")]


def allowed(licence):
    """Whether a licence expression lets the theme be taken under one of
    the licences kept."""
    return any(choice in ALLOWED for choice in choices(licence))


# ---- gathering what each theme's author says ------------------------------


class Web:
    """Fetching over HTTPS, gently, with everything kept on disk: a page or
    file once fetched (or found not to be there) is not asked for again."""

    def __init__(self, cache):
        self.cache = cache
        os.makedirs(cache, exist_ok=True)
        self.last = 0.0
        self.asked = 0

    def get(self, url):
        """The text at a URL, or None if there is none there."""
        if not url.startswith("https://"):
            return None
        key = os.path.join(self.cache, hashlib.sha256(url.encode()).hexdigest())
        if os.path.exists(key + ".none"):
            return None
        if os.path.exists(key):
            with open(key, "rb") as file:
                return file.read().decode("utf-8", "replace")
        time.sleep(max(0.0, self.last + GENTLE - time.monotonic()))
        self.last = time.monotonic()
        self.asked += 1
        request = urllib.request.Request(url, headers={"User-Agent": "themes.py"})
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                data = response.read()
        except urllib.error.HTTPError as e:
            if e.code in (404, 410):
                open(key + ".none", "w").close()
                return None
            raise SystemExit(f"{url}: {e}")
        except OSError as e:
            raise SystemExit(f"{url}: {e}")
        with open(key, "wb") as file:
            file.write(data)
        return data.decode("utf-8", "replace")


# Where a repository's licence may be, in the order they are looked for.
LICENCE_FILES = [
    "LICENSE", "LICENSE.md", "LICENSE.txt", "LICENCE", "LICENCE.md", "license",
    "license.md", "license.txt", "LICENSE-MIT", "LICENSE-MIT.md", "LICENSE-MIT.txt",
    "LICENSE.MIT", "MIT-LICENSE", "MIT-LICENSE.txt", "COPYING", "UNLICENSE",
    "LICENSE-APACHE",
]


def flat(text):
    """Text to compare: small letters, single spaces, no markdown marks."""
    text = re.sub(r"[*_#>`]", " ", text.lower())
    return " ".join(text.replace("’", "'").split())


def kinds(text):
    """Which of the licences known here a text holds: a file may hold more
    than one (its own, and those of things it takes in)."""
    t = flat(text)
    found = []
    if "permission is hereby granted, free of charge" in t and (
        "the above copyright notice and this permission notice shall be included" in t
    ):
        found.append("MIT")
    if "this is free and unencumbered software released into the public domain" in t:
        found.append("Unlicense")
    if "cc0 1.0" in t or "creativecommons.org/publicdomain/zero/1.0" in t:
        found.append("CC0-1.0")
    if "altered source versions must be plainly marked" in t:
        found.append("Zlib")
    if "distribute this software for any purpose with or without fee is hereby granted" in t:
        if "provided that the above copyright notice and this permission notice appear" in t:
            found.append("ISC")
        else:
            found.append("0BSD")
    if "apache license" in t and "version 2.0" in t:
        found.append("Apache-2.0")
    return found


def kind(text, wanted):
    """The licence a text is, of those wanted if it holds one; or what it
    holds instead (None for nothing known here)."""
    found = kinds(text)
    for which in found:
        if which in wanted:
            return which
    return found[0] if found else None


# Words about copyright that are the licence's own, not an author's line.
NOT_A_LINE = re.compile(
    r"copyright (notice|holder|owner|license|and related|law|statement|"
    r"protection|interest)|\[yyyy\]|<year>|\[year\]|\{year\}|<copyright",
    re.IGNORECASE,
)


def copyright_lines(text):
    """The copyright lines of a licence, as written (markdown marks and
    surrounding space aside)."""
    lines = []
    for line in text.splitlines():
        # A quote mark or heading opens a line; a ">" at its end closes an
        # address, so it stays.
        line = line.strip().lstrip("*_#>` ").rstrip("*_` ").strip()
        # Some put the licence's title and the copyright on one line; the
        # copyright starts where its mark does.
        if not re.match(r"(copyright\b|\(c\)|©)", line, re.IGNORECASE):
            mark = re.search(r"copyright\s*(\(c\)|©|\d)", line, re.IGNORECASE)
            if not mark:
                continue
            line = line[mark.start() :]
        # A line that opens with "(c)" may be a lettered clause, as Apache
        # 2.0's "(c) You must retain ..."; a copyright gives a year.
        if re.match(r"\(c\)", line, re.IGNORECASE) and not re.search(r"\b(19|20)\d\d\b", line):
            continue
        if not NOT_A_LINE.search(line) and line not in lines:
            lines.append(line)
    return lines


def page_text(source):
    """The words of an HTML page, without its markup."""
    source = re.sub(r"(?is)<(script|style)\b.*?</\1>", " ", source)
    source = re.sub(r"(?i)<br\s*/?>|</p>|</div>|</li>|</h\d>", "\n", source)
    text = html.unescape(re.sub(r"<[^>]+>", " ", source))
    return "\n".join(" ".join(line.split()) for line in text.splitlines() if line.strip())


def github_places(url):
    """For a link into a repository on GitHub, where its licence may be:
    (owner, repo, ref, folders to look in, from the one linked to up to the
    top)."""
    parts = urllib.parse.urlsplit(url)
    path = [urllib.parse.unquote(p) for p in parts.path.split("/") if p]
    if parts.netloc == "raw.githubusercontent.com" and len(path) >= 3:
        owner, repo, ref, rest = path[0], path[1], path[2], path[3:-1]
    elif parts.netloc in ("github.com", "www.github.com") and len(path) >= 2:
        owner, repo = path[0], path[1].removesuffix(".git")
        ref, rest = "HEAD", []
        if len(path) >= 4 and path[2] in ("blob", "tree"):
            ref = path[3]
            rest = path[4:-1] if path[2] == "blob" else path[4:]
    else:
        return None
    folders = ["/".join(rest[:n]) for n in range(len(rest), -1, -1)]
    return owner, repo, ref, folders


def collection_licence(text, project_licence):
    """Whether a licence file is the project's own LICENSE, for its
    collection, wherever it was found: a fork of the project carries it, and
    an author's copy of the project may too. It says the themes are their
    authors', so it confirms nobody's theme (its maintainer's own are taken
    under it on purpose, elsewhere)."""
    if "repository collection of themes" in flat(text):
        return True
    return bool(set(copyright_lines(text)) & set(copyright_lines(project_licence)))


COLLECTION = "the collection's own LICENSE, which leaves each theme to its author"


def look_in_github(web, url, wanted, project_licence):
    """The first licence file of a wanted licence in the repository a link
    points into: (its URL, its text, its licence), or what else was found."""
    places = github_places(url)
    if places is None:
        return None, []
    owner, repo, ref, folders = places
    others = []
    for folder in folders:
        for name in LICENCE_FILES:
            path = f"{folder}/{name}" if folder else name
            file_url = f"https://raw.githubusercontent.com/{owner}/{repo}/{ref}/{path}"
            text = web.get(file_url)
            if text is None:
                continue
            if collection_licence(text, project_licence):
                others.append((file_url, COLLECTION))
                continue
            found = kind(text, wanted)
            if found in wanted:
                return (file_url, text, found), others
            others.append((file_url, found or "not a licence known here"))
    return None, others


def terminalthemes_author(web, url):
    """The author terminalthemes.com names for a theme, and the licence it
    names: a catalogue, not a licence file."""
    source = web.get(url)
    if source is None:
        return None, None
    author = re.search(r'tt-theme-author-name">(.*?)</p>', source, re.S)
    licence = re.search(r"<dt>License</dt>\s*<dd>(.*?)</dd>", source, re.S)
    clean_up = lambda m: " ".join(html.unescape(re.sub(r"<[^>]+>", " ", m.group(1))).split())
    author = clean_up(author).replace("Verified author", "").strip() if author else None
    licence = clean_up(licence) if licence else None
    return author, licence


def gather_one(web, name, entry, project_licence):
    """What can be said of one theme's licence: a dict for the notices."""
    claimed = entry.get("license", "")
    wanted = set(choices(claimed))
    sources = (entry.get("source", "") + " " + entry.get("note", "")).split()
    links = [s.rstrip(".,);") for s in sources if s.startswith("https://")]
    record = {"license": claimed, "source": entry.get("source", "")}
    if not links:
        record["left_out"] = "no source given"
        return record
    seen = []
    for link in links:
        host = urllib.parse.urlsplit(link).netloc
        if host in ("github.com", "www.github.com", "raw.githubusercontent.com"):
            if link.startswith(f"https://github.com/{REPO}"):
                continue
            found, others = look_in_github(web, link, wanted, project_licence)
            seen += others
            if found:
                file_url, text, which = found
                return finish(record, file_url, text, which, link)
        elif host == "terminalthemes.com":
            author, said = terminalthemes_author(web, link)
            if author == MAINTAINER and "MIT" in wanted:
                record["licence_file"] = f"https://github.com/{REPO}/blob/HEAD/LICENSE"
                record["chosen"] = "MIT"
                record["copyright"] = copyright_lines(project_licence)
                record["author"] = author
                record["by"] = "the project's own maintainer, under its licence"
                return record
            seen.append((link, f"a catalogue page naming {author or 'no one'}, "
                               f"licence {said or 'none'}; no licence file"))
        else:
            source = web.get(link)
            if source is None:
                seen.append((link, "not there"))
                continue
            text = page_text(source) if "<html" in source[:2000].lower() else source
            if collection_licence(text, project_licence):
                seen.append((link, COLLECTION))
                continue
            which = kind(text, wanted)
            if which in wanted:
                return finish(record, link, text, which, link)
            seen.append((link, which or "no licence known here"))
    record["left_out"] = "no licence file of the licence claimed: " + (
        "; ".join(f"{u} ({why})" for u, why in seen) if seen else "nothing found")
    return record


def finish(record, file_url, text, which, link):
    """A theme whose licence was found: the file, its copyright lines, and
    its text where that is not the usual one."""
    record["licence_file"] = file_url
    record["chosen"] = which
    lines = copyright_lines(text)
    record["copyright"] = lines
    if not lines:
        place = github_places(link)
        record["author"] = f"{place[0]}/{place[1]}" if place else urllib.parse.urlsplit(link).netloc
        record["by"] = "no copyright line in the source licence"
    record["text"] = text.strip()
    return record


def standard_body(which, text):
    """The part of a licence text that is the same whoever uses it."""
    t = flat(text)
    starts = {
        "MIT": "permission is hereby granted",
        "ISC": "permission to use, copy, modify",
        "0BSD": "permission to use, copy, modify",
        "Zlib": "this software is provided",
        "Unlicense": "this is free and unencumbered",
        "CC0-1.0": "statement of purpose",
        "Apache-2.0": "terms and conditions for use",
    }
    at = t.find(starts.get(which, ""))
    return t[at:] if at >= 0 else t


def look_for_notice(web, record):
    """For a theme under Apache 2.0, the NOTICE file at the top of the
    repository its licence file is in, which must be passed on with it:
    its URL and text, or None where there is none. A licence found anywhere
    but in a repository leaves nowhere to look, and the theme out."""
    parts = urllib.parse.urlsplit(record["licence_file"])
    path = [p for p in parts.path.split("/") if p]
    if parts.netloc != "raw.githubusercontent.com" or len(path) < 4:
        return {"license": record["license"], "source": record["source"],
                "left_out": "Apache-2.0 without a repository to look for its NOTICE file in"}
    owner, repo, ref = path[:3]
    record["notice_file"] = None
    for name in NOTICE_FILES:
        url = f"https://raw.githubusercontent.com/{owner}/{repo}/{ref}/{name}"
        text = web.get(url)
        if text is not None:
            record["notice_file"] = url
            record["notice"] = text.strip()
            break
    return record


def raw(repo, commit, path):
    quoted = "/".join(urllib.parse.quote(part) for part in path.split("/"))
    return f"https://raw.githubusercontent.com/{repo}/{commit}/{quoted}"


def gather_extra(web, extra, files, commit_of_collection):
    """One of EXTRAS, fetched at its commit and checked: its record for the
    notices, its colours with it."""
    name, repo, commit = extra["name"], extra["repo"], extra["commit"]
    record = {
        "license": "MIT",
        "chosen": "MIT",
        "repo": repo,
        "commit": commit,
        "source": f"https://github.com/{repo}/tree/{commit}",
        "copyright": [extra["copyright"]],
    }
    if "declared" in extra:
        url = raw(repo, commit, extra["declared"])
        text = web.get(url)
        try:
            declared = json.loads(text) if text else {}
        except ValueError:
            declared = {}
        if declared.get("license") != "MIT" or extra["author"] not in str(declared.get("author")):
            raise SystemExit(f"{name}: {url} does not say MIT by {extra['author']}")
        record["licence_file"] = url
        record["declared"] = True
        record["note"] = (f"the repository has no licence file; the licence is MIT as its "
                          f"{extra['declared']} declares it, naming its author; no copyright line is written there, so the one below is made from that name")
    else:
        url = raw(repo, commit, extra["licence"])
        text = web.get(url)
        if text is None or kind(text, {"MIT"}) != "MIT":
            raise SystemExit(f"{name}: {url} is not the MIT licence")
        if extra["copyright"] not in copyright_lines(text):
            raise SystemExit(f"{name}: {url} has no line {extra['copyright']!r}")
        record["licence_file"] = url
    if "collection" in extra:
        path = "ghostty/" + extra["collection"]
        if path not in files:
            raise SystemExit(f"{name}: the collection has no {extra['collection']!r}")
        colours, why = parse(files[path].decode("utf-8"))
        url = raw(repo, commit, extra["palette"])
        text = web.get(url) or ""
        palette = set(h.lower() for h in re.findall(r"#([0-9A-Fa-f]{6})\b", text))
        strays = [c for c in colours or [] if c != NONE and c not in palette]
        if colours is None or strays:
            raise SystemExit(f"{name}: {why or 'colours not in ' + url + ': ' + ' '.join(strays)}")
        record["colours_from"] = (f"https://github.com/{REPO}/blob/{commit_of_collection}/ghostty/"
                                  + urllib.parse.quote(extra["collection"]))
        record["checked_against"] = url
    else:
        url = raw(repo, commit, extra["colours"])
        text = web.get(url)
        if text is None:
            raise SystemExit(f"{name}: nothing at {url}")
        if extra["name"] == "Solarized Dark":
            text = solarized_as_ghostty(text)
            record["note"] = ("the colours as the README's table documents them in sRGB, each in "
                              "the place its 16/8 column gives; base03 behind base0, and base1 on "
                              "base02 for a selection, as the README pairs them")
        colours, why = parse(text)
        if colours is None:
            raise SystemExit(f"{name}: {url}: {why}")
        record["colours_from"] = url
    record["colours"] = colours
    return record


def gather(cands, project_licence, cache, commit, files):
    web = Web(cache)
    themes = {}
    for file_name, entry in cands:
        themes[file_name] = gather_one(web, file_name, entry, project_licence)
        if themes[file_name].get("chosen") == "Apache-2.0":
            themes[file_name] = look_for_notice(web, themes[file_name])
    extras = {extra["name"]: gather_extra(web, extra, files, commit) for extra in EXTRAS}
    texts = {}
    for which in TEXTS:
        text = web.get(SPDX_TEXT.format(which))
        if text is None:
            raise SystemExit(f"no text for {which}")
        texts[which] = text.strip()
    # A theme's own text is kept only where it says more or other than the
    # usual one: its copyright lines are kept apart.
    for record in themes.values():
        text = record.pop("text", None)
        if text is None:
            continue
        mine = standard_body(record["chosen"], text)
        usual = standard_body(record["chosen"], texts[record["chosen"]])
        if mine != usual:
            record["text"] = text
    document = {
        "about": "Made by scripts/themes.py --gather: each theme's licence as found "
                 "at its source, for THIRD-PARTY-NOTICES.md. Reviewed by hand.",
        "commit": commit,
        "licences": texts,
        "themes": dict(sorted(themes.items(), key=lambda kv: kv[0].casefold())),
        "extras": extras,
    }
    with open(NOTICES, "w", encoding="utf-8") as file:
        json.dump(document, file, indent=1, ensure_ascii=False)
        file.write("\n")
    print(f"gathered: {web.asked} requests made, the rest from {cache}", file=sys.stderr)


def colour(value):
    value = value.strip()
    if len(value) == 7 and value[0] == "#":
        value = value[1:]
    if len(value) != 6 or any(c not in "0123456789abcdefABCDEF" for c in value):
        return None
    return value.lower()


def parse(text):
    """A ghostty theme file's colours, or the reason it cannot be read."""
    palette = {}
    named = {}
    for line in text.splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        if "=" not in line:
            return None, f"cannot read {line!r}"
        key, value = (part.strip() for part in line.split("=", 1))
        if key == "palette":
            if "=" not in value:
                return None, f"cannot read {line!r}"
            index, value = value.split("=", 1)
            if not index.strip().isdigit():
                return None, f"cannot read {line!r}"
            index = int(index)
            if index < 16:
                palette[index] = colour(value)
                if palette[index] is None:
                    return None, f"bad colour {line!r}"
        elif key in ("background", "foreground", *OPTIONAL):
            named[key] = colour(value)
            if named[key] is None:
                return None, f"bad colour {line!r}"
    missing = [str(i) for i in range(16) if i not in palette]
    if missing:
        return None, "no palette " + ", ".join(missing)
    for key in ("background", "foreground"):
        if key not in named:
            return None, f"no {key}"
    colours = [named["background"], named["foreground"]]
    colours += [palette[i] for i in range(16)]
    colours += [named.get(key, NONE) for key in OPTIONAL]
    # A selection the colour of everything else would not be seen: without
    # one, the app turns a selected cell's colours about.
    if colours[-2] == colours[0]:
        colours[-2] = colours[-1] = NONE
    return colours, None


# Solarized's README sets out its colours in a table: each name, its sRGB
# hex, and the terminal colour it is (the "16/8" column: its place among
# sixteen, then among eight). Its dark scheme is base03 behind base0, the
# README says, and text picked out is base1 on base02. It names no colour
# for the cursor, so the app's own way stands: the colour of the text.
SOLARIZED_ROW = re.compile(r"^\s*(base0[0-3]|base[0-3]|yellow|orange|red|magenta|violet|blue|cyan|green)"
                           r"\s+#([0-9a-fA-F]{6})\s+(\d+)/(\d+)\s", re.MULTILINE)


def solarized_as_ghostty(readme):
    """Solarized Dark from the table in Solarized's README, written as a
    ghostty theme file, to be read as the collection's are."""
    rows = {name: (hex6.lower(), int(sixteen)) for name, hex6, sixteen, _ in SOLARIZED_ROW.findall(readme)}
    by_index = {index: hex6 for hex6, index in rows.values()}
    needed = ["base03", "base02", "base0", "base1"]
    if sorted(by_index) != list(range(16)) or any(name not in rows for name in needed):
        raise SystemExit("Solarized's README: its table of values cannot be read")
    lines = [f"palette = {index}=#{by_index[index]}" for index in range(16)]
    lines += [
        f"background = #{rows['base03'][0]}",
        f"foreground = #{rows['base0'][0]}",
        f"selection-background = #{rows['base02'][0]}",
        f"selection-foreground = #{rows['base1'][0]}",
    ]
    return "\n".join(lines) + "\n"


def luminance(hex6):
    def channel(c):
        c = c / 255
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    r, g, b = (int(hex6[i : i + 2], 16) for i in (0, 2, 4))
    return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)


def clean(name):
    """A name as it can be shown: without control characters, invisible
    ones, or the letters that pair up into flags (the panel draws a cell
    a character, so a flag would come out as two boxed letters)."""
    kept = []
    for c in name:
        if unicodedata.category(c) in ("Cc", "Cf"):
            continue
        if 0x1F1E6 <= ord(c) <= 0x1F1FF:
            continue
        kept.append(c)
    return " ".join("".join(kept).split())


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("commit", help="the project's commit to take the themes from")
    parser.add_argument("--from", dest="folder", help="a copy of the project at that commit")
    parser.add_argument("--gather", action="store_true",
                        help="look for each theme's licence at its source first")
    parser.add_argument("--cache", default=os.path.join(tempfile.gettempdir(), "themes-py-cache"),
                        help="where what --gather fetches is kept")
    args = parser.parse_args()
    commit = args.commit.strip()
    if len(commit) != 40 or any(c not in "0123456789abcdef" for c in commit):
        raise SystemExit("give the commit as its full 40-digit hash")

    if args.folder:
        files = local(args.folder)
        # Fetched from GitHub by its hash, or a checkout of it, the copy is
        # that commit; any other copy is taken at its word.
        as_given = checked_out_at(args.folder, commit) is None
    else:
        files = fetch(commit)
        as_given = False
    for path in ["LICENSE", "licenses.yml"]:
        if path not in files:
            raise SystemExit(f"the project at {commit} has no {path}")
    project_licence = files["LICENSE"].decode("utf-8").strip()
    known = licences(files["licenses.yml"].decode("utf-8"))

    cands, unreadable, unlicensed, light = [], [], [], []
    for path in sorted(p for p in files if p.startswith("ghostty/")):
        file_name = path[len("ghostty/"):]
        try:
            text = files[path].decode("utf-8")
        except UnicodeDecodeError:
            unreadable.append((file_name, "not UTF-8"))
            continue
        colours, why = parse(text)
        if colours is None:
            unreadable.append((file_name, why))
            continue
        entry = known.get(file_name)
        licence = entry.get("license", "") if entry else ""
        if not allowed(licence):
            unlicensed.append((file_name, licence or "not in licenses.yml"))
            continue
        if luminance(colours[0]) > LIGHT_ABOVE:
            light.append(file_name)
            continue
        name = clean(file_name)
        if not name or name.startswith("#") or name.casefold() == "hexcode":
            unreadable.append((file_name, "no name it can go by"))
            continue
        cands.append((file_name, name, colours, entry))
    # A theme of the collection that one of EXTRAS is named for gives way to
    # it.
    instead = {extra["name"].casefold() for extra in EXTRAS}
    replaced = [c[0] for c in cands if c[1].casefold() in instead]
    cands = [c for c in cands if c[1].casefold() not in instead]

    if args.gather:
        gather([(c[0], c[3]) for c in cands], project_licence, args.cache, commit, files)
    try:
        with open(NOTICES, encoding="utf-8") as file:
            notices = json.load(file)
    except FileNotFoundError:
        raise SystemExit(f"no {os.path.basename(NOTICES)}: run with --gather first")
    kept, unconfirmed = [], []
    for file_name, name, colours, entry in cands:
        record = notices["themes"].get(file_name)
        if record is None:
            raise SystemExit(f"nothing gathered for {file_name!r}: run with --gather")
        if record.get("license") != entry.get("license"):
            raise SystemExit(f"{file_name!r}: its licence has changed: run with --gather")
        if "left_out" in record:
            unconfirmed.append((file_name, entry.get("license"), record["left_out"]))
            continue
        maintainers = record.get("author") == MAINTAINER
        found = "\n".join(record.get("copyright", [])) + "\n" + record.get("text", "")
        if not maintainers and collection_licence(found, project_licence):
            why = f"no licence file of the licence claimed: {record['licence_file']} ({COLLECTION})"
            unconfirmed.append((file_name, entry.get("license"), why))
            continue
        if record.get("chosen") == "Apache-2.0" and "notice_file" not in record:
            raise SystemExit(f"{file_name!r}: no NOTICE file looked for: run with --gather")
        kept.append((name, colours, record))
    for extra in EXTRAS:
        record = notices.get("extras", {}).get(extra["name"])
        if record is None or (record["repo"], record["commit"]) != (extra["repo"], extra["commit"]):
            raise SystemExit(f"{extra['name']!r}: not gathered as it is listed: run with --gather")
        colours = record["colours"]
        if "collection" in extra:
            mine, _ = parse(files["ghostty/" + extra["collection"]].decode("utf-8"))
            if mine != colours:
                raise SystemExit(f"{extra['name']!r}: the collection's colours have changed: "
                                 "run with --gather")
        if luminance(colours[0]) > LIGHT_ABOVE:
            light.append(extra["name"])
            continue
        kept.append((extra["name"], colours, record))

    names = {}
    for name, _, _ in kept:
        names[name.casefold()] = names.get(name.casefold(), 0) + 1
    clashes = sorted(n for n, count in names.items() if count > 1)
    if clashes:
        raise SystemExit(f"themes with the same name: {clashes}")

    lines = [
        "# HexCode's built-in terminal themes. Made by scripts/themes.py: do not edit.",
        "# Dark themes whose licence was confirmed at their source, from the ghostty/",
        f"# folder of https://github.com/{REPO} at commit {commit}",
        *(["# (as given: the copy they were made from was not a git checkout, so this",
           "# was not checked)"] if as_given else []),
        "# and a few from their authors' own repositories (see THIRD-PARTY-NOTICES.md).",
        "# A line: the name, a tab, then 22 colours as hex, space apart: background,",
        "# foreground, palette 0-15, cursor, cursor text, selection background and",
        f"# selection foreground; \"{NONE}\" for one the theme does not give.",
    ]
    for name, colours, _ in kept:
        lines.append(name + "\t" + " ".join(colours))
    data = "\n".join(lines) + "\n"
    with open(os.path.join(ROOT, "src", "theme", "themes.txt"), "w", encoding="utf-8") as file:
        file.write(data)

    notice = write_notices(kept, notices, project_licence, commit, as_given)

    for name in replaced:
        print(f"left out, replaced by its author's own: {name}", file=sys.stderr)
    for name, why in unreadable:
        print(f"left out, cannot be read: {name} ({why})", file=sys.stderr)
    counts = {}
    for _, licence in unlicensed:
        counts[licence] = counts.get(licence, 0) + 1
    for licence, count in sorted(counts.items(), key=lambda kv: (-kv[1], kv[0])):
        print(f"left out, licence {licence}: {count}", file=sys.stderr)
    for name in light:
        print(f"left out, light: {name}", file=sys.stderr)
    for name, licence, why in unconfirmed:
        print(f"left out, licence not confirmed: {name} ({licence}): {why}", file=sys.stderr)
    by_licence = {}
    for _, _, record in kept:
        which = record["license"] + (" (its author's own)" if "repo" in record else "")
        by_licence[which] = by_licence.get(which, 0) + 1
    print(
        f"kept {len(kept)} ({', '.join(f'{k} {v}' for k, v in sorted(by_licence.items()))}); "
        f"left out {len(unreadable)} unreadable, {len(unlicensed)} under other licences, "
        f"{len(light)} light (luminance above {LIGHT_ABOVE:.4f}), "
        f"{len(unconfirmed)} whose licence could not be confirmed; "
        f"themes.txt {len(data.encode())} bytes, notices {len(notice.encode())} bytes",
        file=sys.stderr,
    )


def fenced(text):
    """A text as a block of its own, with a fence longer than any run of
    backticks inside it, so a licence written in markdown cannot end the
    block early and spill its headings into the notices."""
    longest = max((len(run) for run in re.findall(r"`+", text)), default=0)
    fence = "`" * max(3, longest + 1)
    return [fence, text, fence]


# What is there besides the themes, and goes before them.
TUNE = [
    "## The tune of the About screen",
    "",
    '"Unreal Superhero 3" by Rez & Kenët, 2001',
    "(`assets/about/unreeeal_superhero_3.xm`, built into the app as it is). It is",
    "not under HexCode's own licence: its author gives it under Creative Commons",
    "Attribution-NoDerivatives (CC BY-ND), and it is passed on here unchanged.",
    "",
    "- Source, and its licence: <https://soundcloud.com/chiptune/unreal-superhero-3>",
    "- The licence: <https://creativecommons.org/licenses/by-nd/3.0/> or"
    " <https://creativecommons.org/licenses/by-nd/4.0/> (the page does not say which"
    " version)",
]


def write_notices(kept, notices, project_licence, commit, as_given):
    """THIRD-PARTY-NOTICES.md: each theme with its licence, source and
    copyright, then the licences in full."""
    used = set()
    out = [
        "# Third-party notices",
        "",
        *TUNE,
        "",
        "## Terminal themes",
        "",
        "HexCode's built-in terminal themes (`src/theme/themes.txt`) are taken from",
        f"the `ghostty/` folder of [iTerm2-Color-Schemes](https://github.com/{REPO}),",
        f"at commit `{commit}`"
        + (" (as given: the copy they were made from was not a git checkout, so"
           " this was not checked)" if as_given else "")
        + ". The project's licence, for its collection of themes:",
        "",
        *fenced(project_licence),
        "",
        "A few themes come instead from their authors' own repositories, at the",
        "commits given with them.",
        "",
        "Each theme belongs to its author and is under its author's licence. Every",
        "theme included is listed here with that licence, where the theme comes from,",
        "the licence file it was found under, and the copyright lines in that file as",
        "they are written. The full text of each licence follows the list; where a",
        "theme's licence file says anything more or other than that text, it is",
        "given with the theme. For a theme under the Apache License 2.0, the NOTICE",
        "file at the top of its source, where there is one, is given with it as it is.",
        "",
    ]
    for name, _, record in sorted(kept, key=lambda k: k[0].casefold()):
        licence = record["license"]
        chosen = record["chosen"]
        used.add(chosen)
        if " OR " in licence:
            used.update(c for c in choices(licence) if c in TEXTS)
            licence = f"{licence}, used under {chosen}"
        out.append(f"### {name}")
        out.append("")
        out.append(f"- Licence: {licence}")
        if record.get("source"):
            links = " and ".join(f"<{link}>" for link in record["source"].split())
            out.append(f"- Source: {links}")
        if record.get("colours_from"):
            out.append(f"- Colours from: <{record['colours_from']}>")
        if record.get("checked_against"):
            out.append(f"- Colours checked against: <{record['checked_against']}>")
        label = "Licence declared in" if record.get("declared") else "Licence file"
        out.append(f"- {label}: <{record['licence_file']}>")
        if record.get("note"):
            out.append(f"- Note: {record['note']}")
        if chosen == "Apache-2.0":
            out.append(f"- Changes: {CONVERTED}")
            if record.get("notice_file"):
                out.append(f"- NOTICE file: <{record['notice_file']}>, as it is:")
            else:
                out.append("- NOTICE file: none at the top of the source")
        if record.get("by"):
            out.append(f"- By: {record.get('author', '')} ({record['by']})")
        for line in record.get("copyright", []):
            out.append(f"- {line}")
        if record.get("notice"):
            out += ["", *fenced(record["notice"])]
        if record.get("text"):
            out += ["", "Its licence as written:", "", *fenced(record["text"])]
        out.append("")
    out += ["## Licence texts", ""]
    for which in TEXTS:
        if which in used:
            out += [f"### {which}", "", *fenced(notices["licences"][which]), ""]
    notice = "\n".join(out)
    with open(os.path.join(ROOT, "THIRD-PARTY-NOTICES.md"), "w", encoding="utf-8") as file:
        file.write(notice)
    return notice


if __name__ == "__main__":
    main()
