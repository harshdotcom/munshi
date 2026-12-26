use crate::{
    config::{BudgetRules, Config},
    kite::{Kite, KiteError, PortfolioSummary},
    ledger::{Budget, Ledger},
    weekly::money,
};
use anyhow::Result;
use chrono::{DateTime, FixedOffset, Utc};
use rust_decimal::{Decimal, RoundingStrategy};
use std::fmt::Write;

pub const LOGIN_MESSAGE: &str = "Kite login needed. On your Mac, run: kite auth login\n(Ignore this if the market is closed today.)";

/// Current time in India, whatever the Mac's time zone is.
pub fn now_ist() -> DateTime<FixedOffset> {
    Utc::now().with_timezone(&FixedOffset::east_opt(5 * 3600 + 1800).expect("valid offset"))
}

/// Reads Kite, brings the budget up to date and writes the daily message.
pub fn daily(
    kite: &Kite,
    ledger: &mut Ledger,
    config: &Config,
    now: DateTime<FixedOffset>,
) -> Result<String> {
    let rules = config.budget;
    let portfolio = kite.portfolio_summary()?;
    let gtts = kite.active_gtts()?;
    let mut warning = None;
    if let (Some(start), Some(rules)) = (ledger.start_day()?, rules) {
        let today = now.date_naive();
        if start <= today {
            match kite.trading_days(start, today) {
                Ok(days) => ledger.accrue(&days, &rules)?,
                Err(e @ KiteError::NotLoggedIn) => return Err(e.into()),
                Err(e) => warning = Some(format!("Budget not updated: {e}")),
            }
        }
    }
    // Without a [budget] section, the summary leaves the budget out.
    let budget = rules.map(|r| Ok::<_, anyhow::Error>((r, ledger.budget()?)));
    let mut text = render(&portfolio, gtts, budget.transpose()?, warning, now);
    for held in ledger.practice_holdings()? {
        let _ = write!(
            text,
            "\n\nPractice: {} × {}, cost {}",
            held.units,
            held.symbol,
            money(held.cost)
        );
        // The rest of the summary is still useful without this price.
        match kite.quote(&held.symbol) {
            Ok(q) => {
                let _ = write!(text, ", now {}", money(held.units * q.price));
            }
            Err(e) => {
                let _ = write!(text, " (price unavailable: {e})");
            }
        }
    }
    if let Some(swing) = crate::swing::status(ledger, config, Some(kite))? {
        let _ = write!(text, "\n\n{swing}");
    }
    if ledger.is_paused()? {
        text.push_str(
            "\n\nYour weekly plan is paused. Run `munshi resume` on your Mac to restart.",
        );
    }
    text.push_str("\n\nPractice mode: no real orders can be placed.");
    Ok(text)
}

fn render(
    p: &PortfolioSummary,
    gtts: usize,
    budget: Option<(BudgetRules, Option<Budget>)>,
    warning: Option<String>,
    now: DateTime<FixedOffset>,
) -> String {
    let h = &p.holdings;
    let mut s = format!(
        "Kite summary, {}\n\n",
        now.format("%a %-d %b %Y, %H:%M IST")
    );
    let _ = write!(
        s,
        "Holdings: {}\nInvested: {}\nTotal P&L: {}\nLatest day: {}\nAvailable margin: {}\n\n\
         Open positions: {}\nPending orders: {}\nActive GTTs: {gtts}\n",
        rupees(h.current),
        rupees(h.invested),
        signed(h.unrealised_pnl),
        signed(h.day_pnl),
        rupees(p.available_equity_margin),
        p.open_positions,
        p.pending_orders,
    );
    for (title, movers) in [("Top gainers", &h.gainers), ("Top losers", &h.losers)] {
        if !movers.is_empty() {
            let _ = write!(s, "\n{title}, latest day\n");
            for m in movers {
                let _ = writeln!(s, "  {}: {}", m.instrument, signed(m.day_pnl));
            }
        }
    }
    match budget {
        Some((rules, Some(b))) => {
            let _ = write!(
                s,
                "\nMunshi budget: {} of {} ({} trading days)\n  Long-term: {}\n  Swing: {}\n",
                rupees(b.total().into()),
                rupees(rules.total.into()),
                b.days,
                rupees(b.long_term.into()),
                rupees(b.swing.into()),
            );
        }
        Some((_, None)) => s.push_str("\nMunshi budget: not started\n"),
        None => {}
    }
    if h.excluded > 0 {
        let _ = write!(
            s,
            "\nWarning: {} holding(s) could not be valued and are not in the totals.\n",
            h.excluded
        );
    }
    if let Some(w) = warning {
        let _ = write!(s, "\nWarning: {w}\n");
    }
    s.trim_end().to_owned()
}

fn signed(v: Decimal) -> String {
    let text = rupees(v);
    if v.round_dp(2) > Decimal::ZERO {
        format!("+{text}")
    } else {
        text
    }
}

/// Indian digit grouping, for example ₹3,53,302.95.
pub fn rupees(v: Decimal) -> String {
    let v = v.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    let text = format!("{:.2}", v.abs());
    let (whole, paise) = text.split_once('.').expect("two decimals");
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        let left = whole.len() - i;
        if i > 0 && (left == 3 || (left > 3 && left % 2 == 1)) {
            out.push(',');
        }
        out.push(c);
    }
    let sign = if v < Decimal::ZERO { "-" } else { "" };
    format!("{sign}₹{out}.{paise}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_indian_rupees() {
        for (input, want) in [
            ("0", "₹0.00"),
            ("999", "₹999.00"),
            ("1000", "₹1,000.00"),
            ("50000", "₹50,000.00"),
            ("353302.95", "₹3,53,302.95"),
            ("12345678.905", "₹1,23,45,678.91"),
            ("-629.3", "-₹629.30"),
            ("-0.001", "₹0.00"),
        ] {
            assert_eq!(rupees(input.parse().unwrap()), want);
        }
        assert_eq!(signed("537.4".parse().unwrap()), "+₹537.40");
        assert_eq!(signed("0.001".parse().unwrap()), "₹0.00");
    }
}
