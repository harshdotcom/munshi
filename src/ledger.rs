//! Tracks how much budget Munshi has been given. All amounts are whole
//! rupees until real purchases are recorded in a later phase.

use crate::config::BudgetRules;
use anyhow::{Context, Result, bail};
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
    pub(crate) db: Connection,
}

impl Ledger {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)
            .with_context(|| format!("cannot open the ledger at {}", path.display()))?;
        db.busy_timeout(Duration::from_secs(5))?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > 4 {
            bail!("the ledger is version {version}, which is newer than this program");
        }
        if version < 1 {
            db.execute_batch(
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
            )?;
        }
        if version < 2 {
            db.execute_batch(
                "BEGIN IMMEDIATE;
                 CREATE TABLE IF NOT EXISTS proposals (
                     id INTEGER PRIMARY KEY,
                     week TEXT NOT NULL, symbol TEXT NOT NULL,
                     units INTEGER NOT NULL CHECK (units > 0),
                     price INTEGER NOT NULL CHECK (price > 0),
                     limit_price INTEGER NOT NULL CHECK (limit_price >= price),
                     nonce TEXT NOT NULL UNIQUE,
                     expires_at INTEGER NOT NULL,
                     message_id INTEGER,
                     state TEXT NOT NULL DEFAULT 'proposed' CHECK (state IN
                         ('proposed', 'approved', 'filled', 'rejected', 'expired', 'blocked')),
                     note TEXT,
                     created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP) STRICT;
                 CREATE UNIQUE INDEX IF NOT EXISTS one_live_proposal_a_week ON proposals (week)
                     WHERE state IN ('proposed', 'approved', 'filled', 'rejected');
                 CREATE TABLE IF NOT EXISTS practice_orders (
                     proposal_id INTEGER PRIMARY KEY REFERENCES proposals (id),
                     price INTEGER NOT NULL CHECK (price > 0),
                     charges INTEGER NOT NULL CHECK (charges >= 0),
                     created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP) STRICT;
                 PRAGMA user_version = 2;
                 COMMIT;",
            )?;
        }
        if version < 3 {
            db.execute_batch(
                "BEGIN IMMEDIATE;
                 CREATE TABLE IF NOT EXISTS snapshots (
                     day TEXT PRIMARY KEY,
                     index_price REAL NOT NULL CHECK (index_price > 0)) STRICT;
                 CREATE TABLE IF NOT EXISTS snapshot_shares (
                     day TEXT NOT NULL REFERENCES snapshots (day),
                     symbol TEXT NOT NULL,
                     quantity INTEGER NOT NULL CHECK (quantity > 0),
                     price REAL NOT NULL CHECK (price > 0),
                     cost REAL NOT NULL,
                     PRIMARY KEY (day, symbol)) STRICT;
                 PRAGMA user_version = 3;
                 COMMIT;",
            )?;
        }
        if version < 4 {
            db.execute_batch(crate::swing_book::TABLES)?;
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

    pub(crate) fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub(crate) fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            [key, value],
        )?;
        Ok(())
    }

    /// A small saved value, such as the day an email was last sent.
    pub fn note(&self, key: &str) -> Result<Option<String>> {
        self.setting(key)
    }

    pub fn set_note(&self, key: &str, value: &str) -> Result<()> {
        self.set_setting(key, value)
    }

    pub fn start_day(&self) -> Result<Option<NaiveDate>> {
        self.setting("budget_start")?
            .map(|v| v.parse().context("the ledger has an invalid start date"))
            .transpose()
    }

    /// Adds one day's budget for each trading day not yet counted. Running it
    /// again for the same days changes nothing, and it never passes the total.
    ///
    /// Days after the total is reached are saved as zero. Raising the total
    /// later then adds budget from that day on, not for every day missed.
    pub fn accrue(&mut self, trading_days: &[NaiveDate], rules: &BudgetRules) -> Result<()> {
        let start = self.start_day()?.context("the budget has not started")?;
        let mut days: Vec<_> = trading_days.iter().filter(|d| **d >= start).collect();
        days.sort();
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for day in days {
            let given: i64 = tx.query_row(
                "SELECT COALESCE(SUM(long_term + swing), 0) FROM budget_entries",
                [],
                |r| r.get(0),
            )?;
            let (long_term, swing) = rules.split((rules.total - given).clamp(0, rules.daily));
            tx.execute(
                "INSERT INTO budget_entries (day, long_term, swing) VALUES (?1, ?2, ?3)
                 ON CONFLICT (day) DO NOTHING",
                params![day.to_string(), long_term, swing],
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
             FROM budget_entries WHERE long_term + swing > 0",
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
        Ok(Some(budget))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: BudgetRules = BudgetRules {
        daily: 200,
        total: 1_000,
        long_term_percent: 60,
    };

    fn day(n: u64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 1).unwrap() + chrono::Days::new(n)
    }

    fn days(count: u64) -> Vec<NaiveDate> {
        (0..count).map(day).collect()
    }

    fn started() -> Ledger {
        let ledger = Ledger::open(Path::new(":memory:")).unwrap();
        ledger.start(day(0)).unwrap();
        ledger
    }

    fn total(ledger: &Ledger) -> i64 {
        ledger.budget().unwrap().unwrap().total()
    }

    #[test]
    fn counts_each_trading_day_once() {
        let mut l = Ledger::open(Path::new(":memory:")).unwrap();
        l.start(day(1)).unwrap();
        l.accrue(&[day(0), day(1), day(2)], &RULES).unwrap();
        l.accrue(&[day(2), day(1), day(4)], &RULES).unwrap();
        let b = l.budget().unwrap().unwrap();
        assert_eq!((b.days, b.long_term, b.swing), (3, 360, 240));
    }

    #[test]
    fn stops_exactly_at_the_total() {
        let mut l = started();
        for count in [4, 5, 6, 20] {
            l.accrue(&days(count), &RULES).unwrap();
            assert_eq!(total(&l), (count as i64 * 200).min(1_000));
        }
        assert_eq!(l.budget().unwrap().unwrap().days, 5);
    }

    #[test]
    fn last_day_adds_only_what_is_left() {
        let mut l = started();
        let rules = BudgetRules {
            daily: 300,
            ..RULES
        };
        l.accrue(&days(10), &rules).unwrap();
        let b = l.budget().unwrap().unwrap();
        assert_eq!((b.days, b.total()), (4, 1_000));
    }

    #[test]
    fn raising_the_total_does_not_pay_for_missed_days() {
        let mut l = started();
        l.accrue(&days(20), &RULES).unwrap();
        let raised = BudgetRules {
            total: 5_000,
            ..RULES
        };
        l.accrue(&days(20), &raised).unwrap();
        assert_eq!(total(&l), 1_000);
        l.accrue(&days(21), &raised).unwrap();
        assert_eq!(total(&l), 1_200);
    }

    #[test]
    fn lowering_the_total_keeps_what_was_given() {
        let mut l = started();
        l.accrue(&days(4), &RULES).unwrap();
        l.accrue(
            &days(8),
            &BudgetRules {
                total: 500,
                ..RULES
            },
        )
        .unwrap();
        assert_eq!(total(&l), 800);
    }

    #[test]
    fn start_date_cannot_be_reset() {
        let mut l = Ledger::open(Path::new(":memory:")).unwrap();
        assert!(l.budget().unwrap().is_none());
        assert!(l.accrue(&[day(0)], &RULES).is_err());
        l.start(day(0)).unwrap();
        assert!(l.start(day(5)).is_err());
    }

    #[test]
    fn survives_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let mut l = Ledger::open(&path).unwrap();
        l.start(day(0)).unwrap();
        l.accrue(&[day(0)], &RULES).unwrap();
        drop(l);
        assert_eq!(total(&Ledger::open(&path).unwrap()), 200);
    }
}
