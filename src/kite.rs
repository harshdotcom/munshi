//! The only code that runs the official Kite CLI.
//!
//! Callers choose from the fixed read commands in [`Read`]. They cannot pass
//! their own arguments, so Phase 1 has no route to an order.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    collections::HashMap,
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
    Instruments,
    DailyCandles {
        token: u32,
        from: NaiveDate,
        to: NaiveDate,
    },
}

impl Read {
    fn args(self) -> Vec<String> {
        let words: &[&str] = match self {
            Read::Margins => &["user", "margins"],
            Read::PortfolioSummary => &["portfolio", "summary"],
            Read::Gtts => &["gtt", "list"],
            Read::Instruments => &["market", "instruments", "--limit", "0"],
            Read::DailyCandles { .. } => &["historical", "candles"],
        };
        let mut args = vec!["--json".to_owned()];
        args.extend(words.iter().map(|w| (*w).to_owned()));
        if let Read::DailyCandles { token, from, to } = self {
            args.extend([
                "--instrument-token".into(),
                token.to_string(),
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

#[derive(Debug, Deserialize)]
struct Instruments {
    records: Vec<Instrument>,
}

#[derive(Debug, Deserialize)]
struct Instrument {
    exchange: String,
    segment: String,
    tradingsymbol: String,
    instrument_token: u32,
}

/// One day of prices for one instrument.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    pub date: NaiveDate,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
}

/// Kite lists some days before a share was listed with every price at zero.
fn has_no_price(row: &[serde_json::Value]) -> bool {
    row.len() >= 5 && row[1..5].iter().all(|p| p.as_f64() == Some(0.0))
}

/// Reads `[time, open, high, low, close, ...]` and refuses impossible prices.
fn parse_bar(row: &[serde_json::Value]) -> Option<Bar> {
    let price = |i: usize| row.get(i)?.as_f64().filter(|p| *p > 0.0);
    let bar = Bar {
        date: row.first()?.as_str()?.get(..10)?.parse().ok()?,
        open: price(1)?,
        high: price(2)?,
        low: price(3)?,
        close: price(4)?,
    };
    let inside = |p: f64| bar.low <= p && p <= bar.high;
    (inside(bar.open) && inside(bar.close)).then_some(bar)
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
        let bars = self.daily_bars(NIFTY_50, from, to)?;
        Ok(bars.into_iter().map(|b| b.date).collect())
    }

    /// Daily prices for one instrument, oldest first.
    pub fn daily_bars(&self, token: u32, from: NaiveDate, to: NaiveDate) -> Result<Vec<Bar>> {
        let data: Candles = self.run(Read::DailyCandles { token, from, to })?;
        data.candles
            .iter()
            .filter(|row| !has_no_price(row))
            .map(|row| {
                parse_bar(row).ok_or_else(|| KiteError::BadOutput("a candle is not valid".into()))
            })
            .collect()
    }

    /// NSE shares, ETFs and similar, by trading symbol. Needs no login.
    pub fn nse_instruments(&self) -> Result<HashMap<String, u32>> {
        let list: Instruments = self.run(Read::Instruments)?;
        Ok(list
            .records
            .into_iter()
            .filter(|i| i.exchange == "NSE" && i.segment == "NSE")
            .map(|i| (i.tradingsymbol, i.instrument_token))
            .collect())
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
            Read::Instruments,
            Read::DailyCandles {
                token: 1,
                from: day,
                to: day,
            },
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
