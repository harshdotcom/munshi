# Munshi: Stock Agent

A personal stock agent for [Zerodha Kite](https://kite.zerodha.com). It turns your own data into a clear picture of what you own, how it is growing and where the risk is. You set the plan, and nothing happens unless you approve.

In Hindi, a *munshi* is the clerk who keeps the accounts and brings decisions to the owner.

> **Status: practice mode.** Once a week, Munshi reminds you of the plan you set, with your own ETF and budget, and simulates the purchase after you approve. It cannot place real orders. None of the four share-picking rules tested so far passed ([swing](docs/BACKTEST.md), [strongest 10, weekly dips and trend](docs/RESEARCH.md)), so share ideas are for optional practice with simulated money only. Claude can explain the monthly report and choose news stories, if you turn it on. It never decides a trade.

## What works today
- **Weekly plan reminder** on Telegram for the ETF you chose, with Approve and Reject buttons, followed by a simulated purchase
- **Swing practice**, optional: shows whether the market is up, and sends at most one simulated trade a week with its price, size, stop-loss and reason to sell
- **Wealth report** once a month on Telegram: money added, profit, growth next to the index ETF, and holdings that are too large
- **Holdings review:** size, profit and price trend of each share you own, next to the index
- **Daily market email**, optional: the Nifty 50 closing price, the gold rate, index and sector moves, the long-term direction, and the top 5 Indian market, AI and geopolitical news stories with links
- **Explanations by Claude**, optional: the monthly report in simple words, using your Claude plan or an API key
- **Daily summary** on Telegram: holdings, profit and loss, margin, open positions, pending orders and active GTTs
- **Optional budget:** adds an amount you choose on each trading day, up to a total you choose, and skips market holidays
- **Login reminder** on weekday mornings when Kite needs a login
- **Backtests:** test four rules on past Nifty 100 prices, with charges, against holding an index ETF
- **No real orders by design:** the code can run only a fixed list of Kite read commands

## What is planned
| Phase | What it adds |
|---|---|
| 1. Read-only | Daily summary, budget and reminder (done) |
| 2. Backtests | Four share-picking rules tested on past prices (none passed) |
| 3. ETF practice | Weekly plan reminders, Telegram approvals and simulated orders (now being tried out) |
| 4. Wealth report | Monthly growth next to the index ETF (built) |
| 5. Real ETF purchases | You place the order in the Kite app, and Munshi checks it |
| 6. Swing practice | Simulated trades with an unproven rule (built) |
| 7. Orders placed by Munshi | Optional, and only with Zerodha's written answer |

[Stock research](docs/RESEARCH.md) and the AI agent are built alongside.

Each phase has a pass condition in the [roadmap](docs/ROADMAP.md).

## Requirements
- macOS, because Munshi uses Keychain and `launchd`
- A recent stable [Rust](https://rustup.rs) (developed with 1.100)
- The official [Kite CLI](https://github.com/zerodha/kite-cli) at `~/.local/bin/kite` (checked with 0.2.11)
- A Zerodha account and a Telegram account

## Set up
```bash
git clone https://github.com/harshdotcom/munshi.git
cd munshi
cargo install --path . --locked

kite auth login            # needed each trading day
munshi telegram setup      # links your own Telegram bot
munshi init                # creates your private settings file; edit it next
munshi budget start        # optional; starts today and cannot be reset
munshi summary             # compare this with the Kite app
munshi schedule install    # weekdays: reminder 08:45, swing 09:20, plan 10:00, summary 16:15, email 18:30
```

The scheduled times use your Mac's time zone, and the Mac must be awake.

## Settings
`munshi init` creates `~/Library/Application Support/munshi/config.toml`. The amounts in it are examples, so change them before you start the budget. See [config.example.toml](config.example.toml).

| Setting | Meaning |
|---|---|
| `budget.daily` | Rupees added on each trading day |
| `budget.total` | Budget stops growing at this amount |
| `budget.long_term_percent` | Share for long-term investing; the rest is for swing practice. 100 turns it off |
| `long_term.etf` | NSE symbol of the ETF you choose. There is no default, and no weekly plan until you set it |
| `ai.use` | How to reach Claude, first choice first: `"subscription"`, `"key"` or both. Empty turns AI off |
| `ai.path` | Full path to Claude Code, if it is not at `~/.local/bin/claude` |
| `kite.path` | Full path to the Kite CLI, if it is not in the usual place |

Changes apply to new trading days. To use Munshi without a budget, delete the `[budget]` section.

### Email settings in a .env file
Instead of `munshi email setup`, you can put the account in `~/Library/Application Support/munshi/.env`. Munshi uses this file first when it exists:

```
SMTP_HOST="smtp.gmail.com"
SMTP_PORT="587"
SMTP_USER="sender@example.com"
SMTP_PASSWORD="your app password"
DIGEST_TO_EMAIL="reader@example.com"
SMTP_USE_TLS="true"
SEND_DAILY_EMAIL="true"
```

Then run `chmod 600 ~/Library/Application\ Support/munshi/.env`. The app password is plain text in this file, so Keychain is safer. Do not keep the file in this repository: macOS can also block background jobs from reading it there.

## Commands
| Command | What it does |
|---|---|
| `munshi init` | Creates your settings file; never overwrites one |
| `munshi check` | Shows whether Kite, Telegram and the budget are ready |
| `munshi ai key` | Saves a Claude API key in Keychain, after testing it |
| `munshi ai check` | Tests each way you chose to reach Claude |
| `munshi email setup` | Saves your email account and app password in Keychain, after sending a test email. Not needed with a [`.env` file](#email-settings-in-a-env-file) |
| `munshi email preview` | Prints the daily email without sending it |
| `munshi email send` | Sends it, once a day. Add `--again` to repeat |
| `munshi summary` | Prints today's summary |
| `munshi summary --send` | Prints it and sends it to Telegram |
| `munshi propose` | Sends this week's plan and waits up to 30 minutes for your answer |
| `munshi swing status` | Shows the market direction, open practice trades and results |
| `munshi swing run` | Updates practice trades and may send one idea |
| `munshi swing resume` | Allows new practice trades after the full-stop loss limit |
| `munshi pause`, `munshi resume` | Stops or restarts the weekly plan and swing ideas |
| `munshi review` | Shows facts about the shares you own |
| `munshi progress` | Saves your holdings and shows growth since the first report |
| `munshi remind` | Sends a reminder if Kite needs a login |
| `munshi prices download` | Saves daily prices since 2014 for the backtest |
| `munshi backtest` | Tests the swing rule; see [Backtest](docs/BACKTEST.md) |
| `munshi backtest --rule strongest` | Tests the 10 strongest shares; see [Stock research](docs/RESEARCH.md) |
| `munshi backtest --rule trend` | Tests the rule used in swing practice |
| `munshi backtest --rule dip` | Tests weekly dips; see [Stock research](docs/RESEARCH.md) |
| `munshi schedule remove` | Stops the weekday jobs |

## Privacy and security
- Munshi never asks for your Kite password or 2FA code. You log in through the Kite CLI.
- The Telegram bot token and chat ID, email account and app password, and Claude API key are stored in macOS Keychain. If you choose a `.env` file for email, that password is plain text on your Mac, and Munshi refuses the file if other accounts can read it.
- Your settings and budget database stay on your Mac, in `~/Library/Application Support/munshi`.
- Each person runs their own copy with their own Kite login and Telegram bot. There is no shared server.
- Summaries pass through Telegram's servers and include your portfolio totals.
- The daily email holds only public market figures and news, not your holdings.
- Index figures come from Kite. On a day without a Kite login they come from the latest official NSE file, which NSE publishes late in the evening, so the email shows their date. The gold rate comes from IBJA, for 10 grams, without GST or making charges.
- With AI on, Claude gets public market figures and news items each day, and percentage results once a month. It never gets rupee amounts, share names or your account details from Munshi.
- Claude runs through [Claude Code](https://code.claude.com/docs) with no tools, so text in a news story cannot make it do anything. Use your own sign-in, for yourself only.
- An API key is used only when `"key"` is in `ai.use`, with a limit of $0.25 for each request.

## Development
```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Tests use a fake Kite program and a fake Telegram server, so they need no account.

Everything that runs day to day is Rust. Python is reserved for research and charts, and none is needed yet.

## Documents
- [Idea](docs/IDEA.md): how it should work day to day
- [Agent](docs/AGENT.md): what the AI may and may not do
- [Risk](docs/RISK.md): the money rules, and the source of truth for every limit
- [Stock research](docs/RESEARCH.md): how Munshi will look for good stocks
- [Backtest](docs/BACKTEST.md): how the swing rule is tested
- [Architecture](docs/ARCHITECTURE.md): how it is built
- [Roadmap](docs/ROADMAP.md): phases and pass conditions
- [Learn about ETFs](https://harshdotcom.github.io/munshi/learn.html): types and simple definitions, with drawings
- [Changelog](CHANGELOG.md): what changed
- [Open questions](docs/OPEN_QUESTIONS.md): what must be settled before real orders
- [Message to Zerodha](docs/ZERODHA_MESSAGE.md): asks whether a script may place orders

The landing page is [docs/index.html](docs/index.html), made for GitHub Pages.

## Data
Past Nifty 100 members come from [marketcalls/india-index-pit-universe](https://github.com/marketcalls/india-index-pit-universe) (MIT licence). See [data/nifty100](data/nifty100/README.md). Prices are downloaded with your own Kite login and are not part of this repository.

## Licence
Munshi is open source under the [MIT licence](LICENSE). You can use, change and share it if you keep the copyright notice.

## Contact
Built by Harsh Jha: [LinkedIn](https://www.linkedin.com/in/harshjha-iiti/), [GitHub](https://github.com/harshdotcom). Project page: [harshdotcom.github.io/munshi](https://harshdotcom.github.io/munshi/).

## Disclaimer
This is a personal tool for managing your own money. Do not use it to give stock tips to others; in India that can need SEBI registration. It is not affiliated with or endorsed by Zerodha, and it does not recommend any share or ETF. This is not financial advice. Trading can lose money, and stop-losses do not guarantee a price.
