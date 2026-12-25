//! Zerodha's charges for NSE delivery trades by resident individuals, from
//! https://zerodha.com/charges on 25 December 2026. Brokerage is zero.
//! The backtest applies these rates to every past year.

const STT: f64 = 0.001;
const NSE_TRANSACTION: f64 = 0.000_030_7;
const SEBI: f64 = 10.0 / 1e7;
const STAMP_ON_BUY: f64 = 0.000_15;
const GST: f64 = 0.18;
/// Per share sold per day, whatever the quantity. Includes GST.
const DP_ON_SELL: f64 = 15.34;

fn both_sides(value: f64) -> f64 {
    value * (STT + (NSE_TRANSACTION + SEBI) * (1.0 + GST))
}

pub fn buy(value: f64) -> f64 {
    both_sides(value) + value * STAMP_ON_BUY
}

pub fn sell(value: f64) -> f64 {
    both_sides(value) + DP_ON_SELL
}

#[cfg(test)]
mod tests {
    #[test]
    fn matches_a_hand_calculation() {
        // On 10,000: STT 10, NSE 0.307, SEBI 0.01, GST 0.05706, stamp 1.5.
        assert!((super::buy(10_000.0) - 11.874_06).abs() < 1e-9);
        assert!((super::sell(10_000.0) - 25.714_06).abs() < 1e-9);
    }
}
