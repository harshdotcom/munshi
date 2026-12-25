//! Budget limits in rupees. `docs/RISK.md` is the source of truth, and a test
//! fails if these values stop matching it.

pub const DAILY_BUDGET: i64 = 1_000;
pub const DAILY_LONG_TERM: i64 = 700;
pub const DAILY_SWING: i64 = 300;
pub const TOTAL_BUDGET: i64 = 50_000;

const _: () = assert!(DAILY_LONG_TERM + DAILY_SWING == DAILY_BUDGET);
const _: () = assert!(TOTAL_BUDGET % DAILY_BUDGET == 0);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::rupees;

    #[test]
    fn limits_match_the_risk_document() {
        let doc = include_str!("../docs/RISK.md");
        let r = |v: i64| rupees(v.into()).trim_end_matches(".00").to_owned();
        for row in [
            format!("| New budget | {} per trading day |", r(DAILY_BUDGET)),
            format!("| Total budget | {} |", r(TOTAL_BUDGET)),
            format!(
                "| Split | {} long-term, {} swing |",
                r(DAILY_LONG_TERM),
                r(DAILY_SWING)
            ),
        ] {
            assert!(doc.contains(&row), "docs/RISK.md is missing: {row}");
        }
    }
}
