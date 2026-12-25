//! The only code that runs the official Kite CLI.
//!
//! Callers choose from the fixed read commands in [`Read`]. They cannot pass
//! their own arguments, so Phase 1 has no route to an order.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    io::{self, Read as _},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use thiserror::Error;

/// Kite's instrument token for the NIFTY 50 index.
const NIFTY_50: u32 = 256_265;

#[derive(Debug, Error)]
pub enum KiteError {
    #[error("Kite CLI not found at {0}")]
    NotInstalled(PathBuf),
    #[error("not logged in to Kite; run `kite auth login`")]
    NotLoggedIn,
    #[error("Kite CLI did not answer within {0:?}")]
    Timeout(Duration),
    #[error("Kite returned {kind}: {message}")]
    Api { kind: String, message: String },
    #[error("unexpected output from the Kite CLI: {0}")]
    BadOutput(String),
    #[error("could not run the Kite CLI: {0}")]
    Io(#[from] io::Error),
}

type Result<T> = std::result::Result<T, KiteError>;

/// Every command this program can run. All are reads.
#[derive(Debug, Clone, Copy)]
enum Read {
    Margins,
    PortfolioSummary,
    Gtts,
    NiftyDays { from: NaiveDate, to: NaiveDate },
}

impl Read {
    fn args(self) -> Vec<String> {
        let words: &[&str] = match self {
            Read::Margins => &["user", "margins"],
            Read::PortfolioSummary => &["portfolio", "summary"],
            Read::Gtts => &["gtt", "list"],
            Read::NiftyDays { .. } => &["historical", "candles"],
        };
        let mut args = vec!["--json".to_owned()];
        args.extend(words.iter().map(|w| (*w).to_owned()));
        if let Read::NiftyDays { from, to } = self {
            args.extend([
                "--instrument-token".into(),
                NIFTY_50.to_string(),
                "--interval".into(),
                "day".into(),
                "--from".into(),
                format!("{from} 00:00:00"),
                "--to".into(),
                format!("{to} 23:59:59"),
            ]);
        }
        args
    }
}

#[derive(Debug, Deserialize)]
pub struct PortfolioSummary {
    pub holdings: Holdings,
    #[serde(with = "rust_decimal::serde::float")]
    pub available_equity_margin: Decimal,
    pub open_positions: u32,
    pub pending_orders: u32,
}

#[derive(Debug, Deserialize)]
pub struct Holdings {
    #[serde(with = "rust_decimal::serde::float")]
    pub invested: Decimal,
    #[serde(with = "rust_decimal::serde::float")]
    pub current: Decimal,
    #[serde(with = "rust_decimal::serde::float")]
    pub unrealised_pnl: Decimal,
    #[serde(with = "rust_decimal::serde::float")]
    pub day_pnl: Decimal,
    /// Holdings Kite could not value, which are missing from the totals.
    pub excluded: u32,
    pub gainers: Vec<Mover>,
    pub losers: Vec<Mover>,
}

#[derive(Debug, Deserialize)]
pub struct Mover {
    pub instrument: String,
    #[serde(with = "rust_decimal::serde::float")]
    pub day_pnl: Decimal,
}

#[derive(Debug, Deserialize)]
struct Gtt {
    status: String,
}

#[derive(Debug, Deserialize)]
struct Candles {
    candles: Vec<Vec<serde_json::Value>>,
}

#[derive(Debug, Deserialize)]
struct Failure {
    error: FailureDetail,
}

#[derive(Debug, Deserialize)]
struct FailureDetail {
    #[serde(rename = "type")]
    kind: String,
    message: String,
}

pub struct Kite {
    bin: PathBuf,
    timeout: Duration,
}

impl Kite {
    pub fn new(bin: PathBuf, timeout: Duration) -> Self {
        Self { bin, timeout }
    }

    /// Succeeds only when today's login works.
    pub fn check_session(&self) -> Result<()> {
        self.run::<serde_json::Value>(Read::Margins).map(|_| ())
    }

    pub fn portfolio_summary(&self) -> Result<PortfolioSummary> {
        self.run(Read::PortfolioSummary)
    }

    pub fn active_gtts(&self) -> Result<usize> {
        let gtts: Vec<Gtt> = self.run(Read::Gtts)?;
        Ok(gtts.iter().filter(|g| g.status == "active").count())
    }

    /// Days on which the NIFTY 50 traded. This accounts for holidays and
    /// special sessions without keeping a calendar.
    pub fn trading_days(&self, from: NaiveDate, to: NaiveDate) -> Result<Vec<NaiveDate>> {
        let data: Candles = self.run(Read::NiftyDays { from, to })?;
        data.candles
            .iter()
            .map(|row| {
                row.first()
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.get(..10))
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| KiteError::BadOutput("a candle has no valid date".into()))
            })
            .collect()
    }

    fn run<T: DeserializeOwned>(&self, read: Read) -> Result<T> {
        let mut child = Command::new(&self.bin)
            .args(read.args())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| match e.kind() {
                io::ErrorKind::NotFound => KiteError::NotInstalled(self.bin.clone()),
                _ => KiteError::Io(e),
            })?;

        // Read on another thread so large output cannot fill the pipe and hang.
        let mut stdout = child.stdout.take().expect("stdout is piped");
        let reader = thread::spawn(move || {
            let mut bytes = Vec::new();
            stdout.read_to_end(&mut bytes).map(|_| bytes)
        });

        let started = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if started.elapsed() >= self.timeout {
                child.kill()?;
                child.wait()?;
                return Err(KiteError::Timeout(self.timeout));
            }
            thread::sleep(Duration::from_millis(20));
        };
        let bytes = reader
            .join()
            .map_err(|_| KiteError::BadOutput("reading it failed".into()))??;

        if status.success() {
            return serde_json::from_slice(&bytes)
                .map_err(|e| KiteError::BadOutput(format!("{read:?}: {e}")));
        }
        let Ok(Failure { error }) = serde_json::from_slice::<Failure>(&bytes) else {
            return Err(KiteError::BadOutput(format!(
                "{read:?} failed with {status}"
            )));
        };
        if matches!(error.kind.as_str(), "MissingSession" | "TokenException")
            || error.message.starts_with("session expired")
        {
            return Err(KiteError::NotLoggedIn);
        }
        Err(KiteError::Api {
            kind: error.kind,
            message: error.message,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_command_can_write() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        for read in [
            Read::Margins,
            Read::PortfolioSummary,
            Read::Gtts,
            Read::NiftyDays { from: day, to: day },
        ] {
            let args = read.args();
            for word in [
                "--confirm",
                "place",
                "modify",
                "cancel",
                "delete",
                "convert",
                "request",
            ] {
                assert!(!args.iter().any(|a| a == word), "{read:?} contains {word}");
            }
        }
    }
}
