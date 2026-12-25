# Finding good stocks

Nobody can reliably know in advance which shares will do well. This workflow aims for something achievable: avoid weak decisions, and use a method only after it has beaten the index ETF on past data.

**Until a method passes step 2, Munshi suggests only the index ETF.**

| Step | What happens | Status |
|---|---|---|
| 1. Check what you own | `munshi review` shows size, profit and price trend for each holding, next to the index | Built |
| 2. Test a ranking method | Rank the Nifty 100 by a fixed rule, hold the top shares, and compare with the ETF | Next |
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
