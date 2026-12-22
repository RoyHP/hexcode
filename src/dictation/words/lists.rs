//! The words the rules of [`super`] go by. (Kept several to a line: they
//! are lists to read, not code.)

/// The endings files have, and what else they are heard as.
#[rustfmt::skip]
pub const ENDINGS: &[(&str, &[&str])] = &[
    ("ts", &[]), ("tsx", &[]), ("js", &["jay s"]), ("jsx", &[]), ("mjs", &[]),
    ("json", &["jason", "jayson", "j son", "jsun"]), ("rs", &["ars"]), ("py", &["pie", "pi"]),
    ("md", &["markdown", "mark down"]),
    ("toml", &["tomil", "tommel", "tomal", "tamil", "tumble", "tomo"]), ("yml", &[]),
    ("yaml", &["yamel", "yammel", "yamal"]), ("swift", &[]), ("sh", &[]), ("zsh", &[]),
    ("html", &[]), ("css", &[]), ("scss", &[]), ("txt", &["text"]), ("log", &[]), ("lock", &[]),
    ("go", &[]), ("rb", &[]), ("java", &[]), ("kt", &[]), ("cpp", &[]), ("php", &[]),
    ("sql", &["sequel"]), ("csv", &[]), ("xml", &[]), ("svg", &[]), ("png", &[]),
    ("jpg", &["jpeg"]), ("gif", &[]), ("pdf", &[]), ("env", &[]), ("local", &[]), ("conf", &[]),
    ("vue", &["view"]), ("wgsl", &[]), ("plist", &["p list"]), ("com", &[]), ("dev", &[]),
    ("org", &[]), ("io", &[]), ("ai", &[]), ("net", &[]),
];

/// Those of them that addresses have, not files.
#[rustfmt::skip]
pub const ADDRESSES: &[&str] = &[
    "com", "org", "io", "dev", "ai", "net",
];

/// Files whose name begins with a dot, as "dot env" is.
#[rustfmt::skip]
pub const DOTTED: &[&str] = &[
    "env", "gitignore", "gitattributes", "github", "claude", "vscode", "zshrc", "bashrc", "npmrc",
    "nvmrc", "ssh", "config", "local", "dockerignore", "editorconfig", "prettierrc",
];

/// Folders whose name says that a slash after it is a path's; and what
/// stands before the slash in a branch's name.
#[rustfmt::skip]
pub const FOLDERS: &[&str] = &[
    "src", "source", "docs", "doc", "test", "tests", "lib", "bin", "scripts", "script", "app",
    "apps", "packages", "components", "pages", "public", "assets", "examples", "crates", "cmd",
    "internal", "target", "build", "dist", "repos", "repo", "work", "users", "library", "config",
    "utils", "hooks", "api", "server", "client", "styles", "vendor", "tools", "home", "etc",
    "tmp", "var", "usr", "opt", "fix", "bugfix", "hotfix", "feature", "features", "feat", "chore",
    "refactor", "release", "origin",
];

/// The folders at the top of a Mac or a Linux machine.
#[rustfmt::skip]
pub const TOP: &[&str] = &[
    "etc", "tmp", "var", "usr", "opt", "bin", "users", "applications", "volumes", "private",
    "dev",
];

/// Claude Code's own commands.
#[rustfmt::skip]
pub const COMMANDS: &[&str] = &[
    "clear", "compact", "config", "context", "cost", "doctor", "help", "init", "login", "logout",
    "mcp", "memory", "model", "permissions", "resume", "review", "rewind", "status", "usage",
    "agents", "hooks", "loop", "simplify",
];

/// Programs whose options are said after them.
#[rustfmt::skip]
pub const PROGRAMS: &[&str] = &[
    "git", "grep", "tail", "head", "ls", "rm", "cp", "mv", "curl", "tar", "ssh", "cargo", "npm",
    "npx", "node", "docker", "kubectl", "python", "pip", "chmod", "find", "ps", "kill", "make",
    "bash", "zsh", "sed", "awk", "cat", "commit", "mkdir", "du", "df", "wc", "sort", "scp",
    "rsync", "claude",
];

/// Options of more than one word, or that a word near them is heard for.
/// (Any other single word after "dash dash" is taken as it is.)
#[rustfmt::skip]
pub const FLAGS: &[&str] = &[
    "all-targets", "all-features", "no-edit", "no-verify", "no-cache", "no-commit", "dry-run",
    "force-with-lease", "set-upstream", "save-dev", "fail-fast", "name-only", "exit-code",
    "allow-empty", "skip-permissions", "dangerously-skip-permissions", "output-format", "oneline",
    "onto", "locked", "amend", "headless", "verbose", "rebase", "release", "continue", "abort",
    "help", "version", "watch", "force", "config", "global", "staged", "cached", "hard", "soft",
    "all", "json", "quiet", "resume", "print", "model", "port", "host", "prod",
];

/// git's commands: those that "get" or "good" before them can only be git
/// for, and those that need more than that.
#[rustfmt::skip]
pub const GIT: &[&str] = &[
    "stash", "rebase", "checkout", "status", "bisect", "cherry-pick", "reset", "fetch", "clone",
    "init", "commit", "push", "pull", "log", "diff", "merge", "add", "branch", "show", "tag",
    "switch", "restore", "blame", "worktree", "remote",
];

/// The developer's words that are the same everywhere, as they are
/// typed. (Case is what most of them are here for; and those the
/// recogniser does not know.) One that is an ordinary word as well (Rust,
/// React, Metal, Swift) is not here: whether it is meant cannot be told,
/// and nothing is lost by a small letter.
#[rustfmt::skip]
pub const BUILT_IN: &[&str] = &[
    "Claude Code", "CLAUDE.md", "AGENTS.md", "Anthropic", "Haiku", "subagent", "subagents", "ssh",
    "git", "GitHub", "GitLab", "GitHub Actions", "npm", "npx", "pnpm", "TypeScript", "JavaScript",
    "Node.js", "Next.js", "Vue.js", "Postgres", "PostgreSQL", "SQLite", "Redis", "Vite", "Vitest",
    "Tailwind", "wgpu", "WebGPU", "macOS", "iOS", "tmux", "YAML", "TOML", "API", "CLI", "UTF-8",
    "WebSocket", "WebSockets", "clippy", "OAuth", "Kubernetes", "kubectl", "Terraform", "Xcode",
    "Django", "FastAPI", "ESLint", "GraphQL", "nginx", "Ubuntu", "Homebrew", "cargo", "Docker",
    "repo", "localhost", "stdout", "stderr", "stdin", "regex", "async", "README", "README.md",
    "Makefile", "Dockerfile", "changelog", "CHANGELOG.md", "package.json", "package-lock.json",
    "tsconfig.json", "Cargo.toml", "Cargo.lock", "docker-compose.yml", "pyproject.toml",
    "requirements.txt", "settings.json", "index.html", "index.ts", "main.rs", "lib.rs", "main.py",
    ".env", ".env.local", ".gitignore", ".zshrc", "/etc/hosts", "~/.zshrc", "~/.ssh/config",
    "vite.config.ts", "getters", "middleware", "frontend", "backend", "monorepo", "codebase",
    "webhook", "webhooks", "Ghostty", "Neovim",
];

/// Those of them that are taken by their sound as well: long enough, and
/// like nothing else that is said. (And the files among them. The rest
/// have to be heard to the letter: "a clip" is no clippy, "red is" no
/// Redis.)
#[rustfmt::skip]
pub const BY_SOUND: &[&str] = &[
    "Claude Code", "Haiku", "subagent", "GitHub", "GitLab", "GitHub Actions", "TypeScript",
    "JavaScript", "Postgres", "PostgreSQL", "SQLite", "Vitest", "Tailwind", "tmux", "WebSocket",
    "WebSockets", "Kubernetes", "kubectl", "Terraform", "Docker", "Dockerfile", "GraphQL",
    "Homebrew", "localhost",
];

/// How some of them are said, where that is neither as they are written
/// nor letter by letter.
#[rustfmt::skip]
pub const SAID: &[(&str, &[&str])] = &[
    ("claude", &["cloud", "clawed"]), ("json", &["jason"]), ("sql", &["sequel", "s q l"]), ("sqlite", &["sequel lite", "s q lite"]),
    ("postgresql", &["postgres q l"]), ("src", &["source", "s r c"]), ("tmux", &["t mux"]),
    ("macos", &["mac o s"]), ("ios", &["i o s"]), ("oauth", &["o auth"]),
    ("kubectl", &["cube control", "cube c t l", "cube cuttle"]), ("nginx", &["engine x"]),
    ("toml", &["tomal"]), ("yaml", &["yammel"]), ("tsconfig", &["t s config"]),
    ("pyproject", &["pie project"]), ("vitest", &["v test", "veet test", "vie test"]),
    ("vite", &["veet"]), ("env", &["env", "e n v"]), ("etc", &["e t c", "etcetera"]),
    ("tmp", &["temp", "t m p"]), ("eslint", &["e s lint"]), ("fastapi", &["fast a p i"]),
    ("graphql", &["graph q l"]), ("webgpu", &["web g p u"]), ("wgpu", &["w g p u"]),
    ("utf", &["u t f"]), ("zshrc", &["z s h r c"]),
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
    "over", "about", "please", "open", "check", "checks", "see", "look", "run", "use", "move",
    "read", "delete", "compare", "merge", "write", "has", "have", "had", "also", "only", "both",
];

/// Words that say a name comes next, or has just been said.
#[rustfmt::skip]
pub const BEFORE: &[&str] = &[
    "function", "method", "variable", "class", "type", "component", "hook", "branch", "project",
    "folder", "directory", "file", "package", "crate", "module", "table", "field", "command",
    "repo", "repository", "library", "call", "calls", "called", "calling", "rename", "deploy",
    "script", "constant", "struct", "enum",
];
#[rustfmt::skip]
pub const AFTER: &[&str] = &[
    "project", "repo", "repository", "branch", "folder", "directory", "file", "function",
    "method", "package", "crate", "library", "module", "component", "class", "hook", "script",
    "struct",
];

/// Words in whose sentence two numbers run together can be a version.
#[rustfmt::skip]
pub const SHIPPING: &[&str] = &[
    "ship", "shipped", "ships", "shipping", "release", "released", "releases", "version",
    "versions", "tag", "tagged", "bump", "bumped", "upgrade", "upgraded", "changelog", "out",
];
/// And those that say so of a number something went into, or came from.
#[rustfmt::skip]
pub const CHANGING: &[&str] = &[
    "goes", "went", "landed", "broke", "broken", "fixed", "move", "moved", "update", "updated",
    "added", "removed", "works", "worked",
];
/// What may follow a version and is not what there are so many of. (Nor
/// are the words of [`LITTLE`].)
#[rustfmt::skip]
pub const UNCOUNTED: &[&str] = &[
    "yet", "out", "now", "first", "before", "after", "instead", "today", "tomorrow", "again",
    "next", "soon", "went", "came", "broke",
];
/// What there may be a status, a log or a commit of, and git is not meant.
#[rustfmt::skip]
pub const COUNTED: &[&str] = &[
    "from", "of", "message", "messages", "notifications", "updates", "request", "requests",
    "report", "reports", "names", "hashes", "files", "entries",
];
/// What there is of JSON, and what is spoken of with SQL.
pub const OF_JSON: &[&str] = &[
    "file", "files", "object", "schema", "response", "parser", "output", "config",
];
#[rustfmt::skip]
pub const OF_SQL: &[&str] = &[
    "query", "queries", "database", "databases", "table", "tables", "sqlite", "postgres", "mysql",
    "sq", "migration", "migrations",
];
/// What gives JSON, and what it is spoken of with.
#[rustfmt::skip]
pub const GIVING: &[&str] = &[
    "returns", "return", "as", "is", "in", "parse", "parses", "send", "sends", "print", "prints",
];
#[rustfmt::skip]
pub const LIKE_JSON: &[&str] = &[
    "api", "yaml", "toml", "xml", "csv", "schema", "endpoint", "payload", "parser", "request",
];

/// What a thing has before it and what is done has not: "the read me".
pub const ARTICLES: &[&str] = &["the", "our", "a", "this", "second", "nd", "new", "own"];
