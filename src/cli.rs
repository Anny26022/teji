mod dhan;
mod us;
pub use dhan::*;
pub use us::*;

use crate::positions::PositionGrouping;
use clap::builder::TypedValueParser;
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const EXCHANGES: [&str; 8] = ["NSE", "BSE", "NFO", "BFO", "CDS", "BCD", "MCX", "NCO"];
const PRODUCTS: [&str; 6] = ["CNC", "NRML", "MIS", "MTF", "CO", "BO"];
const VARIETIES: [&str; 5] = ["regular", "amo", "co", "iceberg", "auction"];
const ORDER_TYPES: [&str; 4] = ["MARKET", "LIMIT", "SL", "SL-M"];
const VALIDITIES: [&str; 3] = ["DAY", "IOC", "TTL"];
const TRANSACTION_TYPES: [&str; 2] = ["BUY", "SELL"];

#[derive(Parser, Debug)]
#[command(
    name = "teji",
    version,
    about = "Unofficial trading CLI and terminal UI for Dhan",
    long_about = "An unofficial, open-source terminal and command line for Dhan: portfolio, orders, past trades, live prices, charts, option chains and alerts. Not affiliated with Dhan or Zerodha. `teji auth login` signs you in for 24 hours. teji is read-only until you run `teji trading on`. Use --json for stable machine-readable output.",
    after_long_help = "Quick start:\n  teji doctor\n  teji auth login\n  teji user profile\n\nCommon reads:\n  teji market ltp NSE:INFY NSE:RELIANCE\n  teji market resolve NSE:INFY\n  teji portfolio holdings\n  teji orders list\n\nSafety:\n  Order, GTT, alert, watchlist, portfolio-convert, and raw write commands dry-run by default.\n  Add --confirm only when you intend to send a live write to Dhan. Orders also need `teji trading on`."
)]
pub struct Cli {
    /// Emit machine-readable JSON. Diagnostics/errors stay JSON-safe and credentials are redacted.
    #[arg(long, global = true, help_heading = "Global options")]
    pub json: bool,

    #[expect(
        clippy::doc_markdown,
        reason = "clap uses this doc verbatim as existing CLI help"
    )]
    /// Config path. Defaults to $TEJI_CONFIG or the teji config file (see `teji config path`).
    #[arg(
        long,
        global = true,
        value_name = "PATH",
        help_heading = "Global options"
    )]
    pub config: Option<PathBuf>,

    /// Practise on Dhan's sandbox: no order is real, and your real login is not used.
    #[arg(long, global = true, help_heading = "Global options")]
    pub practice: bool,

    /// Subcommand to run. When omitted, `teji` launches the smart default:
    /// login (if needed) then the TUI.
    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Generate a shell completion script on stdout.
    Completions {
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
    /// Option chain snapshots.
    Options {
        #[command(subcommand)]
        command: OptionsCommands,
    },
    /// Verify install, config, auth sources, and read-only API reachability.
    #[command(
        after_long_help = "Examples:\n  teji doctor\n  teji doctor --no-live\n\n`doctor` never prints full credentials. Without auth it reports setup steps instead of failing early."
    )]
    Doctor {
        /// Skip the live check of your token.
        #[arg(long)]
        no_live: bool,
    },
    /// Turn orders on or off, or show whether Dhan takes them from here.
    #[command(
        after_long_help = "Examples:\n  teji trading\n  teji trading on\n  teji trading off\n\nteji starts read-only: until you run `teji trading on`, no command or key can send an order, not even with --confirm. `teji trading off` also stops a teji that is already open. Dhan takes API orders only from the static IP of your account, and this command says whether that is where you are."
    )]
    Trading {
        #[arg(value_enum)]
        state: Option<TradingState>,
    },
    /// Manage the teji config file (see `teji config path`).
    #[command(
        after_long_help = "Examples:\n  teji config path\n  teji config show\n  teji config show --reveal"
    )]
    Config {
        #[command(subcommand)]
        command: ConfigCommands,
    },
    /// Interactive token login and logout.
    #[command(
        after_long_help = "Examples:\n  teji auth login\n  teji auth renew\n  teji auth logout\n\n`teji auth login` asks for an access token made on Dhan Web, or signs you in with an API key or your PIN; see `teji auth login --help`. The token works for 24 hours. `teji auth renew` adds another 24 while it still works."
    )]
    Auth {
        #[command(subcommand)]
        command: AuthCommands,
    },
    /// User profile and available funds/margins.
    User {
        #[command(subcommand)]
        command: UserCommands,
    },
    /// Order book, trades, order history, and safe order writes.
    #[command(alias = "order")]
    Orders {
        #[command(subcommand)]
        command: OrdersCommands,
    },
    /// Super orders: an entry with its target and stop loss.
    Super {
        #[command(subcommand)]
        command: SuperCommands,
    },
    /// US stocks: search, prices, holdings, funds and orders in dollars.
    Us {
        #[command(subcommand)]
        command: UsCommands,
    },
    /// Show or register the address that Dhan takes your orders from.
    #[command(
        after_long_help = "Examples:\n  teji static-ip show\n  teji static-ip set --confirm\n  teji static-ip set 203.0.113.7 --backup --confirm\n\nMost home connections change address. Register one only if your provider keeps it for you."
    )]
    StaticIp {
        #[command(subcommand)]
        command: StaticIpCommands,
    },
    /// Approve shares for sale, if your account has no DDPI.
    Edis {
        #[command(subcommand)]
        command: EdisCommands,
    },
    /// Stop all trading on your account for the day, or show whether it is stopped.
    #[command(
        after_long_help = "Examples:\n  teji killswitch\n  teji killswitch on --confirm\n  teji killswitch off --confirm\n\nDhan needs all positions closed and no pending orders before it turns the switch on."
    )]
    Killswitch {
        #[arg(value_enum)]
        state: Option<KillSwitchState>,
        #[command(flatten)]
        confirm: ConfirmArgs,
    },
    /// Close positions when the day's profit or loss reaches a limit.
    PnlExit {
        #[command(subcommand)]
        command: PnlExitCommands,
    },
    /// Shares, futures and options that moved the most today.
    #[command(
        after_long_help = "Examples:\n  teji movers\n  teji movers losers --list midcap150\n  teji movers oi-gainers --of stock-futures\n  teji movers highest-oi --of index-options --expiry 2026-12-31"
    )]
    Movers(MoversArgs),
    /// Market news. Needs Dhan's ₹999 data plan.
    #[command(
        after_long_help = "Examples:\n  teji news\n  teji news NSE:INFY\n  teji news --mine portfolio\n  teji news --category equity-markets --limit 50"
    )]
    News(NewsArgs),
    /// A company's 52-week range, size, ratios and shareholders.
    Company {
        #[arg(value_name = "EXCHANGE:SYMBOL")]
        instrument: String,
    },
    /// Past trades with their charges. Today's are in `teji orders trades`.
    #[command(
        after_long_help = "Examples:\n  teji trades history --from 2026-11-01 --to 2026-11-30\n  teji trades history --from 2026-04-01 --csv > trades.csv\n  teji --json trades history --from 2026-11-01"
    )]
    Trades {
        #[command(subcommand)]
        command: TradesCommands,
    },
    /// Account ledger: payins, payouts, settlements and charges.
    #[command(
        after_long_help = "Examples:\n  teji ledger --from 2026-11-01 --to 2026-11-30\n  teji ledger --from 2026-04-01 --csv > ledger.csv"
    )]
    Ledger(RangeArgs),
    /// Long-term holdings, intraday/overnight positions, and conversion.
    #[command(alias = "pf")]
    Portfolio {
        #[command(subcommand)]
        command: PortfolioCommands,
    },
    /// Instruments, quotes, search/resolve helpers, and market data snapshots.
    #[command(alias = "m")]
    Market {
        #[command(subcommand)]
        command: MarketCommands,
    },
    /// Backwards-compatible quote commands. Prefer `teji market ...`.
    Quotes {
        #[command(subcommand)]
        command: LegacyQuotesCommands,
    },
    /// Historical candle data.
    Historical {
        #[command(subcommand)]
        command: HistoricalCommands,
    },
    /// Order margin, basket margin, and charges calculators.
    Margins {
        #[command(subcommand)]
        command: MarginsCommands,
    },
    /// Good Till Triggered (GTT) triggers.
    #[command(alias = "gtts")]
    Gtt {
        #[command(subcommand)]
        command: GttCommands,
    },
    /// Price alerts, and orders that wait for a price or an indicator.
    #[command(
        after_long_help = "Examples:\n  teji alerts list --status enabled\n  teji alerts get UUID\n  teji alerts history UUID\n  teji alerts create --name 'INFY target' --lhs NSE:INFY --operator '>=' --value 1500\n  teji alerts create --name 'Index comparison' --lhs 'NSE:NIFTY 50' --operator '>' --rhs 'NSE:NIFTY NEXT 50'\n  teji alerts modify UUID --value 1600\n  teji alerts disable UUID\n  teji alerts enable UUID --confirm\n  teji alerts delete UUID --confirm\n\nWrites dry-run by default. Add --confirm to send a live write. Modify, enable and disable read the stored alert before showing the exact request. An alert is kept on this computer and tells you while the full screen app is open. `teji alerts order` leaves orders with Dhan, which places them even with teji closed."
    )]
    Alerts {
        #[command(subcommand)]
        command: AlertsCommands,
    },
    /// WebSocket live tick stream helpers.
    #[command(alias = "ws")]
    Stream {
        #[command(subcommand)]
        command: StreamCommands,
    },
    /// Watchlists kept on this computer and shared with the TUI.
    Watchlist {
        #[command(subcommand)]
        command: WatchlistCommands,
    },
    /// Interactive terminal trading UI: watchlist, positions, orders, holdings.
    Tui(TuiArgs),
    /// Authenticated raw API escape hatch, for the paths teji supports.
    #[command(alias = "api")]
    Request {
        #[command(subcommand)]
        command: RequestCommands,
    },
}

#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TradingState {
    On,
    Off,
}

#[derive(Subcommand, Debug)]
pub enum ConfigCommands {
    /// Print the config path.
    Path,
    /// Show the saved session, redacted by default.
    Show {
        /// Reveal secrets. Avoid in shared shells/logs.
        #[arg(long)]
        reveal: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum AuthCommands {
    /// Sign in to Dhan.
    #[command(
        after_long_help = "Ways to sign in:\n  token    paste an access token made on Dhan Web\n  pin      your PIN and the code from your authenticator app; first turn on TOTP on Dhan Web\n  api-key  Dhan's own sign-in page in your browser; teji keeps the API key, which lasts a year, and uses it the next time\n\nEvery token lasts 24 hours. A new token from pin or api-key can end the one you use elsewhere."
    )]
    Login {
        /// How to sign in. Without it, teji uses a saved API key, or asks for a token.
        #[arg(long, value_enum)]
        with: Option<LoginWay>,
    },
    /// Swap the saved token for one with another 24 hours, while it still works.
    Renew,
    /// Remove the saved token from this computer.
    Logout {
        #[arg(long, hide = true)]
        confirm: bool,
    },
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginWay {
    Token,
    Pin,
    ApiKey,
}

#[derive(Subcommand, Debug)]
pub enum StaticIpCommands {
    /// Show the registered addresses, and the one Dhan sees now.
    Show,
    /// Register an address. Dhan then keeps it for at least 7 days.
    Set {
        /// The address. Without it, the one Dhan sees now.
        ip: Option<String>,
        /// Set the backup address, not the main one.
        #[arg(long)]
        backup: bool,
        #[command(flatten)]
        confirm: ConfirmArgs,
    },
}

#[derive(Subcommand, Debug)]
pub enum EdisCommands {
    /// Ask CDSL to send your T-PIN by SMS.
    Tpin,
    /// Open CDSL's form in your browser, where the T-PIN approves the sale.
    Approve {
        /// Shares you hold, as NSE:INFY. Without any, all of them.
        instruments: Vec<String>,
    },
    /// Show which shares are approved for sale today.
    Status,
}

#[derive(Subcommand, Debug)]
pub enum UserCommands {
    /// Retrieve the logged-in user's profile.
    Profile,
    /// Retrieve funds and margins for all segments or one segment.
    Margins {
        /// equity or commodity.
        #[arg(long, ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(["equity", "commodity"]).map(|value| value.to_ascii_lowercase()))]
        segment: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum TradesCommands {
    /// Every trade between two dates.
    History(RangeArgs),
}

#[derive(Args, Debug)]
pub struct RangeArgs {
    /// First day, as yyyy-mm-dd.
    #[arg(long, value_name = "DATE", value_parser = parse_day)]
    pub from: String,
    /// Last day, as yyyy-mm-dd. Today when left out.
    #[arg(long, value_name = "DATE", value_parser = parse_day)]
    pub to: Option<String>,
    /// Print CSV instead of a table.
    #[arg(long, conflicts_with = "json")]
    pub csv: bool,
}

/// A day as `yyyy-mm-dd`. It goes into a request path, so nothing else is let through.
pub(crate) fn parse_day(text: &str) -> Result<String, String> {
    let parts: Vec<&str> = text.split('-').collect();
    let number = |part: &str, digits: usize, most: u32| {
        part.len() == digits
            && part.bytes().all(|byte| byte.is_ascii_digit())
            && part.parse().is_ok_and(|n: u32| (1..=most).contains(&n))
    };
    match parts[..] {
        [year, month, day]
            if number(year, 4, 9999) && number(month, 2, 12) && number(day, 2, 31) =>
        {
            Ok(text.to_owned())
        }
        _ => Err("expected a date like 2026-11-30".into()),
    }
}

#[derive(Subcommand, Debug)]
pub enum OrdersCommands {
    /// Retrieve today's order book.
    #[command(alias = "ls")]
    List {
        /// Filter by status, ignoring case. OPEN includes working and trigger-pending orders.
        #[arg(long)]
        status: Option<String>,
        /// Client-side filter by tradingsymbol.
        #[arg(long)]
        tradingsymbol: Option<String>,
    },
    #[expect(
        clippy::doc_markdown,
        reason = "clap uses this doc verbatim as existing CLI help"
    )]
    /// Retrieve history for one order_id.
    #[command(alias = "history")]
    Get {
        /// Dhan order ID.
        order_id: String,
    },
    #[expect(
        clippy::doc_markdown,
        reason = "clap uses this doc verbatim as existing CLI help"
    )]
    /// Retrieve all trades for the day or trades for one order_id.
    Trades {
        /// Limit trades to this order ID.
        #[arg(long)]
        order_id: Option<String>,
    },
    /// Place an order. Dry-runs unless --confirm is provided.
    #[command(
        after_long_help = "Examples:\n  teji orders place --exchange NSE --tradingsymbol INFY --transaction-type BUY --order-type MARKET --quantity 1 --product CNC --validity DAY --market-protection -1\n  teji orders place --exchange NSE --tradingsymbol INFY --transaction-type BUY --order-type LIMIT --quantity 1 --product CNC --price 1500 --validity DAY\n\nThe command prints a dry-run request by default. Add --confirm only to place a live order."
    )]
    Place(OrderPlaceArgs),
    /// Modify an open/pending order. Dry-runs unless --confirm is provided.
    #[command(
        after_long_help = "Example:\n  teji orders modify --order-id 151220000000000 --quantity 2 --price 1500\n\nThe command prints a dry-run request by default. Add --confirm only to modify a live order."
    )]
    Modify(OrderModifyArgs),
    /// Cancel an open/pending order. Dry-runs unless --confirm is provided.
    #[command(
        after_long_help = "Example:\n  teji orders cancel --order-id 151220000000000\n\nThe command prints a dry-run request by default. Add --confirm only to cancel a live order."
    )]
    Cancel(OrderCancelArgs),
    /// Place up to 15 orders together. Dry-runs unless --confirm is provided.
    #[command(
        after_long_help = "Example:\n  teji orders basket --order '{\"exchange\":\"NSE\",\"tradingsymbol\":\"INFY\",\"transaction_type\":\"BUY\",\"order_type\":\"LIMIT\",\"product\":\"CNC\",\"quantity\":1,\"price\":1500}' --order '{…}'\n\nEach order has the fields of `teji orders place`. Dhan may take some and refuse others."
    )]
    Basket(OrderBasketArgs),
}

#[derive(Subcommand, Debug)]
pub enum OptionsCommands {
    /// Show calls and puts around the nearest strike to spot.
    Chain {
        /// Contract name, for example NIFTY or BANKNIFTY.
        underlying: String,
        /// Nearest active expiry or an exact YYYY-MM-DD.
        #[arg(long, default_value = "nearest")]
        expiry: String,
        /// Number of strikes on each side of ATM (0 to 25).
        #[arg(long, default_value_t=10, value_parser=clap::value_parser!(u8).range(0..=25))]
        strikes: u8,
        /// Wait five seconds between snapshots, until interrupted. JSON uses one line per snapshot.
        #[arg(long)]
        watch: bool,
    },
    /// One past day of an option or a straddle near the money, up to five years back.
    #[command(
        after_long_help = "Examples:\n  teji options history NIFTY --date 2026-10-27\n  teji options history RELIANCE --date 2026-10-27 --option ce --strike 1 --interval 15\n\nDhan keeps past options by their distance from the money, so the strike changes when the price moves. Each day is kept on this computer and fetched only once."
    )]
    History(ExpiredDayArgs),
    /// Play a past day back on a chart, candle by candle.
    Replay(ExpiredDayArgs),
    /// Test selling or buying a straddle or strangle at the same time each day.
    #[command(
        after_long_help = "Examples:\n  teji options backtest NIFTY --from 2026-10-01 --to 2026-10-31 --stop 30\n  teji options backtest BANKNIFTY --from 2026-10-01 --side buy --away 2 --entry 09:30 --exit 15:00\n\nThe strikes are chosen at the entry time and held. Results are in points for one share, before brokerage, taxes and slippage. Stops are checked at the end of each minute. A month takes a minute or two the first time."
    )]
    Backtest(BacktestArgs),
}

#[derive(Subcommand, Debug)]
pub enum PortfolioCommands {
    /// Equity holdings, daily movers, available equity margin and open counts.
    Summary,
    /// Long-term equity holdings.
    #[command(alias = "h")]
    Holdings(HoldingsArgs),
    /// Short-term positions, returned as net/day groups.
    #[command(alias = "pos")]
    Positions(PositionsArgs),
    /// Convert the margin product of an open position. Dry-runs unless --confirm is provided.
    #[command(
        after_long_help = "Example:\n  teji portfolio convert --exchange NSE --tradingsymbol INFY --transaction-type BUY --position-type day --quantity 1 --old-product MIS --new-product CNC\n\nThe command prints a dry-run request by default. Add --confirm only to send the live conversion."
    )]
    Convert(PositionConvertArgs),
    /// Close every open position at market price and cancel every open order.
    ExitAll {
        /// Type EXIT ALL here to send it. Without this, teji only shows what would close.
        #[arg(long, value_name = "EXIT ALL")]
        confirm: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum MarketCommands {
    /// Show instruments, or download JSON to --out.
    #[command(alias = "instrument")]
    Instruments(InstrumentDumpArgs),
    /// Inspect and manage the local instrument cache.
    Cache {
        #[command(subcommand)]
        command: MarketCacheCommands,
    },
    /// Search the instrument master by symbol or name.
    Search(InstrumentSearchArgs),
    /// Resolve a symbol into stable instrument metadata/token(s).
    Resolve(InstrumentResolveArgs),
    /// Full market quotes; limit: 500 instruments.
    #[command(alias = "full")]
    Quote(QuoteArgs),
    /// OHLC + LTP quotes; limit: 1000 instruments.
    Ohlc(QuoteArgs),
    /// LTP quotes; limit: 1000 instruments.
    Ltp(QuoteArgs),
    /// Averages, RSI, MACD, pivots and more, as Dhan works them out. Needs the ₹999 data plan.
    Technical {
        /// An NSE share or index, such as NSE:INFY.
        #[arg(value_name = "EXCHANGE:SYMBOL")]
        instrument: String,
        /// Candle size in minutes, or day.
        #[arg(long, default_value = "day", value_parser = ["1", "5", "15", "day"])]
        timeframe: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum MarketCacheCommands {
    /// Print the local instrument cache path.
    Path,
    /// Show cache metadata and freshness.
    Info,
    /// Refresh the local instrument cache from instruments.json.
    Refresh,
    /// Delete the local instrument cache file.
    Clear,
}

#[derive(Subcommand, Debug)]
pub enum LegacyQuotesCommands {
    /// LTP quotes. Prefer `teji market ltp`.
    Ltp(QuoteArgs),
    /// OHLC quotes. Prefer `teji market ohlc`.
    Ohlc(QuoteArgs),
    /// Full quotes. Prefer `teji market quote`.
    Full(QuoteArgs),
}

#[derive(Subcommand, Debug)]
pub enum HistoricalCommands {
    /// Retrieve historical candle records for an instrument token.
    Candles(HistoricalArgs),
}

#[derive(Subcommand, Debug)]
pub enum MarginsCommands {
    /// Calculate margins for each order in a JSON array.
    Orders(MarginOrdersArgs),
    /// Calculate basket margins for spread orders.
    Basket(MarginBasketArgs),
    /// Calculate virtual contract note / order charges.
    Charges(MarginChargesArgs),
}

#[derive(Subcommand, Debug)]
pub enum GttCommands {
    /// List all visible GTT triggers.
    #[command(alias = "ls")]
    List,
    /// Retrieve one GTT trigger.
    Get {
        /// GTT trigger ID.
        trigger_id: i64,
    },
    /// Place a GTT trigger. Dry-runs unless --confirm is provided.
    #[command(
        after_long_help = "Example:\n  teji gtt place --type single --condition-json '{\"exchange\":\"NSE\",\"tradingsymbol\":\"INFY\",\"trigger_values\":[702.0],\"last_price\":798.0}' --orders-json '[{\"exchange\":\"NSE\",\"tradingsymbol\":\"INFY\",\"transaction_type\":\"BUY\",\"quantity\":1,\"order_type\":\"LIMIT\",\"product\":\"CNC\",\"price\":702.5}]'\n\nThe command prints a dry-run request by default. Add --confirm only to place the live GTT."
    )]
    Place(GttWriteArgs),
    /// Modify a GTT trigger. Dry-runs unless --confirm is provided.
    Modify(GttModifyArgs),
    /// Delete a GTT trigger. Dry-runs unless --confirm is provided.
    Delete(GttDeleteArgs),
}

#[derive(Subcommand, Debug)]
pub enum AlertsCommands {
    /// List alerts, optionally filtered by status.
    List {
        #[arg(long, value_parser = ["enabled", "disabled", "deleted"])]
        status: Option<String>,
    },
    /// Retrieve one alert.
    Get { uuid: String },
    /// Retrieve an alert's trigger history.
    History { uuid: String },
    /// Create a simple alert. Dry-runs unless --confirm is provided.
    #[command(
        mut_arg("name", |arg| arg.required(true)),
        mut_arg("lhs", |arg| arg.required(true)),
        mut_arg("operator", |arg| arg.required(true)),
        mut_arg("rhs_attribute", |arg| arg.requires("rhs")),
        group(clap::ArgGroup::new("rhs_condition").args(["value", "rhs"]).required(true)),
        after_long_help = "Example:\n  teji alerts create --name 'INFY target' --lhs NSE:INFY --operator '>=' --value 1500\n\nThe attribute defaults to LastTradedPrice. The alert is kept on this computer, and only tells you while teji is open. For orders that Dhan places at a price, use `teji alerts order`. Add --confirm to create the alert."
    )]
    Create(AlertWriteArgs),
    /// Place orders when a price or indicator reaches a level. Dry-runs unless --confirm is provided.
    #[command(
        after_long_help = "Examples:\n  teji alerts order --name 'INFY dip' --lhs NSE:INFY --operator '<=' --value 1400 --order '{\"exchange\":\"NSE\",\"tradingsymbol\":\"INFY\",\"transaction_type\":\"BUY\",\"order_type\":\"LIMIT\",\"product\":\"CNC\",\"quantity\":1,\"price\":1400}'\n  teji alerts order --name 'Golden cross' --lhs NSE:INFY --indicator SMA_50 --operator crosses-above --than SMA_200 --order '{…}'\n\nDhan watches the condition on its own servers and fires once. It watches shares and indices only, and cannot pause: delete it instead."
    )]
    Order(AlertOrderArgs),
    /// Modify a simple alert, preserving omitted fields and status. Dry-runs by default.
    #[command(
        group = clap::ArgGroup::new("changes").required(true).multiple(true).args(["name", "lhs", "attribute", "operator", "value", "rhs", "rhs_attribute"]),
        after_long_help = "Example:\n  teji alerts modify UUID --value 1600\n\nReads the stored alert to build the full condition. Use the TUI to edit ATO basket alerts. Add --confirm to modify the live alert."
    )]
    Modify {
        uuid: String,
        #[command(flatten)]
        write: AlertWriteArgs,
    },
    /// Delete one or more alerts. Dry-runs unless --confirm is provided.
    Delete {
        #[arg(required = true, num_args = 1..)]
        uuid: Vec<String>,
        #[command(flatten)]
        confirm: ConfirmArgs,
    },
    /// Enable an alert, preserving its type and basket. Dry-runs by default.
    Enable {
        uuid: String,
        #[command(flatten)]
        confirm: ConfirmArgs,
    },
    /// Disable an alert, preserving its type and basket. Dry-runs by default.
    Disable {
        uuid: String,
        #[command(flatten)]
        confirm: ConfirmArgs,
    },
}

#[derive(Args, Debug)]
pub struct AlertWriteArgs {
    /// Alert name.
    #[arg(long)]
    pub name: Option<String>,
    /// Left-hand instrument in EXCHANGE:SYMBOL form.
    #[arg(long, value_name = "EXCHANGE:SYMBOL")]
    pub lhs: Option<String>,
    /// Left-hand attribute. Defaults to `LastTradedPrice` on create.
    #[arg(long, value_parser = clap::builder::PossibleValuesParser::new(crate::alert_attributes::Attribute::ALL.map(crate::alert_attributes::Attribute::wire)))]
    pub attribute: Option<String>,
    /// Comparison operator. Quote it to prevent shell redirection.
    #[arg(long, value_parser = ["<=", ">=", "<", ">", "=="])]
    pub operator: Option<String>,
    /// Right-hand constant, instead of --rhs.
    #[arg(long, conflicts_with = "rhs", value_parser = parse_alert_value, allow_hyphen_values = true)]
    pub value: Option<f64>,
    /// Right-hand instrument in EXCHANGE:SYMBOL form, instead of --value.
    #[arg(long, conflicts_with = "value", value_name = "EXCHANGE:SYMBOL")]
    pub rhs: Option<String>,
    /// Right-hand attribute. Defaults to `LastTradedPrice` for a new instrument condition.
    #[arg(long, conflicts_with = "value", value_parser = clap::builder::PossibleValuesParser::new(crate::alert_attributes::Attribute::ALL.map(crate::alert_attributes::Attribute::wire)))]
    pub rhs_attribute: Option<String>,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

fn parse_order_price(raw: &str) -> Result<f64, String> {
    raw.parse::<f64>()
        .ok()
        .filter(|price| price.is_finite() && *price >= 0.0)
        .ok_or_else(|| "price must be a finite, non-negative number".to_string())
}

fn parse_order_quantity(raw: &str) -> Result<i64, String> {
    raw.parse::<i64>()
        .ok()
        .filter(|quantity| *quantity > 0)
        .ok_or_else(|| "quantity must be a positive integer".to_string())
}

fn parse_order_tag(raw: &str) -> Result<String, String> {
    if raw.is_empty() || raw.len() > 20 || !raw.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err("order tag must contain 1 to 20 ASCII letters or digits".to_string());
    }
    Ok(raw.to_string())
}

fn parse_quote_instrument(raw: &str) -> Result<String, String> {
    if !raw
        .split_once(':')
        .is_some_and(|(exchange, symbol)| !exchange.trim().is_empty() && !symbol.trim().is_empty())
    {
        return Err("instrument must use EXCHANGE:SYMBOL form, for example NSE:INFY".to_string());
    }
    Ok(raw.to_string())
}

fn parse_alert_value(raw: &str) -> Result<f64, String> {
    raw.parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| "alert value must be a finite number".into())
}

#[derive(Subcommand, Debug)]
pub enum StreamCommands {
    /// Display live WebSocket ticks; use --json for JSON lines/arrays.
    Ticks(StreamTicksArgs),
    /// Print each change to your orders as it happens, from any app.
    #[command(
        after_long_help = "Examples:\n  teji stream orders\n  teji stream orders --on-fill 'say order filled'\n\nThe command gets the order in TEJI_ORDER_ID, TEJI_ORDER_NAME, TEJI_ORDER_SIDE, TEJI_ORDER_QUANTITY and TEJI_ORDER_PRICE. It runs once for each order that fills completely, and only while teji is open. For the full-screen app, set \"on_fill\" in tui.json."
    )]
    Orders {
        /// Run this command when an order fills.
        #[arg(long)]
        on_fill: Option<String>,
    },
    /// The order book, 20 or 200 levels deep. NSE shares, futures and options only.
    #[command(
        after_long_help = "Examples:\n  teji stream depth NSE:INFY\n  teji stream depth NSE:INFY --levels 200 --watch\n\nIt prints the book once. 200 levels are for one instrument and need Dhan's ₹999 data plan."
    )]
    Depth {
        #[arg(value_name = "EXCHANGE:SYMBOL", required = true, value_parser = parse_quote_instrument)]
        instruments: Vec<String>,
        #[arg(long, default_value = "20", value_parser = ["20", "200"])]
        levels: String,
        /// Keep printing changes until interrupted. JSON uses one line for each.
        #[arg(long)]
        watch: bool,
    },
    /// The closing auction: its likely price, the shares wanted and offered, and what is
    /// left over. Needs Dhan's ₹999 data plan.
    Auction {
        #[arg(value_name = "EXCHANGE:SYMBOL", required = true, value_parser = parse_quote_instrument)]
        instruments: Vec<String>,
        /// Keep printing changes until interrupted. JSON uses one line for each.
        #[arg(long)]
        watch: bool,
    },
    /// Terminal UI for live ticks.
    Tui(TuiArgs),
}

#[derive(Subcommand, Debug)]
pub enum WatchlistCommands {
    /// List every watchlist on the account.
    #[command(alias = "ls")]
    List,
    /// Show the instruments in one watchlist.
    Show {
        /// Watchlist name or ID.
        watchlist: String,
    },
    /// Create a watchlist.
    Create {
        /// Name of the new watchlist.
        name: String,
        #[command(flatten)]
        confirm: ConfirmArgs,
    },
    /// Rename a watchlist.
    Rename {
        /// Watchlist name or ID.
        watchlist: String,
        /// New name.
        name: String,
        #[command(flatten)]
        confirm: ConfirmArgs,
    },
    /// Delete a watchlist and everything on it.
    Delete {
        /// Watchlist name or ID.
        watchlist: String,
        #[command(flatten)]
        confirm: ConfirmArgs,
    },
    /// Add an instrument to a watchlist.
    Add {
        /// Watchlist name or ID.
        watchlist: String,
        /// Instrument as EXCHANGE:SYMBOL, for example NSE:INFY.
        instrument: String,
        #[command(flatten)]
        confirm: ConfirmArgs,
    },
    /// Put an instrument of a watchlist in a group. The group is made if it is new.
    Group {
        /// Watchlist name or ID.
        watchlist: String,
        /// Instrument as EXCHANGE:SYMBOL, for example NSE:INFY.
        instrument: String,
        /// Name of the group. Without one, the instrument leaves its group.
        name: Option<String>,
        #[command(flatten)]
        confirm: ConfirmArgs,
    },
    /// Remove an instrument from a watchlist.
    Remove {
        /// Watchlist name or ID.
        watchlist: String,
        /// Instrument as EXCHANGE:SYMBOL, for example NSE:INFY.
        instrument: String,
        #[command(flatten)]
        confirm: ConfirmArgs,
    },
}

#[derive(Subcommand, Debug)]
pub enum RequestCommands {
    /// Authenticated raw GET. Keeps the full API response shape.
    Get(RawGetArgs),
    /// Authenticated raw POST. Requires --confirm for live request.
    Post(RawWriteArgs),
    /// Authenticated raw PUT. Requires --confirm for live request.
    Put(RawWriteArgs),
    /// Authenticated raw DELETE. Requires --confirm for live request.
    Delete(RawDeleteArgs),
}

#[derive(Args, Debug, Clone)]
pub struct ConfirmArgs {
    /// Show the request without sending it.
    #[arg(long)]
    pub dry_run: bool,
    /// Required to execute a live write/delete.
    #[arg(long)]
    pub confirm: bool,
}

impl ConfirmArgs {
    #[must_use]
    pub fn is_dry_run(&self) -> bool {
        !self.confirm || self.dry_run
    }
}

#[derive(Args, Debug)]
pub struct OrderPlaceArgs {
    /// Order variety.
    #[arg(long, default_value = "regular", ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(VARIETIES).map(|value| value.to_ascii_lowercase()))]
    pub variety: String,
    /// Exchange to send the order to.
    #[arg(long, ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(EXCHANGES).map(|value| value.to_ascii_uppercase()))]
    pub exchange: String,
    /// Exchange trading symbol, for example INFY, RELIANCE, NIFTY24JANFUT.
    #[arg(long)]
    pub tradingsymbol: String,
    /// BUY or SELL.
    #[arg(long, ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(TRANSACTION_TYPES).map(|value| value.to_ascii_uppercase()))]
    pub transaction_type: String,
    /// MARKET, LIMIT, SL, SL-M.
    #[arg(long, ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(ORDER_TYPES).map(|value| value.to_ascii_uppercase()))]
    pub order_type: String,
    /// Number of shares/contracts/units to transact.
    #[arg(long, value_parser = parse_order_quantity)]
    pub quantity: i64,
    /// CNC, NRML, MIS, MTF, etc.
    #[arg(long, ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(PRODUCTS).map(|value| value.to_ascii_uppercase()))]
    pub product: String,
    /// Limit price for LIMIT/SL orders. Omit or use 0 for MARKET orders.
    #[arg(long, value_parser = parse_order_price, required_if_eq_any([("order_type", "LIMIT"), ("order_type", "SL")]))]
    pub price: Option<f64>,
    /// Trigger price for SL/SL-M orders.
    #[arg(long, value_parser = parse_order_price, required_if_eq_any([("order_type", "SL"), ("order_type", "SL-M")]))]
    pub trigger_price: Option<f64>,
    /// Quantity disclosed to the market for equity orders.
    #[arg(long, value_parser = clap::value_parser!(i64).range(0..))]
    pub disclosed_quantity: Option<i64>,
    /// DAY, IOC, TTL.
    #[arg(long, ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(VALIDITIES).map(|value| value.to_ascii_uppercase()))]
    pub validity: Option<String>,
    /// TTL validity in minutes. Used only when --validity TTL.
    #[arg(long, value_parser = clap::value_parser!(i64).range(1..), required_if_eq("validity", "TTL"))]
    pub validity_ttl: Option<i64>,
    /// Number of iceberg legs, between 2 and 50.
    #[arg(long, value_parser = clap::value_parser!(i64).range(2..=50), required_if_eq("variety", "iceberg"))]
    pub iceberg_legs: Option<i64>,
    /// Quantity per iceberg leg. Not available on Dhan.
    #[arg(long, value_parser = parse_order_quantity)]
    pub iceberg_quantity: Option<i64>,
    /// Auction number for auction variety orders.
    #[arg(long, required_if_eq("variety", "auction"))]
    pub auction_number: Option<String>,
    /// Dhan sets the price protection of MARKET and SL-M orders itself, so this can be left out.
    #[arg(long, value_parser = clap::value_parser!(i64).range(-1..=100), allow_hyphen_values = true)]
    pub market_protection: Option<i64>,
    /// Enable autoslice for freeze-quantity orders.
    #[arg(long)]
    pub autoslice: bool,
    /// When Dhan sends an after-market order to the exchange. Needs --variety amo.
    #[arg(long, value_enum, default_value_t = AmoTime::Open, hide_default_value = true)]
    pub amo_time: AmoTime,
    /// Optional alphanumeric order tag, max 20 characters.
    #[arg(long, value_parser = parse_order_tag)]
    pub tag: Option<String>,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

/// When an after-market order reaches the exchange.
#[derive(ValueEnum, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AmoTime {
    /// Before the market opens.
    PreOpen,
    /// When the market opens. This is the default.
    #[default]
    Open,
    /// 30 minutes after it opens.
    #[value(name = "open-30")]
    Open30,
    /// 60 minutes after it opens.
    #[value(name = "open-60")]
    Open60,
}

impl AmoTime {
    /// Dhan's word for it, or `None` for the usual one.
    #[must_use]
    pub fn word(self) -> Option<&'static str> {
        match self {
            Self::PreOpen => Some("PRE_OPEN"),
            Self::Open => None,
            Self::Open30 => Some("OPEN_30"),
            Self::Open60 => Some("OPEN_60"),
        }
    }
}

#[derive(Args, Debug)]
pub struct OrderModifyArgs {
    /// Order variety.
    #[arg(long, default_value = "regular", ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(VARIETIES).map(|value| value.to_ascii_lowercase()))]
    pub variety: String,
    #[expect(
        clippy::doc_markdown,
        reason = "clap uses this doc verbatim as existing CLI help"
    )]
    /// Dhan order_id to modify.
    #[arg(long)]
    pub order_id: String,
    /// New order type.
    #[arg(long, ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(ORDER_TYPES).map(|value| value.to_ascii_uppercase()))]
    pub order_type: Option<String>,
    /// New quantity.
    #[arg(long, value_parser = parse_order_quantity)]
    pub quantity: Option<i64>,
    /// New limit price.
    #[arg(long, value_parser = parse_order_price)]
    pub price: Option<f64>,
    /// New trigger price.
    #[arg(long, value_parser = parse_order_price)]
    pub trigger_price: Option<f64>,
    /// New disclosed quantity.
    #[arg(long, value_parser = clap::value_parser!(i64).range(0..))]
    pub disclosed_quantity: Option<i64>,
    /// New order validity.
    #[arg(long, ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(VALIDITIES).map(|value| value.to_ascii_uppercase()))]
    pub validity: Option<String>,
    /// New TTL validity in minutes. Used only when --validity TTL.
    #[arg(long, value_parser = clap::value_parser!(i64).range(1..), required_if_eq("validity", "TTL"))]
    pub validity_ttl: Option<i64>,
    /// Dhan sets the price protection of MARKET and SL-M orders itself, so this can be left out.
    #[arg(long, value_parser = clap::value_parser!(i64).range(-1..=100), allow_hyphen_values = true)]
    pub market_protection: Option<i64>,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

#[derive(Args, Debug)]
pub struct OrderCancelArgs {
    /// Order variety.
    #[arg(long, default_value = "regular", ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(VARIETIES).map(|value| value.to_ascii_lowercase()))]
    pub variety: String,
    #[expect(
        clippy::doc_markdown,
        reason = "clap uses this doc verbatim as existing CLI help"
    )]
    /// Dhan order_id to cancel.
    #[arg(long)]
    pub order_id: String,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

#[derive(Args, Debug)]
pub struct HoldingsArgs {
    /// Show only MTF holdings, with their MTF quantity and average price.
    /// JSON output keeps their full records.
    #[arg(long)]
    pub mtf: bool,
}

#[derive(Args, Debug)]
pub struct PositionsArgs {
    /// Group the tables and total each group. Use --include-groups for JSON.
    #[arg(long, value_enum)]
    pub group_by: Option<PositionGrouping>,
    /// With --json, add group totals and row indices alongside the original net and day arrays.
    #[arg(long, requires = "group_by")]
    pub include_groups: bool,
}

#[derive(Args, Debug)]
pub struct PositionConvertArgs {
    /// Exchange to send the order to.
    #[arg(long, ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(EXCHANGES).map(|value| value.to_ascii_uppercase()))]
    pub exchange: String,
    /// Exchange trading symbol, for example INFY.
    #[arg(long)]
    pub tradingsymbol: String,
    #[arg(long, ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(TRANSACTION_TYPES).map(|value| value.to_ascii_uppercase()))]
    pub transaction_type: String,
    /// day or overnight.
    #[arg(long, ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(["day", "overnight"]).map(|value| value.to_ascii_lowercase()))]
    pub position_type: String,
    /// Quantity to convert.
    #[arg(long, value_parser = parse_order_quantity)]
    pub quantity: i64,
    #[arg(long, ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(PRODUCTS).map(|value| value.to_ascii_uppercase()))]
    pub old_product: String,
    #[arg(long, ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(PRODUCTS).map(|value| value.to_ascii_uppercase()))]
    pub new_product: String,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

#[derive(Args, Debug)]
pub struct InstrumentDumpArgs {
    /// Write all parsed instrument records as JSON to this file. Ignores --limit.
    #[arg(long, value_name = "PATH")]
    pub out: Option<PathBuf>,
    /// Limit displayed records. Use 0 for all.
    #[arg(long, default_value_t = 50)]
    pub limit: usize,
}

#[derive(Args, Debug)]
pub struct InstrumentSearchArgs {
    /// Search text matched against tradingsymbol, name, and aliases.
    /// Prefix with `EXCHANGE:` (for example `NSE:infy`) to filter by exchange.
    pub query: String,
    /// Only match instruments on this exchange.
    #[arg(long, ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(EXCHANGES).map(|value| value.to_ascii_uppercase()))]
    pub exchange: Option<String>,
    /// Maximum matches to return. Use 0 for all.
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
}

#[derive(Args, Debug)]
pub struct InstrumentResolveArgs {
    /// Symbol (`INFY`) or exchange-qualified symbol (`NSE:INFY`).
    pub symbol: String,
    /// Only match instruments on this exchange.
    #[arg(long, value_parser = clap::builder::PossibleValuesParser::new(EXCHANGES).map(|value| value.to_ascii_uppercase()), ignore_case = true)]
    pub exchange: Option<String>,
    /// Maximum matches to return. Use 0 for all.
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
}

#[derive(Args, Debug, Clone)]
#[command(group = clap::ArgGroup::new("quote_inputs").required(true).multiple(true).args(["instruments", "instrument"]))]
pub struct QuoteArgs {
    /// Instruments as EXCHANGE:TRADINGSYMBOL, for example NSE:INFY.
    #[arg(value_name = "INSTRUMENT", value_parser = parse_quote_instrument)]
    pub instruments: Vec<String>,
    /// Repeatable alternative to positional instruments.
    #[arg(short = 'i', long = "instrument", value_name = "EXCHANGE:SYMBOL", value_parser = parse_quote_instrument)]
    pub instrument: Vec<String>,
}

#[derive(Args, Debug)]
pub struct HistoricalArgs {
    #[expect(
        clippy::doc_markdown,
        reason = "clap uses this doc verbatim as existing CLI help"
    )]
    /// Numeric instrument_token from `teji market resolve` or instruments CSV.
    #[arg(long)]
    pub instrument_token: u32,
    /// minute, 3minute, 5minute, 10minute, 15minute, 30minute, 60minute, day.
    #[arg(long, value_parser = ["minute", "3minute", "5minute", "10minute", "15minute", "30minute", "60minute", "day"])]
    pub interval: String,
    /// Start timestamp: yyyy-mm-dd hh:mm:ss.
    #[arg(long)]
    pub from: String,
    /// End timestamp: yyyy-mm-dd hh:mm:ss.
    #[arg(long)]
    pub to: String,
    /// Fetch continuous futures data where supported.
    #[arg(long)]
    pub continuous: bool,
    /// Include open interest column where available.
    #[arg(long)]
    pub oi: bool,
}

#[derive(Args, Debug)]
pub struct MarginOrdersArgs {
    #[command(flatten)]
    pub input: JsonArrayInput,
    /// Request compact response (`mode=compact`).
    #[arg(long)]
    pub compact: bool,
}

#[derive(Args, Debug)]
pub struct MarginBasketArgs {
    #[command(flatten)]
    pub input: JsonArrayInput,
    /// Include current positions in basket margin calculation.
    #[arg(long)]
    pub consider_positions: bool,
    /// Request compact response (`mode=compact`).
    #[arg(long)]
    pub compact: bool,
}

#[derive(Args, Debug)]
pub struct MarginChargesArgs {
    #[command(flatten)]
    pub input: JsonArrayInput,
}

#[derive(Args, Debug)]
pub struct JsonArrayInput {
    /// JSON array file.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Inline JSON array.
    #[arg(long = "input-json", value_name = "JSON_ARRAY")]
    pub input_json: Option<String>,
    /// Repeatable inline JSON object; objects are combined into an array.
    #[arg(long = "order", value_name = "JSON_OBJECT")]
    pub order: Vec<String>,
}

#[derive(Args, Debug)]
pub struct GttWriteArgs {
    /// GTT type. Defaults to single on create; keeps the stored type on modify.
    #[arg(long = "type", ignore_case = true, value_parser = clap::builder::PossibleValuesParser::new(["single", "two-leg", "trailing-single", "trailing-two-leg"]).map(|value| value.to_ascii_lowercase()))]
    pub trigger_type: Option<String>,
    /// Trailing distance in price points. Required for a trailing GTT unless
    /// condition JSON already contains `trailing_points`.
    #[arg(long = "trailing-points", value_name = "POINTS")]
    pub trailing_points: Option<f64>,
    /// Inline GTT condition JSON object.
    #[arg(long = "condition-json", value_name = "JSON_OBJECT")]
    pub condition_json: Option<String>,
    /// GTT condition JSON file.
    #[arg(long = "condition-file", value_name = "PATH")]
    pub condition_file: Option<PathBuf>,
    /// Inline GTT orders JSON array.
    #[arg(long = "orders-json", value_name = "JSON_ARRAY")]
    pub orders_json: Option<String>,
    /// GTT orders JSON file.
    #[arg(long = "orders-file", value_name = "PATH")]
    pub orders_file: Option<PathBuf>,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

#[derive(Args, Debug)]
pub struct GttModifyArgs {
    /// GTT trigger ID.
    #[arg(long)]
    pub trigger_id: i64,
    #[command(flatten)]
    pub write: GttWriteArgs,
}

#[derive(Args, Debug)]
pub struct GttDeleteArgs {
    /// GTT trigger ID.
    #[arg(long)]
    pub trigger_id: i64,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

#[derive(Args, Debug, Clone)]
pub struct TuiArgs {
    /// Legacy flag; the TUI now picks stream modes per instrument automatically.
    #[arg(long, default_value_t = StreamMode::Quote, value_enum, hide = true)]
    pub mode: StreamMode,
    /// Optional instrument tokens for an ephemeral watchlist (not persisted).
    #[arg(long = "token")]
    pub token: Vec<u32>,
    /// Instrument tokens, separated by spaces or commas. Repeatable.
    #[arg(long = "tokens", num_args = 1.., value_delimiter = ',')]
    pub tokens: Vec<u32>,
}

#[derive(Args, Debug)]
#[command(group = clap::ArgGroup::new("tick_inputs").required(true).multiple(true).args(["instruments", "token", "tokens"]))]
pub struct StreamTicksArgs {
    /// Instruments to stream, in EXCHANGE:SYMBOL form.
    #[arg(value_name = "INSTRUMENT", value_parser = parse_quote_instrument)]
    pub instruments: Vec<String>,
    /// WebSocket tick detail level.
    #[arg(long, default_value_t = StreamMode::Quote, value_enum, ignore_case = true)]
    pub mode: StreamMode,
    /// One instrument token. Repeatable.
    #[arg(long = "token")]
    pub token: Vec<u32>,
    /// Instrument tokens, separated by spaces or commas. Repeatable.
    #[arg(long = "tokens", num_args = 1.., value_delimiter = ',')]
    pub tokens: Vec<u32>,
    /// Stop after this many ticks. Use 0 for no limit.
    #[arg(long, default_value_t = 10)]
    pub limit: usize,
    /// Stop waiting after this many seconds. Use 0 for no timeout.
    #[arg(long, default_value_t = 30)]
    pub timeout_seconds: u64,
}

#[derive(Args, Debug)]
pub struct RawGetArgs {
    /// API path, for example /user/profile. Full URLs are rejected.
    pub path: String,
    /// Query parameter. Repeat for multiple parameters.
    #[arg(short = 'q', long = "query", value_name = "KEY=VALUE")]
    pub query: Vec<String>,
}

#[derive(Args, Debug)]
pub struct RawWriteArgs {
    /// API path, for example /margins/orders. Full URLs are rejected.
    pub path: String,
    /// Query parameter. Repeat for multiple parameters.
    #[arg(short = 'q', long = "query", value_name = "KEY=VALUE")]
    pub query: Vec<String>,
    /// Inline JSON request body.
    #[arg(long = "body-json", value_name = "JSON")]
    pub json_body: Option<String>,
    /// File containing the JSON request body.
    #[arg(long = "body-file", value_name = "PATH")]
    pub json_file: Option<PathBuf>,
    /// Form field. Repeat for multiple fields.
    #[arg(long = "form", value_name = "KEY=VALUE")]
    pub form: Vec<String>,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

#[derive(Args, Debug)]
pub struct RawDeleteArgs {
    /// API path, for example /gtt/triggers/123. Full URLs are rejected.
    pub path: String,
    /// Query parameter. Repeat for multiple parameters.
    #[arg(short = 'q', long = "query", value_name = "KEY=VALUE")]
    pub query: Vec<String>,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
pub enum StreamMode {
    Ltp,
    Quote,
    Full,
}

impl From<StreamMode> for teji_client::ticker::Mode {
    fn from(mode: StreamMode) -> Self {
        match mode {
            StreamMode::Ltp => Self::Ltp,
            StreamMode::Quote => Self::Quote,
            StreamMode::Full => Self::Full,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Cli;
    use clap::CommandFactory;

    #[test]
    fn position_conversion_requires_a_positive_quantity() {
        use clap::Parser;

        let parse = |quantity| {
            let args = format!(
                "teji portfolio convert --exchange NSE --tradingsymbol INFY \
                 --transaction-type SELL --position-type overnight --quantity={quantity} \
                 --old-product MIS --new-product CNC"
            );
            Cli::try_parse_from(args.split_whitespace())
        };
        assert!(parse(1).is_ok());
        for quantity in [0, -1] {
            let error = parse(quantity).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("quantity must be a positive integer")
            );
        }
    }

    #[test]
    fn clap_command_tree_is_valid() {
        Cli::command().debug_assert();
    }
    #[test]
    fn dry_run_takes_precedence_over_confirmation() {
        for (confirm, dry_run, expected) in [
            (false, false, true),
            (false, true, true),
            (true, false, false),
            (true, true, true),
        ] {
            assert_eq!(
                super::ConfirmArgs { dry_run, confirm }.is_dry_run(),
                expected
            );
        }
    }
    #[test]
    fn stream_mode_preserves_its_json_spelling() {
        assert_eq!(
            serde_json::to_string(&super::StreamMode::Quote).unwrap(),
            "\"Quote\""
        );
    }
    #[test]
    fn token_lists_accept_spaces_commas_and_repeated_flags() {
        use clap::Parser;
        for tokens in [
            vec!["--tokens", "1", "2", "--tokens", "3"],
            vec!["--tokens", "1,2,3"],
        ] {
            let mut args = vec!["teji", "stream", "ticks"];
            args.extend(tokens);
            let cli = Cli::try_parse_from(args).unwrap();
            let Some(super::Commands::Stream {
                command: super::StreamCommands::Ticks(args),
            }) = cli.command
            else {
                panic!("expected ticks")
            };
            assert_eq!(args.tokens, vec![1, 2, 3]);
        }
    }
    #[test]
    fn market_reads_require_qualified_instruments_or_tokens() {
        use clap::Parser;
        for args in [
            vec!["teji", "market", "ltp"],
            vec!["teji", "market", "ltp", "INFY"],
            vec!["teji", "stream", "ticks"],
            vec!["teji", "stream", "ticks", "INFY"],
        ] {
            assert!(Cli::try_parse_from(args).is_err());
        }
        assert!(super::parse_quote_instrument("NSE:INFY").is_ok());
        for value in ["INFY", ":INFY", "NSE:"] {
            assert!(super::parse_quote_instrument(value).is_err());
        }
    }

    fn parse_place(extra: &str) -> Result<Cli, clap::Error> {
        use clap::Parser;
        Cli::try_parse_from(
            "teji orders place --exchange NFO --tradingsymbol NIFTY26NOVFUT --transaction-type BUY --product NRML"
                .split_whitespace()
                .chain(extra.split_whitespace()),
        )
    }

    #[test]
    fn order_flags_required_by_the_order_type_or_variety_are_enforced() {
        for (extra, missing) in [
            ("--quantity 75 --order-type LIMIT", "--price"),
            ("--quantity 75 --order-type sl", "--price"),
            (
                "--quantity 75 --order-type SL --price 100",
                "--trigger-price",
            ),
            ("--quantity 75 --order-type SL-M", "--trigger-price"),
            (
                "--quantity 75 --order-type MARKET --variety iceberg",
                "--iceberg-legs",
            ),
            (
                "--quantity 75 --order-type MARKET --validity TTL",
                "--validity-ttl",
            ),
            (
                "--quantity 75 --order-type MARKET --variety auction",
                "--auction-number",
            ),
        ] {
            let error = parse_place(extra).unwrap_err();
            assert_eq!(
                error.kind(),
                clap::error::ErrorKind::MissingRequiredArgument,
                "{extra}"
            );
            assert!(error.to_string().contains(missing), "{extra}");
        }
        assert!(parse_place("--quantity 75 --order-type MARKET --market-protection -1").is_ok());
    }

    #[test]
    fn order_modify_ttl_validity_requires_validity_ttl() {
        use clap::Parser;
        for validity in ["TTL", "ttl"] {
            let modify = format!("teji orders modify --order-id 1 --validity {validity}");
            let error = Cli::try_parse_from(modify.split_whitespace()).unwrap_err();
            assert_eq!(
                error.kind(),
                clap::error::ErrorKind::MissingRequiredArgument,
                "{modify}"
            );
            assert!(error.to_string().contains("--validity-ttl"), "{modify}");
        }
        assert!(
            Cli::try_parse_from(
                "teji orders modify --order-id 1 --validity TTL --validity-ttl 5"
                    .split_whitespace()
            )
            .is_ok()
        );
    }

    #[test]
    fn market_protection_is_optional_and_bounded() {
        use clap::Parser;
        assert!(parse_place("--quantity 75 --order-type MARKET").is_ok());
        assert!(parse_place("--quantity 75 --order-type SL-M --trigger-price 99").is_ok());
        for order_type in ["MARKET", "SL-M"] {
            let modify = format!("teji orders modify --order-id 1 --order-type {order_type}");
            assert!(
                Cli::try_parse_from(modify.split_whitespace()).is_ok(),
                "{modify}"
            );
        }
        for value in ["-1", "0", "1", "100"] {
            let extra = format!("--quantity 75 --order-type MARKET --market-protection={value}");
            assert!(parse_place(&extra).is_ok(), "{extra}");
        }
        assert!(parse_place("--quantity 75 --order-type LIMIT --price 100").is_ok());
        for value in ["101", "-2", "2.5"] {
            let extra = format!("--quantity 75 --order-type MARKET --market-protection={value}");
            assert_eq!(
                parse_place(&extra).unwrap_err().kind(),
                clap::error::ErrorKind::ValueValidation,
                "{extra}"
            );
            let modify = format!("teji orders modify --order-id 1 --market-protection={value}");
            assert_eq!(
                Cli::try_parse_from(modify.split_whitespace())
                    .unwrap_err()
                    .kind(),
                clap::error::ErrorKind::ValueValidation,
                "{modify}"
            );
        }
    }

    #[test]
    fn order_quantities_refuse_values_kite_cannot_accept() {
        use clap::Parser;
        for extra in [
            "--order-type MARKET --quantity 0",
            "--order-type MARKET --quantity=-75",
            "--order-type MARKET --quantity 75 --disclosed-quantity=-5",
            "--order-type MARKET --quantity 75 --iceberg-quantity 0",
            "--order-type MARKET --quantity 75 --validity-ttl 0",
        ] {
            assert_eq!(
                parse_place(extra).unwrap_err().kind(),
                clap::error::ErrorKind::ValueValidation,
                "{extra}"
            );
        }
        for extra in ["--quantity 0", "--quantity=-5", "--validity-ttl 0"] {
            let args = "teji orders modify --order-id 1"
                .split_whitespace()
                .chain(extra.split_whitespace());
            assert_eq!(
                Cli::try_parse_from(args).unwrap_err().kind(),
                clap::error::ErrorKind::ValueValidation,
                "{extra}"
            );
        }
    }

    #[test]
    fn order_prices_and_tags_refuse_invalid_wire_values() {
        for value in ["NaN", "inf", "-1", "-inf"] {
            assert!(super::parse_order_price(value).is_err());
        }
        for value in ["", "with space", "a-b", "123456789012345678901"] {
            assert!(super::parse_order_tag(value).is_err());
        }
        assert_eq!(super::parse_order_price("0").unwrap(), 0.0);
        assert!(super::parse_order_tag("tag123").is_ok());
    }
}
