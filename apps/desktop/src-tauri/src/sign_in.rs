//! The saved sign-in: the refresh token in the OS keychain, for "Keep me signed in on this
//! computer". The access token is never saved.

use serde::{Deserialize, Serialize};

/// The keychain's name for the app. The entry name holds the development profile, if any.
const SERVICE: &str = "org.voidlabs.murmur";

#[derive(Serialize, Deserialize)]
pub struct SavedSignIn {
    pub refresh_token: String,
    /// Shown on the restore screen before the server answers.
    pub display_name: String,
}

/// Where one copy of the app keeps its sign-in.
#[derive(Clone)]
pub struct Keychain {
    entry_name: String,
}

impl Keychain {
    pub fn new(profile: Option<&str>) -> Self {
        // A development build has its own entry, so it never sends the release app's token to a
        // development server, nor forgets it when that server rejects it.
        let base = if cfg!(debug_assertions) {
            "sign-in-dev"
        } else {
            "sign-in"
        };
        let entry_name = match profile {
            Some(profile) => format!("{base}:{profile}"),
            None => base.to_owned(),
        };
        Self { entry_name }
    }

    fn entry(&self) -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, &self.entry_name).map_err(describe)
    }

    pub fn load(&self) -> Result<Option<SavedSignIn>, String> {
        match self.entry()?.get_password() {
            // An entry that is not ours is treated as no sign-in, and is replaced at the next save.
            Ok(text) => Ok(serde_json::from_str(&text).ok()),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(describe(error)),
        }
    }

    pub fn save(&self, sign_in: &SavedSignIn) -> Result<(), String> {
        let text = serde_json::to_string(sign_in).map_err(|error| error.to_string())?;
        self.entry()?.set_password(&text).map_err(describe)
    }

    pub fn forget(&self) -> Result<(), String> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(describe(error)),
        }
    }
}

// The keychain's errors never contain the secret, so they can go to the web view.
fn describe(error: keyring::Error) -> String {
    format!("The keychain failed: {error}")
}

#[cfg(test)]
mod tests {
    use super::{Keychain, SavedSignIn};

    /// Uses the real OS keychain, so it runs only by hand: `cargo test -p murmur-desktop -- --ignored`.
    #[test]
    #[ignore = "needs the OS keychain"]
    fn saves_loads_and_forgets_in_the_os_keychain() {
        let keychain = Keychain::new(Some("keychain-test"));
        let sign_in = SavedSignIn {
            refresh_token: "not-a-real-token".to_owned(),
            display_name: "Test".to_owned(),
        };
        keychain.save(&sign_in).expect("save");
        let loaded = keychain.load().expect("load").expect("a saved sign-in");
        assert_eq!(loaded.refresh_token, "not-a-real-token");
        keychain.forget().expect("forget");
        assert!(keychain.load().expect("load").is_none());
        keychain.forget().expect("forgetting twice is fine");
    }
}
