# Open questions

## Blocks live orders
| Question | What we know (25 December 2026) | How to close it |
|---|---|---|
| Are script-placed Kite CLI orders allowed? | Zerodha has not answered this publicly. Staff say the CLI needs [no API subscription or static IP][cli]. API orders have [needed a static IP][ip] since 1 April 2026 | Send [this message](ZERODHA_MESSAGE.md) |
| Can a stop-loss sell delivery shares without you? | Selling shares from a demat account may need CDSL TPIN authorisation unless DDPI is active. The CLI's own guide has a TPIN step "for accounts requiring sell consent". A triggered stop could fail without it. **Your account is not yet checked** | Check your account's DDPI status and ask Zerodha |

If the CLI is not allowed, only the executor needs to move to Kite Connect. That needs a static IP for orders. Zerodha lists a [free Personal plan and a ₹500/month plan with market data][api].

## Decide during Phase 3
- Is a 30-minute approval window practical during your workday?
- What is the monthly spending limit for Claude? On a small budget, even a small monthly fee can use up a large part of the returns.

## Check in Phase 1
- Zerodha allows [one active CLI session][help]. Does using the terminal app interrupt Munshi?
- Which records are needed for tax?

## Answered
- **Price history:** the CLI returned daily prices back to January 2014.
- **Past Nifty 100 members:** an [open dataset](../data/nifty100/README.md) covers 2015 to November 2026.
- **Charges:** taken from [Zerodha's charges page](https://zerodha.com/charges) into `src/charges.rs`.
- **Session length:** it expires at about 06:00 IST each day, [according to the CLI guide][agents]. It is never renewed automatically.

[cli]: https://tradingqna.com/t/introducing-kite-cli-beta-kite-in-your-terminal/199286?page=2
[ip]: https://support.zerodha.com/category/trading-and-markets/general-kite/kite-api/articles/static-ip
[api]: https://support.zerodha.com/category/trading-and-markets/general-kite/kite-api/articles/kite-connect-api-faqs
[agents]: https://github.com/zerodha/kite-cli/blob/main/docs/guide/agents.md
[help]: https://support.zerodha.com/category/trading-and-markets/general-kite/others-kite/articles/kite-cli
