# Roadmap

Each phase starts only after you say so and the previous one has passed.

| Phase | Build | Pass condition |
|---|---|---|
| **0. Idea** (written) | These documents | You accept [RISK.md](RISK.md) |
| **1. Read-only** (done, final check against the Kite app) | Kite wrapper, budget ledger, Telegram daily summary | Matches the Kite app for 5 trading days |
| **2. Backtest** (done: the swing rule failed) | [Swing rule on past prices](BACKTEST.md); the long-term part is the index ETF it must beat | Swing beats a Nifty index ETF after costs, on data not used to tune it |
| **3. Practice** (built, now being tried out) | Weekly ETF proposal, approval on Telegram, simulated purchase | 8 weeks with no duplicate orders or limit breaches |
| **4. Small live** | Real orders capped at 20% of the total budget, long-term first | 4 clean weeks |
| **5. Full use** | The full budget, then WhatsApp | Monthly review |

[Stock research](RESEARCH.md) and [the agent](AGENT.md) are built alongside Phase 3. They do not hold up the ETF purchases.

## Before Phase 4
Every item marked "blocks live orders" in [OPEN_QUESTIONS.md](OPEN_QUESTIONS.md) must be closed, including Zerodha's written answer.

## The backtest failed
The [result](BACKTEST.md) was far behind the index ETF. Phase 3 therefore covers the long-term part only. Swing trading can return only if a different rule passes the same test.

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
