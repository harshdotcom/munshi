# Finding good stocks

Nobody can reliably know in advance which shares will do well. This workflow aims for something achievable: avoid weak decisions, and use a method only after it has beaten the index ETF on past data.

**No method has passed step 2.** For real money, Munshi follows only the ETF plan you set. [Swing practice](#third-swing-rule-trend-with-a-market-check) uses simulated money.

| Step | What happens | Status |
|---|---|---|
| 1. Check what you own | `munshi review` shows size, profit and price trend for each holding, next to the index | Built |
| 2. Test a ranking method | Rank the Nifty 100 by a fixed rule, hold the top shares, and compare with the ETF | Done: the first method failed its final test |
| 3. Check the company | The [agent](AGENT.md) reads results, debt and announcements, and lists the risks with sources | Planned |
| 4. Shortlist | A few names, each with reasons for and against. You decide | Planned |
| 5. Practice | Simulated purchases, compared with the ETF for at least six months | Planned |

## Step 2: the method to test first
Chosen before seeing any result:
- Once a quarter, rank that day's Nifty 100 members by their gain over the past 12 months, leaving out the latest month
- Hold the top 10 in equal amounts, and replace those that drop out

Exact details, also fixed before the first run:
- Decide at the close of the first day and of the last trading day of each quarter, and trade at the next open
- The gain runs from the close 365 days ago to the close 30 days ago. A share without a price within 10 days of either date is left out
- A share that stays in the top 10 is not resized. A new one gets a tenth of the account's value, or an equal part of the cash if there is less
- Leave out shares that cost more than a tenth of the account
- No stop-loss. Money from sales pays for purchases on the same day
- Include charges and slippage, using the same data and periods as the [swing test](BACKTEST.md)

It passes only if it beats the ETF after costs in 2015 to 2021 and then in the unused 2022 to 2026 period. If it fails, the answer is to keep buying the ETF. Each extra method tried makes a lucky pass more likely, so every attempt is recorded, including failures.

### Result, 2015 to 2021
Run on 25 December 2026, after the rule was committed. A separate program written in Python gave the same final value and number of trades.

| | Top 10, ₹2,00,000 | Top 10, ₹10,00,000 | Index ETF |
|---|---|---|---|
| Return per year, after charges | 13.8% | 13.9% | 12.1% |
| Worst fall | 42.0% | 42.0% | 36.3% |
| Trades | 144 | 144 | 1 |

**It passed, but this is weak evidence:**
- **Uneven:** it beat the ETF in 5 of 7 years, but was about 12 points behind in 2018 and 19 points behind in 2020.
- **Tax can remove the advantage.** Frequent selling is taxed sooner and often at the higher short-term rate. A rough estimate for a small account puts both at about 12% a year after tax.
- **Dividends** from the ten shares are not counted, which understates them somewhat.
- **Missing companies:** 3.4% of member days have no prices, which may flatter the result.

### Final test, January 2022 to November 2026
Run once on 25 December 2026 with the rule unchanged. The separate Python program gave the same final value and number of trades.

| | Top 10 | Index ETF |
|---|---|---|
| Return per year, after charges | 7.1% | 9.3% |
| Worst fall | 36.6% | 15.7% |
| Trades | 106 | 1 |

**It failed, so Munshi will not use it.** It earned less than the ETF and fell more than twice as far.

One known data problem does not change this. The test held Vedanta during its demerger on 30 April 2026, and Kite's old prices are only partly adjusted for it. Removing that whole overnight drop would raise the return to about 7.8% a year, still below the ETF.

### Attempts so far
| Rule | 2015 to 2021 | Final test |
|---|---|---|
| Swing breakouts | [Failed](BACKTEST.md) | Not run |
| 10 strongest, quarterly | Passed narrowly | **Failed** |
| Weekly dips | Failed | Not run |
| Trend with a market check | Failed | Not run |

The 2022 to 2026 period is now less useful as a surprise, because we have seen how shares behaved in it. A further method would also need a long practice period before anyone relies on it.

## Second swing rule: weekly dips
Fixed before the first run, to match a routine one person can manage:
- **When:** decide once a week, on its last trading day, and trade at the next open. At most one new trade a week and three open trades
- **Market:** only when the index ETF closes above its 200-day average
- **Buy:** a Nifty 100 share that closes above its own 200-day average but below its previous 10 closes. If there are several, take the one with the largest gain over 126 trading days
- **Skip** the trade if the next open is more than 0.5% higher, or at or below the stop
- **Stop-loss:** three average daily ranges (14 days) below the close
- **Sell** at the next open after a close above the previous 10 closes, or after 20 trading days
- **Size and halts:** the limits in [RISK.md](RISK.md), with 30% of the total budget for swing trades
- **Costs, data and periods:** the same as the other tests

It must beat the ETF in 2015 to 2021 with total budgets of both ₹2,00,000 and ₹10,00,000 before the final test on 2022 to 2026 may be run. If it fails, swing trading stays off and the rule is not adjusted.

**Result: it failed.** Run on 25 December 2026, after the rule was committed. A separate Python program gave the same final value, charges and number of trades.

| 2015 to 2021 | Dips, ₹2,00,000 budget | Dips, ₹10,00,000 budget | Index ETF |
|---|---|---|---|
| Return per year, after costs | -5.0% | -4.0% | 12.1% |
| Worst fall | 38.1% | 35.1% | 36.3% |
| Trades | 163 | 165 | 1 |
| Trades that made money | 55.2% | 56.4% | |

More than half of the trades made money, but the average loss was almost twice the average win. Winning often is not the same as making money. The final period was not used.

## Third swing rule: trend with a market check
Written on 26 December 2026, before the first run. It keeps the breakout signal and adds two published trend-following ideas: a market filter, and a stop that follows the price up (often called a chandelier exit).
- **Market:** "up" when the index ETF closes above its 200-day average and its 50-day average is also above the 200-day average. "Down" when both are below. Anything else is "mixed". New trades only when it is up
- **Buy:** a Nifty 100 share that closes above its own 200-day average and above the highest price of the previous 20 days. If there are several, take the one with the largest gain over 126 trading days that the limits can afford
- **When:** decide at each day's close and trade at the next open. At most one new trade a week and three open trades
- **Skip** the trade if the next open is more than 0.5% higher, or at or below the stop
- **Stop-loss:** three average daily ranges (14 days) below the close
- **Moving stop:** after each close, raise the stop to three average daily ranges below the highest close since buying. It never moves down
- **Sell** at the stop, or at the next open if there is no profit after 30 trading days
- **Size and halts:** the limits in [RISK.md](RISK.md), with 30% of the total budget for swing trades
- **Costs, data and periods:** the same as the other tests

It must beat the ETF in 2015 to 2021 with total budgets of both ₹2,00,000 and ₹10,00,000 before the final test may be run. The rule is not adjusted afterwards. Practice mode uses this rule whatever the result, and every idea it sends shows the result.

**Result: it failed.** Run on 26 December 2026. A separate Python program gave the same final values and number of trades.

| 2015 to 2021 | Trend, ₹50,000 budget | Trend, ₹2,00,000 budget | Trend, ₹10,00,000 budget | Index ETF |
|---|---|---|---|---|
| Return per year, after costs | -1.8% | 1.7% | 1.8% | 12.1% |
| Worst fall | 29.1% | 25.3% | 25.4% | 36.3% |
| Trades | 133 | 130 | 130 | 1 |
| Trades that made money | 33.8% | 40.0% | 39.2% | |

It did better than the first breakout rule (0.4% a year with a worst fall of 49.1%, on ₹2,00,000), and it fell less than the ETF. But part of the money sat unused, and it earned far less than the ETF. On a small budget the fixed charges turned it into a loss. The final period was not used.

## Step 3: what is still missing
Kite provides prices, not company accounts. Before building this step we need a reliable source for results and announcements that allows automated use.

## Before buying a tip from anyone
1. What does the company do, and how does it make money?
2. Are sales and profit growing, and is debt under control?
3. Why might this go wrong?
4. Would it be more than 10% of your holdings?
5. What would make you sell?
6. Why is it better than putting the same money in the index ETF?

If you cannot answer these, that is a reason to wait.
