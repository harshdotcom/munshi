# Changelog

What changed in Munshi, newest first. No version has been formally released yet.

## 0.1.0, in development

### 25 December 2026

**Added**
- Weekly plan reminder on Telegram for the ETF you chose, with Approve and Reject buttons. Purchases are simulated.
- `/stop` on Telegram, and `munshi pause` and `munshi resume` on the Mac
- Daily portfolio summary and Kite login reminder on Telegram
- Monthly wealth report on Telegram, and `munshi progress`
- Page about ETF types and trading words, with drawings
- Savings calculator and the planned AI steps on the landing page
- `munshi review`, which shows facts about the shares you own
- Optional budget that grows on each trading day, up to a total you choose
- Private settings file, created by `munshi init`, so that anyone can run their own copy
- `munshi backtest`, which compares three share-picking rules with holding an index ETF
- Landing page, with a preview image for shared links
- MIT licence, which makes Munshi open source

**Tested and not used**
- Swing trades returned 0.4% a year against 12.1% for the index ETF, in 2015 to 2021. See [Backtest](docs/BACKTEST.md).
- The 10 strongest shares narrowly beat the ETF in 2015 to 2021, then returned 7.1% a year against 9.3% in 2022 to 2026. See [Stock research](docs/RESEARCH.md).
- Weekly dips lost 4% to 5% a year in 2015 to 2021. See [Stock research](docs/RESEARCH.md).

**Fixed**
- Price downloads no longer stop when Kite repeats a day or sends a day with no price.
- Backtests now flag smaller overnight price jumps, which can be a sign of a demerger.

**Safety**
- A proposal can be recorded only once, and only one purchase is allowed each week.
- Price, market hours and budget are checked again after you approve.
- Munshi has no code that can place a real order.
