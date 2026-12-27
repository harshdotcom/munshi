# Changelog

What changed in Munshi, newest first. No version has been formally released yet.

## 0.1.0, in development

### 26 December 2026

**Added**
- Swing practice with simulated money: market direction, at most one idea a week on Telegram, a stop-loss that moves up, and automatic simulated sales
- `munshi swing status`, `munshi swing run` and `munshi swing resume`, and a 09:20 weekday job
- Swing results next to the index ETF in the daily summary
- `munshi backtest --rule trend`
- Daily market email at 18:30 on weekdays, with the Nifty 50 close, the gold rate, index moves, five stories each of Indian market, AI and geopolitical news, and ten on cyber attacks, cybersecurity and AI security, sent from your own account with an app password
- Claude, through your Claude plan or an API key, to choose the news and explain the monthly report. It is off by default

**Changed**
- The email account can come from a private `.env` file in the settings folder instead of Keychain
- If the Mac wakes late, jobs that wait for an answer now run one after another

**Tested**
- The trend rule used in swing practice returned 1.7% a year against 12.1% for the index ETF in 2015 to 2021, and lost 1.8% a year on a ₹50,000 budget. It is unproven, and every idea says so. See [Stock research](docs/RESEARCH.md).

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
