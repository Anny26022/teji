# CLI reference

This file is generated from `teji --help` and the `--help` of every subcommand.
Do not edit it by hand. After you change help text in `src/cli.rs`, run:

```bash
cargo build && python3 scripts/gen-cli-reference.py
```

## `teji`

```text
An unofficial, open-source terminal and command line for Dhan: portfolio, orders, past trades, live prices, charts, option chains and alerts. Not affiliated with Dhan or Zerodha. `teji auth login` signs you in for 24 hours. teji is read-only until you run `teji trading on`. Use --json for stable machine-readable output.

Usage: teji [OPTIONS] [COMMAND]

Commands:
  completions  Generate a shell completion script on stdout
  options      Option chain snapshots
  doctor       Verify install, config, auth sources, and read-only API reachability
  trading      Turn orders on or off, or show whether Dhan takes them from here
  config       Manage the teji config file (see `teji config path`)
  auth         Interactive token login and logout
  user         User profile and available funds/margins
  orders       Order book, trades, order history, and safe order writes
  super        Super orders: an entry with its target and stop loss
  us           US stocks: search, prices, holdings, funds and orders in dollars
  static-ip    Show or register the address that Dhan takes your orders from
  edis         Approve shares for sale, if your account has no DDPI
  killswitch   Stop all trading on your account for the day, or show whether it is stopped
  pnl-exit     Close positions when the day's profit or loss reaches a limit
  movers       Shares, futures and options that moved the most today
  news         Market news. Needs Dhan's ₹999 data plan
  company      A company's 52-week range, size, ratios and shareholders
  trades       Past trades with their charges. Today's are in `teji orders trades`
  ledger       Account ledger: payins, payouts, settlements and charges
  portfolio    Long-term holdings, intraday/overnight positions, and conversion
  market       Instruments, quotes, search/resolve helpers, and market data snapshots
  quotes       Backwards-compatible quote commands. Prefer `teji market ...`
  historical   Historical candle data
  margins      Order margin, basket margin, and charges calculators
  gtt          Good Till Triggered (GTT) triggers
  alerts       Price alerts, and orders that wait for a price or an indicator
  stream       WebSocket live tick stream helpers
  watchlist    Watchlists kept on this computer and shared with the TUI
  tui          Interactive terminal trading UI: watchlist, positions, orders, holdings
  request      Authenticated raw API escape hatch, for the paths teji supports
  help         Print this message or the help of the given subcommand(s)

Options:
  -h, --help
          Print help (see a summary with '-h')

  -V, --version
          Print version

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Quick start:
  teji doctor
  teji auth login
  teji user profile

Common reads:
  teji market ltp NSE:INFY NSE:RELIANCE
  teji market resolve NSE:INFY
  teji portfolio holdings
  teji orders list

Safety:
  Order, GTT, alert, watchlist, portfolio-convert, and raw write commands dry-run by default.
  Add --confirm only when you intend to send a live write to Dhan. Orders also need `teji trading on`.
```

### `teji completions`

```text
Generate a shell completion script on stdout

Usage: teji completions [OPTIONS] <SHELL>

Arguments:
  <SHELL>  [possible values: bash, elvish, fish, powershell, zsh]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji options`

```text
Option chain snapshots

Usage: teji options [OPTIONS] <COMMAND>

Commands:
  chain     Show calls and puts around the nearest strike to spot
  history   One past day of an option or a straddle near the money, up to five years back
  replay    Play a past day back on a chart, candle by candle
  backtest  Test selling or buying a straddle or strangle at the same time each day
  help      Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji options chain`

```text
Show calls and puts around the nearest strike to spot

Usage: teji options chain [OPTIONS] <UNDERLYING>

Arguments:
  <UNDERLYING>  Contract name, for example NIFTY or BANKNIFTY

Options:
      --expiry <EXPIRY>    Nearest active expiry or an exact YYYY-MM-DD [default: nearest]
      --strikes <STRIKES>  Number of strikes on each side of ATM (0 to 25) [default: 10]
      --watch              Wait five seconds between snapshots, until interrupted. JSON uses one line per snapshot
  -h, --help               Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji options history`

```text
One past day of an option or a straddle near the money, up to five years back

Usage: teji options history [OPTIONS] --date <DATE> <UNDERLYING>

Arguments:
  <UNDERLYING>
          Contract name, for example NIFTY, SENSEX or RELIANCE

Options:
      --expiry <EXPIRY>
          Weekly or monthly contracts. Without this: week for NIFTY and SENSEX, month for the rest

          [possible values: week, month]

      --nth <NTH>
          1 is the nearest expiry on that day, 2 the next and 3 the one after

          [default: 1]

      --date <DATE>
          The day, as yyyy-mm-dd

      --option <OPTION>
          A call, a put, or both together

          [default: straddle]
          [possible values: straddle, ce, pe]

      --strike <STRIKE>
          Strikes above the money, or below it when negative. Dhan keeps 10 for an index's nearest expiry and 3 for the rest

          [default: 0]

      --interval <INTERVAL>
          Candle size in minutes

          [default: 1]
          [possible values: 1, 5, 15, 60]

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji options history NIFTY --date 2026-10-27
  teji options history RELIANCE --date 2026-10-27 --option ce --strike 1 --interval 15

Dhan keeps past options by their distance from the money, so the strike changes when the price moves. Each day is kept on this computer and fetched only once.
```

#### `teji options replay`

```text
Play a past day back on a chart, candle by candle

Usage: teji options replay [OPTIONS] --date <DATE> <UNDERLYING>

Arguments:
  <UNDERLYING>  Contract name, for example NIFTY, SENSEX or RELIANCE

Options:
      --expiry <EXPIRY>      Weekly or monthly contracts. Without this: week for NIFTY and SENSEX, month for the rest [possible values: week, month]
      --nth <NTH>            1 is the nearest expiry on that day, 2 the next and 3 the one after [default: 1]
      --date <DATE>          The day, as yyyy-mm-dd
      --option <OPTION>      A call, a put, or both together [default: straddle] [possible values: straddle, ce, pe]
      --strike <STRIKE>      Strikes above the money, or below it when negative. Dhan keeps 10 for an index's nearest expiry and 3 for the rest [default: 0]
      --interval <INTERVAL>  Candle size in minutes [default: 1] [possible values: 1, 5, 15, 60]
  -h, --help                 Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji options backtest`

```text
Test selling or buying a straddle or strangle at the same time each day

Usage: teji options backtest [OPTIONS] --from <DATE> <UNDERLYING>

Arguments:
  <UNDERLYING>
          Contract name, for example NIFTY, SENSEX or RELIANCE

Options:
      --expiry <EXPIRY>
          Weekly or monthly contracts. Without this: week for NIFTY and SENSEX, month for the rest

          [possible values: week, month]

      --nth <NTH>
          1 is the nearest expiry on that day, 2 the next and 3 the one after

          [default: 1]

      --from <DATE>
          First day, as yyyy-mm-dd

      --to <DATE>
          Last day, as yyyy-mm-dd. Yesterday when left out

      --side <SIDE>
          Sell or buy both options

          [default: sell]
          [possible values: sell, buy]

      --away <AWAY>
          Strikes from the money for each option. 0 is a straddle, more is a strangle

          [default: 0]

      --entry <ENTRY>
          When to open, as hh:mm

          [default: 09:20]

      --exit <EXIT>
          When to close, as hh:mm

          [default: 15:15]

      --stop <PERCENT>
          Close when the loss reaches this percentage of the opening price

      --target <PERCENT>
          Close when the profit reaches this percentage of the opening price

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji options backtest NIFTY --from 2026-10-01 --to 2026-10-31 --stop 30
  teji options backtest BANKNIFTY --from 2026-10-01 --side buy --away 2 --entry 09:30 --exit 15:00

The strikes are chosen at the entry time and held. Results are in points for one share, before brokerage, taxes and slippage. Stops are checked at the end of each minute. A month takes a minute or two the first time.
```

### `teji doctor`

```text
Verify install, config, auth sources, and read-only API reachability

Usage: teji doctor [OPTIONS]

Options:
      --no-live
          Skip the live check of your token

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji doctor
  teji doctor --no-live

`doctor` never prints full credentials. Without auth it reports setup steps instead of failing early.
```

### `teji trading`

```text
Turn orders on or off, or show whether Dhan takes them from here

Usage: teji trading [OPTIONS] [STATE]

Arguments:
  [STATE]
          [possible values: on, off]

Options:
  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji trading
  teji trading on
  teji trading off

teji starts read-only: until you run `teji trading on`, no command or key can send an order, not even with --confirm. `teji trading off` also stops a teji that is already open. Dhan takes API orders only from the static IP of your account, and this command says whether that is where you are.
```

### `teji config`

```text
Manage the teji config file (see `teji config path`)

Usage: teji config [OPTIONS] <COMMAND>

Commands:
  path  Print the config path
  show  Show the saved session, redacted by default
  help  Print this message or the help of the given subcommand(s)

Options:
  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji config path
  teji config show
  teji config show --reveal
```

#### `teji config path`

```text
Print the config path

Usage: teji config path [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji config show`

```text
Show the saved session, redacted by default

Usage: teji config show [OPTIONS]

Options:
      --reveal  Reveal secrets. Avoid in shared shells/logs
  -h, --help    Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji auth`

```text
Interactive token login and logout

Usage: teji auth [OPTIONS] <COMMAND>

Commands:
  login   Sign in to Dhan
  renew   Swap the saved token for one with another 24 hours, while it still works
  logout  Remove the saved token from this computer
  help    Print this message or the help of the given subcommand(s)

Options:
  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji auth login
  teji auth renew
  teji auth logout

`teji auth login` asks for an access token made on Dhan Web, or signs you in with an API key or your PIN; see `teji auth login --help`. The token works for 24 hours. `teji auth renew` adds another 24 while it still works.
```

#### `teji auth login`

```text
Sign in to Dhan

Usage: teji auth login [OPTIONS]

Options:
      --with <WITH>
          How to sign in. Without it, teji uses a saved API key, or asks for a token

          [possible values: token, pin, api-key]

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Ways to sign in:
  token    paste an access token made on Dhan Web
  pin      your PIN and the code from your authenticator app; first turn on TOTP on Dhan Web
  api-key  Dhan's own sign-in page in your browser; teji keeps the API key, which lasts a year, and uses it the next time

Every token lasts 24 hours. A new token from pin or api-key can end the one you use elsewhere.
```

#### `teji auth renew`

```text
Swap the saved token for one with another 24 hours, while it still works

Usage: teji auth renew [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji auth logout`

```text
Remove the saved token from this computer

Usage: teji auth logout [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji user`

```text
User profile and available funds/margins

Usage: teji user [OPTIONS] <COMMAND>

Commands:
  profile  Retrieve the logged-in user's profile
  margins  Retrieve funds and margins for all segments or one segment
  help     Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji user profile`

```text
Retrieve the logged-in user's profile

Usage: teji user profile [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji user margins`

```text
Retrieve funds and margins for all segments or one segment

Usage: teji user margins [OPTIONS]

Options:
      --segment <SEGMENT>  equity or commodity [possible values: equity, commodity]
  -h, --help               Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji orders`

```text
Order book, trades, order history, and safe order writes

Usage: teji orders [OPTIONS] <COMMAND>

Commands:
  list    Retrieve today's order book
  get     Retrieve history for one order_id
  trades  Retrieve all trades for the day or trades for one order_id
  place   Place an order. Dry-runs unless --confirm is provided
  modify  Modify an open/pending order. Dry-runs unless --confirm is provided
  cancel  Cancel an open/pending order. Dry-runs unless --confirm is provided
  basket  Place up to 15 orders together. Dry-runs unless --confirm is provided
  help    Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji orders list`

```text
Retrieve today's order book

Usage: teji orders list [OPTIONS]

Options:
      --status <STATUS>                Filter by status, ignoring case. OPEN includes working and trigger-pending orders
      --tradingsymbol <TRADINGSYMBOL>  Client-side filter by tradingsymbol
  -h, --help                           Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji orders get`

```text
Retrieve history for one order_id

Usage: teji orders get [OPTIONS] <ORDER_ID>

Arguments:
  <ORDER_ID>  Dhan order ID

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji orders trades`

```text
Retrieve all trades for the day or trades for one order_id

Usage: teji orders trades [OPTIONS]

Options:
      --order-id <ORDER_ID>  Limit trades to this order ID
  -h, --help                 Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji orders place`

```text
Place an order. Dry-runs unless --confirm is provided

Usage: teji orders place [OPTIONS] --exchange <EXCHANGE> --tradingsymbol <TRADINGSYMBOL> --transaction-type <TRANSACTION_TYPE> --order-type <ORDER_TYPE> --quantity <QUANTITY> --product <PRODUCT>

Options:
      --variety <VARIETY>
          Order variety

          [default: regular]
          [possible values: regular, amo, co, iceberg, auction]

      --exchange <EXCHANGE>
          Exchange to send the order to

          [possible values: NSE, BSE, NFO, BFO, CDS, BCD, MCX, NCO]

      --tradingsymbol <TRADINGSYMBOL>
          Exchange trading symbol, for example INFY, RELIANCE, NIFTY24JANFUT

      --transaction-type <TRANSACTION_TYPE>
          BUY or SELL

          [possible values: BUY, SELL]

      --order-type <ORDER_TYPE>
          MARKET, LIMIT, SL, SL-M

          [possible values: MARKET, LIMIT, SL, SL-M]

      --quantity <QUANTITY>
          Number of shares/contracts/units to transact

      --product <PRODUCT>
          CNC, NRML, MIS, MTF, etc

          [possible values: CNC, NRML, MIS, MTF, CO, BO]

      --price <PRICE>
          Limit price for LIMIT/SL orders. Omit or use 0 for MARKET orders

      --trigger-price <TRIGGER_PRICE>
          Trigger price for SL/SL-M orders

      --disclosed-quantity <DISCLOSED_QUANTITY>
          Quantity disclosed to the market for equity orders

      --validity <VALIDITY>
          DAY, IOC, TTL

          [possible values: DAY, IOC, TTL]

      --validity-ttl <VALIDITY_TTL>
          TTL validity in minutes. Used only when --validity TTL

      --iceberg-legs <ICEBERG_LEGS>
          Number of iceberg legs, between 2 and 50

      --iceberg-quantity <ICEBERG_QUANTITY>
          Quantity per iceberg leg. Not available on Dhan

      --auction-number <AUCTION_NUMBER>
          Auction number for auction variety orders

      --market-protection <MARKET_PROTECTION>
          Dhan sets the price protection of MARKET and SL-M orders itself, so this can be left out

      --autoslice
          Enable autoslice for freeze-quantity orders

      --amo-time <AMO_TIME>
          When Dhan sends an after-market order to the exchange. Needs --variety amo

          Possible values:
          - pre-open: Before the market opens
          - open:     When the market opens. This is the default
          - open-30:  30 minutes after it opens
          - open-60:  60 minutes after it opens

      --tag <TAG>
          Optional alphanumeric order tag, max 20 characters

      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji orders place --exchange NSE --tradingsymbol INFY --transaction-type BUY --order-type MARKET --quantity 1 --product CNC --validity DAY --market-protection -1
  teji orders place --exchange NSE --tradingsymbol INFY --transaction-type BUY --order-type LIMIT --quantity 1 --product CNC --price 1500 --validity DAY

The command prints a dry-run request by default. Add --confirm only to place a live order.
```

#### `teji orders modify`

```text
Modify an open/pending order. Dry-runs unless --confirm is provided

Usage: teji orders modify [OPTIONS] --order-id <ORDER_ID>

Options:
      --variety <VARIETY>
          Order variety

          [default: regular]
          [possible values: regular, amo, co, iceberg, auction]

      --order-id <ORDER_ID>
          Dhan order_id to modify

      --order-type <ORDER_TYPE>
          New order type

          [possible values: MARKET, LIMIT, SL, SL-M]

      --quantity <QUANTITY>
          New quantity

      --price <PRICE>
          New limit price

      --trigger-price <TRIGGER_PRICE>
          New trigger price

      --disclosed-quantity <DISCLOSED_QUANTITY>
          New disclosed quantity

      --validity <VALIDITY>
          New order validity

          [possible values: DAY, IOC, TTL]

      --validity-ttl <VALIDITY_TTL>
          New TTL validity in minutes. Used only when --validity TTL

      --market-protection <MARKET_PROTECTION>
          Dhan sets the price protection of MARKET and SL-M orders itself, so this can be left out

      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Example:
  teji orders modify --order-id 151220000000000 --quantity 2 --price 1500

The command prints a dry-run request by default. Add --confirm only to modify a live order.
```

#### `teji orders cancel`

```text
Cancel an open/pending order. Dry-runs unless --confirm is provided

Usage: teji orders cancel [OPTIONS] --order-id <ORDER_ID>

Options:
      --variety <VARIETY>
          Order variety

          [default: regular]
          [possible values: regular, amo, co, iceberg, auction]

      --order-id <ORDER_ID>
          Dhan order_id to cancel

      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Example:
  teji orders cancel --order-id 151220000000000

The command prints a dry-run request by default. Add --confirm only to cancel a live order.
```

#### `teji orders basket`

```text
Place up to 15 orders together. Dry-runs unless --confirm is provided

Usage: teji orders basket [OPTIONS]

Options:
      --file <PATH>
          JSON array file

      --input-json <JSON_ARRAY>
          Inline JSON array

      --order <JSON_OBJECT>
          Repeatable inline JSON object; objects are combined into an array

      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Example:
  teji orders basket --order '{"exchange":"NSE","tradingsymbol":"INFY","transaction_type":"BUY","order_type":"LIMIT","product":"CNC","quantity":1,"price":1500}' --order '{…}'

Each order has the fields of `teji orders place`. Dhan may take some and refuse others.
```

### `teji super`

```text
Super orders: an entry with its target and stop loss

Usage: teji super [OPTIONS] <COMMAND>

Commands:
  list    Super orders with their exits
  place   Place an entry with a target and a stop loss. Dry-runs unless --confirm is provided
  modify  Change a super order. Dry-runs unless --confirm is provided
  cancel  Cancel one leg of a super order. Dry-runs unless --confirm is provided
  help    Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji super list`

```text
Super orders with their exits

Usage: teji super list [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji super place`

```text
Place an entry with a target and a stop loss. Dry-runs unless --confirm is provided

Usage: teji super place [OPTIONS] --exchange <EXCHANGE> --tradingsymbol <TRADINGSYMBOL> --transaction-type <TRANSACTION_TYPE> --quantity <QUANTITY> --product <PRODUCT> --target <TARGET> --stop-loss <STOP_LOSS>

Options:
      --exchange <EXCHANGE>
          [possible values: NSE, BSE, NFO, BFO, CDS, BCD, MCX, NCO]

      --tradingsymbol <TRADINGSYMBOL>


      --transaction-type <TRANSACTION_TYPE>
          [possible values: BUY, SELL]

      --quantity <QUANTITY>


      --product <PRODUCT>
          [possible values: CNC, NRML, MIS, MTF, CO, BO]

      --price <PRICE>
          Limit price of the entry. Omit it for a market entry

      --target <TARGET>
          Price to take the profit at

      --stop-loss <STOP_LOSS>
          Price that triggers the stop loss

      --trail <TRAIL>
          How far the price must move for the stop loss to follow it

      --tag <TAG>
          Optional alphanumeric order tag, max 20 characters

      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Example:
  teji super place --exchange NSE --tradingsymbol INFY --transaction-type BUY --quantity 1 --product CNC --price 1500 --target 1560 --stop-loss 1470 --trail 5

Without --price the entry is a market order. Dhan places the exits when the entry trades, and cancels one when the other trades.
```

#### `teji super modify`

```text
Change a super order. Dry-runs unless --confirm is provided

Usage: teji super modify [OPTIONS] <--quantity <QUANTITY>|--price <PRICE>|--target <TARGET>|--stop-loss <STOP_LOSS>|--trail <TRAIL>> <ORDER_ID>

Arguments:
  <ORDER_ID>


Options:
      --quantity <QUANTITY>


      --price <PRICE>
          New limit price of the entry

      --target <TARGET>


      --stop-loss <STOP_LOSS>


      --trail <TRAIL>
          New trailing jump. 0 stops trailing

      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji super modify 112111182198 --price 1495
  teji super modify 112111182198 --stop-loss 1480 --trail 0

While the entry waits, everything can change. After it trades, Dhan changes one exit at a time: --target, or --stop-loss with --trail. A trail of 0 stops trailing.
```

#### `teji super cancel`

```text
Cancel one leg of a super order. Dry-runs unless --confirm is provided

Usage: teji super cancel [OPTIONS] <ORDER_ID>

Arguments:
  <ORDER_ID>


Options:
      --leg <LEG>
          [default: entry]
          [possible values: entry, target, stoploss]

      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji super cancel 112111182198
  teji super cancel 112111182198 --leg target

Cancelling the entry cancels the whole order. A cancelled target or stop loss cannot be added again.
```

### `teji us`

```text
US stocks: search, prices, holdings, funds and orders in dollars

Usage: teji us [OPTIONS] <COMMAND>

Commands:
  search    Find a US stock by its symbol or name
  price     Live prices. Needs Dhan's ₹499 data plan
  status    Whether the US market is open
  funds     Dollars in your US account
  holdings  Your US shares and what they gained
  orders    Today's US orders
  trades    Trades in US stocks, with their charges
  cost      The dollars an order needs, and its charges
  buy       Buy a number of shares or an amount in dollars. Dry-runs unless --confirm is provided
  sell      Sell a number of shares or an amount in dollars. Dry-runs unless --confirm is provided
  modify    Change the shares or the price of a waiting order. Dry-runs unless --confirm is provided
  cancel    Cancel a waiting order. Dry-runs unless --confirm is provided
  help      Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji us search`

```text
Find a US stock by its symbol or name

Usage: teji us search [OPTIONS] <WORDS>...

Arguments:
  <WORDS>...


Options:
      --limit <LIMIT>
          Number of stocks to show

          [default: 20]

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Example:
  teji us search apple
```

#### `teji us price`

```text
Live prices. Needs Dhan's ₹499 data plan

Usage: teji us price [OPTIONS] <SYMBOL>...

Arguments:
  <SYMBOL>...


Options:
      --watch
          Keep printing changes until interrupted. JSON uses one line for each

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji us price AAPL MSFT
  teji us price AAPL --watch
```

#### `teji us status`

```text
Whether the US market is open

Usage: teji us status [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji us funds`

```text
Dollars in your US account

Usage: teji us funds [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji us holdings`

```text
Your US shares and what they gained

Usage: teji us holdings [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji us orders`

```text
Today's US orders

Usage: teji us orders [OPTIONS] [ORDER_ID]

Arguments:
  [ORDER_ID]  Show one order only

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji us trades`

```text
Trades in US stocks, with their charges

Usage: teji us trades [OPTIONS] [SYMBOL]

Arguments:
  [SYMBOL]  Only the trades in one stock

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji us cost`

```text
The dollars an order needs, and its charges

Usage: teji us cost [OPTIONS] --quantity <QUANTITY> --price <DOLLARS> <SYMBOL>

Arguments:
  <SYMBOL>


Options:
      --quantity <QUANTITY>


      --price <DOLLARS>


      --sell
          Ask about a sale

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Example:
  teji us cost AAPL --quantity 0.5 --price 280

Dhan needs a price, also for a market order. Give the current one.
```

#### `teji us buy`

```text
Buy a number of shares or an amount in dollars. Dry-runs unless --confirm is provided

Usage: teji us buy [OPTIONS] <--quantity <QUANTITY>|--amount <DOLLARS>> <SYMBOL>

Arguments:
  <SYMBOL>
          Symbol, such as AAPL

Options:
      --quantity <QUANTITY>
          Shares. Some stocks can be traded in parts, such as 0.5

      --amount <DOLLARS>
          Dollars to trade instead of a number of shares

      --price <DOLLARS>
          The worst price to accept

      --trigger-price <DOLLARS>
          The price that sends the order

      --after-market
          Mark it as an order for after the market closes

      --tag <TAG>
          Optional alphanumeric order tag, max 20 characters

      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji us buy AAPL --amount 50
  teji us buy AAPL --quantity 0.5 --price 280
  teji us buy AAPL --quantity 1 --trigger-price 300

Without a price it is a market order. With --trigger-price it is a stop order, which waits until the stock reaches that price.
```

#### `teji us sell`

```text
Sell a number of shares or an amount in dollars. Dry-runs unless --confirm is provided

Usage: teji us sell [OPTIONS] <--quantity <QUANTITY>|--amount <DOLLARS>> <SYMBOL>

Arguments:
  <SYMBOL>
          Symbol, such as AAPL

Options:
      --quantity <QUANTITY>
          Shares. Some stocks can be traded in parts, such as 0.5

      --amount <DOLLARS>
          Dollars to trade instead of a number of shares

      --price <DOLLARS>
          The worst price to accept

      --trigger-price <DOLLARS>
          The price that sends the order

      --after-market
          Mark it as an order for after the market closes

      --tag <TAG>
          Optional alphanumeric order tag, max 20 characters

      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji us sell AAPL --quantity 0.5
  teji us sell AAPL --quantity 1 --trigger-price 250 --price 249

Without a price it is a market order. With --trigger-price it is a stop order, which waits until the stock reaches that price.
```

#### `teji us modify`

```text
Change the shares or the price of a waiting order. Dry-runs unless --confirm is provided

Usage: teji us modify [OPTIONS] <--quantity <QUANTITY>|--price <DOLLARS>> <ORDER_ID>

Arguments:
  <ORDER_ID>


Options:
      --quantity <QUANTITY>
          Shares in the whole order

      --price <DOLLARS>


      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Example:
  teji us modify 1226111300123 --price 279.5
```

#### `teji us cancel`

```text
Cancel a waiting order. Dry-runs unless --confirm is provided

Usage: teji us cancel [OPTIONS] <ORDER_ID>

Arguments:
  <ORDER_ID>

Options:
      --dry-run  Show the request without sending it
      --confirm  Required to execute a live write/delete
  -h, --help     Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji static-ip`

```text
Show or register the address that Dhan takes your orders from

Usage: teji static-ip [OPTIONS] <COMMAND>

Commands:
  show  Show the registered addresses, and the one Dhan sees now
  set   Register an address. Dhan then keeps it for at least 7 days
  help  Print this message or the help of the given subcommand(s)

Options:
  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji static-ip show
  teji static-ip set --confirm
  teji static-ip set 203.0.113.7 --backup --confirm

Most home connections change address. Register one only if your provider keeps it for you.
```

#### `teji static-ip show`

```text
Show the registered addresses, and the one Dhan sees now

Usage: teji static-ip show [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji static-ip set`

```text
Register an address. Dhan then keeps it for at least 7 days

Usage: teji static-ip set [OPTIONS] [IP]

Arguments:
  [IP]  The address. Without it, the one Dhan sees now

Options:
      --backup   Set the backup address, not the main one
      --dry-run  Show the request without sending it
      --confirm  Required to execute a live write/delete
  -h, --help     Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji edis`

```text
Approve shares for sale, if your account has no DDPI

Usage: teji edis [OPTIONS] <COMMAND>

Commands:
  tpin     Ask CDSL to send your T-PIN by SMS
  approve  Open CDSL's form in your browser, where the T-PIN approves the sale
  status   Show which shares are approved for sale today
  help     Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji edis tpin`

```text
Ask CDSL to send your T-PIN by SMS

Usage: teji edis tpin [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji edis approve`

```text
Open CDSL's form in your browser, where the T-PIN approves the sale

Usage: teji edis approve [OPTIONS] [INSTRUMENTS]...

Arguments:
  [INSTRUMENTS]...  Shares you hold, as NSE:INFY. Without any, all of them

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji edis status`

```text
Show which shares are approved for sale today

Usage: teji edis status [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji killswitch`

```text
Stop all trading on your account for the day, or show whether it is stopped

Usage: teji killswitch [OPTIONS] [STATE]

Arguments:
  [STATE]
          [possible values: on, off]

Options:
      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji killswitch
  teji killswitch on --confirm
  teji killswitch off --confirm

Dhan needs all positions closed and no pending orders before it turns the switch on.
```

### `teji pnl-exit`

```text
Close positions when the day's profit or loss reaches a limit

Usage: teji pnl-exit [OPTIONS] <COMMAND>

Commands:
  status  Whether an exit is set for today
  set     Close positions at a day's profit or loss. Dry-runs unless --confirm is provided
  off     Remove today's exit. Dry-runs unless --confirm is provided
  help    Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji pnl-exit status`

```text
Whether an exit is set for today

Usage: teji pnl-exit status [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji pnl-exit set`

```text
Close positions at a day's profit or loss. Dry-runs unless --confirm is provided

Usage: teji pnl-exit set [OPTIONS] --profit <PROFIT> --loss <LOSS> <--intraday|--delivery>

Options:
      --profit <PROFIT>
          Day's profit in rupees to close at

      --loss <LOSS>
          Day's loss in rupees to close at

      --intraday
          Close intraday positions

      --delivery
          Close delivery positions

      --kill-switch
          Then stop all trading for the day

      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Example:
  teji pnl-exit set --profit 5000 --loss 2000 --intraday

Dhan does this on its own servers, so it works with teji closed. It ends with the trading day.
```

#### `teji pnl-exit off`

```text
Remove today's exit. Dry-runs unless --confirm is provided

Usage: teji pnl-exit off [OPTIONS]

Options:
      --dry-run  Show the request without sending it
      --confirm  Required to execute a live write/delete
  -h, --help     Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji movers`

```text
Shares, futures and options that moved the most today

Usage: teji movers [OPTIONS] [RANKING]

Arguments:
  [RANKING]
          Possible values:
          - gainers
          - losers
          - volume
          - oi-gainers: Open interest rose most. Futures and options only
          - oi-losers:  Open interest fell most. Futures and options only
          - highest-oi: Most open interest. Options only

          [default: gainers]

Options:
      --of <KIND>
          What to rank. All but shares need Dhan's ₹999 data plan

          [default: shares]
          [possible values: shares, index-options, stock-options, commodity-options, index-futures, stock-futures, commodity-futures]

      --list <LIST>
          Shares to rank, such as fno, all, nifty50, midcap150, bank or it. All but fno need Dhan's ₹999 data plan, and volume has only fno

          [default: fno]

      --expiry <DATE>
          Expiry of the futures or options, as YYYY-MM-DD. The next one if left out

      --limit <LIMIT>
          [default: 20]

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji movers
  teji movers losers --list midcap150
  teji movers oi-gainers --of stock-futures
  teji movers highest-oi --of index-options --expiry 2026-12-31
```

### `teji news`

```text
Market news. Needs Dhan's ₹999 data plan

Usage: teji news [OPTIONS] [EXCHANGE:SYMBOL]

Arguments:
  [EXCHANGE:SYMBOL]
          Only news of this share, in EXCHANGE:SYMBOL form

Options:
      --category <CATEGORY>
          [default: all]

      --mine <MINE>
          Only news of the shares you hold, or watch in Dhan's app

          [possible values: portfolio, watchlist]

      --limit <LIMIT>
          [default: 20]

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji news
  teji news NSE:INFY
  teji news --mine portfolio
  teji news --category equity-markets --limit 50
```

### `teji company`

```text
A company's 52-week range, size, ratios and shareholders

Usage: teji company [OPTIONS] <EXCHANGE:SYMBOL>

Arguments:
  <EXCHANGE:SYMBOL>

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji trades`

```text
Past trades with their charges. Today's are in `teji orders trades`

Usage: teji trades [OPTIONS] <COMMAND>

Commands:
  history  Every trade between two dates
  help     Print this message or the help of the given subcommand(s)

Options:
  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji trades history --from 2026-11-01 --to 2026-11-30
  teji trades history --from 2026-04-01 --csv > trades.csv
  teji --json trades history --from 2026-11-01
```

#### `teji trades history`

```text
Every trade between two dates

Usage: teji trades history [OPTIONS] --from <DATE>

Options:
      --from <DATE>  First day, as yyyy-mm-dd
      --to <DATE>    Last day, as yyyy-mm-dd. Today when left out
      --csv          Print CSV instead of a table
  -h, --help         Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji ledger`

```text
Account ledger: payins, payouts, settlements and charges

Usage: teji ledger [OPTIONS] --from <DATE>

Options:
      --from <DATE>
          First day, as yyyy-mm-dd

      --to <DATE>
          Last day, as yyyy-mm-dd. Today when left out

      --csv
          Print CSV instead of a table

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji ledger --from 2026-11-01 --to 2026-11-30
  teji ledger --from 2026-04-01 --csv > ledger.csv
```

### `teji portfolio`

```text
Long-term holdings, intraday/overnight positions, and conversion

Usage: teji portfolio [OPTIONS] <COMMAND>

Commands:
  summary    Equity holdings, daily movers, available equity margin and open counts
  holdings   Long-term equity holdings
  positions  Short-term positions, returned as net/day groups
  convert    Convert the margin product of an open position. Dry-runs unless --confirm is provided
  exit-all   Close every open position at market price and cancel every open order
  help       Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji portfolio summary`

```text
Equity holdings, daily movers, available equity margin and open counts

Usage: teji portfolio summary [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji portfolio holdings`

```text
Long-term equity holdings

Usage: teji portfolio holdings [OPTIONS]

Options:
      --mtf   Show only MTF holdings, with their MTF quantity and average price. JSON output keeps their full records
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji portfolio positions`

```text
Short-term positions, returned as net/day groups

Usage: teji portfolio positions [OPTIONS]

Options:
      --group-by <GROUP_BY>
          Group the tables and total each group. Use --include-groups for JSON

          Possible values:
          - underlying:        All expiries of an underlying together
          - underlying-expiry: Each expiry of an underlying apart

      --include-groups
          With --json, add group totals and row indices alongside the original net and day arrays

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji portfolio convert`

```text
Convert the margin product of an open position. Dry-runs unless --confirm is provided

Usage: teji portfolio convert [OPTIONS] --exchange <EXCHANGE> --tradingsymbol <TRADINGSYMBOL> --transaction-type <TRANSACTION_TYPE> --position-type <POSITION_TYPE> --quantity <QUANTITY> --old-product <OLD_PRODUCT> --new-product <NEW_PRODUCT>

Options:
      --exchange <EXCHANGE>
          Exchange to send the order to

          [possible values: NSE, BSE, NFO, BFO, CDS, BCD, MCX, NCO]

      --tradingsymbol <TRADINGSYMBOL>
          Exchange trading symbol, for example INFY

      --transaction-type <TRANSACTION_TYPE>
          [possible values: BUY, SELL]

      --position-type <POSITION_TYPE>
          day or overnight

          [possible values: day, overnight]

      --quantity <QUANTITY>
          Quantity to convert

      --old-product <OLD_PRODUCT>
          [possible values: CNC, NRML, MIS, MTF, CO, BO]

      --new-product <NEW_PRODUCT>
          [possible values: CNC, NRML, MIS, MTF, CO, BO]

      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Example:
  teji portfolio convert --exchange NSE --tradingsymbol INFY --transaction-type BUY --position-type day --quantity 1 --old-product MIS --new-product CNC

The command prints a dry-run request by default. Add --confirm only to send the live conversion.
```

#### `teji portfolio exit-all`

```text
Close every open position at market price and cancel every open order

Usage: teji portfolio exit-all [OPTIONS]

Options:
      --confirm <EXIT ALL>  Type EXIT ALL here to send it. Without this, teji only shows what would close
  -h, --help                Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji market`

```text
Instruments, quotes, search/resolve helpers, and market data snapshots

Usage: teji market [OPTIONS] <COMMAND>

Commands:
  instruments  Show instruments, or download JSON to --out
  cache        Inspect and manage the local instrument cache
  search       Search the instrument master by symbol or name
  resolve      Resolve a symbol into stable instrument metadata/token(s)
  quote        Full market quotes; limit: 500 instruments
  ohlc         OHLC + LTP quotes; limit: 1000 instruments
  ltp          LTP quotes; limit: 1000 instruments
  technical    Averages, RSI, MACD, pivots and more, as Dhan works them out. Needs the ₹999 data plan
  help         Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji market instruments`

```text
Show instruments, or download JSON to --out

Usage: teji market instruments [OPTIONS]

Options:
      --out <PATH>     Write all parsed instrument records as JSON to this file. Ignores --limit
      --limit <LIMIT>  Limit displayed records. Use 0 for all [default: 50]
  -h, --help           Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji market cache`

```text
Inspect and manage the local instrument cache

Usage: teji market cache [OPTIONS] <COMMAND>

Commands:
  path     Print the local instrument cache path
  info     Show cache metadata and freshness
  refresh  Refresh the local instrument cache from instruments.json
  clear    Delete the local instrument cache file
  help     Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji market cache path`

```text
Print the local instrument cache path

Usage: teji market cache path [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji market cache info`

```text
Show cache metadata and freshness

Usage: teji market cache info [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji market cache refresh`

```text
Refresh the local instrument cache from instruments.json

Usage: teji market cache refresh [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji market cache clear`

```text
Delete the local instrument cache file

Usage: teji market cache clear [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji market search`

```text
Search the instrument master by symbol or name

Usage: teji market search [OPTIONS] <QUERY>

Arguments:
  <QUERY>  Search text matched against tradingsymbol, name, and aliases. Prefix with `EXCHANGE:` (for example `NSE:infy`) to filter by exchange

Options:
      --exchange <EXCHANGE>  Only match instruments on this exchange [possible values: NSE, BSE, NFO, BFO, CDS, BCD, MCX, NCO]
      --limit <LIMIT>        Maximum matches to return. Use 0 for all [default: 20]
  -h, --help                 Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji market resolve`

```text
Resolve a symbol into stable instrument metadata/token(s)

Usage: teji market resolve [OPTIONS] <SYMBOL>

Arguments:
  <SYMBOL>  Symbol (`INFY`) or exchange-qualified symbol (`NSE:INFY`)

Options:
      --exchange <EXCHANGE>  Only match instruments on this exchange [possible values: NSE, BSE, NFO, BFO, CDS, BCD, MCX, NCO]
      --limit <LIMIT>        Maximum matches to return. Use 0 for all [default: 20]
  -h, --help                 Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji market quote`

```text
Full market quotes; limit: 500 instruments

Usage: teji market quote [OPTIONS] <INSTRUMENT|--instrument <EXCHANGE:SYMBOL>>

Arguments:
  [INSTRUMENT]...  Instruments as EXCHANGE:TRADINGSYMBOL, for example NSE:INFY

Options:
  -i, --instrument <EXCHANGE:SYMBOL>  Repeatable alternative to positional instruments
  -h, --help                          Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji market ohlc`

```text
OHLC + LTP quotes; limit: 1000 instruments

Usage: teji market ohlc [OPTIONS] <INSTRUMENT|--instrument <EXCHANGE:SYMBOL>>

Arguments:
  [INSTRUMENT]...  Instruments as EXCHANGE:TRADINGSYMBOL, for example NSE:INFY

Options:
  -i, --instrument <EXCHANGE:SYMBOL>  Repeatable alternative to positional instruments
  -h, --help                          Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji market ltp`

```text
LTP quotes; limit: 1000 instruments

Usage: teji market ltp [OPTIONS] <INSTRUMENT|--instrument <EXCHANGE:SYMBOL>>

Arguments:
  [INSTRUMENT]...  Instruments as EXCHANGE:TRADINGSYMBOL, for example NSE:INFY

Options:
  -i, --instrument <EXCHANGE:SYMBOL>  Repeatable alternative to positional instruments
  -h, --help                          Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji market technical`

```text
Averages, RSI, MACD, pivots and more, as Dhan works them out. Needs the ₹999 data plan

Usage: teji market technical [OPTIONS] <EXCHANGE:SYMBOL>

Arguments:
  <EXCHANGE:SYMBOL>  An NSE share or index, such as NSE:INFY

Options:
      --timeframe <TIMEFRAME>  Candle size in minutes, or day [default: day] [possible values: 1, 5, 15, day]
  -h, --help                   Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji quotes`

```text
Backwards-compatible quote commands. Prefer `teji market ...`

Usage: teji quotes [OPTIONS] <COMMAND>

Commands:
  ltp   LTP quotes. Prefer `teji market ltp`
  ohlc  OHLC quotes. Prefer `teji market ohlc`
  full  Full quotes. Prefer `teji market quote`
  help  Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji quotes ltp`

```text
LTP quotes. Prefer `teji market ltp`

Usage: teji quotes ltp [OPTIONS] <INSTRUMENT|--instrument <EXCHANGE:SYMBOL>>

Arguments:
  [INSTRUMENT]...  Instruments as EXCHANGE:TRADINGSYMBOL, for example NSE:INFY

Options:
  -i, --instrument <EXCHANGE:SYMBOL>  Repeatable alternative to positional instruments
  -h, --help                          Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji quotes ohlc`

```text
OHLC quotes. Prefer `teji market ohlc`

Usage: teji quotes ohlc [OPTIONS] <INSTRUMENT|--instrument <EXCHANGE:SYMBOL>>

Arguments:
  [INSTRUMENT]...  Instruments as EXCHANGE:TRADINGSYMBOL, for example NSE:INFY

Options:
  -i, --instrument <EXCHANGE:SYMBOL>  Repeatable alternative to positional instruments
  -h, --help                          Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji quotes full`

```text
Full quotes. Prefer `teji market quote`

Usage: teji quotes full [OPTIONS] <INSTRUMENT|--instrument <EXCHANGE:SYMBOL>>

Arguments:
  [INSTRUMENT]...  Instruments as EXCHANGE:TRADINGSYMBOL, for example NSE:INFY

Options:
  -i, --instrument <EXCHANGE:SYMBOL>  Repeatable alternative to positional instruments
  -h, --help                          Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji historical`

```text
Historical candle data

Usage: teji historical [OPTIONS] <COMMAND>

Commands:
  candles  Retrieve historical candle records for an instrument token
  help     Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji historical candles`

```text
Retrieve historical candle records for an instrument token

Usage: teji historical candles [OPTIONS] --instrument-token <INSTRUMENT_TOKEN> --interval <INTERVAL> --from <FROM> --to <TO>

Options:
      --instrument-token <INSTRUMENT_TOKEN>
          Numeric instrument_token from `teji market resolve` or instruments CSV
      --interval <INTERVAL>
          minute, 3minute, 5minute, 10minute, 15minute, 30minute, 60minute, day [possible values: minute, 3minute, 5minute, 10minute, 15minute, 30minute, 60minute, day]
      --from <FROM>
          Start timestamp: yyyy-mm-dd hh:mm:ss
      --to <TO>
          End timestamp: yyyy-mm-dd hh:mm:ss
      --continuous
          Fetch continuous futures data where supported
      --oi
          Include open interest column where available
  -h, --help
          Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji margins`

```text
Order margin, basket margin, and charges calculators

Usage: teji margins [OPTIONS] <COMMAND>

Commands:
  orders   Calculate margins for each order in a JSON array
  basket   Calculate basket margins for spread orders
  charges  Calculate virtual contract note / order charges
  help     Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji margins orders`

```text
Calculate margins for each order in a JSON array

Usage: teji margins orders [OPTIONS]

Options:
      --file <PATH>              JSON array file
      --input-json <JSON_ARRAY>  Inline JSON array
      --order <JSON_OBJECT>      Repeatable inline JSON object; objects are combined into an array
      --compact                  Request compact response (`mode=compact`)
  -h, --help                     Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji margins basket`

```text
Calculate basket margins for spread orders

Usage: teji margins basket [OPTIONS]

Options:
      --file <PATH>              JSON array file
      --input-json <JSON_ARRAY>  Inline JSON array
      --order <JSON_OBJECT>      Repeatable inline JSON object; objects are combined into an array
      --consider-positions       Include current positions in basket margin calculation
      --compact                  Request compact response (`mode=compact`)
  -h, --help                     Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji margins charges`

```text
Calculate virtual contract note / order charges

Usage: teji margins charges [OPTIONS]

Options:
      --file <PATH>              JSON array file
      --input-json <JSON_ARRAY>  Inline JSON array
      --order <JSON_OBJECT>      Repeatable inline JSON object; objects are combined into an array
  -h, --help                     Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji gtt`

```text
Good Till Triggered (GTT) triggers

Usage: teji gtt [OPTIONS] <COMMAND>

Commands:
  list    List all visible GTT triggers
  get     Retrieve one GTT trigger
  place   Place a GTT trigger. Dry-runs unless --confirm is provided
  modify  Modify a GTT trigger. Dry-runs unless --confirm is provided
  delete  Delete a GTT trigger. Dry-runs unless --confirm is provided
  help    Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji gtt list`

```text
List all visible GTT triggers

Usage: teji gtt list [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji gtt get`

```text
Retrieve one GTT trigger

Usage: teji gtt get [OPTIONS] <TRIGGER_ID>

Arguments:
  <TRIGGER_ID>  GTT trigger ID

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji gtt place`

```text
Place a GTT trigger. Dry-runs unless --confirm is provided

Usage: teji gtt place [OPTIONS]

Options:
      --type <TRIGGER_TYPE>
          GTT type. Defaults to single on create; keeps the stored type on modify

          [possible values: single, two-leg, trailing-single, trailing-two-leg]

      --trailing-points <POINTS>
          Trailing distance in price points. Required for a trailing GTT unless condition JSON already contains `trailing_points`

      --condition-json <JSON_OBJECT>
          Inline GTT condition JSON object

      --condition-file <PATH>
          GTT condition JSON file

      --orders-json <JSON_ARRAY>
          Inline GTT orders JSON array

      --orders-file <PATH>
          GTT orders JSON file

      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Example:
  teji gtt place --type single --condition-json '{"exchange":"NSE","tradingsymbol":"INFY","trigger_values":[702.0],"last_price":798.0}' --orders-json '[{"exchange":"NSE","tradingsymbol":"INFY","transaction_type":"BUY","quantity":1,"order_type":"LIMIT","product":"CNC","price":702.5}]'

The command prints a dry-run request by default. Add --confirm only to place the live GTT.
```

#### `teji gtt modify`

```text
Modify a GTT trigger. Dry-runs unless --confirm is provided

Usage: teji gtt modify [OPTIONS] --trigger-id <TRIGGER_ID>

Options:
      --trigger-id <TRIGGER_ID>       GTT trigger ID
      --type <TRIGGER_TYPE>           GTT type. Defaults to single on create; keeps the stored type on modify [possible values: single, two-leg, trailing-single, trailing-two-leg]
      --trailing-points <POINTS>      Trailing distance in price points. Required for a trailing GTT unless condition JSON already contains `trailing_points`
      --condition-json <JSON_OBJECT>  Inline GTT condition JSON object
      --condition-file <PATH>         GTT condition JSON file
      --orders-json <JSON_ARRAY>      Inline GTT orders JSON array
      --orders-file <PATH>            GTT orders JSON file
      --dry-run                       Show the request without sending it
      --confirm                       Required to execute a live write/delete
  -h, --help                          Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji gtt delete`

```text
Delete a GTT trigger. Dry-runs unless --confirm is provided

Usage: teji gtt delete [OPTIONS] --trigger-id <TRIGGER_ID>

Options:
      --trigger-id <TRIGGER_ID>  GTT trigger ID
      --dry-run                  Show the request without sending it
      --confirm                  Required to execute a live write/delete
  -h, --help                     Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji alerts`

```text
Price alerts, and orders that wait for a price or an indicator

Usage: teji alerts [OPTIONS] <COMMAND>

Commands:
  list     List alerts, optionally filtered by status
  get      Retrieve one alert
  history  Retrieve an alert's trigger history
  create   Create a simple alert. Dry-runs unless --confirm is provided
  order    Place orders when a price or indicator reaches a level. Dry-runs unless --confirm is provided
  modify   Modify a simple alert, preserving omitted fields and status. Dry-runs by default
  delete   Delete one or more alerts. Dry-runs unless --confirm is provided
  enable   Enable an alert, preserving its type and basket. Dry-runs by default
  disable  Disable an alert, preserving its type and basket. Dry-runs by default
  help     Print this message or the help of the given subcommand(s)

Options:
  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji alerts list --status enabled
  teji alerts get UUID
  teji alerts history UUID
  teji alerts create --name 'INFY target' --lhs NSE:INFY --operator '>=' --value 1500
  teji alerts create --name 'Index comparison' --lhs 'NSE:NIFTY 50' --operator '>' --rhs 'NSE:NIFTY NEXT 50'
  teji alerts modify UUID --value 1600
  teji alerts disable UUID
  teji alerts enable UUID --confirm
  teji alerts delete UUID --confirm

Writes dry-run by default. Add --confirm to send a live write. Modify, enable and disable read the stored alert before showing the exact request. An alert is kept on this computer and tells you while the full screen app is open. `teji alerts order` leaves orders with Dhan, which places them even with teji closed.
```

#### `teji alerts list`

```text
List alerts, optionally filtered by status

Usage: teji alerts list [OPTIONS]

Options:
      --status <STATUS>  [possible values: enabled, disabled, deleted]
  -h, --help             Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji alerts get`

```text
Retrieve one alert

Usage: teji alerts get [OPTIONS] <UUID>

Arguments:
  <UUID>

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji alerts history`

```text
Retrieve an alert's trigger history

Usage: teji alerts history [OPTIONS] <UUID>

Arguments:
  <UUID>

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji alerts create`

```text
Create a simple alert. Dry-runs unless --confirm is provided

Usage: teji alerts create [OPTIONS] --name <NAME> --lhs <EXCHANGE:SYMBOL> --operator <OPERATOR> <--value <VALUE>|--rhs <EXCHANGE:SYMBOL>>

Options:
      --name <NAME>
          Alert name

      --lhs <EXCHANGE:SYMBOL>
          Left-hand instrument in EXCHANGE:SYMBOL form

      --attribute <ATTRIBUTE>
          Left-hand attribute. Defaults to `LastTradedPrice` on create

          [possible values: LastTradedPrice, HighPrice, LowPrice, OpenPrice, ClosePrice, DayChange, DayChangePercent, IntraDayChange, IntraDayChangePercent, LastTradedQuantity, AverageTradePrice, VolumeTraded, TotalBuyQuantity, TotalSellQuantity, OpenInterest, OpenInterestDayHigh, OpenInterestDayLow]

      --operator <OPERATOR>
          Comparison operator. Quote it to prevent shell redirection

          [possible values: <=, >=, <, >, ==]

      --value <VALUE>
          Right-hand constant, instead of --rhs

      --rhs <EXCHANGE:SYMBOL>
          Right-hand instrument in EXCHANGE:SYMBOL form, instead of --value

      --rhs-attribute <RHS_ATTRIBUTE>
          Right-hand attribute. Defaults to `LastTradedPrice` for a new instrument condition

          [possible values: LastTradedPrice, HighPrice, LowPrice, OpenPrice, ClosePrice, DayChange, DayChangePercent, IntraDayChange, IntraDayChangePercent, LastTradedQuantity, AverageTradePrice, VolumeTraded, TotalBuyQuantity, TotalSellQuantity, OpenInterest, OpenInterestDayHigh, OpenInterestDayLow]

      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Example:
  teji alerts create --name 'INFY target' --lhs NSE:INFY --operator '>=' --value 1500

The attribute defaults to LastTradedPrice. The alert is kept on this computer, and only tells you while teji is open. For orders that Dhan places at a price, use `teji alerts order`. Add --confirm to create the alert.
```

#### `teji alerts order`

```text
Place orders when a price or indicator reaches a level. Dry-runs unless --confirm is provided

Usage: teji alerts order [OPTIONS] --name <NAME> --lhs <EXCHANGE:SYMBOL> --operator <OPERATOR>

Options:
      --name <NAME>


      --lhs <EXCHANGE:SYMBOL>
          Share or index to watch, in EXCHANGE:SYMBOL form

      --indicator <INDICATOR>
          Watch an indicator instead of the last price

          [possible values: SMA_5, SMA_10, SMA_20, SMA_50, SMA_100, SMA_200, EMA_5, EMA_10, EMA_20, EMA_50, EMA_100, EMA_200, BB_UPPER, BB_LOWER, RSI_14, ATR_14, STOCHASTIC, STOCHRSI_14, MACD_26, MACD_12, MACD_HIST]

      --operator <OPERATOR>
          Comparison. Quote a sign to prevent shell redirection

          [possible values: <=, >=, <, >, ==, !=, crosses-above, crosses-below, crosses]

      --value <VALUE>
          Price or number to compare with

      --than <THAN>
          Indicator to compare --indicator with

          [possible values: SMA_5, SMA_10, SMA_20, SMA_50, SMA_100, SMA_200, EMA_5, EMA_10, EMA_20, EMA_50, EMA_100, EMA_200, BB_UPPER, BB_LOWER, RSI_14, ATR_14, STOCHASTIC, STOCHRSI_14, MACD_26, MACD_12, MACD_HIST]

      --than-close
          Compare --indicator with the closing price

      --timeframe <TIMEFRAME>
          Candles that the indicator is worked out from

          [default: day]
          [possible values: day, minute, 5minute, 15minute]

      --expires <EXPIRES>
          Last day it can trigger, YYYY-MM-DD. A year from now if omitted

      --file <PATH>
          JSON array file

      --input-json <JSON_ARRAY>
          Inline JSON array

      --order <JSON_OBJECT>
          Repeatable inline JSON object; objects are combined into an array

      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji alerts order --name 'INFY dip' --lhs NSE:INFY --operator '<=' --value 1400 --order '{"exchange":"NSE","tradingsymbol":"INFY","transaction_type":"BUY","order_type":"LIMIT","product":"CNC","quantity":1,"price":1400}'
  teji alerts order --name 'Golden cross' --lhs NSE:INFY --indicator SMA_50 --operator crosses-above --than SMA_200 --order '{…}'

Dhan watches the condition on its own servers and fires once. It watches shares and indices only, and cannot pause: delete it instead.
```

#### `teji alerts modify`

```text
Modify a simple alert, preserving omitted fields and status. Dry-runs by default

Usage: teji alerts modify [OPTIONS] <--name <NAME>|--lhs <EXCHANGE:SYMBOL>|--attribute <ATTRIBUTE>|--operator <OPERATOR>|--value <VALUE>|--rhs <EXCHANGE:SYMBOL>|--rhs-attribute <RHS_ATTRIBUTE>> <UUID>

Arguments:
  <UUID>


Options:
      --name <NAME>
          Alert name

      --lhs <EXCHANGE:SYMBOL>
          Left-hand instrument in EXCHANGE:SYMBOL form

      --attribute <ATTRIBUTE>
          Left-hand attribute. Defaults to `LastTradedPrice` on create

          [possible values: LastTradedPrice, HighPrice, LowPrice, OpenPrice, ClosePrice, DayChange, DayChangePercent, IntraDayChange, IntraDayChangePercent, LastTradedQuantity, AverageTradePrice, VolumeTraded, TotalBuyQuantity, TotalSellQuantity, OpenInterest, OpenInterestDayHigh, OpenInterestDayLow]

      --operator <OPERATOR>
          Comparison operator. Quote it to prevent shell redirection

          [possible values: <=, >=, <, >, ==]

      --value <VALUE>
          Right-hand constant, instead of --rhs

      --rhs <EXCHANGE:SYMBOL>
          Right-hand instrument in EXCHANGE:SYMBOL form, instead of --value

      --rhs-attribute <RHS_ATTRIBUTE>
          Right-hand attribute. Defaults to `LastTradedPrice` for a new instrument condition

          [possible values: LastTradedPrice, HighPrice, LowPrice, OpenPrice, ClosePrice, DayChange, DayChangePercent, IntraDayChange, IntraDayChangePercent, LastTradedQuantity, AverageTradePrice, VolumeTraded, TotalBuyQuantity, TotalSellQuantity, OpenInterest, OpenInterestDayHigh, OpenInterestDayLow]

      --dry-run
          Show the request without sending it

      --confirm
          Required to execute a live write/delete

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Example:
  teji alerts modify UUID --value 1600

Reads the stored alert to build the full condition. Use the TUI to edit ATO basket alerts. Add --confirm to modify the live alert.
```

#### `teji alerts delete`

```text
Delete one or more alerts. Dry-runs unless --confirm is provided

Usage: teji alerts delete [OPTIONS] <UUID>...

Arguments:
  <UUID>...

Options:
      --dry-run  Show the request without sending it
      --confirm  Required to execute a live write/delete
  -h, --help     Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji alerts enable`

```text
Enable an alert, preserving its type and basket. Dry-runs by default

Usage: teji alerts enable [OPTIONS] <UUID>

Arguments:
  <UUID>

Options:
      --dry-run  Show the request without sending it
      --confirm  Required to execute a live write/delete
  -h, --help     Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji alerts disable`

```text
Disable an alert, preserving its type and basket. Dry-runs by default

Usage: teji alerts disable [OPTIONS] <UUID>

Arguments:
  <UUID>

Options:
      --dry-run  Show the request without sending it
      --confirm  Required to execute a live write/delete
  -h, --help     Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji stream`

```text
WebSocket live tick stream helpers

Usage: teji stream [OPTIONS] <COMMAND>

Commands:
  ticks    Display live WebSocket ticks; use --json for JSON lines/arrays
  orders   Print each change to your orders as it happens, from any app
  depth    The order book, 20 or 200 levels deep. NSE shares, futures and options only
  auction  The closing auction: its likely price, the shares wanted and offered, and what is left over. Needs Dhan's ₹999 data plan
  tui      Terminal UI for live ticks
  help     Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji stream ticks`

```text
Display live WebSocket ticks; use --json for JSON lines/arrays

Usage: teji stream ticks [OPTIONS] <INSTRUMENT|--token <TOKEN>|--tokens <TOKENS>...>

Arguments:
  [INSTRUMENT]...  Instruments to stream, in EXCHANGE:SYMBOL form

Options:
      --mode <MODE>
          WebSocket tick detail level [default: quote] [possible values: ltp, quote, full]
      --token <TOKEN>
          One instrument token. Repeatable
      --tokens <TOKENS>...
          Instrument tokens, separated by spaces or commas. Repeatable
      --limit <LIMIT>
          Stop after this many ticks. Use 0 for no limit [default: 10]
      --timeout-seconds <TIMEOUT_SECONDS>
          Stop waiting after this many seconds. Use 0 for no timeout [default: 30]
  -h, --help
          Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji stream orders`

```text
Print each change to your orders as it happens, from any app

Usage: teji stream orders [OPTIONS]

Options:
      --on-fill <ON_FILL>
          Run this command when an order fills

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji stream orders
  teji stream orders --on-fill 'say order filled'

The command gets the order in TEJI_ORDER_ID, TEJI_ORDER_NAME, TEJI_ORDER_SIDE, TEJI_ORDER_QUANTITY and TEJI_ORDER_PRICE. It runs once for each order that fills completely, and only while teji is open. For the full-screen app, set "on_fill" in tui.json.
```

#### `teji stream depth`

```text
The order book, 20 or 200 levels deep. NSE shares, futures and options only

Usage: teji stream depth [OPTIONS] <EXCHANGE:SYMBOL>...

Arguments:
  <EXCHANGE:SYMBOL>...


Options:
      --levels <LEVELS>
          [default: 20]
          [possible values: 20, 200]

      --watch
          Keep printing changes until interrupted. JSON uses one line for each

  -h, --help
          Print help (see a summary with '-h')

Global options:
      --json
          Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted

      --config <PATH>
          Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)

      --practice
          Practise on Dhan's sandbox: no order is real, and your real login is not used

Examples:
  teji stream depth NSE:INFY
  teji stream depth NSE:INFY --levels 200 --watch

It prints the book once. 200 levels are for one instrument and need Dhan's ₹999 data plan.
```

#### `teji stream auction`

```text
The closing auction: its likely price, the shares wanted and offered, and what is left over. Needs Dhan's ₹999 data plan

Usage: teji stream auction [OPTIONS] <EXCHANGE:SYMBOL>...

Arguments:
  <EXCHANGE:SYMBOL>...

Options:
      --watch  Keep printing changes until interrupted. JSON uses one line for each
  -h, --help   Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji stream tui`

```text
Terminal UI for live ticks

Usage: teji stream tui [OPTIONS]

Options:
      --token <TOKEN>       Optional instrument tokens for an ephemeral watchlist (not persisted)
      --tokens <TOKENS>...  Instrument tokens, separated by spaces or commas. Repeatable
  -h, --help                Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji watchlist`

```text
Watchlists kept on this computer and shared with the TUI

Usage: teji watchlist [OPTIONS] <COMMAND>

Commands:
  list    List every watchlist on the account
  show    Show the instruments in one watchlist
  create  Create a watchlist
  rename  Rename a watchlist
  delete  Delete a watchlist and everything on it
  add     Add an instrument to a watchlist
  group   Put an instrument of a watchlist in a group. The group is made if it is new
  remove  Remove an instrument from a watchlist
  help    Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji watchlist list`

```text
List every watchlist on the account

Usage: teji watchlist list [OPTIONS]

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji watchlist show`

```text
Show the instruments in one watchlist

Usage: teji watchlist show [OPTIONS] <WATCHLIST>

Arguments:
  <WATCHLIST>  Watchlist name or ID

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji watchlist create`

```text
Create a watchlist

Usage: teji watchlist create [OPTIONS] <NAME>

Arguments:
  <NAME>  Name of the new watchlist

Options:
      --dry-run  Show the request without sending it
      --confirm  Required to execute a live write/delete
  -h, --help     Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji watchlist rename`

```text
Rename a watchlist

Usage: teji watchlist rename [OPTIONS] <WATCHLIST> <NAME>

Arguments:
  <WATCHLIST>  Watchlist name or ID
  <NAME>       New name

Options:
      --dry-run  Show the request without sending it
      --confirm  Required to execute a live write/delete
  -h, --help     Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji watchlist delete`

```text
Delete a watchlist and everything on it

Usage: teji watchlist delete [OPTIONS] <WATCHLIST>

Arguments:
  <WATCHLIST>  Watchlist name or ID

Options:
      --dry-run  Show the request without sending it
      --confirm  Required to execute a live write/delete
  -h, --help     Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji watchlist add`

```text
Add an instrument to a watchlist

Usage: teji watchlist add [OPTIONS] <WATCHLIST> <INSTRUMENT>

Arguments:
  <WATCHLIST>   Watchlist name or ID
  <INSTRUMENT>  Instrument as EXCHANGE:SYMBOL, for example NSE:INFY

Options:
      --dry-run  Show the request without sending it
      --confirm  Required to execute a live write/delete
  -h, --help     Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji watchlist group`

```text
Put an instrument of a watchlist in a group. The group is made if it is new

Usage: teji watchlist group [OPTIONS] <WATCHLIST> <INSTRUMENT> [NAME]

Arguments:
  <WATCHLIST>   Watchlist name or ID
  <INSTRUMENT>  Instrument as EXCHANGE:SYMBOL, for example NSE:INFY
  [NAME]        Name of the group. Without one, the instrument leaves its group

Options:
      --dry-run  Show the request without sending it
      --confirm  Required to execute a live write/delete
  -h, --help     Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji watchlist remove`

```text
Remove an instrument from a watchlist

Usage: teji watchlist remove [OPTIONS] <WATCHLIST> <INSTRUMENT>

Arguments:
  <WATCHLIST>   Watchlist name or ID
  <INSTRUMENT>  Instrument as EXCHANGE:SYMBOL, for example NSE:INFY

Options:
      --dry-run  Show the request without sending it
      --confirm  Required to execute a live write/delete
  -h, --help     Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji tui`

```text
Interactive terminal trading UI: watchlist, positions, orders, holdings

Usage: teji tui [OPTIONS]

Options:
      --token <TOKEN>       Optional instrument tokens for an ephemeral watchlist (not persisted)
      --tokens <TOKENS>...  Instrument tokens, separated by spaces or commas. Repeatable
  -h, --help                Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

### `teji request`

```text
Authenticated raw API escape hatch, for the paths teji supports

Usage: teji request [OPTIONS] <COMMAND>

Commands:
  get     Authenticated raw GET. Keeps the full API response shape
  post    Authenticated raw POST. Requires --confirm for live request
  put     Authenticated raw PUT. Requires --confirm for live request
  delete  Authenticated raw DELETE. Requires --confirm for live request
  help    Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji request get`

```text
Authenticated raw GET. Keeps the full API response shape

Usage: teji request get [OPTIONS] <PATH>

Arguments:
  <PATH>  API path, for example /user/profile. Full URLs are rejected

Options:
  -q, --query <KEY=VALUE>  Query parameter. Repeat for multiple parameters
  -h, --help               Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji request post`

```text
Authenticated raw POST. Requires --confirm for live request

Usage: teji request post [OPTIONS] <PATH>

Arguments:
  <PATH>  API path, for example /margins/orders. Full URLs are rejected

Options:
  -q, --query <KEY=VALUE>  Query parameter. Repeat for multiple parameters
      --body-json <JSON>   Inline JSON request body
      --body-file <PATH>   File containing the JSON request body
      --form <KEY=VALUE>   Form field. Repeat for multiple fields
      --dry-run            Show the request without sending it
      --confirm            Required to execute a live write/delete
  -h, --help               Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji request put`

```text
Authenticated raw PUT. Requires --confirm for live request

Usage: teji request put [OPTIONS] <PATH>

Arguments:
  <PATH>  API path, for example /margins/orders. Full URLs are rejected

Options:
  -q, --query <KEY=VALUE>  Query parameter. Repeat for multiple parameters
      --body-json <JSON>   Inline JSON request body
      --body-file <PATH>   File containing the JSON request body
      --form <KEY=VALUE>   Form field. Repeat for multiple fields
      --dry-run            Show the request without sending it
      --confirm            Required to execute a live write/delete
  -h, --help               Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```

#### `teji request delete`

```text
Authenticated raw DELETE. Requires --confirm for live request

Usage: teji request delete [OPTIONS] <PATH>

Arguments:
  <PATH>  API path, for example /gtt/triggers/123. Full URLs are rejected

Options:
  -q, --query <KEY=VALUE>  Query parameter. Repeat for multiple parameters
      --dry-run            Show the request without sending it
      --confirm            Required to execute a live write/delete
  -h, --help               Print help

Global options:
      --json           Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted
      --config <PATH>  Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`)
      --practice       Practise on Dhan's sandbox: no order is real, and your real login is not used
```
