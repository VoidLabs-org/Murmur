use std::{sync::Arc, thread::available_parallelism};

use argon2::{
    Algorithm, Argon2, Params, Version,
    password_hash::{Error, PasswordHasher as _, PasswordVerifier},
};
use murmur_protocol::Secret;
use tokio::{sync::Semaphore, task::spawn_blocking};

/// Hashes passwords off the async threads, at most one per CPU core at a time.
pub struct PasswordHasher {
    argon2: Argon2<'static>,
    slots: Arc<Semaphore>,
}

impl PasswordHasher {
    pub fn new() -> anyhow::Result<Self> {
        // The OWASP minimum for Argon2id: 19 MiB of memory, 2 passes, 1 thread.
        let params = Params::new(19 * 1024, 2, 1, None)?;
        Ok(Self {
            argon2: Argon2::new(Algorithm::Argon2id, Version::V0x13, params),
            slots: Arc::new(Semaphore::new(available_parallelism()?.get())),
        })
    }

    /// Returns the hash as a string that also holds its salt and parameters.
    pub async fn hash(&self, password: Secret) -> anyhow::Result<String> {
        self.run(move |argon2| {
            let hash = argon2.hash_password(password.expose().as_bytes())?;
            Ok(hash.to_string())
        })
        .await
    }

    /// Checks a password against a hash from [`Self::hash`], in constant time.
    pub async fn verify(&self, password: Secret, hash: String) -> anyhow::Result<bool> {
        self.run(move |argon2| {
            match argon2.verify_password(password.expose().as_bytes(), hash.as_str()) {
                Ok(()) => Ok(true),
                Err(Error::PasswordInvalid) => Ok(false),
                Err(error) => Err(error.into()),
            }
        })
        .await
    }

    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(Argon2<'static>) -> anyhow::Result<T> + Send + 'static,
    ) -> anyhow::Result<T> {
        let slot = self.slots.clone().acquire_owned().await?;
        let argon2 = self.argon2.clone();
        spawn_blocking(move || {
            // Held here because hashing goes on even if the request is dropped.
            let _slot = slot;
            work(argon2)
        })
        .await?
    }
}
