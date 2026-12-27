# Guide

How to use teji day to day. To see it without an account, start with [the demo](../README.md#try-it-without-an-account). Every option of every command is in the [command reference](CLI_REFERENCE.md).

- [The full-screen app](#the-full-screen-app)
- [Keys](#keys)
- [Orders](#orders)
- [US stocks](#us-stocks)
- [Alerts](#alerts)
- [Workflows](#workflows)
- [Scripts and JSON](#scripts-and-json)
- [Settings](#settings)
- [Troubleshooting](#troubleshooting)

## The full-screen app

Run `teji`. The top line shows whether live prices are connected, whether the market is open, and your available funds. The bottom line shows the keys for the part you are in.

| Key | Workspace | What is in it |
|---|---|---|
| `1` | Overview | Positions, holdings, indices and the day's movers |
| `2` | Trading | Watchlist, chart, depth and open orders |
| `3` | Portfolio | Positions, holdings and funds |
| `4` | Option Chain | The chain, a chart of the underlying, and a chart of the option you select |
| `5` | Orders | Today's orders, forever orders and alerts |
| `6` | Trades | Past trades, the ledger, super orders, news and US stocks |

![Portfolio with positions, holdings and funds](images/portfolio.png)

**Find anything with `Ctrl-K`.** It lists the actions for the place you are in, and every workspace. `:` takes typed commands, such as `:buy INFY 10 @1520`.

![The action menu, with suggestions and workspaces](images/commands.png)

**Read a chart.** `i` changes the interval, `I` changes the indicator, `h` and `l` move along the candles, and `z` fills the window. In the Chart pane, `/` opens any instrument.

![A 15-minute chart of INFY with a moving average and volume](images/chart.png)

**Look back.** The Trades workspace covers the last 30, 90 or 365 days. `d` changes the range, and `[` and `]` move between trades, the ledger, super orders, news, US shares and US orders.

![Past trades with their charges](images/trades.png)

**Make your own workspace.** Type `:workspace new NAME`, then `:pane right NAME` or `:pane below NAME` to add panes. It gets the next number key. Drag a border to resize panes, and press `=` to reset them.

**Change the colours.** `T` shows 22 themes, and previews each as you move.

![The theme picker](images/themes.png)

## Keys

`?` shows every key for the pane you are in. These are the ones you will use most. Capitals matter: `I` and `i` are different keys.

| Everywhere | |
|---|---|
| `1`–`9`, `←` `→` | Go to a workspace |
| `Tab`, `Shift-Tab` | Next or previous pane |
| `j` `k`, `↑` `↓` | Move the selection |
| `g` `G` | First or last row. In a watchlist or holdings, `g` makes a forever order. |
| `z` | Fill the window with this pane, or go back |
| `Ctrl-K`, `:` | Action menu, or type a command |
| `n`, `F`, `T` | Notes, funds, themes |
| `H` | Hide or show your account figures, for when you share the screen |
| `r` | Refresh |
| `Ctrl-L` | Everything teji has told you |
| `Esc`, `q` | Close the top window, or quit |

| Where | Keys |
|---|---|
| Watchlist | `/` add · `d` remove · `J` `K` reorder · `[` `]` change list · `w` manage lists · `:wl group NAME` put the row in a group · `b` buy · `s` sell · `g` forever order · `a` alert · `D` company |
| Chart | `i` interval · `I` indicator · `h` `l` candles · `v` volume · `/` any instrument |
| Depth | `d` 20 levels · `Enter` or `z` zoom |
| Option chain | `[` `]` expiry · `h` `l` calls or puts · `u` next index · `/` a share · `i` IV and Greeks, or open interest · `o` lots or quantity · `c` chart of the option |
| Orders | `Space` mark · `Ctrl-A` mark all · `x` cancel · `m` change · `Enter` details |
| Positions | `x` exit · `c` convert · `u` group by underlying · `S` sort |
| Alerts | `a` new · `e` edit · `r` on or off · `d` delete · `Enter` history |
| Replay | `Space` pause · `←` `→` one minute · `↑` `↓` speed · `g` `G` start or end · `q` quit |

## Orders

Turn orders on once with `teji trading on`. Turn them off again with `teji trading off`.

**In the app,** press `b` or `s` on any instrument. Fill in the form, press `Enter` for the review, and `y` to send it.

![The review shown before an order is sent](images/order-review.png)

**On the command line,** run the command as it is to see what it would send. Add `--confirm` to send it.

The Orders workspace (`5`) shows what became of it. There, `m` changes an open order and `x` cancels it.

If a position, holding, order or forever order changes while its form or review is open, teji sends nothing. It says what changed and asks you to review again.

![The Orders workspace with today's orders, forever orders and an alert that places an order](images/orders.png)

A limit order:

```sh
teji orders place --exchange NSE --tradingsymbol INFY --transaction-type BUY \
  --order-type LIMIT --quantity 1 --price 1500 --product CNC
```

An order with a target and a stop loss. `--trail 5` would move the stop up as the price rises:

```sh
teji super place --exchange NSE --tradingsymbol INFY --transaction-type BUY \
  --quantity 1 --product CNC --price 1500 --target 1560 --stop-loss 1470
```

An order placed at night, sent 30 minutes after the market opens:

```sh
teji orders place --variety amo --amo-time open-30 --exchange NSE --tradingsymbol INFY \
  --transaction-type BUY --order-type LIMIT --quantity 1 --price 1500 --product CNC
```

An order that Dhan places when an indicator crosses, even when teji is closed:

```sh
teji alerts order --name 'Golden cross' --lhs NSE:INFY --indicator SMA_50 \
  --operator crosses-above --than SMA_200 \
  --order '{"exchange":"NSE","tradingsymbol":"INFY","transaction_type":"BUY","order_type":"LIMIT","product":"CNC","quantity":1,"price":1500}'
```

| Product | Means | Dhan's word |
|---|---|---|
| `CNC` | Shares you take delivery of | `CNC` |
| `MIS` | Closed the same day | `INTRADAY` |
| `NRML` | Futures and options you carry | `MARGIN` |
| `MTF` | Shares bought with Dhan's funding | `MTF` |

**Before your first real order,** register your address with `teji static-ip set`, then check with `teji trading`. Dhan keeps an address for at least 7 days. To sell shares without DDPI, run `teji edis approve` that day.

**If you lose the connection while ordering,** don't send the order again. teji looks it up and tells you whether Dhan has it. If it can't tell, look at `teji orders list`.

## US stocks

You need Dhan's US account for this. Prices and amounts are in dollars.

```sh
teji us search apple                       # the symbol, and whether it is sold in parts
teji us status                             # whether the US market is open
teji us cost AAPL --quantity 0.5 --price 280
teji us buy AAPL --amount 50               # 50 dollars at the market price
teji us buy AAPL --quantity 0.5 --price 280
teji us sell AAPL --quantity 1 --trigger-price 250
teji us holdings
teji us orders
```

Like every order, these only show what they would send until you add `--confirm`. `teji us modify` changes the shares or the limit price, and `teji us cancel` cancels. `teji us price AAPL --watch` streams the price.

In the app, open Trades (`6`) and press `]` until you reach US shares. `b` buys and `s` sells the selected stock, and both ask you to review the order first. `d` in US orders cancels.

- **An amount in dollars** is a market order, so it takes no price, and it cannot be changed after it is placed.
- **A stop order** can change its shares and limit price. Dhan's request has no field for the trigger price.
- **Targets and stop losses** attached to a US order are not supported.
- **Static IP.** Dhan's US pages do not ask for one, so teji leaves that check to Dhan.
- **Not tried on a real US account.** Start with a small amount, and compare it with the Dhan app.

## Alerts

| | A plain alert | A conditional order |
|---|---|---|
| Kept | On your computer | At Dhan |
| Works while teji is closed | No | Yes |
| Does | Rings | Places up to 15 orders, once |
| Can watch | Price, day's change and more | A price or an indicator, of shares and indices |
| Make one | `a` in the app, or `teji alerts create` | `a`, then ATO, or `teji alerts order` |

```sh
teji alerts create --name 'INFY target' --lhs NSE:INFY --operator '>=' --value 1600 --confirm
```

## Workflows

**Start the day**

```sh
teji auth renew || teji auth login     # another 24 hours, or a new token
teji doctor                            # is everything reachable?
teji portfolio positions
teji                                   # and open the app
```

**Study an option strategy, then try it for real**

```sh
teji options backtest NIFTY --from 2026-10-01 --to 2026-10-31 --stop 30   # how did it do?
teji options replay NIFTY --date 2026-10-05                               # what happened on a bad day?
teji options chain NIFTY --strikes 5                                      # what does it cost now?
```

The results leave out brokerage, taxes and slippage, and past days do not tell you about the next one. A month takes a minute or two the first time. teji keeps each past day on your computer, so the next run is quick. `teji market cache clear` removes them.

**Keep records for your tax return**

```sh
teji trades history --from 2026-04-01 --to 2027-03-31 --csv > trades.csv
teji ledger --from 2026-04-01 --to 2027-03-31 --csv > ledger.csv
```

**Guard against a bad day**

```sh
teji pnl-exit set --help      # close positions at a day's profit or loss
teji killswitch on --confirm  # no more trading today
```

**Do something when an order fills.** Your command gets `TEJI_ORDER_ID`, `TEJI_ORDER_NAME`, `TEJI_ORDER_SIDE`, `TEJI_ORDER_QUANTITY` and `TEJI_ORDER_PRICE`. It runs once for each filled order, whichever app placed it, but only while teji is open:

```sh
teji stream orders --on-fill 'echo "$TEJI_ORDER_SIDE $TEJI_ORDER_QUANTITY $TEJI_ORDER_NAME at $TEJI_ORDER_PRICE" >> fills.txt'
```

**Get candles for your own analysis**

```sh
token=$(teji market resolve NSE:INFY --json | jq '.matches[0].instrument_token')
teji historical candles --instrument-token "$token" --interval day \
  --from '2026-01-01 00:00:00' --to '2026-12-24 23:59:59' --json > infy.json
```

## Scripts and JSON

- **`--json` works on every command.** Fields keep their names between versions where Dhan allows it.
- **Data and messages are separate.** Data goes to standard output. Hints, warnings and errors go to standard error.
- **Exit codes** are `0` for success or a dry run, `1` for a failure, and `2` for a command written wrongly.
- **A missing instrument is not a failure.** `teji market ltp NSE:NOPE` warns and returns `{}`.
- **`teji stream … --json`** prints one line of JSON for each update.

An error looks like this:

```json
{
  "error": {
    "message": "not logged in; run `teji auth login`",
    "type": "MissingSession"
  },
  "ok": false
}
```

`teji request get PATH` reads anything else. Use teji's names, such as `/portfolio/holdings`, or Dhan's own, such as `/v2/fundlimit`.

## Settings

The app writes `tui.json` as you change things, and you can edit it while teji is closed. `teji config path` prints the folder. A setting that teji can't read falls back to its default.

| Setting | Values |
|---|---|
| `theme` | A name from the picker, such as `"nord"`, or an object of your own colours |
| `chart_interval` | `1m`, `5m`, `15m`, `1h`, `1d` |
| `chart_indicator` | `none`, `sma`, `ema`, `bollinger`, `rsi`, `macd` |
| `chart_volume` | `true`, `false` |
| `default_product` | `CNC`, `MIS`, `NRML`, `MTF` |
| `remember_fno_quantity` | `true` keeps your last futures and options quantity in the form |
| `option_oi_lots` | `true` shows open interest in lots |
| `privacy` | `true` hides your account figures, as `H` does |
| `positions_grouping` | `underlying`, `underlying_expiry` |
| `movers_universe` | `nifty50`, `nifty100`, `nifty500`, `fno`, `all` |
| `on_fill` | A command to run when an order fills |
| `update_check` | `false` stops the daily look at GitHub for a newer teji |
| `poll_secs` | How often to read each list again, from 2 to 600 seconds |

These are the usual times. `gtt` is for forever orders, and `margins` is for funds:

```json
{ "poll_secs": { "orders": 5, "positions": 5, "holdings": 30, "margins": 30, "gtt": 60, "alerts": 60 } }
```

A theme of your own can set `background`, `surface`, `text`, `text_muted`, `border`, `selection`, `accent`, `up`, `down`, `warning`, `error` and `info`, each as a colour like `"#7aa2f7"`.

## Troubleshooting

Start with `teji doctor`. It checks your settings, your token, Dhan and whether a newer teji is out, and says what is wrong.

| You see | Why, and what to do |
|---|---|
| `not logged in` or `session expired` | Tokens last 24 hours. Run `teji auth login`. |
| `need Dhan's paid data plan` (806 or DH-902) | Live prices, charts and option chains need the plan. The rest still works. |
| `five feeds were already open` (805) | Another program uses your live connections. Close one. |
| `Dhan takes orders only from your account's static IP` (DH-911) | Run `teji static-ip show`. Your address may have changed. |
| An order is refused as read-only | Run `teji trading on`. |
| A share can't be sold | Without DDPI, run `teji edis approve` first, each day. |
| `Reconnecting: …` | The connection dropped. teji comes back by itself, and there is nothing to do. |
| An instrument is missing | Run `teji market cache refresh` to download the list again. |
| Depth says there is none | An index has no order book. Select a share, future or option. |
| Colours look wrong | Use a terminal with 24-bit colour, or press `T` and choose `system`. |

To report a problem, open an [issue](https://github.com/Anny26022/teji/issues) with the command, the message and `teji --version`. Take out tokens, client IDs and account details first.
