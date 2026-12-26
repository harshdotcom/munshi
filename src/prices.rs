//! Past daily prices, saved on this Mac for the backtest.
//!
//! Kite adjusts old prices after splits and bonuses, so a share is always
//! replaced in full. Adding only new days could mix two price scales.

use crate::{
    kite::{Bar, Kite, KiteError},
    universe::Universe,
};
use anyhow::{Context, Result, bail};
use chrono::{Days, NaiveDate};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::HashMap,
    path::Path,
    thread,
    time::{Duration, Instant},
};

/// The index ETF that swing trading has to beat.
pub const BENCHMARK: &str = "NIFTYBEES";
/// Gives the 200-day average a year of history before 2015.
const FIRST_DAY: &str = "2014-01-01";
/// Kite limits the date range of one request.
const CHUNK_DAYS: u64 = 1_900;
/// Kite allows three price requests a second.
const PAUSE: Duration = Duration::from_millis(400);
const ATTEMPTS: u32 = 3;

pub struct Prices {
    db: Connection,
}

impl Prices {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)
            .with_context(|| format!("cannot open prices at {}", path.display()))?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS bars (
                 symbol TEXT NOT NULL, day TEXT NOT NULL,
                 open REAL NOT NULL, high REAL NOT NULL, low REAL NOT NULL, close REAL NOT NULL,
                 PRIMARY KEY (symbol, day)) STRICT, WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS downloads (
                 symbol TEXT PRIMARY KEY, up_to TEXT NOT NULL) STRICT;
             CREATE TABLE IF NOT EXISTS final_runs (
                 id INTEGER PRIMARY KEY, rule TEXT NOT NULL, result TEXT NOT NULL,
                 run_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP) STRICT;",
        )?;
        Ok(Self { db })
    }

    pub fn save(&mut self, symbol: &str, bars: &[Bar], up_to: NaiveDate) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM bars WHERE symbol = ?1", [symbol])?;
        for b in bars {
            tx.execute(
                "INSERT INTO bars VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![symbol, b.date.to_string(), b.open, b.high, b.low, b.close],
            )?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO downloads VALUES (?1, ?2)",
            [symbol, &up_to.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }

    fn is_saved(&self, symbol: &str, up_to: NaiveDate) -> Result<bool> {
        let saved: Option<String> = self
            .db
            .query_row(
                "SELECT up_to FROM downloads WHERE symbol = ?1",
                [symbol],
                |r| r.get(0),
            )
            .optional()?;
        Ok(saved == Some(up_to.to_string()))
    }

    /// Every saved share, oldest price first.
    pub fn load(&self) -> Result<HashMap<String, Vec<Bar>>> {
        let mut all: HashMap<String, Vec<Bar>> = HashMap::new();
        let mut query = self
            .db
            .prepare("SELECT symbol, day, open, high, low, close FROM bars ORDER BY symbol, day")?;
        let mut rows = query.query([])?;
        while let Some(r) = rows.next()? {
            let day: String = r.get(1)?;
            all.entry(r.get(0)?).or_default().push(Bar {
                date: day.parse().context("a saved price has an invalid date")?,
                open: r.get(2)?,
                high: r.get(3)?,
                low: r.get(4)?,
                close: r.get(5)?,
            });
        }
        Ok(all)
    }

    /// Records a final test and returns how many this rule has had.
    pub fn record_final_test(&self, rule: &str, result: &str) -> Result<u32> {
        self.db.execute(
            "INSERT INTO final_runs (rule, result) VALUES (?1, ?2)",
            [rule, result],
        )?;
        Ok(self.db.query_row(
            "SELECT COUNT(*) FROM final_runs WHERE rule = ?1",
            [rule],
            |r| r.get(0),
        )?)
    }
}

/// Downloads every past Nifty 100 member. Run it again to continue after an
/// interruption. `up_to` should be a finished trading day.
pub fn download(kite: &Kite, prices: &mut Prices, up_to: NaiveDate) -> Result<()> {
    kite.check_session()?;
    let tokens = kite.nse_instruments()?;
    let universe = Universe::nifty_100()?;
    let mut symbols = vec![BENCHMARK];
    symbols.extend(universe.symbols());
    let first = FIRST_DAY.parse().expect("valid date");
    let (total, mut missing) = (symbols.len(), Vec::new());
    for (i, symbol) in symbols.into_iter().enumerate() {
        let Some(token) = token(&tokens, symbol) else {
            missing.push(symbol);
            continue;
        };
        if prices.is_saved(symbol, up_to)? {
            continue;
        }
        let bars =
            fetch(kite, token, first, up_to).with_context(|| format!("downloading {symbol}"))?;
        prices.save(symbol, &bars, up_to)?;
        println!("{}/{total} {symbol}: {} days", i + 1, bars.len());
    }
    if missing.contains(&BENCHMARK) {
        bail!("Kite does not list {BENCHMARK}");
    }
    println!("Done. Not on Kite any more: {}", missing.join(", "));
    Ok(())
}

/// Shares under surveillance trade in the BE series.
pub(crate) fn token(tokens: &HashMap<String, u32>, symbol: &str) -> Option<u32> {
    tokens
        .get(symbol)
        .or_else(|| tokens.get(&format!("{symbol}-BE")))
        .copied()
}

/// Daily prices of one share, keeping to Kite's request limits.
pub(crate) fn fetch(
    kite: &Kite,
    token: u32,
    mut from: NaiveDate,
    up_to: NaiveDate,
) -> Result<Vec<Bar>> {
    let mut bars: Vec<Bar> = Vec::new();
    while from <= up_to {
        let to = (from + Days::new(CHUNK_DAYS)).min(up_to);
        let mut attempt = 1;
        let chunk = loop {
            let started = Instant::now();
            let answer = kite.daily_bars(token, from, to);
            thread::sleep((PAUSE * attempt).saturating_sub(started.elapsed()));
            match answer {
                Ok(chunk) => break chunk,
                Err(e @ (KiteError::NotLoggedIn | KiteError::NotInstalled(_))) => {
                    return Err(e.into());
                }
                Err(e) if attempt == ATTEMPTS => return Err(e.into()),
                Err(_) => attempt += 1,
            }
        };
        bars.extend(chunk);
        from = to + Days::new(1);
    }
    tidy(bars)
}

/// Kite sometimes repeats a day. Drops exact copies, and refuses days that
/// disagree or are out of order.
pub(crate) fn tidy(mut bars: Vec<Bar>) -> Result<Vec<Bar>> {
    bars.dedup();
    if let Some(w) = bars.windows(2).find(|w| w[0].date >= w[1].date) {
        bail!(
            "Kite returned conflicting or unordered prices near {}",
            w[1].date
        );
    }
    Ok(bars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_exact_copies_but_refuses_conflicts() {
        let bar = |day: u32, close| Bar {
            date: NaiveDate::from_ymd_opt(2015, 12, day).unwrap(),
            open: 10.0,
            high: 12.0,
            low: 9.0,
            close,
        };
        let copies = vec![bar(30, 10.0), bar(31, 11.0), bar(31, 11.0)];
        assert_eq!(tidy(copies).unwrap(), [bar(30, 10.0), bar(31, 11.0)]);
        assert!(tidy(vec![bar(31, 11.0), bar(31, 11.5)]).is_err());
        assert!(tidy(vec![bar(31, 11.0), bar(30, 11.0)]).is_err());
    }
}
