//! Closing prices that need no login: the gold rate from IBJA, the Indian
//! bullion association, and the official index file from NSE.

use crate::{
    digest::{Figures, INDICES, Move, NIFTY_50},
    news::fetch,
};
use anyhow::{Context, Result, bail, ensure};
use chrono::{Days, NaiveDate};

/// Rupees for 10 grams, without GST or making charges.
#[derive(Debug, Clone, PartialEq)]
pub struct Gold {
    pub day: NaiveDate,
    /// IBJA publishes a morning and an evening rate.
    pub evening: bool,
    pub k24: i64,
    pub k22: i64,
    /// The 24K and 22K rates of the day before, at the same time of day.
    pub before: Option<(i64, i64)>,
}

/// The latest gold rate up to `day`.
pub fn gold(day: NaiveDate) -> Result<Gold> {
    let page = fetch("https://ibjarates.com/")?;
    parse_gold(&String::from_utf8_lossy(&page), day)
}

pub fn parse_gold(page: &str, day: NaiveDate) -> Result<Gold> {
    let mut rows: Vec<_> = page.split("<tr").filter_map(gold_row).collect();
    rows.retain(|r| r.0 <= day);
    // Newest first, and the evening before the morning of the same day.
    rows.sort_by(|a, b| b.cmp(a));
    let &(day, evening, k24, k22) = rows.first().context("no gold rate on the page")?;
    let before = rows
        .iter()
        .find(|r| r.0 < day && r.1 == evening)
        .map(|r| (r.2, r.3));
    for (k24, k22) in [Some((k24, k22)), before].into_iter().flatten() {
        // 22K gold is 91.6% pure. Anything else means the page has changed.
        let share = k22 as f64 / k24 as f64;
        ensure!(
            (10_000..10_000_000).contains(&k24) && (0.90..0.93).contains(&share),
            "the gold rates do not look right"
        );
    }
    Ok(Gold {
        day,
        evening,
        k24,
        k22,
        before,
    })
}

fn gold_row(row: &str) -> Option<(NaiveDate, bool, i64, i64)> {
    let (evening, date) = match (cell(row, "PM"), cell(row, "AM")) {
        (Some(date), _) => (true, date),
        (_, date) => (false, date?),
    };
    Some((
        NaiveDate::parse_from_str(&date, "%d/%m/%Y").ok()?,
        evening,
        cell(row, "Gold 999")?.parse().ok()?,
        cell(row, "Gold 916")?.parse().ok()?,
    ))
}

/// The text of the table cell with this label.
fn cell(row: &str, label: &str) -> Option<String> {
    let (_, rest) = row.split_once(&format!("data-label=\"{label}\""))?;
    let (inside, _) = rest.split_once('>')?.1.split_once("</td>")?;
    let mut in_tag = false;
    let text = inside.chars().filter(|c| match c {
        '<' => {
            in_tag = true;
            false
        }
        '>' => {
            in_tag = false;
            false
        }
        _ => !in_tag,
    });
    Some(text.collect::<String>().trim().to_owned())
}

/// NSE's official closing figures for the latest day it has published. NSE
/// publishes late in the evening, so this can be the trading day before.
pub fn official(day: NaiveDate) -> Result<Figures> {
    for back in 0..10 {
        let day = day - Days::new(back);
        let url = format!(
            "https://nsearchives.nseindia.com/content/indices/ind_close_all_{}.csv",
            day.format("%d%m%Y")
        );
        match fetch(&url) {
            Ok(file) => return parse_official(&String::from_utf8_lossy(&file), day),
            // No file: a holiday, a weekend, or not published yet.
            Err(ureq::Error::StatusCode(404)) => {}
            Err(e) => return Err(e.into()),
        }
    }
    bail!("NSE has no closing file for the last 10 days")
}

pub fn parse_official(file: &str, day: NaiveDate) -> Result<Figures> {
    let mut lines = file.lines().map(|l| l.split(',').collect::<Vec<_>>());
    let head = lines.next().context("the NSE file is empty")?;
    let column = |name: &str| {
        head.iter()
            .position(|h| h.trim() == name)
            .with_context(|| format!("the NSE file has no {name}"))
    };
    let (name, date) = (column("Index Name")?, column("Index Date")?);
    let (close, points) = (column("Closing Index Value")?, column("Points Change")?);
    let percent = column("Change(%)")?;
    let date_text = day.format("%d-%m-%Y").to_string();
    let rows: Vec<_> = lines.collect();
    let (mut moves, mut missing) = (Vec::new(), Vec::new());
    for (ours, _, theirs) in INDICES {
        let found = rows
            .iter()
            .find(|r| {
                r.get(name).is_some_and(|n| n.eq_ignore_ascii_case(theirs))
                    && r.get(date) == Some(&date_text.as_str())
            })
            .and_then(|r| {
                let number = |i: usize| r.get(i)?.trim().parse::<f64>().ok();
                let mut found = Move::new(ours, number(close)?, number(points)?)?;
                found.percent = number(percent)?;
                Some(found)
            });
        match found {
            Some(m) => moves.push(m),
            None => missing.push(ours),
        }
    }
    ensure!(
        !missing.contains(&NIFTY_50),
        "the NSE file has no Nifty 50 close"
    );
    Ok(Figures {
        day,
        moves,
        trend: None,
        missing,
        from_kite: false,
    })
}
