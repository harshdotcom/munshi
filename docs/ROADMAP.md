# Roadmap

Each phase starts only after you say so and the previous one has passed.

Munshi is a tool for your own money. Regular investing in an index ETF is the main plan. Swing trading is an experiment. Because no rule has passed its tests, it runs only with simulated money, as the owner chose on 26 December 2026.

| Phase | Build | Pass condition |
|---|---|---|
| **1. Read-only** (done) | Daily summary, budget and reminder | Matches the Kite app for 5 trading days |
| **2. Backtests** (four rules tested, none passed) | [Swing](BACKTEST.md), [strongest 10, weekly dips and trend](RESEARCH.md) | Beats the index ETF after costs in both test periods |
| **3. ETF practice** (now being tried out) | Weekly reminder of the plan you set, approval on Telegram, simulated purchase | 8 weeks with no duplicate orders or limit breaches |
| **4. Wealth report** (built) | Money added, profit and growth next to the index ETF, once a month | Matches the Kite app |
| **5. Real ETF purchases** | You place the order in the Kite app; Munshi checks that it went through | 4 clean weeks, starting with at most 20% of the total budget |
| **6. Swing practice** (built; an experiment with an unproven rule) | At most one trade a week, with a stop-loss that moves up. Simulated money only | Review after 1 month. 6 months ahead of the ETF before relying on it |
| **7. Orders placed by Munshi** (optional) | One order after each approval | Zerodha's written answer, and every test listed below |

[Stock research](RESEARCH.md) and [the agent](AGENT.md) are built alongside Phase 3. They do not hold up the ETF purchases.

## Before Phase 7
Every item marked "blocks live orders" in [OPEN_QUESTIONS.md](OPEN_QUESTIONS.md) must be closed, including Zerodha's written answer.

## No swing rule has passed
All [four results](RESEARCH.md#attempts-so-far) are recorded. Swing practice runs anyway, with simulated money, to learn how the process feels and to test the software.

Do not keep adjusting the rule until it passes, because that usually fits the past and fails in future.

The backtest must include charges and slippage, use only information available on each date, and use the Nifty 100 members of that time. Testing today's members on old data makes results look too good.

## What paper trading proves
Eight weeks shows that the software is reliable. It is too few trades to show that the strategy makes money. One month of swing practice is at most about four or five new trades, so a profit in that month can easily be luck.

## Tests required before live orders
- Every limit in `RISK.md`, at, below and above its value
- Paper mode can never pass `--confirm`
- A fake `kite` program that simulates expired login, timeout, partial fill and rejection
- Approve tapped twice places one order
- Expired approvals and approvals from another account do nothing
- A restart in the middle of an order does not duplicate it
