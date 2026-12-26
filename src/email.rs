//! Sends email from the owner's own account, with an app password.

use anyhow::{Context, Result, bail, ensure};
use lettre::{
    Message, SmtpTransport, Transport,
    message::{Mailbox, MultiPart},
    transport::smtp::authentication::Credentials,
};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Saved in Keychain as one item, with the password inside it.
#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    pub from: String,
    pub to: String,
    pub server: String,
    /// 465 is encrypted from the start. 587 switches to encryption first.
    pub port: u16,
    pub password: String,
}

impl Account {
    /// Reads the account from the text of a `.env` file. Errors name the setting
    /// and never show its value.
    pub fn from_env(text: &str) -> Result<Self> {
        let get = |name: &str| {
            env_value(text, name).with_context(|| format!("{name} is missing or empty"))
        };
        ensure!(
            env_switch(text, "SMTP_USE_TLS")?,
            "SMTP_USE_TLS must be true: Munshi only sends over an encrypted connection"
        );
        let port = get("SMTP_PORT")?;
        ensure!(
            ["465", "587"].contains(&port),
            "SMTP_PORT must be 465 or 587"
        );
        let account = Self {
            from: get("SMTP_USER")?.to_owned(),
            to: get("DIGEST_TO_EMAIL")?.to_owned(),
            server: get("SMTP_HOST")?.to_owned(),
            port: port.parse()?,
            password: clean_password(get("SMTP_PASSWORD")?),
        };
        address(&account.from).context("check SMTP_USER")?;
        address(&account.to).context("check DIGEST_TO_EMAIL")?;
        Ok(account)
    }

    fn connect(&self) -> Result<SmtpTransport> {
        let builder = match self.port {
            587 => SmtpTransport::starttls_relay(&self.server)?,
            // Only this Mac itself, for tests. Nothing leaves it.
            _ if self.server == "127.0.0.1" => SmtpTransport::builder_dangerous(&self.server),
            _ => SmtpTransport::relay(&self.server)?,
        };
        Ok(builder
            .port(self.port)
            .credentials(Credentials::new(self.from.clone(), self.password.clone()))
            .timeout(Some(Duration::from_secs(30)))
            .build())
    }

    pub fn send(&self, subject: &str, text: &str, html: &str) -> Result<()> {
        let message = Message::builder()
            .from(Mailbox::new(Some("Munshi".into()), address(&self.from)?))
            .to(Mailbox::new(None, address(&self.to)?))
            .subject(subject)
            .multipart(MultiPart::alternative_plain_html(
                text.to_owned(),
                html.to_owned(),
            ))?;
        let answer = self
            .connect()?
            .send(&message)
            .context("the email could not be sent")?;
        ensure!(answer.is_positive(), "the mail server refused the email");
        Ok(())
    }
}

/// One value from `.env` text, without surrounding quotes. Empty counts as missing.
fn env_value<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let value = text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == name).then(|| value.trim())
    })?;
    let value = ['"', '\'']
        .iter()
        .find_map(|q| value.strip_prefix(*q)?.strip_suffix(*q))
        .unwrap_or(value);
    (!value.is_empty()).then_some(value)
}

/// A true or false setting. It is on when it is left out.
pub fn env_switch(text: &str, name: &str) -> Result<bool> {
    match env_value(text, name) {
        None => Ok(true),
        Some(v) if v.eq_ignore_ascii_case("true") => Ok(true),
        Some(v) if v.eq_ignore_ascii_case("false") => Ok(false),
        Some(_) => bail!("{name} must be true or false"),
    }
}

pub fn address(text: &str) -> Result<lettre::Address> {
    text.trim()
        .parse()
        .context("that does not look like an email address")
}

/// Google shows app passwords in groups of four with spaces.
pub fn clean_password(typed: &str) -> String {
    typed.split_whitespace().collect()
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
