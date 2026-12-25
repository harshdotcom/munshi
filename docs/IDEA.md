# The idea

Munshi watches the market, applies fixed rules and sends you a proposal. You tap Approve or Reject. It handles the rest.

## A normal trading day
| When | What happens | Your part |
|---|---|---|
| Before market open | Telegram reminds you to log in | Run `kite auth login` |
| Market hours | It checks holdings, stop-losses and prices | None |
| When a rule matches | It sends a proposal showing the risk | Approve or Reject |
| After approval | It re-checks price and risk, buys, then sets the stop-loss | None |
| After market close | It sends a summary and scans for the next day | Read it |

Most days should have no swing proposal. That is normal, not a fault.

## The daily ₹1,000
Each trading day, Munshi may use ₹1,000 more of the cash already in your Kite account: ₹700 for long-term and ₹300 for swing. Unused budget carries forward. New budget stops once the total reaches ₹50,000, after 50 trading days.

If Kite holds less cash than the budget allows, the actual cash is the limit.

## Long-term part
- Buys broad index ETFs once a week, using about ₹3,500 of saved-up budget
- Sends one approval request per weekly purchase
- Has no stop-loss, because it is meant to be held through market falls
- Which ETFs to use is still to be decided

## Swing part
- Looks at Nifty 100 shares after market close, using daily prices
- First rule to test: the share is in a long-term uptrend and closes above its 20-day high
- Sets the stop-loss from how much the share normally moves
- Proposes a sale when the trend ends or the trade goes nowhere
- Starts only once the swing budget reaches ₹5,000, after about 17 trading days

This rule is a **starting guess**. It goes live only if it passes the backtest in the [roadmap](ROADMAP.md).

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
> **BUY 4 × ABC at ₹1,200 = ₹4,800** (swing)
> Stop ₹1,140 · planned loss if hit: **₹240 + charges** (a price gap can make it larger)
> Why: uptrend, 20-day breakout
> Open risk after this: ₹480 of ₹750
> [Approve] [Reject] · expires in 30 min

**Weekly long-term purchase**
> **BUY 12 × XYZ index ETF at ₹280 = ₹3,360** (long-term)
> No stop-loss. Its value can fall and stay down for years.
> [Approve] [Reject] · expires in 30 min

**Problem**
> **ABC has no active stop-loss.** You hold 4 shares. Setting it failed twice.
> New buys are paused. Open Kite and check this position.

All names and prices here are made up.
