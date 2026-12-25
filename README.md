# Munshi: Stock Agent

A personal stock agent for [Zerodha Kite](https://kite.zerodha.com). It is being built to propose trades, show the risk on your phone and act only after you approve.

In Hindi, a *munshi* is the clerk who keeps the accounts and brings decisions to the owner.

> **Status: Phase 1, read-only.** Munshi can report on your account. It cannot place orders, and the agent is not built yet.

## What works today
- **Daily summary** on Telegram: holdings, profit and loss, margin, open positions, pending orders and active GTTs
- **Optional budget:** adds an amount you choose on each trading day, up to a total you choose, and skips market holidays
- **Login reminder** on weekday mornings when Kite needs a login
- **Read-only by design:** the code can run only a fixed list of Kite read commands

## What is planned
| Phase | What it adds |
|---|---|
| 1. Read-only | Everything above (being checked against a real account) |
| 2. Backtest | Long-term and swing rules tested on past prices |
| 3. Paper trading | The agent, Telegram approvals and simulated orders |
| 4. Small live | Real orders, each approved by you, with a small cap |
| 5. Full use | Your full budget, then WhatsApp |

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
munshi schedule install    # weekday reminder 08:45, summary 16:15
```

The scheduled times use your Mac's time zone, and the Mac must be awake.

## Settings
`munshi init` creates `~/Library/Application Support/munshi/config.toml`. The amounts in it are examples, so change them before you start the budget. See [config.example.toml](config.example.toml).

| Setting | Meaning |
|---|---|
| `budget.daily` | Rupees added on each trading day |
| `budget.total` | Budget stops growing at this amount |
| `budget.long_term_percent` | Share for long-term investing; the rest is for swing trades |
| `kite.path` | Full path to the Kite CLI, if it is not in the usual place |

Changes apply to new trading days. To use Munshi without a budget, delete the `[budget]` section.

## Commands
| Command | What it does |
|---|---|
| `munshi init` | Creates your settings file; never overwrites one |
| `munshi check` | Shows whether Kite, Telegram and the budget are ready |
| `munshi summary` | Prints today's summary |
| `munshi summary --send` | Prints it and sends it to Telegram |
| `munshi remind` | Sends a reminder if Kite needs a login |
| `munshi schedule remove` | Stops the weekday jobs |

## Privacy and security
- Munshi never asks for your Kite password or 2FA code. You log in through the Kite CLI.
- The Telegram bot token and chat ID are stored in macOS Keychain.
- Your settings and budget database stay on your Mac, in `~/Library/Application Support/munshi`.
- Each person runs their own copy with their own Kite login and Telegram bot. There is no shared server.
- Summaries pass through Telegram's servers and include your portfolio totals.

## Development
```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Tests use a fake Kite program and a fake Telegram server, so they need no account.

Everything that runs day to day is Rust. Python is reserved for backtest research and charts in Phase 2.

## Documents
- [Idea](docs/IDEA.md): how it should work day to day
- [Agent](docs/AGENT.md): what the AI may and may not do
- [Risk](docs/RISK.md): the money rules, and the source of truth for every limit
- [Architecture](docs/ARCHITECTURE.md): how it is built
- [Roadmap](docs/ROADMAP.md): phases and pass conditions
- [Open questions](docs/OPEN_QUESTIONS.md): what must be settled before real orders

## Disclaimer
This is a personal project. It is not affiliated with or endorsed by Zerodha, and it is not financial advice. Trading can lose money, and stop-losses do not guarantee a price.
