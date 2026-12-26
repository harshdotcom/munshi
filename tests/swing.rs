//! Swing practice from the morning run to a finished trade, with a fake Kite
//! program and a scripted owner.

use chrono::{DateTime, Datelike, Days, Duration, FixedOffset, NaiveDate, Weekday};
use munshi::{
    config::Config,
    kite::Kite,
    ledger::Ledger,
    swing,
    weekly::{Event, Messenger},
};
use std::{
    cell::{Cell, RefCell},
    fs,
    os::unix::fs::PermissionsExt,
};
use tempfile::TempDir;

/// A real Nifty 100 member, so that the built-in member list accepts it.
const SHARE: &str = "TCS";

#[derive(Clone, Copy, PartialEq)]
enum Reply {
    Approve,
    ApproveTwice,
    Reject,
    Nothing,
    StopAndApprove,
    /// The share trades at this price when the owner approves.
    ApproveAt(f64),
}

struct World {
    dir: TempDir,
    kite: Kite,
    now: Cell<DateTime<FixedOffset>>,
    reply: Cell<Reply>,
    nonce: RefCell<String>,
    log: RefCell<Vec<String>>,
}

fn day(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

/// Weekdays up to and including `last`, oldest first.
fn weekdays(last: NaiveDate, count: usize) -> Vec<NaiveDate> {
    let mut days: Vec<_> = (0..)
        .map(|n| last - Days::new(n))
        .filter(|d| !matches!(d.weekday(), Weekday::Sat | Weekday::Sun))
        .take(count)
        .collect();
    days.reverse();
    days
}

type Row = (NaiveDate, f64, f64, f64, f64);

fn rising(last: NaiveDate) -> Vec<Row> {
    let row = |(n, d)| {
        let p = 200.0 + n as f64 * 0.3;
        (d, p, p + 0.5, p - 0.5, p)
    };
    weekdays(last, 260)
        .into_iter()
        .enumerate()
        .map(row)
        .collect()
}

/// Flat at 1,000, then a close at 1,030 on the last day.
fn breakout(last: NaiveDate) -> Vec<Row> {
    let mut rows: Vec<Row> = weekdays(last, 260)
        .into_iter()
        .map(|d| (d, 1000.0, 1010.0, 990.0, 1000.0))
        .collect();
    *rows.last_mut().unwrap() = (last, 1000.0, 1032.0, 998.0, 1030.0);
    rows
}

impl World {
    /// Monday 28 December 2026 at 09:20, after a buy signal on Friday.
    fn new(reply: Reply) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kite");
        fs::write(
            &path,
            r#"#!/bin/sh
dir=$(dirname "$0")
case "$*" in
  "--json market quote NSE:"*) cat "$dir/quote-${4#NSE:}" ;;
  "--json market instruments --limit 0") cat "$dir/instruments" ;;
  "--json historical candles --instrument-token "*) cat "$dir/bars-$5" ;;
  *) echo "unexpected: $*" >&2; exit 2 ;;
esac"#,
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        let w = Self {
            kite: Kite::new(path, std::time::Duration::from_secs(5)),
            dir,
            now: Cell::new("2026-12-28T09:20:00+05:30".parse().unwrap()),
            reply: Cell::new(reply),
            nonce: RefCell::default(),
            log: RefCell::default(),
        };
        let item = |s: &str, t| {
            format!(
                r#"{{"exchange":"NSE","segment":"NSE","tradingsymbol":"{s}","instrument_token":{t}}}"#
            )
        };
        w.write(
            "instruments",
            &format!(
                r#"{{"records":[{},{}]}}"#,
                item("NIFTYBEES", 1),
                item(SHARE, 2)
            ),
        );
        w.bars(1, &rising(day("2026-12-25")));
        w.bars(2, &breakout(day("2026-12-25")));
        w.price("NIFTYBEES", 278.0);
        w.price(SHARE, 1031.0);
        w
    }

    fn write(&self, name: &str, text: &str) {
        fs::write(self.dir.path().join(name), text).unwrap();
    }

    fn bars(&self, token: u32, rows: &[Row]) {
        let rows: Vec<String> = rows
            .iter()
            .map(|(d, o, h, l, c)| format!(r#"["{d}T00:00:00+0530",{o},{h},{l},{c},0]"#))
            .collect();
        self.write(
            &format!("bars-{token}"),
            &format!(r#"{{"candles":[{}]}}"#, rows.join(",")),
        );
    }

    fn price(&self, symbol: &str, price: f64) {
        let time = (self.now.get() - Duration::seconds(20)).format("%Y-%m-%d %H:%M:%S");
        self.write(
            &format!("quote-{symbol}"),
            &format!(r#"{{"NSE:{symbol}":{{"last_price":{price},"last_trade_time":"{time}"}}}}"#),
        );
    }

    fn ledger(&self) -> Ledger {
        Ledger::open(&self.dir.path().join("test.db")).unwrap()
    }

    fn config(&self, long_term: u32) -> Config {
        let path = self.dir.path().join("config.toml");
        fs::write(
            &path,
            format!("[budget]\ndaily = 1000\ntotal = 50000\nlong_term_percent = {long_term}"),
        )
        .unwrap();
        Config::read(&path).unwrap()
    }

    fn run(&self) -> String {
        swing::run(
            &self.kite,
            &mut self.ledger(),
            self,
            &self.config(70),
            &|| self.now.get(),
        )
        .unwrap()
    }

    /// Adds a finished day to both price histories and moves to `next`.
    fn next_day(&self, shares: &mut Vec<Row>, row: Row, next: &str) {
        shares.push(row);
        self.bars(2, shares);
        self.bars(1, &rising(row.0));
        self.now
            .set(format!("{next}T09:20:00+05:30").parse().unwrap());
        self.price("NIFTYBEES", 279.0);
        self.price(SHARE, row.4);
    }

    fn said(&self) -> String {
        self.log.borrow().join("\n---\n")
    }
}

impl Messenger for World {
    fn say(&self, text: &str) -> anyhow::Result<()> {
        self.log.borrow_mut().push(text.to_owned());
        Ok(())
    }
    fn ask(&self, text: &str, nonce: &str) -> anyhow::Result<i64> {
        self.log.borrow_mut().push(text.to_owned());
        *self.nonce.borrow_mut() = nonce.to_owned();
        Ok(5)
    }
    fn finish(&self, _: i64, text: &str) -> anyhow::Result<()> {
        self.log.borrow_mut().push(text.to_owned());
        Ok(())
    }
    fn poll(&self, offset: i64, wait: i64) -> anyhow::Result<(Vec<Event>, i64)> {
        if wait == 0 {
            return Ok((vec![], offset));
        }
        let approve = Event::Approve(self.nonce.borrow().clone());
        let events = match self.reply.get() {
            Reply::Approve => vec![approve],
            Reply::ApproveTwice => vec![approve.clone(), approve],
            Reply::Reject => vec![Event::Reject(self.nonce.borrow().clone())],
            Reply::StopAndApprove => vec![approve, Event::Stop],
            Reply::ApproveAt(price) => {
                self.price(SHARE, price);
                vec![approve]
            }
            Reply::Nothing => {
                self.now.set(self.now.get() + Duration::seconds(wait));
                vec![]
            }
        };
        Ok((events, offset + 1))
    }
}

#[test]
fn a_trade_is_bought_once_and_its_stop_moves_up_and_sells() {
    let w = World::new(Reply::ApproveTwice);
    let text = w.run();
    // Thirteen ranges of 20 and one of 34 average 21, so the stop is 63 lower.
    // Largest position 5,000 and risk 250 at 1,035.15 plus slippage: 3 shares.
    assert!(text.contains("3 × TCS at ₹1,032.04"), "{text}");
    assert!(text.contains("Stop-loss ₹967.00"), "{text}");
    let said = w.said();
    for part in [
        "PRACTICE: no real money",
        "BUY 3 × TCS",
        "Highest price accepted: ₹1,035.15",
        "Stop-loss: ₹967.00",
        "Unproven",
        "Expires at 09:50 IST",
    ] {
        assert!(said.contains(part), "{part} missing from {said}");
    }
    assert!(w.run().contains("this week's trade is already made"));
    assert_eq!(w.ledger().open_trades().unwrap().len(), 1);

    // A strong day raises the stop to 1,100 less three ranges.
    let mut shares = breakout(day("2026-12-25"));
    w.next_day(
        &mut shares,
        (day("2026-12-28"), 1031.0, 1105.0, 1025.0, 1100.0),
        "2026-12-29",
    );
    w.run();
    let stop = w.ledger().open_trades().unwrap()[0].stop;
    // Ranges: twelve of 20, one of 34 and one of 80 (1,025 to 1,105).
    assert_eq!(
        stop,
        ((1100.0 - 3.0 * 354.0 / 14.0) * 100.0_f64).floor() as i64
    );
    assert!(w.ledger().sales().unwrap().is_empty());

    // The next day opens far below the stop, so it sells at the open.
    w.next_day(
        &mut shares,
        (day("2026-12-29"), 990.0, 1000.0, 985.0, 995.0),
        "2026-12-30",
    );
    w.run();
    let l = w.ledger();
    let [sale] = &l.sales().unwrap()[..] else {
        panic!()
    };
    assert_eq!((sale.price, sale.sold), (98_901, day("2026-12-29")));
    assert!(w.said().contains("SELL 3 × TCS at ₹989.01"), "{}", w.said());
    let cash = l.swing_cash(1_500_000).unwrap();
    assert_eq!(cash, 1_500_000 + sale.profit);
    assert_eq!(l.last_swing_day().unwrap().unwrap().profit, sale.profit);

    // Running again the same day changes nothing.
    w.run();
    assert_eq!(w.ledger().sales().unwrap().len(), 1);
    let status = swing::status(&w.ledger(), &w.config(70), None)
        .unwrap()
        .unwrap();
    assert!(status.contains("UP, new trades allowed"), "{status}");
    assert!(status.contains("Finished trades: 1, 0 won"), "{status}");
}

#[test]
fn nothing_is_bought_without_a_clear_yes_at_a_good_price() {
    for (reply, outcome) in [
        (Reply::Reject, "Rejected"),
        (Reply::Nothing, "Expired"),
        (Reply::StopAndApprove, "Stopped"),
        (Reply::ApproveAt(1035.2), "above the limit"),
        (Reply::ApproveAt(967.0), "at or below the stop-loss"),
    ] {
        let w = World::new(reply);
        let text = w.run();
        assert!(text.contains(outcome), "{text}");
        assert!(w.ledger().open_trades().unwrap().is_empty(), "{outcome}");
    }
    let w = World::new(Reply::ApproveAt(1035.15));
    assert!(
        w.run().contains("Practice trade recorded"),
        "exactly at the limit"
    );
}

#[test]
fn no_idea_when_the_market_falls_is_closed_or_swing_is_off() {
    let w = World::new(Reply::Approve);
    let mut falling = rising(day("2026-12-25"));
    for (n, r) in falling.iter_mut().enumerate() {
        let p = 400.0 - n as f64 * 0.3;
        *r = (r.0, p, p + 0.5, p - 0.5, p);
    }
    w.bars(1, &falling);
    assert!(w.run().contains("the market is not rising"));

    let w = World::new(Reply::Approve);
    w.now.set("2026-12-28T16:00:00+05:30".parse().unwrap());
    assert!(w.run().contains("closed"));

    let w = World::new(Reply::Approve);
    let text = swing::run(&w.kite, &mut w.ledger(), &w, &w.config(100), &|| {
        w.now.get()
    });
    assert!(text.unwrap().contains("off"));
    assert!(w.said().is_empty());
}

#[test]
fn a_split_keeps_the_value_of_a_trade() {
    let w = World::new(Reply::Approve);
    w.run();
    let before = w.ledger().open_trades().unwrap().remove(0);
    let mut shares = breakout(day("2026-12-25"));
    shares.push((day("2026-12-28"), 1031.0, 1040.0, 1025.0, 1035.0));
    for r in &mut shares {
        *r = (r.0, r.1 / 5.0, r.2 / 5.0, r.3 / 5.0, r.4 / 5.0);
    }
    let last = shares.pop().unwrap();
    w.next_day(&mut shares, last, "2026-12-29");
    w.run();
    let after = w.ledger().open_trades().unwrap().remove(0);
    assert_eq!((after.units, after.cost), (before.units * 5, before.cost));
    assert!((after.buy_price * 5 - before.buy_price).abs() <= 5);
    assert!(w.said().contains("Kite rescaled its past prices"));
    // Only about 3 rupees a share of movement and the charges, not an 80% loss.
    let profit = w.ledger().last_swing_day().unwrap().unwrap().profit;
    assert!(profit.abs() < 2_000, "{profit}");
}

#[test]
fn an_interrupted_idea_is_never_bought_later() {
    let w = World::new(Reply::Nothing);
    w.run();
    let l = w.ledger();
    let db = rusqlite::Connection::open(w.dir.path().join("test.db")).unwrap();
    db.execute("UPDATE swing_ideas SET state = 'approved'", [])
        .unwrap();
    assert_eq!(l.unfinished_ideas().unwrap().len(), 1);
    w.now.set("2026-12-28T10:20:00+05:30".parse().unwrap());
    w.price("NIFTYBEES", 278.0);
    w.price(SHARE, 1031.0);
    w.reply.set(Reply::Reject);
    w.run();
    assert!(w.said().contains("Munshi was interrupted"));
    assert!(l.open_trades().unwrap().is_empty());
}

#[test]
fn a_full_stop_lasts_until_it_is_reviewed() {
    let w = World::new(Reply::Approve);
    w.run();
    // Pretend the position was far larger, so that one bad day loses 3,000.
    let db = rusqlite::Connection::open(w.dir.path().join("test.db")).unwrap();
    db.execute("UPDATE swing_trades SET units = 100, cost = 10320400", [])
        .unwrap();
    let mut shares = breakout(day("2026-12-25"));
    w.next_day(
        &mut shares,
        (day("2026-12-28"), 1031.0, 1032.0, 950.0, 960.0),
        "2027-01-04",
    );
    assert!(w.run().contains("full-stop limit on 2026-12-28"));
    let l = w.ledger();
    l.resume_swing().unwrap();
    assert!(l.swing_block().unwrap().unwrap().contains("daily limit"));
}
