//! Records for swing practice: ideas, simulated trades and the value of the
//! practice account on each trading day. Amounts are whole paise.

use crate::{charges, kite::Bar, ledger::Ledger, risk::Limits, strategy};
use anyhow::{Context, Result, ensure};
use chrono::{Datelike, NaiveDate};
use rusqlite::{OptionalExtension, Row, params};
use std::collections::HashMap;

/// Assumed extra cost of each trade, the same as in the backtest.
pub const SLIPPAGE: f64 = 0.001;
/// A larger change in an old price means a split, bonus or demerger.
const RESCALED: f64 = 0.005;

pub(crate) const TABLES: &str = "BEGIN IMMEDIATE;
     CREATE TABLE IF NOT EXISTS swing_ideas (
         id INTEGER PRIMARY KEY,
         day TEXT NOT NULL, week TEXT NOT NULL, symbol TEXT NOT NULL,
         units INTEGER NOT NULL CHECK (units > 0),
         limit_price INTEGER NOT NULL,
         stop INTEGER NOT NULL CHECK (stop > 0 AND stop < limit_price),
         signal_day TEXT NOT NULL,
         signal_close REAL NOT NULL CHECK (signal_close > 0),
         nonce TEXT NOT NULL UNIQUE,
         expires_at INTEGER NOT NULL,
         message_id INTEGER,
         state TEXT NOT NULL DEFAULT 'proposed' CHECK (state IN
             ('proposed', 'approved', 'filled', 'rejected', 'expired', 'blocked')),
         note TEXT) STRICT;
     CREATE UNIQUE INDEX IF NOT EXISTS one_swing_buy_a_week ON swing_ideas (week)
         WHERE state IN ('proposed', 'approved', 'filled');
     CREATE TABLE IF NOT EXISTS swing_trades (
         id INTEGER PRIMARY KEY REFERENCES swing_ideas (id),
         symbol TEXT NOT NULL,
         units INTEGER NOT NULL CHECK (units > 0),
         buy_price INTEGER NOT NULL CHECK (buy_price > 0),
         cost INTEGER NOT NULL CHECK (cost > 0),
         bought TEXT NOT NULL,
         stop INTEGER NOT NULL,
         highest REAL NOT NULL DEFAULT 0,
         days_held INTEGER NOT NULL DEFAULT 0,
         selling INTEGER NOT NULL DEFAULT 0,
         signal_day TEXT NOT NULL,
         signal_close REAL NOT NULL,
         sold TEXT, sell_price INTEGER, proceeds INTEGER, reason TEXT) STRICT;
     CREATE TABLE IF NOT EXISTS swing_days (
         day TEXT PRIMARY KEY,
         profit INTEGER NOT NULL,
         index_close REAL NOT NULL CHECK (index_close > 0),
         market TEXT NOT NULL) STRICT;
     PRAGMA user_version = 4;
     COMMIT;";

/// An idea sent to the owner. Nothing about it changes after it is sent.
#[derive(Debug, Clone, PartialEq)]
pub struct Idea {
    pub id: i64,
    pub symbol: String,
    pub units: i64,
    /// The most we would pay for one share.
    pub limit: i64,
    pub stop: i64,
    pub signal_day: NaiveDate,
    pub signal_close: f64,
    pub nonce: String,
    pub expires_at: i64,
    pub message_id: Option<i64>,
}

/// A simulated trade that is still open.
#[derive(Debug, Clone, PartialEq)]
pub struct Trade {
    pub id: i64,
    pub symbol: String,
    pub units: i64,
    pub buy_price: i64,
    /// Everything paid, with charges.
    pub cost: i64,
    pub bought: NaiveDate,
    pub stop: i64,
    /// Highest close since buying.
    pub highest: f64,
    pub days_held: i64,
    /// To be sold at the next chance.
    pub selling: bool,
    signal_day: NaiveDate,
    signal_close: f64,
}

/// A simulated trade that is over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sale {
    pub symbol: String,
    pub units: i64,
    pub price: i64,
    pub bought: NaiveDate,
    pub sold: NaiveDate,
    /// After all charges.
    pub profit: i64,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Day {
    pub day: NaiveDate,
    /// Profit so far, with open trades at that day's close.
    pub profit: i64,
    pub index_close: f64,
    /// "up", "mixed", "down" or "unknown".
    pub market: String,
}

pub fn paise(rupees: f64) -> i64 {
    (rupees * 100.0).round() as i64
}

pub fn in_rupees(paise: i64) -> f64 {
    paise as f64 / 100.0
}

/// Whole paise at or below the stop, so a price touches one exactly when it
/// touches the other. The small allowance covers binary rounding.
pub fn stop_paise(stop: f64) -> i64 {
    (stop * 100.0 + 1e-6).floor() as i64
}

/// What a purchase costs with charges, rounded up.
pub fn buy_cost(units: i64, price: i64) -> i64 {
    let value = units * price;
    value + (charges::buy(in_rupees(value)) * 100.0).ceil() as i64
}

/// What a sale brings in after charges, rounded down.
pub fn sale_proceeds(units: i64, price: i64) -> i64 {
    let value = units * price;
    value - (charges::sell(in_rupees(value)) * 100.0).ceil() as i64
}

pub fn week_of(day: NaiveDate) -> String {
    let iso = day.iso_week();
    format!("{}-W{:02}", iso.year(), iso.week())
}

/// Prices up to and including `day`.
fn until(bars: &[Bar], day: NaiveDate) -> &[Bar] {
    &bars[..bars.partition_point(|b| b.date <= day)]
}

impl Trade {
    /// Loss from the buy price to the stop. Zero once the stop is above it.
    pub fn planned_loss(&self) -> i64 {
        self.units * (self.buy_price - self.stop).max(0)
    }

    /// Kite rewrites old prices after a split or bonus. Moves this trade to
    /// the new scale, and says whether it had to.
    fn rescale(&mut self, bars: &[Bar]) -> bool {
        let Some(now) = until(bars, self.signal_day)
            .last()
            .filter(|b| b.date == self.signal_day)
        else {
            return false;
        };
        let ratio = now.close / self.signal_close;
        if (ratio - 1.0).abs() <= RESCALED {
            return false;
        }
        let scaled = |p: i64| (p as f64 * ratio).round().max(1.0) as i64;
        self.units = ((self.units as f64 / ratio).round() as i64).max(1);
        self.buy_price = scaled(self.buy_price);
        self.stop = scaled(self.stop);
        self.highest *= ratio;
        self.signal_close = now.close;
        true
    }

    /// Lives through one finished day. Returns the stop-loss sale price if the
    /// stop was reached. This is the same order of events as the backtest.
    fn live_through(&mut self, bars: &[Bar], day: NaiveDate) -> Option<i64> {
        self.days_held += 1;
        let history = until(bars, day);
        let today = history.last().filter(|b| b.date == day)?;
        if paise(today.low) <= self.stop {
            // A gap below the stop sells at the open. On the day of purchase
            // the open came before the purchase, so it does not count.
            let market = if self.bought == day {
                self.stop
            } else {
                self.stop.min(paise(today.open))
            };
            return Some(after_slippage(market));
        }
        self.highest = self.highest.max(today.close);
        self.stop = self.stop.max(stop_paise(strategy::moving_stop(
            history,
            self.highest,
            in_rupees(self.stop),
        )));
        self.selling |= strategy::trend_exit(
            today.close,
            in_rupees(self.buy_price),
            usize::try_from(self.days_held).unwrap_or(0),
        );
        None
    }
}

/// What a sale really gets, a little below the market price.
pub fn after_slippage(price: i64) -> i64 {
    ((price as f64 * (1.0 - SLIPPAGE)).floor() as i64).max(1)
}

/// What a purchase really pays, a little above the market price.
pub fn with_slippage(price: i64) -> i64 {
    (price as f64 * (1.0 + SLIPPAGE)).ceil() as i64
}

const IDEA: &str = "id, symbol, units, limit_price, stop, signal_day, signal_close, \
                    nonce, expires_at, message_id";
const TRADE: &str = "id, symbol, units, buy_price, cost, bought, stop, highest, days_held, \
                     selling, signal_day, signal_close";

fn date(r: &Row, i: usize) -> rusqlite::Result<NaiveDate> {
    r.get::<_, String>(i)?.parse().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn read_idea(r: &Row) -> rusqlite::Result<Idea> {
    Ok(Idea {
        id: r.get(0)?,
        symbol: r.get(1)?,
        units: r.get(2)?,
        limit: r.get(3)?,
        stop: r.get(4)?,
        signal_day: date(r, 5)?,
        signal_close: r.get(6)?,
        nonce: r.get(7)?,
        expires_at: r.get(8)?,
        message_id: r.get(9)?,
    })
}

fn read_trade(r: &Row) -> rusqlite::Result<Trade> {
    Ok(Trade {
        id: r.get(0)?,
        symbol: r.get(1)?,
        units: r.get(2)?,
        buy_price: r.get(3)?,
        cost: r.get(4)?,
        bought: date(r, 5)?,
        stop: r.get(6)?,
        highest: r.get(7)?,
        days_held: r.get(8)?,
        selling: r.get(9)?,
        signal_day: date(r, 10)?,
        signal_close: r.get(11)?,
    })
}

fn read_day(r: &Row) -> rusqlite::Result<Day> {
    Ok(Day {
        day: date(r, 0)?,
        profit: r.get(1)?,
        index_close: r.get(2)?,
        market: r.get(3)?,
    })
}

impl Ledger {
    /// Saves an idea before it is sent. `idea.id` is ignored.
    pub fn save_idea(&self, idea: &Idea, day: NaiveDate) -> Result<Idea> {
        let sql = format!(
            "INSERT INTO swing_ideas (day, week, symbol, units, limit_price, stop, signal_day,
                                      signal_close, nonce, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) RETURNING {IDEA}"
        );
        Ok(self.db.query_row(
            &sql,
            params![
                day.to_string(),
                week_of(day),
                idea.symbol,
                idea.units,
                idea.limit,
                idea.stop,
                idea.signal_day.to_string(),
                idea.signal_close,
                idea.nonce,
                idea.expires_at
            ],
            read_idea,
        )?)
    }

    pub fn set_idea_message(&self, id: i64, message: i64) -> Result<()> {
        self.db.execute(
            "UPDATE swing_ideas SET message_id = ?2 WHERE id = ?1",
            [id, message],
        )?;
        Ok(())
    }

    /// Records your answer once. False if it was already answered, has expired
    /// or is a different idea.
    pub fn answer_idea(&self, id: i64, nonce: &str, approve: bool, now: i64) -> Result<bool> {
        let state = if approve { "approved" } else { "rejected" };
        Ok(self.db.execute(
            "UPDATE swing_ideas SET state = ?1
             WHERE id = ?2 AND nonce = ?3 AND state = 'proposed' AND expires_at > ?4",
            params![state, id, nonce, now],
        )? == 1)
    }

    /// Ends an idea that will not be bought.
    pub fn close_idea(&self, id: i64, state: &str, note: &str) -> Result<()> {
        self.db.execute(
            "UPDATE swing_ideas SET state = ?2, note = ?3
             WHERE id = ?1 AND state IN ('proposed', 'approved')",
            params![id, state, note],
        )?;
        Ok(())
    }

    /// Ideas left behind by a run that stopped early.
    pub fn unfinished_ideas(&self) -> Result<Vec<Idea>> {
        let mut query = self.db.prepare(&format!(
            "SELECT {IDEA} FROM swing_ideas WHERE state IN ('proposed', 'approved')"
        ))?;
        let rows = query.query_map([], read_idea)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn bought_this_week(&self, day: NaiveDate) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM swing_ideas WHERE week = ?1 AND state = 'filled')",
            [week_of(day)],
            |r| r.get(0),
        )?)
    }

    pub fn rejected_today(&self, day: NaiveDate) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM swing_ideas WHERE day = ?1 AND state = 'rejected')",
            [day.to_string()],
            |r| r.get(0),
        )?)
    }

    /// Records a simulated purchase for an approved idea, exactly once.
    /// `price` already includes slippage.
    pub fn open_trade(&mut self, idea: &Idea, price: i64, day: NaiveDate) -> Result<()> {
        let tx = self.db.transaction()?;
        let changed = tx.execute(
            "UPDATE swing_ideas SET state = 'filled' WHERE id = ?1 AND state = 'approved'",
            [idea.id],
        )?;
        ensure!(changed == 1, "swing idea {} is not approved", idea.id);
        tx.execute(
            "INSERT INTO swing_trades (id, symbol, units, buy_price, cost, bought, stop,
                                       signal_day, signal_close)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                idea.id,
                idea.symbol,
                idea.units,
                price,
                buy_cost(idea.units, price),
                day.to_string(),
                idea.stop,
                idea.signal_day.to_string(),
                idea.signal_close
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn open_trades(&self) -> Result<Vec<Trade>> {
        let mut query = self.db.prepare(&format!(
            "SELECT {TRADE} FROM swing_trades WHERE sold IS NULL ORDER BY id"
        ))?;
        let rows = query.query_map([], read_trade)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn sales(&self) -> Result<Vec<Sale>> {
        let mut query = self.db.prepare(
            "SELECT symbol, units, sell_price, bought, sold, proceeds - cost, reason
             FROM swing_trades WHERE sold IS NOT NULL ORDER BY sold, id",
        )?;
        let rows = query.query_map([], |r| {
            Ok(Sale {
                symbol: r.get(0)?,
                units: r.get(1)?,
                price: r.get(2)?,
                bought: date(r, 3)?,
                sold: date(r, 4)?,
                profit: r.get(5)?,
                reason: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Sells a trade that was waiting for the market to open. `price` already
    /// includes slippage.
    pub fn sell_trade(&self, t: &Trade, price: i64, day: NaiveDate, reason: &str) -> Result<Sale> {
        let sale = finish(&self.db, t, price, day, reason)?;
        Ok(sale)
    }

    /// Profit of the trades that are over.
    pub fn realised(&self) -> Result<i64> {
        Ok(self.db.query_row(
            "SELECT COALESCE(SUM(proceeds - cost), 0) FROM swing_trades WHERE sold IS NOT NULL",
            [],
            |r| r.get(0),
        )?)
    }

    /// Practice money not in a trade.
    pub fn swing_cash(&self, pot: i64) -> Result<i64> {
        let held: i64 = self.open_trades()?.iter().map(|t| t.cost).sum();
        Ok(pot + self.realised()? - held)
    }

    pub fn swing_days(&self) -> Result<Vec<Day>> {
        let mut query = self
            .db
            .prepare("SELECT day, profit, index_close, market FROM swing_days ORDER BY day")?;
        let rows = query.query_map([], read_day)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn last_swing_day(&self) -> Result<Option<Day>> {
        Ok(self
            .db
            .query_row(
                "SELECT day, profit, index_close, market FROM swing_days
                 ORDER BY day DESC LIMIT 1",
                [],
                read_day,
            )
            .optional()?)
    }

    /// Brings every open trade up to the last finished day in `index`, applying
    /// stops and moving them up. Each day is saved in one step, so running it
    /// again changes nothing. Returns messages for the owner.
    pub fn catch_up(
        &mut self,
        prices: &HashMap<String, Vec<Bar>>,
        index: &[Bar],
        limits: &Limits,
    ) -> Result<Vec<String>> {
        let mut notes = Vec::new();
        let last = index.last().context("no prices for the index ETF")?;
        let Some(done) = self.last_swing_day()? else {
            // The first run only marks the starting line.
            save_day(&self.db, 0, last, market_word(index))?;
            return Ok(notes);
        };
        let mut previous = done.profit;
        for (i, today) in index.iter().enumerate() {
            if today.date <= done.day {
                continue;
            }
            let trades = self.open_trades()?;
            let tx = self.db.transaction()?;
            let mut open_profit = 0;
            for mut t in trades {
                let bars = prices
                    .get(&t.symbol)
                    .with_context(|| format!("no prices for {}, which is held", t.symbol))?;
                if t.rescale(bars) {
                    notes.push(format!(
                        "{}: Kite rescaled its past prices, usually after a split, bonus or \
                         demerger. The practice trade is now {} shares. Please check this.",
                        t.symbol, t.units
                    ));
                }
                if let Some(price) = t.live_through(bars, today.date) {
                    let sale = finish(&tx, &t, price, today.date, "stop-loss reached")?;
                    notes.push(sale.describe());
                    continue;
                }
                let close = until(bars, today.date)
                    .last()
                    .map_or(t.buy_price, |b| paise(b.close));
                open_profit += t.units * close - t.cost;
                tx.execute(
                    "UPDATE swing_trades SET units = ?2, buy_price = ?3, stop = ?4, highest = ?5,
                         days_held = ?6, selling = ?7, signal_close = ?8 WHERE id = ?1",
                    params![
                        t.id,
                        t.units,
                        t.buy_price,
                        t.stop,
                        t.highest,
                        t.days_held,
                        t.selling,
                        t.signal_close
                    ],
                )?;
            }
            let realised: i64 = tx.query_row(
                "SELECT COALESCE(SUM(proceeds - cost), 0) FROM swing_trades WHERE sold IS NOT NULL",
                [],
                |r| r.get(0),
            )?;
            let profit = realised + open_profit;
            save_day(&tx, profit, today, market_word(&index[..=i]))?;
            let base: i64 = tx
                .query_row(
                    "SELECT value FROM settings WHERE key = 'swing_review_base'",
                    [],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            if in_rupees(base - profit) >= limits.full_stop {
                tx.execute(
                    "INSERT OR REPLACE INTO settings (key, value) VALUES ('swing_stopped', ?1)",
                    [today.date.to_string()],
                )?;
            }
            // Only the latest day decides whether today is halted.
            tx.execute("DELETE FROM settings WHERE key = 'swing_halted'", [])?;
            if in_rupees(previous - profit) >= limits.daily_halt {
                tx.execute(
                    "INSERT INTO settings (key, value) VALUES ('swing_halted', ?1)",
                    [today.date.to_string()],
                )?;
            }
            tx.commit()?;
            previous = profit;
        }
        Ok(notes)
    }

    /// Why new swing trades are blocked by losses, if they are.
    pub fn swing_block(&self) -> Result<Option<String>> {
        if let Some(day) = self.setting("swing_stopped")? {
            return Ok(Some(format!(
                "total losses reached the full-stop limit on {day}. Review the trades, then \
                 run: munshi swing resume"
            )));
        }
        Ok(self
            .setting("swing_halted")?
            .map(|day| format!("losses on {day} reached the daily limit")))
    }

    /// Restarts after a full stop. Losses are then counted from here.
    pub fn resume_swing(&self) -> Result<()> {
        let base = self.last_swing_day()?.map_or(0, |d| d.profit);
        self.set_setting("swing_review_base", &base.to_string())?;
        self.db
            .execute("DELETE FROM settings WHERE key = 'swing_stopped'", [])?;
        Ok(())
    }
}

impl Sale {
    pub fn describe(&self) -> String {
        let money = crate::weekly::money;
        format!(
            "SELL {} × {} at {} on {}: {}. {} {} after charges.",
            self.units,
            self.symbol,
            money(self.price),
            self.sold,
            self.reason,
            if self.profit > 0 { "Profit" } else { "Loss" },
            money(self.profit.abs()),
        )
    }
}

fn finish(
    db: &rusqlite::Connection,
    t: &Trade,
    price: i64,
    day: NaiveDate,
    reason: &str,
) -> Result<Sale> {
    let proceeds = sale_proceeds(t.units, price);
    let changed = db.execute(
        "UPDATE swing_trades SET units = ?2, buy_price = ?3, sold = ?4, sell_price = ?5,
             proceeds = ?6, reason = ?7 WHERE id = ?1 AND sold IS NULL",
        params![
            t.id,
            t.units,
            t.buy_price,
            day.to_string(),
            price,
            proceeds,
            reason
        ],
    )?;
    ensure!(changed == 1, "{} was already sold", t.symbol);
    Ok(Sale {
        symbol: t.symbol.clone(),
        units: t.units,
        price,
        bought: t.bought,
        sold: day,
        profit: proceeds - t.cost,
        reason: reason.to_owned(),
    })
}

fn save_day(db: &rusqlite::Connection, profit: i64, index: &Bar, market: &str) -> Result<()> {
    db.execute(
        "INSERT INTO swing_days (day, profit, index_close, market) VALUES (?1, ?2, ?3, ?4)",
        params![index.date.to_string(), profit, index.close, market],
    )?;
    Ok(())
}

fn market_word(index: &[Bar]) -> &'static str {
    match strategy::market(index) {
        Some(strategy::Market::Up) => "up",
        Some(strategy::Market::Mixed) => "mixed",
        Some(strategy::Market::Down) => "down",
        None => "unknown",
    }
}
