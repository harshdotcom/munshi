# Architecture

Everything that runs day to day is **Rust**. **Python** is only for backtest research and charts. Both sit beside the official Kite CLI (checked against v0.2.11).

## Languages
| Part | Language | Why |
|---|---|---|
| Kite, ledger, risk, approvals, orders, Telegram, scheduling | Rust | Strict types and one program to run |
| Strategy rules and the backtest engine | Rust | The same code runs in testing and live |
| Exploring data, charts, trying ideas (Phase 2) | Python with `uv` | Better data tools |

Python reads exported price files and writes results. It never gets Kite access, secrets or the live database. An idea that works in Python is rewritten in Rust and tested again before use.

| Need | Rust library |
|---|---|
| Kite JSON | `serde`, `serde_json` |
| Database | `rusqlite` (SQLite) |
| Money | `rust_decimal` |
| Telegram, news feeds, NSE and IBJA closing prices over HTTPS | `ureq` |
| Claude | The Claude Code program, which can use a Claude plan or an API key |
| Reading news feeds | `rss` |
| Email | `lettre` |
| Secrets | `security-framework` (macOS Keychain) |

There is no async code, because Munshi does one thing at a time.

## Flow

```
scheduler -> strategy -> risk -> agent -> notifier -> your approval
                                                          |
                  ledger <- stop-loss <- executor <- risk re-check
```

## Built so far
Phase 1: `config`, `kite`, `ledger` (budget only), Telegram messages, the daily report and scheduling. The Kite module has a fixed list of read commands and no way to pass `--confirm`.

The budget counts days on which the NIFTY 50 traded, so holidays need no calendar and missed days catch up.

Phase 2: `prices`, `universe`, `charges`, `strategy`, `risk` and `backtest`. See [BACKTEST.md](BACKTEST.md).

Phase 3: `weekly`, `proposals`, `review` and the Telegram buttons. `progress` saves daily holdings for the wealth report. Purchases are simulated, and no code can send a real order.

Modules below that are not named here are planned.

## Modules
| Module | Job |
|---|---|
| `config` | Reads each person's private settings and refuses invalid ones |
| `kite` | The only code that runs the Kite CLI. Reads JSON and handles errors |
| `ledger` | Tracks budget, positions, profit and loss, and charges |
| `strategy` | Turns prices into proposals. Never sees credentials |
| `risk` | Applies every limit in [RISK.md](RISK.md), before the proposal and again before the order |
| `prices`, `universe` | Past prices, and who was in the Nifty 100 on each day |
| `charges` | Zerodha's charges |
| `backtest` | Replays the strategy and risk code on past prices |
| `agent` | Runs Claude with read-only tools to research, explain, flag or veto. See [AGENT.md](AGENT.md) |
| `weekly` | Sends the weekly plan for the ETF the owner chose, waits, checks again and records it |
| `proposals` | Stores proposals and practice orders. The database allows one purchase a week |
| `review` | Facts about current holdings |
| `telegram` | Implements the `Messenger` interface, which WhatsApp can use later |
| `executor` | Places orders. The only module that may pass `--confirm` |
| `reconcile` | Compares our records with Kite and pauses on a mismatch |
| `scheduler` | Runs the daily jobs through `launchd` on the Mac |

## Modes
| Mode | Reads Kite | Orders |
|---|---|---|
| `paper` (default) | Yes | Simulated; can never pass `--confirm` |
| `live` | Yes | Real, after approval |

Changing to `live` needs a config edit on the Mac. It cannot be done from Telegram.

## Kite commands
| Need | Command |
|---|---|
| Login | `kite auth login` (run by you) |
| Find a share | `kite market resolve` |
| Latest prices | `kite market ltp`, `kite market quote` |
| Past prices | `kite historical candles --interval day` |
| Holdings and positions | `kite portfolio` |
| Charges | `kite margins charges` |
| Orders | `kite orders place`, `list`, `get`, `trades`, `cancel` |
| Stop-loss | `kite gtt place --type single`, `list`, `get`, `modify`, `delete` |

Munshi always adds `--json`. Order and GTT writes are dry-run unless `--confirm` is passed.

- **Swing and ETF orders:** `--product CNC --order-type LIMIT --validity DAY`. A limit price caps what you pay.
- **Duplicate protection:** each order carries a unique `--tag` (20 characters at most), saved before it is sent. After a timeout, or when the CLI reports `"outcome": "unknown"`, Munshi looks for that tag in the order book.

## Order states
```
proposed -> approved -> checked -> sending -> open -> filled -> protected -> closed
   |                       |          |         |
rejected / expired      blocked    unknown   part-filled / cancelled / rejected by exchange
```
- `unknown` means a timeout. Only an order-book check can move it on.
- `protected` means a stop-loss is confirmed for the full quantity held. Long-term ETF buys finish at `filled`.
- To sell a swing position early: remove its GTT, confirm it is gone, then sell. If the sale does not fill, set the GTT again. This avoids selling twice.

## Data tables
| Table | Holds |
|---|---|
| `budget_entries` | Daily additions, reservations, spending and releases |
| `proposals` | Trade, size, stop, reason, AI review and expiry |
| `approvals` | Who answered, when and for which exact proposal |
| `orders`, `fills` | Tag, Kite order ID, state, quantity, price and charges |
| `stops` | GTT ID, quantity, trigger and state |
| `events` | Append-only log of every decision and error |

## Secrets
The Telegram bot token and Claude API key go in macOS Keychain, never in this folder. The email account goes there too, unless the owner puts it in a private `.env` file in the data folder. The Kite CLI manages its own session. Munshi never reads or logs it.
