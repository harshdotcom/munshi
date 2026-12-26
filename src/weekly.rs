//! The weekly long-term purchase: propose, wait for your answer, check again,
//! then record a practice order. There is no code here to send a real one.

use crate::{
    charges,
    config::Config,
    kite::{Kite, KiteError, Quote},
    ledger::Ledger,
    proposals::{Closed, NewProposal, Proposal},
    report::rupees,
};
use anyhow::{Context, Result};
use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveTime, TimeZone};
use rust_decimal::Decimal;
use std::thread;

pub(crate) type Time = DateTime<FixedOffset>;

const ANSWER_MINUTES: i64 = 30;
/// A price older than this means the market is closed or the feed is stuck.
const FRESH_MINUTES: i64 = 10;
/// Longest single wait for a reply, in seconds.
const POLL_SECONDS: i64 = 25;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Approve(String),
    Reject(String),
    Stop,
}

/// Where proposals go and answers come from: Telegram now, WhatsApp later.
/// Only events from the linked owner may be returned.
pub trait Messenger {
    fn say(&self, text: &str) -> Result<()>;
    /// Sends a proposal with Approve and Reject. Returns the message number.
    fn ask(&self, text: &str, nonce: &str) -> Result<i64>;
    /// Replaces a proposal with its outcome and removes the buttons.
    fn finish(&self, message: i64, text: &str) -> Result<()>;
    /// New events from `offset`, and the offset to use next time.
    fn poll(&self, offset: i64, wait_seconds: i64) -> Result<(Vec<Event>, i64)>;
}

/// Handles messages that arrived while Munshi was not running.
pub fn check_inbox(ledger: &Ledger, chat: &dyn Messenger) -> Result<()> {
    receive(ledger, chat, 0).map(|_| ())
}

/// Reads new events and acts on Stop. The offset is saved last, so a crash
/// repeats an event instead of losing it. Repeats have no effect.
fn receive(ledger: &Ledger, chat: &dyn Messenger, wait: i64) -> Result<Vec<Event>> {
    let old = ledger.inbox_offset()?;
    let (events, next) = chat.poll(old, wait)?;
    if events.contains(&Event::Stop) {
        ledger.set_paused(true)?;
        chat.say(
            "Paused. No new purchases or ideas. Stop-losses of practice trades keep working. To restart, run on your Mac: munshi resume",
        )?;
    }
    if next != old {
        ledger.set_inbox_offset(next)?;
    }
    Ok(events)
}

/// Runs one weekly check and returns a line describing what happened.
pub fn run(
    kite: &Kite,
    ledger: &mut Ledger,
    chat: &dyn Messenger,
    config: &Config,
    clock: &dyn Fn() -> Time,
) -> Result<String> {
    check_inbox(ledger, chat)?;
    clean_up(ledger, chat, clock())?;
    if ledger.is_paused()? {
        return Ok("Paused. Run `munshi resume` to restart.".into());
    }
    let proposal = match ledger.open_proposal()? {
        Some(open) => open,
        None => match create(kite, ledger, chat, config, clock())? {
            Ok(new) => new,
            Err(reason) => return Ok(reason),
        },
    };
    let outcome = wait_for_answer(kite, ledger, chat, &proposal, clock)?;
    if let Some(message) = proposal.message_id {
        chat.finish(message, &format!("{}\n\n{outcome}", title(&proposal)))?;
    }
    Ok(outcome)
}

/// Closes proposals left by an earlier run that stopped early.
fn clean_up(ledger: &Ledger, chat: &dyn Messenger, now: Time) -> Result<()> {
    let close = |p: Proposal, how, text: &str| -> Result<()> {
        ledger.close(p.id, how, text)?;
        match p.message_id {
            Some(message) => chat.finish(message, &format!("{}\n\n{text}", title(&p))),
            None => Ok(()),
        }
    };
    if let Some(p) = ledger.interrupted_proposal()? {
        close(
            p,
            Closed::Blocked,
            "Not bought: Munshi was interrupted after you approved.",
        )?;
    }
    if let Some(p) = ledger.open_proposal()?
        && p.expires_at <= now.timestamp()
    {
        close(p, Closed::Expired, "Expired. Nothing was bought.")?;
    }
    Ok(())
}

/// Makes and sends this week's proposal, or explains why there is none.
fn create(
    kite: &Kite,
    ledger: &mut Ledger,
    chat: &dyn Messenger,
    config: &Config,
    now: Time,
) -> Result<std::result::Result<Proposal, String>> {
    let rules = config.budget.context("no [budget] in your settings")?;
    let start = ledger
        .start_day()?
        .context("the budget has not started; run `munshi budget start`")?;
    let iso = now.iso_week();
    let week = format!("{}-W{:02}", iso.year(), iso.week());
    if ledger.week_is_done(&week)? {
        return Ok(Err("This week's plan is already done.".into()));
    }
    let Some(symbol) = config.etf() else {
        return Ok(Err(
            "No ETF is set. Munshi does not choose one for you. Add your own choice \
             as `etf` under [long_term] in your settings."
                .into(),
        ));
    };
    let quote = kite.quote(symbol)?;
    if !is_live(&quote, now) {
        return Ok(Err(
            "The market is closed, so the weekly plan is not due now.".into(),
        ));
    }
    ledger.accrue(&kite.trading_days(start, now.date_naive())?, &rules)?;

    let available = ledger.available()?;
    // The same 0.5% that RISK.md allows the price to move.
    let limit = quote.price * 1_005 / 1_000;
    let units = affordable(available, limit);
    if units == 0 {
        return Ok(Err(format!(
            "The available budget, {}, cannot buy one unit of {symbol}.",
            money(available)
        )));
    }
    let nonce = crate::telegram::link_code()?;
    let expires = now + Duration::minutes(ANSWER_MINUTES);
    let mut p = ledger.propose(&NewProposal {
        week: &week,
        symbol,
        units,
        price: quote.price,
        limit,
        nonce: &nonce,
        expires_at: expires.timestamp(),
    })?;
    let value = units * quote.price;
    let text = format!(
        "{}\n\nYou chose this ETF and budget in your settings.\nCost: about {} plus about {} charges\nHighest price accepted: {}\n\
         Budget left after this: about {}\n\n\
         No stop-loss. Its value can fall and stay down for years.\n\
         Expires at {} IST. No answer means no purchase.",
        title(&p),
        money(value),
        money(charge(value)),
        money(limit),
        money(available - value - charge(value)),
        expires.format("%H:%M"),
    );
    match chat.ask(&text, &nonce) {
        Ok(message) => {
            ledger.set_message(p.id, message)?;
            p.message_id = Some(message);
            Ok(Ok(p))
        }
        Err(e) => {
            ledger.close(p.id, Closed::Blocked, "the message could not be sent")?;
            Err(e)
        }
    }
}

/// How a proposal ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answer {
    Approved,
    Rejected,
    Expired,
    Stopped,
}

/// Saves an answer if it belongs to the proposal, and says whether it did.
type Record<'a> = &'a dyn Fn(&Ledger, &str, bool, i64) -> Result<bool>;

/// Waits for the owner to answer one proposal.
pub(crate) fn wait(
    ledger: &Ledger,
    chat: &dyn Messenger,
    expires_at: i64,
    clock: &dyn Fn() -> Time,
    record: Record,
) -> Result<Answer> {
    loop {
        let left = expires_at - clock().timestamp();
        if left <= 0 {
            return Ok(Answer::Expired);
        }
        let events = match receive(ledger, chat, left.min(POLL_SECONDS)) {
            Ok(events) => events,
            Err(e) => {
                // A short network problem must not lose the proposal.
                eprintln!("{e:#}");
                thread::sleep(std::time::Duration::from_secs(5));
                continue;
            }
        };
        // Stop wins over an approval that arrives with it.
        if ledger.is_paused()? {
            return Ok(Answer::Stopped);
        }
        for event in events {
            let (nonce, approve) = match &event {
                Event::Approve(n) => (n, true),
                Event::Reject(n) => (n, false),
                Event::Stop => continue,
            };
            if record(ledger, nonce, approve, clock().timestamp())? {
                return Ok(if approve {
                    Answer::Approved
                } else {
                    Answer::Rejected
                });
            }
        }
    }
}

fn wait_for_answer(
    kite: &Kite,
    ledger: &mut Ledger,
    chat: &dyn Messenger,
    p: &Proposal,
    clock: &dyn Fn() -> Time,
) -> Result<String> {
    let answer = wait(ledger, chat, p.expires_at, clock, &|l, nonce, yes, now| {
        l.answer(p.id, nonce, yes, now)
    })?;
    let (how, text) = match answer {
        Answer::Rejected => return Ok("Rejected. Nothing was bought this week.".into()),
        Answer::Expired => (Closed::Expired, "Expired. Nothing was bought.".to_owned()),
        Answer::Stopped => (Closed::Blocked, "Stopped. Nothing was bought.".to_owned()),
        Answer::Approved => match buy(kite, ledger, p, clock)? {
            Ok(done) => return Ok(done),
            Err(reason) => (Closed::Blocked, format!("Not bought: {reason}")),
        },
    };
    ledger.close(p.id, how, &text)?;
    Ok(text)
}

/// Checks everything again, then records the practice order.
fn buy(
    kite: &Kite,
    ledger: &mut Ledger,
    p: &Proposal,
    clock: &dyn Fn() -> Time,
) -> Result<std::result::Result<String, String>> {
    let quote = match kite.quote(&p.symbol) {
        Ok(quote) => quote,
        Err(e @ KiteError::NotLoggedIn) => return Ok(Err(e.to_string())),
        Err(e) => return Ok(Err(format!("the price could not be checked ({e})."))),
    };
    if !is_live(&quote, clock()) {
        return Ok(Err("the market is closed or the price is old.".into()));
    }
    if quote.price > p.limit {
        return Ok(Err(format!(
            "the price rose to {}, above your limit of {}.",
            money(quote.price),
            money(p.limit)
        )));
    }
    let value = p.units * quote.price;
    let cost = value + charge(value);
    if cost > ledger.available()? {
        return Ok(Err("it no longer fits the budget.".into()));
    }
    ledger.fill(p.id, quote.price, charge(value))?;
    Ok(Ok(format!(
        "Practice purchase recorded: {} × {} at {}, {} with charges. No real money was used.",
        p.units,
        p.symbol,
        money(quote.price),
        money(cost)
    )))
}

/// True if this traded in the last few minutes of normal market hours.
/// This also covers holidays, when the last trade is from an earlier day.
pub(crate) fn is_live(quote: &Quote, now: Time) -> bool {
    let time = |h, m| NaiveTime::from_hms_opt(h, m, 0).expect("valid time");
    let open = (time(9, 15)..time(15, 30)).contains(&now.time());
    let traded = quote
        .last_trade
        .and_then(|t| now.timezone().from_local_datetime(&t).single());
    open && traded.is_some_and(|t| {
        let age = now - t;
        // Allow for a small difference between the two clocks.
        age >= Duration::minutes(-1) && age <= Duration::minutes(FRESH_MINUTES)
    })
}

/// Units that fit the budget at the limit price, with charges.
fn affordable(available: i64, limit: i64) -> i64 {
    if available <= 0 || limit <= 0 {
        return 0;
    }
    let mut units = available / limit;
    while units > 0 && units * limit + charge(units * limit) > available {
        units -= 1;
    }
    units
}

/// Estimated charges in paise, rounded up. Uses the rates for shares, which
/// are not lower than those for ETFs.
fn charge(value: i64) -> i64 {
    (charges::buy(value as f64 / 100.0) * 100.0).ceil() as i64
}

fn title(p: &Proposal) -> String {
    format!(
        "PRACTICE: no real money\nYour weekly plan: {} × {} at about {}",
        p.units,
        p.symbol,
        money(p.price)
    )
}

pub fn money(paise: i64) -> String {
    rupees(Decimal::new(paise, 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_always_fit_with_charges() {
        for available in (0..500_000).step_by(997) {
            for limit in [1, 99, 28_140, 499_999] {
                let u = affordable(available, limit);
                let cost = |u: i64| u * limit + charge(u * limit);
                assert!(u == 0 || cost(u) <= available);
                assert!(cost(u + 1) > available, "one more would fit");
            }
        }
        assert_eq!(affordable(-5, 100), 0);
    }

    #[test]
    fn only_recent_trades_in_market_hours_are_live() {
        let live = |now: &str, last: &str| {
            let quote = Quote {
                price: 100,
                last_trade: Some(last.parse().unwrap()),
            };
            is_live(&quote, format!("{now}+05:30").parse().unwrap())
        };
        assert!(live("2026-12-28T10:00:00", "2026-12-28T09:59:00"));
        assert!(!live("2026-12-28T10:00:00", "2026-12-28T09:49:00"));
        assert!(!live("2026-12-28T10:00:00", "2026-12-24T10:00:00"));
        assert!(!live("2026-12-28T15:31:00", "2026-12-28T15:29:59"));
        assert!(!live("2026-12-28T09:10:00", "2026-12-28T09:08:00"));
        assert!(!live("2026-12-28T10:00:00", "2026-12-28T11:00:00"));
    }
}
