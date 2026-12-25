# Backtest

The backtest asks one question: after costs, would the swing rule have beaten simply holding an index ETF (NIFTYBEES)? If not, Munshi stays long-term only.

**Status: built and tested on made-up prices. It has not been run on real prices yet.**

## Run it
```bash
kite auth login
munshi prices download     # several minutes; safe to stop and run again
munshi backtest            # 2015 to 2021
munshi backtest --final    # 2022 to November 2026; run this once
```

Add `--total 200000` to test another total budget. Fixed costs hurt small accounts more, so the answer can change with the amount.

The final period is kept aside. Looking at it, changing the rule and running it again would no longer be a fair test, so Munshi counts each run.

## The rule
| Step | Setting |
|---|---|
| Trend | Close above the 200-day average |
| Signal | Close above the highest price of the previous 20 days |
| Stop-loss | Two average daily ranges (14 days) below the close |
| Choice between signals | Largest gain over 126 trading days |
| Sell | Close below the 50-day average, or no profit after 30 trading days |

These were chosen before seeing any result. Size and loss limits come from [RISK.md](RISK.md), using the same code that will size live proposals.

## How it stays honest
- **No looking ahead.** Signals use prices up to that day's close and trade at the next open. A test changes all future prices and checks that past trades stay the same.
- **Past members.** Each day uses the companies that were in the Nifty 100 [on that day](../data/nifty100/README.md), including ones that later left.
- **Costs.** Every trade pays [Zerodha's charges](https://zerodha.com/charges) as of 25 December 2026, plus 0.1% for slippage.
- **Gaps.** If a share opens below its stop, it sells at that lower open.
- **Missing data is reported.** Below 95% coverage or 30 trades, the result is "not enough to judge".

## Known limits
- Dividends from swing shares are not counted, which slightly understates swing results. The ETF reinvests its dividends.
- A few delisted companies have no prices on Kite, which may flatter swing results.
- Kite's adjusted prices may not account for every demerger. Large overnight moves are listed for checking.
- Today's charges are applied to every year, and income tax is not included.
- Every signal is assumed to be approved. After a full stop, the review is assumed to take 20 trading days.
- A good past result does not promise a future profit.
