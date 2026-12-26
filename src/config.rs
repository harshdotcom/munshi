//! Personal settings. They live in the user's data folder, not the repository.

use crate::{ai::Access, paths};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

const EXAMPLE: &str = include_str!("../config.example.toml");

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub budget: Option<BudgetRules>,
    #[serde(default)]
    long_term: LongTerm,
    #[serde(default)]
    kite: KiteSettings,
    #[serde(default)]
    ai: AiSettings,
}

/// Budget settings, in whole rupees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BudgetRules {
    pub daily: i64,
    pub total: i64,
    pub long_term_percent: i64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct KiteSettings {
    path: Option<PathBuf>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct AiSettings {
    #[serde(default, rename = "use")]
    order: Vec<Access>,
    path: Option<PathBuf>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct LongTerm {
    etf: Option<String>,
}

impl BudgetRules {
    /// Splits an amount into long-term and swing shares that always add up.
    pub fn split(&self, amount: i64) -> (i64, i64) {
        let long_term = amount * self.long_term_percent / 100;
        (long_term, amount - long_term)
    }

    fn check(&self) -> Result<()> {
        // The ceiling only catches typing mistakes and keeps the maths in range.
        ensure!(
            (1..=1_000_000_000).contains(&self.total),
            "budget.total must be between 1 and 1000000000"
        );
        ensure!(
            (1..=self.total).contains(&self.daily),
            "budget.daily must be at least 1 and no more than budget.total"
        );
        ensure!(
            (0..=100).contains(&self.long_term_percent),
            "budget.long_term_percent must be between 0 and 100"
        );
        Ok(())
    }
}

impl Config {
    /// Reads the settings. A missing file means no budget and default paths.
    pub fn load() -> Result<Self> {
        Self::read(&path()?)
    }

    pub fn read(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).with_context(|| format!("check {}", path.display())),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    fn parse(text: &str) -> Result<Self> {
        let config: Self = toml::from_str(text)?;
        if let Some(budget) = &config.budget {
            budget.check()?;
        }
        ensure!(
            config
                .etf()
                .unwrap_or_default()
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()),
            "long_term.etf must be an NSE symbol such as NIFTYBEES"
        );
        Ok(config)
    }

    /// The ETF the owner chose. There is no default: Munshi never picks one.
    pub fn etf(&self) -> Option<&str> {
        self.long_term.etf.as_deref().filter(|s| !s.is_empty())
    }

    /// How to reach Claude, first choice first. Empty means AI is off.
    pub fn ai_order(&self) -> &[Access] {
        &self.ai.order
    }

    pub fn claude_bin(&self) -> Result<PathBuf> {
        match &self.ai.path {
            Some(path) => {
                ensure!(path.is_absolute(), "ai.path must be a full path");
                Ok(path.clone())
            }
            None => Ok(paths::home()?.join(".local/bin/claude")),
        }
    }

    /// Background jobs have a minimal PATH, so this is always a full path.
    pub fn kite_bin(&self) -> Result<PathBuf> {
        match &self.kite.path {
            Some(path) => {
                ensure!(path.is_absolute(), "kite.path must be a full path");
                Ok(path.clone())
            }
            None => Ok(paths::home()?.join(".local/bin/kite")),
        }
    }
}

pub fn path() -> Result<PathBuf> {
    Ok(paths::data_dir()?.join("config.toml"))
}

/// Writes the example settings, but never over an existing file.
pub fn create(path: &Path) -> Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("cannot create {}", path.display()))?;
    file.write_all(EXAMPLE.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_is_valid_and_is_never_overwritten() {
        assert!(Config::parse(EXAMPLE).unwrap().budget.is_some());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        create(&path).unwrap();
        fs::write(&path, "mine").unwrap();
        assert!(create(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
    }

    #[test]
    fn budget_is_optional_but_mistakes_are_refused() {
        assert!(Config::parse("").unwrap().budget.is_none());
        for bad in [
            "daily = 0\ntotal = 100\nlong_term_percent = 70",
            "daily = 200\ntotal = 100\nlong_term_percent = 70",
            "daily = 10\ntotal = 100\nlong_term_percent = 101",
            "daily = 10\ntotal = 100\nlong_term_percent = -1",
            "daily = 10\ntotal = 100",
            "daily = 10\ntotal = 100\nlong_term_percent = 70\ntypo = 1",
        ] {
            assert!(Config::parse(&format!("[budget]\n{bad}")).is_err(), "{bad}");
        }
    }

    #[test]
    fn etf_has_no_default_and_must_look_like_a_symbol() {
        let etf = |s: &str| Config::parse(s).map(|c| c.etf().map(str::to_owned));
        assert_eq!(etf("").unwrap(), None);
        assert_eq!(etf("[long_term]\netf = \"\"").unwrap(), None);
        assert_eq!(
            etf("[long_term]\netf = \"SETFNIF50\"").unwrap(),
            Some("SETFNIF50".to_owned())
        );
        assert!(etf("[long_term]\netf = \"nifty bees\"").is_err());
    }

    #[test]
    fn ai_is_off_until_chosen_and_keeps_the_order() {
        assert!(Config::parse(EXAMPLE).unwrap().ai_order().is_empty());
        let order = |s: &str| Config::parse(s).map(|c| c.ai_order().to_vec());
        assert_eq!(
            order("[ai]\nuse = [\"subscription\", \"key\"]").unwrap(),
            [Access::Subscription, Access::Key]
        );
        assert!(order("[ai]\nuse = [\"openai\"]").is_err());
    }

    #[test]
    fn split_always_adds_up() {
        let rules = BudgetRules {
            daily: 1,
            total: 1,
            long_term_percent: 33,
        };
        for amount in 0..500 {
            let (long_term, swing) = rules.split(amount);
            assert_eq!(long_term + swing, amount);
        }
    }

    #[test]
    fn kite_path_must_be_full() {
        let bin = |s| Config::parse(s).unwrap().kite_bin();
        assert!(bin("[kite]\npath = \"kite\"").is_err());
        assert_eq!(
            bin("[kite]\npath = \"/x/kite\"").unwrap(),
            Path::new("/x/kite")
        );
        assert!(bin("").unwrap().ends_with(".local/bin/kite"));
    }
}
