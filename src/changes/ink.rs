//! A little colour for the text of a file: comments set back, and what is
//! quoted, numbers and a language's own words each a shade apart. No more
//! than that, so that what stands out is always what has changed.
//!
//! A language is told by the ending of the file's name, and is no more here
//! than how its comments begin, what it quotes with, and some words. It is
//! right for ordinary code and gives way where it would have to know more:
//! what is quoted and does not end on its line is not coloured, unless the
//! language has quotes that go on.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Comment,
    Quoted,
    Number,
    Word,
}

/// A line longer than this is not looked through.
const LINE_MOST: usize = 2_000;

#[derive(Debug)]
struct Language {
    /// What the rest of a line is a comment after.
    line: &'static [&'static str],
    /// What a comment is between.
    block: Option<(&'static str, &'static str)>,
    quotes: &'static [char],
    /// Quotes that go on over lines.
    long: &'static [&'static str],
    words: &'static [&'static str],
    /// Words are the same in capitals.
    any_case: bool,
}

const NOTHING: Language = Language {
    line: &[],
    block: None,
    quotes: &[],
    long: &[],
    words: &[],
    any_case: false,
};

const BRACES: &[&str] = &[
    "abstract",
    "as",
    "async",
    "await",
    "bool",
    "boolean",
    "break",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "constructor",
    "continue",
    "crate",
    "default",
    "defer",
    "do",
    "double",
    "dyn",
    "else",
    "enum",
    "export",
    "extends",
    "extension",
    "extern",
    "false",
    "final",
    "finally",
    "float",
    "fn",
    "for",
    "foreach",
    "from",
    "fun",
    "func",
    "function",
    "go",
    "guard",
    "if",
    "impl",
    "implements",
    "import",
    "in",
    "inline",
    "instanceof",
    "int",
    "interface",
    "internal",
    "is",
    "let",
    "long",
    "loop",
    "match",
    "mod",
    "move",
    "mut",
    "namespace",
    "new",
    "nil",
    "null",
    "nullptr",
    "operator",
    "override",
    "package",
    "private",
    "protected",
    "protocol",
    "pub",
    "public",
    "readonly",
    "ref",
    "return",
    "self",
    "Self",
    "short",
    "signed",
    "sizeof",
    "static",
    "struct",
    "super",
    "switch",
    "template",
    "this",
    "throw",
    "throws",
    "trait",
    "true",
    "try",
    "type",
    "typedef",
    "typeof",
    "typename",
    "undefined",
    "union",
    "unsafe",
    "unsigned",
    "use",
    "using",
    "val",
    "var",
    "virtual",
    "void",
    "volatile",
    "when",
    "where",
    "while",
    "yield",
];

const SCRIPTS: &[&str] = &[
    "alias", "and", "as", "assert", "async", "await", "begin", "break", "case", "class",
    "continue", "def", "defined", "del", "do", "done", "elif", "else", "elsif", "end", "ensure",
    "esac", "except", "export", "false", "False", "fi", "finally", "for", "from", "function",
    "global", "if", "import", "in", "is", "lambda", "let", "local", "module", "next", "nil",
    "None", "nonlocal", "not", "or", "pass", "raise", "require", "rescue", "return", "self", "set",
    "super", "then", "true", "True", "try", "undef", "unless", "until", "when", "while", "with",
    "yield",
];

const QUERIES: &[&str] = &[
    "add",
    "all",
    "alter",
    "and",
    "as",
    "asc",
    "begin",
    "between",
    "by",
    "cascade",
    "case",
    "check",
    "column",
    "commit",
    "constraint",
    "create",
    "cross",
    "default",
    "delete",
    "desc",
    "distinct",
    "drop",
    "else",
    "end",
    "exists",
    "foreign",
    "from",
    "function",
    "group",
    "having",
    "if",
    "in",
    "index",
    "inner",
    "insert",
    "into",
    "is",
    "join",
    "key",
    "left",
    "like",
    "limit",
    "not",
    "null",
    "offset",
    "on",
    "or",
    "order",
    "outer",
    "primary",
    "references",
    "returning",
    "right",
    "rollback",
    "select",
    "set",
    "table",
    "then",
    "union",
    "unique",
    "update",
    "using",
    "values",
    "view",
    "when",
    "where",
    "with",
];

const LUA: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in",
    "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

fn language(file: &str) -> Language {
    let name = file.to_ascii_lowercase();
    let ending = match name.rsplit_once('.') {
        Some((before, ending)) if !before.is_empty() => ending,
        // (`Makefile`, `.gitignore`.)
        _ => name.trim_start_matches('.'),
    };
    let braces = Language {
        line: &["//"],
        block: Some(("/*", "*/")),
        quotes: &['"', '\''],
        words: BRACES,
        ..NOTHING
    };
    let hashes = Language {
        line: &["#"],
        quotes: &['"', '\''],
        words: SCRIPTS,
        ..NOTHING
    };
    match ending {
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "mts" | "cts" => Language {
            long: &["`"],
            ..braces
        },
        "go" => Language {
            long: &["`"],
            ..braces
        },
        // (`'` begins a lifetime as often as it quotes a letter.)
        "rs" => Language {
            quotes: &['"'],
            ..braces
        },
        "swift" | "kt" | "kts" | "scala" | "java" => Language {
            long: &["\"\"\""],
            ..braces
        },
        "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "m" | "mm" | "cs" | "dart" | "zig"
        | "metal" | "wgsl" | "glsl" | "hlsl" | "proto" | "groovy" | "gradle" | "php" | "sol" => {
            braces
        }
        "scss" | "less" => Language {
            words: &[],
            ..braces
        },
        "css" => Language {
            line: &[],
            words: &[],
            ..braces
        },
        "json" | "jsonc" | "json5" => Language {
            line: &["//"],
            quotes: &['"'],
            words: &["true", "false", "null"],
            ..NOTHING
        },
        "py" | "pyi" => Language {
            long: &["\"\"\"", "'''"],
            ..hashes
        },
        "rb" | "sh" | "bash" | "zsh" | "fish" | "pl" | "pm" | "r" | "ex" | "exs" | "gemspec"
        | "rake" | "gemfile" | "rakefile" => hashes,
        "yml" | "yaml" | "toml" | "conf" | "cfg" | "properties" | "env" | "tf" | "nix"
        | "makefile" | "mk" | "dockerfile" | "cmake" | "gitignore" | "gitattributes"
        | "editorconfig" => Language {
            words: &["true", "false", "null"],
            ..hashes
        },
        "ini" => Language {
            line: &["#", ";"],
            ..NOTHING
        },
        "sql" => Language {
            line: &["--"],
            block: Some(("/*", "*/")),
            quotes: &['\'', '"'],
            words: QUERIES,
            any_case: true,
            ..NOTHING
        },
        "lua" => Language {
            line: &["--"],
            quotes: &['"', '\''],
            words: LUA,
            ..NOTHING
        },
        "html" | "htm" | "xml" | "svg" | "plist" | "vue" | "svelte" => Language {
            block: Some(("<!--", "-->")),
            ..NOTHING
        },
        _ => NOTHING,
    }
}

/// Goes through a file a line after another, and says what is what in each.
pub struct Inker {
    language: Language,
    /// What the line before left open, and what ends it.
    open: Option<(Ink, &'static str)>,
}

impl Inker {
    /// For a file of this name.
    pub fn new(file: &str) -> Self {
        Self {
            language: language(file),
            open: None,
        }
    }

    /// What of the next line is in which ink, by where it is (in bytes).
    pub fn line(&mut self, text: &str) -> Vec<(Range<usize>, Ink)> {
        let mut out = Vec::new();
        let of = &self.language;
        if text.len() > LINE_MOST {
            self.open = None;
            return out;
        }
        let mut at = 0;
        if let Some((ink, end)) = self.open {
            match text.find(end) {
                Some(found) => {
                    at = found + end.len();
                    self.open = None;
                    out.push((0..at, ink));
                }
                None => {
                    out.push((0..text.len(), ink));
                    return out;
                }
            }
        }
        let mut before = text[..at].chars().next_back();
        while let Some(c) = text[at..].chars().next() {
            let rest = &text[at..];
            // A comment to the end of the line: not in the middle of a word
            // or an address (`${#x}`, `https://`).
            let apart = before.is_none_or(char::is_whitespace);
            let begins = |sign: &str| {
                rest.starts_with(sign) && (apart || (sign == "//" && before != Some(':')))
            };
            if of.line.iter().any(|sign| begins(sign)) {
                out.push((at..text.len(), Ink::Comment));
                return out;
            }
            let block = of.block.filter(|(from, _)| rest.starts_with(from));
            let long = of.long.iter().find(|quote| rest.starts_with(**quote));
            let opened = block
                .map(|(from, to)| (Ink::Comment, from, to))
                .or_else(|| long.map(|quote| (Ink::Quoted, *quote, *quote)));
            if let Some((ink, from, to)) = opened {
                let Some(end) = rest[from.len()..].find(to) else {
                    self.open = Some((ink, to));
                    out.push((at..text.len(), ink));
                    return out;
                };
                let end = at + from.len() + end + to.len();
                out.push((at..end, ink));
                (at, before) = (end, to.chars().next_back());
                continue;
            }
            if of.quotes.contains(&c)
                && let Some(end) = closing(rest, c)
            {
                out.push((at..at + end, Ink::Quoted));
                (at, before) = (at + end, Some(c));
                continue;
            }
            if c.is_alphanumeric() || c == '_' || c == '$' {
                let long = rest
                    .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
                    .unwrap_or(rest.len());
                let word = &rest[..long];
                if c.is_ascii_digit() {
                    if !of.quotes.is_empty() {
                        out.push((at..at + long, Ink::Number));
                    }
                } else if before != Some('.')
                    && (of.words.contains(&word)
                        || (of.any_case && of.words.contains(&&*word.to_ascii_lowercase())))
                {
                    out.push((at..at + long, Ink::Word));
                }
                (at, before) = (at + long, word.chars().next_back());
                continue;
            }
            (at, before) = (at + c.len_utf8(), Some(c));
        }
        out
    }
}

/// Where what is quoted from the start of `text` ends, on this line.
fn closing(text: &str, quote: char) -> Option<usize> {
    let mut escaped = false;
    for (at, c) in text.char_indices().skip(1) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            c if c == quote => return Some(at + c.len_utf8()),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inked(file: &str, text: &str) -> Vec<Vec<(String, Ink)>> {
        let mut inker = Inker::new(file);
        text.split('\n')
            .map(|line| {
                let inks = inker.line(line);
                inks.into_iter()
                    .map(|(at, ink)| (line[at].to_owned(), ink))
                    .collect()
            })
            .collect()
    }

    fn one(file: &str, line: &str) -> Vec<(String, Ink)> {
        inked(file, line).remove(0)
    }

    fn of(word: &str, ink: Ink) -> (String, Ink) {
        (word.to_owned(), ink)
    }

    #[test]
    fn each_kind_of_thing_has_its_ink() {
        use Ink::{Comment, Number, Quoted, Word};
        assert_eq!(
            one("a.ts", r#"const x = "a // b" + 12; // and "so" on"#),
            [
                of("const", Word),
                of("\"a // b\"", Quoted),
                of("12", Number),
                of("// and \"so\" on", Comment),
            ]
        );
        assert_eq!(one("a.rs", "fn f<'a>(x: &'a str) {}"), [of("fn", Word)]);
        assert_eq!(one("a.rs", r#"f("a \" b")"#), [of(r#""a \" b""#, Quoted)]);
        assert_eq!(one("a.sh", "echo ${#x} # so"), [of("# so", Comment)]);
        assert_eq!(one("a.scss", "a: url(https://x.example)"), []);
        assert_eq!(one("a.ts", "x.type = 1"), [of("1", Number)]);
        assert_eq!(
            one("a.sql", "SELECT a -- b"),
            [of("SELECT", Word), of("-- b", Comment)]
        );
        // A quote that does not end here is none.
        assert_eq!(one("a.ts", "// don't"), [of("// don't", Comment)]);
        assert_eq!(one("a.js", "it's"), []);
        assert_eq!(one("Dockerfile", "# x"), [of("# x", Comment)]);
        // Words of no language are words.
        for plain in ["plan.md", "notes", "a.txt", "data.csv", ""] {
            assert_eq!(one(plain, "if \"this\" # 1 // so"), [], "{plain}");
        }
    }

    #[test]
    fn what_goes_on_over_lines_goes_on() {
        use Ink::{Comment, Quoted, Word};
        assert_eq!(
            inked("a.c", "x /* one\n two\n three */ return"),
            [
                vec![of("/* one", Comment)],
                vec![of(" two", Comment)],
                vec![of(" three */", Comment), of("return", Word)],
            ]
        );
        assert_eq!(
            inked("a.py", "\"\"\"doc\nmore\"\"\" if"),
            [
                vec![of("\"\"\"doc", Quoted)],
                vec![of("more\"\"\"", Quoted), of("if", Word)]
            ]
        );
        // Letters of any length, and a line without end.
        assert_eq!(one("a.ts", "// 工作 é"), [of("// 工作 é", Comment)]);
        assert_eq!(one("a.ts", &format!("// {}", "x".repeat(5_000))), []);
    }
}
