# Open questions

## Blocks live orders
| Question | What we know (25 December 2026) | How to close it |
|---|---|---|
| Are script-placed Kite CLI orders allowed? | Zerodha has not answered this publicly. Staff say the CLI needs [no API subscription or static IP][cli]. API orders have [needed a static IP][ip] since 1 April 2026 | Send the message below |
| Can a stop-loss sell delivery shares without you? | Selling shares from a demat account may need CDSL TPIN authorisation unless DDPI is active. The CLI's own guide has a TPIN step "for accounts requiring sell consent". A triggered stop could fail without it. **Your account is not yet checked** | Check your account's DDPI status and ask Zerodha |

If the CLI is not allowed, only the executor needs to move to Kite Connect. That needs a static IP for orders. Zerodha lists a [free Personal plan and a ₹500/month plan with market data][api].

## Blocks the backtest
- How many years of daily prices does the CLI return? `munshi prices download` will show this after a login.

## Decide before Phase 3
- Which index ETFs should the long-term part buy?
- Is a 30-minute approval window practical during your workday?
- What is the monthly spending limit for Claude? On a small budget, even a small monthly fee can use up a large part of the returns.

## Check in Phase 1
- Zerodha allows [one active CLI session][help]. Does using the terminal app interrupt Munshi?
- Which records are needed for tax?

## Answered
- **Past Nifty 100 members:** an [open dataset](../data/nifty100/README.md) covers 2015 to November 2026.
- **Charges:** taken from [Zerodha's charges page](https://zerodha.com/charges) into `src/charges.rs`.
- **Session length:** it expires at about 06:00 IST each day, [according to the CLI guide][agents]. It is never renewed automatically.

## Message to send Zerodha
> Hello, I use the official Kite CLI on my own account. I plan to write a personal script that proposes delivery trades in NSE shares and ETFs. I will manually approve each trade on my phone. The script will then run `kite orders place --confirm` and set a GTT stop-loss with `kite gtt place --confirm`. It will place only a few orders a week.
>
> 1. Is this allowed with Kite CLI, or must I use Kite Connect?
> 2. Does it count as algo trading, and do I need a static IP or any registration?
> 3. Will a GTT sell order for delivery shares execute without TPIN authorisation on the day? Do I need DDPI?
>
> Please reply in writing. Thank you.

[cli]: https://tradingqna.com/t/introducing-kite-cli-beta-kite-in-your-terminal/199286?page=2
[ip]: https://support.zerodha.com/category/trading-and-markets/general-kite/kite-api/articles/static-ip
[api]: https://support.zerodha.com/category/trading-and-markets/general-kite/kite-api/articles/kite-connect-api-faqs
[agents]: https://github.com/zerodha/kite-cli/blob/main/docs/guide/agents.md
[help]: https://support.zerodha.com/category/trading-and-markets/general-kite/others-kite/articles/kite-cli
