# Roadmap

Each phase starts only after you say so and the previous one has passed.

Munshi is a tool for your own money. Regular investing in an index ETF is the main plan. Swing trading is an experiment that stays off until a rule passes its tests.

| Phase | Build | Pass condition |
|---|---|---|
| **1. Read-only** (done) | Daily summary, budget and reminder | Matches the Kite app for 5 trading days |
| **2. Backtests** (three rules tested, none passed) | [Swing](BACKTEST.md), [strongest 10 and weekly dips](RESEARCH.md) | Beats the index ETF after costs in both test periods |
| **3. ETF practice** (now being tried out) | Weekly reminder of the plan you set, approval on Telegram, simulated purchase | 8 weeks with no duplicate orders or limit breaches |
| **4. Wealth report** (built) | Money added, profit and growth next to the index ETF, once a month | Matches the Kite app |
| **5. Real ETF purchases** | You place the order in the Kite app; Munshi checks that it went through | 4 clean weeks, starting with at most 20% of the total budget |
| **6. Swing practice** (only if a rule passes phase 2) | At most one proposal a week, with stop-loss tracking | 6 months, still ahead of the ETF |
| **7. Orders placed by Munshi** (optional) | One order after each approval | Zerodha's written answer, and every test listed below |

[Stock research](RESEARCH.md) and [the agent](AGENT.md) are built alongside Phase 3. They do not hold up the ETF purchases.

## Before Phase 7
Every item marked "blocks live orders" in [OPEN_QUESTIONS.md](OPEN_QUESTIONS.md) must be closed, including Zerodha's written answer.

## No swing rule has passed
All [three results](RESEARCH.md#attempts-so-far) are recorded. Swing trading can return only if a different rule passes the same tests.

Do not keep adjusting the rule until it passes, because that usually fits the past and fails in future.

The backtest must include charges and slippage, use only information available on each date, and use the Nifty 100 members of that time. Testing today's members on old data makes results look too good.

## What paper trading proves
Eight weeks shows that the software is reliable. It is too few trades to show that the strategy makes money.

## Tests required before live orders
- Every limit in `RISK.md`, at, below and above its value
- Paper mode can never pass `--confirm`
- A fake `kite` program that simulates expired login, timeout, partial fill and rejection
- Approve tapped twice places one order
- Expired approvals and approvals from another account do nothing
- A restart in the middle of an order does not duplicate it
