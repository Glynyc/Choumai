//! The VNDB API token (Phase 3b).
//!
//! The token is only ever stored in the system keyring: Secret Service on Linux
//! (KWallet answers it on Plasma 6), Credential Manager on Windows. Never in
//! SQLite, settings, files, logs, `Debug` output or error messages. Without a
//! keyring it is kept in memory for this session only.
//!
//! `Token` has no `Serialize`, no `Display`, and a redacted `Debug`; the raw
//! value is only reachable through `expose()`, used for the Authorization header.

use std::fmt;
use std::sync::Mutex;

pub const SERVICE: &str = "app.choumai.launcher";
pub const ACCOUNT: &str = "vndb-api-token";

#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    /// A pasted token, trimmed. VNDB tokens are ASCII letters, digits and dashes.
    pub fn parse(s: &str) -> Option<Token> {
        let t = s.trim();
        let ok = (16..=128).contains(&t.len()) && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        ok.then(|| Token(t.to_owned()))
    }

    /// The raw value, for the `Authorization: token …` header only.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(<redacted>)")
    }
}

/// Where the token is kept.
pub trait Store: Send + Sync {
    fn get(&self) -> Result<Option<String>, String>;
    fn set(&self, value: &str) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;
}

/// The system keyring. Every call runs on its own thread: the Secret Service client
/// blocks (KWallet may even ask to be unlocked), and must not run inside tokio.
pub struct Keyring;

#[cfg(any(target_os = "linux", windows))]
mod system {
    use super::*;

    /// keyring's errors can carry the stored bytes (`BadEncoding`), so they are turned
    /// into fixed descriptions here and never formatted with `{:?}`.
    fn describe(e: &keyring::Error) -> String {
        match e {
            keyring::Error::PlatformFailure(inner) | keyring::Error::NoStorageAccess(inner) => {
                format!("the system keyring isn't available ({inner})")
            }
            keyring::Error::BadEncoding(_) => "the stored token isn't valid text".into(),
            keyring::Error::TooLong(..) | keyring::Error::Invalid(..) => "the keyring rejected the token".into(),
            keyring::Error::Ambiguous(_) => "the keyring holds several Choumai tokens; remove them in your wallet app".into(),
            keyring::Error::NoEntry => "no token stored".into(),
            _ => "the system keyring reported an error".into(),
        }
    }

    fn on_thread<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
        std::thread::spawn(f).join().map_err(|_| "the keyring call crashed".to_string())?
    }

    fn entry() -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, ACCOUNT).map_err(|e| describe(&e))
    }

    impl Store for Keyring {
        fn get(&self) -> Result<Option<String>, String> {
            on_thread(|| match entry()?.get_password() {
                Ok(v) => Ok(Some(v)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(e) => Err(describe(&e)),
            })
        }
        fn set(&self, value: &str) -> Result<(), String> {
            let v = value.to_owned();
            on_thread(move || entry()?.set_password(&v).map_err(|e| describe(&e)))
        }
        fn delete(&self) -> Result<(), String> {
            on_thread(|| match entry()?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(describe(&e)),
            })
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
impl Store for Keyring {
    fn get(&self) -> Result<Option<String>, String> {
        Err("no system keyring on this platform".into())
    }
    fn set(&self, _: &str) -> Result<(), String> {
        Err("no system keyring on this platform".into())
    }
    fn delete(&self) -> Result<(), String> {
        Ok(())
    }
}

/// In-memory store, for tests.
#[derive(Default)]
pub struct Memory(pub Mutex<Option<String>>);

impl Store for Memory {
    fn get(&self) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn set(&self, value: &str) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(value.to_owned());
        Ok(())
    }
    fn delete(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Storage {
    /// "keyring", "session" (kept in memory: no keyring) or "none".
    pub kind: &'static str,
    /// Why the keyring couldn't be used, when it couldn't.
    pub keyring_error: Option<String>,
}

pub struct Secrets {
    store: Box<dyn Store>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    loaded: bool,
    token: Option<Token>,
    session_only: bool,
    keyring_error: Option<String>,
}

impl Secrets {
    pub fn new(store: Box<dyn Store>) -> Self {
        Self { store, state: Mutex::new(State::default()) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The token, from memory or (first call) the keyring. Blocks: call off the async runtime.
    pub fn token(&self) -> Option<Token> {
        let mut st = self.lock();
        if !st.loaded {
            st.loaded = true;
            match self.store.get() {
                Ok(v) => st.token = v.as_deref().and_then(Token::parse),
                Err(e) => st.keyring_error = Some(e),
            }
        }
        st.token.clone()
    }

    /// Saves the token in the keyring, or for this session only if there's none.
    pub fn save(&self, token: Token) -> Storage {
        let mut st = self.lock();
        st.loaded = true;
        match self.store.set(token.expose()) {
            Ok(()) => {
                st.session_only = false;
                st.keyring_error = None;
            }
            Err(e) => {
                st.session_only = true;
                st.keyring_error = Some(e);
            }
        }
        st.token = Some(token);
        Self::describe(&st)
    }

    /// Forgets the token here and in the keyring.
    pub fn clear(&self) -> Result<(), String> {
        let mut st = self.lock();
        st.loaded = true;
        st.token = None;
        st.session_only = false;
        self.store.delete()
    }

    pub fn storage(&self) -> Storage {
        Self::describe(&self.lock())
    }

    fn describe(st: &State) -> Storage {
        let kind = match (&st.token, st.session_only) {
            (None, _) => "none",
            (Some(_), true) => "session",
            (Some(_), false) => "keyring",
        };
        Storage { kind, keyring_error: st.keyring_error.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &str = "abcd-efghi-jklmn-opqr-stuvw-xyz12-3456";

    struct Broken;
    impl Store for Broken {
        fn get(&self) -> Result<Option<String>, String> {
            Err("the system keyring isn't available (no D-Bus)".into())
        }
        fn set(&self, _: &str) -> Result<(), String> {
            Err("the system keyring isn't available (no D-Bus)".into())
        }
        fn delete(&self) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn token_is_redacted_and_validated() {
        let t = Token::parse(&format!("  {RAW}\n")).unwrap();
        assert_eq!(t.expose(), RAW);
        assert_eq!(format!("{t:?}"), "Token(<redacted>)");
        assert!(!format!("{:?}", Some(&t)).contains("abcd"));
        assert!(Token::parse("short").is_none());
        assert!(Token::parse("has spaces in the middle of it ok").is_none());
    }

    #[test]
    fn keyring_round_trip_and_session_fallback() {
        let s = Secrets::new(Box::new(Memory::default()));
        assert_eq!(s.token(), None);
        assert_eq!(s.save(Token::parse(RAW).unwrap()).kind, "keyring");
        // A fresh Secrets on the same store (= app restart) reads it back.
        let store = Memory(Mutex::new(Some(RAW.into())));
        assert_eq!(Secrets::new(Box::new(store)).token().unwrap().expose(), RAW);
        s.clear().unwrap();
        assert_eq!(s.token(), None);

        let b = Secrets::new(Box::new(Broken));
        assert_eq!(b.token(), None);
        let st = b.save(Token::parse(RAW).unwrap());
        assert_eq!(st.kind, "session", "no keyring: memory only");
        assert!(st.keyring_error.unwrap().contains("isn't available"));
        assert_eq!(b.token().unwrap().expose(), RAW);
    }
}
