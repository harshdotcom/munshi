//! Sends messages to one Telegram chat. Approval buttons come in Phase 3.

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::Read,
    time::{Duration, Instant},
};

pub const API: &str = "https://api.telegram.org";

pub struct Bot {
    base: String,
    token: String,
    agent: ureq::Agent,
}

#[derive(Deserialize)]
struct Reply<T> {
    ok: bool,
    result: Option<T>,
    description: Option<String>,
}

#[derive(Deserialize)]
pub struct Me {
    pub username: String,
}

#[derive(Deserialize)]
struct Update {
    update_id: i64,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    text: Option<String>,
    chat: Chat,
}

#[derive(Deserialize)]
struct Chat {
    id: i64,
    #[serde(rename = "type")]
    kind: String,
}

impl Bot {
    pub fn new(base: &str, token: &str) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(40)))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            base: base.to_owned(),
            token: token.to_owned(),
            agent,
        }
    }

    pub fn me(&self) -> Result<Me> {
        self.call("getMe", &json!({}))
    }

    pub fn send(&self, chat: i64, text: &str) -> Result<()> {
        self.call::<Value>("sendMessage", &json!({"chat_id": chat, "text": text}))
            .map(|_| ())
    }

    /// Waits for `code` in a private chat, so only the person who can see the
    /// Mac's screen can link their Telegram account.
    pub fn wait_for_code(&self, code: &str, limit: Duration) -> Result<i64> {
        let started = Instant::now();
        let mut offset = 0;
        while started.elapsed() < limit {
            let updates: Vec<Update> = self.call(
                "getUpdates",
                &json!({"offset": offset, "timeout": 10, "allowed_updates": ["message"]}),
            )?;
            for update in updates {
                offset = update.update_id + 1;
                if let Some(m) = update.message
                    && m.chat.kind == "private"
                    && m.text.as_deref().map(str::trim) == Some(code)
                {
                    return Ok(m.chat.id);
                }
            }
        }
        bail!("the code did not arrive in time")
    }

    fn call<T: DeserializeOwned>(&self, method: &str, body: &Value) -> Result<T> {
        let url = format!("{}/bot{}/{method}", self.base, self.token);
        // The token is part of the URL, so remove it from any error text.
        let hide = |e: ureq::Error| {
            anyhow!(
                "Telegram {method} failed: {}",
                e.to_string().replace(&self.token, "<token>")
            )
        };
        let mut response = self.agent.post(&url).send_json(body).map_err(hide)?;
        let reply: Reply<T> = response.body_mut().read_json().map_err(hide)?;
        if !reply.ok {
            bail!(
                "Telegram {method} was refused: {}",
                reply.description.unwrap_or_default()
            );
        }
        reply.result.context("Telegram sent an empty reply")
    }
}

/// An eight-digit one-time code.
pub fn link_code() -> Result<String> {
    let mut bytes = [0u8; 8];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(format!("{:08}", u64::from_le_bytes(bytes) % 100_000_000))
}
