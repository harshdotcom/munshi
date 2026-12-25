//! Which companies were in the Nifty 100 on a given day. Testing old years with
//! today's members would only include companies that did well enough to stay.

use anyhow::{Context, Result};
use chrono::NaiveDate;
use serde::Deserialize;
use std::collections::BTreeSet;

const MEMBERS: &str = include_str!("../data/nifty100/members.csv");

#[derive(Debug, Clone, Deserialize)]
pub struct Spell {
    #[serde(rename = "current_symbol")]
    pub symbol: String,
    pub start: NaiveDate,
    /// The first day it was no longer a member.
    pub end: Option<NaiveDate>,
}

pub struct Universe {
    pub spells: Vec<Spell>,
}

impl Universe {
    pub fn nifty_100() -> Result<Self> {
        let spells = csv::Reader::from_reader(MEMBERS.as_bytes())
            .deserialize()
            .collect::<Result<_, _>>()
            .context("the Nifty 100 member list is not valid")?;
        Ok(Self { spells })
    }

    pub fn is_member(&self, symbol: &str, day: NaiveDate) -> bool {
        self.spells
            .iter()
            .any(|s| s.symbol == symbol && s.start <= day && s.end.is_none_or(|end| day < end))
    }

    pub fn members(&self, day: NaiveDate) -> BTreeSet<&str> {
        self.spells
            .iter()
            .filter(|s| s.start <= day && s.end.is_none_or(|end| day < end))
            .map(|s| s.symbol.as_str())
            .collect()
    }

    pub fn symbols(&self) -> BTreeSet<&str> {
        self.spells.iter().map(|s| s.symbol.as_str()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn membership_follows_the_dates() {
        let u = Universe::nifty_100().unwrap();
        let day = |s: &str| s.parse().unwrap();
        for d in ["2015-06-01", "2020-06-01", "2026-11-30"] {
            assert!((100..=102).contains(&u.members(day(d)).len()), "{d}");
        }
        assert!(u.is_member("ACC", day("2023-09-28")));
        assert!(!u.is_member("ACC", day("2023-09-29")));
        assert!(!u.is_member("POLYCAB", day("2026-09-29")));
        assert!(u.is_member("POLYCAB", day("2026-09-30")));
    }
}
