# The agent

**Status: two small parts are built.** Claude explains the monthly report (steps 1 and 2 below) and chooses the news for the daily market email. Both are off until you turn them on, have no tools, and lose any sentence with a number that Munshi did not supply. Everything else on this page is planned as part of [stock research](RESEARCH.md).

Munshi will use Claude as an agent: it researches, chooses what is worth your attention and explains it. Fixed Rust code controls the money, and you make the final decision.

## First job: a teacher for the wealth report
The lowest-risk use comes first. Each month:
1. Rust writes the [wealth report](ROADMAP.md) from real holdings
2. The agent explains it in simple words, and never changes or adds a number
3. You ask questions about it, or about words such as iNAV
4. You decide. The agent does not say what to buy, how much, or what will go up

Company checks come later, because they need a reliable source of results.

## Who does what
| The agent, by itself | Fixed Rust code | Only you |
|---|---|---|
| Researches shares, news and company results | Creates trades from tested rules | Approve a trade |
| Drops weak proposals and explains the rest | Sets trade size and enforces every limit | Change a limit |
| Reviews past trades | Re-checks price and risk before an order | Turn on live mode |
| Suggests new rules to backtest | Sends the approved order and its stop-loss | Accept a new rule |

## What the agent can use
| Tool | Access |
|---|---|
| Prices, holdings and past proposals | Read |
| News and company announcements | Read |
| Drop or flag a proposal, with a reason | Write, logged |
| Save a rule idea for backtesting | Write, logged |

It has no tool to place, change or cancel an order, change a limit, approve a trade or read a secret.

## Safety
- **Text from the web is not trusted.** A news page could contain instructions meant to mislead the agent. The worst it should achieve is a bad explanation or a dropped proposal, never an order.
- **Numbers come from Rust.** Price, size, stop and planned loss in a proposal are never written by the agent.
- **Limits on use.** Each run has a cap on steps, time and cost. If it reaches one, the proposal arrives marked "no AI review".
- **Everything is logged,** including dropped proposals, so you can check whether its choices helped.

## Pass condition
During paper trading, compare the trades the agent kept with those it dropped. If its choices do not help, keep the explanations and remove its power to drop trades.
