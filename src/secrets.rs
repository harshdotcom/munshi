//! Passwords and keys in the macOS Keychain. They are never written to disk here.

use anyhow::{Context, Result};
use security_framework::passwords::{get_generic_password, set_generic_password};

const SERVICE: &str = "munshi";
/// `errSecItemNotFound`
const NOT_FOUND: i32 = -25300;

pub const TELEGRAM_TOKEN: &str = "telegram-bot-token";
pub const TELEGRAM_CHAT: &str = "telegram-chat-id";
pub const AI_KEY: &str = "claude-api-key";
pub const EMAIL: &str = "email-account";

pub fn get(name: &str) -> Result<Option<String>> {
    match get_generic_password(SERVICE, name) {
        Ok(bytes) => Ok(Some(
            String::from_utf8(bytes).context("a Keychain value is not text")?,
        )),
        Err(e) if e.code() == NOT_FOUND => Ok(None),
        Err(e) => Err(e).context("cannot read the Keychain"),
    }
}

pub fn set(name: &str, value: &str) -> Result<()> {
    set_generic_password(SERVICE, name, value.as_bytes()).context("cannot write to the Keychain")
}
