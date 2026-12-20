use std::collections::BTreeMap;

use murmur_protocol::{RegisterRequest, Secret};

/// The longest password an account can have, in characters.
pub(crate) const MAX_PASSWORD_LENGTH: usize = 128;

/// The details of a new user, already checked against every input rule.
pub struct NewAccount {
    pub(crate) username: String,
    pub(crate) display_name: String,
    pub(crate) email: String,
    pub(crate) password: Secret,
}

impl NewAccount {
    /// Trims the display name and email, then checks every field.
    ///
    /// The error maps each invalid field to its message.
    pub fn parse(request: RegisterRequest) -> Result<Self, BTreeMap<String, String>> {
        let account = Self {
            username: request.username,
            display_name: request.display_name.trim().to_owned(),
            email: request.email.trim().to_owned(),
            password: request.password,
        };
        let errors: BTreeMap<_, _> = [
            (
                "username",
                is_username(&account.username),
                "Use 3 to 32 letters, digits, underscores or full stops.",
            ),
            (
                "display_name",
                is_display_name(&account.display_name),
                "Use 1 to 32 characters.",
            ),
            (
                "email",
                is_email(&account.email),
                "Enter a valid email address.",
            ),
            (
                "password",
                (10..=MAX_PASSWORD_LENGTH).contains(&account.password.expose().chars().count()),
                "Use 10 to 128 characters.",
            ),
        ]
        .into_iter()
        .filter(|(_, valid, _)| !valid)
        .map(|(field, _, message)| (field.to_owned(), message.to_owned()))
        .collect();

        if errors.is_empty() {
            Ok(account)
        } else {
            Err(errors)
        }
    }
}

/// Plain ASCII only, so that nobody can pose as someone else with lookalike letters.
fn is_username(value: &str) -> bool {
    (3..=32).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.'))
}

fn is_display_name(value: &str) -> bool {
    (1..=32).contains(&value.chars().count()) && !value.chars().any(char::is_control)
}

/// Catches typing slips. Only sending an email can show that an address exists.
pub(crate) fn is_email(value: &str) -> bool {
    // The longest address that SMTP can deliver to.
    value.len() <= 254
        && !value.chars().any(|c| c.is_whitespace() || c.is_control())
        && value.split_once('@').is_some_and(|(name, domain)| {
            !name.is_empty() && !domain.is_empty() && !domain.contains('@')
        })
}
