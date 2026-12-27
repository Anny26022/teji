# Architecture

For people changing teji, or building on its library. It covers how a command reaches Dhan, how orders stay safe, and how live data works.

- [The parts](#the-parts)
- [One request, step by step](#one-request-step-by-step)
- [Order safety](#order-safety)
- [Live data](#live-data)
- [The full-screen app](#the-full-screen-app)
- [Files and secrets](#files-and-secrets)
- [Testing](#testing)

## The parts

teji began as [Kite CLI](https://github.com/zerodha/kite-cli), so its screens and commands use Kite's shapes for orders, quotes and candles. One layer in the library translates between those and Dhan's API. That kept the screens as they were, and put nearly everything about Dhan in one folder.

| Path | Holds |
|---|---|
| `src/cli.rs`, `src/cli/` | The commands and their help text |
| `src/commands/` | One file for each group of commands |
| `src/app/` | Settings, sign-in, printing and errors |
| `src/tui/` | The full-screen app |
| `src/instruments/` | Dhan's list of instruments, as a fast local file |
| `src/watchlists.rs`, `src/local_alerts.rs` | What Dhan's API has no place for, kept on your computer |
| `src/on_fill.rs` | Your own command, run when an order fills |
| `crates/client/src/dhan.rs`, `dhan/` | The translation: account, prices, orders and Dhan's extra data |
| `crates/client/src/ticker/` | The live feeds |
| `scripts/demo.py` | A made-up Dhan to build against |

## One request, step by step

`teji portfolio holdings` goes like this:

```mermaid
sequenceDiagram
    participant C as Command
    participant L as teji-client
    participant T as Dhan translation
    participant D as Dhan
    C->>L: holdings()
    L->>T: GET /portfolio/holdings
    T->>T: route() finds Dhan's version, or refuses
    T->>D: GET /v2/holdings
    D-->>T: Dhan's reply
    T-->>L: the same data in Kite's shape
    L-->>C: Vec of Holding
```

1. **`route()` in `dhan.rs` decides.** It maps the request to a `Route`, or returns `Error::NotConverted`. Nothing is sent for a request it doesn't know.
2. **Data requests are on a fixed list.** Dhan reads prices with `POST`, so the `DataPath` list keeps those apart from requests that change something.
3. **Instruments are looked up by number.** Dhan names an instrument by segment and security ID. teji packs both into one number, `security ID × 16 + segment code`, so the rest of the program needs only that number.
4. **Requests are spaced out** to stay inside Dhan's limits: about one a second for quotes, and one every three seconds for option chains.

**To add something from Dhan,** add a `Route`, write the reply's translation beside the others, and test it against a mock server. If it changes anything on the account, it belongs in `dhan/trade.rs`, behind the checks below.

## Order safety

An order passes each of these in turn:

| Check | Where |
|---|---|
| `--confirm`, or a yes on the review screen | `src/commands`, `src/tui/ticket` |
| Orders are turned on (`TradingSwitch`) | The library, so no caller can skip it |
| The order is complete and makes sense to Dhan | `dhan/trade.rs` |
| It carries an ID that teji made for it | `dhan/trade.rs` |
| Your address is registered | Dhan |

**A lost answer.** If the connection fails after an order was sent, the order may or may not exist. teji never sends it again. It looks for its own ID in the order book after 1, 2 and 4 more seconds. If the ID isn't there, it says the result is unknown and gives you the ID to look for.

## Live data

Dhan has a separate WebSocket address for each kind of live data. teji treats them in two ways.

| Feed | Address | Most per connection | Code |
|---|---|---|---|
| Prices and five-level depth | `api-feed.dhan.co` | 5,000 | `ticker/conn.rs`, `ticker/dhan.rs` |
| Your orders | `api-order-update.dhan.co` | – | `ticker/dhan_orders.rs`, `ticker/feeds.rs` |
| 20 levels of depth | `depth-api-feed.dhan.co` | 50 | `ticker/feeds.rs` |
| 200 levels of depth | `full-depth-api.dhan.co` | 1 | `ticker/feeds.rs` |
| Closing auction | `api-feed.dhan.co` | 100 | `ticker/feeds.rs` |

Dhan allows five live connections for each account. The app uses two, and a third while deep depth is open.

### The price feed

This is Kite CLI's design, speaking Dhan's language. One background task owns the socket. Everything else talks to it through two channels.

```mermaid
flowchart LR
    handle["TickerHandle<br/>subscribe, set mode, close"] -->|commands| task["One task owns the socket<br/>and the wanted list"]
    task -->|"events, up to 1,024 waiting"| rx["TickerEvents<br/>Connected, Ticks,<br/>Reconnecting, Closed"]
    task <-->|WebSocket| dhan[("Dhan")]
```

- **Two lists.** *Wanted* is what the program asked for. *Current* is what this connection has asked Dhan for. After every change the task sends only the difference. A new connection starts with an empty *current* list, so the same code asks for everything again after a drop.
- **Nothing is lost quietly.** The event channel holds 1,024 events. When a reader is slow, the task stops reading the socket until there is room.
- **Every end has a reason.** `Closed` is always the last event and says why.

Dhan's messages needed their own code in `ticker/dhan.rs`:

- Subscriptions go out 100 instruments at a time. Changing the detail of one means ending it and starting it again.
- Prices, the previous close and open interest come in separate packets. teji joins them, so each `Tick` is complete as far as is known.
- Packets are little-endian. The length and type are checked before anything is read.

### The smaller feeds

Orders, deep depth and the auction never change what they ask for while connected. They don't need the two lists or a command channel, so they share one simple loop, `feeds.rs::stream`. It connects, sends its opening messages, and passes on what arrives as a `FeedEvent`.

Each connection starts with a new reader. Half an order book from before a drop is never joined to half from after it.

### When a connection drops

| | Prices | Smaller feeds |
|---|---|---|
| Counts as dead after | 20 seconds of silence | 40 seconds of silence |
| Waits before each try | 1, 2, 4, 8, 16, then 30 seconds | The same |
| Starts again from 1 second | After 30 seconds connected | After 60 seconds connected |
| Tries each of the server's addresses | Yes, for up to 5 seconds each and 15 in all | The same |
| Gives up when | The token or data plan is refused | The same |

Dhan sends a ping every 10 seconds, so silence means a dead connection and not a quiet market.

A connection that comes back has missed something. What teji does then depends on what it is:

- **Prices** arrive again as soon as it subscribes.
- **An order book** is cleared when the connection drops, so an old one never looks live.
- **Orders** are read again with a normal request if you use `on_fill`. A fill during the gap still runs your command, once. An order that had already filled when teji started does not. Without `on_fill`, the app's regular refresh is enough.

### What came from Kite CLI, and what changed

| | Kite CLI | teji | Why |
|---|---|---|---|
| One task owns the socket | Yes | Kept | No locks, and one place to reason about |
| Wanted and current lists | Yes | Kept | Reconnecting needs no code of its own |
| A limit on waiting events | Yes | Kept | Memory stays bounded |
| Backoff, trying each address | Yes | Kept, and used by every feed | Already well tested |
| Prices and orders on one socket | Yes | Two sockets | Dhan has separate addresses |
| Packets | Big-endian, one for each update | Little-endian, joined from several | Dhan's format |
| Reading orders after a gap | Relies on its regular refresh | Also straight after reconnecting | `--on-fill` must not miss a fill |
| Subscription limit | 3,000 | 5,000 | Dhan's limit |

### Choices and their costs

- **One connection for all prices.** It leaves room for other programs in Dhan's limit of five. The cost is a ceiling of 5,000 instruments, far more than the app can show. Going past it would need several connections and a way to share instruments between them.
- **Waiting, not dropping.** A slow reader gets every tick, but late. For a program that only wants the latest price, dropping old ticks would be better. The app takes in everything that is waiting before it draws, so it stays current.
- **No random delay when reconnecting.** Random delays stop thousands of clients returning at the same moment. For one person's connections it changes little. A service built on this library should add one.
- **No shared connection between programs.** The app and `teji stream` each open their own. Sharing would need a background service, which is a lot to install and keep running for a saving that few people need.
- **Ticks are not stored.** Prices missed during a gap can't be replayed, as Dhan doesn't offer that. Candles fill in when they are next read.

## The full-screen app

`src/tui` keeps state, input and drawing apart. Key presses, live events and finished requests all arrive on one channel as an `AppEvent`. The app updates its state, and the screen is drawn from that state.

**Which prices to ask for** is decided in `subscriptions.rs`. Each pane says what it needs. When there are more than 5,000, the selected instrument comes first, then what is on screen, then the rest.

**Lists and live events work together.** The app also reads orders and positions every few seconds, so one missed event can't leave the screen wrong for long.

## Files and secrets

- **The token** is saved in `config.json`, which only you can read on Linux and macOS. It is held in a type that prints as redacted.
- **Error messages** are cleaned before they are shown, as Dhan's WebSocket addresses contain the token.
- **Tokens go to Dhan only.** The library still has Kite's addresses in it, but a client made for Dhan never uses them.
- **The instrument list** is about 40 MB as downloaded. teji converts it once into a compact file that opens at once.

## Testing

No test calls Dhan.

| Tests | Where |
|---|---|
| Translation, orders and lost answers | `tests/dhan_trading.rs`, `tests/client_mocks.rs`, and beside the code |
| Live feeds, drops and refusals, against a local WebSocket server | `crates/client/src/ticker` |
| What commands print | `tests/cli_output.rs` |
| Screens, drawn into memory | `src/tui` |
| Everything together, by hand | `python3 scripts/demo.py` |

`python3 scripts/demo.py --serve` prints settings that point any `teji` at the made-up Dhan, which is a safe way to try a change.

What tests can't show is how the real Dhan behaves. The [README](../README.md) says what has been checked on a real account.
