//! The daily email and Claude, with a fake Kite, Claude Code and mail server.

use chrono::{DateTime, Days, FixedOffset, NaiveDate};
use munshi::{
    ai::{Access, Ai},
    digest,
    email::Account,
    kite::{Kite, KiteError},
    news::Story,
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

fn stories() -> Vec<Story> {
    (0..8)
        .map(|n| Story {
            source: format!("Paper {}", n % 3),
            title: format!("Story {n} <b>falls {n}5%"),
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
    })
}

fn picks(numbers: &[usize]) -> serde_json::Value {
    let list: Vec<_> = numbers
        .iter()
        .map(|n| json!({"number": n, "why": format!("It fell {n}5%.")}))
        .collect();
    json!({"summary": "The Nifty 50 fell 1.20%.", "stories": list})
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
    let mut answer = picks(&[7, 2, 2, 99, 4, 1, 0, 3]);
    answer["stories"][1]["why"] = json!("It fell 26%.");
    let (_dir, ai) = claude(&answer, &[Access::Subscription], None);
    let d = day("2026-12-28");
    let mail = digest::write(&figures(), &stories(), &[], Some(&ai), d);
    assert_eq!(mail.subject, "Indian market, 28 Dec 2026: Nifty 50 -1.20%");
    let place = |s: &str| {
        mail.text
            .find(s)
            .unwrap_or_else(|| panic!("{s}: {}", mail.text))
    };
    assert!(place("1. Story 7") < place("2. Story 2") && place("4. Story 1") < place("5. Story 0"));
    assert!(!mail.text.contains("Story 3") && !mail.text.contains("26%"));
    assert!(mail.text.contains("The Nifty 50 fell 1.20%.") && mail.text.contains("It fell 75%."));
    assert!(mail.text.contains("25,040.10 (-304.20 points, -1.20%)"));
    assert!(mail.html.contains("Story 7 &lt;b&gt;falls") && !mail.html.contains("<b>"));
    assert!(mail.html.contains("https://news/7?a=1&amp;b=2"));

    // A made-up number in the summary removes the summary.
    let mut answer = picks(&[0, 1, 2, 3, 4]);
    answer["summary"] = json!("It fell 9%.");
    let (_dir, ai) = claude(&answer, &[Access::Subscription], None);
    let mail = digest::write(&figures(), &stories(), &[], Some(&ai), d);
    assert!(!mail.text.contains("It fell 9%") && mail.text.contains("5. Story 4"));
}

#[test]
fn the_email_is_complete_without_claude_or_kite() {
    let (_dir, ai) = claude(&picks(&[1]), &[Access::Subscription], None);
    let d = day("2026-12-28");
    let reason = Err("Kite was not logged in today.".to_owned());
    let mail = digest::write(&reason, &stories(), &["Mint".into()], Some(&ai), d);
    assert_eq!(mail.subject, "Indian market news, 28 Dec 2026");
    for part in [
        "No market figures: Kite was not logged in today.",
        "Claude was not available",
        "5. Story 4",
        "Could not read: Mint.",
        "not advice",
    ] {
        assert!(
            mail.text.contains(part),
            "{part} missing from {}",
            mail.text
        );
    }
    let holiday = digest::write(&figures(), &stories(), &[], None, day("2026-12-29"));
    assert!(holiday.subject.contains("closed today"));
    assert!(holiday.text.contains("These figures are from 28 Dec 2026."));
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
