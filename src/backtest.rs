//! Replays a rule on past prices, with charges and slippage, and compares it
//! with holding an index ETF.
//!
//! Order of events in one swing trading day: planned sells and buys at the open, then
//! stop-losses, then decisions at the close for the next open.

use crate::{
    charges,
    kite::Bar,
    risk::{Limits, MAX_DRIFT_PERCENT, MAX_POSITIONS},
    strategy,
    universe::Universe,
};
use anyhow::{Context, Result, ensure};
use chrono::{Datelike, NaiveDate};
use std::{collections::HashMap, fmt::Write};

/// Assumed extra cost of each trade compared with the printed price.
const SLIPPAGE: f64 = 0.001;
/// Stands in for the time you would take to review after a full stop.
const REVIEW_DAYS: usize = 20;
/// Trading days without a price before a share counts as delisted.
const DELISTED_AFTER: usize = 10;
const MIN_COVERAGE: f64 = 0.95;
const MIN_TRADES: usize = 30;

/// How many shares the ranking rule holds.
const RANKED_SHARES: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Rule {
    /// Breakouts with a stop-loss
    Swing,
    /// The 10 strongest Nifty 100 shares, checked every quarter
    Strongest,
    /// A short dip in a rising share, at most one new trade a week
    Dip,
    /// Breakouts in a rising market, with a stop that follows the price up
    Trend,
}

impl Rule {
    pub fn name(self) -> &'static str {
        match self {
            Rule::Swing => "Swing",
            Rule::Strongest => "Strongest 10",
            Rule::Dip => "Weekly dips",
            Rule::Trend => "Trend",
        }
    }
}

pub type PriceMap = HashMap<String, Vec<Bar>>;

#[derive(Debug, Clone, PartialEq)]
pub struct Trade {
    pub symbol: String,
    pub bought: NaiveDate,
    pub sold: NaiveDate,
    pub quantity: u32,
    pub buy_price: f64,
    pub sell_price: f64,
    /// After all charges.
    pub profit: f64,
}

#[derive(Debug)]
pub struct Outcome {
    pub start_cash: f64,
    pub end_value: f64,
    pub yearly: f64,
    pub worst_fall: f64,
    pub charges: f64,
    pub trades: Vec<Trade>,
    pub full_stops: usize,
}

#[derive(Debug)]
pub struct Comparison {
    pub rule: Rule,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub tested: Outcome,
    pub index: Outcome,
    /// Share of member days for which prices were available.
    pub coverage: f64,
    /// Days with price jumps that may be data errors or demergers.
    pub odd_moves: Vec<(String, NaiveDate)>,
}

struct Position {
    symbol: String,
    quantity: u32,
    bought: NaiveDate,
    buy_price: f64,
    buy_charges: f64,
    stop: f64,
    last_price: f64,
    highest_close: f64,
    days_held: usize,
    days_unpriced: usize,
    selling: bool,
}

impl Position {
    fn planned_loss(&self) -> f64 {
        f64::from(self.quantity) * (self.buy_price - self.stop).max(0.0)
    }
}

struct Account {
    cash: f64,
    charges: f64,
    held: Vec<Position>,
    trades: Vec<Trade>,
}

impl Account {
    fn new(cash: f64) -> Self {
        Self {
            cash,
            charges: 0.0,
            held: Vec::new(),
            trades: Vec::new(),
        }
    }

    fn value(&self) -> f64 {
        let shares: f64 = self
            .held
            .iter()
            .map(|p| f64::from(p.quantity) * p.last_price)
            .sum();
        self.cash + shares
    }

    fn buy(&mut self, symbol: &str, quantity: u32, price: f64, stop: f64, day: NaiveDate) {
        let value = f64::from(quantity) * price;
        let cost = charges::buy(value);
        self.cash -= value + cost;
        self.charges += cost;
        self.held.push(Position {
            symbol: symbol.to_owned(),
            quantity,
            bought: day,
            buy_price: price,
            buy_charges: cost,
            stop,
            last_price: price,
            highest_close: 0.0,
            days_held: 0,
            days_unpriced: 0,
            selling: false,
        });
    }

    fn sell(&mut self, index: usize, market_price: f64, day: NaiveDate) {
        let p = self.held.remove(index);
        let price = market_price * (1.0 - SLIPPAGE);
        let value = f64::from(p.quantity) * price;
        let cost = charges::sell(value);
        self.cash += value - cost;
        self.charges += cost;
        self.trades.push(Trade {
            profit: value - cost - f64::from(p.quantity) * p.buy_price - p.buy_charges,
            symbol: p.symbol,
            bought: p.bought,
            sold: day,
            quantity: p.quantity,
            buy_price: p.buy_price,
            sell_price: price,
        });
    }

    fn finish(self, start_cash: f64, curve: &[f64], days: i64, full_stops: usize) -> Outcome {
        let mut peak = start_cash;
        let mut worst_fall = 0.0_f64;
        for value in curve.iter().chain([&self.cash]) {
            peak = peak.max(*value);
            worst_fall = worst_fall.max(1.0 - value / peak);
        }
        let years = days.max(1) as f64 / 365.25;
        Outcome {
            start_cash,
            end_value: self.cash,
            yearly: (self.cash.max(0.0) / start_cash).powf(1.0 / years) - 1.0,
            worst_fall,
            charges: self.charges,
            trades: self.trades,
            full_stops,
        }
    }
}

/// Prices up to and including `day`.
fn history(bars: &[Bar], day: NaiveDate) -> &[Bar] {
    &bars[..bars.partition_point(|b| b.date <= day)]
}

fn bar_on(bars: &[Bar], day: NaiveDate) -> Option<&Bar> {
    history(bars, day).last().filter(|b| b.date == day)
}

#[expect(clippy::too_many_arguments, reason = "each input is needed and named")]
pub fn compare(
    rule: Rule,
    prices: &PriceMap,
    universe: &Universe,
    benchmark: &str,
    from: NaiveDate,
    to: NaiveDate,
    total_budget: f64,
    start_cash: f64,
) -> Result<Comparison> {
    ensure!(
        start_cash > 0.0 && start_cash <= total_budget,
        "the amount to test must be more than zero"
    );
    let index = prices
        .get(benchmark)
        .with_context(|| format!("no prices for {benchmark}; run `munshi prices download`"))?;
    let calendar: Vec<NaiveDate> = index
        .iter()
        .map(|b| b.date)
        .filter(|d| (from..=to).contains(d))
        .collect();
    let (Some(&first), Some(&last)) = (calendar.first(), calendar.last()) else {
        anyhow::bail!("no prices between {from} and {to}; run `munshi prices download`");
    };
    let (coverage, odd_moves) = data_quality(prices, universe, &calendar);
    Ok(Comparison {
        from: first,
        to: last,
        rule,
        tested: match rule {
            Rule::Swing | Rule::Dip | Rule::Trend => swing(
                rule,
                prices,
                universe,
                index,
                &calendar,
                total_budget,
                start_cash,
            ),
            Rule::Strongest => strongest(prices, universe, &calendar, start_cash),
        },
        index: hold(index, benchmark, &calendar, start_cash),
        coverage,
        odd_moves,
    })
}

fn swing(
    rule: Rule,
    prices: &PriceMap,
    universe: &Universe,
    index: &[Bar],
    calendar: &[NaiveDate],
    total_budget: f64,
    start_cash: f64,
) -> Outcome {
    let limits = Limits::new(total_budget);
    let mut account = Account::new(start_cash);
    let mut planned: Vec<(&str, strategy::Entry)> = Vec::new();
    let mut curve = Vec::with_capacity(calendar.len());
    let mut yesterday = start_cash;
    let mut review_base = start_cash;
    let mut paused_until = 0;
    let mut full_stops = 0;
    let mut last_buy: Option<NaiveDate> = None;

    for (today, &day) in calendar.iter().enumerate() {
        // Open: sells first, which frees cash and slots.
        for i in (0..account.held.len()).rev() {
            let p = &account.held[i];
            if p.selling
                && let Some(bar) = bar_on(&prices[&p.symbol], day)
            {
                account.sell(i, bar.open, day);
            }
        }
        if rule == Rule::Trend {
            // One new trade a week: the strongest share the limits can afford.
            let open_risk = account.held.iter().map(Position::planned_loss).sum();
            let bought_this_week = last_buy.is_some_and(|d| d.iso_week() == day.iso_week());
            planned.retain(|(_, e)| {
                !bought_this_week
                    && limits.quantity(e.price * (1.0 + SLIPPAGE), e.stop, open_risk, account.cash)
                        > 0
            });
            planned.truncate(1);
        }
        for (symbol, entry) in planned.drain(..) {
            let Some(bar) = bar_on(&prices[symbol], day) else {
                continue;
            };
            let price = bar.open * (1.0 + SLIPPAGE);
            if account.held.len() >= MAX_POSITIONS
                || bar.open > entry.price * (1.0 + MAX_DRIFT_PERCENT / 100.0)
                || bar.open <= entry.stop
            {
                continue;
            }
            let open_risk = account.held.iter().map(Position::planned_loss).sum();
            let quantity = limits.quantity(price, entry.stop, open_risk, account.cash);
            if quantity > 0 {
                account.buy(symbol, quantity, price, entry.stop, day);
                last_buy = Some(day);
            }
        }

        // During the day: stop-losses. A gap below the stop sells at the open.
        for i in (0..account.held.len()).rev() {
            let p = &mut account.held[i];
            p.days_held += 1;
            match bar_on(&prices[&p.symbol], day) {
                Some(bar) => {
                    p.days_unpriced = 0;
                    p.last_price = bar.close;
                    if bar.low <= p.stop {
                        let price = bar.open.min(p.stop);
                        account.sell(i, price, day);
                    }
                }
                None => {
                    p.days_unpriced += 1;
                    if p.days_unpriced >= DELISTED_AFTER {
                        let price = p.last_price;
                        account.sell(i, price, day);
                    }
                }
            }
        }

        // Close: record the value, apply the halts and plan tomorrow.
        let value = account.value();
        curve.push(value);
        let halted_today = yesterday - value >= limits.daily_halt;
        yesterday = value;
        if today >= paused_until && review_base - value >= limits.full_stop {
            full_stops += 1;
            paused_until = today + REVIEW_DAYS;
            review_base = value;
        }
        for p in &mut account.held {
            let bars = history(&prices[&p.symbol], day);
            p.selling |= match rule {
                Rule::Dip => strategy::dip_exit(bars, p.days_held),
                Rule::Trend => {
                    p.highest_close = p.highest_close.max(p.last_price);
                    p.stop = strategy::moving_stop(bars, p.highest_close, p.stop);
                    strategy::trend_exit(p.last_price, p.buy_price, p.days_held)
                }
                _ => strategy::should_exit(bars, p.buy_price, p.days_held),
            };
        }
        if halted_today || today < paused_until {
            continue;
        }
        if rule == Rule::Trend
            && strategy::market(history(index, day)) != Some(strategy::Market::Up)
        {
            continue;
        }
        if rule == Rule::Dip {
            // Decide once a week, on its last trading day.
            let week_ends = calendar
                .get(today + 1)
                .is_some_and(|next| next.iso_week() != day.iso_week());
            if !week_ends || !strategy::market_rising(history(index, day)) {
                continue;
            }
        }
        planned = universe
            .members(day)
            .into_iter()
            .filter(|s| account.held.iter().all(|p| p.symbol != *s))
            .filter_map(|s| {
                let bars = history(prices.get(s)?, day);
                (bars.last()?.date == day).then_some(())?;
                let entry = match rule {
                    Rule::Dip => strategy::dip_entry(bars),
                    Rule::Trend => strategy::trend_entry(bars),
                    _ => strategy::entry(bars),
                };
                Some((s, entry?))
            })
            .collect();
        planned.sort_by(|a, b| b.1.strength.total_cmp(&a.1.strength));
        if rule == Rule::Dip {
            planned.truncate(1);
        }
    }

    let last = *calendar.last().expect("calendar is not empty");
    while !account.held.is_empty() {
        let price = account.held[0].last_price;
        account.sell(0, price, last);
    }
    let days = (last - calendar[0]).num_days();
    account.finish(start_cash, &curve, days, full_stops)
}

/// True on the last trading day of a quarter.
fn ends_quarter(day: NaiveDate, next: NaiveDate) -> bool {
    (day.year(), day.month0() / 3) != (next.year(), next.month0() / 3)
}

/// Every quarter, holds the ten strongest shares. A share that stays in the
/// top ten is left alone. A new one gets a tenth of the account, or an equal
/// part of the cash if there is less. There is no stop-loss.
fn strongest(
    prices: &PriceMap,
    universe: &Universe,
    calendar: &[NaiveDate],
    start_cash: f64,
) -> Outcome {
    let mut account = Account::new(start_cash);
    let mut wanted: Vec<&str> = Vec::new();
    let mut curve = Vec::with_capacity(calendar.len());

    for (i, &day) in calendar.iter().enumerate() {
        // Open: sells first, to pay for the buys.
        for n in (0..account.held.len()).rev() {
            let p = &account.held[n];
            if p.selling
                && let Some(bar) = bar_on(&prices[&p.symbol], day)
            {
                account.sell(n, bar.open, day);
            }
        }
        if !wanted.is_empty() {
            let buys: Vec<(&str, f64)> = wanted
                .drain(..)
                .filter_map(|s| Some((s, bar_on(&prices[s], day)?.open * (1.0 + SLIPPAGE))))
                .collect();
            let share = account.value() / RANKED_SHARES as f64;
            for (n, (symbol, price)) in buys.iter().enumerate() {
                let amount = share.min(account.cash / (buys.len() - n) as f64);
                let quantity = (amount / (price + charges::buy(*price)) + 1e-9) as u32;
                if quantity > 0 {
                    account.buy(symbol, quantity, *price, 0.0, day);
                }
            }
        }

        // Close: record the value, and on the first day or at the end of a
        // quarter, plan for the next open.
        for n in (0..account.held.len()).rev() {
            let p = &mut account.held[n];
            match bar_on(&prices[&p.symbol], day) {
                Some(bar) => {
                    p.days_unpriced = 0;
                    p.last_price = bar.close;
                }
                None => {
                    p.days_unpriced += 1;
                    if p.days_unpriced >= DELISTED_AFTER {
                        let price = p.last_price;
                        account.sell(n, price, day);
                    }
                }
            }
        }
        curve.push(account.value());
        let Some(&next) = calendar.get(i + 1) else {
            break;
        };
        if i > 0 && !ends_quarter(day, next) {
            continue;
        }
        let share = account.value() / RANKED_SHARES as f64;
        let mut ranked: Vec<(&str, f64)> = universe
            .members(day)
            .into_iter()
            .filter_map(|s| {
                let bars = history(prices.get(s)?, day);
                let today = bars.last().filter(|b| b.date == day)?;
                // Leave out shares too expensive to buy even one of.
                (today.close <= share).then_some(())?;
                Some((s, strategy::year_strength(bars)?))
            })
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        ranked.truncate(RANKED_SHARES);
        for p in &mut account.held {
            p.selling = ranked.iter().all(|(s, _)| *s != p.symbol);
        }
        wanted = ranked
            .into_iter()
            .map(|(s, _)| s)
            .filter(|s| account.held.iter().all(|p| p.symbol != *s))
            .collect();
    }

    let last = *calendar.last().expect("calendar is not empty");
    while !account.held.is_empty() {
        let price = account.held[0].last_price;
        account.sell(0, price, last);
    }
    let days = (last - calendar[0]).num_days();
    account.finish(start_cash, &curve, days, 0)
}

/// Buys the index ETF on the first day and sells it on the last.
fn hold(index: &[Bar], symbol: &str, calendar: &[NaiveDate], start_cash: f64) -> Outcome {
    let mut account = Account::new(start_cash);
    let mut curve = Vec::with_capacity(calendar.len());
    for (i, &day) in calendar.iter().enumerate() {
        let bar = bar_on(index, day).expect("the calendar comes from this ETF");
        if i == 0 {
            let price = bar.open * (1.0 + SLIPPAGE);
            let units = (start_cash / (price + charges::buy(price))) as u32;
            if units > 0 {
                account.buy(symbol, units, price, 0.0, day);
            }
        }
        for p in &mut account.held {
            p.last_price = bar.close;
        }
        curve.push(account.value());
    }
    let last = *calendar.last().expect("calendar is not empty");
    if !account.held.is_empty() {
        let price = account.held[0].last_price;
        account.sell(0, price, last);
    }
    let days = (last - calendar[0]).num_days();
    account.finish(start_cash, &curve, days, 0)
}

fn data_quality(
    prices: &PriceMap,
    universe: &Universe,
    calendar: &[NaiveDate],
) -> (f64, Vec<(String, NaiveDate)>) {
    let (mut wanted, mut found) = (0_usize, 0_usize);
    for &day in calendar {
        for symbol in universe.members(day) {
            wanted += 1;
            found += usize::from(prices.get(symbol).is_some_and(|b| bar_on(b, day).is_some()));
        }
    }
    let mut odd = Vec::new();
    for symbol in universe.symbols() {
        for w in prices.get(symbol).map_or(&[][..], Vec::as_slice).windows(2) {
            let change = w[1].open / w[0].close;
            if !(0.8..=1.25).contains(&change)
                && calendar.binary_search(&w[1].date).is_ok()
                && universe.is_member(symbol, w[1].date)
            {
                odd.push((symbol.to_owned(), w[1].date));
            }
        }
    }
    (found as f64 / wanted.max(1) as f64, odd)
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Verdict {
    Pass,
    Fail,
    Unclear,
}

impl Comparison {
    pub fn verdict(&self) -> Verdict {
        if self.coverage < MIN_COVERAGE || self.tested.trades.len() < MIN_TRADES {
            Verdict::Unclear
        } else if self.tested.yearly > self.index.yearly {
            Verdict::Pass
        } else {
            Verdict::Fail
        }
    }

    pub fn report(&self, benchmark: &str) -> String {
        let mut s = String::new();
        let percent = |v: f64| format!("{:.1}%", v * 100.0);
        let _ = writeln!(s, "{} to {}\n", self.from, self.to);
        let _ = writeln!(s, "{:<22}{:>14}{:>14}", "", self.rule.name(), benchmark);
        for (name, a, b) in [
            (
                "Start",
                rupees(self.tested.start_cash),
                rupees(self.index.start_cash),
            ),
            (
                "End",
                rupees(self.tested.end_value),
                rupees(self.index.end_value),
            ),
            (
                "Return per year",
                percent(self.tested.yearly),
                percent(self.index.yearly),
            ),
            (
                "Worst fall",
                percent(self.tested.worst_fall),
                percent(self.index.worst_fall),
            ),
            (
                "Charges",
                rupees(self.tested.charges),
                rupees(self.index.charges),
            ),
        ] {
            let _ = writeln!(s, "{name:<22}{a:>14}{b:>14}");
        }
        let trades = &self.tested.trades;
        let wins: Vec<f64> = trades
            .iter()
            .map(|t| t.profit)
            .filter(|p| *p > 0.0)
            .collect();
        let losses: Vec<f64> = trades
            .iter()
            .map(|t| t.profit)
            .filter(|p| *p <= 0.0)
            .collect();
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
        let _ = writeln!(
            s,
            "\nTrades: {} ({} won, average win {}, average loss {})",
            trades.len(),
            percent(wins.len() as f64 / trades.len().max(1) as f64),
            rupees(mean(&wins)),
            rupees(mean(&losses)),
        );
        if self.rule != Rule::Strongest {
            let _ = writeln!(s, "Full stops reached: {}", self.tested.full_stops);
        }
        let _ = writeln!(s, "Price data available: {}", percent(self.coverage));
        if !self.odd_moves.is_empty() {
            let list: Vec<String> = self
                .odd_moves
                .iter()
                .map(|(symbol, day)| format!("{symbol} {day}"))
                .collect();
            let _ = writeln!(s, "Check these large overnight moves: {}", list.join(", "));
        }
        let _ = write!(
            s,
            "\n{}",
            match self.verdict() {
                Verdict::Pass => format!("{} beat the index ETF in this period.", self.rule.name()),
                Verdict::Fail => format!(
                    "{} did NOT beat the index ETF in this period.",
                    self.rule.name()
                ),
                Verdict::Unclear => "Not enough trades or price data to judge.".to_owned(),
            }
        );
        s
    }
}

fn rupees(v: f64) -> String {
    use rust_decimal::{Decimal, prelude::FromPrimitive};
    Decimal::from_f64(v.round()).map_or_else(
        || "n/a".to_owned(),
        |d| crate::report::rupees(d).trim_end_matches(".00").to_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::universe::Spell;
    use chrono::Days;

    const TOTAL: f64 = 100_000.0;
    const CASH: f64 = 30_000.0;

    fn day(n: usize) -> NaiveDate {
        NaiveDate::from_ymd_opt(2020, 1, 1).unwrap() + Days::new(n as u64)
    }

    fn bar(n: usize, open: f64, close: f64) -> Bar {
        Bar {
            date: day(n),
            open,
            high: open.max(close) + 1.0,
            low: open.min(close) - 1.0,
            close,
        }
    }

    fn flat(days: usize) -> Vec<Bar> {
        (0..days).map(|n| bar(n, 100.0, 100.0)).collect()
    }

    fn universe(symbols: &[&str]) -> Universe {
        Universe {
            spells: symbols
                .iter()
                .map(|s| Spell {
                    symbol: (*s).to_owned(),
                    start: day(0),
                    end: None,
                })
                .collect(),
        }
    }

    fn run(shares: &[(&str, Vec<Bar>)], days: usize) -> Comparison {
        let mut prices: PriceMap = shares
            .iter()
            .map(|(s, b)| ((*s).to_owned(), b.clone()))
            .collect();
        prices.insert("ETF".into(), flat(days));
        let names: Vec<&str> = shares.iter().map(|(s, _)| *s).collect();
        compare(
            Rule::Swing,
            &prices,
            &universe(&names),
            "ETF",
            day(0),
            day(days),
            TOTAL,
            CASH,
        )
        .unwrap()
    }

    /// Flat, a breakout to 105 on day 220, then `after`.
    fn breakout(after: &[(f64, f64)]) -> Vec<Bar> {
        let mut bars = flat(220);
        bars.push(bar(220, 100.0, 105.0));
        for (open, close) in after {
            bars.push(bar(bars.len(), *open, *close));
        }
        bars
    }

    /// 105 minus two average ranges: thirteen of 2 and one of 6... 100 to 106
    /// with a low of 99 is a range of 7.
    const STOP: f64 = 105.0 - 2.0 * (13.0 * 2.0 + 7.0) / 14.0;

    #[test]
    fn buys_the_next_open_and_stops_out_at_the_stop() {
        let c = run(&[("A", breakout(&[(105.0, 106.0), (104.0, 95.0)]))], 223);
        let [t] = &c.tested.trades[..] else {
            panic!("{:?}", c.tested.trades)
        };
        let buy = 105.0 * 1.001;
        let quantity = (10_000.0 / buy) as u32; // position size is the tightest limit
        assert_eq!(
            (t.bought, t.sold, t.quantity),
            (day(221), day(222), quantity)
        );
        assert!((t.sell_price - STOP * 0.999).abs() < 1e-9);
        let q = f64::from(quantity);
        let expected =
            q * (t.sell_price - buy) - charges::buy(q * buy) - charges::sell(q * t.sell_price);
        assert!((t.profit - expected).abs() < 1e-6);
        assert!((c.tested.end_value - CASH - expected).abs() < 1e-6);
    }

    #[test]
    fn a_gap_below_the_stop_sells_at_the_open() {
        let c = run(&[("A", breakout(&[(105.0, 106.0), (80.0, 82.0)]))], 223);
        assert!((c.tested.trades[0].sell_price - 80.0 * 0.999).abs() < 1e-9);
    }

    #[test]
    fn skips_a_buy_that_opens_too_high_or_below_the_stop() {
        for open in [105.6, 90.0] {
            let c = run(&[("A", breakout(&[(open, 105.0)]))], 222);
            assert!(c.tested.trades.is_empty(), "{open}");
        }
    }

    #[test]
    fn holds_at_most_three_positions_within_open_risk() {
        let shares: Vec<_> = ["A", "B", "C", "D", "E"]
            .iter()
            .map(|s| (*s, breakout(&[(105.0, 106.0), (106.0, 106.0)])))
            .collect();
        let c = run(&shares, 223);
        let trades = &c.tested.trades;
        assert!((2..=3).contains(&trades.len()), "{trades:?}");
        let risk: f64 = trades
            .iter()
            .map(|t| f64::from(t.quantity) * (t.buy_price - STOP))
            .sum();
        assert!(risk <= 1_500.0 + 1e-6, "{risk}");
        let spent: f64 = trades
            .iter()
            .map(|t| f64::from(t.quantity) * t.buy_price)
            .sum();
        assert!(spent <= CASH);
    }

    #[test]
    fn only_buys_members() {
        let mut prices: PriceMap = [("A".to_owned(), breakout(&[(105.0, 106.0)]))].into();
        prices.insert("ETF".into(), flat(222));
        let mut u = universe(&["A"]);
        u.spells[0].end = Some(day(220));
        let c = compare(
            Rule::Swing,
            &prices,
            &u,
            "ETF",
            day(0),
            day(222),
            TOTAL,
            CASH,
        )
        .unwrap();
        assert!(c.tested.trades.is_empty());
    }

    #[test]
    fn a_delisted_share_is_sold_and_not_kept_forever() {
        let c = run(&[("A", breakout(&[(105.0, 106.0)]))], 260);
        assert_eq!(c.tested.trades[0].sold, day(231));
        assert!(c.coverage < 0.95);
        assert_eq!(c.verdict(), Verdict::Unclear);
    }

    /// A repeatable wandering price with regular breakouts.
    fn wandering(seed: u64, days: usize) -> Vec<Bar> {
        let (mut x, mut price) = (seed, 100.0);
        (0..days)
            .map(|n| {
                x = x
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let step = ((x >> 40) % 1_000) as f64 / 1_000.0 - 0.48;
                let open = price;
                price *= 1.0 + step * 0.05;
                bar(n, open, price)
            })
            .collect()
    }

    #[test]
    fn future_prices_never_change_past_trades() {
        let full: Vec<_> = [("A", 1), ("B", 2), ("C", 3), ("D", 4)]
            .map(|(s, seed)| (s, wandering(seed, 900)))
            .to_vec();
        let mut changed = full.clone();
        for (_, bars) in &mut changed {
            for b in &mut bars[600..] {
                (b.open, b.high, b.low, b.close) =
                    (b.open * 3.0, b.high * 3.0, b.low * 3.0, b.close * 3.0);
            }
        }
        let before = |c: &Comparison| -> Vec<Trade> {
            let t = c.tested.trades.iter();
            t.filter(|t| t.sold < day(600)).cloned().collect()
        };
        let (a, b) = (run(&full, 900), run(&changed, 900));
        assert!(before(&a).len() > 5, "too few trades to prove anything");
        assert_eq!(before(&a), before(&b));
        assert_eq!(b.odd_moves.len(), 4);
    }

    #[test]
    fn profits_explain_the_final_value_exactly() {
        let shares: Vec<_> = [("A", 5), ("B", 6), ("C", 7), ("D", 8)]
            .map(|(s, seed)| (s, wandering(seed, 1_200)))
            .to_vec();
        let c = run(&shares, 1_200);
        let profit: f64 = c.tested.trades.iter().map(|t| t.profit).sum();
        assert!((c.tested.end_value - CASH - profit).abs() < 1e-6);
        assert!(c.tested.charges > 0.0);
        // A flat ETF loses only slippage and charges.
        assert!(c.index.end_value < CASH && c.index.end_value > CASH * 0.99);
    }

    /// Rises by `daily` each day, so a larger `daily` ranks higher.
    fn rising(daily: f64, days: usize) -> Vec<Bar> {
        (0..days)
            .map(|n| {
                let p = 100.0 * (1.0 + daily).powi(n as i32);
                Bar {
                    date: day(n),
                    open: p,
                    high: p,
                    low: p,
                    close: p,
                }
            })
            .collect()
    }

    fn rank(shares: &[(String, Vec<Bar>)], days: usize, from: usize, cash: f64) -> Comparison {
        let mut prices: PriceMap = shares.iter().cloned().collect();
        prices.insert("ETF".into(), flat(days));
        let names: Vec<&str> = shares.iter().map(|(s, _)| s.as_str()).collect();
        let u = universe(&names);
        compare(
            Rule::Strongest,
            &prices,
            &u,
            "ETF",
            day(from),
            day(days),
            cash,
            cash,
        )
        .unwrap()
    }

    #[test]
    fn holds_the_ten_strongest_in_equal_amounts() {
        let shares: Vec<_> = (0..15)
            .map(|n| (format!("S{n:02}"), rising(0.0001 * f64::from(n), 500)))
            .collect();
        let c = rank(&shares, 500, 400, 1_000_000.0);
        let mut names: Vec<&str> = c.tested.trades.iter().map(|t| t.symbol.as_str()).collect();
        names.sort_unstable();
        let expected: Vec<String> = (5..15).map(|n| format!("S{n:02}")).collect();
        assert_eq!(names, expected);
        for t in &c.tested.trades {
            assert_eq!(
                t.bought,
                day(401),
                "decided on the first close, bought next open"
            );
            let spent = f64::from(t.quantity) * t.buy_price;
            assert!((99_000.0..=100_000.0).contains(&spent), "{spent}");
        }
    }

    #[test]
    fn changes_shares_only_after_a_quarter_ends() {
        // LATE is flat, then climbs fast from day 420 (24 February 2021).
        let mut shares: Vec<_> = (0..10)
            .map(|n| {
                (
                    format!("S{n:02}"),
                    rising(0.0002 + 0.0001 * f64::from(n), 700),
                )
            })
            .collect();
        let mut late = rising(0.0, 700);
        for b in &mut late[420..] {
            let p = 100.0 * 1.02_f64.powi((b.date - day(420)).num_days() as i32);
            (b.open, b.high, b.low, b.close) = (p, p, p, p);
        }
        shares.push(("LATE".into(), late));
        let c = rank(&shares, 700, 400, 1_000_000.0);
        let find = |s: &str| c.tested.trades.iter().find(|t| t.symbol == s).unwrap();
        let after_june: NaiveDate = "2021-04-01".parse().unwrap();
        // On 31 March it looks at 1 March: up 10%, against 7% for S00.
        assert_eq!(find("LATE").bought, after_june);
        assert_eq!(find("S00").sold, after_june, "the weakest makes room");
        assert_eq!(find("S09").bought, day(401));
        assert_eq!(c.tested.trades.len(), 11);
    }

    #[test]
    fn ranking_never_sees_the_future_or_overspends() {
        let full: Vec<_> = (1..=20)
            .map(|n| (format!("S{n:02}"), wandering(n, 1_200)))
            .collect();
        let mut changed = full.clone();
        for (_, bars) in &mut changed {
            for b in &mut bars[900..] {
                (b.open, b.high, b.low, b.close) =
                    (b.open * 3.0, b.high * 3.0, b.low * 3.0, b.close * 3.0);
            }
        }
        // Same calendar in both, so only prices after day 900 differ.
        let before = |c: &Comparison| -> Vec<Trade> {
            let t = c.tested.trades.iter();
            t.filter(|t| t.sold < day(900)).cloned().collect()
        };
        let (a, b) = (
            rank(&full, 1_200, 400, 50_000.0),
            rank(&changed, 1_200, 400, 50_000.0),
        );
        assert!(before(&a).len() > 5);
        assert_eq!(before(&a), before(&b));
        let profit: f64 = a.tested.trades.iter().map(|t| t.profit).sum();
        assert!((a.tested.end_value - 50_000.0 - profit).abs() < 1e-6);
    }

    #[test]
    fn too_expensive_shares_are_left_out() {
        let shares: Vec<_> = (0..12)
            .map(|n| (format!("S{n:02}"), rising(0.0001 * f64::from(n), 500)))
            .collect();
        // A tenth of 1,000 is 100, and every rising share costs more than that.
        let c = rank(&shares, 500, 400, 1_000.0);
        assert!(c.tested.trades.iter().all(|t| t.symbol == "S00"));
    }

    fn dips(shares: &[(String, Vec<Bar>)], index: Vec<Bar>, days: usize) -> Comparison {
        let mut prices: PriceMap = shares.iter().cloned().collect();
        prices.insert("ETF".into(), index);
        let names: Vec<&str> = shares.iter().map(|(s, _)| s.as_str()).collect();
        let u = universe(&names);
        compare(Rule::Dip, &prices, &u, "ETF", day(250), day(days), 1e6, 3e5).unwrap()
    }

    #[test]
    fn dips_buy_once_a_week_and_only_in_a_rising_market() {
        let shares: Vec<_> = (1..=20)
            .map(|n| (format!("S{n:02}"), wandering(n, 1_200)))
            .collect();
        let c = dips(&shares, rising(0.0005, 1_200), 1_200);
        assert!(c.tested.trades.len() > 10, "{}", c.tested.trades.len());
        let mut weeks: Vec<_> = c
            .tested
            .trades
            .iter()
            .map(|t| t.bought.iso_week())
            .collect();
        weeks.sort();
        let all = weeks.len();
        weeks.dedup();
        assert_eq!(weeks.len(), all, "one new trade a week at most");
        let falling = dips(&shares, rising(-0.0005, 1_200), 1_200);
        assert!(falling.tested.trades.is_empty());
    }

    #[test]
    fn dips_never_see_the_future() {
        let full: Vec<_> = (1..=20)
            .map(|n| (format!("S{n:02}"), wandering(n, 1_200)))
            .collect();
        let mut changed = full.clone();
        for (_, bars) in &mut changed {
            for b in &mut bars[900..] {
                (b.open, b.high, b.low, b.close) =
                    (b.open * 3.0, b.high * 3.0, b.low * 3.0, b.close * 3.0);
            }
        }
        let before = |shares: &[(String, Vec<Bar>)]| -> Vec<Trade> {
            let c = dips(shares, rising(0.0005, 1_200), 1_200);
            let trades = c.tested.trades.into_iter();
            trades.filter(|t| t.sold < day(900)).collect()
        };
        assert!(before(&full).len() > 5);
        assert_eq!(before(&full), before(&changed));
    }
}
