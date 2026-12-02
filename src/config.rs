//! The user's configuration file, `~/.config/hexcode/config.json`:
//! machines to run sessions on, folders whose repositories are offered for
//! new sessions, and canned prompts.

use std::{fs, path::Path};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::remote::Machine;

/// A piece of text that can be typed into any session on request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub name: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub machines: Vec<Machine>,
    /// Folders whose subdirectories are offered when starting a session.
    pub repo_roots: Vec<String>,
    pub prompts: Vec<Prompt>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            machines: Vec::new(),
            repo_roots: vec!["~/repos".to_owned()],
            prompts: Vec::new(),
        }
    }
}

impl Config {
    pub fn from_json(value: &Value) -> Self {
        let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
        let list = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        let defaults = Self::default();
        Self {
            machines: list("machines")
                .iter()
                .filter_map(|m| {
                    let name = text(m, "name")?;
                    let host = text(m, "host").unwrap_or_else(|| name.clone());
                    // A host starting with a dash would be read by ssh as
                    // an option.
                    (!name.trim().is_empty() && !host.trim().is_empty() && !host.starts_with('-'))
                        .then_some(Machine { name, host })
                })
                .collect(),
            repo_roots: match value.get("repo_roots").and_then(Value::as_array) {
                Some(roots) => roots
                    .iter()
                    .filter_map(|r| r.as_str().map(str::to_owned))
                    .collect(),
                None => defaults.repo_roots,
            },
            prompts: list("prompts")
                .iter()
                .filter_map(|p| {
                    Some(Prompt {
                        name: text(p, "name")?,
                        text: text(p, "text")?,
                    })
                })
                .collect(),
        }
    }

    /// Read the file. A missing one gives the defaults. One that cannot be
    /// understood also gives the defaults, along with why, so the caller
    /// can say so instead of silently ignoring the user's settings.
    pub fn load(path: &Path) -> (Self, Option<String>) {
        let Ok(bytes) = fs::read(path) else {
            return (Self::default(), None);
        };
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(value) if value.is_object() => (Self::from_json(&value), None),
            Ok(_) => (
                Self::default(),
                Some("config.json is not a JSON object".to_owned()),
            ),
            Err(e) => (
                Self::default(),
                Some(format!("config.json has an error: {e}")),
            ),
        }
    }

    /// Make sure the file exists, so it can be opened in an editor.
    pub fn ensure_exists(path: &Path) -> Result<()> {
        if path.exists() {
            return Ok(());
        }
        let defaults = Self::default();
        let document = json!({
            "machines": [],
            "repo_roots": defaults.repo_roots,
            "prompts": [{ "name": "Example", "text": "Replace this with a prompt you use often." }],
        });
        write_atomically(path, &document)
    }

    /// Add a machine to the file, leaving everything else in it (including
    /// settings this version does not know) as it was.
    pub fn add_machine(path: &Path, machine: &Machine) -> Result<()> {
        edit(path, "machines", |list| {
            list.retain(|m| m.get("name").and_then(Value::as_str) != Some(machine.name.as_str()));
            list.push(json!({ "name": machine.name, "host": machine.host }));
        })
    }

    pub fn remove_machine(path: &Path, name: &str) -> Result<()> {
        edit(path, "machines", |list| {
            list.retain(|m| m.get("name").and_then(Value::as_str) != Some(name));
        })
    }

    pub fn add_prompt(path: &Path, prompt: &Prompt) -> Result<()> {
        edit(path, "prompts", |list| {
            list.push(json!({ "name": prompt.name, "text": prompt.text }));
        })
    }
}

/// Change one list in the file as it is on disk now.
///
/// A file that exists but cannot be parsed is never overwritten: the user
/// is probably in the middle of editing it, and replacing it would destroy
/// their work.
fn edit(path: &Path, key: &str, change: impl FnOnce(&mut Vec<Value>)) -> Result<()> {
    let mut document = match fs::read(path) {
        Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
            Ok(value) if value.is_object() => value,
            Ok(_) => bail!("{} is not a JSON object; not saved", path.display()),
            Err(e) => bail!(
                "{} has an error ({e}); fix it first, not saved",
                path.display()
            ),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            json!({ "machines": [], "repo_roots": Config::default().repo_roots, "prompts": [] })
        }
        Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
    };
    // Something else under that name is the user's to sort out, not to be
    // replaced by a list.
    if document
        .get(key)
        .is_some_and(|v| !v.is_array() && !v.is_null())
    {
        bail!(
            "\"{key}\" in {} is not a list; fix it first, not saved",
            path.display()
        );
    }
    let mut list = document
        .get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    change(&mut list);
    document[key] = Value::Array(list);
    write_atomically(path, &document)
}

/// Write the whole file or none of it: a crash part-way must not leave a
/// truncated config behind.
fn write_atomically(path: &Path, document: &Value) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).context("create config directory")?;
    }
    let text = serde_json::to_string_pretty(document)? + "\n";
    let temporary = path.with_extension(format!("json.{}.tmp", std::process::id()));
    fs::write(&temporary, text).with_context(|| format!("write {}", temporary.display()))?;
    fs::rename(&temporary, path).with_context(|| format!("replace {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_machines_roots_and_prompts() {
        let value = json!({
            "machines": [{ "name": "mini", "host": "user@10.0.0.1" }, { "name": "studio" }, { "host": "x" }],
            "repo_roots": ["~/repos", "~/GW"],
            "prompts": [{ "name": "Review", "text": "Review this carefully." }],
        });
        let config = Config::from_json(&value);
        assert_eq!(
            config.machines,
            [
                Machine {
                    name: "mini".into(),
                    host: "user@10.0.0.1".into()
                },
                // The host defaults to the name; an entry with no name is dropped.
                Machine {
                    name: "studio".into(),
                    host: "studio".into()
                },
            ]
        );
        assert_eq!(config.repo_roots, ["~/repos", "~/GW"]);
        assert_eq!(config.prompts[0].name, "Review");
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("hexcode-config-{name}-{}.json", std::process::id()))
    }

    #[test]
    fn changes_keep_the_rest_of_the_file() {
        let path = scratch("keep");
        fs::write(
            &path,
            r#"{"repo_roots":["~/x"],"future_setting":42,
                "machines":[{"name":"old","host":"old.local","port":2222}],
                "prompts":[{"name":"A","text":"a","tags":["t"]}]}"#,
        )
        .unwrap();
        let mini = Machine {
            name: "mini".into(),
            host: "mini.local".into(),
        };
        Config::add_machine(&path, &mini).unwrap();
        Config::add_prompt(
            &path,
            &Prompt {
                name: "B".into(),
                text: "b".into(),
            },
        )
        .unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        // Settings and per-entry details this version does not know survive.
        assert_eq!(saved["future_setting"], 42);
        assert_eq!(saved["repo_roots"][0], "~/x");
        assert_eq!(saved["machines"][0]["port"], 2222);
        assert_eq!(saved["prompts"][0]["tags"][0], "t");
        assert_eq!(Config::from_json(&saved).machines.len(), 2);
        assert_eq!(Config::from_json(&saved).prompts.len(), 2);

        Config::remove_machine(&path, "old").unwrap();
        let (config, problem) = Config::load(&path);
        fs::remove_file(&path).unwrap();
        assert_eq!(problem, None);
        assert_eq!(config.machines, [mini]);
    }

    #[test]
    fn a_file_with_an_error_is_reported_and_never_overwritten() {
        let path = scratch("broken");
        let broken = r#"{"machines":[{"name":"mini","host":"mini"},],"repo_roots":["~/x"]}"#;
        fs::write(&path, broken).unwrap();
        let (config, problem) = Config::load(&path);
        assert!(problem.is_some());
        assert!(config.machines.is_empty());
        let added = Config::add_prompt(
            &path,
            &Prompt {
                name: "P".into(),
                text: "p".into(),
            },
        );
        assert!(added.is_err());
        let after = fs::read_to_string(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(after, broken);
    }

    #[test]
    fn a_missing_file_gives_defaults_and_can_be_created() {
        let (config, problem) = Config::load(Path::new("/definitely/not/here.json"));
        assert!(config.machines.is_empty() && problem.is_none());
        assert_eq!(config.repo_roots, ["~/repos"]);

        let path = scratch("fresh");
        let _ = fs::remove_file(&path);
        Config::ensure_exists(&path).unwrap();
        let (created, problem) = Config::load(&path);
        fs::remove_file(&path).unwrap();
        assert!(problem.is_none());
        assert_eq!(created.prompts.len(), 1);
    }
}
