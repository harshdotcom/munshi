# Munshi: Stock Agent

A personal stock agent for [Zerodha Kite](https://kite.zerodha.com). It shows what you own, how it is growing and where the risk is. You set the plan, and nothing happens unless you approve.

In Hindi, a *munshi* is the clerk who keeps the accounts and brings decisions to the owner.

> **Status: practice mode.** Munshi cannot place real orders: the code can run only a fixed list of Kite read commands. Purchases and trades use simulated money. None of the four share-picking rules tested so far passed ([swing](docs/BACKTEST.md), [the others](docs/RESEARCH.md)).

## Features
| Feature | What you get |
|---|---|
| **Weekly plan** | A Telegram reminder for the ETF you chose, with Approve and Reject buttons, then a simulated purchase |
| **Daily summary** | Holdings, profit and loss, margin, positions, pending orders and GTTs on Telegram |
| **Wealth report** | Monthly growth next to the index ETF, and holdings that are too large |
| **Holdings review** | Size, profit and price trend of each share you own |
| **Budget** (optional) | An amount added each trading day, up to a total you choose |
| **Swing practice** (optional) | At most one simulated trade a week, with its size, stop-loss and reason to sell |
| **Daily market email** (optional) | Nifty 50 close, gold rate, index and sector moves, the top 5 Indian market, AI and geopolitical stories, and the top 10 on cyber attacks, cybersecurity and AI security |
| **Claude** (optional) | Explains the monthly report and chooses news stories. It never decides a trade |
| **Backtests** | Four rules tested on past Nifty 100 prices, with charges, against an index ETF |

Next is checking real ETF purchases that you place yourself. See the [roadmap](docs/ROADMAP.md).

## Requirements
- macOS, for Keychain and `launchd`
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
munshi init                # creates your settings file; edit it next
munshi budget start        # optional; starts today and cannot be reset
munshi summary             # compare this with the Kite app
munshi schedule install    # turns on the weekday jobs
```

Weekday jobs run in your Mac's time zone, and the Mac must be awake: login reminder 08:45, swing practice 09:20, weekly plan 10:00, summary 16:15 and email 18:30.

## Settings
Edit `~/Library/Application Support/munshi/config.toml`. The amounts in it are examples, so change them before you start the budget. See [config.example.toml](config.example.toml).

| Setting | Meaning |
|---|---|
| `budget.daily` | Rupees added on each trading day |
| `budget.total` | Budget stops growing at this amount |
| `budget.long_term_percent` | Share for long-term investing; the rest is for swing practice. 100 turns it off |
| `long_term.etf` | NSE symbol of your ETF. There is no default, and no weekly plan until you set it |
| `ai.use` | How to reach Claude, first choice first: `"subscription"`, `"key"` or both. Empty turns it off |
| `ai.path`, `kite.path` | Full paths to Claude Code and the Kite CLI, if they are not in `~/.local/bin` |

To use Munshi without a budget, delete the `[budget]` section.

### Email
Run `munshi email setup` to save your account in Keychain. Or put it in `~/Library/Application Support/munshi/.env`, which is used first when it exists:

```
SMTP_HOST="smtp.gmail.com"
SMTP_PORT="587"
SMTP_USER="sender@example.com"
SMTP_PASSWORD="your app password"
DIGEST_TO_EMAIL="reader@example.com"
SMTP_USE_TLS="true"
SEND_DAILY_EMAIL="true"
```

The password in this file is plain text, so Keychain is safer. Run `chmod 600` on the file, because Munshi refuses it if other accounts can read it, and keep it out of this repository.

## Commands
| Command | What it does |
|---|---|
| `munshi check` | Shows whether Kite, Telegram and the budget are ready |
| `munshi summary` | Prints today's summary. `--send` also sends it to Telegram |
| `munshi propose` | Sends this week's plan and waits up to 30 minutes for your answer |
| `munshi review` | Shows facts about the shares you own |
| `munshi progress` | Saves your holdings and shows growth since the first report |
| `munshi swing status`, `run` | Shows practice trades, or updates them and may send one idea |
| `munshi swing resume` | Allows new practice trades after the full-stop loss limit |
| `munshi pause`, `resume` | Stops or restarts the weekly plan and swing ideas |
| `munshi email preview`, `send` | Prints the daily email, or sends it once a day. `send --again` repeats it |
| `munshi ai key`, `check` | Saves a Claude API key in Keychain, or tests the connection to Claude |
| `munshi prices download` | Saves daily prices since 2014 for the backtests |
| `munshi backtest` | Tests the swing rule. `--rule strongest`, `trend` or `dip` tests another |
| `munshi remind` | Sends a reminder if Kite needs a login |
| `munshi schedule remove` | Stops the weekday jobs |

Run `munshi --help` for the full list.

## Privacy and security
- **Login:** you log in through the Kite CLI. Munshi never asks for your Kite password or 2FA code.
- **Storage:** secrets are kept in macOS Keychain, except an email password you put in `.env`. Settings and the budget database stay on your Mac. There is no shared server.
- **Telegram:** summaries pass through Telegram's servers and include your portfolio totals.
- **Email:** it holds only public market figures and news, not your holdings.
- **Claude:** it gets public figures and news each day, and percentage results once a month. Munshi never sends it rupee amounts, share names or account details. It runs through [Claude Code](https://code.claude.com/docs) with no tools, so text in a news story cannot make it do anything.
- **API key:** used only when `"key"` is in `ai.use`, with a limit of $0.25 for each request.

## Development
```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Tests use a fake Kite program and a fake Telegram server, so they need no account.

## Documents
- **Design:** [idea](docs/IDEA.md), [architecture](docs/ARCHITECTURE.md), [what the AI may do](docs/AGENT.md), [money rules and limits](docs/RISK.md)
- **Research:** [stock research](docs/RESEARCH.md), [swing backtest](docs/BACKTEST.md)
- **Progress:** [roadmap](docs/ROADMAP.md), [changelog](CHANGELOG.md), [open questions](docs/OPEN_QUESTIONS.md), [message to Zerodha](docs/ZERODHA_MESSAGE.md)
- **Learn:** [ETFs in simple words](https://harshdotcom.github.io/munshi/learn.html)

## Data
- **Nifty 100 members:** from [marketcalls/india-index-pit-universe](https://github.com/marketcalls/india-index-pit-universe) (MIT licence). See [data/nifty100](data/nifty100/README.md).
- **Prices:** index figures come from Kite, or from the latest official NSE file on a day without a login. Past prices are downloaded with your own login and are not in this repository.
- **Gold rate:** from IBJA, for 10 grams, without GST or making charges.

## Licence and contact
[MIT licence](LICENSE). Built by Harsh Jha: [LinkedIn](https://www.linkedin.com/in/harshjha-iiti/), [GitHub](https://github.com/harshdotcom), [project page](https://harshdotcom.github.io/munshi/).

## Disclaimer
This is a personal tool for managing your own money, not financial advice. Do not use it to give stock tips to others; in India that can need SEBI registration. It is not affiliated with or endorsed by Zerodha, and it does not recommend any share or ETF. Trading can lose money, and stop-losses do not guarantee a price.
