//! The weekly purchase, from proposal to practice order.

use chrono::{DateTime, Duration, FixedOffset, NaiveDate};
use munshi::{
    config::Config,
    kite::Kite,
    ledger::Ledger,
    telegram::{Bot, Owner},
    weekly::{self, Event, Messenger},
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    fs,
    io::{Read, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::Path,
    thread,
};
use tempfile::TempDir;

/// What the owner does each time Munshi checks for messages.
enum Then {
    Send(Vec<Event>),
    Approve,
    ApproveTwice,
    Reject,
    PriceThenApprove(&'static str),
    StopAndApprove,
    Crash,
}

struct World {
    dir: TempDir,
    kite: Kite,
    now: Cell<DateTime<FixedOffset>>,
    script: RefCell<VecDeque<Then>>,
    nonces: RefCell<Vec<String>>,
    log: RefCell<Vec<String>>,
}

impl World {
    fn new(script: Vec<Then>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kite");
        fs::write(
            &path,
            r#"#!/bin/sh
dir=$(dirname "$0")
case "$*" in
  "--json market quote NSE:NIFTYBEES") cat "$dir/quote" ;;
  "--json historical candles"*) cat "$dir/days" ;;
  *) echo "unexpected: $*" >&2; exit 2 ;;
esac"#,
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        let world = Self {
            kite: Kite::new(path, std::time::Duration::from_secs(5)),
            dir,
            now: Cell::new("2026-12-28T10:00:00+05:30".parse().unwrap()),
            script: RefCell::new(script.into()),
            nonces: RefCell::default(),
            log: RefCell::default(),
        };
        // 21 to 24 December and 28 December.
        let days: Vec<String> = [21, 22, 23, 24, 28]
            .map(|d| format!(r#"["2026-12-{d}T00:00:00+0530",1,1,1,1,0]"#))
            .into();
        world.write("days", &format!(r#"{{"candles":[{}]}}"#, days.join(",")));
        world.set_price("280.0");
        world
    }

    fn write(&self, name: &str, text: &str) {
        fs::write(self.dir.path().join(name), text).unwrap();
    }

    fn set_price(&self, price: &str) {
        let time = (self.now.get() - Duration::seconds(20)).format("%Y-%m-%d %H:%M:%S");
        self.write(
            "quote",
            &format!(r#"{{"NSE:NIFTYBEES":{{"last_price":{price},"last_trade_time":"{time}"}}}}"#),
        );
    }

    /// Five days at 1,000 a day.
    fn ledger(&self) -> Ledger {
        let ledger = Ledger::open(&self.dir.path().join("test.db")).unwrap();
        if ledger.start_day().unwrap().is_none() {
            ledger
                .start(NaiveDate::from_ymd_opt(2026, 12, 21).unwrap())
                .unwrap();
        }
        ledger
    }

    fn run(&self, ledger: &mut Ledger) -> anyhow::Result<String> {
        let path = self.dir.path().join("config.toml");
        fs::write(
            &path,
            "[budget]\ndaily = 1000\ntotal = 50000\nlong_term_percent = 100\n[long_term]\netf = \"NIFTYBEES\"",
        )
        .unwrap();
        let config = Config::read(&path).unwrap();
        weekly::run(&self.kite, ledger, self, &config, &|| self.now.get())
    }

    fn wait(&self, duration: Duration) {
        self.now.set(self.now.get() + duration);
        self.set_price("280.0");
    }
}

impl Messenger for World {
    fn say(&self, text: &str) -> anyhow::Result<()> {
        self.log.borrow_mut().push(format!("say {text}"));
        Ok(())
    }

    fn ask(&self, text: &str, nonce: &str) -> anyhow::Result<i64> {
        self.log.borrow_mut().push(format!("ask {text}"));
        self.nonces.borrow_mut().push(nonce.to_owned());
        Ok(77)
    }

    fn finish(&self, message: i64, text: &str) -> anyhow::Result<()> {
        self.log
            .borrow_mut()
            .push(format!("finish {message} {text}"));
        Ok(())
    }

    fn poll(&self, offset: i64, wait: i64) -> anyhow::Result<(Vec<Event>, i64)> {
        if wait == 0 {
            return Ok((vec![], offset)); // nothing arrived while it was off
        }
        let nonce = || self.nonces.borrow().last().unwrap().clone();
        let approve = || Event::Approve(nonce());
        let events = match self.script.borrow_mut().pop_front() {
            None => {
                self.now.set(self.now.get() + Duration::seconds(wait));
                vec![]
            }
            Some(Then::Send(events)) => events,
            Some(Then::Approve) => vec![approve()],
            Some(Then::ApproveTwice) => vec![approve(), approve()],
            Some(Then::Reject) => vec![Event::Reject(nonce())],
            Some(Then::StopAndApprove) => vec![approve(), Event::Stop],
            Some(Then::PriceThenApprove(price)) => {
                self.set_price(price);
                vec![approve()]
            }
            Some(Then::Crash) => panic!("crash"),
        };
        Ok((events, offset + 1))
    }
}

/// Units and cost of all practice orders.
fn bought(ledger: &Ledger) -> (i64, i64) {
    let held = ledger.practice_holdings().unwrap();
    held.first().map_or((0, 0), |h| (h.units, h.cost))
}

#[test]
fn an_approved_proposal_is_bought_once() {
    let w = World::new(vec![Then::ApproveTwice]);
    let mut l = w.ledger();
    let text = w.run(&mut l).unwrap();
    // 5,000 at a limit of 281.40 buys 17. Charges on 4,760 are 5.652..., so 5.66.
    assert_eq!(bought(&l), (17, 476_000 + 566));
    assert!(
        text.contains("17 × NIFTYBEES at ₹280.00, ₹4,765.66 with charges"),
        "{text}"
    );
    let log = w.log.borrow().join("\n---\n");
    assert!(
        log.contains("PRACTICE: no real money\nYour weekly plan: 17 × NIFTYBEES"),
        "{log}"
    );
    assert!(log.contains("Highest price accepted: ₹281.40"), "{log}");
    assert!(log.contains("Expires at 10:30 IST"), "{log}");
    assert!(log.contains("finish 77"), "{log}");

    // Later the same week: nothing more, not even another message.
    w.wait(Duration::days(1));
    assert!(w.run(&mut l).unwrap().contains("already done"));
    assert_eq!((bought(&l).0, w.nonces.borrow().len()), (17, 1));
}

#[test]
fn reject_silence_and_wrong_buttons_buy_nothing() {
    let w = World::new(vec![Then::Reject]);
    let mut l = w.ledger();
    assert!(w.run(&mut l).unwrap().contains("Rejected"));
    assert!(w.run(&mut l).unwrap().contains("already done"));
    assert_eq!(bought(&l), (0, 0));

    let w = World::new(vec![Then::Send(vec![Event::Approve("00000000x".into())])]);
    let mut l = w.ledger();
    assert!(w.run(&mut l).unwrap().contains("Expired"));
    assert_eq!(bought(&l), (0, 0));

    // An expired proposal is offered again, and its old button is useless.
    let old = w.nonces.borrow()[0].clone();
    w.wait(Duration::days(1));
    w.script
        .borrow_mut()
        .extend([Then::Send(vec![Event::Approve(old)]), Then::Approve]);
    assert!(w.run(&mut l).unwrap().contains("Practice purchase"));
    assert_eq!((bought(&l).0, w.nonces.borrow().len()), (17, 2));
}

#[test]
fn a_price_above_the_limit_is_not_bought() {
    let w = World::new(vec![Then::PriceThenApprove("281.41")]);
    let mut l = w.ledger();
    assert!(w.run(&mut l).unwrap().contains("above your limit"));
    assert_eq!(bought(&l), (0, 0));

    // At the limit exactly it is, and the week was still open.
    w.wait(Duration::minutes(1));
    w.script
        .borrow_mut()
        .push_back(Then::PriceThenApprove("281.40"));
    assert!(w.run(&mut l).unwrap().contains("Practice purchase"));
    assert!(bought(&l).1 <= 500_000);
}

#[test]
fn a_late_price_check_failure_buys_nothing() {
    let w = World::new(vec![Then::PriceThenApprove("null")]);
    let mut l = w.ledger();
    assert!(w.run(&mut l).unwrap().contains("could not be checked"));
    assert_eq!(bought(&l), (0, 0));
}

#[test]
fn stop_wins_over_approve_and_lasts_until_resume() {
    let w = World::new(vec![Then::StopAndApprove, Then::Approve]);
    let mut l = w.ledger();
    assert!(w.run(&mut l).unwrap().contains("Stopped"));
    assert!(w.run(&mut l).unwrap().contains("Paused"));
    assert_eq!((bought(&l), w.nonces.borrow().len()), ((0, 0), 1));
    l.set_paused(false).unwrap();
    assert!(w.run(&mut l).unwrap().contains("Practice purchase"));
}

#[test]
fn a_closed_market_or_empty_budget_makes_no_proposal() {
    let w = World::new(vec![]);
    let mut l = w.ledger();
    w.now.set("2026-12-29T10:00:00+05:30".parse().unwrap()); // price is a day old
    assert!(w.run(&mut l).unwrap().contains("closed"));
    w.set_price("5000.0");
    assert!(w.run(&mut l).unwrap().contains("cannot buy one unit"));
    assert!(w.nonces.borrow().is_empty());
}

#[test]
fn a_restart_continues_the_same_proposal() {
    let w = World::new(vec![Then::Crash, Then::Approve]);
    let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = w.run(&mut w.ledger());
    }));
    assert!(crashed.is_err());
    let mut l = w.ledger();
    assert!(w.run(&mut l).unwrap().contains("Practice purchase"));
    assert_eq!((bought(&l).0, w.nonces.borrow().len()), (17, 1));
}

#[test]
fn a_crash_after_approval_is_never_bought_silently() {
    let w = World::new(vec![Then::Crash]);
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = w.run(&mut w.ledger());
    }));
    let mut l = w.ledger();
    let p = l.open_proposal().unwrap().unwrap();
    assert!(
        l.answer(p.id, &p.nonce, true, w.now.get().timestamp())
            .unwrap()
    );
    assert!(
        !l.answer(p.id, &p.nonce, true, w.now.get().timestamp())
            .unwrap()
    );
    // The next run says so, then asks again.
    w.script.borrow_mut().push_back(Then::Reject);
    w.run(&mut l).unwrap();
    assert!(
        w.log
            .borrow()
            .iter()
            .any(|m| m.contains("interrupted after you approved"))
    );
    assert_eq!((bought(&l), w.nonces.borrow().len()), ((0, 0), 2));
    assert!(l.fill(p.id, 28_000, 0).is_err());
}

#[test]
fn telegram_accepts_taps_and_stop_only_from_the_owner() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let updates = r#"{"ok":true,"result":[
          {"update_id":1,"callback_query":{"id":"a","from":{"id":9},"data":"approve:111"}},
          {"update_id":2,"message":{"text":"/stop","chat":{"id":9,"type":"private"}}},
          {"update_id":3,"message":{"text":"/stop","chat":{"id":-5,"type":"group"}}},
          {"update_id":4,"callback_query":{"id":"b","from":{"id":5},"data":"approve:222"}},
          {"update_id":5,"callback_query":{"id":"c","from":{"id":5},"data":"odd"}},
          {"update_id":6,"message":{"text":" /STOP ","chat":{"id":5,"type":"private"}}}]}"#;
        for reply in [
            updates,
            r#"{"ok":true,"result":true}"#,
            r#"{"ok":true,"result":true}"#,
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_millis(200)))
                .unwrap();
            let mut buf = [0; 4096];
            while stream.read(&mut buf).is_ok_and(|n| n > 0) {}
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
        }
    });
    let owner = Owner {
        bot: Bot::new(&base, "T"),
        id: 5,
    };
    let (events, next) = owner.poll(0, 1).unwrap();
    assert_eq!(events, [Event::Approve("222".into()), Event::Stop]);
    assert_eq!(next, 7);
    server.join().unwrap();
}

#[test]
fn an_older_ledger_is_upgraded_without_losing_the_budget() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.db");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
         CREATE TABLE budget_entries (day TEXT PRIMARY KEY, long_term INTEGER NOT NULL,
             swing INTEGER NOT NULL, created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP) STRICT;
         INSERT INTO settings VALUES ('budget_start', '2026-12-21');
         INSERT INTO budget_entries (day, long_term, swing) VALUES ('2026-12-21', 700, 300);
         PRAGMA user_version = 1;",
    )
    .unwrap();
    drop(db);
    let ledger = Ledger::open(Path::new(&path)).unwrap();
    assert_eq!(ledger.available().unwrap(), 70_000);
    assert!(ledger.open_proposal().unwrap().is_none());
}

#[test]
fn without_a_chosen_etf_nothing_is_suggested() {
    let source = std::fs::read_to_string("config.example.toml").unwrap();
    assert!(source.contains("etf = \"\""), "the example names no ETF");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, source).unwrap();
    assert_eq!(Config::read(&path).unwrap().etf(), None);
}
