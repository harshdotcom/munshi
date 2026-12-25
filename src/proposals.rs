//! Proposals and practice orders. The database allows one decided proposal a
//! week and one order per proposal, whatever happens to the program.
//!
//! Amounts are whole paise.

use crate::ledger::Ledger;
use anyhow::Result;
use rusqlite::{OptionalExtension, Row, params};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    pub id: i64,
    pub symbol: String,
    pub units: i64,
    pub price: i64,
    /// The most we would pay for one unit.
    pub limit: i64,
    /// Goes into the buttons, so an old button cannot approve a new proposal.
    pub nonce: String,
    /// Unix time.
    pub expires_at: i64,
    pub message_id: Option<i64>,
}

pub struct NewProposal<'a> {
    /// Such as `2026-W53`.
    pub week: &'a str,
    pub symbol: &'a str,
    pub units: i64,
    pub price: i64,
    pub limit: i64,
    pub nonce: &'a str,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed {
    Expired,
    /// A re-check failed. The week stays open for another proposal.
    Blocked,
}

/// Practice units held for one symbol.
#[derive(Debug, PartialEq, Eq)]
pub struct Holding {
    pub symbol: String,
    pub units: i64,
    /// Including charges.
    pub cost: i64,
}

const COLUMNS: &str = "id, symbol, units, price, limit_price, nonce, expires_at, message_id";

fn read(r: &Row) -> rusqlite::Result<Proposal> {
    Ok(Proposal {
        id: r.get(0)?,
        symbol: r.get(1)?,
        units: r.get(2)?,
        price: r.get(3)?,
        limit: r.get(4)?,
        nonce: r.get(5)?,
        expires_at: r.get(6)?,
        message_id: r.get(7)?,
    })
}

impl Ledger {
    pub fn propose(&self, p: &NewProposal) -> Result<Proposal> {
        let sql = format!(
            "INSERT INTO proposals (week, symbol, units, price, limit_price, nonce, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) RETURNING {COLUMNS}"
        );
        Ok(self.db.query_row(
            &sql,
            params![
                p.week,
                p.symbol,
                p.units,
                p.price,
                p.limit,
                p.nonce,
                p.expires_at
            ],
            read,
        )?)
    }

    pub fn set_message(&self, id: i64, message_id: i64) -> Result<()> {
        self.db.execute(
            "UPDATE proposals SET message_id = ?2 WHERE id = ?1",
            [id, message_id],
        )?;
        Ok(())
    }

    fn in_state(&self, state: &str) -> Result<Option<Proposal>> {
        let sql = format!("SELECT {COLUMNS} FROM proposals WHERE state = ?1 ORDER BY id LIMIT 1");
        Ok(self.db.query_row(&sql, [state], read).optional()?)
    }

    /// Waiting for an answer.
    pub fn open_proposal(&self) -> Result<Option<Proposal>> {
        self.in_state("proposed")
    }

    /// Approved, but the program stopped before the order was recorded.
    pub fn interrupted_proposal(&self) -> Result<Option<Proposal>> {
        self.in_state("approved")
    }

    /// True once this week's proposal was bought or rejected.
    pub fn week_is_done(&self, week: &str) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM proposals
                            WHERE week = ?1 AND state IN ('filled', 'rejected'))",
            [week],
            |r| r.get(0),
        )?)
    }

    /// Records your answer. Returns false if the proposal was already
    /// answered, has expired or is a different one.
    pub fn answer(&self, id: i64, nonce: &str, approve: bool, now: i64) -> Result<bool> {
        let state = if approve { "approved" } else { "rejected" };
        let changed = self.db.execute(
            "UPDATE proposals SET state = ?1
             WHERE id = ?2 AND nonce = ?3 AND state = 'proposed' AND expires_at > ?4",
            params![state, id, nonce, now],
        )?;
        Ok(changed == 1)
    }

    pub fn close(&self, id: i64, how: Closed, note: &str) -> Result<()> {
        let state = match how {
            Closed::Expired => "expired",
            Closed::Blocked => "blocked",
        };
        self.db.execute(
            "UPDATE proposals SET state = ?1, note = ?2
             WHERE id = ?3 AND state IN ('proposed', 'approved')",
            params![state, note, id],
        )?;
        Ok(())
    }

    /// Records a practice purchase for an approved proposal, exactly once.
    pub fn fill(&mut self, id: i64, price: i64, charges: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        let changed = tx.execute(
            "UPDATE proposals SET state = 'filled' WHERE id = ?1 AND state = 'approved'",
            [id],
        )?;
        anyhow::ensure!(changed == 1, "proposal {id} is not approved");
        tx.execute(
            "INSERT INTO practice_orders (proposal_id, price, charges) VALUES (?1, ?2, ?3)",
            [id, price, charges],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn practice_holdings(&self) -> Result<Vec<Holding>> {
        let mut query = self.db.prepare(
            "SELECT p.symbol, SUM(p.units), SUM(p.units * o.price + o.charges)
             FROM practice_orders o JOIN proposals p ON p.id = o.proposal_id
             GROUP BY p.symbol ORDER BY p.symbol",
        )?;
        let rows = query.query_map([], |r| {
            Ok(Holding {
                symbol: r.get(0)?,
                units: r.get(1)?,
                cost: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Long-term budget not yet spent, in paise.
    pub fn available(&self) -> Result<i64> {
        let given = self.budget()?.map_or(0, |b| b.long_term * 100);
        let spent: i64 = self.practice_holdings()?.iter().map(|h| h.cost).sum();
        Ok(given - spent)
    }

    pub fn is_paused(&self) -> Result<bool> {
        Ok(self.setting("paused")?.is_some())
    }

    pub fn set_paused(&self, paused: bool) -> Result<()> {
        if paused {
            self.set_setting("paused", "yes")
        } else {
            self.db
                .execute("DELETE FROM settings WHERE key = 'paused'", [])?;
            Ok(())
        }
    }

    /// Telegram updates before this number were already handled.
    pub fn inbox_offset(&self) -> Result<i64> {
        Ok(self
            .setting("inbox_offset")?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0))
    }

    pub fn set_inbox_offset(&self, offset: i64) -> Result<()> {
        self.set_setting("inbox_offset", &offset.to_string())
    }
}
