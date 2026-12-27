//! The daily email and Claude, with a fake Kite, Claude Code and mail server.

use chrono::{DateTime, Days, FixedOffset, NaiveDate};
use munshi::{
    ai::{Access, Ai},
    closing::{self, Gold},
    digest,
    email::{self, Account},
    kite::{Kite, KiteError},
    news::{Section, Story},
};
use serde_json::json;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    thread,
    time::Duration,
};
use tempfile::TempDir;

fn script(body: &str) -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("program");
    fs::write(&path, format!("#!/bin/sh\ndir=$(dirname \"$0\")\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    (dir, path)
}

fn day(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

fn time(s: &str) -> DateTime<FixedOffset> {
    s.parse().unwrap()
}

/// A Claude that notes how it was called and gives `answer`.
fn claude(answer: &serde_json::Value, order: &[Access], key: Option<&str>) -> (TempDir, Ai) {
    let (dir, bin) = script(
        r#"echo "${ANTHROPIC_API_KEY:-none}" >> "$dir/keys"
printf '%s\n' "$@" > "$dir/args"
cat > "$dir/input"
[ -f "$dir/fail-${ANTHROPIC_API_KEY:-none}" ] && { echo '{"is_error":true,"result":"limit reached"}'; exit 1; }
cat "$dir/answer""#,
    );
    let reply = json!({"is_error": false, "structured_output": answer});
    fs::write(dir.path().join("answer"), reply.to_string()).unwrap();
    let ai = Ai {
        bin,
        order: order.to_vec(),
        key: key.map(str::to_owned),
        timeout: Duration::from_secs(5),
    };
    (dir, ai)
}

/// Items 0 to 7 are market news, 8 to 15 AI news, 16 to 23 world
/// news and 24 to 35 security news.
fn news() -> Vec<Section> {
    [
        ("market news", 5, 0..8),
        ("AI news", 5, 8..16),
        ("world news", 5, 16..24),
        ("security news", 10, 24..36),
    ]
    .into_iter()
    .map(|(title, top, numbers)| Section {
        title,
        top,
        stories: stories(numbers),
        failed: vec![],
    })
    .collect()
}

fn stories(numbers: std::ops::Range<usize>) -> Vec<Story> {
    numbers
        .map(|n| Story {
            source: format!("Paper {}", n % 3),
            title: format!("Story{n} <b>falls {n}5%"),
            link: format!("https://news/{n}?a=1&b=2"),
            about: "RBI held rates".into(),
            time: time("2026-12-28T17:00:00+05:30"),
        })
        .collect()
}

fn figures() -> Result<digest::Figures, String> {
    Ok(digest::Figures {
        day: day("2026-12-28"),
        moves: vec![digest::Move {
            name: "NIFTY 50",
            close: 25_040.1,
            points: -304.2,
            percent: -1.2,
        }],
        trend: None,
        missing: vec![],
        from_kite: true,
    })
}

fn gold() -> Result<Gold, String> {
    Ok(Gold {
        day: day("2026-12-28"),
        evening: true,
        k24: 125_452,
        k22: 114_914,
        before: Some((124_076, 113_654)),
    })
}

fn picks(market: &[usize], ai: &[usize], world: &[usize]) -> serde_json::Value {
    let list = |numbers: &[usize]| -> Vec<_> {
        numbers
            .iter()
            .map(|n| json!({"number": n, "why": format!("It fell {n}5%.")}))
            .collect()
    };
    json!({
        "summary": "The Nifty 50 fell 1.20%.",
        "market": list(market), "ai": list(ai), "world": list(world), "security": []
    })
}

#[test]
fn the_subscription_comes_first_and_the_key_second() {
    let schema = json!({});
    let both = [Access::Subscription, Access::Key];
    let (dir, ai) = claude(&json!({"ok": 1}), &both, Some("sk-ant-test"));
    let keys = || fs::read_to_string(dir.path().join("keys")).unwrap();
    let args = || fs::read_to_string(dir.path().join("args")).unwrap();
    assert_eq!(ai.ask("a", "hello", &schema).unwrap(), json!({"ok": 1}));
    assert_eq!(
        keys(),
        "none\n",
        "the key is not touched when the plan works"
    );
    assert!(args().contains("--tools\n\n"), "no tools: {}", args());
    assert!(!args().contains("--max-budget-usd"));
    assert_eq!(
        fs::read_to_string(dir.path().join("input")).unwrap(),
        "hello"
    );

    fs::write(dir.path().join("fail-none"), "").unwrap();
    ai.ask("a", "hello", &schema).unwrap();
    assert_eq!(keys(), "none\nnone\nsk-ant-test\n");
    assert!(args().contains("--max-budget-usd\n0.25"));
    assert!(!args().contains("sk-ant"), "the key is never an argument");

    fs::write(dir.path().join("fail-sk-ant-test"), "").unwrap();
    let error = ai.ask("a", "b", &schema).unwrap_err().to_string();
    assert!(
        error.contains("Subscription: Claude reported: limit reached; Key:"),
        "{error}"
    );
    assert!(!error.contains("sk-ant"), "{error}");
}

#[test]
fn a_missing_key_slow_or_odd_claude_is_an_error() {
    let (_dir, ai) = claude(&json!({}), &[Access::Key], None);
    assert!(
        ai.ask("a", "b", &json!({}))
            .unwrap_err()
            .to_string()
            .contains("munshi ai key")
    );
    for body in [
        "sleep 5",
        "echo hi",
        "echo '{}'",
        r#"echo '{"is_error":false}'"#,
    ] {
        let (_dir, bin) = script(body);
        let ai = Ai {
            bin,
            order: vec![Access::Subscription],
            key: None,
            timeout: Duration::from_millis(700),
        };
        assert!(ai.ask("a", "b", &json!({})).is_err(), "{body}");
    }
}

#[test]
fn claude_chooses_but_cannot_invent_stories_or_numbers() {
    // Repeated, unknown and other parts' items are skipped. Short parts are filled.
    let mut answer = picks(&[7, 2, 2, 99, 9, 4, 1, 0, 3], &[15, 3, 14], &[]);
    answer["market"][1]["why"] = json!("It fell 26%.");
    answer["security"] = json!([{"number": 35, "why": "It fell 355%."}, {"number": 1, "why": ""}]);
    let (_dir, ai) = claude(&answer, &[Access::Subscription], None);
    let d = day("2026-12-28");
    let mail = digest::write(&figures(), &gold(), &news(), Some(&ai), d);
    assert_eq!(mail.subject, "Indian market, 28 Dec 2026: Nifty 50 -1.20%");
    let has = |s: &str| assert!(mail.text.contains(s), "{s} missing from {}", mail.text);
    let (market, rest) = mail.text.split_once("Top 5 AI news").unwrap();
    let (ai_news, rest) = rest.split_once("Top 5 world news").unwrap();
    let (world, security) = rest.split_once("Top 10 security news").unwrap();
    let titles = |part: &str| -> Vec<String> {
        let words = part.split_whitespace();
        words
            .filter(|w| w.starts_with("Story"))
            .map(|w| w["Story".len()..].to_owned())
            .collect()
    };
    assert_eq!(titles(market), ["7", "2", "4", "1", "0"]);
    assert_eq!(titles(ai_news)[..2], ["15", "14"]);
    assert_eq!((titles(ai_news).len(), titles(world).len()), (5, 5));
    assert_eq!(titles(security)[0], "35");
    assert_eq!(titles(security).len(), 10);
    has("It fell 355%.");
    assert!(!mail.text.contains("26%"));
    has("The Nifty 50 fell 1.20%.");
    has("It fell 75%.");
    has("Nifty 50 close: 25,040.10 (-304.20 points, -1.20%)");
    has("Gold 24K, 10 grams: ₹1,25,452 (+₹1,376, +1.11%)");
    has("Gold 22K, 10 grams: ₹1,14,914 (+₹1,260, +1.11%)");
    has("IBJA evening rate on 28 Dec 2026");
    assert!(mail.html.contains("Story7 &lt;b&gt;falls") && !mail.html.contains("<b>falls"));
    assert!(mail.html.contains("https://news/7?a=1&amp;b=2"));

    // A made-up number removes the summary, even if an item has that number.
    let mut news = news();
    news[2].stories[7].title = "Quiet day".into();
    let mut answer = picks(&[0, 1, 2, 3, 4], &[8], &[16]);
    answer["summary"] = json!("It fell 23%.");
    let (_dir, ai) = claude(&answer, &[Access::Subscription], None);
    let mail = digest::write(&figures(), &gold(), &news, Some(&ai), d);
    assert!(!mail.text.contains("It fell 23%") && mail.text.contains("5. Story4"));
}

#[test]
fn the_same_event_appears_only_once() {
    let mut news = news();
    news[2].stories[0].title = "Oil jumps after new US sanctions on Iran".into();
    news[0].stories[3].title = "Oil jumps after new US sanctions on Iran today".into();
    let answer = picks(&[3, 0, 1, 2, 4], &[8, 9, 10, 11, 12], &[16, 17, 18, 19, 20]);
    let (_dir, ai) = claude(&answer, &[Access::Subscription], None);
    for ai in [Some(&ai), None] {
        let mail = digest::write(&figures(), &gold(), &news, ai, day("2026-12-28"));
        assert_eq!(mail.text.matches("Oil jumps").count(), 1, "{}", mail.text);
        assert!(mail.text.contains("Top 5 world news"));
    }
}

#[test]
fn the_email_is_complete_without_claude_or_prices() {
    let (_dir, ai) = claude(&json!({"summary": 1}), &[Access::Subscription], None);
    let d = day("2026-12-28");
    let mut news = news();
    news[0].failed.push("Mint".into());
    news[1].stories.clear();
    let mail = digest::write(
        &Err("Kite was not logged in today.".into()),
        &Err("IBJA's page could not be read.".into()),
        &news,
        Some(&ai),
        d,
    );
    assert_eq!(mail.subject, "Indian market news, 28 Dec 2026");
    for part in [
        "No index figures: Kite was not logged in today.",
        "No gold rate: IBJA's page could not be read.",
        "Claude was not available",
        "5. Story4",
        "No AI news today",
        "Top 5 world news",
        "Top 10 security news",
        "Could not read: Mint.",
        "not advice",
    ] {
        assert!(
            mail.text.contains(part),
            "{part} missing from {}",
            mail.text
        );
    }
    let next = day("2026-12-29");
    let holiday = digest::write(&figures(), &gold(), &news, None, next);
    assert!(holiday.subject.contains("closed today"));
    assert!(holiday.text.contains("figures are from 28 Dec 2026."));
    // NSE publishes late, so an old file does not mean the market was closed.
    let mut late = figures().unwrap();
    late.from_kite = false;
    let mail = digest::write(&Ok(late), &gold(), &news, None, next);
    assert_eq!(mail.subject, "Indian market news, 29 Dec 2026");
    assert!(mail.text.contains("NSE has published, from 28 Dec 2026."));
    assert!(!mail.text.contains("Long-term direction"));
}

#[test]
fn gold_uses_the_latest_rate_and_refuses_odd_ones() {
    let row = |time: &str, date: &str, k24: i64, k22: i64| {
        format!(
            "<tr> <td data-label=\"{time}\"><strong>{date}</strong></td> \
             <td class=\"x\" data-label=\"Gold 999\">{k24}</td> <td data-label=\"Gold 995\">1</td> \
             <td data-label=\"Gold 916\">{k22}</td></tr>"
        )
    };
    let page = [
        row("AM", "24/12/2026", 125_720, 115_160),
        row("AM", "23/12/2026", 123_685, 113_295),
        row("PM", "24/12/2026", 125_452, 114_914),
        row("PM", "23/12/2026", 124_076, 113_654),
    ]
    .concat();
    let g = closing::parse_gold(&page, day("2026-12-26")).unwrap();
    assert_eq!((g.day, g.evening), (day("2026-12-24"), true));
    assert_eq!((g.k24, g.k22), (125_452, 114_914));
    assert_eq!(g.before, Some((124_076, 113_654)));

    // Before the evening rate is out, morning is compared with morning.
    let page = page.replace("PM\"><strong>24", "PM\"><strong>14");
    let g = closing::parse_gold(&page, day("2026-12-24")).unwrap();
    assert_eq!((g.evening, g.k24), (false, 125_720));
    assert_eq!(g.before, Some((123_685, 113_295)));

    let odd = row("PM", "24/12/2026", 125_452, 14_914);
    for page in ["<html>sorry</html>", &odd] {
        assert!(closing::parse_gold(page, day("2026-12-24")).is_err());
    }
}

#[test]
fn reads_the_official_nse_close_of_the_right_day() {
    let file = "Index Name,Index Date,Open Index Value,High Index Value,Low Index Value,\
        Closing Index Value,Points Change,Change(%),Volume\n\
        Nifty 50,24-12-2026,25490.45,25496.25,25253,25280.4,-245.6,-.96,201792784\n\
        NIFTY Midcap 100,24-12-2026,1,1,1,100,.5,.5,-\n\
        Nifty Bank,23-12-2026,1,1,1,100,1,1,-\n";
    let f = closing::parse_official(file, day("2026-12-24")).unwrap();
    assert_eq!((f.day, f.from_kite), (day("2026-12-24"), false));
    assert_eq!((f.moves[0].close, f.moves[0].points), (25_280.4, -245.6));
    assert_eq!(format!("{:.2}", f.moves[0].percent), "-0.96");
    assert_eq!((f.moves[1].name, f.moves.len()), ("Midcap 100", 2));
    assert!(f.missing.contains(&"SENSEX") && f.missing.contains(&"Bank Nifty"));
    assert!(closing::parse_official(file, day("2026-12-23")).is_err());
    assert!(closing::parse_official("", day("2026-12-24")).is_err());
}

#[test]
fn figures_compare_the_last_two_closes_of_the_same_day() {
    let last = day("2026-12-28");
    let bars = |count: u64, end: NaiveDate| {
        let rows: Vec<String> = (0..count)
            .rev()
            .map(|n| {
                let c = 1000 - n * 2;
                format!(
                    r#"["{}T00:00:00+0530",{c},{c},{c},{c},0]"#,
                    end - Days::new(n)
                )
            })
            .collect();
        format!(r#"{{"candles":[{}]}}"#, rows.join(","))
    };
    let (dir, path) = script(
        r#"case "$5" in 256265) cat "$dir/nifty";; 261129) cat "$dir/old";; 265) exit 3;; *) cat "$dir/other";; esac"#,
    );
    fs::write(dir.path().join("nifty"), bars(260, last)).unwrap();
    fs::write(dir.path().join("other"), bars(5, last)).unwrap();
    fs::write(dir.path().join("old"), bars(5, last - Days::new(1))).unwrap();
    let kite = Kite::new(path, Duration::from_secs(5));
    let f = digest::figures(&kite, last).unwrap();
    assert_eq!((f.day, f.moves.len()), (last, 11));
    assert_eq!((f.moves[0].close, f.moves[0].points), (1000.0, 2.0));
    assert!((f.moves[0].percent - 2.0 / 998.0 * 100.0).abs() < 1e-9);
    assert_eq!(f.missing, ["SENSEX", "Realty"]);
    assert_eq!(f.trend, Some(munshi::strategy::Market::Up));

    let (_dir, path) =
        script(r#"echo '{"error":{"type":"MissingSession","message":"x"}}'; exit 1"#);
    let kite = Kite::new(path, Duration::from_secs(5));
    assert!(matches!(
        digest::figures(&kite, last),
        Err(KiteError::NotLoggedIn)
    ));
}

#[test]
fn a_late_run_still_reports_the_day_before() {
    for (now, want) in [
        ("2026-12-28T18:30:00+05:30", "2026-12-28"),
        ("2026-12-29T09:00:00+05:30", "2026-12-28"),
        ("2026-12-29T18:30:00+05:30", "2026-12-29"),
    ] {
        assert_eq!(digest::report_day(time(now)), day(want));
    }
}

#[test]
fn sends_text_and_html_with_the_app_password() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut out, _) = listener.accept().unwrap();
        let mut lines = BufReader::new(out.try_clone().unwrap()).lines();
        let mut seen = String::new();
        out.write_all(b"220 hi\r\n").unwrap();
        let mut in_message = false;
        while let Some(Ok(line)) = lines.next() {
            let reply: &[u8] = match line.as_str() {
                "." => {
                    in_message = false;
                    b"250 ok\r\n"
                }
                _ if in_message => b"",
                l if l.starts_with("EHLO") => b"250-me\r\n250 AUTH PLAIN\r\n",
                l if l.starts_with("AUTH") => b"235 ok\r\n",
                "DATA" => {
                    in_message = true;
                    b"354 go\r\n"
                }
                "QUIT" => b"221 bye\r\n",
                _ => b"250 ok\r\n",
            };
            seen.push_str(&line);
            seen.push('\n');
            out.write_all(reply).unwrap();
            if line == "QUIT" {
                break;
            }
        }
        seen
    });
    let account = Account {
        from: "me@example.com".into(),
        to: "you@example.com".into(),
        server: "127.0.0.1".into(),
        port,
        password: munshi::email::clean_password("abcd efgh\n"),
    };
    account
        .send("Hello", "plain part", "<p>html part</p>")
        .unwrap();
    let seen = server.join().unwrap();
    // base64 of \0me@example.com\0abcdefgh
    assert!(
        seen.contains("AUTH PLAIN AG1lQGV4YW1wbGUuY29tAGFiY2RlZmdo"),
        "{seen}"
    );
    for part in [
        "RCPT TO:<you@example.com>",
        "Subject: Hello",
        "plain part",
        "html part",
    ] {
        assert!(seen.contains(part), "{part} missing from {seen}");
    }
}

#[test]
fn reads_the_account_from_env_text_without_revealing_it() {
    let good = "# mail\nSMTP_HOST=\"smtp.example.com\"\nSMTP_PORT='587'\nSMTP_USER=me@example.com\n\
        SMTP_PASSWORD=\"abcd efgh\"\nDIGEST_TO_EMAIL=you@example.com\nSMTP_USE_TLS=true\n";
    let account = Account::from_env(good).unwrap();
    assert_eq!(account.server, "smtp.example.com");
    assert_eq!(account.port, 587);
    assert_eq!(account.from, "me@example.com");
    assert_eq!(account.to, "you@example.com");
    assert_eq!(account.password, "abcdefgh");

    for (old, new, name) in [
        ("'587'", "25", "SMTP_PORT"),
        ("TLS=true", "TLS=false", "SMTP_USE_TLS"),
        ("me@example.com", "me", "SMTP_USER"),
        ("you@example.com", "", "DIGEST_TO_EMAIL"),
        ("SMTP_HOST", "SMTP_HOTS", "SMTP_HOST"),
    ] {
        let error = Account::from_env(&good.replace(old, new)).err().unwrap();
        let error = format!("{error:#}");
        assert!(error.contains(name), "{error}");
        assert!(!error.contains("abcd"), "{error}");
    }

    let on = |text| email::env_switch(text, "SEND_DAILY_EMAIL");
    assert!(on("").unwrap());
    assert!(!on("SEND_DAILY_EMAIL=\"false\"").unwrap());
    assert!(on("SEND_DAILY_EMAIL=maybe").is_err());
}
