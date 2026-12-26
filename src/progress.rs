//! The wealth report: how your shares have grown, next to the index ETF.
//!
//! Munshi saves a snapshot of your holdings. Growth between two snapshots is
//! the price change of the shares held at the first one, so adding or taking
//! out money is not mistaken for profit or loss.

use crate::{
    ai::Ai, config::Config, kite::Kite, ledger::Ledger, prices::BENCHMARK, report::rupees,
    weekly::money,
};
use anyhow::Result;
use chrono::{DateTime, Datelike, FixedOffset, NaiveDate};
use rust_decimal::{Decimal, prelude::FromPrimitive};
use std::{collections::BTreeMap, fmt::Write};

/// The same size limit RISK.md sets for one position.
const LARGE_PERCENT: f64 = 10.0;
const SENT: &str = "progress_sent";

#[derive(Debug, Clone, Copy, PartialEq)]
struct Held {
    quantity: i64,
    price: f64,
    /// What Kite says the shares cost.
    cost: f64,
}

impl Held {
    fn value(&self) -> f64 {
        self.quantity as f64 * self.price
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Snapshot {
    day: NaiveDate,
    index: f64,
    shares: BTreeMap<String, Held>,
}

impl Snapshot {
    fn value(&self) -> f64 {
        self.shares.values().map(Held::value).sum()
    }
}

/// What the shares held at `before` were worth at `after`.
fn carried(before: &Snapshot, after: &Snapshot, odd: &mut Vec<String>) -> f64 {
    let mut total = 0.0;
    for (symbol, b) in &before.shares {
        let Some(a) = after.shares.get(symbol) else {
            // Sold since then. The sale price is unknown, so assume no change.
            total += b.value();
            continue;
        };
        // A split or bonus changes the quantity but not the total cost.
        let split = a.quantity != b.quantity && (a.cost - b.cost).abs() <= b.cost * 0.005;
        let now = if split {
            a.value()
        } else {
            b.quantity as f64 * a.price
        };
        if !(0.8..=1.25).contains(&(now / b.value())) {
            odd.push(format!("{symbol} by {}", after.day));
        }
        total += now;
    }
    total
}

impl Ledger {
    fn save_snapshot(&mut self, s: &Snapshot) -> Result<()> {
        let day = s.day.to_string();
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM snapshot_shares WHERE day = ?1", [&day])?;
        tx.execute(
            "INSERT OR REPLACE INTO snapshots (day, index_price) VALUES (?1, ?2)",
            (&day, s.index),
        )?;
        for (symbol, h) in &s.shares {
            tx.execute(
                "INSERT INTO snapshot_shares (day, symbol, quantity, price, cost)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                (&day, symbol, h.quantity, h.price, h.cost),
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Every snapshot, oldest first.
    fn snapshots(&self) -> Result<Vec<Snapshot>> {
        let mut days = self
            .db
            .prepare("SELECT day, index_price FROM snapshots ORDER BY day")?;
        let mut shares = self
            .db
            .prepare("SELECT symbol, quantity, price, cost FROM snapshot_shares WHERE day = ?1")?;
        let rows = days
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(day, index)| {
                let held = shares
                    .query_map([&day], |r| {
                        let held = Held {
                            quantity: r.get(1)?,
                            price: r.get(2)?,
                            cost: r.get(3)?,
                        };
                        Ok((r.get(0)?, held))
                    })?
                    .collect::<rusqlite::Result<_>>()?;
                Ok(Snapshot {
                    day: day.parse()?,
                    index,
                    shares: held,
                })
            })
            .collect()
    }
}

/// Saves today's snapshot and writes the report.
pub fn run(kite: &Kite, ledger: &mut Ledger, now: DateTime<FixedOffset>) -> Result<String> {
    let index = kite.quote(BENCHMARK)?.price;
    let shares = kite
        .holdings()?
        .into_iter()
        .filter(|h| h.quantity() > 0 && h.last_price > 0.0)
        .map(|h| {
            let held = Held {
                quantity: h.quantity(),
                price: h.last_price,
                cost: h.average_price * h.quantity() as f64,
            };
            (h.tradingsymbol, held)
        })
        .collect();
    ledger.save_snapshot(&Snapshot {
        day: now.date_naive(),
        index: index as f64 / 100.0,
        shares,
    })?;
    let mut text = render(&ledger.snapshots()?);
    for p in ledger.practice_holdings()? {
        let price = if p.symbol == BENCHMARK {
            index
        } else {
            kite.quote(&p.symbol)?.price
        };
        let _ = write!(
            text,
            "\n\nPractice purchases: {} × {}\n  Cost {}, now {}",
            p.units,
            p.symbol,
            money(p.cost),
            money(p.units * price)
        );
    }
    Ok(text)
}

/// Saves a snapshot, and returns the report if this month's is due.
pub fn monthly(
    kite: &Kite,
    ledger: &mut Ledger,
    now: DateTime<FixedOffset>,
) -> Result<Option<String>> {
    let text = run(kite, ledger, now)?;
    let month = |d: NaiveDate| (d.year(), d.month());
    let today = now.date_naive();
    let has_history = ledger
        .snapshots()?
        .first()
        .is_some_and(|s| month(s.day) < month(today));
    let sent = ledger.setting(SENT)? == Some(month_key(today));
    Ok((has_history && !sent).then_some(text))
}

pub fn mark_sent(ledger: &Ledger, now: DateTime<FixedOffset>) -> Result<()> {
    ledger.set_setting(SENT, &month_key(now.date_naive()))
}

fn month_key(day: NaiveDate) -> String {
    day.format("%Y-%m").to_string()
}

fn amount(v: f64) -> String {
    rupees(Decimal::from_f64(v).unwrap_or_default())
}

fn signed(v: f64) -> String {
    let sign = if v >= 0.005 { "+" } else { "" };
    format!("{sign}{}", amount(v))
}

/// Growth and profit of the shares since the first snapshot, without counting
/// money added or taken out.
fn measure(history: &[Snapshot], odd: &mut Vec<String>) -> (f64, f64) {
    let (mut growth, mut profit) = (1.0, 0.0);
    for pair in history.windows(2) {
        let start = pair[0].value();
        if start > 0.0 {
            let end = carried(&pair[0], &pair[1], odd);
            growth *= end / start;
            profit += end - start;
        }
    }
    (growth, profit)
}

const INSTRUCTIONS: &str = "Explain these investment results to a beginner in simple words, in at \
most 5 short sentences. Compare them with the index ETF. If there are few finished trades, say that \
it is too early to judge the rule. Write numbers as digits, exactly as given, and never calculate \
or add a number. Never say what to buy or sell, how much to invest or what will happen next.";

/// Percentages only: no rupee amounts and no names of shares.
fn facts(ledger: &Ledger, config: &Config) -> Result<Option<String>> {
    let history = ledger.snapshots()?;
    let (Some(first), Some(last)) = (history.first(), history.last()) else {
        return Ok(None);
    };
    let (growth, _) = measure(&history, &mut Vec::new());
    let mut s = format!(
        "Period: {} to {}\nOwn shares: {:+.1}%\nIndex ETF: {:+.1}%\n",
        first.day.format("%-d %b %Y"),
        last.day.format("%-d %b %Y"),
        (growth - 1.0) * 100.0,
        (last.index / first.index - 1.0) * 100.0,
    );
    let days = ledger.swing_days()?;
    if let (Some((pot, _)), Some(start), Some(end)) =
        (crate::swing::account(config), days.first(), days.last())
    {
        let sales = ledger.sales()?;
        let _ = write!(
            s,
            "Swing practice with simulated money, {} to {}: {:+.1}%\nIndex ETF in that time: \
             {:+.1}%\nFinished swing trades: {}, of which {} made a profit\n",
            start.day.format("%-d %b %Y"),
            end.day.format("%-d %b %Y"),
            end.profit as f64 / pot as f64 * 100.0,
            (end.index_close / start.index_close - 1.0) * 100.0,
            sales.len(),
            sales.iter().filter(|x| x.profit > 0).count(),
        );
    }
    Ok(Some(s))
}

/// Claude's explanation of the monthly report, or `None` with nothing to say.
pub fn explain(ledger: &Ledger, config: &Config, ai: &Ai) -> Result<Option<String>> {
    let Some(facts) = facts(ledger, config)? else {
        return Ok(None);
    };
    let schema = serde_json::json!({
        "type": "object", "additionalProperties": false, "required": ["explanation"],
        "properties": {"explanation": {"type": "string"}}
    });
    let answer = ai.ask(INSTRUCTIONS, &facts, &schema)?;
    let text = answer["explanation"].as_str().unwrap_or_default().trim();
    anyhow::ensure!(!text.is_empty(), "the explanation was empty");
    anyhow::ensure!(
        crate::ai::only_known_numbers(text, &facts),
        "the explanation had a number that is not in the report"
    );
    Ok(Some(format!(
        "In simple words (written by Claude, which can be wrong)\n\n{text}"
    )))
}

fn render(history: &[Snapshot]) -> String {
    let (Some(first), Some(last)) = (history.first(), history.last()) else {
        return "No holdings saved yet.".into();
    };
    let value = last.value();
    let cost: f64 = last.shares.values().map(|h| h.cost).sum();
    let mut s = format!(
        "Wealth report, {}\n\nYour shares: {}\nThey cost: {}\nProfit on them: {}\n",
        last.day.format("%-d %b %Y"),
        amount(value),
        amount(cost),
        signed(value - cost)
    );
    let mut odd = Vec::new();
    if history.len() < 2 {
        s.push_str("\nThis is the starting point. Growth is measured from today.\n");
    } else {
        let (growth, profit) = measure(history, &mut odd);
        let index = last.index / first.index;
        let _ = write!(
            s,
            "\nSince {}\n  Money added or taken out: {}\n  Profit or loss: {}\n  \
             Your shares: {:+.1}%\n  Index ETF: {:+.1}%\n",
            first.day.format("%-d %b %Y"),
            signed(value - first.value() - profit),
            signed(profit),
            (growth - 1.0) * 100.0,
            (index - 1.0) * 100.0,
        );
    }
    let mut large: Vec<_> = last
        .shares
        .iter()
        .map(|(symbol, h)| (symbol, h.value() / value * 100.0))
        .filter(|(_, percent)| *percent > LARGE_PERCENT)
        .collect();
    large.sort_by(|a, b| b.1.total_cmp(&a.1));
    if !large.is_empty() {
        let _ = write!(s, "\nMore than {LARGE_PERCENT}% in one holding\n");
        for (symbol, percent) in large {
            let _ = writeln!(s, "  {symbol}: {percent:.1}%");
        }
    }
    if !odd.is_empty() {
        let _ = write!(
            s,
            "\nCheck these large price changes, which can be a demerger: {}\n",
            odd.join(", ")
        );
    }
    s.push_str("\nDividends, charges and tax are not included.");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn snapshot(day: &str, index: f64, shares: &[(&str, i64, f64, f64)]) -> Snapshot {
        Snapshot {
            day: day.parse().unwrap(),
            index,
            shares: shares
                .iter()
                .map(|&(s, quantity, price, cost)| {
                    let held = Held {
                        quantity,
                        price,
                        cost,
                    };
                    (s.to_owned(), held)
                })
                .collect(),
        }
    }

    fn has(text: &str, wanted: &[&str]) {
        for w in wanted {
            assert!(text.contains(w), "missing {w:?} in:\n{text}");
        }
    }

    #[test]
    fn claude_sees_only_percentages_and_cannot_add_numbers() {
        use std::{fs, os::unix::fs::PermissionsExt, time::Duration};
        let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
        for s in [
            snapshot("2026-12-28", 200.0, &[("SECRETCO", 10, 100.0, 900.0)]),
            snapshot("2027-01-29", 210.0, &[("SECRETCO", 20, 110.0, 2_000.0)]),
        ] {
            ledger.save_snapshot(&s).unwrap();
        }
        let config = Config::default();
        let facts = facts(&ledger, &config).unwrap().unwrap();
        has(&facts, &["Own shares: +10.0%", "Index ETF: +5.0%"]);
        assert!(
            !facts.contains('₹') && !facts.contains("SECRETCO"),
            "{facts}"
        );

        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("claude");
        let says = |text: &str| {
            let reply = serde_json::json!({
                "is_error": false, "structured_output": {"explanation": text}
            });
            fs::write(&bin, format!("#!/bin/sh\ncat <<'X'\n{reply}\nX\n")).unwrap();
            fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
            let ai = Ai {
                bin: bin.clone(),
                order: vec![crate::ai::Access::Subscription],
                key: None,
                timeout: Duration::from_secs(5),
            };
            explain(&ledger, &config, &ai)
        };
        let good = says("Your shares rose 10%, and the ETF rose 5%.").unwrap();
        has(&good.unwrap(), &["written by Claude", "rose 10%"]);
        assert!(says("You are 7% ahead.").is_err());
        assert!(says(" ").is_err());
    }

    #[test]
    fn added_money_is_not_profit() {
        // 10 shares go from 100 to 110, then 10 more are bought at 110.
        let text = render(&[
            snapshot("2026-12-28", 200.0, &[("AAA", 10, 100.0, 900.0)]),
            snapshot("2026-12-29", 210.0, &[("AAA", 20, 110.0, 2_000.0)]),
        ]);
        has(
            &text,
            &[
                "Your shares: ₹2,200.00",
                "Profit on them: +₹200.00",
                "Money added or taken out: +₹1,100.00",
                "Profit or loss: +₹100.00",
                "Your shares: +10.0%",
                "Index ETF: +5.0%",
                "AAA: 100.0%",
            ],
        );
    }

    #[test]
    fn a_sale_is_not_a_loss_and_a_split_is_not_a_crash() {
        let text = render(&[
            snapshot(
                "2026-12-28",
                200.0,
                &[("AAA", 10, 100.0, 900.0), ("BBB", 10, 100.0, 500.0)],
            ),
            // AAA splits 1 into 2 and rises 2%. BBB is sold.
            snapshot("2026-12-29", 200.0, &[("AAA", 20, 51.0, 900.0)]),
        ]);
        has(
            &text,
            &[
                "Money added or taken out: -₹1,000.00",
                "Profit or loss: +₹20.00",
                "Your shares: +1.0%",
            ],
        );
        assert!(!text.contains("Check these"), "{text}");
    }

    #[test]
    fn growth_is_chained_and_odd_moves_are_flagged() {
        let text = render(&[
            snapshot("2026-12-28", 100.0, &[("AAA", 10, 100.0, 1_000.0)]),
            snapshot("2026-12-29", 100.0, &[("AAA", 10, 110.0, 1_000.0)]),
            snapshot("2026-12-30", 100.0, &[("AAA", 10, 77.0, 1_000.0)]),
        ]);
        // 1.1 × 0.7 = 0.77
        has(&text, &["Your shares: -23.0%", "AAA by 2026-12-30"]);
    }

    #[test]
    fn snapshots_survive_saving_and_replace_the_same_day() {
        let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
        let old = snapshot("2026-12-28", 1.0, &[("OLD", 1, 1.0, 1.0)]);
        let new = snapshot("2026-12-28", 2.0, &[("AAA", 3, 4.5, 6.0)]);
        ledger.save_snapshot(&old).unwrap();
        ledger.save_snapshot(&new).unwrap();
        assert_eq!(ledger.snapshots().unwrap(), [new]);
    }
}
