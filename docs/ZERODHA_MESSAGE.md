# Message to Zerodha

**You do not need this for practice mode, or if you place the real orders yourself in the Kite app.** Send it only if you want Munshi to place real orders, and wait for a written reply before the first one.

## The message
**Subject:** Is a personal script allowed to place orders through Kite CLI?

```text
Hello Zerodha team,

I am an individual client and use the official Kite CLI on my own account. I would like your written confirmation before I place any real orders with a personal script.

What the script will do:
- Suggest one delivery (CNC) purchase of an NSE index ETF, such as NIFTYBEES, about once a week
- Send me the details on Telegram, where I approve or reject each order myself
- Only after I approve, place that one limit order using "kite orders place --confirm"

It runs on my own Mac, for my own account only. I log in myself each day with my password and 2FA. The script does not do intraday, F&O or high-frequency trading. At present it only simulates orders.

My questions:
1. Is it allowed to place orders from a script through Kite CLI in this way?
2. Is this treated as algo trading under the SEBI and exchange rules? If so, do I need to register it or get an algo ID?
3. Do I need a static IP address for these orders?
4. If Kite CLI is not suitable for this, should I use Kite Connect instead?

Please reply in writing so that I can follow the correct process.

Thank you,
[Your full name]
Client ID: [Your Zerodha client ID]
```

## Before you send it
1. Copy the message and fill in your name and client ID in the copy. **This repository is public, so never save them in this file.**
2. Do not add your password, 2FA code or Telegram bot token.
3. Log in at [support.zerodha.com](https://support.zerodha.com) and create a ticket in the category closest to Kite or Kite API.
4. Save the ticket number.

## What each question means
| Question | In simple words | Why it matters |
|---|---|---|
| 1. Script orders | May my program place the order after I say yes? | Zerodha has not said this publicly |
| 2. Algo trading | Do the rules for automated trading apply to me? | If they do, there may be extra steps first |
| 3. Static IP | Must my orders come from one fixed internet address? | Home addresses often change, and API orders need a registered one |
| 4. Kite Connect | Is there another official tool I should use? | It is Zerodha's service for programs that place orders |

## After the reply
| Zerodha says | Next step |
|---|---|
| Yes | Save the reply, finish the 8 weeks of practice, then start small |
| Yes, with conditions | Meet every condition before any real order |
| No, use Kite Connect | Move the order step to Kite Connect, or place the orders yourself |
| No, or unclear | Place the orders yourself in the Kite app |

If swing trading ever returns, also ask whether a GTT stop-loss can sell delivery shares without TPIN authorisation on the day.

## Words used
- **CNC:** buying to keep, not selling the same day
- **Index ETF:** a fund that follows a market index, such as the Nifty 50
- **Limit order:** an order with a highest price you are willing to pay
- **Static IP:** an internet address that does not change
- **2FA:** the extra code you enter after your password
