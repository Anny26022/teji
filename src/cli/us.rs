//! Commands for US stocks.

use super::{ConfirmArgs, parse_order_price, parse_order_tag};
use clap::{Args, Subcommand};

#[derive(Subcommand, Debug)]
pub enum UsCommands {
    /// Find a US stock by its symbol or name.
    #[command(after_long_help = "Example:\n  teji us search apple")]
    Search {
        #[arg(required = true)]
        words: Vec<String>,
        /// Number of stocks to show.
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Live prices. Needs Dhan's ₹499 data plan.
    #[command(
        after_long_help = "Examples:\n  teji us price AAPL MSFT\n  teji us price AAPL --watch"
    )]
    Price {
        #[arg(required = true, value_name = "SYMBOL")]
        symbols: Vec<String>,
        /// Keep printing changes until interrupted. JSON uses one line for each.
        #[arg(long)]
        watch: bool,
    },
    /// Whether the US market is open.
    Status,
    /// Dollars in your US account.
    Funds,
    /// Your US shares and what they gained.
    Holdings,
    /// Today's US orders.
    Orders {
        /// Show one order only.
        order_id: Option<String>,
    },
    /// Trades in US stocks, with their charges.
    Trades {
        /// Only the trades in one stock.
        symbol: Option<String>,
    },
    /// The dollars an order needs, and its charges.
    #[command(
        after_long_help = "Example:\n  teji us cost AAPL --quantity 0.5 --price 280\n\nDhan needs a price, also for a market order. Give the current one."
    )]
    Cost {
        symbol: String,
        #[arg(long, value_parser = parse_shares)]
        quantity: f64,
        #[arg(long, value_name = "DOLLARS", value_parser = parse_order_price)]
        price: f64,
        /// Ask about a sale.
        #[arg(long)]
        sell: bool,
    },
    /// Buy a number of shares or an amount in dollars. Dry-runs unless --confirm is provided.
    #[command(
        after_long_help = "Examples:\n  teji us buy AAPL --amount 50\n  teji us buy AAPL --quantity 0.5 --price 280\n  teji us buy AAPL --quantity 1 --trigger-price 300\n\nWithout a price it is a market order. With --trigger-price it is a stop order, which waits until the stock reaches that price."
    )]
    Buy(UsOrderArgs),
    /// Sell a number of shares or an amount in dollars. Dry-runs unless --confirm is provided.
    #[command(
        after_long_help = "Examples:\n  teji us sell AAPL --quantity 0.5\n  teji us sell AAPL --quantity 1 --trigger-price 250 --price 249\n\nWithout a price it is a market order. With --trigger-price it is a stop order, which waits until the stock reaches that price."
    )]
    Sell(UsOrderArgs),
    /// Change the shares or the price of a waiting order. Dry-runs unless --confirm is provided.
    #[command(
        group = clap::ArgGroup::new("changes").required(true).multiple(true).args(["quantity", "price"]),
        after_long_help = "Example:\n  teji us modify 1226111300123 --price 279.5"
    )]
    Modify {
        order_id: String,
        /// Shares in the whole order.
        #[arg(long, value_parser = parse_shares)]
        quantity: Option<f64>,
        #[arg(long, value_name = "DOLLARS", value_parser = parse_order_price)]
        price: Option<f64>,
        #[command(flatten)]
        confirm: ConfirmArgs,
    },
    /// Cancel a waiting order. Dry-runs unless --confirm is provided.
    Cancel {
        order_id: String,
        #[command(flatten)]
        confirm: ConfirmArgs,
    },
}

#[derive(Args, Debug)]
#[command(group = clap::ArgGroup::new("size").required(true).args(["quantity", "amount"]))]
pub struct UsOrderArgs {
    /// Symbol, such as AAPL.
    pub symbol: String,
    /// Shares. Some stocks can be traded in parts, such as 0.5.
    #[arg(long, value_parser = parse_shares)]
    pub quantity: Option<f64>,
    /// Dollars to trade instead of a number of shares.
    #[arg(long, value_name = "DOLLARS", value_parser = parse_shares, conflicts_with_all = ["price", "trigger_price"])]
    pub amount: Option<f64>,
    /// The worst price to accept.
    #[arg(long, value_name = "DOLLARS", value_parser = parse_order_price)]
    pub price: Option<f64>,
    /// The price that sends the order.
    #[arg(long, value_name = "DOLLARS", value_parser = parse_order_price)]
    pub trigger_price: Option<f64>,
    /// Mark it as an order for after the market closes.
    #[arg(long)]
    pub after_market: bool,
    /// Optional alphanumeric order tag, max 20 characters.
    #[arg(long, value_parser = parse_order_tag)]
    pub tag: Option<String>,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

fn parse_shares(raw: &str) -> Result<f64, String> {
    parse_order_price(raw)
        .ok()
        .filter(|number| *number > 0.0)
        .ok_or_else(|| "expected a number above zero".into())
}
