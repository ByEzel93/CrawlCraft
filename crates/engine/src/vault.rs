//! The sign-ins, keys and passwords a person wants remembered between runs: an encrypted file in the
//! settings folder, whose key only the system's own password store has. (The file is apart from the
//! store because Windows takes no more than 2,560 bytes there, and a site's cookies are more.)

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::ai::Provider;
use crawlcraft_core::config::{Authentication, GoogleService};
use serde::{Deserialize, Serialize};

use crate::{ahrefs, google, mail, majestic, moz, oauth, pagespeed};

const FILE: &str = "sign-ins";
/// What the file starts with: whose it is and how it is written.
const KIND: &[u8] = b"CrawlCraft sign-ins 1\n";
/// The name of the proxy's password in [`SignIns::keys`].
pub const PROXY_PASSWORD: &str = "proxy password";
/// How long a crawl nobody watches waits for the system, which may be asking for permission on the screen.
const PATIENCE: Duration = Duration::from_secs(60);

const UNREADABLE: &str = "The file can't be read on this computer. Turn remembering off and on again to start anew.";

/// What is remembered.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SignIns {
    /// The sites' passwords and logins.
    pub auth: Authentication,
    /// Keys, passwords and permissions, by the environment variable each can also come from.
    pub keys: BTreeMap<String, String>,
}

/// Names only: none of it may reach a log.
impl std::fmt::Debug for SignIns {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignIns").field("keys", &self.keys.keys()).finish_non_exhaustive()
    }
}

/// What an AI provider's key is remembered as: with the server it was entered for, so that settings
/// naming another one don't get hold of it.
fn ai_name(c: &CrawlConfig, p: Provider) -> String {
    let name = p.key_variable().unwrap_or(p.label());
    let server = c.ai.server(p);
    if server == p.server() { name.to_string() } else { format!("{name} {server}") }
}

/// Every key of the configuration with its name, also those that are empty.
fn slots(c: &mut CrawlConfig) -> Vec<(String, &mut String)> {
    let ai: BTreeMap<Provider, String> = Provider::ALL.into_iter().map(|p| (p, ai_name(c, p))).collect();
    let apis = &mut c.apis;
    for p in Provider::ALL {
        apis.ai_keys.entry(p).or_default();
    }
    for s in GoogleService::ALL {
        apis.google.permissions.entry(s).or_default();
    }
    let mut all = vec![
        (pagespeed::KEY_VARIABLE.to_string(), &mut apis.pagespeed_key.0),
        (majestic::KEY_VARIABLE.to_string(), &mut apis.majestic_key.0),
        (ahrefs::KEY_VARIABLE.to_string(), &mut apis.ahrefs_key.0),
        (moz::KEY_VARIABLE.to_string(), &mut apis.moz_token.0),
        (google::CLIENT_ID_VARIABLE.to_string(), &mut apis.google.client_id),
        (google::CLIENT_SECRET_VARIABLE.to_string(), &mut apis.google.client_secret.0),
    ];
    all.extend(apis.google.permissions.iter_mut().map(|(s, given)| (google::variable(*s).to_string(), &mut given.0)));
    all.extend(apis.ai_keys.iter_mut().filter_map(|(p, key)| Some((ai.get(p)?.clone(), &mut key.0))));
    all
}

impl SignIns {
    /// Those `c` holds, with the passwords of the e-mail account and the proxy. What there is a place
    /// for and nothing in is empty.
    pub fn of(c: &CrawlConfig, smtp: &str, proxy: &str) -> SignIns {
        let mut c = c.clone();
        let mut keys: BTreeMap<String, String> = slots(&mut c).into_iter().map(|(name, value)| (name, value.clone())).collect();
        keys.insert(mail::PASSWORD_VARIABLE.into(), smtp.into());
        keys.insert(PROXY_PASSWORD.into(), proxy.into());
        SignIns { auth: c.auth, keys }
    }

    pub fn is_empty(&self) -> bool {
        self.auth == Authentication::default() && self.keys.values().all(String::is_empty)
    }

    /// These as far as `mine` has a place for them: a key entered for another server has none.
    pub fn among(&self, mine: &SignIns) -> SignIns {
        SignIns { auth: self.auth.clone(), keys: mine.keys.keys().map(|name| (name.clone(), self.key(name).to_string())).collect() }
    }

    /// The keys `known` had no place for.
    pub fn beyond(&self, known: &SignIns) -> SignIns {
        let keys = self.keys.iter().filter(|(name, _)| !known.keys.contains_key(*name)).map(|(name, key)| (name.clone(), key.clone())).collect();
        SignIns { auth: Authentication::default(), keys }
    }

    /// The key or password called `name`; empty when there is none.
    pub fn key(&self, name: &str) -> &str {
        self.keys.get(name).map_or("", String::as_str)
    }

    /// Fills in what `c` has none of.
    pub fn give(&self, c: &mut CrawlConfig) {
        if c.auth == Authentication::default() {
            c.auth = self.auth.clone();
        }
        for (name, value) in slots(c) {
            if value.is_empty() {
                *value = self.key(&name).to_string();
            }
        }
        c.apis.ai_keys.retain(|_, key| !key.0.is_empty());
        c.apis.google.permissions.retain(|_, given| !given.0.is_empty());
    }

    /// Without those the environment has: what someone set there for a run is what they want used.
    fn beside_environment(mut self) -> SignIns {
        self.keys.retain(|name, _| std::env::var(name).map_or(true, |v| v.trim().is_empty()));
        self
    }

    /// These with what changed between `known` and `mine`.
    fn changed(mut self, known: &SignIns, mine: &SignIns) -> SignIns {
        if known.auth != mine.auth {
            self.auth = mine.auth.clone();
        }
        for (name, now) in mine.keys.iter().filter(|(name, now)| known.key(name) != now.as_str()) {
            self.keys.insert(name.clone(), now.clone());
        }
        self.keys.retain(|_, key| !key.is_empty());
        self
    }
}

/// Where the file's key is kept.
pub trait Keeper: Send + Sync {
    fn get(&self) -> Result<Option<String>, String>;
    fn set(&self, key: &str) -> Result<(), String>;
    fn remove(&self) -> Result<(), String>;
}

/// The system's password store.
struct System;

impl System {
    fn entry() -> Result<keyring::Entry, String> {
        keyring::Entry::new("CrawlCraft", "Remembered sign-ins").map_err(|e| refused(&e))
    }
}

fn refused(e: &keyring::Error) -> String {
    format!("The system's password store can't be used: {e}")
}

impl Keeper for System {
    fn get(&self) -> Result<Option<String>, String> {
        match System::entry()?.get_password() {
            Ok(key) => Ok(Some(key)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(refused(&e)),
        }
    }

    fn set(&self, key: &str) -> Result<(), String> {
        System::entry()?.set_password(key).map_err(|e| refused(&e))
    }

    fn remove(&self) -> Result<(), String> {
        match System::entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(refused(&e)),
        }
    }
}

/// The file and the keeper of its key.
pub struct Vault {
    file: PathBuf,
    keeper: Box<dyn Keeper>,
}

impl Vault {
    /// This person's own. None without a settings folder.
    pub fn own() -> Option<Vault> {
        crate::library::app_folder().map(|dir| Vault::new(dir.join(FILE), Box::new(System)))
    }

    pub fn new(file: PathBuf, keeper: Box<dyn Keeper>) -> Vault {
        Vault { file, keeper }
    }

    /// Whether anything is remembered.
    pub fn exists(&self) -> bool {
        self.file.exists()
    }

    /// The cipher; without `make`, only when there is a key already.
    fn cipher(&self, make: bool) -> Result<RandomizedNonceKey, String> {
        let key = match self.keeper.get()? {
            Some(key) => key,
            None if make => {
                let key = STANDARD.encode(oauth::random::<32>()?);
                self.keeper.set(&key)?;
                key
            }
            None => return Err(UNREADABLE.into()),
        };
        let key = STANDARD.decode(key).map_err(|_| UNREADABLE)?;
        RandomizedNonceKey::new(&AES_256_GCM, &key).map_err(|_| UNREADABLE.to_string())
    }

    /// What is remembered; nothing when there is no file.
    pub fn read(&self) -> Result<SignIns, String> {
        let bytes = match std::fs::read(&self.file) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(SignIns::default()),
            Err(e) => return Err(format!("{}: {e}", self.file.display())),
        };
        let (nonce, sealed) = bytes.strip_prefix(KIND).and_then(|b| b.split_at_checked(NONCE_LEN)).ok_or(UNREADABLE)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| UNREADABLE)?;
        let mut sealed = sealed.to_vec();
        let text = self.cipher(false)?.open_in_place(nonce, Aad::from(KIND), &mut sealed).map_err(|_| UNREADABLE)?;
        serde_json::from_slice(text).map_err(|_| UNREADABLE.to_string())
    }

    /// Remembers what changed between `known` and `mine`, so that another window's changes stay;
    /// returns all there is now. A file that can't be read is left alone.
    pub fn save(&self, known: &SignIns, mine: &SignIns) -> Result<SignIns, String> {
        let before = self.read()?;
        let now = before.clone().changed(known, mine);
        if now == before {
            return Ok(now);
        }
        let mut sealed = serde_json::to_vec(&now).map_err(|e| e.to_string())?;
        let nonce = self.cipher(true)?.seal_in_place_append_tag(Aad::from(KIND), &mut sealed).map_err(|_| "The sign-ins couldn't be encrypted")?;
        crate::session::write_whole(&self.file, &[KIND, nonce.as_ref(), &sealed].concat())?;
        Ok(now)
    }

    /// Deletes the file and its key.
    pub fn forget(&self) -> Result<(), String> {
        match std::fs::remove_file(&self.file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", self.file.display())),
            _ => {}
        }
        self.keeper.remove()
    }
}

/// The person's remembered sign-ins, for a crawl nobody watches: without those the environment has.
pub(crate) fn unattended() -> Result<SignIns, String> {
    // Without a file the system isn't asked at all.
    let Some(vault) = Vault::own().filter(Vault::exists) else { return Ok(SignIns::default()) };
    let read = crate::in_background(move || vault.read()).recv_timeout(PATIENCE);
    read.unwrap_or_else(|_| Err("The system's password store didn't answer".into())).map(SignIns::beside_environment)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use crawlcraft_core::config::{Credential, Secret};

    use super::*;

    #[derive(Clone, Default)]
    struct Drawer(Arc<Mutex<Option<String>>>);

    impl Keeper for Drawer {
        fn get(&self) -> Result<Option<String>, String> {
            Ok(self.0.lock().expect("drawer").clone())
        }
        fn set(&self, key: &str) -> Result<(), String> {
            *self.0.lock().expect("drawer") = Some(key.into());
            Ok(())
        }
        fn remove(&self) -> Result<(), String> {
            *self.0.lock().expect("drawer") = None;
            Ok(())
        }
    }

    fn signed_in() -> CrawlConfig {
        let mut c = CrawlConfig::default();
        c.auth.credentials.push(Credential { target: "a.test".into(), username: "me".into(), password: "swordfish".into() });
        c.apis.moz_token = Secret("moz-secret".into());
        c.apis.google.permissions.insert(GoogleService::Sheets, Secret("sheets-secret".into()));
        c.apis.ai_keys.insert(Provider::OpenAi, Secret("ai-secret".into()));
        c
    }

    #[test]
    fn what_was_signed_in_to_comes_back_and_the_file_shows_none_of_it() {
        let dir = std::env::temp_dir().join(format!("crawlcraft-vault-{}", std::process::id()));
        let (file, drawer) = (dir.join(FILE), Drawer::default());
        let vault = Vault::new(file.clone(), Box::new(drawer.clone()));
        assert_eq!(vault.read(), Ok(SignIns::default()), "nothing yet");
        let c = signed_in();
        let mine = SignIns::of(&c, "mail-secret", "");
        vault.save(&SignIns::default(), &mine).expect("saves");
        let bytes = std::fs::read(&file).expect("the file");
        let holds = |s: &str| bytes.windows(s.len()).any(|w| w == s.as_bytes());
        for secret in ["swordfish", "moz-secret", "sheets-secret", "ai-secret", "mail-secret", "a.test"] {
            assert!(!holds(secret), "{secret} is in the file");
        }
        let back = vault.read().expect("reads");
        assert_eq!((back.key(mail::PASSWORD_VARIABLE), &back.among(&mine)), ("mail-secret", &mine));
        let mut empty = CrawlConfig::default();
        back.give(&mut empty);
        assert_eq!((empty.auth, empty.apis), (c.auth, c.apis));
        // Another window's changes stay, and what was signed out of goes.
        let mut other = mine.clone();
        other.keys.insert(ahrefs::KEY_VARIABLE.into(), "theirs".into());
        vault.save(&mine, &other).expect("saves");
        let mut out = mine.clone();
        out.keys.insert(moz::KEY_VARIABLE.into(), String::new());
        vault.save(&mine, &out).expect("saves");
        let now = vault.read().expect("reads");
        assert_eq!((now.key(ahrefs::KEY_VARIABLE), now.key(moz::KEY_VARIABLE)), ("theirs", ""));
        // Without its key the file is of no use, and isn't written over.
        let key = drawer.0.lock().expect("drawer").take();
        assert_eq!((vault.read(), vault.save(&mine, &out)), (Err(UNREADABLE.into()), Err(UNREADABLE.into())));
        assert_eq!(drawer.0.lock().expect("drawer").clone(), None, "no new key for a file another one opens");
        *drawer.0.lock().expect("drawer") = key;
        // One changed byte is noticed.
        let mut bytes = std::fs::read(&file).expect("the file");
        *bytes.last_mut().expect("bytes") ^= 1;
        std::fs::write(&file, bytes).expect("writes");
        assert_eq!(vault.read(), Err(UNREADABLE.into()));
        vault.forget().expect("forgets");
        assert_eq!((file.exists(), drawer.0.lock().expect("drawer").clone()), (false, None));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_key_goes_only_to_the_server_it_was_entered_for() {
        let kept = SignIns::of(&signed_in(), "", "");
        let key = |c: &CrawlConfig| c.apis.ai_keys.get(&Provider::OpenAi).map(|k| k.0.clone());
        let mut elsewhere = CrawlConfig::default();
        elsewhere.ai.openai.server = "https://other.test".into();
        kept.give(&mut elsewhere);
        assert_eq!(key(&elsewhere), None);
        elsewhere.apis.ai_keys.insert(Provider::OpenAi, Secret("its own".into()));
        let mut again = CrawlConfig { ai: elsewhere.ai.clone(), ..CrawlConfig::default() };
        SignIns::of(&elsewhere, "", "").give(&mut again);
        assert_eq!(key(&again).as_deref(), Some("its own"));
        // Going over to another server isn't signing out of the first.
        let (before, now) = (SignIns::of(&signed_in(), "", ""), SignIns::of(&elsewhere, "", ""));
        let both = before.clone().changed(&before, &now);
        assert_eq!(both.keys.values().filter(|k| ["ai-secret", "its own"].contains(&k.as_str())).count(), 2);
        // What is entered already stays.
        let mut entered = CrawlConfig::default();
        entered.apis.moz_token = Secret("newer".into());
        kept.give(&mut entered);
        assert_eq!(entered.apis.moz_token.0, "newer");
    }
}
