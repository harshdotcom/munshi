//! Tracks how much budget Munshi has been given. All amounts are whole
//! rupees until real purchases are recorded in a later phase.

use crate::limits::{DAILY_LONG_TERM, DAILY_SWING, TOTAL_BUDGET};
use anyhow::{Context, Result, bail, ensure};
use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, params};
use std::{path::Path, time::Duration};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Budget {
    pub start: NaiveDate,
    pub days: i64,
    pub long_term: i64,
    pub swing: i64,
}

impl Budget {
    pub fn total(&self) -> i64 {
        self.long_term + self.swing
    }
}

pub struct Ledger {
    db: Connection,
}

impl Ledger {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)
            .with_context(|| format!("cannot open the ledger at {}", path.display()))?;
        db.busy_timeout(Duration::from_secs(5))?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        match version {
            0 => db.execute_batch(
                "BEGIN IMMEDIATE;
                 CREATE TABLE IF NOT EXISTS settings (
                     key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
                 CREATE TABLE IF NOT EXISTS budget_entries (
                     day TEXT PRIMARY KEY,
                     long_term INTEGER NOT NULL CHECK (long_term >= 0),
                     swing INTEGER NOT NULL CHECK (swing >= 0),
                     created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP) STRICT;
                 PRAGMA user_version = 1;
                 COMMIT;",
            )?,
            1 => {}
            v => bail!("the ledger is version {v}, which is newer than this program"),
        }
        Ok(Self { db })
    }

    pub fn start(&self, day: NaiveDate) -> Result<()> {
        if let Some(existing) = self.start_day()? {
            bail!("the budget already started on {existing}");
        }
        self.db.execute(
            "INSERT INTO settings (key, value) VALUES ('budget_start', ?1)",
            [day.to_string()],
        )?;
        Ok(())
    }

    pub fn start_day(&self) -> Result<Option<NaiveDate>> {
        let value: Option<String> = self
            .db
            .query_row(
                "SELECT value FROM settings WHERE key = 'budget_start'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        value
            .map(|v| v.parse().context("the ledger has an invalid start date"))
            .transpose()
    }

    /// Adds one day's budget for each trading day not yet counted. Running it
    /// again for the same days changes nothing, and it never passes the cap.
    pub fn accrue(&mut self, trading_days: &[NaiveDate]) -> Result<()> {
        let start = self.start_day()?.context("the budget has not started")?;
        let mut days: Vec<_> = trading_days.iter().filter(|d| **d >= start).collect();
        days.sort();
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for day in days {
            tx.execute(
                "INSERT INTO budget_entries (day, long_term, swing)
                 SELECT ?1, ?2, ?3
                 WHERE (SELECT COALESCE(SUM(long_term + swing), 0) FROM budget_entries)
                       + ?2 + ?3 <= ?4
                 ON CONFLICT (day) DO NOTHING",
                params![day.to_string(), DAILY_LONG_TERM, DAILY_SWING, TOTAL_BUDGET],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn budget(&self) -> Result<Option<Budget>> {
        let Some(start) = self.start_day()? else {
            return Ok(None);
        };
        let budget = self.db.query_row(
            "SELECT COUNT(*), COALESCE(SUM(long_term), 0), COALESCE(SUM(swing), 0)
             FROM budget_entries",
            [],
            |r| {
                Ok(Budget {
                    start,
                    days: r.get(0)?,
                    long_term: r.get(1)?,
                    swing: r.get(2)?,
                })
            },
        )?;
        ensure!(
            budget.total() <= TOTAL_BUDGET,
            "the ledger exceeds the budget cap"
        );
        Ok(Some(budget))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(n: u64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 1).unwrap() + chrono::Days::new(n)
    }

    fn ledger() -> Ledger {
        Ledger::open(Path::new(":memory:")).unwrap()
    }

    #[test]
    fn counts_each_trading_day_once() {
        let mut l = ledger();
        l.start(day(1)).unwrap();
        l.accrue(&[day(0), day(1), day(2)]).unwrap();
        l.accrue(&[day(2), day(1), day(4)]).unwrap();
        let b = l.budget().unwrap().unwrap();
        assert_eq!((b.days, b.long_term, b.swing), (3, 2_100, 900));
    }

    #[test]
    fn stops_exactly_at_the_cap() {
        let mut l = ledger();
        l.start(day(0)).unwrap();
        for count in [49, 50, 51, 80] {
            l.accrue(&(0..count).map(day).collect::<Vec<_>>()).unwrap();
            let total = l.budget().unwrap().unwrap().total();
            assert_eq!(total, (count as i64 * 1_000).min(50_000));
        }
    }

    #[test]
    fn start_date_cannot_be_reset() {
        let mut l = ledger();
        assert!(l.budget().unwrap().is_none());
        assert!(l.accrue(&[day(0)]).is_err());
        l.start(day(0)).unwrap();
        assert!(l.start(day(5)).is_err());
    }

    #[test]
    fn survives_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let mut l = Ledger::open(&path).unwrap();
        l.start(day(0)).unwrap();
        l.accrue(&[day(0)]).unwrap();
        drop(l);
        assert_eq!(
            Ledger::open(&path).unwrap().budget().unwrap().unwrap().days,
            1
        );
    }
}
