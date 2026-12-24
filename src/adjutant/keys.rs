//! Keys and sign-ins, which are kept in the Keychain and nowhere else.
//!
//! Each by a name: `claude`, `clickup`, and `gmail:` with an account's address. None
//! of them is ever in an error's text, in the log or in a file of the app's.

use std::sync::Arc;
#[cfg(test)]
use std::{
    collections::BTreeMap,
    sync::{Mutex, PoisonError},
};

use super::Secret;

pub const CLAUDE: &str = "claude";
pub const TICKETS: &str = "clickup";

pub fn mail(address: &str) -> String {
    format!("gmail:{address}")
}

/// Where keys are kept. Any of these may take as long as the user does to answer the
/// system's question, so none is called on the engine's own thread. An error says
/// why in words for the user.
pub trait Keys: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<Secret>, String>;
    fn set(&self, name: &str, secret: &Secret) -> Result<(), String>;
    /// (One that is not there is as good as removed.)
    fn remove(&self, name: &str) -> Result<(), String>;
}

/// The Keychain; in a development build a folder, if `HEXCODE_ADJUTANT_KEYS` names one.
pub fn theirs() -> Arc<dyn Keys> {
    #[cfg(debug_assertions)]
    if let Some(folder) = std::env::var_os("HEXCODE_ADJUTANT_KEYS").filter(|f| !f.is_empty()) {
        return Arc::new(Folder(folder.into()));
    }
    Arc::new(Keychain)
}

/// What the entries go by there. A development build is another program to the
/// Keychain, which would ask the user about each entry of the installed app's.
const SERVICE: &str = if cfg!(debug_assertions) {
    "HexCode Adjutant (development)"
} else {
    "HexCode Adjutant"
};

/// There is no such entry.
const NOT_THERE: i32 = -25300;

struct Keychain;

fn not_in_a_test() {
    #[cfg(test)]
    panic!("no test touches the Keychain");
}

impl Keychain {
    fn said(e: &security_framework::base::Error) -> String {
        // (Only the number: the system's text names the entry.)
        format!("the Keychain did not allow it ({})", e.code())
    }
}

impl Keys for Keychain {
    fn get(&self, name: &str) -> Result<Option<Secret>, String> {
        not_in_a_test();
        match security_framework::passwords::get_generic_password(SERVICE, name) {
            Ok(bytes) => Ok(String::from_utf8(bytes).ok().map(Secret::new)),
            Err(e) if e.code() == NOT_THERE => Ok(None),
            Err(e) => Err(Self::said(&e)),
        }
    }

    fn set(&self, name: &str, secret: &Secret) -> Result<(), String> {
        not_in_a_test();
        let bytes = secret.reveal().as_bytes();
        security_framework::passwords::set_generic_password(SERVICE, name, bytes)
            .map_err(|e| Self::said(&e))
    }

    fn remove(&self, name: &str) -> Result<(), String> {
        not_in_a_test();
        match security_framework::passwords::delete_generic_password(SERVICE, name) {
            Err(e) if e.code() != NOT_THERE => Err(Self::said(&e)),
            _ => Ok(()),
        }
    }
}

/// Kept until the program ends, for tests.
#[cfg(test)]
#[derive(Default)]
pub struct InMemory(Mutex<BTreeMap<String, Secret>>);

#[cfg(test)]
impl Keys for InMemory {
    fn get(&self, name: &str) -> Result<Option<Secret>, String> {
        let kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(kept.get(name).cloned())
    }

    fn set(&self, name: &str, secret: &Secret) -> Result<(), String> {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.insert(name.to_owned(), secret.clone());
        Ok(())
    }

    fn remove(&self, name: &str) -> Result<(), String> {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.remove(name);
        Ok(())
    }
}

/// A folder with a file for each, for trying a development build out: what is in it
/// can be put there by hand, and the system asks nothing.
#[cfg(debug_assertions)]
struct Folder(std::path::PathBuf);

#[cfg(debug_assertions)]
impl Folder {
    fn file(&self, name: &str) -> std::path::PathBuf {
        let safe = |c: char| match c.is_ascii_alphanumeric() || "@._-".contains(c) {
            true => c,
            false => '-',
        };
        self.0.join(name.chars().map(safe).collect::<String>())
    }

    fn said(e: &std::io::Error) -> String {
        format!("the folder of keys cannot be used ({})", e.kind())
    }
}

#[cfg(debug_assertions)]
impl Keys for Folder {
    fn get(&self, name: &str) -> Result<Option<Secret>, String> {
        match std::fs::read_to_string(self.file(name)) {
            Ok(text) => Ok(Some(Secret::new(text.trim()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Self::said(&e)),
        }
    }

    fn set(&self, name: &str, secret: &Secret) -> Result<(), String> {
        super::store::write_private(&self.file(name), secret.reveal().as_bytes())
            .map_err(|e| Self::said(&e))
    }

    fn remove(&self, name: &str) -> Result<(), String> {
        match std::fs::remove_file(self.file(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Self::said(&e)),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keeps(keys: &dyn Keys) {
        let name = mail("dana@example.com");
        assert_eq!(keys.get(&name), Ok(None));
        assert_eq!(keys.remove(&name), Ok(()));
        keys.set(&name, &Secret::new("one")).unwrap();
        keys.set(&name, &Secret::new("two")).unwrap();
        keys.set(CLAUDE, &Secret::new("three")).unwrap();
        assert_eq!(keys.get(&name), Ok(Some(Secret::new("two"))));
        keys.remove(&name).unwrap();
        assert_eq!(keys.get(&name), Ok(None));
        assert_eq!(keys.get(CLAUDE), Ok(Some(Secret::new("three"))));
    }

    #[test]
    fn a_key_is_kept_by_its_name_until_it_is_removed() {
        keeps(&InMemory::default());
    }

    #[test]
    #[cfg(debug_assertions)]
    fn a_folder_of_keys_is_for_nobody_else_to_read() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::adjutant::store::tests::scratch("keys");
        let folder = Folder(dir.clone());
        keeps(&folder);
        let mode = std::fs::metadata(dir.join(CLAUDE)).unwrap().permissions();
        assert_eq!(mode.mode() & 0o777, 0o600);
        // A name does not lead out of the folder.
        assert_eq!(folder.file("gmail:../../a/b"), dir.join("gmail-..-..-a-b"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
