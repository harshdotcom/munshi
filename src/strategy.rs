//! The rules under test. Every function sees prices only up to the day being
//! decided, so it cannot use the future. Live proposals will reuse this code.
//!
//! These settings were fixed before any result was seen.

use crate::kite::Bar;
use chrono::Days;

const TREND_DAYS: usize = 200;
const BREAKOUT_DAYS: usize = 20;
const RANGE_DAYS: usize = 14;
const STOP_RANGES: f64 = 2.0;
const STRENGTH_DAYS: usize = 126;
const EXIT_DAYS: usize = 50;
/// Sell a trade that has not made money after this many trading days.
const PATIENCE_DAYS: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Entry {
    pub price: f64,
    pub stop: f64,
    /// Half-year gain, used to choose between several signals on one day.
    pub strength: f64,
}

fn average_close(bars: &[Bar], days: usize) -> Option<f64> {
    let recent = &bars[bars.len().checked_sub(days)?..];
    Some(recent.iter().map(|b| b.close).sum::<f64>() / days as f64)
}

/// The average daily range, including gaps from the previous close.
fn average_range(bars: &[Bar]) -> Option<f64> {
    let recent = &bars[bars.len().checked_sub(RANGE_DAYS + 1)?..];
    let total: f64 = recent
        .windows(2)
        .map(|w| w[1].high.max(w[0].close) - w[1].low.min(w[0].close))
        .sum();
    Some(total / RANGE_DAYS as f64)
}

/// Buy when a share in a long-term uptrend closes above its 20-day high.
pub fn entry(history: &[Bar]) -> Option<Entry> {
    breakout(history, STOP_RANGES)
}

fn breakout(history: &[Bar], stop_ranges: f64) -> Option<Entry> {
    let (today, before) = history.split_last()?;
    let trend = average_close(history, TREND_DAYS)?;
    let high = before[before.len().checked_sub(BREAKOUT_DAYS)?..]
        .iter()
        .map(|b| b.high)
        .fold(f64::MIN, f64::max);
    if today.close <= trend || today.close <= high {
        return None;
    }
    let stop = today.close - stop_ranges * average_range(history)?;
    let past = history[history.len().checked_sub(STRENGTH_DAYS + 1)?].close;
    (stop > 0.0 && stop < today.close).then_some(Entry {
        price: today.close,
        stop,
        strength: today.close / past - 1.0,
    })
}

/// Sell when the trend ends or the trade goes nowhere.
pub fn should_exit(history: &[Bar], bought_at: f64, days_held: usize) -> bool {
    let Some(today) = history.last() else {
        return false;
    };
    let trend_ended = average_close(history, EXIT_DAYS).is_some_and(|avg| today.close < avg);
    trend_ended || (days_held >= PATIENCE_DAYS && today.close <= bought_at)
}

const TREND_STOP_RANGES: f64 = 3.0;

/// Which way the index ETF is moving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Market {
    Up,
    Mixed,
    Down,
}

/// Compares the index ETF with its 50-day and 200-day averages. `None` if
/// there are too few prices to tell.
pub fn market(index: &[Bar]) -> Option<Market> {
    let long = average_close(index, TREND_DAYS)?;
    let price_above = index.last()?.close > long;
    let average_above = average_close(index, EXIT_DAYS)? > long;
    Some(match (price_above, average_above) {
        (true, true) => Market::Up,
        (false, false) => Market::Down,
        _ => Market::Mixed,
    })
}

/// The breakout signal, with room for the stop to follow the price.
pub fn trend_entry(history: &[Bar]) -> Option<Entry> {
    breakout(history, TREND_STOP_RANGES)
}

/// The stop after today's close. It follows the highest close up and never
/// moves down.
pub fn moving_stop(history: &[Bar], highest_close: f64, stop: f64) -> f64 {
    average_range(history).map_or(stop, |range| {
        stop.max(highest_close - TREND_STOP_RANGES * range)
    })
}

/// Sell a trade that has gone nowhere. Its stop handles everything else.
pub fn trend_exit(close: f64, bought_at: f64, days_held: usize) -> bool {
    days_held >= PATIENCE_DAYS && close <= bought_at
}

const DIP_DAYS: usize = 10;
/// Wider than the breakout stop, because a falling share needs more room.
const DIP_STOP_RANGES: f64 = 3.0;
const DIP_MAX_DAYS: usize = 20;

/// True when the index ETF closes above its long-term average.
pub fn market_rising(index: &[Bar]) -> bool {
    match (index.last(), average_close(index, TREND_DAYS)) {
        (Some(today), Some(average)) => today.close > average,
        _ => false,
    }
}

fn earlier_closes(history: &[Bar]) -> Option<impl Iterator<Item = f64>> {
    let (_, before) = history.split_last()?;
    let recent = &before[before.len().checked_sub(DIP_DAYS)?..];
    Some(recent.iter().map(|b| b.close))
}

/// Buy when a share in a long-term uptrend closes below its last 10 closes.
pub fn dip_entry(history: &[Bar]) -> Option<Entry> {
    let today = history.last()?;
    let lowest = earlier_closes(history)?.fold(f64::MAX, f64::min);
    if today.close <= average_close(history, TREND_DAYS)? || today.close >= lowest {
        return None;
    }
    let stop = today.close - DIP_STOP_RANGES * average_range(history)?;
    let past = history[history.len().checked_sub(STRENGTH_DAYS + 1)?].close;
    (stop > 0.0 && stop < today.close).then_some(Entry {
        price: today.close,
        stop,
        strength: today.close / past - 1.0,
    })
}

/// Sell when the share closes above its last 10 closes, or after 20 days.
pub fn dip_exit(history: &[Bar], days_held: usize) -> bool {
    let recovered = history.last().is_some_and(|today| {
        earlier_closes(history).is_some_and(|c| today.close > c.fold(f64::MIN, f64::max))
    });
    recovered || days_held >= DIP_MAX_DAYS
}

/// Gain over the past year, leaving out the latest month. `None` if there was
/// no price near either date, for example for a recent listing.
pub fn year_strength(history: &[Bar]) -> Option<f64> {
    let today = history.last()?.date;
    let close_before = |days: u64| {
        let target = today - Days::new(days);
        let bar = history[..history.partition_point(|b| b.date <= target)].last()?;
        ((target - bar.date).num_days() <= 10).then_some(bar.close)
    };
    Some(close_before(30)? / close_before(365)? - 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn bars(closes: impl IntoIterator<Item = f64>) -> Vec<Bar> {
        let start = NaiveDate::from_ymd_opt(2020, 1, 1).unwrap();
        closes
            .into_iter()
            .enumerate()
            .map(|(i, c)| Bar {
                date: start + Days::new(i as u64),
                open: c,
                high: c + 1.0,
                low: c - 1.0,
                close: c,
            })
            .collect()
    }

    /// Flat at 100, then one close at `last`.
    fn flat_then(last: f64) -> Vec<Bar> {
        bars(std::iter::repeat_n(100.0, 220).chain([last]))
    }

    #[test]
    fn buys_only_above_the_old_high() {
        assert_eq!(entry(&flat_then(101.0)), None);
        let e = entry(&flat_then(105.0)).unwrap();
        // Thirteen ranges of 2 and one of 6 (from 100 to 106).
        assert!((e.stop - (105.0 - 2.0 * 32.0 / 14.0)).abs() < 1e-9);
        assert!((e.strength - 0.05).abs() < 1e-9);
    }

    #[test]
    fn needs_an_uptrend_and_enough_history() {
        let falling = bars((0..230).map(|i| 400.0 - i as f64).chain([200.0]));
        assert_eq!(entry(&falling), None);
        assert_eq!(entry(&flat_then(105.0)[22..]), None);
        assert_eq!(entry(&[]), None);
    }

    #[test]
    fn sells_when_the_trend_ends_or_nothing_happens() {
        assert!(should_exit(&flat_then(95.0), 90.0, 1));
        assert!(!should_exit(&flat_then(105.0), 110.0, 29));
        assert!(should_exit(&flat_then(105.0), 110.0, 30));
        assert!(!should_exit(&flat_then(105.0), 104.0, 90));
    }

    #[test]
    fn dip_buys_a_short_fall_in_a_rising_share_and_sells_the_recovery() {
        let up = |i: i32| 100.0 + f64::from(i);
        let rising: Vec<f64> = (0..250).map(up).collect();
        assert_eq!(dip_entry(&bars(rising.clone())), None, "no dip");
        let mut dip = rising.clone();
        dip.push(335.0); // below the last 10 closes (340 to 349), far above the trend
        let entry = dip_entry(&bars(dip.clone())).unwrap();
        assert_eq!(entry.price, 335.0);
        assert!(entry.stop < 335.0);
        assert!(!dip_exit(&bars(dip.clone()), 5));
        assert!(dip_exit(&bars(dip.clone()), 20), "time is up");
        dip.push(350.0); // above the last 10 closes
        assert!(dip_exit(&bars(dip), 5));
        let mut crash = rising;
        crash.push(150.0); // also below the 200-day average
        assert_eq!(dip_entry(&bars(crash)), None);
    }

    #[test]
    fn market_direction_needs_both_averages() {
        let line = |f: &dyn Fn(f64) -> f64| bars((0..200).map(|i| f(f64::from(i))));
        assert_eq!(market(&line(&|i| 100.0 + i)), Some(Market::Up));
        assert_eq!(market(&line(&|i| 400.0 - i)), Some(Market::Down));
        let mut fell = line(&|i| 100.0 + i);
        fell.last_mut().unwrap().close = 50.0;
        assert_eq!(market(&fell), Some(Market::Mixed));
        assert_eq!(market(&fell[1..]), None);
    }

    #[test]
    fn the_stop_follows_the_price_up_but_never_down() {
        // Every daily range is 2, so three ranges are 6.
        let flat = bars(std::iter::repeat_n(100.0, 20));
        assert_eq!(moving_stop(&flat, 110.0, 90.0), 104.0);
        assert_eq!(moving_stop(&flat, 100.0, 97.0), 97.0);
        assert_eq!(moving_stop(&flat[..5], 110.0, 90.0), 90.0);
        let e = trend_entry(&flat_then(105.0)).unwrap();
        assert!((e.stop - (105.0 - 3.0 * 32.0 / 14.0)).abs() < 1e-9);
        assert!(trend_exit(100.0, 100.0, 30));
        assert!(!trend_exit(100.0, 100.0, 29) && !trend_exit(100.1, 100.0, 90));
    }

    #[test]
    fn market_must_be_above_its_average() {
        assert!(market_rising(&bars((0..200).map(|i| 100.0 + f64::from(i)))));
        assert!(!market_rising(&bars(
            (0..200).map(|i| 400.0 - f64::from(i))
        )));
        assert!(!market_rising(&bars(
            (0..199).map(|i| 100.0 + f64::from(i))
        )));
    }

    #[test]
    fn year_strength_skips_the_latest_month_and_new_listings() {
        // 100 for 40 days, then 150, then 999 during the latest month.
        let prices = (0..=370).map(|i| match i {
            0..40 => 100.0,
            40..=340 => 150.0,
            _ => 999.0,
        });
        let all = bars(prices);
        assert!((year_strength(&all).unwrap() - 0.5).abs() < 1e-9);
        assert!(year_strength(&all[5..]).is_some());
        assert_eq!(year_strength(&all[6..]), None);
        assert_eq!(year_strength(&[]), None);
    }
}
