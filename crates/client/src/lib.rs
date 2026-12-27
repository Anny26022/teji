#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

mod alerts;
mod call;
mod client;
/// Dhan's API behind this crate's Kite-shaped calls.
pub mod dhan;
mod enums;
/// Error types and the secret-key redaction helpers.
pub mod error;
mod gtt;
mod historical;
mod http;
mod market;
mod orders;
mod portfolio;
mod request;
mod secret;
/// WebSocket ticker.
pub mod ticker;
mod time;
mod user;

pub use call::Call;
pub use client::{DEFAULT_BASE_URL, TejiClient, TejiClientBuilder};
pub use enums::{Exchange, OrderType, Product, TransactionType, Validity, Variety};
pub use error::{Error, Result};
pub use orders::{Order, OrderChild, OrderChildError, OrderParams, OrderResponse, Trade};
pub use request::{Body, RawResponse, Request};
pub use secret::AccessToken;
pub use ticker::{
    CloseReason, DEFAULT_TICKER_URL, Mode, Tick, TickerBuilder, TickerEvent, TickerEvents,
    TickerHandle, parse_binary,
};

pub use alerts::{
    Alert, AlertBasket, AlertBasketItem, AlertHistory, AlertHistoryMeta, AlertOhlc, AlertOperator,
    AlertParams, AlertRhsType, AlertStatus, AlertType, BasketCreate, BasketGtt, BasketItemParams,
    BasketModify, BasketOperation, BasketOrderParams, BasketWrite,
};
pub use gtt::{
    Gtt, GttCondition, GttMeta, GttOrder, GttOrderResult, GttParams, GttResponse, GttResult,
    GttTrigger, GttTriggerParams,
};
pub use historical::Candle;
pub use market::{Depth, DepthItem, Ohlc, Quote, QuoteLtp, QuoteOhlc};
pub use portfolio::{
    ConvertPositionParams, Holding, HoldingSummary, MtfHolding, Position, PositionType, Positions,
};
pub use user::{AllMargins, AvailableMargins, Margins, UsedMargins, UserMeta, UserProfile};
