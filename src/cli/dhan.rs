//! Commands for what Dhan has and Kite does not.

use super::{
    ConfirmArgs, EXCHANGES, JsonArrayInput, PRODUCTS, TRANSACTION_TYPES, parse_alert_value,
    parse_day, parse_order_price, parse_order_quantity, parse_order_tag,
};
use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::{Args, Subcommand, ValueEnum};

#[derive(Subcommand, Debug)]
pub enum SuperCommands {
    /// Super orders with their exits.
    #[command(alias = "ls")]
    List,
    /// Place an entry with a target and a stop loss. Dry-runs unless --confirm is provided.
    #[command(
        after_long_help = "Example:\n  teji super place --exchange NSE --tradingsymbol INFY --transaction-type BUY --quantity 1 --product CNC --price 1500 --target 1560 --stop-loss 1470 --trail 5\n\nWithout --price the entry is a market order. Dhan places the exits when the entry trades, and cancels one when the other trades."
    )]
    Place(SuperPlaceArgs),
    /// Change a super order. Dry-runs unless --confirm is provided.
    #[command(
        group = clap::ArgGroup::new("changes").required(true).multiple(true).args(["quantity", "price", "target", "stop_loss", "trail"]),
        after_long_help = "Examples:\n  teji super modify 112111182198 --price 1495\n  teji super modify 112111182198 --stop-loss 1480 --trail 0\n\nWhile the entry waits, everything can change. After it trades, Dhan changes one exit at a time: --target, or --stop-loss with --trail. A trail of 0 stops trailing."
    )]
    Modify(SuperModifyArgs),
    /// Cancel one leg of a super order. Dry-runs unless --confirm is provided.
    #[command(
        after_long_help = "Examples:\n  teji super cancel 112111182198\n  teji super cancel 112111182198 --leg target\n\nCancelling the entry cancels the whole order. A cancelled target or stop loss cannot be added again."
    )]
    Cancel {
        order_id: String,
        #[arg(long, value_enum, default_value_t = SuperLeg::Entry)]
        leg: SuperLeg,
        #[command(flatten)]
        confirm: ConfirmArgs,
    },
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuperLeg {
    Entry,
    Target,
    Stoploss,
}

impl SuperLeg {
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Entry => "entry",
            Self::Target => "target",
            Self::Stoploss => "stoploss",
        }
    }
}

#[derive(Args, Debug)]
pub struct SuperPlaceArgs {
    #[arg(long, ignore_case = true, value_parser = PossibleValuesParser::new(EXCHANGES).map(|value| value.to_ascii_uppercase()))]
    pub exchange: String,
    #[arg(long)]
    pub tradingsymbol: String,
    #[arg(long, ignore_case = true, value_parser = PossibleValuesParser::new(TRANSACTION_TYPES).map(|value| value.to_ascii_uppercase()))]
    pub transaction_type: String,
    #[arg(long, value_parser = parse_order_quantity)]
    pub quantity: i64,
    #[arg(long, ignore_case = true, value_parser = PossibleValuesParser::new(PRODUCTS).map(|value| value.to_ascii_uppercase()))]
    pub product: String,
    /// Limit price of the entry. Omit it for a market entry.
    #[arg(long, value_parser = parse_order_price)]
    pub price: Option<f64>,
    /// Price to take the profit at.
    #[arg(long, value_parser = parse_order_price)]
    pub target: f64,
    /// Price that triggers the stop loss.
    #[arg(long, value_parser = parse_order_price)]
    pub stop_loss: f64,
    /// How far the price must move for the stop loss to follow it.
    #[arg(long, value_parser = parse_order_price)]
    pub trail: Option<f64>,
    /// Optional alphanumeric order tag, max 20 characters.
    #[arg(long, value_parser = parse_order_tag)]
    pub tag: Option<String>,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

#[derive(Args, Debug)]
pub struct SuperModifyArgs {
    pub order_id: String,
    #[arg(long, value_parser = parse_order_quantity)]
    pub quantity: Option<i64>,
    /// New limit price of the entry.
    #[arg(long, value_parser = parse_order_price)]
    pub price: Option<f64>,
    #[arg(long, value_parser = parse_order_price)]
    pub target: Option<f64>,
    #[arg(long, value_parser = parse_order_price)]
    pub stop_loss: Option<f64>,
    /// New trailing jump. 0 stops trailing.
    #[arg(long, value_parser = parse_order_price)]
    pub trail: Option<f64>,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

#[derive(Args, Debug)]
pub struct OrderBasketArgs {
    #[command(flatten)]
    pub input: JsonArrayInput,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

/// One or more orders that Dhan places when a condition is met.
#[derive(Args, Debug)]
pub struct AlertOrderArgs {
    #[arg(long)]
    pub name: String,
    /// Share or index to watch, in EXCHANGE:SYMBOL form.
    #[arg(long, value_name = "EXCHANGE:SYMBOL")]
    pub lhs: String,
    /// Watch an indicator instead of the last price.
    #[arg(long, ignore_case = true, value_parser = PossibleValuesParser::new(teji_client::dhan::INDICATORS).map(|value| value.to_ascii_uppercase()))]
    pub indicator: Option<String>,
    /// Comparison. Quote a sign to prevent shell redirection.
    #[arg(long, value_parser = ["<=", ">=", "<", ">", "==", "!=", "crosses-above", "crosses-below", "crosses"])]
    pub operator: String,
    /// Price or number to compare with.
    #[arg(long, value_parser = parse_alert_value, allow_hyphen_values = true)]
    pub value: Option<f64>,
    /// Indicator to compare --indicator with.
    #[arg(long, requires = "indicator", ignore_case = true, value_parser = PossibleValuesParser::new(teji_client::dhan::INDICATORS).map(|value| value.to_ascii_uppercase()))]
    pub than: Option<String>,
    /// Compare --indicator with the closing price.
    #[arg(long, requires = "indicator")]
    pub than_close: bool,
    /// Candles that the indicator is worked out from.
    #[arg(long, default_value = "day", value_parser = ["day", "minute", "5minute", "15minute"])]
    pub timeframe: String,
    /// Last day it can trigger, YYYY-MM-DD. A year from now if omitted.
    #[arg(long)]
    pub expires: Option<String>,
    #[command(flatten)]
    pub input: JsonArrayInput,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum KillSwitchState {
    On,
    Off,
}

#[derive(Subcommand, Debug)]
pub enum PnlExitCommands {
    /// Whether an exit is set for today.
    Status,
    /// Close positions at a day's profit or loss. Dry-runs unless --confirm is provided.
    #[command(
        group = clap::ArgGroup::new("products").required(true).multiple(true).args(["intraday", "delivery"]),
        after_long_help = "Example:\n  teji pnl-exit set --profit 5000 --loss 2000 --intraday\n\nDhan does this on its own servers, so it works with teji closed. It ends with the trading day."
    )]
    Set {
        /// Day's profit in rupees to close at.
        #[arg(long, value_parser = parse_order_price)]
        profit: f64,
        /// Day's loss in rupees to close at.
        #[arg(long, value_parser = parse_order_price)]
        loss: f64,
        /// Close intraday positions.
        #[arg(long)]
        intraday: bool,
        /// Close delivery positions.
        #[arg(long)]
        delivery: bool,
        /// Then stop all trading for the day.
        #[arg(long)]
        kill_switch: bool,
        #[command(flatten)]
        confirm: ConfirmArgs,
    },
    /// Remove today's exit. Dry-runs unless --confirm is provided.
    Off {
        #[command(flatten)]
        confirm: ConfirmArgs,
    },
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoversRanking {
    Gainers,
    Losers,
    Volume,
    /// Open interest rose most. Futures and options only.
    OiGainers,
    /// Open interest fell most. Futures and options only.
    OiLosers,
    /// Most open interest. Options only.
    HighestOi,
}

impl MoversRanking {
    /// The ranking of `kind`, or `None` when Dhan does not rank it that way.
    #[must_use]
    pub fn preset(self, kind: &str) -> Option<String> {
        let shares = kind == "shares";
        Some(match self {
            Self::Gainers if shares => "top_gainers".into(),
            Self::Losers if shares => "top_losers".into(),
            Self::Volume if shares => "top_volume".into(),
            Self::Gainers | Self::Losers => return None,
            _ if shares => return None,
            Self::HighestOi if kind.ends_with("futures") => return None,
            Self::Volume => format!("{}_volume", kind.replace('-', "_")),
            Self::OiGainers => format!("{}_oi_gainers", kind.replace('-', "_")),
            Self::OiLosers => format!("{}_oi_losers", kind.replace('-', "_")),
            Self::HighestOi => format!("{}_highest_oi", kind.replace('-', "_")),
        })
    }
}

/// The lists of shares, and Dhan's name for each.
const LISTS: [(&str, &str); 33] = [
    ("fno", "FNO_STOCKS"),
    ("all", "ALL"),
    ("nifty50", "NIFTY_50"),
    ("nifty100", "NIFTY_100"),
    ("nifty200", "NIFTY_200"),
    ("nifty500", "NIFTY_500"),
    ("next50", "NIFTY_NEXT_50"),
    ("midcap", "NIFTY_MIDCAP"),
    ("midcap50", "NIFTY_MIDCAP_50"),
    ("midcap100", "NIFTY_MIDCAP_100"),
    ("midcap150", "NIFTY_MIDCAP_150"),
    ("smallcap50", "NIFTY_SMALLCAP_50"),
    ("smallcap100", "NIFTY_SMALLCAP_100"),
    ("smallcap250", "NIFTY_SMALLCAP_250"),
    ("microcap250", "NIFTY_MICROCAP_250"),
    ("bank", "NIFTY_BANK"),
    ("private-bank", "NIFTY_PRIVATE_BANK"),
    ("psu-bank", "NIFTY_PSU_BANK"),
    ("finance", "FINNIFTY"),
    ("auto", "NIFTY_AUTO"),
    ("consumption", "NIFTY_CONSUMPTION"),
    ("energy", "NIFTY_ENERGY"),
    ("fmcg", "NIFTY_FMCG"),
    ("infra", "NIFTY_INFRA"),
    ("it", "NIFTY_IT"),
    ("media", "NIFTY_MEDIA"),
    ("metal", "NIFTY_METAL"),
    ("mnc", "NIFTY_MNC"),
    ("pharma", "NIFTY_PHARMA"),
    ("realty", "NIFTY_REALTY"),
    ("services", "NIFTY_SERVICES_SECTOR"),
    ("india-vix", "INDIA_VIX"),
    ("gift-nifty", "GIFT_NIFTY"),
];

fn parse_list(text: &str) -> Result<&'static str, String> {
    LISTS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(text))
        .map(|(_, word)| *word)
        .ok_or_else(|| {
            let names: Vec<&str> = LISTS.iter().map(|(name, _)| *name).collect();
            format!("choose one of {}", names.join(", "))
        })
}

#[derive(Args, Debug)]
pub struct MoversArgs {
    #[arg(value_enum, default_value_t = MoversRanking::Gainers)]
    pub ranking: MoversRanking,
    /// What to rank. All but shares need Dhan's ₹999 data plan.
    #[arg(long = "of", default_value = "shares", value_parser = [
        "shares", "index-options", "stock-options", "commodity-options",
        "index-futures", "stock-futures", "commodity-futures",
    ])]
    pub kind: String,
    /// Shares to rank, such as fno, all, nifty50, midcap150, bank or it. All but fno need
    /// Dhan's ₹999 data plan, and volume has only fno.
    #[arg(long, default_value = "fno", value_parser = parse_list)]
    pub list: &'static str,
    /// Expiry of the futures or options, as YYYY-MM-DD. The next one if left out.
    #[arg(long, value_name = "DATE")]
    pub expiry: Option<String>,
    #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u8).range(1..=100))]
    pub limit: u8,
}

const CATEGORIES: [&str; 19] = [
    "all",
    "companies",
    "equity-markets",
    "debt-markets",
    "ipo",
    "global",
    "indian-economy",
    "global-economy",
    "currency",
    "commodities",
    "cryptocurrencies",
    "government-policy-and-regulation",
    "infrastructure",
    "international-trade",
    "investment-ideas",
    "real-estate",
    "startups",
    "technology",
    "mutual-funds",
];

#[derive(Args, Debug)]
pub struct NewsArgs {
    /// Only news of this share, in EXCHANGE:SYMBOL form.
    #[arg(value_name = "EXCHANGE:SYMBOL", conflicts_with = "mine")]
    pub instrument: Option<String>,
    #[arg(long, default_value = "all", hide_possible_values = true, value_parser = PossibleValuesParser::new(CATEGORIES))]
    pub category: String,
    /// Only news of the shares you hold, or watch in Dhan's app.
    #[arg(long, value_parser = ["portfolio", "watchlist"])]
    pub mine: Option<String>,
    #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u8).range(1..=50))]
    pub limit: u8,
}

/// Which expired contracts to read.
#[derive(Args, Debug)]
pub struct ExpiredArgs {
    /// Contract name, for example NIFTY, SENSEX or RELIANCE.
    pub underlying: String,
    /// Weekly or monthly contracts. Without this: week for NIFTY and SENSEX, month for the rest.
    #[arg(long, value_parser = ["week", "month"])]
    pub expiry: Option<String>,
    /// 1 is the nearest expiry on that day, 2 the next and 3 the one after.
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..=3))]
    pub nth: u8,
}

#[derive(Args, Debug)]
pub struct ExpiredDayArgs {
    #[command(flatten)]
    pub series: ExpiredArgs,
    /// The day, as yyyy-mm-dd.
    #[arg(long, value_name = "DATE", value_parser = parse_day)]
    pub date: String,
    /// A call, a put, or both together.
    #[arg(long, default_value = "straddle", value_parser = ["straddle", "ce", "pe"])]
    pub option: String,
    /// Strikes above the money, or below it when negative. Dhan keeps 10 for an index's nearest expiry and 3 for the rest.
    #[arg(long, default_value_t = 0, allow_hyphen_values = true, value_parser = clap::value_parser!(i32).range(-10..=10))]
    pub strike: i32,
    /// Candle size in minutes.
    #[arg(long, default_value = "1", value_parser = ["1", "5", "15", "60"])]
    pub interval: String,
}

#[derive(Args, Debug)]
pub struct BacktestArgs {
    #[command(flatten)]
    pub series: ExpiredArgs,
    /// First day, as yyyy-mm-dd.
    #[arg(long, value_name = "DATE", value_parser = parse_day)]
    pub from: String,
    /// Last day, as yyyy-mm-dd. Yesterday when left out.
    #[arg(long, value_name = "DATE", value_parser = parse_day)]
    pub to: Option<String>,
    /// Sell or buy both options.
    #[arg(long, default_value = "sell", value_parser = ["sell", "buy"])]
    pub side: String,
    /// Strikes from the money for each option. 0 is a straddle, more is a strangle.
    #[arg(long, default_value_t = 0, value_parser = clap::value_parser!(i32).range(0..=10))]
    pub away: i32,
    /// When to open, as hh:mm.
    #[arg(long, default_value = "09:20", value_parser = parse_minute)]
    pub entry: u32,
    /// When to close, as hh:mm.
    #[arg(long, default_value = "15:15", value_parser = parse_minute)]
    pub exit: u32,
    /// Close when the loss reaches this percentage of the opening price.
    #[arg(long, value_name = "PERCENT", value_parser = parse_order_price)]
    pub stop: Option<f64>,
    /// Close when the profit reaches this percentage of the opening price.
    #[arg(long, value_name = "PERCENT", value_parser = parse_order_price)]
    pub target: Option<f64>,
}

/// The minute of the day in `hh:mm`.
pub(crate) fn parse_minute(text: &str) -> Result<u32, String> {
    text.split_once(':')
        .filter(|(hour, minute)| hour.len() == 2 && minute.len() == 2)
        .and_then(|(hour, minute)| Some((hour.parse::<u32>().ok()?, minute.parse::<u32>().ok()?)))
        .filter(|(hour, minute)| *hour < 24 && *minute < 60)
        .map(|(hour, minute)| hour * 60 + minute)
        .ok_or_else(|| "expected a time like 09:20".into())
}
