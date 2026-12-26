//! Swing practice. Each morning it updates simulated trades from finished
//! daily prices, sells what is due and may suggest one purchase for approval.
//! There is no code here to send a real order.

use crate::{
    config::Config,
    kite::{Bar, Kite, KiteError, Quote},
    ledger::Ledger,
    prices::{self, BENCHMARK},
    risk::{Limits, MAX_DRIFT_PERCENT, MAX_POSITIONS},
    strategy::{self, Entry},
    swing_book::{
        Idea, SLIPPAGE, after_slippage, buy_cost, in_rupees, sale_proceeds, stop_paise,
        with_slippage,
    },
    universe::Universe,
    weekly::{self, Answer, Messenger, Time, is_live, money},
};
use anyhow::Result;
use chrono::{Days, Duration, NaiveDate};
use std::{collections::HashMap, fmt::Write};

const ANSWER_MINUTES: i64 = 30;
/// Enough calendar days for a 200-day average, with room for holidays.
const HISTORY_DAYS: u64 = 400;
/// Shown with every idea, so the evidence is never forgotten.
pub const EVIDENCE: &str = "Unproven: in the 2015 to 2021 test this rule returned -1.8% to 1.8% \
                            a year, and the index ETF 12.1%.";

/// The planned swing money and limits, or `None` when swing trading is off.
/// Practice uses the whole amount from the first day, because it is not real.
pub fn account(config: &Config) -> Option<(i64, Limits)> {
    let rules = config.budget?;
    let (_, swing) = rules.split(rules.total);
    (swing > 0).then(|| (swing * 100, Limits::new(rules.total as f64)))
}

/// Shares with a buy signal on `day`, strongest first.
pub fn signals(
    members: impl IntoIterator<Item = String>,
    prices: &HashMap<String, Vec<Bar>>,
    day: NaiveDate,
) -> Vec<(String, Entry)> {
    let mut found: Vec<(String, Entry)> = members
        .into_iter()
        .filter_map(|s| {
            let bars = prices.get(&s)?;
            let bars = &bars[..bars.partition_point(|b| b.date <= day)];
            (bars.last()?.date == day).then_some(())?;
            let entry = strategy::trend_entry(bars)?;
            Some((s, entry))
        })
        .collect();
    found.sort_by(|a, b| b.1.strength.total_cmp(&a.1.strength).then(a.0.cmp(&b.0)));
    found
}

/// Shares to buy at `price` within every limit, or 0.
pub fn size(ledger: &Ledger, pot: i64, limits: &Limits, price: f64, stop: f64) -> Result<i64> {
    let open = ledger.open_trades()?;
    if open.len() >= MAX_POSITIONS {
        return Ok(0);
    }
    let open_risk: i64 = open.iter().map(|t| t.planned_loss()).sum();
    let cash = in_rupees(ledger.swing_cash(pot)?);
    Ok(limits
        .quantity(price, stop, in_rupees(open_risk), cash)
        .into())
}

/// The strongest signal that the limits can afford.
pub fn choose(
    ledger: &Ledger,
    pot: i64,
    limits: &Limits,
    found: Vec<(String, Entry)>,
) -> Result<Option<(String, Entry)>> {
    for (symbol, entry) in found {
        if size(
            ledger,
            pot,
            limits,
            entry.price * (1.0 + SLIPPAGE),
            entry.stop,
        )? > 0
        {
            return Ok(Some((symbol, entry)));
        }
    }
    Ok(None)
}

/// The morning run. Returns a line describing what happened.
pub fn run(
    kite: &Kite,
    ledger: &mut Ledger,
    chat: &dyn Messenger,
    config: &Config,
    clock: &dyn Fn() -> Time,
) -> Result<String> {
    let Some((pot, limits)) = account(config) else {
        return Ok("Swing practice is off, because long_term_percent is 100.".into());
    };
    weekly::check_inbox(ledger, chat)?;
    clean_up(ledger, chat)?;
    if !is_live(&kite.quote(BENCHMARK)?, clock()) {
        return Ok("The market is closed, so there is nothing to do.".into());
    }
    let today = clock().date_naive();
    let universe = Universe::nifty_100()?;
    let members = universe.members(today);
    let held: Vec<String> = ledger
        .open_trades()?
        .into_iter()
        .map(|t| t.symbol)
        .collect();
    let (bars, missing) = download(kite, &members, &held, today)?;
    let index = &bars[BENCHMARK];

    let mut notes = ledger.catch_up(&bars, index, &limits)?;
    notes.extend(sell_due(kite, ledger, clock)?);
    if missing > 0 {
        notes.push(format!(
            "{missing} of {} shares could not be checked today.",
            members.len()
        ));
    }
    if !notes.is_empty() {
        chat.say(&format!(
            "PRACTICE: no real money\nSwing update\n\n{}",
            notes.join("\n\n")
        ))?;
    }

    let signal_day = index.last().expect("checked by catch_up").date;
    if let Some(reason) = no_new_trades(ledger, today)? {
        return Ok(format!("No swing idea today: {reason}."));
    }
    let candidates = members
        .into_iter()
        .filter(|s| !held.iter().any(|h| h == s))
        .map(str::to_owned);
    let found = signals(candidates, &bars, signal_day);
    let count = found.len();
    let Some((symbol, entry)) = choose(ledger, pot, &limits, found)? else {
        return Ok(format!(
            "No swing idea today: {count} buy signals, and none fits your limits."
        ));
    };
    match suggest(
        kite,
        ledger,
        chat,
        (pot, &limits),
        &symbol,
        entry,
        signal_day,
        clock,
    )? {
        Ok(idea) => decide(kite, ledger, chat, &idea, clock),
        Err(reason) => Ok(format!("No swing idea today: {reason}.")),
    }
}

fn no_new_trades(ledger: &Ledger, today: NaiveDate) -> Result<Option<String>> {
    if ledger.is_paused()? {
        return Ok(Some("Munshi is paused; run `munshi resume`".into()));
    }
    if let Some(reason) = ledger.swing_block()? {
        return Ok(Some(reason));
    }
    if ledger.last_swing_day()?.is_none_or(|d| d.market != "up") {
        return Ok(Some("the market is not rising".into()));
    }
    if ledger.open_trades()?.len() >= MAX_POSITIONS {
        return Ok(Some(format!("{MAX_POSITIONS} trades are already open")));
    }
    if ledger.bought_this_week(today)? {
        return Ok(Some("this week's trade is already made".into()));
    }
    if ledger.rejected_today(today)? {
        return Ok(Some("you already rejected today's idea".into()));
    }
    Ok(None)
}

/// Ends ideas left by a run that stopped early. They are never bought later.
fn clean_up(ledger: &Ledger, chat: &dyn Messenger) -> Result<()> {
    for idea in ledger.unfinished_ideas()? {
        let text = "Not bought: Munshi was interrupted.";
        ledger.close_idea(idea.id, "blocked", text)?;
        if let Some(message) = idea.message_id {
            chat.finish(message, &format!("{}\n\n{text}", title(&idea)))?;
        }
    }
    Ok(())
}

type Downloaded = (HashMap<String, Vec<Bar>>, usize);

/// Finished daily prices up to yesterday, and how many members failed. The
/// index ETF and shares already held must succeed.
fn download(
    kite: &Kite,
    members: &std::collections::BTreeSet<&str>,
    held: &[String],
    today: NaiveDate,
) -> Result<Downloaded> {
    let tokens = kite.nse_instruments()?;
    let from = today - Days::new(HISTORY_DAYS);
    let to = today - Days::new(1);
    let fetch = |symbol: &str| -> Result<Vec<Bar>> {
        let token = prices::token(&tokens, symbol)
            .ok_or_else(|| anyhow::anyhow!("Kite does not list {symbol}"))?;
        prices::fetch(kite, token, from, to)
    };
    let mut bars = HashMap::new();
    for symbol in std::iter::once(BENCHMARK).chain(held.iter().map(String::as_str)) {
        bars.insert(symbol.to_owned(), fetch(symbol)?);
    }
    let mut missing = 0;
    for &symbol in members {
        if bars.contains_key(symbol) {
            continue;
        }
        match fetch(symbol) {
            Ok(b) => {
                bars.insert(symbol.to_owned(), b);
            }
            Err(e) if matches!(e.downcast_ref(), Some(KiteError::NotLoggedIn)) => return Err(e),
            Err(e) => {
                eprintln!("{symbol}: {e:#}");
                missing += 1;
            }
        }
    }
    Ok((bars, missing))
}

/// Sells trades whose time is up, at the current price.
fn sell_due(kite: &Kite, ledger: &Ledger, clock: &dyn Fn() -> Time) -> Result<Vec<String>> {
    let mut notes = Vec::new();
    for t in ledger.open_trades()?.iter().filter(|t| t.selling) {
        match kite.quote(&t.symbol) {
            Ok(q) if is_live(&q, clock()) => {
                let sale = ledger.sell_trade(
                    t,
                    after_slippage(q.price),
                    clock().date_naive(),
                    "no profit after 30 trading days",
                )?;
                notes.push(sale.describe());
            }
            _ => notes.push(format!(
                "{} is due to be sold, but has no fresh price. Munshi will try again on the \
                 next trading day.",
                t.symbol
            )),
        }
    }
    Ok(notes)
}

#[expect(clippy::too_many_arguments, reason = "each input is needed and named")]
fn suggest(
    kite: &Kite,
    ledger: &Ledger,
    chat: &dyn Messenger,
    (pot, limits): (i64, &Limits),
    symbol: &str,
    entry: Entry,
    signal_day: NaiveDate,
    clock: &dyn Fn() -> Time,
) -> Result<std::result::Result<Idea, String>> {
    let quote = kite.quote(symbol)?;
    let now = clock();
    let limit = (entry.price * (100.0 + MAX_DRIFT_PERCENT) + 1e-6).floor() as i64;
    let stop = stop_paise(entry.stop);
    if let Err(reason) = still_good(&quote, now, limit, stop) {
        return Ok(Err(format!("{symbol} had a buy signal, but {reason}")));
    }
    // Sized at the highest price accepted, so it fits wherever it is bought.
    let highest = with_slippage(limit);
    let units = size(ledger, pot, limits, in_rupees(highest), in_rupees(stop))?;
    if units == 0 {
        return Ok(Err(format!("{symbol} does not fit your limits")));
    }
    let expires = now + Duration::minutes(ANSWER_MINUTES);
    let mut idea = ledger.save_idea(
        &Idea {
            id: 0,
            symbol: symbol.to_owned(),
            units,
            limit,
            stop,
            signal_day,
            signal_close: entry.price,
            nonce: crate::telegram::link_code()?,
            expires_at: expires.timestamp(),
            message_id: None,
        },
        now.date_naive(),
    )?;
    let price = with_slippage(quote.price);
    let cost = buy_cost(units, price);
    let text = format!(
        "{}\n\n\
         Price now: {}\nCost: about {} with charges\nHighest price accepted: {}\n\
         Stop-loss: {}\nPlanned loss at the stop: about {} with charges\n\n\
         Why buy: the market is up ({BENCHMARK} is above its 200-day average, and so is its \
         50-day average). On {signal_day}, {symbol} closed above its 20-day high and its \
         200-day average.\n\n\
         When to sell: at the stop-loss, which moves up as the price rises, or after 30 \
         trading days without a profit. Approving this also approves the sale.\n\n\
         A price gap can make the loss larger than planned.\n{EVIDENCE}\n\
         Expires at {} IST. No answer means no trade.",
        title(&idea),
        money(quote.price),
        money(cost),
        money(limit),
        money(stop),
        money(cost - sale_proceeds(units, after_slippage(stop))),
        expires.format("%H:%M"),
    );
    match chat.ask(&text, &idea.nonce) {
        Ok(message) => {
            ledger.set_idea_message(idea.id, message)?;
            idea.message_id = Some(message);
            Ok(Ok(idea))
        }
        Err(e) => {
            ledger.close_idea(idea.id, "blocked", "the message could not be sent")?;
            Err(e)
        }
    }
}

/// Waits for the owner, checks the price again and records the result.
fn decide(
    kite: &Kite,
    ledger: &mut Ledger,
    chat: &dyn Messenger,
    idea: &Idea,
    clock: &dyn Fn() -> Time,
) -> Result<String> {
    let answer = weekly::wait(
        ledger,
        chat,
        idea.expires_at,
        clock,
        &|l, nonce, yes, now| l.answer_idea(idea.id, nonce, yes, now),
    )?;
    let outcome = match answer {
        Answer::Expired => {
            let text = "Expired. Nothing was bought.".to_owned();
            ledger.close_idea(idea.id, "expired", &text)?;
            text
        }
        Answer::Stopped => {
            let text = "Stopped. Nothing was bought.".to_owned();
            ledger.close_idea(idea.id, "blocked", &text)?;
            text
        }
        Answer::Rejected => "Rejected. Nothing was bought.".to_owned(),
        Answer::Approved => {
            let checked = kite
                .quote(&idea.symbol)
                .map_err(|e| format!("the price could not be checked ({e})"))
                .and_then(|q| still_good(&q, clock(), idea.limit, idea.stop).map(|()| q.price));
            match checked {
                Ok(market) => {
                    let price = with_slippage(market);
                    ledger.open_trade(idea, price, clock().date_naive())?;
                    format!(
                        "Practice trade recorded: {} × {} at {}, {} with charges. Stop-loss {}. \
                         No real money was used.",
                        idea.units,
                        idea.symbol,
                        money(price),
                        money(buy_cost(idea.units, price)),
                        money(idea.stop)
                    )
                }
                Err(reason) => {
                    let text = format!("Not bought: {reason}.");
                    ledger.close_idea(idea.id, "blocked", &text)?;
                    text
                }
            }
        }
    };
    if let Some(message) = idea.message_id {
        chat.finish(message, &format!("{}\n\n{outcome}", title(idea)))?;
    }
    Ok(outcome)
}

fn still_good(q: &Quote, now: Time, limit: i64, stop: i64) -> std::result::Result<(), String> {
    if !is_live(q, now) {
        return Err("the market is closed or the price is old".into());
    }
    if q.price > limit {
        return Err(format!(
            "the price is {}, above the limit of {}",
            money(q.price),
            money(limit)
        ));
    }
    if q.price <= stop {
        return Err(format!(
            "the price is {}, already at or below the stop-loss",
            money(q.price)
        ));
    }
    Ok(())
}

fn title(idea: &Idea) -> String {
    format!(
        "PRACTICE: no real money\nSwing idea: BUY {} × {}",
        idea.units, idea.symbol
    )
}

/// The state of the practice account: market, open trades and results. With
/// `kite`, open trades also show the current price.
pub fn status(ledger: &Ledger, config: &Config, kite: Option<&Kite>) -> Result<Option<String>> {
    let Some((pot, _)) = account(config) else {
        return Ok(None);
    };
    let days = ledger.swing_days()?;
    let (Some(first), Some(last)) = (days.first(), days.last()) else {
        return Ok(Some(
            "Swing practice: starts on the next trading day.".into(),
        ));
    };
    let mut s = format!(
        "Swing practice (no real money)\nMarket on {}: {}\n",
        last.day,
        match last.market.as_str() {
            "up" => "UP, new trades allowed",
            "down" => "DOWN, no new trades",
            "mixed" => "MIXED, no new trades",
            _ => "unknown, no new trades",
        }
    );
    for t in ledger.open_trades()? {
        let _ = write!(
            s,
            "Holding {} × {}: bought at {}, stop {}",
            t.units,
            t.symbol,
            money(t.buy_price),
            money(t.stop)
        );
        match kite.map(|k| k.quote(&t.symbol)) {
            Some(Ok(q)) => {
                let _ = write!(s, ", now {}", money(q.price));
                if q.price <= t.stop {
                    s.push_str(". SELL: the stop is reached; Munshi records it next morning");
                }
            }
            Some(Err(e)) => {
                let _ = write!(s, " (price unavailable: {e})");
            }
            None => {}
        }
        if t.selling {
            s.push_str(". SELL: due next morning");
        }
        s.push('\n');
    }
    let sales = ledger.sales()?;
    let won = sales.iter().filter(|x| x.profit > 0).count();
    let growth = last.profit as f64 / pot as f64 * 100.0;
    let index = (last.index_close / first.index_close - 1.0) * 100.0;
    let _ = write!(
        s,
        "Since {}: {} on {} ({growth:+.1}%), {BENCHMARK} {index:+.1}%\nFinished trades: {}, {won} won",
        first.day,
        money(last.profit),
        money(pot),
        sales.len(),
    );
    if (last.day - first.day).num_days() >= 30 && sales.len() < 30 {
        s.push_str(
            "\nOne month is done, but with fewer than 30 finished trades this result can still be luck.",
        );
    }
    if let Some(reason) = ledger.swing_block()? {
        let _ = write!(s, "\nNo new trades: {reason}.");
    }
    Ok(Some(s))
}

/// Every finished trade, for `munshi swing status`.
pub fn history(ledger: &Ledger) -> Result<String> {
    Ok(ledger
        .sales()?
        .iter()
        .map(|s| format!("Bought {}. {}", s.bought, s.describe()))
        .collect::<Vec<_>>()
        .join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backtest::{self, Rule};
    use crate::swing_book::paise;
    use crate::universe::Spell;

    const TOTAL: f64 = 200_000.0;
    const POT: f64 = 60_000.0;

    /// Repeatable random prices in whole paise, with a rising trend.
    fn walk(seed: u64, days: u64) -> Vec<Bar> {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % 10_000) as f64 / 10_000.0
        };
        let round = |p: f64| (p * 100.0).round() / 100.0;
        let mut close = 100.0 + next() * 900.0;
        (0..days)
            .map(|n| {
                let open = round(close * (1.0 + (next() - 0.5) * 0.012));
                close = round(open * (1.0 + (next() - 0.48) * 0.04));
                Bar {
                    date: NaiveDate::from_ymd_opt(2018, 1, 1).unwrap() + Days::new(n),
                    open,
                    high: round(open.max(close) * (1.0 + next() * 0.01)),
                    low: round(open.min(close) * (1.0 - next() * 0.01)),
                    close,
                }
            })
            .collect()
    }

    /// Runs the live code day by day, buying at each open as the backtest does.
    fn replay(
        prices: &HashMap<String, Vec<Bar>>,
        universe: &Universe,
        benchmark: &str,
        from: NaiveDate,
        to: NaiveDate,
        total: f64,
        pot: f64,
    ) -> Ledger {
        let mut ledger = Ledger::open(std::path::Path::new(":memory:")).unwrap();
        let (limits, pot) = (Limits::new(total), paise(pot));
        let index = &prices[benchmark];
        let start = index.partition_point(|b| b.date < from);
        let end = index.partition_point(|b| b.date <= to);
        ledger.catch_up(prices, &index[..=start], &limits).unwrap();
        for n in start + 1..end {
            let (yesterday, today) = (index[n - 1].date, index[n].date);
            let on = |s: &str| prices[s].iter().find(|b| b.date == today).copied();
            ledger.catch_up(prices, &index[..n], &limits).unwrap();
            let held = ledger.open_trades().unwrap();
            for t in held.iter().filter(|t| t.selling) {
                if let Some(bar) = on(&t.symbol) {
                    ledger
                        .sell_trade(t, after_slippage(paise(bar.open)), today, "time")
                        .unwrap();
                }
            }
            if no_new_trades(&ledger, today).unwrap().is_some() {
                continue;
            }
            let members = universe
                .members(yesterday)
                .into_iter()
                .filter(|s| held.iter().all(|t| t.symbol != *s))
                .map(str::to_owned);
            let found = signals(members, prices, yesterday);
            let Some((symbol, e)) = choose(&ledger, pot, &limits, found).unwrap() else {
                continue;
            };
            let Some(bar) = on(&symbol) else { continue };
            let price = bar.open * (1.0 + SLIPPAGE);
            if bar.open > e.price * 1.005 || bar.open <= e.stop {
                continue;
            }
            let units = size(&ledger, pot, &limits, price, e.stop).unwrap();
            if units == 0 {
                continue;
            }
            let idea = ledger
                .save_idea(
                    &Idea {
                        id: 0,
                        symbol,
                        units,
                        limit: with_slippage(paise(bar.open)),
                        stop: stop_paise(e.stop),
                        signal_day: yesterday,
                        signal_close: e.price,
                        nonce: today.to_string(),
                        expires_at: 1,
                        message_id: None,
                    },
                    today,
                )
                .unwrap();
            assert!(ledger.answer_idea(idea.id, &idea.nonce, true, 0).unwrap());
            ledger
                .open_trade(&idea, with_slippage(paise(bar.open)), today)
                .unwrap();
        }
        ledger
    }

    /// Checks that both give the same finished trades, and returns how many.
    fn assert_same(
        prices: &HashMap<String, Vec<Bar>>,
        universe: &Universe,
        benchmark: &str,
        (from, to): (NaiveDate, NaiveDate),
        (total, pot): (f64, f64),
    ) -> usize {
        let test = backtest::compare(
            Rule::Trend,
            prices,
            universe,
            benchmark,
            from,
            to,
            total,
            pot,
        )
        .unwrap();
        assert_eq!(test.tested.full_stops, 0, "live waits for a person instead");
        let ledger = replay(prices, universe, benchmark, from, to, total, pot);
        let live = ledger.sales().unwrap();
        // The backtest also sells whatever is still open on the last day.
        let open = ledger.open_trades().unwrap().len();
        assert_eq!(live.len() + open, test.tested.trades.len());
        let mut expected = test.tested.trades;
        expected.truncate(live.len());
        expected.sort_by_key(|t| (t.sold, t.bought));
        for (a, b) in live.iter().zip(&expected) {
            assert_eq!(
                (&a.symbol, a.bought, a.sold, a.units),
                (&b.symbol, b.bought, b.sold, i64::from(b.quantity))
            );
            assert!(
                (in_rupees(a.price) - b.sell_price).abs() < 0.021,
                "{a:?} {b:?}"
            );
            assert!((in_rupees(a.profit) - b.profit).abs() < 0.05 * a.units as f64 + 0.05);
        }
        live.len()
    }

    #[test]
    fn live_code_makes_the_same_trades_as_the_backtest() {
        let names: Vec<String> = (0..12).map(|n| format!("S{n}")).collect();
        let mut finished = 0;
        for seed in [7, 1_000, 5_000] {
            let mut prices: HashMap<String, Vec<Bar>> = names
                .iter()
                .zip(seed..)
                .map(|(s, n)| (s.clone(), walk(n, 900)))
                .collect();
            let mut index = walk(99, 900);
            for (n, b) in index.iter_mut().enumerate() {
                // A rising market with a fall in the middle.
                let level = match n {
                    450..600 => 1_050.0 - n as f64,
                    _ => 200.0 + n as f64,
                };
                (b.open, b.high, b.low, b.close) = (level, level + 1.0, level - 1.0, level);
            }
            let period = (index[250].date, index[899].date);
            prices.insert("ETF".into(), index);
            let universe = Universe {
                spells: names
                    .iter()
                    .map(|s| Spell {
                        symbol: s.clone(),
                        start: period.0,
                        end: None,
                    })
                    .collect(),
            };
            finished += assert_same(&prices, &universe, "ETF", period, (TOTAL, POT));
        }
        assert!(finished >= 60, "{finished}");
    }
}
