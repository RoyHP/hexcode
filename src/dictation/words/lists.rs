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
    "go", "log", "lock", "java", "local", "example", "test", "spec", "config", "map", "dev", "com",
    "org", "io", "ai", "net", "app", "uk", "lua", "text", "c", "h", "m", "s", "gz", "zip", "gs",
    "swift", "svelte",
];

/// How some endings are heard: no word anyone means after "dot".
#[rustfmt::skip]
pub const HEARD_ENDINGS: &[(&str, &str)] = &[
    ("tomil", "toml"), ("tommel", "toml"), ("tomal", "toml"), ("yamel", "yaml"),
    ("yammel", "yaml"), ("jayson", "json"),
];

/// Folders of source code that are no English: two slashes after one of
/// these are a path's.
pub const FOLDERS: &[&str] = &["src", "crates", "node_modules", "utils"];

/// The folders at the top of a Mac or a Linux machine, as they are
/// written; and those of them that are no English word.
#[rustfmt::skip]
pub const TOP: &[&str] = &[
    "etc", "tmp", "var", "usr", "opt", "bin", "Users", "Applications", "Library", "Volumes",
    "private", "dev", "home",
];
pub const TOP_ALONE: &[&str] = &["etc", "tmp", "var", "usr"];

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
/// with it.
#[rustfmt::skip]
pub const DONE: &[&str] = &[
    "run", "open", "see", "look", "read", "use", "check", "compare", "delete", "move", "edit",
    "show", "add", "create", "remove", "rename", "copy", "cut", "write", "put", "list", "find",
    "make", "get", "go", "clear", "clean", "commit", "print", "update", "change", "start",
];

/// What a branch's name begins with.
#[rustfmt::skip]
pub const KINDS: &[&str] = &[
    "fix", "bugfix", "hotfix", "feature", "feat", "chore", "refactor", "release",
];

/// What is right before a branch's name.
#[rustfmt::skip]
pub const TO_BRANCH: &[&str] = &[
    "branch", "checkout", "switch", "merge", "rebase", "delete", "rename", "push", "b", "onto",
];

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

/// Programs whose options are said after them.
#[rustfmt::skip]
pub const PROGRAMS: &[&str] = &[
    "git", "grep", "ls", "rm", "cp", "mv", "curl", "tar", "ssh", "cargo", "npm", "npx", "pnpm",
    "docker", "kubectl", "python", "pip", "chmod", "ps", "bash", "zsh", "sed", "awk", "mkdir",
    "du", "df", "wc", "scp", "rsync", "gh", "brew",
];
/// And those that are ordinary words: only right before the option.
#[rustfmt::skip]
pub const PROGRAM_WORDS: &[&str] = &[
    "tail", "head", "cat", "sort", "find", "make", "node", "kill", "claude",
];

/// What is right before an option by itself; and what is said after "dash
/// dash" of the sign.
#[rustfmt::skip]
pub const TO_OPTION: &[&str] = &[
    "with", "use", "using", "add", "pass", "try", "option", "flag", "run", "without", "needs",
];
#[rustfmt::skip]
pub const NO_OPTION: &[&str] = &[
    "and", "or", "it", "the", "a", "an", "is", "in", "then", "that", "which", "after", "before",
    "between", "instead", "at", "to", "for", "here", "there", "but", "very", "not", "from",
];

/// Options of more than one word. (Any other word after "dash dash" is
/// taken as it is.)
#[rustfmt::skip]
pub const FLAGS: &[&str] = &[
    "all-targets", "all-features", "no-edit", "no-verify", "no-cache", "no-commit", "dry-run",
    "force-with-lease", "set-upstream", "save-dev", "fail-fast", "name-only", "exit-code",
    "allow-empty", "onto", "skip-permissions", "dangerously-skip-permissions", "output-format", "oneline",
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

/// The developer's words that mean nothing else, in the capitals they are
/// written with. (Nothing but the capitals is changed.)
#[rustfmt::skip]
pub const CAPITALS: &[&str] = &[
    "GitHub", "GitLab", "TypeScript", "JavaScript", "PostgreSQL", "SQLite", "WebSocket",
    "WebSockets", "GraphQL", "FastAPI", "ESLint", "WebGPU",
];
/// And those of them that are known by their sound, where what was heard
/// is no word at all ("Gitab").
pub const BY_SOUND: &[&str] = &["GitHub", "GitLab", "TypeScript", "Kubernetes"];

/// How some names are said that are not said as they are written. (In a
/// path: a word by itself is that word.)
#[rustfmt::skip]
pub const SAID: &[(&str, &str)] = &[
    ("source", "src"), ("temp", "tmp"), ("jason", "json"), ("jayson", "json"), ("sequel", "sql"),
    ("etcetera", "etc"),
];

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

/// Of those, the ones a folder's name is heard as before a slash, where
/// it is a word nobody knows ("off slash session.ts" for `auth/…`).
pub const FOR_A_NAME: &[&str] = &["off", "of", "or", "all", "on", "are", "our"];

/// Words that say a name has just been said, or comes next: of things
/// that have a name in a folder or a repository.
#[rustfmt::skip]
pub const AFTER: &[&str] = &[
    "folder", "directory", "repo", "repository", "project", "branch", "file", "component",
];
pub const BEFORE: &[&str] = &["branch", "repo", "repository"];
/// "a folder called", "the branch named"
pub const CALLED: &[&str] = &["called", "named"];

/// What is said beside a machine's name, but for the words that hold a
/// sentence together; and those of these that have a thing after them.
#[rustfmt::skip]
pub const MACHINES: &[&str] = &[
    "machine", "machines", "mac", "session", "sessions", "server", "ssh", "restart", "reboot",
    "leave", "use", "try", "check", "ping", "copy", "log", "run", "called", "named",
];
#[rustfmt::skip]
pub const OF_A_THING: &[&str] = &[
    "a", "an", "the", "this", "that", "these", "those", "my", "your", "our", "his", "her", "its",
    "their", "some", "any", "no", "too", "very", "of", "all",
];

/// The same of what has a name in a program.
#[rustfmt::skip]
pub const CODE_AFTER: &[&str] = &[
    "function", "method", "variable", "class", "hook", "struct", "constant", "component", "enum",
];
#[rustfmt::skip]
pub const CODE_BEFORE: &[&str] = &[
    "function", "method", "variable", "class", "hook", "struct", "constant", "type", "field",
    "enum", "call", "calls", "rename",
];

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

/// Folders, repositories and the like, spoken of in a sentence.
#[rustfmt::skip]
pub const PLACES: &[&str] = &[
    "folder", "folders", "directory", "directories", "repo", "repos", "repository", "repositories",
    "project", "projects", "branch", "branches",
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
