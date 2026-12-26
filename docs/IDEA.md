# The idea

Munshi reads your own data and reminds you of the plan you set, with the cost and risk. You tap Approve or Reject. The swing parts below run only with simulated money, because no rule has passed its tests.

## A normal trading day
| When | What happens | Your part |
|---|---|---|
| Before market open | Telegram reminds you to log in | Run `kite auth login` |
| Market hours | It checks holdings, stop-losses and prices | None |
| When a rule matches | It sends a proposal showing the risk | Approve or Reject |
| After approval | It re-checks price and risk, buys, then sets the stop-loss | None |
| After market close | It sends a summary and scans for the next day | Read it |

Most days should have no swing proposal. That is normal, not a fault.

## The daily budget
Each trading day, Munshi may use a little more of the cash already in your Kite account. You choose the daily amount, the total, and the split between long-term and swing. Unused budget carries forward. New budget stops once it reaches your total.

If Kite holds less cash than the budget allows, the actual cash is the limit.

## Long-term part
- Buys broad index ETFs once a week, using that week's long-term budget
- Asks once a week, on the first market day you answer. If you miss it, it asks again the next day
- Has no stop-loss, because it is meant to be held through market falls
- Buys NIFTYBEES unless you choose another ETF in your settings

## Swing part
- Looks at Nifty 100 shares after market close, using daily prices
- First rule to test: the share is in a long-term uptrend and closes above its 20-day high
- Sets the stop-loss from how much the share normally moves
- Proposes a sale when the trend ends or the trade goes nowhere
- Starts only once the swing budget can pay for one full-size position

This rule **failed its [backtest](BACKTEST.md)**, and so did [a later one](RESEARCH.md#third-swing-rule-trend-with-a-market-check), which swing practice uses with simulated money.

## What AI does
| Claude can | Claude cannot |
|---|---|
| Explain a proposal in plain language | Create a trade outside the rules |
| Flag news or results that add risk | Raise the size or change a limit |
| Veto a proposal, with its reason logged | Approve or place an order |
| Suggest new rules to backtest | Start using a new rule |

If Claude is unavailable, the proposal still arrives, marked "no AI review". The full design is in [AGENT.md](AGENT.md).

## Sample messages
**Swing proposal**
> **BUY 8 × ABC at ₹1,200 = ₹9,600** (swing)
> Stop ₹1,140 · planned loss if hit: **₹480 + charges** (a price gap can make it larger)
> Why: uptrend, 20-day breakout
> Open risk after this: ₹960 of ₹1,500
> [Approve] [Reject] · expires in 30 min

**Weekly long-term purchase**
> **BUY 24 × XYZ index ETF at ₹280 = ₹6,720** (long-term)
> No stop-loss. Its value can fall and stay down for years.
> [Approve] [Reject] · expires in 30 min

**Problem**
> **ABC has no active stop-loss.** You hold 8 shares. Setting it failed twice.
> New buys are paused. Open Kite and check this position.

All names, prices and amounts here are made up.
