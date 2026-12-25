//! Swing trading limits from `docs/RISK.md`, as shares of the total budget.
//! A test fails if the two stop matching.

pub const MAX_POSITIONS: usize = 3;
const POSITION_PERCENT: f64 = 10.0;
const TRADE_RISK_PERCENT: f64 = 0.5;
const OPEN_RISK_PERCENT: f64 = 1.5;
const DAILY_HALT_PERCENT: f64 = 1.0;
const FULL_STOP_PERCENT: f64 = 6.0;
/// A buy is dropped if the price has moved this far above the proposal.
pub const MAX_DRIFT_PERCENT: f64 = 0.5;

/// The limits in rupees for one account.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub position: f64,
    pub trade_risk: f64,
    pub open_risk: f64,
    pub daily_halt: f64,
    pub full_stop: f64,
}

impl Limits {
    pub fn new(total_budget: f64) -> Self {
        let part = |percent: f64| total_budget * percent / 100.0;
        Self {
            position: part(POSITION_PERCENT),
            trade_risk: part(TRADE_RISK_PERCENT),
            open_risk: part(OPEN_RISK_PERCENT),
            daily_halt: part(DAILY_HALT_PERCENT),
            full_stop: part(FULL_STOP_PERCENT),
        }
    }

    /// Largest whole number of shares that keeps every limit, or 0.
    /// `open_risk` is the planned loss of positions already held.
    pub fn quantity(&self, entry: f64, stop: f64, open_risk: f64, cash: f64) -> u32 {
        let per_share = entry - stop;
        if !(per_share > 0.0 && stop > 0.0) {
            return 0;
        }
        let risk = self.trade_risk.min(self.open_risk - open_risk);
        let cost = entry + crate::charges::buy(entry);
        // The tiny allowance stops 5.0 being stored as 4.999... and losing a share.
        let shares = (risk / per_share)
            .min(self.position / entry)
            .min(cash / cost)
            + 1e-9;
        if shares >= 1.0 { shares as u32 } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_match_the_risk_document() {
        let doc = include_str!("../docs/RISK.md");
        for row in [
            format!("| Largest swing position | {POSITION_PERCENT}% of total budget |"),
            format!("| Open swing positions | {MAX_POSITIONS} |"),
            format!("| Planned loss per swing trade | {TRADE_RISK_PERCENT}% of total budget |"),
            format!(
                "| Planned loss across open swing trades | {OPEN_RISK_PERCENT}% of total budget |"
            ),
            format!("Swing loss of {DAILY_HALT_PERCENT}% of total budget in one day"),
            format!("Total swing loss of {FULL_STOP_PERCENT}% of total budget"),
            format!("moved more than {MAX_DRIFT_PERCENT}% against you"),
        ] {
            assert!(doc.contains(&row), "docs/RISK.md is missing: {row}");
        }
    }

    #[test]
    fn each_limit_can_be_the_smallest() {
        let l = Limits::new(100_000.0);
        let cash = 30_000.0;
        // The worked example in RISK.md.
        assert_eq!(l.quantity(1_200.0, 1_140.0, 0.0, cash), 8);
        assert_eq!(l.quantity(100.0, 90.0, 0.0, cash), 50); // trade risk, exactly 500
        assert_eq!(l.quantity(100.0, 99.0, 0.0, cash), 100); // position size
        assert_eq!(l.quantity(100.0, 90.0, 1_300.0, cash), 20); // open risk
        assert_eq!(l.quantity(100.0, 90.0, 0.0, 1_000.0), 9); // cash, with charges
    }

    #[test]
    fn no_trade_when_limits_or_prices_do_not_allow_it() {
        let l = Limits::new(100_000.0);
        for (entry, stop, open, cash) in [
            (10_001.0, 9_900.0, 0.0, 30_000.0),
            (100.0, 90.0, 1_500.0, 30_000.0),
            (100.0, 90.0, 9_999.0, 30_000.0),
            (100.0, 90.0, 0.0, 100.0),
            (100.0, 90.0, 0.0, -5.0),
            (100.0, 100.0, 0.0, 30_000.0),
            (100.0, 110.0, 0.0, 30_000.0),
            (100.0, 0.0, 0.0, 30_000.0),
            (f64::NAN, 90.0, 0.0, 30_000.0),
        ] {
            assert_eq!(l.quantity(entry, stop, open, cash), 0, "{entry} {stop}");
        }
    }
}
