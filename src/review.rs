//! Facts about the shares you already own. It does not say buy or sell.

use crate::{
    kite::{Bar, Kite, OwnedShare},
    prices::{self, BENCHMARK},
    universe::Universe,
};
use anyhow::{Context, Result};
use chrono::{Days, NaiveDate};
use std::{fmt::Write, thread, time::Duration};

/// The same size limit RISK.md sets for one position.
const LARGE_PERCENT: f64 = 10.0;
const BIG_FALL_PERCENT: f64 = 30.0;

#[derive(Debug, PartialEq)]
struct Trend {
    year_change: Option<f64>,
    from_high: f64,
    below_average: Option<bool>,
}

fn trend(bars: &[Bar], year_ago: NaiveDate) -> Option<Trend> {
    let last = bars.last()?.close;
    let year = &bars[bars.partition_point(|b| b.date < year_ago)..];
    let high = year.iter().map(|b| b.high).fold(last, f64::max);
    // Needs a price from around a year ago, not from a later listing.
    let full_year = bars[0].date <= year_ago;
    Some(Trend {
        year_change: full_year.then(|| (last / year[0].close - 1.0) * 100.0),
        from_high: (last / high - 1.0) * 100.0,
        below_average: (bars.len() >= 200).then(|| {
            let recent = &bars[bars.len() - 200..];
            last < recent.iter().map(|b| b.close).sum::<f64>() / 200.0
        }),
    })
}

pub fn run(kite: &Kite, up_to: NaiveDate) -> Result<String> {
    let mut owned = kite.holdings()?;
    owned.retain(|h| h.quantity() > 0 && h.last_price > 0.0);
    owned.sort_by(|a, b| b.value().total_cmp(&a.value()));
    let year_ago = up_to - Days::new(365);
    let from = up_to - Days::new(400);
    let load = |token| -> Result<Vec<Bar>> {
        thread::sleep(Duration::from_millis(350));
        prices::tidy(kite.daily_bars(token, from, up_to)?)
    };
    let etf = *kite
        .nse_instruments()?
        .get(BENCHMARK)
        .with_context(|| format!("Kite does not list {BENCHMARK}"))?;
    let index = trend(&load(etf)?, year_ago).context("no index prices")?;
    let trends = owned
        .iter()
        .map(|h| Ok(trend(&load(h.instrument_token)?, year_ago)))
        .collect::<Result<Vec<_>>>()?;
    Ok(render(
        &owned,
        &trends,
        &index,
        &Universe::nifty_100()?,
        up_to,
    ))
}

fn render(
    owned: &[OwnedShare],
    trends: &[Option<Trend>],
    index: &Trend,
    universe: &Universe,
    day: NaiveDate,
) -> String {
    let total: f64 = owned.iter().map(OwnedShare::value).sum();
    let percent = |v: Option<f64>| v.map_or("-".to_owned(), |v| format!("{v:+.1}%"));
    let mut s = format!(
        "Prices up to {day}\n\n{:<12}{:>8}{:>10}{:>10}{:>11}  Notes\n",
        "Share", "Weight", "Profit", "1 year", "From high"
    );
    for (h, t) in owned.iter().zip(trends) {
        let weight = h.value() / total * 100.0;
        let mut notes = Vec::new();
        if weight > LARGE_PERCENT {
            notes.push("large position");
        }
        let year = t.as_ref().and_then(|t| t.year_change);
        if let (Some(year), Some(index)) = (year, index.year_change)
            && year < index
        {
            notes.push("behind index");
        }
        if let Some(t) = t {
            if t.from_high <= -BIG_FALL_PERCENT {
                notes.push("big fall");
            }
            if t.below_average == Some(true) {
                notes.push("below 200-day average");
            }
        }
        if !universe.is_member(&h.tradingsymbol, day) {
            notes.push("not in Nifty 100");
        }
        let profit =
            (h.average_price > 0.0).then(|| (h.last_price / h.average_price - 1.0) * 100.0);
        if profit.is_none() {
            notes.push("no buy price in Kite");
        }
        let _ = writeln!(
            s,
            "{:<12}{:>7.1}%{:>10}{:>10}{:>11}  {}",
            h.tradingsymbol,
            weight,
            percent(profit),
            percent(year),
            percent(t.as_ref().map(|t| t.from_high)),
            notes.join(", ")
        );
    }
    let _ = writeln!(
        s,
        "{:<12}{:>8}{:>10}{:>10}{:>11}  index ETF, for comparison",
        BENCHMARK,
        "",
        "",
        percent(index.year_change),
        percent(Some(index.from_high)),
    );
    let top: f64 = owned.iter().take(3).map(OwnedShare::value).sum();
    let _ = write!(
        s,
        "\n{} holdings. The largest 3 are {:.0}% of the total.\n\
         These are facts about price, not advice to buy or sell.",
        owned.len(),
        top / total.max(1.0) * 100.0
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trend_uses_only_a_real_year() {
        let end = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let bars = |days: u64| -> Vec<Bar> {
            (0..=days)
                .map(|n| {
                    let p = if n == days { 90.0 } else { 100.0 };
                    Bar {
                        date: end - Days::new(days - n),
                        open: p,
                        high: 120.0,
                        low: 80.0,
                        close: p,
                    }
                })
                .collect()
        };
        let year_ago = end - Days::new(365);
        let t = trend(&bars(400), year_ago).unwrap();
        assert!((t.year_change.unwrap() + 10.0).abs() < 1e-9);
        assert!((t.from_high + 25.0).abs() < 1e-9);
        assert_eq!(t.below_average, Some(true));
        let new = trend(&bars(100), year_ago).unwrap();
        assert_eq!((new.year_change, new.below_average), (None, None));
        assert!(trend(&[], year_ago).is_none());
    }
}
