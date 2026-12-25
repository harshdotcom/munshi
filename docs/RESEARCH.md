# Finding good stocks

Nobody can reliably know in advance which shares will do well. This workflow aims for something achievable: avoid weak decisions, and use a method only after it has beaten the index ETF on past data.

**No method has passed step 2, so Munshi suggests only the index ETF.**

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
Run once on 25 December 2026 with the rule unchanged, using a ₹50,000 test amount. The separate Python program gave the same final value and number of trades.

| | Top 10 | Index ETF |
|---|---|---|
| Return per year, after charges | 7.1% | 9.3% |
| Worst fall | 36.6% | 15.7% |
| Trades | 106 | 1 |

**It failed, so Munshi will not use it.** It earned less than the ETF and fell more than twice as far.

One known data problem does not change this. The test held Vedanta during its demerger on 30 April 2026, and Kite's old prices are only partly adjusted for it. Removing that whole overnight drop would add about ₹2,080, while the gap to the ETF was ₹7,427.

### Attempts so far
| Rule | 2015 to 2021 | Final test |
|---|---|---|
| Swing breakouts | [Failed](BACKTEST.md) | Not run |
| 10 strongest, quarterly | Passed narrowly | **Failed** |

The 2022 to 2026 period is now less useful as a surprise, because we have seen how shares behaved in it. A further method would also need a long practice period before anyone relies on it.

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
