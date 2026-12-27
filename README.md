<div align="center">

# teji

**Dhan in your terminal.** Live prices, charts, option chains, orders and past trades, as a full-screen app or one command at a time.

[Try the demo](#try-it-without-an-account) · [Install](#install) · [Guide](docs/guide.md) · [Command reference](docs/CLI_REFERENCE.md) · [Architecture](docs/architecture.md) · [Rust library](crates/client/README.md)

<img src="docs/images/demo.gif" alt="teji showing an account overview, a watchlist with a live chart, 20 levels of depth, an order review, the NIFTY option chain and a replay of a past straddle" width="900">

<sub>Every picture here shows teji's demo. The account and the prices are made up.</sub>

</div>

> [!IMPORTANT]
> **teji is not made, endorsed or supported by Dhan or Zerodha.** It is a modified version of Zerodha's MIT-licensed [Kite CLI](https://github.com/zerodha/kite-cli), changed to work with Dhan's API. "Dhan", "Zerodha" and "Kite" belong to their owners.

> [!WARNING]
> **This is an early version.** Signing in and viewing funds, holdings and super orders have been checked on a real account. Everything else, including placing orders, live prices, charts, past trades and the ledger, has only been tested against a simulated Dhan server. Compare every figure with the Dhan app, and leave orders off unless you accept the risk. teji can contain mistakes that cost money, and it comes with no warranty.

## Contents

[What it does](#what-it-does) · [Try it without an account](#try-it-without-an-account) · [Install](#install) · [Sign in](#sign-in) · [First commands](#first-commands) · [What you need from Dhan](#what-you-need-from-dhan) · [Orders and safety](#orders-and-safety) · [Practice mode](#practice-mode) · [Options](#options) · [Scripts](#scripts) · [Live data](#live-data) · [Configuration](#configuration) · [Rust library](#rust-library) · [How it works](#how-it-works) · [Limits](#limits) · [Development](#development)

## What it does

- **Portfolio.** Holdings, positions, profit and loss, and funds.
- **Live prices and charts.** Watchlists, five-level depth, and candles with SMA, EMA, Bollinger Bands, RSI and MACD.
- **Deep order book.** 20 levels in the app and 200 on the command line, for NSE. The closing auction too.
- **Option chain.** IV, Greeks, open interest and its change, put-call ratio and max pain.
- **Past options.** Replay any day on a chart, or test selling a straddle at the same time each day. Up to five years back.
- **Orders.** Regular, after-market, sliced, super, basket and forever orders. Off until you turn them on.
- **US stocks.** Buy and sell NYSE and NASDAQ shares in dollars, by amount or in parts of a share.
- **Alerts.** Plain alerts that ring while teji is open, and conditional orders that wait at Dhan.
- **Past trades and ledger.** Any range of dates, with charges, as a table, JSON or CSV.
- **Yours to arrange.** Six workspaces, layouts of your own, notes and 22 themes.

| | |
|---|---|
| ![A watchlist, a five-minute chart, the order book and open orders](docs/images/trading.png) **Trading.** The chart and the order book follow the row you select. | ![The NIFTY option chain with IV and delta, beside charts of the index and one option](docs/images/option-chain.png) **Option chain.** Press `i` for IV and Greeks. `-P` marks a strike you have sold. |
| ![Account overview with positions, holdings, indices and movers](docs/images/overview.png) **Overview.** Your account and the market on one screen. | ![Twenty levels of the order book for INFY](docs/images/depth.png) **Depth.** Press `d` for 20 levels and `z` to fill the window. |
| ![An order review listing the symbol, side, quantity, price and margin](docs/images/order-review.png) **Order review.** Nothing is sent until you say yes here. | ![A past day of a NIFTY straddle played as a candle chart](docs/images/replay.png) **Replay.** Watch a past day of a straddle, minute by minute. |

More screens are in the [guide](docs/guide.md).

## Try it without an account

The demo runs teji against a made-up Dhan on your own computer. It needs no account or token, no order in it is real, and it leaves your own teji settings alone. You need Rust, Python 3.11 or newer, and macOS or Linux.

```sh
git clone https://github.com/Anny26022/teji && cd teji
cargo build
python3 scripts/demo.py                        # the full-screen app
python3 scripts/demo.py portfolio holdings     # or any single command
```

The first start downloads Dhan's public list of instruments, about 40 MB.

## Install

On macOS or Linux:

```sh
curl -fsSL https://raw.githubusercontent.com/Anny26022/teji/main/scripts/install.sh | sh
```

On Windows, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/Anny26022/teji/main/scripts/install.ps1 | iex
```

Run the same line again to update. teji looks for a newer release on GitHub once a day and shows it at the top of the app. Set `"update_check": false` in `tui.json` to stop that. The installer checks the download's SHA-256 and needs no administrator rights. teji goes to `~/.local/bin`, or `%LOCALAPPDATA%\Programs\teji` on Windows. Set `TEJI_INSTALL_DIR` for another folder, and delete the file to remove it.

You can also download it from [Releases](https://github.com/Anny26022/teji/releases). The files are not signed for macOS or Windows, so either may warn about one you download in a browser. From 0.1.2, the [GitHub CLI](https://cli.github.com) can check that this repository's release workflow built a file:

```sh
gh attestation verify FILE --repo Anny26022/teji --signer-workflow Anny26022/teji/.github/workflows/release.yml
```

To build it yourself, install [Rust](https://rustup.rs):

```sh
cargo install --locked --git https://github.com/Anny26022/teji teji
```

For Tab completion, add the line for your shell:

```sh
teji completions zsh > "${fpath[1]}/_teji"                       # zsh
teji completions bash > ~/.local/share/bash-completion/completions/teji
teji completions fish > ~/.config/fish/completions/teji.fish
```

## Sign in

```sh
teji auth login
```

Each token lasts 24 hours. There are three ways to get one:

| Way | Command | What to know |
|---|---|---|
| Paste a token | `teji auth login` | On [web.dhan.co](https://web.dhan.co), open Profile, then Trading & Data APIs, and click Generate Access Token. `teji auth renew` adds 24 hours while it still works. |
| API key | `teji auth login --with api-key` | The key lasts a year. After the first time, `teji auth login` only opens Dhan's sign-in page in your browser. |
| PIN and code | `teji auth login --with pin` | Needs TOTP turned on at Dhan Web. teji keeps neither the PIN nor the code. |

teji keeps the token, and the API key if you use one, in a file on your computer, and sends them only to Dhan. `teji doctor` checks that everything works, and `teji auth logout` removes the token from your computer.

## First commands

```sh
teji                                    # the full-screen app; ? shows the keys
teji portfolio holdings
teji portfolio positions
teji market ltp NSE:INFY NSE:RELIANCE
teji options chain NIFTY --strikes 5
teji trades history --from 2026-12-01 --csv > trades.csv
```

```console
$ teji options chain NIFTY --strikes 2
NIFTY · 2026-12-29 · Spot 26042.09 · Window PCR 0.784
Whole expiry: PCR 0.916 · Max pain 26000 (worked out by teji)
  CE VOL  SPREAD      ΔOI    CE OI  CE LTP  STRIKE   PE LTP     PE OI       ΔOI  SPREAD    PE VOL
 5720060    0.10   645075  5216775  208.60  25950     93.40   4930200  -1102275    0.10  12949691
 5749340    0.10  2004525  9539400  178.55  26000    113.30  10796850   3252675    0.10  10193940
10321227    0.10  1702275  6798075  151.20  * 26050  135.90   3859950  -1086300    0.10   6113931
 9915577    0.10  1003725  6199650  126.60  26100    161.25   3904200   -427200    0.10   4564820
 6625052    0.10  2095350  8271300  104.80  26150    189.40   4765575    952950    0.10   5561565
```

An instrument is always `EXCHANGE:SYMBOL`, such as `NSE:INFY` or `NFO:NIFTY26DEC26050CE`. `teji market search TITAN` finds the right one.

## What you need from Dhan

| For | You need |
|---|---|
| Portfolio, funds, orders, past trades, ledger | A Dhan account and an access token |
| Live prices, charts, option chain, past options, live US prices | Dhan's data plan (₹499 a month plus tax) |
| News, technical data and Dhan's own rankings of shares, futures and options | The ₹999 data plan |
| 20 levels of depth | A paid data plan |
| 200 levels of depth and the closing auction | The ₹999 data plan |
| Placing or changing orders | A static IP address registered with Dhan: `teji static-ip` |
| Selling shares from your demat account | DDPI, or a T-PIN approval each day: `teji edis` |

These were Dhan's prices in December 2026. teji itself is free.

## Orders and safety

teji is read-only until you run `teji trading on`. Four things then stand between you and a mistake:

1. **A command without `--confirm` sends nothing.** It prints exactly what it would send.
2. **The app shows a review.** It lists the order, its margin and what it does, and waits for your yes.
3. **An order is never sent twice.** If Dhan's answer is lost, teji looks the order up and tells you what it found.
4. **Dhan checks too.** It takes orders only from the static IP address you registered.

```console
$ teji orders place --exchange NSE --tradingsymbol INFY --transaction-type BUY \
    --order-type LIMIT --quantity 1 --price 1500 --product CNC
DRY RUN  nothing was sent to Dhan
BUY 1 NSE:INFY  LIMIT @ 1500  CNC

POST /v2/orders
exchangeSegment    NSE_EQ
orderType          LIMIT
price              1500.0
quantity           1
transactionType    BUY
…
hint: add --confirm to place the order
```

| To | Use |
|---|---|
| Add a target and a stop loss | `teji super place … --target 1560 --stop-loss 1470` |
| Wait for a price, for up to a year | `teji gtt place` (Dhan calls these forever orders) |
| Buy or sell when an indicator crosses | `teji alerts order … --indicator SMA_50 --operator crosses-above --than SMA_200` |
| Order after hours | `--variety amo`, with `--amo-time pre-open`, `open-30` or `open-60` to wait |
| Run your own command when an order fills | `teji stream orders --on-fill 'COMMAND'` |
| Close positions at a profit or loss limit | `teji pnl-exit` |
| Buy US shares for an amount in dollars | `teji us buy AAPL --amount 50` |
| Stop all trading for the day | `teji killswitch` |
| Close everything at market price | `teji portfolio exit-all`. Only `--confirm "EXIT ALL"` does it, and it cannot be undone. |

The [guide](docs/guide.md#orders) has a worked example of each.

## Practice mode

Add `--practice` to any command to use Dhan's sandbox, where no order is real:

```sh
teji --practice auth login     # asks for a sandbox token
teji --practice orders list
teji --practice                # the full-screen app, marked PRACTICE
```

Make the token at [cloud.dhanhq.co](https://cloud.dhanhq.co), under Sandbox. The practice login, watchlists and alerts are kept apart from your real ones, and `TEJI_ACCESS_TOKEN` is ignored. Orders still need `--confirm`, but not `teji trading on` or a static IP. **A command without `--practice` uses your real account.**

The sandbox has regular, after-market, sliced and forever orders. It has no live prices, super orders, baskets, conditional orders or P&L exit. Practice mode has not been checked with a real sandbox token yet.

| | Demo | Practice | Real account |
|---|---|---|---|
| Needs | Nothing | A sandbox token | A Dhan account |
| Prices | Made up, and moving | None | Real, with a data plan |
| Orders | Stay on your computer | Go to Dhan's sandbox | Real |
| Best for | Seeing what teji does | Testing an order script | Trading |

## Options

```sh
teji options chain NIFTY --strikes 10
teji options history NIFTY --date 2026-10-22 --interval 60    # one past day, as a table
teji options replay NIFTY --date 2026-10-22                   # the same day, played on a chart
teji options backtest NIFTY --from 2026-10-01 --to 2026-10-09 --stop 30
```

```console
NIFTY · sell a straddle
DATE         CALL    PUT  OPENED  CLOSED  AT     BY    POINTS  LOWEST
2026-10-01  26100  26100  294.83  287.66  15:15  time    7.17  -40.42
2026-10-02  26100  26100  267.52  284.14  15:15  time  -16.62  -21.33
2026-10-05  25900  25900  145.15  193.65  14:37  stop  -48.50  -48.50
…
Days won      3 of 7
Total points  -77.94
Largest fall  101.89
hint: points are for one share, before brokerage, taxes and slippage
```

Add `--side buy`, `--away 2` for a strangle, or `--entry` and `--exit` to change the times. teji holds the strikes it chose at the entry, even when the price moves away. If Dhan's data runs out, the day is left out and counted, so a total never hides it.

## Scripts

Every command takes `--json`. Data goes to standard output; hints and errors go to standard error.

```sh
# Your three best holdings
teji portfolio holdings --json | jq -r 'sort_by(-.pnl) | .[:3][] | "\(.tradingsymbol)\t\(.pnl)"'

# A notification on macOS for each fill, from any app
teji stream orders --on-fill 'osascript -e "display notification \"$TEJI_ORDER_SIDE $TEJI_ORDER_QUANTITY $TEJI_ORDER_NAME\""'

# Live prices as JSON, one line for each update, until you stop it
teji stream ticks NSE:INFY NSE:SBIN --json --limit 0 --timeout-seconds 0
```

| Exit code | Meaning |
|---|---|
| `0` | It worked, or it was a dry run |
| `1` | It failed. With `--json`, the reason is in `error.message` |
| `2` | The command was written wrongly |

The same rules suit an AI agent. It can read anything, sees the exact request before any order, and cannot trade unless you turned orders on. Remember that a program that can run `teji` can also add `--confirm`: leave orders off, or give it `--practice`.

## Live data

teji uses up to three of the five live connections that Dhan allows for each account.

| Feed | Command | In the app |
|---|---|---|
| Prices, for up to 5,000 instruments | `teji stream ticks NSE:INFY` | Always on |
| Your orders, from any app | `teji stream orders` | Always on |
| 20 or 200 levels of depth, NSE only | `teji stream depth NSE:INFY --levels 20` | `d` in the Depth pane |
| Closing auction | `teji stream auction NSE:INFY` | – |

**When a connection drops,** teji connects again by itself, waiting 1 second at first and up to 30. It then asks for the same instruments again and reads your orders, so a fill during the gap is not missed. An old order book is taken off the screen, not left there looking live. [Architecture](docs/architecture.md#live-data) explains the design, and what was taken from Kite CLI and what was changed.

## Configuration

`teji config path` prints where the settings are: `~/.config/teji` on Linux, `~/Library/Application Support/teji` on macOS and `%APPDATA%\teji` on Windows.

| File | Holds |
|---|---|
| `config.json` | Your token, client ID and whether orders are on. Only you can read it on Linux and macOS. |
| `tui.json` | Theme, chart settings, layouts and `on_fill` |
| `watchlists.json`, `alerts.json`, `notes.json` | What you made in teji. Dhan does not have a copy. |
| `practice/` | The practice login, watchlists and alerts |

```json
{
  "theme": "github-dark",
  "chart_interval": "15m",
  "chart_indicator": "ema",
  "on_fill": "say order filled"
}
```

| Variable | Does |
|---|---|
| `TEJI_ACCESS_TOKEN`, `TEJI_USER_ID` | Sign in without saving a token |
| `TEJI_CONFIG` | Uses another `config.json`, with the watchlists and alerts beside it. `--config` does the same. |
| `NO_COLOR` | Turns off colours in command output |

Every setting is in the [guide](docs/guide.md#settings).

## Rust library

The part that talks to Dhan is a library, [`teji-client`](crates/client/README.md). It has typed calls, a live price feed that reconnects, and tokens that never appear in debug output.

```rust
let dhan = TejiClient::builder("your client ID")
    .access_token(AccessToken::new(std::env::var("DHAN_ACCESS_TOKEN")?)?)
    .dhan()
    .base_url(DHAN_BASE_URL)
    .build()?;
for holding in dhan.holdings().await? {
    println!("{} {}", holding.tradingsymbol, holding.quantity);
}
```

## How it works

```mermaid
flowchart LR
    app["Full-screen app<br/>src/tui"] --> client
    cli["Commands<br/>src/commands"] --> client
    client["teji-client"] --> map["Dhan translation<br/>crates/client/src/dhan"]
    client --> feeds["Live feeds<br/>crates/client/src/ticker"]
    map -->|HTTPS| dhan[("Dhan API v2")]
    feeds -->|WebSocket| dhan
    list["Instrument list<br/>src/instruments"] --> map
```

The app and the commands share one client. They speak in Kite's shapes, which teji inherited, and one layer turns each request into Dhan's and each answer back. A request that Dhan has no match for is refused before anything is sent. Read [Architecture](docs/architecture.md) before changing the code.

## Limits

- **Not supported:** new MCX orders, two-leg (OCO) forever orders, currency, mutual funds and IPO bids.
- **Alerts that only ring** work while teji is open. For one that works when it is closed, use `teji alerts order`.
- **Deep depth** is for NSE only, as Dhan has no other.
- **One day per token.** Dhan ends each token after 24 hours.
- **Dhan's speed limits.** teji spaces its requests to stay inside them, so a month of past options takes a minute or two the first time.

Something not working? Run `teji doctor`, then see [Troubleshooting](docs/guide.md#troubleshooting).

## Documentation

| Page | For |
|---|---|
| [Guide](docs/guide.md) | Every screen, the keys, orders, workflows, settings and troubleshooting |
| [Command reference](docs/CLI_REFERENCE.md) | Every command and option, generated from teji itself |
| [Architecture](docs/architecture.md) | How the code fits together, and the live-data design |
| [Rust library](crates/client/README.md) | Using `teji-client` in your own program |
| [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) | Sending a change, or reporting a security problem |

## Development

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python3 scripts/demo.py --serve     # a made-up Dhan to build against
```

No test calls Dhan. Never put a token, client ID or account details in an issue.

## Licence

[MIT](LICENSE). Copyright Zerodha Technology Pvt. Ltd. for Kite CLI and its Rust client, and the teji contributors for the changes.
