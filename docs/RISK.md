# Risk rules

This file is the source of truth for every limit. The budget is enforced today. The trading limits will be built into the code before any orders, and neither AI nor a Telegram message can change them.

**In use today (practice mode):** the budget, the 0.5% price limit, all approval rules and the kill switch. Swing practice uses every limit below, with simulated money.

**Swing practice money:** practice starts with the whole swing share of the total budget, instead of adding a little each day. It is not real money, and this gives a useful number of trades sooner.

## Money limits
| Rule | Value |
|---|---|
| New budget | `budget.daily` per trading day |
| Total budget | `budget.total` |
| Split | `budget.long_term_percent` long-term, the rest swing |
| Largest swing position | 10% of total budget |
| Open swing positions | 3 |
| Planned loss per swing trade | 0.5% of total budget |
| Planned loss across open swing trades | 1.5% of total budget |
| Daily halt | Swing loss of 1% of total budget in one day: no new swing buys that day |
| Full stop | Total swing loss of 6% of total budget: swing buys pause until you review |

The first three rows come from your private [settings](../config.example.toml). The others are defaults for the planned trading phases.

For example, with a total budget of ₹1,00,000, the largest swing position is ₹10,000 and the planned loss per trade is ₹500. The examples below use this budget.

**Daily loss** is today's change in swing profit or loss, including open positions. **Total loss** is measured since the last review, also including open positions. Planned loss excludes charges, which every proposal shows separately.

## How swing size is set
Quantity is the smallest of these, rounded down:
- Planned loss limit ÷ (entry price − stop price)
- Largest position ÷ entry price
- What the available swing budget, cash and remaining open-risk limit allow

Example: entry ₹1,200 and stop ₹1,140 risk ₹60 per share. The first limit gives 8, the second gives 8, so it buys 8 shares with a planned loss of ₹480. If the answer is 0, there is no trade.

## What these limits cannot do
- **A stop-loss does not guarantee the price.** If a share opens far below the stop, the loss can be much larger than planned, and a limit order may not fill at all.
- **The daily and full stops block new buys.** They do not sell what you hold.
- **Long-term ETFs can fall sharply.** A 30% market fall would take about ₹21,000 off ₹70,000.

## Approval rules
- Only your Telegram account can approve
- Each approval works once, for one exact proposal, and expires after 30 minutes
- Before ordering, Munshi re-checks price, cash and every limit
- If the price has moved more than 0.5% against you, it cancels and tells you
- No reply means no trade
- Approving a swing buy also approves its stop-loss, which can later sell without asking again

## Kill switch
Send `/stop` in Telegram. This blocks all new orders and cancels unfilled buy orders. Existing stop-losses stay active, because removing them would increase risk. Restarting needs `munshi resume` on the Mac, not just a message.

Wait for the reply "Paused". Munshi reads Telegram only while one of its jobs is running, and Telegram keeps unread messages for just 24 hours. `munshi pause` on the Mac always works at once. Even without a pause, nothing is bought unless you tap Approve.

If Telegram or the Mac is unavailable, use the Kite app directly.

## When things go wrong
| Problem | What Munshi does |
|---|---|
| Kite login expired | Pauses, asks you to log in and drops expired proposals |
| Order times out | Checks the order book by its tag before doing anything else; never blindly retries |
| Order fills only partly | Cancels the rest and sets a stop-loss for the shares actually bought |
| Stop-loss cannot be set | Alerts you at once and pauses new buys |
| Stop triggers but does not fill | Alerts you to act in Kite |
| Mac is asleep or offline | Does nothing new. Existing GTT stops sit with Zerodha |
| Records differ from Kite | Trusts Kite, pauses new buys and alerts you |
| Prices are old or missing | Makes no proposal |

## Your sign-off
- [ ] I have read these limits and accept them
- [ ] I can afford to lose money in this account
