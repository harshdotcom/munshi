//! Talks to one linked person on Telegram.

use crate::weekly::{Event, Messenger};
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
    callback_query: Option<Press>,
}

/// A tap on a button.
#[derive(Deserialize)]
struct Press {
    id: String,
    from: User,
    data: Option<String>,
}

#[derive(Deserialize)]
struct User {
    id: i64,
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

/// The linked owner's private chat. In a private chat, the chat and the person
/// have the same number, so taps and messages from anyone else are dropped.
pub struct Owner {
    pub bot: Bot,
    pub id: i64,
}

impl Messenger for Owner {
    fn say(&self, text: &str) -> Result<()> {
        self.bot.send(self.id, text)
    }

    fn ask(&self, text: &str, nonce: &str) -> Result<i64> {
        #[derive(Deserialize)]
        struct Sent {
            message_id: i64,
        }
        let button = |text: &str, action: &str| json!({"text": text, "callback_data": format!("{action}:{nonce}")});
        let sent: Sent = self.bot.call(
            "sendMessage",
            &json!({
                "chat_id": self.id,
                "text": text,
                "reply_markup": {"inline_keyboard": [[
                    button("Approve", "approve"), button("Reject", "reject"),
                ]]},
            }),
        )?;
        Ok(sent.message_id)
    }

    fn finish(&self, message: i64, text: &str) -> Result<()> {
        // Leaving out the keyboard removes the buttons.
        self.bot
            .call::<Value>(
                "editMessageText",
                &json!({"chat_id": self.id, "message_id": message, "text": text}),
            )
            .map(|_| ())
    }

    fn poll(&self, offset: i64, wait_seconds: i64) -> Result<(Vec<Event>, i64)> {
        let updates: Vec<Update> = self.bot.call(
            "getUpdates",
            &json!({
                "offset": offset,
                "timeout": wait_seconds,
                "allowed_updates": ["message", "callback_query"],
            }),
        )?;
        let (mut events, mut next) = (Vec::new(), offset);
        for update in updates {
            next = next.max(update.update_id + 1);
            if let Some(m) = update.message
                && m.chat.id == self.id
                && m.text
                    .is_some_and(|t| t.trim().eq_ignore_ascii_case("/stop"))
            {
                events.push(Event::Stop);
            }
            if let Some(press) = update.callback_query
                && press.from.id == self.id
            {
                // Only stops the button's spinner, so a failure does not matter.
                let _ = self.bot.call::<Value>(
                    "answerCallbackQuery",
                    &json!({"callback_query_id": press.id}),
                );
                match press.data.as_deref().and_then(|d| d.split_once(':')) {
                    Some(("approve", nonce)) => events.push(Event::Approve(nonce.to_owned())),
                    Some(("reject", nonce)) => events.push(Event::Reject(nonce.to_owned())),
                    _ => {}
                }
            }
        }
        Ok((events, next))
    }
}

/// An eight-digit one-time code.
pub fn link_code() -> Result<String> {
    let mut bytes = [0u8; 8];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(format!("{:08}", u64::from_le_bytes(bytes) % 100_000_000))
}
