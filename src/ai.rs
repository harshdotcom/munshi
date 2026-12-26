//! Asks Claude to explain or choose, through the Claude Code program on this
//! Mac. It can use your subscription sign-in or an API key, in the order you
//! set. Claude gets no tools here, so text it reads cannot make it do anything.

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::HashSet,
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const MODEL: &str = "claude-opus-5-6";
/// The most one request may cost when it uses an API key.
const KEY_LIMIT_USD: &str = "0.25";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    /// The Claude plan you are signed in to in Claude Code.
    Subscription,
    /// The API key saved with `munshi ai key`. Billed separately.
    Key,
}

pub struct Ai {
    pub bin: PathBuf,
    /// Tried from first to last.
    pub order: Vec<Access>,
    pub key: Option<String>,
    pub timeout: Duration,
}

impl Ai {
    /// Sends one request and returns the answer in the shape of `schema`.
    pub fn ask(&self, instructions: &str, input: &str, schema: &Value) -> Result<Value> {
        let mut problems = Vec::new();
        for &access in &self.order {
            match self.ask_with(access, instructions, input, schema) {
                Ok(answer) => return Ok(answer),
                Err(e) => problems.push(format!("{access:?}: {e:#}")),
            }
        }
        ensure!(!problems.is_empty(), "AI is off");
        bail!("{}", problems.join("; "))
    }

    pub fn ask_with(
        &self,
        access: Access,
        instructions: &str,
        input: &str,
        schema: &Value,
    ) -> Result<Value> {
        let mut command = Command::new(&self.bin);
        command
            .args(["-p", "--model", MODEL, "--effort", "medium"])
            .args(["--tools", "", "--safe-mode", "--strict-mcp-config"])
            .args(["--disable-slash-commands", "--no-session-persistence"])
            .args(["--output-format", "json", "--system-prompt", instructions])
            .args(["--json-schema", &schema.to_string()])
            // A clean environment, so a key set elsewhere on this Mac can never
            // be billed by mistake when the subscription was chosen.
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .envs(
                ["HOME", "USER"]
                    .iter()
                    .filter_map(|k| Some((k, std::env::var_os(k)?))),
            )
            .current_dir(std::env::temp_dir())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if access == Access::Key {
            let key = self
                .key
                .as_deref()
                .context("no API key is saved; run `munshi ai key`")?;
            command
                .env("ANTHROPIC_API_KEY", key)
                .args(["--max-budget-usd", KEY_LIMIT_USD]);
        }
        let out = self.run(command, input)?;
        let reply: Value = serde_json::from_slice(&out).context("Claude sent no valid reply")?;
        if reply["is_error"] != Value::Bool(false) {
            let text: String = reply["result"]
                .as_str()
                .unwrap_or("unknown error")
                .chars()
                .take(200)
                .collect();
            bail!("Claude reported: {text}");
        }
        match &reply["structured_output"] {
            Value::Null => bail!("Claude did not give a usable answer"),
            answer => Ok(answer.clone()),
        }
    }

    fn run(&self, mut command: Command, input: &str) -> Result<Vec<u8>> {
        let mut child = command
            .spawn()
            .with_context(|| format!("cannot run Claude Code at {}", self.bin.display()))?;
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let input = input.to_owned();
        // If Claude stops early, the missing reply is the error that matters.
        thread::spawn(move || stdin.write_all(input.as_bytes()));
        let mut stdout = child.stdout.take().expect("stdout is piped");
        let reader = thread::spawn(move || {
            let mut bytes = Vec::new();
            stdout.read_to_end(&mut bytes).map(|_| bytes)
        });
        let started = Instant::now();
        while child.try_wait()?.is_none() {
            if started.elapsed() >= self.timeout {
                child.kill()?;
                child.wait()?;
                bail!("Claude did not answer within {:?}", self.timeout);
            }
            thread::sleep(Duration::from_millis(50));
        }
        reader
            .join()
            .map_err(|_| anyhow::anyhow!("reading Claude's reply failed"))?
            .context("reading Claude's reply failed")
    }
}

/// Every number in `text`, without signs, commas or closing zeros.
fn numbers(text: &str) -> HashSet<String> {
    let plain = text.replace(',', "");
    plain
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .map(|n| n.trim_matches('.'))
        .filter(|n| !n.is_empty())
        .map(|n| match n.split_once('.') {
            Some(_) => n.trim_end_matches('0').trim_end_matches('.').to_owned(),
            None => n.to_owned(),
        })
        .collect()
}

/// True if `text` has no number that is missing from `source`.
pub fn only_known_numbers(text: &str, source: &str) -> bool {
    numbers(text).is_subset(&numbers(source))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invented_numbers_are_noticed() {
        let source = "NIFTY 50: 25,040.10 (-1.20%), 3 trades";
        assert!(only_known_numbers(
            "The Nifty 50 fell 1.2% to 25040.1.",
            source
        ));
        assert!(only_known_numbers("It fell.", source));
        assert!(!only_known_numbers("It fell 1.3%.", source));
        assert!(!only_known_numbers("It fell 12%.", source));
    }
}
