# Risk rules

This file is the source of truth for every limit. Code enforces these limits, and neither AI nor a Telegram message can change them.

## Money limits
| Rule | Value |
|---|---|
| New budget | ₹1,000 per trading day |
| Total budget | ₹50,000 |
| Split | ₹700 long-term, ₹300 swing |
| Largest swing position | ₹5,000 |
| Open swing positions | 3 |
| Planned loss per swing trade | ₹250 |
| Planned loss across open swing trades | ₹750 |
| Daily halt | ₹500 swing loss in one day: no new swing buys that day |
| Full stop | ₹3,000 total swing loss: swing buys pause until you review |

At the full ₹50,000, the split is ₹35,000 long-term and ₹15,000 swing.

**Daily loss** is today's change in swing profit or loss, including open positions. **Total loss** is measured since the last review, also including open positions. Planned loss excludes charges, which every proposal shows separately.

## How swing size is set
Quantity is the smallest of these, rounded down:
- ₹250 ÷ (entry price − stop price)
- ₹5,000 ÷ entry price
- What the available swing budget, cash and remaining open-risk limit allow

Example: entry ₹1,200 and stop ₹1,140 risk ₹60 per share. The first limit gives 4, the second gives 4, so it buys 4 shares with a planned loss of ₹240. If the answer is 0, there is no trade.

## What these limits cannot do
- **A stop-loss does not guarantee the price.** If a share opens far below the stop, the loss can be much larger than ₹250, and a limit order may not fill at all.
- **The daily and full stops block new buys.** They do not sell what you hold.
- **Long-term ETFs can fall sharply.** A 30% market fall would take about ₹10,500 off ₹35,000.

## Approval rules
- Only your Telegram account can approve
- Each approval works once, for one exact proposal, and expires after 30 minutes
- Before ordering, Munshi re-checks price, cash and every limit
- If the price has moved more than 0.5% against you, it cancels and tells you
- No reply means no trade
- Approving a swing buy also approves its stop-loss, which can later sell without asking again

## Kill switch
Send `/stop` in Telegram. This blocks all new orders and cancels unfilled buy orders. Existing stop-losses stay active, because removing them would increase risk. Restarting needs a command on the Mac, not just a message.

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
