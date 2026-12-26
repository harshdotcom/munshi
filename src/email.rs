//! Sends email from the owner's own account, with an app password.

use anyhow::{Context, Result, ensure};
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
