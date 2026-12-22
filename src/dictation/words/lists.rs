//! The words the rules of [`super`] go by. (Kept several to a line: they
//! are lists to read, not code.)

/// The endings files have that are no word when they are said: "dot t s"
/// is one wherever it is said.
#[rustfmt::skip]
pub const ENDINGS: &[&str] = &[
    "ts", "tsx", "js", "jsx", "mjs", "cjs", "json", "rs", "py", "md", "mdx", "toml", "yml", "yaml",
    "sh", "zsh", "html", "css", "scss", "txt", "rb", "kt", "cpp", "hpp", "php", "sql", "csv",
    "tsv", "xml", "svg", "png", "jpg", "jpeg", "gif", "webp", "pdf", "vue", "wgsl", "plist",
    "conf", "ini", "ipynb", "cs", "hs", "tf", "env",
];

/// And those that are words as well ("the red dot goes local"): only
/// where the recogniser has written the file as one, or it is known.
#[rustfmt::skip]
pub const ENDING_WORDS: &[&str] = &[
    "go", "log", "lock", "java", "local", "example", "test", "spec", "config", "map", "lua", "text",
    "c", "h", "m", "s", "gz", "zip", "gs", "swift", "svelte",
];

/// What the address of a site ends in: no file does.
#[rustfmt::skip]
pub const DOMAINS: &[&str] = &[
    "com", "org", "net", "io", "ai", "dev", "app", "uk", "co", "eu", "us", "de", "fr", "es", "it",
    "nl", "be", "ie", "ca", "au", "nz", "in", "jp", "ch", "at", "se", "no", "dk", "fi", "pl", "pt",
    "gov", "edu", "info", "biz", "me", "tv", "fm", "gg", "xyz", "cloud", "page", "site",
];

/// What a file or a folder is called that begins with a dot.
#[rustfmt::skip]
pub const DOTTED: &[&str] = &[
    "env", "gitignore", "gitattributes", "zshrc", "zprofile", "bashrc", "profile", "github", "git",
    "config", "ssh", "claude", "vscode", "npmrc", "nvmrc", "cargo", "aws", "docker", "dockerignore",
    "editorconfig", "prettierrc", "eslintrc", "cache", "local",
];

/// How some endings are heard: no word anyone means after "dot".
#[rustfmt::skip]
pub const HEARD_ENDINGS: &[(&str, &str)] = &[
    ("tomil", "toml"), ("tommel", "toml"), ("tomal", "toml"), ("yamel", "yaml"),
    ("yammel", "yaml"), ("jayson", "json"),
];

/// Folders of source code that are no English: two slashes after one of
/// these are a path's.
pub const FOLDERS: &[&str] = &["src", "crates", "node_modules"];

/// The folders at the top of a Mac or a Linux machine, as they are
/// written; those of them that are no English word; and what comes after
/// one that is, for it to be the folder ("slash home slash garden" is
/// none).
#[rustfmt::skip]
pub const TOP: &[&str] = &[
    "etc", "tmp", "var", "usr", "opt", "bin", "Users", "Applications", "Library", "Volumes",
    "private", "dev", "home",
];
pub const TOP_ALONE: &[&str] = &["etc", "tmp", "var", "usr"];
#[rustfmt::skip]
pub const TOP_TWO: &[(&str, &str)] = &[
    ("opt", "homebrew"), ("dev", "null"), ("private", "tmp"), ("private", "var"),
    ("private", "etc"), ("bin", "bash"), ("bin", "zsh"), ("bin", "sh"), ("Library", "Logs"),
    ("Library", "Fonts"), ("Applications", "Utilities"),
];

/// Those in the home folder.
pub const HOME: &[&str] = &[
    "Library",
    "Documents",
    "Desktop",
    "Downloads",
    "Pictures",
    "Movies",
];

/// What is done with a path, and is no folder where a sentence begins
/// with it, and no file before "dot".
#[rustfmt::skip]
pub const DONE: &[&str] = &[
    "run", "open", "see", "look", "read", "use", "check", "compare", "delete", "move", "edit",
    "show", "add", "create", "remove", "rename", "copy", "cut", "write", "put", "list", "find",
    "make", "get", "go", "clear", "clean", "commit", "print", "update", "change", "start",
];

/// What a file that nobody knows yet comes after, besides those: "in
/// parser dot P Y", "a file called".
#[rustfmt::skip]
pub const BEFORE_FILE: &[&str] = &[
    "in", "into", "from", "at", "called", "named", "file", "fix", "format", "execute",
];
/// What a file is, and is not called: "the old dot PNG".
#[rustfmt::skip]
pub const NO_STEM: &[&str] = &[
    "every", "each", "old", "older", "new", "newer", "final", "big", "bigger", "empty", "only", "last",
    "latest", "first", "second", "other", "another", "same", "whole", "real", "single", "huge",
    "small", "smaller", "large", "larger", "unused", "transparent", "corrupt", "broken", "blank",
    "raw", "plain", "simple", "normal", "regular", "proper", "standard", "minified", "compressed",
    "encrypted", "generated", "missing", "extra", "original", "current", "separate", "long", "short",
    "more", "most", "many", "several", "such", "one", "good", "bad", "nice", "random", "existing", "star",
];
/// What comes after an ending that is spoken of by itself: "old dot PNG
/// files".
#[rustfmt::skip]
pub const KINDS_OF_FILE: &[&str] = &[
    "file", "files", "format", "version", "ones", "one", "ending", "extension", "or", "dump",
];

/// What a branch's name begins with.
#[rustfmt::skip]
pub const KINDS: &[&str] = &[
    "fix", "bugfix", "hotfix", "feature", "feat", "chore", "refactor", "release",
];

/// What is right before a branch's name, where its slash was said; and
/// where it was not, and the name is that of what is spoken of as well
/// ("switch to dark mode", "check out dark mode").
#[rustfmt::skip]
pub const TO_BRANCH: &[&str] = &[
    "branch", "checkout", "merge", "rebase", "delete", "rename", "push", "onto",
];
pub const TO_MERGE: &[&str] = &["merge", "rebase", "onto"];
/// What one is merged into.
pub const TRUNKS: &[&str] = &["main", "master", "develop", "dev", "trunk", "staging"];

/// Claude Code's own commands.
#[rustfmt::skip]
pub const COMMANDS: &[&str] = &[
    "clear", "compact", "config", "context", "cost", "doctor", "help", "init", "login", "logout",
    "mcp", "memory", "model", "permissions", "resume", "review", "rewind", "status", "usage",
    "agents", "hooks", "loop", "simplify",
];
/// What may come after one of them, for it to be one: not what "slash
/// prices" cuts.
#[rustfmt::skip]
pub const AFTER_COMMAND: &[&str] = &[
    "and", "then", "now", "first", "again", "command", "before", "after", "on", "in", "there",
    "here", "if", "when", "so",
];

/// Programs that are told things in a terminal; and those whose name is
/// a word as well ("the cargo came late"): only where a command begins.
#[rustfmt::skip]
pub const PROGRAMS: &[&str] = &[
    "git", "grep", "ls", "rm", "cp", "mv", "curl", "ssh", "npm", "npx", "pnpm", "kubectl", "pip",
    "chmod", "chown", "ps", "zsh", "sed", "awk", "mkdir", "du", "df", "wc", "scp", "rsync", "gh",
];
#[rustfmt::skip]
pub const PROGRAM_WORDS: &[&str] = &[
    "cargo", "docker", "python", "bash", "brew", "tar", "tail", "head", "cat", "sort", "find",
    "make", "node", "kill", "claude", "grab", "grip",
];
/// What a command begins after.
#[rustfmt::skip]
pub const TO_RUN: &[&str] = &[
    "run", "running", "runs", "use", "using", "do", "try", "type", "and", "then", "with", "to",
];

/// The options of one dash that are known: of which program, told to do
/// what (or whatever it is told), and as they are typed. The recogniser
/// writes every letter as a capital, and a capital is another option:
/// so only where but one of the two can be meant. ("git branch dash D"
/// can be either, and stays as it was heard.)
#[rustfmt::skip]
pub const OPTIONS: &[(&str, &str, &[&str])] = &[
    ("git", "commit", &["m", "am"]), ("git", "push", &["u", "f"]), ("git", "stash", &["u"]),
    ("git", "log", &["n"]), ("git", "clean", &["fd"]),
    ("ls", "", &["l", "la", "al", "lah"]), ("rm", "", &["r", "f", "rf", "fr"]),
    ("cp", "", &["r"]), ("mkdir", "", &["p"]), ("chmod", "", &["R"]), ("chown", "", &["R"]),
    ("grep", "", &["r", "n", "rn", "nr", "rni"]), ("tail", "", &["f", "n"]), ("head", "", &["n"]),
    ("tar", "", &["xzf", "xf", "czf", "xvf"]), ("ps", "", &["ef"]), ("du", "", &["sh"]),
    ("docker", "up", &["d"]), ("docker", "run", &["it", "d"]), ("docker", "exec", &["it"]),
    ("kubectl", "", &["n", "f", "o"]), ("python", "", &["m", "c"]), ("node", "", &["e"]),
    ("npm", "install", &["g", "D"]), ("npm", "i", &["g", "D"]), ("cargo", "", &["p"]),
    ("claude", "", &["c", "p", "r"]), ("pip", "install", &["r", "e"]),
];

/// What is right before an option of two dashes by itself, and what says
/// that the word after it is one.
#[rustfmt::skip]
pub const TO_OPTION: &[&str] = &[
    "with", "use", "using", "add", "pass", "try", "option", "flag", "run", "without", "needs", "set",
    "takes", "drop",
];

/// The options of two dashes that are known. (And those on the session's
/// screen are. Any other word after "dash dash" is a word.)
#[rustfmt::skip]
pub const FLAGS: &[&str] = &[
    "all", "all-features", "all-targets", "allow-empty", "allow-unrelated-histories", "amend",
    "author", "bare", "branch", "build", "bundle", "cached", "check", "config", "continue",
    "dangerously-skip-permissions", "debug", "decorate", "delete", "depth", "detach", "diff-filter",
    "dry-run", "env", "exclude", "exit-code", "fail-fast", "features", "fix", "follow-tags",
    "force", "force-recreate", "force-with-lease", "format", "global", "graph", "hard", "headless",
    "headed", "help", "host", "ignored", "include", "interactive", "json", "keep-index", "lib",
    "locked", "max-old-space-size", "max-turns", "mcp-config", "merge", "message", "mixed", "model",
    "name-only", "name-status", "no-cache", "no-commit", "no-deps", "no-edit", "no-ff",
    "no-fail-fast", "no-run", "no-verify", "nocapture", "offline", "oneline", "onto", "open",
    "output", "output-format", "patch", "permission-mode", "port", "prefix", "print", "prod",
    "production", "prune", "quiet", "rebase", "recurse-submodules", "recursive", "release",
    "remove-orphans", "resume", "rm", "save-dev", "save-exact", "set-upstream", "short", "silent",
    "single-branch", "skip-permissions", "soft", "squash", "staged", "stat", "tags", "target",
    "theirs", "ours", "update", "upgrade", "verbose", "version", "volumes", "watch", "workspace",
];

/// git's commands.
#[rustfmt::skip]
pub const GIT: &[&str] = &[
    "stash", "rebase", "checkout", "status", "bisect", "cherry-pick", "reset", "fetch", "clone",
    "init", "commit", "push", "pull", "log", "diff", "merge", "add", "branch", "show", "tag",
    "switch", "restore", "blame", "worktree", "remote",
];
/// npm's, and those of the programs like it.
#[rustfmt::skip]
pub const NPM: &[&str] = &[
    "run", "install", "test", "start", "ci", "init", "publish", "exec", "dev", "i",
];

/// Files that are called the same everywhere, as they are typed.
#[rustfmt::skip]
pub const FILES: &[&str] = &[
    "CLAUDE.md", "AGENTS.md", "README.md", "CHANGELOG.md", "package.json", "package-lock.json",
    "tsconfig.json", "Cargo.toml", "Cargo.lock", "docker-compose.yml", "pyproject.toml",
    "requirements.txt", "settings.json", "index.html", "index.ts", "main.rs", "lib.rs", "main.py",
    ".env", ".env.local", ".env.example", ".gitignore", ".zshrc", "vite.config.ts", "/etc/hosts",
    "~/.zshrc", "~/.ssh/config", "Node.js", "Next.js", "Vue.js",
];

/// Folders that are not said as they are written. (Only where the folder
/// is known, or is at the top of the machine; and never a file.)
pub const SAID: &[(&str, &str)] = &[("source", "src"), ("temp", "tmp"), ("sequel", "sql")];

/// Groups of letters that are said one by one although they could be
/// read as a word. (One with no vowel in it always is.)
#[rustfmt::skip]
pub const LETTERS: &[&str] = &[
    "api", "cli", "ui", "ux", "url", "uri", "id", "ip", "ai", "io", "os", "cpu", "gpu", "aws",
    "ci", "cd", "db", "pr", "utf", "ide", "iam", "ec", "jsx", "usb", "uuid", "etc", "mcp", "acp",
];

/// Words that hold a sentence together: never part of a path, and never
/// what a slash or an underscore is between.
#[rustfmt::skip]
pub const LITTLE: &[&str] = &[
    "a", "an", "the", "this", "that", "these", "those", "my", "your", "our", "his", "her", "its",
    "their", "i", "you", "he", "she", "it", "we", "they", "me", "him", "us", "them", "and", "or",
    "but", "so", "if", "of", "in", "on", "at", "to", "for", "from", "with", "by", "as", "into",
    "is", "are", "was", "were", "be", "been", "am", "do", "does", "did", "will", "would", "can",
    "could", "should", "must", "may", "might", "not", "no", "than", "then", "when", "while",
    "where", "what", "which", "who", "why", "how", "just", "there", "here", "until", "under",
    "over", "about", "please", "has", "have", "had", "also", "only", "both", "all", "any", "off",
    "out", "up", "down", "some", "too", "very", "now",
];

/// Things that have a name in a folder or a repository, said right after
/// it ("the landing page folder"): those that are nothing else, and those
/// that are something else as well (a bank has branches, and a kitchen
/// may be a project).
pub const PLACES: &[&str] = &["folder", "directory", "repo", "repository"];
pub const PLACES_TOO: &[&str] = &["project", "branch"];
/// "a folder called", "the branch named"
pub const CALLED: &[&str] = &["called", "named"];
/// What is done with one of them by its name, and hardly to a kitchen.
#[rustfmt::skip]
pub const TO_PLACE: &[&str] = &[
    "open", "delete", "remove", "rename", "clone", "checkout", "merge", "rebase", "push", "onto",
    "cd", "commit", "fork", "archive",
];

/// What a branch or a project may be called that begins with what is to
/// be done ("add-login"): the same is said of the thing itself.
#[rustfmt::skip]
pub const DOING: &[&str] = &[
    "fix", "add", "use", "bump", "upgrade", "support", "switch", "improve", "migrate", "speed",
    "allow", "enable", "disable", "drop", "replace", "try", "test", "build", "deploy", "handle",
    "implement", "refactor", "revert", "port", "set", "setup", "install", "convert", "import",
    "export", "hide", "stop", "avoid", "prevent", "ignore", "reduce", "increase", "simplify",
    "integrate", "expose", "document", "load", "save", "send", "sync", "track", "log", "cache",
];

/// What comes before a machine's name; and what may come after one, for
/// the number in it to be no count ("on R one hundred lines").
#[rustfmt::skip]
pub const TO_MACHINE: &[&str] = &[
    "on", "to", "from", "onto", "into", "machine", "machines", "ssh", "ping", "reboot", "restart",
];
#[rustfmt::skip]
pub const AFTER_MACHINE: &[&str] = &[
    "and", "or", "then", "now", "again", "too", "please", "so", "but", "when", "while", "if",
    "first", "instead", "today", "tomorrow",
];
/// What there is on a machine.
#[rustfmt::skip]
pub const ON_MACHINE: &[&str] = &["session", "sessions", "agent", "app", "server", "copy", "build"];

/// Whom something is told or given comes after these, and may be called
/// anything.
#[rustfmt::skip]
pub const TO_A_PERSON: &[&str] = &[
    "tell", "told", "ask", "asked", "give", "gave", "given", "send", "sent", "show", "showed", "let",
    "thank", "email", "call", "called", "say", "hi", "hey", "hello", "dear", "with", "help", "meet",
];

/// What has a name in a program, before the name and after it: only what
/// is hardly anything else.
#[rustfmt::skip]
pub const CODE_BEFORE: &[&str] = &[
    "function", "method", "variable", "hook", "struct", "constant", "enum",
];
pub const CODE_AFTER: &[&str] = &["hook", "struct", "constant", "enum", "variable"];

/// What an identifier is spoken of with, before it.
#[rustfmt::skip]
pub const IDENTIFIERS: &[&str] = &[
    "rename", "call", "calls", "called", "named", "name", "function", "method", "variable",
    "field", "column", "constant", "key", "set", "parameter", "argument", "run", "use",
];
/// Words before "underscore" that do it, though they are not plurals: "the
/// data underscore growing concerns". (And how one speaks of the sign
/// itself: "a double underscore prefix".)
#[rustfmt::skip]
pub const UNDERSCORING: &[&str] = &[
    "people", "children", "men", "women", "data", "media", "police", "staff", "further", "again",
    "rather", "always", "never", "even", "still", "one", "double", "single", "leading", "trailing",
    "extra", "missing", "another", "first", "last", "second", "third", "long", "wide", "each",
    "every", "same", "next", "help", "helped",
];

/// Words right before a version's number.
pub const VERSION: &[&str] = &["version", "release", "versions", "v"];

/// What a thing has before it and what is done has not: "the read me".
pub const ARTICLES: &[&str] = &["the", "our", "a"];
/// What may follow "the read me" for it to be the file.
#[rustfmt::skip]
pub const AFTER_README: &[&str] = &[
    "file", "in", "and", "is", "says", "for", "has", "to", "of", "at", "with", "so", "then", "or",
];

/// The letters everyone knows for something that is no name here.
#[rustfmt::skip]
pub const INITIALS: &[&str] = &[
    "api", "ui", "ux", "url", "id", "ip", "ai", "os", "cpu", "tv", "pc", "hr", "pr", "cv", "vat",
    "gp", "pm", "am", "uk", "us", "usa", "eu", "un", "dvd", "cd", "gps", "pdf", "faq", "ceo", "cfo",
    "cto", "diy", "sms", "atm", "bbc", "nhs", "vip", "led", "lcd", "mr", "mrs", "ms", "dr", "st",
    "vs", "km", "kg", "cm", "mm", "mph", "mb", "gb", "tb", "ok", "ltd", "th", "nd", "rd", "hd",
    "qr", "x", "i", "a", "cli", "sql", "db", "ci", "nt", "ll", "ve", "re", "d", "m", "s", "t",
];
