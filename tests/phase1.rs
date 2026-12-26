//! Runs the real code against a fake `kite` program and a fake Telegram server.

use chrono::{DateTime, FixedOffset, NaiveDate};
use munshi::{
    config::{BudgetRules, Config},
    kite::{Kite, KiteError},
    ledger::Ledger,
    prices::Prices,
    progress, report,
    telegram::Bot,
};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::Path,
    thread,
    time::Duration,
};
use tempfile::TempDir;

const SUMMARY: &str = r#"{"holdings":{"invested":173989.5,"current":365502.15,
  "unrealised_pnl":191512.65,"day_pnl":537.4,"excluded":1,
  "gainers":[{"instrument":"NSE:AARON","day_pnl":600.6}],
  "losers":[{"instrument":"BSE:SBIN","day_pnl":-63.2}]},
  "available_equity_margin":99725.05000000002,"open_positions":1,"pending_orders":2}"#;

const RULES: BudgetRules = BudgetRules {
    daily: 200,
    total: 1_000,
    long_term_percent: 60,
};

fn fake(body: &str) -> (TempDir, Kite) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kite");
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    (dir, Kite::new(path, Duration::from_secs(5)))
}

fn healthy(candles: &str) -> (TempDir, Kite) {
    fake(&format!(
        r#"case "$*" in
  "--json portfolio summary") cat <<'X'
{SUMMARY}
X
;;
  "--json gtt list") echo '[{{"status":"active"}},{{"status":"triggered"}}]' ;;
  "--json historical candles"*) {candles} ;;
  *) echo "unexpected: $*" >&2; exit 2 ;;
esac"#
    ))
}

fn now() -> DateTime<FixedOffset> {
    "2026-12-28T16:15:00+05:30".parse().unwrap()
}

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
}

fn settings(budget: Option<BudgetRules>) -> Config {
    let mut config = Config::default();
    config.budget = budget;
    config
}

#[test]
fn daily_summary_shows_portfolio_and_budget() {
    // 25 December is a holiday and 26-27 a weekend, so only two days count.
    let (_dir, kite) = healthy(
        r#"echo '{"candles":[["2026-12-24T00:00:00+0530",1,1,1,1,0],["2026-12-28T00:00:00+0530",1,1,1,1,0]]}'"#,
    );
    let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
    ledger.start(day(24)).unwrap();
    report::daily(&kite, &mut ledger, &settings(Some(RULES)), now()).unwrap();
    let text = report::daily(&kite, &mut ledger, &settings(Some(RULES)), now()).unwrap();
    for want in [
        "Mon 28 Dec 2026, 16:15 IST",
        "Holdings: ₹3,65,502.15",
        "Total P&L: +₹1,91,512.65",
        "Latest day: +₹537.40",
        "Available margin: ₹99,725.05",
        "Pending orders: 2",
        "Active GTTs: 1",
        "BSE:SBIN: -₹63.20",
        "₹400.00 of ₹1,000.00 (2 trading days)",
        "1 holding(s) could not be valued",
    ] {
        assert!(text.contains(want), "missing {want:?} in:\n{text}");
    }
}

#[test]
fn without_budget_settings_the_summary_leaves_it_out() {
    let (_dir, kite) = healthy("exit 1");
    let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
    let text = report::daily(&kite, &mut ledger, &settings(None), now()).unwrap();
    assert!(text.contains("Holdings:") && !text.to_lowercase().contains("budget"));
}

#[test]
fn a_candle_failure_is_reported_and_adds_no_budget() {
    let (_dir, kite) = healthy(
        r#"echo '{"ok":false,"error":{"type":"NetworkException","message":"down"}}'; exit 1"#,
    );
    let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
    ledger.start(day(24)).unwrap();
    let text = report::daily(&kite, &mut ledger, &settings(Some(RULES)), now()).unwrap();
    assert!(text.contains("Budget not updated: Kite returned NetworkException"));
    assert_eq!(ledger.budget().unwrap().unwrap().days, 0);
}

#[test]
fn both_missing_and_expired_logins_are_recognised() {
    for (kind, message) in [
        ("MissingSession", "not logged in; run `kite auth login`"),
        ("Error", "session expired; run `kite auth login`"),
        ("TokenException", "bad token"),
    ] {
        let (_dir, kite) = fake(&format!(
            "echo '{{\"ok\":false,\"error\":{{\"type\":\"{kind}\",\"message\":\"{message}\"}}}}'; exit 1"
        ));
        assert!(matches!(kite.check_session(), Err(KiteError::NotLoggedIn)));
    }
}

#[test]
fn bad_output_timeouts_and_a_missing_program_are_errors() {
    let (_dir, kite) = fake("echo not-json");
    assert!(matches!(
        kite.portfolio_summary(),
        Err(KiteError::BadOutput(_))
    ));
    let (_dir, kite) = fake("echo '{}'");
    assert!(matches!(
        kite.portfolio_summary(),
        Err(KiteError::BadOutput(_))
    ));

    let (dir, _) = fake("exec sleep 30");
    let slow = Kite::new(dir.path().join("kite"), Duration::from_millis(300));
    assert!(matches!(slow.check_session(), Err(KiteError::Timeout(_))));

    let gone = Kite::new(dir.path().join("nope"), Duration::from_secs(1));
    assert!(matches!(
        gone.check_session(),
        Err(KiteError::NotInstalled(_))
    ));
}

/// Answers one request per reply and returns the requests it received.
fn telegram(replies: Vec<&'static str>) -> (String, thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let mut seen = Vec::new();
        for reply in replies {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_millis(300)))
                .unwrap();
            let (mut request, mut buf) = (Vec::new(), [0; 4096]);
            while let Ok(n) = stream.read(&mut buf) {
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buf[..n]);
            }
            seen.push(String::from_utf8(request).unwrap());
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
        }
        seen
    });
    (base, handle)
}

#[test]
fn only_the_right_code_in_a_private_chat_links() {
    let (base, server) = telegram(vec![
        r#"{"ok":true,"result":[
            {"update_id":7,"message":{"text":"00000000","chat":{"id":1,"type":"private"}}},
            {"update_id":8,"message":{"text":"12345678","chat":{"id":2,"type":"group"}}}]}"#,
        r#"{"ok":true,"result":[
            {"update_id":9,"message":{"text":"12345678","chat":{"id":3,"type":"private"}}}]}"#,
    ]);
    let bot = Bot::new(&base, "T:1");
    assert_eq!(
        bot.wait_for_code("12345678", Duration::from_secs(20))
            .unwrap(),
        3
    );
    let requests = server.join().unwrap();
    assert!(requests[1].contains(r#""offset": 9"#), "{}", requests[1]);
}

#[test]
fn telegram_errors_never_show_the_token() {
    let (base, server) = telegram(vec![r#"{"ok":false,"description":"chat not found"}"#]);
    let error = Bot::new(&base, "SECRET").send(5, "hi").unwrap_err();
    assert!(format!("{error:?}").contains("chat not found"));
    server.join().unwrap();

    let error = Bot::new("http://127.0.0.1:1", "SECRET")
        .send(5, "hi")
        .unwrap_err();
    assert!(!format!("{error:?}").contains("SECRET"), "{error:?}");
}

#[test]
fn reads_instruments_and_prices_and_refuses_bad_ones() {
    let (_dir, kite) = fake(
        r#"case "$*" in
  "--json market instruments --limit 0") echo '{"records":[
    {"exchange":"NSE","segment":"NSE","tradingsymbol":"INFY","instrument_token":408065},
    {"exchange":"NSE","segment":"INDICES","tradingsymbol":"NIFTY 50","instrument_token":256265},
    {"exchange":"BSE","segment":"BSE","tradingsymbol":"INFY","instrument_token":1}]}' ;;
  *"--instrument-token 408065 --interval day --from 2026-12-24 00:00:00 --to 2026-12-28 23:59:59")
    echo '{"candles":[["2026-12-23T00:00:00+0530",0,0,0,0,5],["2026-12-24T00:00:00+0530",10,12.5,9,11,100]]}' ;;
  *) echo '{"candles":[["2026-12-24T00:00:00+0530",10,9,8,11,100]]}' ;;
esac"#,
    );
    let tokens = kite.nse_instruments().unwrap();
    assert_eq!(tokens.len(), 1);
    let bars = kite.daily_bars(tokens["INFY"], day(24), day(28)).unwrap();
    assert_eq!((bars.len(), bars[0].date, bars[0].high), (1, day(24), 12.5));
    // Only a day with no price at all is skipped.
    // The close is above the high, which is impossible.
    assert!(matches!(
        kite.daily_bars(1, day(24), day(28)),
        Err(KiteError::BadOutput(_))
    ));

    let mut prices = Prices::open(Path::new(":memory:")).unwrap();
    prices.save("INFY", &bars, day(28)).unwrap();
    prices.save("INFY", &bars, day(28)).unwrap();
    assert_eq!(prices.load().unwrap()["INFY"], bars);
}

#[test]
fn wealth_report_is_sent_once_a_month() {
    let (_dir, kite) = fake(
        r#"case "$*" in
  "--json market quote NSE:NIFTYBEES") echo '{"NSE:NIFTYBEES":{"last_price":270.5,"last_trade_time":"2026-12-28 15:29:59"}}' ;;
  "--json portfolio holdings") echo '[{"tradingsymbol":"AAA","instrument_token":1,"average_price":90,"last_price":100,"quantity":10,"t1_quantity":0,"collateral_quantity":0,"mtf":null}]' ;;
  *) echo "unexpected: $*" >&2; exit 2 ;;
esac"#,
    );
    let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
    let text = progress::run(&kite, &mut ledger, now()).unwrap();
    assert!(text.contains("Your shares: ₹1,000.00"), "{text}");
    assert!(text.contains("starting point"), "{text}");
    // The first month has nothing to compare with.
    assert!(
        progress::monthly(&kite, &mut ledger, now())
            .unwrap()
            .is_none()
    );
    let january = "2027-01-01T16:15:00+05:30".parse().unwrap();
    let text = progress::monthly(&kite, &mut ledger, january)
        .unwrap()
        .unwrap();
    assert!(text.contains("Since 28 Dec 2026"), "{text}");
    progress::mark_sent(&ledger, january).unwrap();
    assert!(
        progress::monthly(&kite, &mut ledger, january)
            .unwrap()
            .is_none()
    );
}
