use crate::app_api::screener::ScreenerPreset;
use crate::tui::event::AppEvent;
use crate::tui::instruments::InstrumentStore;
use crate::tui::marketwatch;
use crate::tui::settings::PollIntervals;
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use teji_client::{
    AlertParams, AlertRhsType, AlertStatus, AlertType, Body, GttParams, OrderParams, Request,
    TejiClient, Variety,
};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

mod calculations;
#[cfg(test)]
pub mod test_models;
pub use calculations::*;
mod candles;
mod funds;
mod movers;

pub use candles::{ChartInterval, spawn_fetch_candles};
pub use funds::{Funds, fetch_funds, funds_margin_available};
pub use movers::{
    MOVERS_ROWS, Movers, MoversQuery, MoversUniverse, ScreenerRow, spawn_load_screener_presets,
    spawn_refresh_movers,
};
pub use teji_client::{
    Alert, AlertBasketItem as FetchedBasketItem, AlertHistory as AlertTrigger,
    AlertHistoryMeta as TriggerQuote, Candle, Gtt, Holding, Order, Position,
    Positions as PositionsData,
};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BookTotals {
    pub invested: f64,
    pub current: f64,
    pub pnl: f64,
    pub day_pnl: f64,
    pub prev_value: f64,
}

impl BookTotals {
    pub fn pnl_pct(&self) -> Option<f64> {
        (self.invested != 0.0).then(|| self.pnl / self.invested * 100.0)
    }

    pub fn day_pct(&self) -> Option<f64> {
        (self.prev_value > 0.0).then(|| self.day_pnl / self.prev_value * 100.0)
    }

    /// Adds a holding, or returns `false` when it has no P&L to add. Its previous
    /// value comes from its day P&L, so both count it even without a close price.
    /// One whose day change is unknown stays out of both.
    #[expect(
        clippy::cast_precision_loss,
        reason = "holding totals are display-only f64 arithmetic"
    )]
    pub fn add_holding(&mut self, row: &Holding, live_ltp: Option<f64>) -> bool {
        if !holding_has_pnl(row, live_ltp) {
            return false;
        }
        let quantity = holding_total_quantity(row) as f64;
        let value = holding_mark(row, live_ltp) * quantity;
        let day_pnl = holding_live_day_pnl(row, live_ltp);
        self.invested += row.average_price * quantity;
        self.current += value;
        self.pnl += holding_live_pnl(row, live_ltp);
        self.day_pnl += day_pnl;
        // Dhan sends neither a close nor a day change until a live price arrives.
        if row.close_price > 0.0 || row.day_change.is_some() {
            self.prev_value += value - day_pnl;
        }
        true
    }
}

#[derive(Debug, Clone)]
pub struct MarginPreview {
    pub total: f64,
    /// On Dhan this is the brokerage alone.
    pub charges: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CancelOrderTarget {
    pub parent_order_id: Option<String>,
    pub variety: String,
    pub order_id: String,
}

/// The time between the starts of two writes in a batch. Kite allows 10 a
/// second, and this leaves room for requests that arrive closer than they left.
const WRITE_SPACING: Duration = Duration::from_millis(110);

/// What happened to a batch that takes one request per row.
#[derive(Debug, PartialEq, Eq)]
pub struct BatchResult<K> {
    pub done: Vec<K>,
    /// Each row that failed, and why.
    pub failures: Vec<(K, String)>,
}

impl<K: std::fmt::Display> BatchResult<K> {
    /// Sends the writes one at a time, each at least [`WRITE_SPACING`] after the
    /// one before. A failure does not stop the rest.
    async fn of<T>(
        writes: impl IntoIterator<Item = (K, impl Future<Output = teji_client::Result<T>>)>,
    ) -> Self {
        let mut result = Self {
            done: Vec::new(),
            failures: Vec::new(),
        };
        let mut writes = writes.into_iter().peekable();
        while let Some((key, write)) = writes.next() {
            let next_write = tokio::time::Instant::now() + WRITE_SPACING;
            match write.await.map_err(api_write_err) {
                Ok(_) => result.done.push(key),
                Err(error) => result.failures.push((key, error)),
            }
            if writes.peek().is_some() {
                tokio::time::sleep_until(next_write).await;
            }
        }
        result
    }

    /// Names the rows that failed, or every row when none did.
    pub fn summary(&self, one: &str, many: &str, verb: &str) -> String {
        let done = self.done.len();
        let noun = if done == 1 { one } else { many };
        if self.failures.is_empty() {
            let keys: Vec<_> = self.done.iter().map(ToString::to_string).collect();
            return format!("{done} {noun} {verb}: {}", keys.join(", "));
        }
        let details: Vec<_> = self
            .failures
            .iter()
            .map(|(key, error)| format!("{key} ({error})"))
            .collect();
        format!(
            "{done} {noun} {verb}; {} failed: {}",
            self.failures.len(),
            details.join("; ")
        )
    }
}

/// The reply to an order write.
#[derive(Debug, PartialEq, Eq)]
pub struct OrderReply {
    pub order_id: String,
    /// Autoslice slices that failed or could not be read, as the CLI words them.
    pub slice_problems: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct AlertListSequence(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlertRequestId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderHistoryRequest {
    pub order_id: String,
    pub seq: u64,
}

/// The lower and upper limit of each instrument that has them.
pub type CircuitLimits = std::collections::HashMap<u32, (f64, f64)>;

/// The most instruments Dhan takes in one quote request.
pub const MAX_QUOTES: usize = 1000;

#[derive(Debug)]
pub enum DataEvent {
    NewerRelease(crate::app::release::Version),
    Circuits {
        tokens: Vec<u32>,
        result: Result<CircuitLimits, String>,
    },
    /// The prices in the book that follows, and when it was asked for.
    PolledPrices {
        asked_at: Instant,
        prices: Vec<(u32, f64)>,
    },
    /// A book, and when it was asked for. A poll and a refresh can overlap, so
    /// the older answer may come last.
    Refreshed {
        asked_at: Instant,
        book: Box<DataEvent>,
    },
    Positions(Result<PositionsData, String>),
    Holdings(Result<Vec<Holding>, String>),
    Marketwatch(marketwatch::Event),
    Statement(crate::tui::statement::Event),
    Greeks(crate::tui::greeks::Event),
    Company(crate::tui::company::Event),
    Orders(Result<Vec<Order>, String>),
    Margins(Result<Box<Funds>, String>),
    /// Why Dhan takes no orders from this address, or `None` if it does.
    OrderIp(Option<String>),
    Gtts(Result<Vec<Gtt>, String>),
    Alerts {
        sequence: AlertListSequence,
        result: Result<Vec<Alert>, String>,
    },
    /// Dhan did not answer, so only the alerts on this computer are here.
    LocalAlerts {
        sequence: AlertListSequence,
        local: Vec<Alert>,
        error: String,
    },
    AlertHistory {
        uuid: String,
        request: AlertRequestId,
        result: Result<Vec<AlertTrigger>, String>,
    },
    ScreenerPresets(Result<Vec<ScreenerPreset>, String>),
    Movers(Result<Box<Movers>, String>),
    Instruments(Result<Arc<InstrumentStore>, String>),
    OrderPlaced(Result<OrderReply, String>),
    OrderModified(Result<String, String>),
    PositionConverted(Result<(), String>),
    OrdersCancelled(BatchResult<String>),
    GttPlaced(Result<String, String>),
    GttModified(Result<String, String>),
    GttDeleted(Result<String, String>),
    GttsDeleted(BatchResult<i64>),
    AlertStatusSet {
        uuid: String,
        status: AlertStatus,
        confirmed: bool,
        result: Result<String, String>,
    },
    AlertCreated {
        request: AlertRequestId,
        result: Result<String, String>,
    },
    AlertModified {
        uuid: String,
        request: Option<AlertRequestId>,
        result: Result<String, String>,
    },
    AlertDeleted(Result<String, String>),
    /// How many alerts one request deleted.
    AlertsDeleted(Result<usize, String>),
    MarginPreview {
        seq: u64,
        result: Result<MarginPreview, String>,
    },
    OrderHistory {
        request: OrderHistoryRequest,
        result: Result<Vec<Order>, String>,
    },
    Candles {
        token: u32,
        interval: ChartInterval,
        result: Result<Vec<Candle>, String>,
    },
}

impl DataEvent {
    /// Whether this is a book that could not be read.
    pub fn is_failed_book(&self) -> bool {
        matches!(
            self,
            Self::Orders(Err(_))
                | Self::Positions(Err(_))
                | Self::Holdings(Err(_))
                | Self::Margins(Err(_))
                | Self::Gtts(Err(_))
        )
    }

    /// Whether this says what became of a change the user made to the account.
    pub fn is_write_result(&self) -> bool {
        matches!(
            self,
            Self::OrderPlaced(_)
                | Self::OrderModified(_)
                | Self::OrdersCancelled(_)
                | Self::PositionConverted(_)
                | Self::GttPlaced(_)
                | Self::GttModified(_)
                | Self::GttDeleted(_)
                | Self::GttsDeleted(_)
                | Self::AlertStatusSet { .. }
                | Self::AlertCreated { .. }
                | Self::AlertModified { .. }
                | Self::AlertDeleted(_)
                | Self::AlertsDeleted(_)
                | Self::Marketwatch(marketwatch::Event::Mutation { .. })
        )
    }
}

pub(crate) fn api_err(err: impl Into<anyhow::Error>) -> String {
    let err = err.into();
    let err = match err.downcast_ref::<teji_client::Error>() {
        Some(teji_client::Error::Decode { path, source }) => {
            anyhow::anyhow!("bad {path} payload: {source}")
        }
        _ => err,
    };
    let text = crate::app::errors::format_error(&err);
    crate::app::errors::transport_error_summary(&text)
        .map(str::to_string)
        .unwrap_or(text)
}

pub(crate) fn api_write_err(err: teji_client::Error) -> String {
    if crate::app::errors::write_outcome_unknown(&err) {
        let detail = crate::app::errors::format_error(&anyhow::Error::new(err));
        format!(
            "outcome unknown; check the affected order, GTT, alert, position or watchlist before retrying: {detail}"
        )
    } else {
        api_err(err)
    }
}

fn response_id(value: &Value, key: &str) -> Option<String> {
    match value.get(key)? {
        Value::String(id) if !id.trim().is_empty() => Some(id.clone()),
        Value::Number(id) if id.is_i64() || id.is_u64() => Some(id.to_string()),
        _ => None,
    }
}

pub async fn fetch_circuits(client: &TejiClient, tokens: &[u32]) -> Result<CircuitLimits, String> {
    let tokens: Vec<_> = tokens.iter().map(u32::to_string).collect();
    let tokens: Vec<_> = tokens.iter().map(String::as_str).collect();
    let data = client.quote(&tokens).raw().await.map_err(api_err)?;
    let quotes = data.as_object().ok_or("bad quote payload")?;
    Ok(quotes
        .values()
        .filter_map(|quote| {
            let token = u32::try_from(quote["instrument_token"].as_u64()?).ok()?;
            let lower = quote["lower_circuit_limit"].as_f64()?;
            let upper = quote["upper_circuit_limit"].as_f64()?;
            (lower > 0.0 && upper > 0.0).then_some((token, (lower, upper)))
        })
        .collect())
}

pub fn spawn_fetch_circuits(client: TejiClient, tx: mpsc::Sender<AppEvent>, tokens: Vec<u32>) {
    tokio::spawn(async move {
        let result = fetch_circuits(&client, &tokens).await;
        send(&tx, DataEvent::Circuits { tokens, result }).await;
    });
}

pub async fn fetch_positions(client: &TejiClient) -> Result<PositionsData, String> {
    client.positions().await.map_err(api_err)
}

pub async fn fetch_holdings(client: &TejiClient) -> Result<Vec<Holding>, String> {
    client.holdings().await.map_err(api_err)
}

pub async fn fetch_orders(client: &TejiClient) -> Result<Vec<Order>, String> {
    let mut orders = client.orders().await.map_err(api_err)?;
    orders.sort_by(|a, b| {
        crate::tui::data::order_is_open(b)
            .cmp(&crate::tui::data::order_is_open(a))
            .then_with(|| b.order_timestamp.cmp(&a.order_timestamp))
    });
    Ok(orders)
}

pub async fn fetch_gtts(client: &TejiClient) -> Result<Vec<Gtt>, String> {
    client.gtts().await.map_err(api_err)
}

pub async fn fetch_alerts(client: &TejiClient) -> Result<Vec<Alert>, String> {
    client
        .alerts(&std::collections::HashMap::new())
        .await
        .map_err(api_err)
}

pub async fn fetch_alert_history(
    client: &TejiClient,
    uuid: &str,
) -> Result<Vec<AlertTrigger>, String> {
    client.alert_history(uuid).await.map_err(api_err)
}

pub(crate) async fn send(tx: &mpsc::Sender<AppEvent>, event: DataEvent) -> bool {
    tx.send(AppEvent::Data(event)).await.is_ok()
}

/// Fetches a book and sends it after the prices in it, if it has any.
async fn send_book<T>(
    tx: &mpsc::Sender<AppEvent>,
    fetch: impl Future<Output = Result<T, String>>,
    prices: impl Fn(&T) -> Vec<(u32, f64)>,
    event: impl Fn(Result<T, String>) -> DataEvent,
) -> bool {
    let asked_at = Instant::now();
    let result = fetch.await;
    let prices = result.as_ref().map(prices).unwrap_or_default();
    let book = Box::new(event(result));
    (prices.is_empty() || send(tx, DataEvent::PolledPrices { asked_at, prices }).await)
        && send(tx, DataEvent::Refreshed { asked_at, book }).await
}

async fn refresh_orders(client: TejiClient, tx: mpsc::Sender<AppEvent>) -> bool {
    send_book(
        &tx,
        fetch_orders(&client),
        |_| Vec::new(),
        DataEvent::Orders,
    )
    .await
}

async fn refresh_gtts(client: TejiClient, tx: mpsc::Sender<AppEvent>) -> bool {
    send_book(&tx, fetch_gtts(&client), |_| Vec::new(), DataEvent::Gtts).await
}

async fn refresh_margins(client: TejiClient, tx: mpsc::Sender<AppEvent>) -> bool {
    let funds = async { fetch_funds(&client).await.map(Box::new) };
    send_book(&tx, funds, |_| Vec::new(), DataEvent::Margins).await
}

async fn refresh_positions(client: TejiClient, tx: mpsc::Sender<AppEvent>) -> bool {
    let prices = |book: &PositionsData| {
        let price = |row: &Position| (row.instrument_token, row.last_price);
        book.net.iter().map(price).collect()
    };
    send_book(&tx, fetch_positions(&client), prices, DataEvent::Positions).await
}

async fn refresh_holdings(client: TejiClient, tx: mpsc::Sender<AppEvent>) -> bool {
    let prices = |book: &Vec<Holding>| {
        let price = |row: &Holding| (row.instrument_token, row.last_price);
        book.iter().map(price).collect()
    };
    send_book(&tx, fetch_holdings(&client), prices, DataEvent::Holdings).await
}

pub fn spawn_refresh_positions(client: TejiClient, tx: mpsc::Sender<AppEvent>) -> JoinHandle<()> {
    tokio::spawn(async move {
        refresh_positions(client, tx).await;
    })
}

pub fn spawn_refresh_holdings(client: TejiClient, tx: mpsc::Sender<AppEvent>) -> JoinHandle<()> {
    tokio::spawn(async move {
        refresh_holdings(client, tx).await;
    })
}

pub fn spawn_check_order_ip(client: TejiClient, tx: mpsc::Sender<AppEvent>) {
    tokio::spawn(async move {
        let problem = match client.dhan_order_ip().await {
            Ok(ip) => ip.problem(),
            Err(err) => Some(format!(
                "could not check your static IP with Dhan: {}",
                api_err(err)
            )),
        };
        send(&tx, DataEvent::OrderIp(problem)).await;
    });
}

pub fn spawn_refresh_orders(client: TejiClient, tx: mpsc::Sender<AppEvent>) -> JoinHandle<()> {
    tokio::spawn(async move {
        refresh_orders(client, tx).await;
    })
}

pub fn spawn_refresh_margins(client: TejiClient, tx: mpsc::Sender<AppEvent>) -> JoinHandle<()> {
    tokio::spawn(async move {
        refresh_margins(client, tx).await;
    })
}

pub fn spawn_refresh_gtts(client: TejiClient, tx: mpsc::Sender<AppEvent>) {
    tokio::spawn(async move {
        refresh_gtts(client, tx).await;
    });
}

pub fn spawn_refresh_alerts(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    requests: Arc<AtomicU64>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let event = fetch_alert_snapshot(&client, &requests).await;
        send(&tx, event).await;
    })
}

async fn fetch_alert_snapshot(client: &TejiClient, requests: &AtomicU64) -> DataEvent {
    let sequence = AlertListSequence(requests.fetch_add(1, Ordering::Relaxed) + 1);
    let result = fetch_alerts(client).await;
    if let Err(error) = &result
        && client.is_dhan()
        && let Ok(local) = client
            .alerts(&std::collections::HashMap::from([(
                "local".to_owned(),
                "1".to_owned(),
            )]))
            .await
    {
        // The alerts on this computer must ring even when Dhan does not answer.
        return DataEvent::LocalAlerts {
            sequence,
            local,
            error: error.clone(),
        };
    }
    DataEvent::Alerts { sequence, result }
}

/// Records that an alert on this computer went off. The new list then tells the user.
pub fn spawn_alert_fired(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    requests: Arc<AtomicU64>,
    uuid: String,
    value: f64,
) {
    tokio::spawn(async move {
        let fired = client.call(crate::local_alerts::fired_request(&uuid, value));
        let event = match fired.raw().await {
            Ok(_) => fetch_alert_snapshot(&client, &requests).await,
            Err(err) => DataEvent::Alerts {
                sequence: AlertListSequence(requests.fetch_add(1, Ordering::Relaxed) + 1),
                result: Err(api_err(err)),
            },
        };
        send(&tx, event).await;
    });
}

pub fn spawn_alert_history(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    uuid: String,
    request: AlertRequestId,
) {
    tokio::spawn(async move {
        let result = fetch_alert_history(&client, &uuid).await;
        let event = DataEvent::AlertHistory {
            uuid,
            request,
            result,
        };
        send(&tx, event).await;
    });
}

pub fn spawn_create_alert(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    request: AlertRequestId,
    label: String,
    params: AlertParams,
) {
    tokio::spawn(async move {
        let result = client
            .create_alert(params)
            .raw()
            .await
            .map_err(api_write_err)
            .map(|_| label);
        send(&tx, DataEvent::AlertCreated { request, result }).await;
    });
}

pub fn spawn_modify_alert(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    request: AlertRequestId,
    uuid: String,
    label: String,
    params: AlertParams,
) {
    tokio::spawn(async move {
        let result = client
            .modify_alert(&uuid, params)
            .raw()
            .await
            .map_err(api_write_err)
            .map(|_| label);
        send(
            &tx,
            DataEvent::AlertModified {
                uuid,
                request: Some(request),
                result,
            },
        )
        .await;
    });
}

pub fn alert_status_request(uuid: &str, status: AlertStatus, alert_type: AlertType) -> Request {
    Request::put(format!("/alerts/{uuid}")).form([
        ("status", status.to_string()),
        ("type", alert_type.to_string()),
    ])
}

pub fn spawn_set_alert_status(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    uuid: String,
    label: String,
    status: AlertStatus,
    alert_type: AlertType,
    confirmed: bool,
) {
    tokio::spawn(async move {
        let result = client
            .call(alert_status_request(&uuid, status, alert_type))
            .raw()
            .await
            .map_err(api_write_err)
            .map(|_| label);
        send(
            &tx,
            DataEvent::AlertStatusSet {
                uuid,
                status,
                confirmed,
                result,
            },
        )
        .await;
    });
}

pub fn spawn_delete_alert(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    uuid: String,
    label: String,
) {
    tokio::spawn(async move {
        let result = match client.delete_alerts(&[&uuid]) {
            Ok(call) => call.raw().await.map_err(api_write_err).map(|_| label),
            Err(err) => Err(api_write_err(err)),
        };
        send(&tx, DataEvent::AlertDeleted(result)).await;
    });
}

/// Kite deletes every alert named in one request.
pub fn spawn_delete_alerts(client: TejiClient, tx: mpsc::Sender<AppEvent>, uuids: Vec<String>) {
    tokio::spawn(async move {
        let uuids: Vec<&str> = uuids.iter().map(String::as_str).collect();
        let result = match client.delete_alerts(&uuids) {
            Ok(call) => call.raw().await.map_err(api_write_err).map(|_| uuids.len()),
            Err(err) => Err(api_write_err(err)),
        };
        send(&tx, DataEvent::AlertsDeleted(result)).await;
    });
}

/// Dhan gives the brokerage of an order, and none of its taxes.
async fn fetch_margin(
    client: &TejiClient,
    order: serde_json::Value,
) -> Result<MarginPreview, String> {
    let request = Request::post("/margins/orders").json(serde_json::json!([order]));
    let rows = client.call(request).raw().await.map_err(api_err)?;
    let number = |key: &str| rows[0][key].as_f64().ok_or("Dhan's reply has no margin");
    Ok(MarginPreview {
        total: number("total")?,
        charges: number("brokerage")?,
    })
}

pub fn spawn_margin_preview(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    seq: u64,
    order: serde_json::Value,
) {
    tokio::spawn(async move {
        let result = fetch_margin(&client, order).await;
        send(&tx, DataEvent::MarginPreview { seq, result }).await;
    });
}

pub fn spawn_order_history(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    request: OrderHistoryRequest,
) {
    tokio::spawn(async move {
        let result = client
            .order_history(&request.order_id)
            .await
            .map_err(api_err);
        send(&tx, DataEvent::OrderHistory { request, result }).await;
    });
}

pub fn spawn_place_gtt(client: TejiClient, tx: mpsc::Sender<AppEvent>, params: GttParams) {
    tokio::spawn(async move {
        let result = client
            .place_gtt(params)
            .raw()
            .await
            .map_err(api_write_err)
            .map(|value| {
                response_id(&value, "trigger_id").unwrap_or_else(|| "unknown".to_string())
            });
        send(&tx, DataEvent::GttPlaced(result)).await;
    });
}

pub fn spawn_modify_gtt(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    trigger_id: i64,
    params: GttParams,
) {
    tokio::spawn(async move {
        let result = client
            .modify_gtt(trigger_id, params)
            .raw()
            .await
            .map_err(api_write_err)
            .map(|value| {
                response_id(&value, "trigger_id").unwrap_or_else(|| trigger_id.to_string())
            });
        send(&tx, DataEvent::GttModified(result)).await;
    });
}

pub fn spawn_delete_gtt(client: TejiClient, tx: mpsc::Sender<AppEvent>, trigger_id: i64) {
    tokio::spawn(async move {
        let result = client
            .delete_gtt(trigger_id)
            .raw()
            .await
            .map_err(api_write_err)
            .map(|value| {
                response_id(&value, "trigger_id").unwrap_or_else(|| trigger_id.to_string())
            });
        send(&tx, DataEvent::GttDeleted(result)).await;
    });
}

/// Kite deletes one GTT per request.
pub fn spawn_delete_gtts(client: TejiClient, tx: mpsc::Sender<AppEvent>, trigger_ids: Vec<i64>) {
    tokio::spawn(async move {
        let deletes = trigger_ids
            .into_iter()
            .map(|trigger_id| (trigger_id, client.delete_gtt(trigger_id).raw()));
        let result = BatchResult::of(deletes).await;
        send(&tx, DataEvent::GttsDeleted(result)).await;
    });
}

pub fn spawn_load_instruments(tx: mpsc::Sender<AppEvent>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let result = crate::instruments::latest_store().await;
        send(&tx, DataEvent::Instruments(result)).await;
    })
}

pub fn spawn_pollers(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    intervals: PollIntervals,
    alert_requests: Arc<AtomicU64>,
) -> Vec<JoinHandle<()>> {
    let mut pollers = vec![
        poll(client.clone(), tx.clone(), intervals.orders, refresh_orders),
        poll(
            client.clone(),
            tx.clone(),
            intervals.positions,
            refresh_positions,
        ),
        poll(
            client.clone(),
            tx.clone(),
            intervals.holdings,
            refresh_holdings,
        ),
        poll(
            client.clone(),
            tx.clone(),
            intervals.margins,
            refresh_margins,
        ),
        poll(client.clone(), tx.clone(), intervals.gtt, refresh_gtts),
    ];
    pollers.push(poll(client, tx, intervals.alerts, move |client, tx| {
        let requests = alert_requests.clone();
        async move { send(&tx, fetch_alert_snapshot(&client, &requests).await).await }
    }));
    pollers
}

fn poll<Fut>(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    every: Duration,
    refresh: impl Fn(TejiClient, mpsc::Sender<AppEvent>) -> Fut + Send + 'static,
) -> JoinHandle<()>
where
    Fut: Future<Output = bool> + Send + 'static,
{
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(every);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            if !refresh(client.clone(), tx.clone()).await {
                return;
            }
        }
    })
}

pub fn spawn_release_check(tx: mpsc::Sender<AppEvent>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        if let Some(version) = crate::app::release::newer().await {
            send(&tx, DataEvent::NewerRelease(version)).await;
        }
    })
}

pub fn spawn_place_order(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    variety: Variety,
    params: OrderParams,
) {
    tokio::spawn(async move {
        let result = client
            .place_order(variety, params)
            .raw()
            .await
            .map_err(api_write_err)
            .map(|value| OrderReply {
                order_id: response_id(&value, "order_id").unwrap_or_else(|| "unknown".to_string()),
                slice_problems: crate::app::render::slice_problems(&value),
            });
        send(&tx, DataEvent::OrderPlaced(result)).await;
    });
}

/// Places an order of a kind that `path` has: a super order or a US one.
pub fn spawn_place_at(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    path: &'static str,
    form: Vec<(&'static str, String)>,
) {
    tokio::spawn(async move {
        let request = Request::post(path).form(form);
        let result = client.call(request).raw().await;
        let result = result.map_err(api_write_err).map(|value| OrderReply {
            order_id: response_id(&value, "order_id").unwrap_or_else(|| "unknown".to_string()),
            slice_problems: None,
        });
        send(&tx, DataEvent::OrderPlaced(result)).await;
    });
}

/// Cancels the order at `path`.
pub fn spawn_cancel_at(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    path: String,
    order_id: String,
) {
    tokio::spawn(async move {
        let request = Request::delete(path);
        let result = BatchResult::of([(order_id, client.call(request).raw())]).await;
        send(&tx, DataEvent::OrdersCancelled(result)).await;
    });
}

/// `OrderParams` has no field for the parent of a cover order's second leg.
pub fn modify_request(
    client: &TejiClient,
    variety: Variety,
    order_id: &str,
    parent_order_id: Option<String>,
    params: OrderParams,
) -> Request {
    let request = client
        .modify_order(variety, order_id, params)
        .request()
        .clone();
    match (parent_order_id, request.body()) {
        (Some(parent), Body::Form(form)) => {
            let mut form = form.clone();
            form.push(("parent_order_id".to_string(), parent));
            request.form(form)
        }
        _ => request,
    }
}

pub fn spawn_modify_order(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    variety: Variety,
    order_id: String,
    parent_order_id: Option<String>,
    params: OrderParams,
) {
    tokio::spawn(async move {
        let request = modify_request(&client, variety, &order_id, parent_order_id, params);
        let result = client
            .call(request)
            .raw()
            .await
            .map_err(api_write_err)
            .map(|value| response_id(&value, "order_id").unwrap_or(order_id));
        send(&tx, DataEvent::OrderModified(result)).await;
    });
}

pub fn spawn_convert_position(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    form: Vec<(String, String)>,
) {
    tokio::spawn(async move {
        let result = client
            .call(Request::put("/portfolio/positions").form(form))
            .raw()
            .await
            .map_err(api_write_err)
            .map(|_| ());
        send(&tx, DataEvent::PositionConverted(result)).await;
    });
}

pub fn spawn_cancel_orders(
    client: TejiClient,
    tx: mpsc::Sender<AppEvent>,
    targets: Vec<CancelOrderTarget>,
) {
    tokio::spawn(async move {
        let cancels = targets.into_iter().map(|target| {
            let CancelOrderTarget {
                variety,
                order_id,
                parent_order_id,
            } = target;
            let request = Request::delete(format!("/orders/{variety}/{order_id}"))
                .query(parent_order_id.map(|id| ("parent_order_id", id)));
            (order_id, client.call(request).raw())
        });
        let result = BatchResult::of(cancels).await;
        send(&tx, DataEvent::OrdersCancelled(result)).await;
    });
}

#[cfg(test)]
mod tests {
    use super::test_models::{alerts_get_fixture, alerts_history_fixture, gtt_params};
    use super::{
        Alert, AlertTrigger, Arc, AtomicU64, DataEvent, Duration, PollIntervals, TejiClient,
        api_err, api_write_err, spawn_pollers,
    };
    use crate::tui::event::AppEvent;
    use httpmock::Method::{DELETE, GET, POST, PUT};
    use httpmock::{Mock, MockServer};
    use teji_client::error::ApiError;
    use teji_client::{AlertType, Error, OrderParams, Variety};

    use serde_json::{Value, json};

    use tokio::sync::mpsc;

    #[test]
    fn a_price_tick_moves_the_day_pnl_of_a_holding_without_a_close() {
        let held = |last: f64, close: f64, change: Option<f64>| {
            let mut row = crate::tui::data::test_models::holding();
            row.quantity = 100;
            row.t1_quantity = 0;
            row.collateral_quantity = 0;
            row.mtf = None;
            row.average_price = 100.0;
            row.last_price = last;
            row.close_price = close;
            row.day_change = change;
            row
        };
        for (row, live, day_pnl, day_pct) in [
            (held(101.0, 0.0, Some(1.0)), None, 100.0, Some(1.0)),
            (held(101.0, 0.0, Some(1.0)), Some(99.0), -100.0, Some(-1.0)),
            (
                held(101.0, 100.0, Some(1.0)),
                Some(99.0),
                -100.0,
                Some(-1.0),
            ),
            (held(99.0, 0.0, Some(-1.0)), Some(102.0), 200.0, Some(2.0)),
            (
                held(1000.05, 0.0, Some(0.05)),
                None,
                5.0,
                Some(5.0 / 100_000.0 * 100.0),
            ),
            // Nothing says what the previous close was.
            (held(101.0, 0.0, Some(0.0)), Some(99.0), 0.0, Some(0.0)),
            (held(101.0, 0.0, None), Some(99.0), 0.0, None),
        ] {
            let mut totals = super::BookTotals::default();
            assert!(totals.add_holding(&row, live));
            assert_eq!(
                (totals.day_pnl.to_bits(), totals.day_pct()),
                (f64::to_bits(day_pnl), day_pct),
                "{} close {} change {:?}, now {live:?}",
                row.last_price,
                row.close_price,
                row.day_change
            );
            let row_pct = crate::tui::data::holding_day_pct(&row, live);
            let known = row.close_price > 0.0 || row.day_change.is_some_and(|c| c != 0.0);
            assert_eq!(
                row_pct,
                day_pct.filter(|_| known),
                "a row agrees with its total"
            );
        }
    }

    #[test]
    fn alerts_parse_the_list_payload_including_ato() {
        let parsed: Vec<Alert> =
            serde_json::from_value(alerts_get_fixture()).expect("alerts parse");
        assert_eq!(parsed.len(), 2);

        let simple = &parsed[0];
        assert_eq!(simple.alert_type, AlertType::Simple);
        assert!(!crate::tui::data::alert_is_ato(simple));
        assert_eq!(simple.uuid, "550e8400-e29b-41d4-a716-446655440000");
        assert_eq!(simple.name, "NIFTY 50");
        assert!(crate::tui::data::alert_is_enabled(simple));
        assert_eq!(simple.disabled_reason.as_deref(), Some(""));
        assert_eq!(crate::tui::data::alert_label(simple), "INDICES:NIFTY 50");
        assert_eq!(
            crate::tui::data::alert_condition(simple),
            "Last price >= 27000"
        );
        assert_eq!(simple.alert_count, 0);

        let ato = &parsed[1];
        assert!(crate::tui::data::alert_is_ato(ato));
        assert_eq!(crate::tui::data::alert_wire_type(ato), AlertType::Ato);
        let basket = ato.basket.as_ref().expect("an ATO carries its basket");
        assert_eq!(crate::tui::data::alert_basket_len(ato), Some(1));
        assert_eq!(basket.items.len(), 1);
        let item = &basket.items[0];
        assert_eq!(item.id, Some(275_218_517));
        assert_eq!(item.exchange, "NSE");
        assert_eq!(item.tradingsymbol, "GOLDBEES");
        assert_eq!(item.instrument_token, Some(3_693_569));
        assert_eq!(item.weight, 10_000, "fetched weights are not always 1..n");
        assert_eq!(
            item.params,
            serde_json::json!({"order_type": "LIMIT", "quantity": 10000, "price": 72.22}),
            "params must survive as the exact object the service sent"
        );
        assert_eq!(crate::tui::data::alert_basket_len(simple), None);
        assert_eq!(crate::tui::data::alert_wire_type(simple), AlertType::Simple);
        assert!(!crate::tui::data::alert_is_enabled(ato));
        assert_eq!(crate::tui::data::alert_label(ato), "NSE:GOLDBEES");
        assert_eq!(crate::tui::data::alert_condition(ato), "Last price <= 71.8");
        assert_eq!(ato.alert_count, 1);

        assert_eq!(simple.created_at.to_string(), "2025-05-26 12:07:50");
        assert_eq!(ato.created_at.to_string(), "2025-02-17 08:24:10");
    }

    #[test]
    fn order_kind_identifies_autoslice_and_amo() {
        let order = |variety: &str, tags: &[&str]| {
            let mut order = crate::tui::data::test_models::order();
            order.variety = variety.into();
            order.tags = tags.iter().map(|tag| (*tag).into()).collect();
            order
        };
        assert_eq!(
            crate::tui::data::order_kind_label(&order("regular", &["autoslice:abc"])),
            "AUTOSLICE"
        );
        assert_eq!(
            crate::tui::data::order_kind_label(&order("amo", &[])),
            "AMO"
        );
    }

    #[test]
    fn alert_history_parses_the_trigger_payload() {
        let parsed: Vec<AlertTrigger> =
            serde_json::from_value(alerts_history_fixture()).expect("history parse");
        assert_eq!(parsed.len(), 1);

        let trigger = &parsed[0];
        assert_eq!(trigger.created_at.to_string(), "2025-02-17 09:16:46");
        assert_eq!(
            trigger.condition,
            "LastTradedPrice(\"INDICES:NIFTY NEXT 50\") <= 58290.35"
        );
        assert!(!crate::tui::data::trigger_placed_orders(trigger));

        let quote = crate::tui::data::trigger_quote(trigger).expect("trigger quote");
        assert_eq!(quote.last_price.to_bits(), 58288.05_f64.to_bits());
        assert_eq!(quote.net_change.to_bits(), (-1269.9_f64).to_bits());
        assert_eq!(quote.ohlc.open.to_bits(), 59221.95_f64.to_bits());
        assert_eq!(quote.ohlc.high.to_bits(), 59241.8_f64.to_bits());
        assert_eq!(quote.ohlc.low.to_bits(), 58283.7_f64.to_bits());
        assert_eq!(quote.ohlc.close.to_bits(), 59557.95_f64.to_bits());
        assert_eq!(quote.volume, 0);
    }

    #[test]
    fn an_ato_trigger_with_order_meta_parses_and_reports_its_orders() {
        let parsed: Vec<AlertTrigger> = serde_json::from_value(serde_json::json!([
            {
                "uuid": "e888ed4a-6801-406f-bdc2-002db5a8411d",
                "type": "ato",
                "meta": [
                    {
                        "instrument_token": 3_693_569,
                        "tradingsymbol": "GOLDBEES",
                        "timestamp": "2025-02-17 09:15:20",
                        "exchange": "NSE",
                        "last_quantity": 0,
                        "buy_quantity": 0,
                        "sell_quantity": 0,
                        "volume_tick": 0,
                        "average_price": 0,
                        "oi": 0,
                        "oi_day_high": 0,
                        "oi_day_low": 0,
                        "lower_circuit_limit": 0,
                        "upper_circuit_limit": 0,
                        "last_price": 71.8,
                        "net_change": -0.42,
                        "ohlc": { "open": 72.3, "high": 72.4, "low": 71.75, "close": 72.22 },
                        "volume": 4_823_910
                    }
                ],
                "condition": "LastTradedPrice(\"NSE:GOLDBEES\") <= 71.80",
                "created_at": "2025-02-17 09:15:20",
                "order_meta": { "orders": [{ "order_id": "250217000123456" }] }
            }
        ]))
        .expect("ato history parse");
        let trigger = &parsed[0];
        assert!(crate::tui::data::trigger_placed_orders(trigger));
        assert_eq!(
            (crate::tui::data::trigger_quote(trigger)
                .expect("quote")
                .last_price)
                .to_bits(),
            71.8_f64.to_bits()
        );
        assert_eq!(
            crate::tui::data::trigger_quote(trigger)
                .expect("quote")
                .volume,
            4_823_910
        );
    }

    #[test]
    fn instrument_rhs_renders_the_instrument_not_a_zero_constant() {
        let mut alert = crate::tui::data::test_models::alert();
        alert.lhs_attribute = "LastTradedPrice".into();
        alert.operator = ">=".into();
        alert.rhs_type = "instrument".into();
        alert.rhs_attribute = Some("LastTradedPrice".into());
        alert.rhs_exchange = Some("NSE".into());
        alert.rhs_tradingsymbol = Some("TCS".into());
        alert.rhs_constant = 0.0;
        assert_eq!(
            crate::tui::data::alert_condition(&alert),
            "Last price >= LastTradedPrice(\"NSE:TCS\")"
        );
    }

    #[test]
    fn list_condition_includes_lhs_attribute_label_and_exact_operator() {
        let alert = {
            let mut row = crate::tui::data::test_models::alert();
            row.lhs_attribute = "HighPrice".into();
            row.operator = ">".into();
            row.rhs_type = "constant".into();
            row.rhs_constant = 123.45;
            row
        };
        assert_eq!(
            crate::tui::data::alert_condition(&alert),
            "High price > 123.45"
        );

        let unknown = {
            let mut row = crate::tui::data::test_models::alert();
            row.lhs_attribute = "FutureAttribute".into();
            row.operator = "!=".into();
            row.rhs_type = "constant".into();
            row.rhs_constant = 5.0;
            row
        };
        assert_eq!(
            crate::tui::data::alert_condition(&unknown),
            "FutureAttribute != 5"
        );
    }

    #[test]
    fn duplicate_detection_only_rejects_an_identical_condition() {
        let existing: Vec<Alert> =
            serde_json::from_value(alerts_get_fixture()).expect("alerts parse");
        let same = crate::tui::alerts::params(
            "NIFTY 50",
            "INDICES",
            "NIFTY 50",
            crate::tui::alerts::Attribute::LastTradedPrice,
            crate::tui::alerts::Operator::GreaterThanOrEqual,
            27000.0,
            true,
        );
        assert!(
            existing
                .iter()
                .any(|a| crate::tui::data::alert_matches_params(a, &same))
        );

        let other_side = crate::tui::alerts::params(
            "NIFTY 50",
            "INDICES",
            "NIFTY 50",
            crate::tui::alerts::Attribute::LastTradedPrice,
            crate::tui::alerts::Operator::LessThanOrEqual,
            27000.0,
            true,
        );
        assert!(
            !existing
                .iter()
                .any(|a| crate::tui::data::alert_matches_params(a, &other_side))
        );

        let other_level = crate::tui::alerts::params(
            "NIFTY 50",
            "INDICES",
            "NIFTY 50",
            crate::tui::alerts::Attribute::LastTradedPrice,
            crate::tui::alerts::Operator::GreaterThanOrEqual,
            27500.0,
            true,
        );
        assert!(
            !existing
                .iter()
                .any(|a| crate::tui::data::alert_matches_params(a, &other_level))
        );

        let renamed = crate::tui::alerts::params(
            "my nifty alert",
            "INDICES",
            "NIFTY 50",
            crate::tui::alerts::Attribute::LastTradedPrice,
            crate::tui::alerts::Operator::GreaterThanOrEqual,
            27000.0,
            true,
        );
        assert!(
            existing
                .iter()
                .any(|a| crate::tui::data::alert_matches_params(a, &renamed))
        );
    }

    #[test]
    fn free_quantity_excludes_pledged_collateral() {
        let h = {
            let mut row = crate::tui::data::test_models::holding();
            row.tradingsymbol = "INFY".into();
            row.exchange = "NSE".into();
            row.instrument_token = 1;
            row.quantity = 5;
            row.t1_quantity = 2;
            row.collateral_quantity = 50;
            row.mtf = Some(crate::tui::data::test_models::mtf());
            row.average_price = 1400.0;
            row.last_price = 1600.0;
            row.close_price = 1550.0;
            row.day_change = None;
            row.discrepancy = false;
            row
        };
        assert_eq!(crate::tui::data::holding_free_quantity(&h), 7);
        assert_eq!(crate::tui::data::holding_total_quantity(&h), 57);
    }

    #[test]
    fn total_quantity_includes_nested_mtf_quantity() {
        let mut h = {
            let mut row = crate::tui::data::test_models::holding();
            row.tradingsymbol = "INFY".into();
            row.exchange = "NSE".into();
            row.instrument_token = 1;
            row.quantity = 5;
            row.t1_quantity = 2;
            row.collateral_quantity = 3;
            row.mtf = Some({
                let mut row = crate::tui::data::test_models::mtf();
                row.quantity = 11;
                row
            });
            row.average_price = 1400.0;
            row.last_price = 1600.0;
            row.close_price = 1550.0;
            row.day_change = None;
            row.discrepancy = false;
            row
        };
        assert_eq!(crate::tui::data::holding_total_quantity(&h), 21);
        assert_eq!(
            crate::tui::data::holding_live_day_pnl(&h, None).to_bits(),
            ((1600.0_f64 - 1550.0_f64) * 21.0_f64).to_bits()
        );

        assert_eq!(crate::tui::data::holding_free_quantity(&h), 7);
        h.mtf.as_mut().expect("mtf").quantity = 0;
        assert_eq!(crate::tui::data::holding_total_quantity(&h), 10);
    }

    #[test]
    fn holding_pnl_recomputes_over_pledged_quantity_like_kite_web() {
        let h = {
            let mut row = crate::tui::data::test_models::holding();
            row.tradingsymbol = "INFY".into();
            row.exchange = "NSE".into();
            row.instrument_token = 1;
            row.quantity = 10;
            row.t1_quantity = 0;
            row.collateral_quantity = 5;
            row.mtf = Some(crate::tui::data::test_models::mtf());
            row.average_price = 20.0;
            row.last_price = 100.0;
            row.close_price = 98.0;
            row.day_change = Some(2.0);
            row.discrepancy = false;
            row
        };

        assert_eq!(
            crate::tui::data::holding_live_pnl(&h, None).to_bits(),
            1_200.0_f64.to_bits()
        );
        assert_eq!(
            crate::tui::data::holding_live_day_pnl(&h, None).to_bits(),
            30.0_f64.to_bits()
        );
        assert_eq!(
            crate::tui::data::holding_live_pnl(&h, Some(101.0)).to_bits(),
            1_215.0_f64.to_bits()
        );
        assert_eq!(
            crate::tui::data::holding_live_day_pnl(&h, Some(101.0)).to_bits(),
            45.0_f64.to_bits()
        );

        let flagged = {
            let mut row = h.clone();
            row.discrepancy = true;
            row
        };
        assert!(!crate::tui::data::holding_has_pnl(&flagged, Some(101.0)));
        assert!(crate::tui::data::holding_has_pnl(&h, Some(101.0)));
        let unpriced = {
            let mut row = h.clone();
            row.last_price = 0.0;
            row
        };
        assert!(!crate::tui::data::holding_has_pnl(&unpriced, None));
        assert!(crate::tui::data::holding_has_pnl(&unpriced, Some(101.0)));

        let no_close = {
            let mut row = h.clone();
            row.close_price = 0.0;
            row
        };
        assert_eq!(
            crate::tui::data::holding_live_day_pnl(&no_close, None).to_bits(),
            (2.0_f64 * 15.0_f64).to_bits()
        );
    }

    #[test]
    fn api_err_sanitizes_secrets() {
        let err = anyhow::anyhow!(r#"request failed: {{"access_token":"SECRETVAL123"}}"#);
        let out = api_err(err);
        assert!(!out.contains("SECRETVAL123"), "access_token leaked: {out}");
        assert!(out.contains("<redacted>"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_batch_spaces_its_writes_from_start_to_start() {
        for (reply_ms, total_ms) in [(80, 110 + 110 + 80), (200, 200 * 3)] {
            let start = tokio::time::Instant::now();
            let writes = (1..=3_i64).map(|id| {
                (id, async move {
                    tokio::time::sleep(Duration::from_millis(reply_ms)).await;
                    Ok(())
                })
            });
            let result = super::BatchResult::of(writes).await;
            assert_eq!(result.done, [1, 2, 3]);
            assert_eq!(start.elapsed(), Duration::from_millis(total_ms));
        }
    }

    #[test]
    fn a_batch_summary_names_every_row_or_the_ones_that_failed() {
        let summary = |done: &[i64], failures: &[(i64, &str)]| {
            super::BatchResult {
                done: done.to_vec(),
                failures: failures
                    .iter()
                    .map(|&(key, error)| (key, error.to_string()))
                    .collect(),
            }
            .summary("GTT", "GTTs", "deleted")
        };
        assert_eq!(summary(&[7], &[]), "1 GTT deleted: 7");
        assert_eq!(summary(&[7, 8], &[]), "2 GTTs deleted: 7, 8");
        assert_eq!(
            summary(&[7], &[(8, "request timed out"), (9, "Trigger not found")]),
            "1 GTT deleted; 2 failed: 8 (request timed out); 9 (Trigger not found)"
        );
    }

    pub(super) fn connect_client(server: &MockServer) -> TejiClient {
        TejiClient::builder("key".to_string())
            .access_token(
                teji_client::AccessToken::new("token".to_string()).expect("connect credentials"),
            )
            .base_url(server.base_url())
            .build()
            .expect("connect client")
    }

    pub(super) async fn reply<'a>(
        server: &'a MockServer,
        method: httpmock::Method,
        path: &str,
        data: Value,
    ) -> Mock<'a> {
        let body = json!({ "status": "success", "data": data }).to_string();
        server
            .mock_async(|when, then| {
                when.method(method).path(path);
                then.status(200)
                    .header("content-type", "application/json")
                    .body(body);
            })
            .await
    }

    pub(super) async fn next_event(rx: &mut mpsc::Receiver<AppEvent>) -> DataEvent {
        match rx.recv().await {
            Some(AppEvent::Data(DataEvent::Refreshed { book, .. })) => *book,
            Some(AppEvent::Data(event)) => event,
            _ => panic!("the task ended without sending a data event"),
        }
    }

    pub(super) fn fixture_data(fixture: &str) -> Value {
        super::test_models::fixture(fixture, "/data")
    }

    #[tokio::test]
    async fn pollers_fetch_once_as_soon_as_they_start() {
        let server = MockServer::start_async().await;
        let mut mocks = Vec::new();
        for path in [
            "/orders",
            "/portfolio/positions",
            "/portfolio/holdings",
            "/user/margins",
            "/alerts",
        ] {
            mocks.push(reply(&server, GET, path, json!([])).await);
        }
        let hour = Duration::from_secs(3600);
        let intervals = PollIntervals {
            orders: hour,
            positions: hour,
            holdings: hour,
            margins: hour,
            gtt: hour,
            alerts: hour,
        };
        let (tx, mut rx) = mpsc::channel(16);
        let pollers = spawn_pollers(
            connect_client(&server),
            tx,
            intervals,
            Arc::new(AtomicU64::new(0)),
        );
        for _ in 0..pollers.len() {
            tokio::time::timeout(Duration::from_secs(5), rx.recv())
                .await
                .expect("each poller fetches without waiting an interval")
                .expect("event");
        }
        for poller in pollers {
            poller.abort();
        }
        for mock in mocks {
            mock.assert_calls_async(1).await;
        }
    }

    #[tokio::test]
    async fn conversion_writer_sends_form_and_reports_completion() {
        let server = MockServer::start_async().await;
        let mock = server.mock_async(|when, then| {
            when.method(httpmock::Method::PUT).path("/portfolio/positions")
                .body("exchange=NSE&tradingsymbol=INFY&transaction_type=BUY&position_type=day&quantity=1&old_product=MIS&new_product=CNC");
            then.status(200).header("content-type", "application/json")
                .body(include_str!("../../mock_responses/convert_position.json"));
        }).await;
        let form = vec![
            ("exchange".to_string(), "NSE".to_string()),
            ("tradingsymbol".to_string(), "INFY".to_string()),
            ("transaction_type".to_string(), "BUY".to_string()),
            ("position_type".to_string(), "day".to_string()),
            ("quantity".to_string(), "1".to_string()),
            ("old_product".to_string(), "MIS".to_string()),
            ("new_product".to_string(), "CNC".to_string()),
        ];
        let (tx, mut rx) = mpsc::channel(1);
        super::spawn_convert_position(connect_client(&server), tx, form);
        match next_event(&mut rx).await {
            DataEvent::PositionConverted(result) => result.unwrap(),
            _ => panic!("expected conversion completion"),
        }
        mock.assert_calls_async(1).await;
    }

    #[tokio::test]
    async fn success_without_data_is_a_payload_error() {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(GET).path("/portfolio/positions");
                then.status(200)
                    .header("content-type", "application/json")
                    .body(r#"{"status":"success"}"#);
            })
            .await;
        let (tx, mut rx) = mpsc::channel(1);

        super::spawn_refresh_positions(connect_client(&server), tx)
            .await
            .expect("positions task");

        match next_event(&mut rx).await {
            DataEvent::Positions(Err(err)) => {
                assert!(err.starts_with("bad /portfolio/positions payload"), "{err}");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_placed_order_reports_a_readable_id_or_unknown() {
        for (data, expected) in [
            (json!({ "order_id": "151220000000000" }), "151220000000000"),
            (json!({ "order_id": 123 }), "123"),
            (json!({}), "unknown"),
            (Value::Null, "unknown"),
            (json!({ "order_id": "" }), "unknown"),
            (json!({ "order_id": 1.5 }), "unknown"),
            (json!([{ "order_id": "1" }, { "order_id": "2" }]), "unknown"),
        ] {
            let server = MockServer::start_async().await;
            let regular = reply(&server, POST, "/orders/regular", data.clone()).await;
            let amo = reply(&server, POST, "/orders/amo", json!({})).await;
            let (tx, mut rx) = mpsc::channel(1);

            super::spawn_place_order(
                connect_client(&server),
                tx,
                Variety::Regular,
                OrderParams::new().tradingsymbol("INFY"),
            );

            match next_event(&mut rx).await {
                DataEvent::OrderPlaced(Ok(reply)) => assert_eq!(
                    reply,
                    super::OrderReply {
                        order_id: expected.to_string(),
                        slice_problems: None,
                    },
                    "{data}"
                ),
                other => panic!("{data}: unexpected {other:?}"),
            }
            regular.assert_calls_async(1).await;
            amo.assert_calls_async(0).await;
        }
    }

    #[tokio::test]
    async fn a_modified_order_without_an_echoed_id_reports_its_own_id() {
        let server = MockServer::start_async().await;
        let put = reply(&server, PUT, "/orders/regular/OID-7", json!({})).await;
        let (tx, mut rx) = mpsc::channel(1);

        super::spawn_modify_order(
            connect_client(&server),
            tx,
            Variety::Regular,
            "OID-7".to_string(),
            None,
            OrderParams::new().price(10.0),
        );

        match next_event(&mut rx).await {
            DataEvent::OrderModified(Ok(id)) => assert_eq!(id, "OID-7"),
            other => panic!("unexpected {other:?}"),
        }
        put.assert_calls_async(1).await;
    }

    #[tokio::test]
    async fn a_batch_of_gtts_is_deleted_one_by_one_and_failures_are_named() {
        let server = MockServer::start_async().await;
        let first = reply(
            &server,
            DELETE,
            "/gtt/triggers/11",
            json!({ "trigger_id": 11 }),
        )
        .await;
        let refused = server
            .mock_async(|when, then| {
                when.method(DELETE).path("/gtt/triggers/12");
                then.status(400).json_body(json!({
                    "status": "error",
                    "error_type": "InputException",
                    "message": "Trigger not found"
                }));
            })
            .await;
        let last = reply(
            &server,
            DELETE,
            "/gtt/triggers/13",
            json!({ "trigger_id": 13 }),
        )
        .await;
        let (tx, mut rx) = mpsc::channel(1);
        super::spawn_delete_gtts(connect_client(&server), tx, vec![11, 12, 13]);
        let DataEvent::GttsDeleted(result) = next_event(&mut rx).await else {
            panic!("a batch reports once");
        };
        assert_eq!(result.done, [11, 13]);
        let [(12, error)] = result.failures.as_slice() else {
            panic!("{:?}", result.failures);
        };
        assert!(error.contains("Trigger not found"), "{error}");
        for mock in [first, refused, last] {
            mock.assert_calls_async(1).await;
        }
    }

    #[tokio::test]
    async fn a_batch_of_alerts_is_deleted_in_one_request() {
        let server = MockServer::start_async().await;
        let delete = server
            .mock_async(|when, then| {
                when.method(DELETE)
                    .path("/alerts")
                    .query_param("uuid", "u1")
                    .query_param("uuid", "u2");
                then.status(200)
                    .header("content-type", "application/json")
                    .body(json!({ "status": "success", "data": true }).to_string());
            })
            .await;
        let (tx, mut rx) = mpsc::channel(1);
        super::spawn_delete_alerts(connect_client(&server), tx, vec!["u1".into(), "u2".into()]);
        match next_event(&mut rx).await {
            DataEvent::AlertsDeleted(Ok(count)) => assert_eq!(count, 2),
            other => panic!("unexpected {other:?}"),
        }
        delete.assert_calls_async(1).await;
    }

    #[tokio::test]
    async fn gtt_writes_report_ids_without_json_quotes() {
        for (data, expected) in [
            (json!({ "trigger_id": 123 }), "123"),
            (json!({ "trigger_id": "123" }), "123"),
            (json!({}), "unknown"),
        ] {
            let server = MockServer::start_async().await;
            let post = reply(&server, POST, "/gtt/triggers", data.clone()).await;
            let (tx, mut rx) = mpsc::channel(1);
            super::spawn_place_gtt(connect_client(&server), tx, gtt_params());
            match next_event(&mut rx).await {
                DataEvent::GttPlaced(Ok(id)) => assert_eq!(id, expected, "{data}"),
                other => panic!("{data}: unexpected {other:?}"),
            }
            post.assert_calls_async(1).await;
        }

        for (data, expected) in [(json!({}), "42"), (json!({ "trigger_id": "77" }), "77")] {
            let server = MockServer::start_async().await;
            let put = reply(&server, PUT, "/gtt/triggers/42", data.clone()).await;
            let delete = reply(&server, DELETE, "/gtt/triggers/42", data.clone()).await;
            let (tx, mut rx) = mpsc::channel(2);
            super::spawn_modify_gtt(connect_client(&server), tx.clone(), 42, gtt_params());
            match next_event(&mut rx).await {
                DataEvent::GttModified(Ok(id)) => assert_eq!(id, expected, "{data}"),
                other => panic!("{data}: unexpected {other:?}"),
            }
            super::spawn_delete_gtt(connect_client(&server), tx, 42);
            match next_event(&mut rx).await {
                DataEvent::GttDeleted(Ok(id)) => assert_eq!(id, expected, "{data}"),
                other => panic!("{data}: unexpected {other:?}"),
            }
            put.assert_calls_async(1).await;
            delete.assert_calls_async(1).await;
        }
    }

    #[tokio::test]
    async fn the_margin_preview_requires_both_totals() {
        let cases = [
            (
                json!([{ "total": 1498, "brokerage": 1.5 }]),
                Ok((1498.0, 1.5)),
            ),
            (json!([{ "total": 0, "brokerage": 0 }]), Ok((0.0, 0.0))),
            (json!([{ "total": 1 }]), Err("Dhan's reply has no margin")),
            (
                json!([{ "brokerage": 1 }]),
                Err("Dhan's reply has no margin"),
            ),
            (
                json!([{ "total": "1", "brokerage": 1 }]),
                Err("Dhan's reply has no margin"),
            ),
            (json!([]), Err("Dhan's reply has no margin")),
        ];
        for (seq, (data, expected)) in (1u64..).zip(cases) {
            let server = MockServer::start_async().await;
            let post = reply(&server, POST, "/margins/orders", data.clone()).await;
            let (tx, mut rx) = mpsc::channel(1);

            super::spawn_margin_preview(
                connect_client(&server),
                tx,
                seq,
                json!({"exchange":"NSE","tradingsymbol":"INFY","transaction_type":"BUY","variety":"regular","product":"CNC","order_type":"LIMIT","quantity":1}),
            );

            let DataEvent::MarginPreview { seq: got, result } = next_event(&mut rx).await else {
                panic!("{data}: not a margin preview");
            };
            assert_eq!(got, seq);
            match (result, expected) {
                (Ok(preview), Ok((total, charges))) => {
                    assert_eq!((preview.total, preview.charges), (total, charges), "{data}");
                }
                (Err(err), Err(prefix)) => assert!(err.starts_with(prefix), "{data}: {err}"),
                (result, _) => panic!("{data}: unexpected {result:?}"),
            }
            post.assert_calls_async(1).await;
        }
    }

    #[tokio::test]
    async fn an_order_reports_its_failed_autoslice_slices() {
        let server = MockServer::start_async().await;
        let regular = server.mock(|when, then| {
            when.method(POST)
                .path("/orders/regular")
                .form_urlencoded_tuple("autoslice", "true");
            then.status(200)
                .header("content-type", "application/json")
                .body(include_str!("../../mock_responses/autoslice_response.json"));
        });
        let (tx, mut rx) = mpsc::channel(1);

        super::spawn_place_order(
            connect_client(&server),
            tx,
            Variety::Regular,
            OrderParams::new().autoslice(true),
        );

        match next_event(&mut rx).await {
            DataEvent::OrderPlaced(Ok(reply)) => assert_eq!(
                reply,
                super::OrderReply {
                    order_id: "1914227164488687616".to_string(),
                    slice_problems: Some(
                        "1 of 5 slices failed; Slice 4 failed: Insufficient funds. Required margin is 228365.92 but available margin is 228358.50. (MarginException)"
                            .to_string()
                    ),
                }
            ),
            other => panic!("unexpected {other:?}"),
        }
        regular.assert_calls(1);
    }

    #[test]
    fn a_kite_5xx_leaves_a_write_unknown_and_a_4xx_rejects_it() {
        use teji_client::error::ErrorKind;
        let api = |kind, status, message| Error::Api(ApiError::new(kind, message, status, None));
        assert_eq!(
            api_write_err(api(ErrorKind::Network, 503, "Couldn't reach the OMS.")),
            "outcome unknown; check the affected order, GTT, alert, position or watchlist before retrying: \
             Dhan API error NetworkException (HTTP 503): Couldn't reach the OMS."
        );
        assert_eq!(
            api_write_err(api(ErrorKind::Network, 429, "Too many requests")),
            "Dhan API error NetworkException (HTTP 429): Too many requests"
        );
    }
}

#[cfg(test)]
mod fixtures;
