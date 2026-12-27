//! Turns Kite's order requests into Dhan's, and is the only sender of them.
//!
//! Every request here passes the same checks before it leaves: the user has turned
//! trading on, Dhan accepts orders from this address, and the order is one Dhan can
//! take. Nothing is ever sent twice. A new order carries a reference of ours, so when
//! its answer is lost it is looked up in the order book.

mod extras;
mod us;
pub use extras::INDICATORS;
pub(super) use extras::{
    conditional_alerts, conditional_history, kill_switch_state, pnl_exit_state, super_orders,
};

use super::{Names, Row, Rows, client_id, dhan_segment, exchange, get, instruments, read_order};
use crate::client::{build_url_with, path_segment};
use crate::error::ApiError;
use crate::{Body, Error, Request, Result, TejiClient};
use http::Method;
use serde_json::{Map, Value, json};
use std::collections::VecDeque;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;
use tokio::time::Instant;

/// Whether the user lets this client send orders. It is asked before every one, so
/// turning trading off also stops a program that is already running.
#[derive(Clone)]
pub struct TradingSwitch(Arc<dyn Fn() -> bool + Send + Sync>);

impl TradingSwitch {
    /// Wraps the function that reads the switch.
    pub fn new(is_on: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self(Arc::new(is_on))
    }

    pub(crate) fn is_on(&self) -> bool {
        (self.0)()
    }
}

/// What the order sender remembers between orders.
#[derive(Default)]
pub(crate) struct Sender {
    /// Until when the last static IP check counts.
    ip_checked: Mutex<Option<Instant>>,
    /// When each order of the last hour was sent.
    sent: Mutex<VecDeque<Instant>>,
}

/// How long one static IP check counts.
const IP_CHECK_LASTS: Duration = Duration::from_secs(60);

/// Dhan's published order limits. Its pages disagree, so these are the lowest.
const LIMITS: [(usize, Duration); 3] = [
    (10, Duration::from_secs(1)),
    (250, Duration::from_secs(60)),
    (1_000, Duration::from_secs(3_600)),
];

/// When to look for an order whose answer was lost.
const LOOKUPS: [Duration; 3] = if cfg!(test) {
    [Duration::from_millis(10); 3]
} else {
    [
        Duration::from_secs(1),
        Duration::from_secs(2),
        Duration::from_secs(4),
    ]
};

fn refused(why: impl Into<String>) -> Error {
    Error::Refused(why.into())
}

/// The order requests that have a Dhan counterpart.
#[derive(Debug, Clone, Copy)]
pub(super) enum Plan<'a> {
    Place { variety: &'a str },
    Modify { id: &'a str },
    Cancel { id: &'a str },
    Convert,
    ExitAll,
    PlaceForever,
    ModifyForever { id: &'a str },
    CancelForever { id: &'a str },
    PlaceSuper,
    ModifySuper { id: &'a str },
    CancelSuper { id: &'a str, leg: &'a str },
    Basket,
    PlaceConditional,
    ModifyConditional { id: &'a str },
    CancelConditional { id: &'a str },
    SetStaticIp,
    KillSwitch,
    SetPnlExit,
    StopPnlExit,
    PlaceUs,
    ModifyUs { id: &'a str },
    CancelUs { id: &'a str },
}

pub(super) fn plan(request: &Request) -> Option<Plan<'_>> {
    let path = request.path().split('?').next().unwrap_or_default();
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    Some(match (request.method().as_str(), &parts[..]) {
        ("POST", ["orders", variety]) => Plan::Place { variety },
        ("PUT", ["orders", _, id]) => Plan::Modify { id },
        ("DELETE", ["orders", _, id]) => Plan::Cancel { id },
        ("PUT", ["portfolio", "positions"]) => Plan::Convert,
        ("DELETE", ["portfolio", "positions"]) => Plan::ExitAll,
        ("POST", ["gtt", "triggers"]) => Plan::PlaceForever,
        ("PUT", ["gtt", "triggers", id]) => Plan::ModifyForever { id },
        ("DELETE", ["gtt", "triggers", id]) => Plan::CancelForever { id },
        ("POST", ["super", "orders"]) => Plan::PlaceSuper,
        ("PUT", ["super", "orders", id]) => Plan::ModifySuper { id },
        ("DELETE", ["super", "orders", id, leg]) => Plan::CancelSuper { id, leg },
        ("POST", ["basket", "orders"]) => Plan::Basket,
        ("POST", ["alerts"]) if carries_orders(request) => Plan::PlaceConditional,
        ("PUT", ["alerts", id]) if is_conditional(id) => Plan::ModifyConditional { id },
        ("DELETE", ["alerts"]) => match request.query_pairs() {
            [(_, id)] if is_conditional(id) => Plan::CancelConditional { id },
            _ => return None,
        },
        ("POST", ["static-ip"]) => Plan::SetStaticIp,
        ("POST", ["killswitch"]) => Plan::KillSwitch,
        ("POST", ["pnl-exit"]) => Plan::SetPnlExit,
        ("DELETE", ["pnl-exit"]) => Plan::StopPnlExit,
        ("POST", ["us", "orders"]) => Plan::PlaceUs,
        ("PUT", ["us", "orders", id]) => Plan::ModifyUs { id },
        ("DELETE", ["us", "orders", id]) => Plan::CancelUs { id },
        _ => return None,
    })
}

/// Dhan numbers its conditional orders, and the alerts on this computer have words.
pub(super) fn is_conditional(id: &str) -> bool {
    order_id(id).is_ok()
}

fn carries_orders(request: &Request) -> bool {
    matches!(request.body(), Body::Form(form)
        if form.iter().any(|(key, value)| key == "type" && value == "ato"))
}

/// A request that changes the account, exactly as Dhan gets it.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct DhanWrite {
    /// HTTP method.
    pub method: Method,
    /// Dhan's path.
    pub path: String,
    /// The JSON body, if it has one.
    pub body: Option<Value>,
    /// Something the user should know before sending it.
    pub note: Option<&'static str>,
    /// Our reference on a new order.
    reference: Option<String>,
    /// Whether it places no order. Dhan checks the address by itself, and a
    /// check of ours that fails must not stand in the way of a cancellation.
    cancels: bool,
    /// How many orders it is, for Dhan's limits.
    weight: usize,
}

impl DhanWrite {
    fn new(method: Method, path: impl Into<String>, body: Value) -> Self {
        Self {
            method,
            path: path.into(),
            body: Some(body),
            note: None,
            reference: None,
            cancels: false,
            weight: 1,
        }
    }

    fn cancel(path: String) -> Self {
        Self {
            method: Method::DELETE,
            path,
            body: None,
            note: None,
            reference: None,
            cancels: true,
            weight: 1,
        }
    }
}

/// A forever order to sell shares fires on a later day, when Dhan can no longer ask
/// for the T-PIN.
const NEEDS_DDPI: &str = "Dhan needs DDPI to sell shares from your demat account when this order \
                          triggers, and your account does not have it active. Without it the sale can fail";

/// The fields of a request, by Kite's names.
struct Fields(Map<String, Value>);

impl Fields {
    fn of(request: &Request) -> Result<Self> {
        match request.body() {
            Body::Form(form) => Ok(Self(
                form.iter()
                    .filter(|(_, value)| !value.is_empty())
                    .map(|(key, value)| (key.clone(), json!(value)))
                    .collect(),
            )),
            Body::Json(Value::Object(fields)) => Ok(Self(fields.clone())),
            _ => Err(refused("the order has no fields")),
        }
    }

    fn has(&self, key: &str) -> bool {
        self.0.get(key).is_some_and(|value| !value.is_null())
    }

    fn text(&self, key: &str) -> Result<&str> {
        self.0
            .get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| refused(format!("the order needs {key}")))
    }

    fn number(&self, key: &str) -> Result<Option<f64>> {
        let Some(value) = self.0.get(key).filter(|value| !value.is_null()) else {
            return Ok(None);
        };
        value
            .as_f64()
            .or_else(|| value.as_str()?.parse().ok())
            .filter(|number| number.is_finite() && *number >= 0.0)
            .map(Some)
            .ok_or_else(|| refused(format!("{key} is not a valid number: {value}")))
    }

    fn count(&self, key: &str) -> Result<Option<i64>> {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a number with a fraction or beyond i32 is refused first"
        )]
        self.number(key)?
            .map(|number| {
                (number.fract() == 0.0 && number <= f64::from(i32::MAX))
                    .then_some(number as i64)
                    .ok_or_else(|| refused(format!("{key} must be a whole number")))
            })
            .transpose()
    }

    fn quantity(&self) -> Result<i64> {
        self.count("quantity")?
            .filter(|quantity| *quantity > 0)
            .ok_or_else(|| refused("the order needs a quantity above zero"))
    }
}

/// The segment and security ID that Dhan's orders name an instrument by.
fn traded(names: Names, exchange: &str, symbol: &str) -> Result<(&'static str, String)> {
    let name = format!("{exchange}:{symbol}");
    let token = names
        .and_then(|names| names.token(&name))
        .ok_or_else(|| refused(format!("{name} is not in Dhan's instrument list")))?;
    let segment = dhan_segment(token).unwrap_or_default();
    match segment {
        "NSE_EQ" | "NSE_FNO" | "BSE_EQ" | "BSE_FNO" => {}
        "MCX_COMM" => return Err(refused(MCX)),
        "NSE_CURRENCY" | "BSE_CURRENCY" => {
            return Err(refused(CURRENCY));
        }
        _ => return Err(refused(format!("{name} cannot be traded"))),
    }
    Ok((segment, (token / 16).to_string()))
}

/// Why teji sends no new orders for one of Kite's exchanges, if it does not.
#[must_use]
pub fn untradable(exchange: &str) -> Option<&'static str> {
    match exchange {
        "MCX" => Some(MCX),
        "CDS" | "BCD" => Some(CURRENCY),
        _ => None,
    }
}

const CURRENCY: &str = "Dhan's API does not take currency orders. Use Dhan's app";
const MCX: &str = "MCX orders are off in teji: Dhan does not document whether their quantity is in \
                   lots or units, and a wrong guess could be many times too large. Use Dhan's app";

fn side(text: &str) -> Result<&str> {
    match text {
        "BUY" | "SELL" => Ok(text),
        _ => Err(refused("the order must be BUY or SELL")),
    }
}

/// Dhan's product for one of Kite's, if the segment has it.
fn dhan_product(asked: &str, segment: &str) -> Result<&'static str> {
    let shares = segment.ends_with("_EQ");
    Ok(match (asked, shares) {
        ("MIS", _) => "INTRADAY",
        ("CNC", true) => "CNC",
        ("MTF", true) => "MTF",
        ("NRML", false) => "MARGIN",
        _ => {
            return Err(refused(format!(
                "Dhan has no {asked} for {}",
                if shares { "shares" } else { "contracts" }
            )));
        }
    })
}

fn dhan_order_type(asked: &str) -> Result<&'static str> {
    Ok(match asked {
        "LIMIT" => "LIMIT",
        "MARKET" => "MARKET",
        "SL" => "STOP_LOSS",
        "SL-M" => "STOP_LOSS_MARKET",
        _ => return Err(refused(format!("Dhan has no {asked} orders"))),
    })
}

fn dhan_validity(asked: &str) -> Result<&str> {
    match asked {
        "DAY" | "IOC" => Ok(asked),
        _ => Err(refused(format!(
            "Dhan has no {asked} validity, only DAY and IOC"
        ))),
    }
}

/// The price and trigger an order of this type carries. The other is zero.
fn prices(order_type: &str, price: Option<f64>, trigger: Option<f64>) -> Result<(f64, f64)> {
    let needed = |wanted: bool, value: Option<f64>, name: &str| match value {
        _ if !wanted => Ok(0.0),
        Some(value) if value > 0.0 => Ok(value),
        _ => Err(refused(format!(
            "this order type needs a {name} above zero"
        ))),
    };
    Ok((
        needed(matches!(order_type, "LIMIT" | "STOP_LOSS"), price, "price")?,
        needed(
            order_type.starts_with("STOP_LOSS"),
            trigger,
            "trigger price",
        )?,
    ))
}

fn disclosed(fields: &Fields, quantity: i64, before: i64) -> Result<i64> {
    let shown = fields.count("disclosed_quantity")?.unwrap_or(before);
    if shown == 0 || (shown * 10 > quantity * 3 && shown <= quantity) {
        Ok(shown)
    } else {
        Err(refused(
            "Dhan needs a disclosed quantity above 30% of the order, and not above the whole",
        ))
    }
}

/// What only Kite has. Ignoring one of these would place a different order.
fn refuse_unsupported(fields: &Fields) -> Result<()> {
    for (key, what) in [
        ("validity_ttl", "validity in minutes"),
        ("iceberg_legs", "iceberg orders"),
        ("iceberg_quantity", "iceberg orders"),
        ("auction_number", "auction orders"),
        ("squareoff", "bracket orders here"),
        ("stoploss", "bracket orders here"),
        ("trailing_stoploss", "bracket orders here"),
    ] {
        if fields.has(key) {
            return Err(refused(format!("Dhan has no {what}")));
        }
    }
    let protection = fields.0.get("market_protection").and_then(|value| {
        value
            .as_f64()
            .or_else(|| value.as_str()?.parse::<f64>().ok())
    });
    if protection.is_some_and(|percent| percent > 0.0) {
        return Err(refused(
            "Dhan sets the price protection of market orders itself; leave it at automatic",
        ));
    }
    Ok(())
}

/// The part of our references that no two orders share.
const UNIQUE: usize = 9;

/// A reference for a new order: the user's tag, or our name, and a random end.
fn new_reference(tag: Option<&str>) -> Result<String> {
    let tag = tag.unwrap_or(OURS);
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_".contains(&byte);
    if tag.len() > 20 || !tag.bytes().all(plain) {
        return Err(refused("a tag can have up to 20 letters, digits, - and _"));
    }
    let mut random = RandomState::new().build_hasher().finish();
    let mut end = String::new();
    for _ in 0..UNIQUE {
        end.push(char::from(
            b"0123456789abcdefghijklmnopqrstuvwxyz"[(random % 36) as usize],
        ));
        random /= 36;
    }
    Ok(format!("{tag}-{end}"))
}

const OURS: &str = "teji";

/// The user's own tag in an order's reference.
pub(super) fn tag(reference: &str) -> Option<&str> {
    match reference.rsplit_once('-') {
        Some((tag, end))
            if end.len() == UNIQUE
                && end
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte.is_ascii_lowercase()) =>
        {
            (tag != OURS).then_some(tag)
        }
        _ => Some(reference),
    }
}

/// An order ID goes into the path of a request that changes the account, where a
/// word could mean something else.
fn order_id(id: &str) -> Result<&str> {
    if !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()) {
        Ok(id)
    } else {
        Err(refused(format!("`{id}` is not a Dhan order ID")))
    }
}

fn place(fields: &Fields, variety: &str, client: &str, names: Names) -> Result<DhanWrite> {
    let amo = match variety {
        "regular" => false,
        "amo" => true,
        "iceberg" => {
            return Err(refused(
                "Dhan has no iceberg orders. To split an order above the exchange's freeze limit, use autoslice",
            ));
        }
        other => return Err(refused(format!("Dhan has no {other} orders here"))),
    };
    refuse_unsupported(fields)?;
    let (segment, security) = traded(
        names,
        fields.text("exchange")?,
        fields.text("tradingsymbol")?,
    )?;
    let quantity = fields.quantity()?;
    let order_type = dhan_order_type(fields.text("order_type")?)?;
    let (price, trigger) = prices(
        order_type,
        fields.number("price")?,
        fields.number("trigger_price")?,
    )?;
    let validity = if fields.has("validity") {
        dhan_validity(fields.text("validity")?)?
    } else {
        "DAY"
    };
    let tag = fields.has("tag").then(|| fields.text("tag")).transpose()?;
    let reference = new_reference(tag)?;
    let mut body = json!({
        "dhanClientId": client,
        "correlationId": reference,
        "transactionType": side(fields.text("transaction_type")?)?,
        "exchangeSegment": segment,
        "productType": dhan_product(fields.text("product")?, segment)?,
        "orderType": order_type,
        "validity": validity,
        "securityId": security,
        "quantity": quantity,
        "disclosedQuantity": disclosed(fields, quantity, 0)?,
        "price": price,
        "triggerPrice": trigger,
        "afterMarketOrder": amo,
    });
    if amo {
        body["amoTime"] = json!(if fields.has("amo_time") {
            fields.text("amo_time")?
        } else {
            "OPEN"
        });
    }
    if fields.has("algo_id") {
        body["algoId"] = json!(fields.text("algo_id")?);
    }
    let slice = fields
        .0
        .get("autoslice")
        .is_some_and(|value| *value == json!(true) || *value == json!("true"));
    let path = if slice {
        "/v2/orders/slicing"
    } else {
        "/v2/orders"
    };
    let mut write = DhanWrite::new(Method::POST, path, body);
    write.reference = Some(reference);
    if order_type.ends_with("MARKET") {
        write.note = Some(MARKET_NOTE);
    }
    Ok(write)
}

/// What Dhan does to a market order from an API.
pub const MARKET_NOTE: &str = "Dhan turns API market orders into limit orders with a \
                               price-protection band, so part of the order may stay unfilled";

/// Dhan wants the whole order again, not only what changes, and its full quantity
/// rather than what is left. `order` is how Dhan has it now.
fn modify(fields: &Fields, id: &str, client: &str, order: Row) -> Result<DhanWrite> {
    refuse_unsupported(fields)?;
    let read = |error| Error::decode("/v2/orders", error);
    let status = order.text("orderStatus").map_err(read)?;
    if status != "TRANSIT" && !super::account::waiting(&status) {
        return Err(refused(format!(
            "order {id} is {status}, so it cannot change"
        )));
    }
    if order
        .optional("legName")
        .is_some_and(|leg| leg.ends_with("_LEG"))
    {
        return Err(refused(format!(
            "order {id} is part of a super order; use `teji super modify`"
        )));
    }
    let before = super::account::whole(order.num("quantity").map_err(read)?);
    let quantity = if fields.has("quantity") {
        fields.quantity()?
    } else {
        before
    };
    if quantity != before && order.optional("exchangeSegment").as_deref() == Some("MCX_COMM") {
        return Err(refused(MCX));
    }
    let now = order.text("orderType").map_err(read)?;
    let order_type = if fields.has("order_type") {
        dhan_order_type(fields.text("order_type")?)?
    } else {
        &now
    };
    let kept = |key| order.num_or_zero(key).map_err(read);
    let (price, trigger) = prices(
        order_type,
        fields.number("price")?.or(Some(kept("price")?)),
        fields
            .number("trigger_price")?
            .or(Some(kept("triggerPrice")?)),
    )?;
    let validity = order.text("validity").map_err(read)?;
    let shown = super::account::whole(kept("disclosedQuantity")?);
    let mut write = DhanWrite::new(
        Method::PUT,
        format!("/v2/orders/{}", order_id(id)?),
        json!({
            "dhanClientId": client,
            "orderId": id,
            "orderType": order_type,
            "legName": "NA",
            "quantity": quantity,
            "price": price,
            "disclosedQuantity": disclosed(fields, quantity, shown)?,
            "triggerPrice": trigger,
            "validity": if fields.has("validity") {
                dhan_validity(fields.text("validity")?)?
            } else {
                &validity
            },
        }),
    );
    if order_type.ends_with("MARKET") && now != order_type {
        write.note = Some(MARKET_NOTE);
    }
    Ok(write)
}

fn convert(fields: &Fields, client: &str, names: Names) -> Result<DhanWrite> {
    let (segment, security) = traded(
        names,
        fields.text("exchange")?,
        fields.text("tradingsymbol")?,
    )?;
    let (from, to) = (
        dhan_product(fields.text("old_product")?, segment)?,
        dhan_product(fields.text("new_product")?, segment)?,
    );
    if from == to {
        return Err(refused("the position already has this product"));
    }
    if [from, to].contains(&"MTF") {
        return Err(refused(
            "Dhan converts positions between CNC, MIS and NRML only, not MTF",
        ));
    }
    Ok(DhanWrite::new(
        Method::POST,
        "/v2/positions/convert",
        json!({
            "dhanClientId": client,
            "fromProductType": from,
            "exchangeSegment": segment,
            "positionType": match side(fields.text("transaction_type")?)? {
                "BUY" => "LONG",
                _ => "SHORT",
            },
            "securityId": security,
            "convertQty": fields.quantity()?,
            "toProductType": to,
        }),
    ))
}

/// The one leg of a Kite trigger, with its trigger price.
fn single_leg(fields: &Fields) -> Result<(Fields, f64)> {
    let part = |key: &str| match fields.0.get(key) {
        Some(Value::String(text)) => serde_json::from_str(text)
            .map_err(|error| refused(format!("{key} is not valid JSON: {error}"))),
        Some(value) => Ok(value.clone()),
        None => Err(refused(format!("the trigger needs {key}"))),
    };
    match fields.text("type")? {
        "single" => {}
        "two-leg" => return Err(refused(OCO)),
        _ => return Err(refused("Dhan has no trailing forever orders")),
    }
    let (condition, orders) = (part("condition")?, part("orders")?);
    let (Some([trigger]), Some([Value::Object(order)])) = (
        condition["trigger_values"].as_array().map(Vec::as_slice),
        orders.as_array().map(Vec::as_slice),
    ) else {
        return Err(refused(
            "a single trigger has one trigger price and one order",
        ));
    };
    let trigger = trigger
        .as_f64()
        .filter(|trigger| trigger.is_finite() && *trigger > 0.0)
        .ok_or_else(|| refused("the trigger price must be above zero"))?;
    let mut order = order.clone();
    for key in ["exchange", "tradingsymbol"] {
        if order.get(key).is_none() {
            order.insert(key.into(), condition[key].clone());
        } else if condition.get(key).is_some_and(|value| *value != order[key]) {
            return Err(refused(format!(
                "Dhan watches and trades one instrument, but {key} differs between the trigger and its order"
            )));
        }
    }
    Ok((Fields(order), trigger))
}

const OCO: &str = "two-leg (OCO) forever orders are off in teji: Dhan's own documents disagree on \
                   which leg is the stop loss. Place it in Dhan's app";

/// The parts of a forever order that a change sends too.
fn forever_terms(leg: &Fields, trigger: f64) -> Result<Value> {
    let order_type = match leg.text("order_type")? {
        asked @ ("LIMIT" | "MARKET") => asked,
        asked => return Err(refused(format!("Dhan has no {asked} forever orders"))),
    };
    let (price, _) = prices(order_type, leg.number("price")?, None)?;
    Ok(json!({
        "orderFlag": "SINGLE",
        "orderType": order_type,
        "validity": "DAY",
        "quantity": leg.quantity()?,
        "disclosedQuantity": 0,
        "price": price,
        "triggerPrice": trigger,
    }))
}

fn forever_product(leg: &Fields, segment: &str) -> Result<&'static str> {
    match dhan_product(leg.text("product")?, segment)? {
        "INTRADAY" => Err(refused("Dhan has no intraday forever orders")),
        product => Ok(product),
    }
}

fn place_forever(fields: &Fields, client: &str, names: Names) -> Result<DhanWrite> {
    let (leg, trigger) = single_leg(fields)?;
    let (segment, security) = traded(names, leg.text("exchange")?, leg.text("tradingsymbol")?)?;
    let mut body = forever_terms(&leg, trigger)?;
    body["dhanClientId"] = json!(client);
    body["correlationId"] = json!(new_reference(None)?);
    body["transactionType"] = json!(side(leg.text("transaction_type")?)?);
    body["exchangeSegment"] = json!(segment);
    body["productType"] = json!(forever_product(&leg, segment)?);
    body["securityId"] = json!(security);
    Ok(DhanWrite::new(Method::POST, "/v2/forever/orders", body))
}

/// `book` is every forever order. Dhan cannot change what one trades, so a request
/// that says something else is refused.
fn modify_forever(
    fields: &Fields,
    id: &str,
    client: &str,
    names: Names,
    book: &Value,
) -> Result<DhanWrite> {
    let (leg, trigger) = single_leg(fields)?;
    let read = |error| Error::decode("/v2/forever/orders", error);
    let mut rows = book
        .rows()
        .filter(|row| row.optional("orderId").as_deref() == Some(id));
    let row = rows
        .next()
        .ok_or_else(|| refused(format!("Dhan has no forever order {id}")))?;
    if rows.next().is_some() || row.optional("orderType").as_deref() == Some("OCO") {
        return Err(refused(OCO));
    }
    let status = row.text("orderStatus").map_err(read)?;
    if !matches!(status.as_str(), "PENDING" | "CONFIRM") {
        return Err(refused(format!(
            "forever order {id} is {status}, so it cannot change"
        )));
    }
    let (segment, security) = traded(names, leg.text("exchange")?, leg.text("tradingsymbol")?)?;
    for (key, wanted) in [
        ("exchangeSegment", segment),
        ("securityId", security.as_str()),
        ("transactionType", side(leg.text("transaction_type")?)?),
        ("productType", forever_product(&leg, segment)?),
    ] {
        if row.text(key).map_err(read)? != wanted {
            return Err(refused(
                "Dhan cannot change the instrument, side or product of a forever order. Delete it and place a new one",
            ));
        }
    }
    let mut body = forever_terms(&leg, trigger)?;
    body["dhanClientId"] = json!(client);
    body["orderId"] = json!(id);
    body["legName"] = json!(
        row.optional("legName")
            .unwrap_or_else(|| "TARGET_LEG".into())
    );
    Ok(DhanWrite::new(
        Method::PUT,
        format!("/v2/forever/orders/{}", order_id(id)?),
        body,
    ))
}

/// Works out what to send, reading what that takes. This changes nothing.
pub(super) async fn prepare(
    client: &TejiClient,
    request: &Request,
    plan: Plan<'_>,
) -> Result<DhanWrite> {
    match plan {
        Plan::Cancel { id } => {
            return Ok(DhanWrite::cancel(format!("/v2/orders/{}", order_id(id)?)));
        }
        Plan::CancelForever { id } => {
            return Ok(DhanWrite::cancel(format!(
                "/v2/forever/orders/{}",
                order_id(id)?
            )));
        }
        Plan::CancelSuper { id, leg } => return extras::cancel_super(id, leg),
        Plan::CancelUs { id } => return us::cancel(id),
        Plan::CancelConditional { id } => return extras::cancel_conditional(id),
        Plan::StopPnlExit => return Ok(extras::stop_pnl_exit()),
        // A failed check of the address must not keep a position open.
        Plan::ExitAll => return Ok(DhanWrite::cancel("/v2/positions".into())),
        _ => {}
    }
    let fields = Fields::of(request)?;
    if let Plan::KillSwitch = plan {
        return extras::kill_switch(&fields);
    }
    let id = client_id(client.api_key())?;
    if let Plan::SetStaticIp = plan {
        return set_static_ip(&fields, id, &get(client, STATIC_IP, &[]).await?);
    }
    if let Plan::Modify { id: order } = plan {
        let found = read_order(client, order_id(order)?).await?;
        let row = found
            .rows()
            .next()
            .ok_or_else(|| refused(format!("Dhan has no order {order} today")))?;
        return modify(&fields, order, id, row);
    }
    if let Plan::ModifySuper { id: order } = plan {
        order_id(order)?;
        let book = get(client, extras::SUPER, &[]).await?;
        return extras::modify_super(&fields, order, id, &book);
    }
    match plan {
        Plan::SetPnlExit => return extras::set_pnl_exit(&fields, id),
        Plan::PlaceUs => return us::place(&fields, id),
        Plan::ModifyUs { id: order } => return us::modify(client, &fields, order, id).await,
        _ => {}
    }
    let names = instruments(client).await?;
    let names = Some(names.as_ref());
    match plan {
        Plan::Place { variety } => place(&fields, variety, id, names),
        Plan::Convert => convert(&fields, id, names),
        Plan::PlaceSuper => extras::place_super(&fields, id, names),
        Plan::Basket => extras::basket(&fields, id, names),
        Plan::PlaceConditional => extras::conditional(&fields, id, names, &Value::Null),
        Plan::ModifyConditional { id: alert } => {
            let before = extras::read_conditional(client, alert).await?;
            extras::conditional(&fields, id, names, &before)
        }
        Plan::ModifyForever { id: order } => {
            order_id(order)?;
            let book = get(client, "/v2/forever/orders", &[]).await?;
            modify_forever(&fields, order, id, names, &book)
        }
        _ => {
            let mut write = place_forever(&fields, id, names)?;
            let body = write.body.as_ref().unwrap_or(&Value::Null);
            if body["transactionType"] == "SELL"
                && body["productType"] != "MARGIN"
                && !client.is_sandbox()
            {
                let profile = get(client, "/v2/profile", &[]).await?;
                let active = profile["ddpi"]
                    .as_str()
                    .is_some_and(|ddpi| ddpi.eq_ignore_ascii_case("active"));
                write.note = (!active).then_some(NEEDS_DDPI);
            }
            Ok(write)
        }
    }
}

/// Whether Dhan accepts orders from this computer's address.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OrderIp {
    /// False only when Dhan says no.
    pub allowed: bool,
    /// The address Dhan sees.
    pub detected: Option<String>,
    /// The account's static addresses, main one first.
    pub registered: Vec<String>,
}

impl OrderIp {
    fn of(reply: &Value) -> Self {
        let text = |key| Row(reply).optional(key);
        Self {
            // Dhan's docs leave this field out. Without it, Dhan decides on each order.
            allowed: reply["ordersAllowed"] != false,
            detected: text("detectedIP"),
            registered: ["primaryIP", "secondaryIP"]
                .into_iter()
                .filter_map(text)
                .collect(),
        }
    }

    /// Why orders are locked, or `None` when they are not.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        if self.allowed {
            return None;
        }
        let seen = self.detected.as_deref().unwrap_or("unknown");
        Some(if self.registered.is_empty() {
            format!(
                "Dhan takes API orders only from a static IP, and your account has none set. \
                 This computer's address is {seen}. If your provider keeps that address for you, register it with `teji static-ip set`"
            )
        } else {
            format!(
                "Dhan takes your API orders only from {}, and this computer's address is {seen}",
                self.registered.join(" or ")
            )
        })
    }
}

const STATIC_IP: &str = "/v2/ip/getIP";

/// The account's static addresses, and from when each can change.
pub(super) fn static_ip(reply: &Value) -> Value {
    let row = Row(reply);
    json!({
        "this_computer": row.optional("detectedIP"),
        "main": row.optional("primaryIP"),
        "main_can_change_from": row.optional("modifyDatePrimary"),
        "backup": row.optional("secondaryIP"),
        "backup_can_change_from": row.optional("modifyDateSecondary"),
        "orders_allowed": OrderIp::of(reply).allowed,
    })
}

/// `now` is what the account has. Dhan sets an empty place and changes a full one with
/// different requests.
fn set_static_ip(fields: &Fields, client: &str, now: &Value) -> Result<DhanWrite> {
    let (flag, place) = if fields.has("backup") {
        ("SECONDARY", "secondaryIP")
    } else {
        ("PRIMARY", "primaryIP")
    };
    let row = Row(now);
    let asked = if fields.has("ip") {
        fields.text("ip")?.to_owned()
    } else {
        row.optional("detectedIP")
            .ok_or_else(|| refused("Dhan did not say which address it sees; give one"))?
    };
    let ip: std::net::IpAddr = asked
        .parse()
        .map_err(|_| refused(format!("`{asked}` is not an IP address")))?;
    let home = match ip {
        std::net::IpAddr::V4(ip) => ip.is_private() || ip.is_link_local(),
        std::net::IpAddr::V6(ip) => ip.is_unique_local() || ip.is_unicast_link_local(),
    };
    if home || ip.is_loopback() || ip.is_unspecified() {
        return Err(refused(format!(
            "{ip} is an address inside your own network, and Dhan needs the one the internet sees"
        )));
    }
    let before = row.optional(place);
    if before.as_deref() == Some(asked.as_str()) {
        return Err(refused(format!("{ip} is already registered there")));
    }
    let (method, path) = match before {
        Some(_) => (Method::PUT, "/v2/ip/modifyIP"),
        None => (Method::POST, "/v2/ip/setIP"),
    };
    let mut write = DhanWrite::new(
        method,
        path,
        json!({ "dhanClientId": client, "ip": ip.to_string(), "ipFlag": flag }),
    );
    // It is what lets orders through, so the check of the address must not stop it.
    write.cancels = true;
    write.note = Some(
        "Dhan does not let you change this address again for 7 days. If your provider gives you a new one before that, orders from here stop working",
    );
    Ok(write)
}

pub(crate) async fn order_ip(client: &TejiClient) -> Result<OrderIp> {
    // The sandbox has no static IP check.
    if client.is_sandbox() {
        return Ok(OrderIp {
            allowed: true,
            detected: None,
            registered: Vec::new(),
        });
    }
    get(client, STATIC_IP, &[])
        .await
        .map(|reply| OrderIp::of(&reply))
}

/// Refuses if Dhan says that it takes no orders from here.
async fn require_order_ip(client: &TejiClient) -> Result<()> {
    let mut checked = client.order_sender().ip_checked.lock().await;
    if checked.is_some_and(|until| Instant::now() < until) {
        return Ok(());
    }
    let ip = order_ip(client).await.map_err(|error| match error {
        error if error.is_session_expired() => error,
        error => refused(format!(
            "could not check your static IP with Dhan, so nothing was sent: {error}"
        )),
    })?;
    if let Some(problem) = ip.problem() {
        return Err(refused(problem));
    }
    *checked = Some(Instant::now() + IP_CHECK_LASTS);
    Ok(())
}

/// Waits for a place within Dhan's limits. A wait of minutes is refused instead, as
/// the user would no longer expect the order.
async fn wait_for_turn(client: &TejiClient, weight: usize) -> Result<()> {
    let mut sent = client.order_sender().sent.lock().await;
    loop {
        let now = Instant::now();
        let free = LIMITS
            .iter()
            .filter_map(|&(most, window)| {
                // A basket larger than a limit waits until nothing else counts.
                let room = most - weight.min(most) + 1;
                let oldest = sent.len().checked_sub(room).and_then(|at| sent.get(at))?;
                (now < *oldest + window).then(|| *oldest + window)
            })
            .max();
        match free {
            None => {
                sent.extend(std::iter::repeat_n(now, weight));
                while sent.len() > LIMITS[2].0 {
                    sent.pop_front();
                }
                return Ok(());
            }
            Some(free) if free - now > Duration::from_secs(5) => {
                return Err(refused(format!(
                    "Dhan's order limit is reached; try again in {} seconds",
                    (free - now).as_secs() + 1
                )));
            }
            Some(free) => tokio::time::sleep_until(free).await,
        }
    }
}

/// Sends an order request once, and answers with Kite's `data`.
pub(super) async fn send(client: &TejiClient, request: &Request, plan: Plan<'_>) -> Result<Value> {
    if !client.trading_on() {
        return Err(refused(READ_ONLY));
    }
    let write = prepare(client, request, plan).await?;
    if !write.cancels {
        require_order_ip(client).await?;
    }
    wait_for_turn(client, write.weight).await?;
    // Reading and waiting take time, and the user may have turned it off.
    if !client.trading_on() {
        return Err(refused(READ_ONLY));
    }
    let mut http = client.http().request(
        write.method.clone(),
        build_url_with(client.base_url(), &write.path)?,
    );
    if let Some(body) = &write.body {
        http = http.json(body);
    }
    let reply = match exchange(client, http, &write.path, true).await {
        Err(Error::Transport(source))
            if source
                .downcast_ref::<reqwest::Error>()
                .is_some_and(reqwest::Error::is_connect) =>
        {
            return Err(refused("could not reach Dhan, so nothing was sent"));
        }
        reply => reply,
    };
    match plan {
        Plan::Place { .. } | Plan::PlaceSuper | Plan::PlaceUs => {
            let reference = write.reference.as_deref().unwrap_or_default();
            let book = match plan {
                Plan::PlaceSuper => extras::SUPER,
                Plan::PlaceUs => us::ORDERS,
                _ => "/v2/orders",
            };
            let mut answer = placed(client, book, reference, reply).await?;
            if let Some(note) = write.note {
                answer["note"] = json!(note);
            }
            if let Some(variety) = us::variety(book) {
                answer["variety"] = json!(variety);
            }
            Ok(answer)
        }
        Plan::Convert | Plan::ExitAll => reply.map(|_| json!(true)),
        Plan::Modify { id }
        | Plan::Cancel { id }
        | Plan::ModifyUs { id }
        | Plan::CancelUs { id } => {
            let reply = reply?;
            // Dhan may answer a change with no body.
            accepted(&reply)?;
            let mut answer = json!({ "order_id": id, "status": reply["orderStatus"] });
            if let Some(variety) = us::variety(&write.path) {
                answer["variety"] = json!(variety);
            }
            Ok(answer)
        }
        Plan::PlaceForever => {
            let reply = reply?;
            accepted(&reply)?;
            let id = Row(&reply)
                .text("orderId")
                .map_err(|error| Error::decode(&write.path, error))?;
            let id: i64 = id
                .parse()
                .map_err(|_| Error::decode(&write.path, super::invalid("orderId", &json!(id))))?;
            Ok(json!({ "trigger_id": id, "note": write.note }))
        }
        Plan::ModifyForever { id } | Plan::CancelForever { id } => {
            accepted(&reply?)?;
            Ok(json!({ "trigger_id": id.parse::<i64>().ok() }))
        }
        Plan::ModifySuper { id } | Plan::CancelSuper { id, .. } => {
            let reply = reply?;
            accepted(&reply)?;
            Ok(json!({ "order_id": id, "status": reply["orderStatus"] }))
        }
        Plan::Basket => extras::basket_placed(client, &write, reply).await,
        Plan::PlaceConditional => extras::conditional_placed(client, &write, reply).await,
        Plan::ModifyConditional { id } | Plan::CancelConditional { id } => {
            let reply = reply?;
            Ok(json!({ "uuid": id, "status": reply["alertStatus"] }))
        }
        Plan::SetStaticIp => {
            // The next order asks again.
            *client.order_sender().ip_checked.lock().await = None;
            reply.map(|reply| json!({ "status": reply["status"], "message": reply["message"] }))
        }
        Plan::KillSwitch => reply.map(|reply| extras::kill_switch_state(&reply)),
        Plan::SetPnlExit | Plan::StopPnlExit => reply.map(|reply| extras::pnl_exit_state(&reply)),
    }
}

/// Said when an order is asked for in the read-only mode.
pub const READ_ONLY: &str =
    "teji is read-only, so nothing was sent. Run `teji trading on` to allow orders";

fn rejection(id: &str, why: Option<String>) -> Error {
    refused(match why {
        Some(why) if super::may_need_approval(&why) => {
            format!("Dhan rejected order {id}: {why}; {}", super::APPROVE_SHARES)
        }
        Some(why) => format!("Dhan rejected order {id}: {why}"),
        None => format!("Dhan rejected order {id}"),
    })
}

fn accepted(reply: &Value) -> Result<()> {
    if reply["orderStatus"] == "REJECTED" {
        let id = Row(reply).optional("orderId").unwrap_or_default();
        return Err(rejection(&id, Row(reply).optional("omsErrorDescription")));
    }
    Ok(())
}

/// Whether Dhan may have acted on a request that failed this way.
fn may_have_worked(error: &Error) -> bool {
    match error {
        Error::Api(ApiError { status, .. }) | Error::Http { status, .. } => *status >= 500,
        Error::Transport(_) | Error::Decode { .. } => true,
        _ => false,
    }
}

/// The orders of a placing reply. One without an ID says nothing.
fn order_rows(reply: &Value) -> Vec<Row<'_>> {
    reply
        .rows()
        .filter(|row| row.optional("orderId").is_some())
        .collect()
}

async fn placed(
    client: &TejiClient,
    book: &str,
    reference: &str,
    reply: Result<Value>,
) -> Result<Value> {
    let lost = match reply {
        Ok(reply) if !order_rows(&reply).is_empty() => {
            return order_reply(client, book, &reply).await;
        }
        Ok(reply) => Error::decode(book, super::invalid("order reply", &reply)),
        Err(error) if may_have_worked(&error) => error,
        Err(error) => return Err(error),
    };
    // The order may be live. Look for it, and never send it again.
    for wait in LOOKUPS {
        tokio::time::sleep(wait).await;
        let Ok(found) = get(client, book, &[]).await else {
            continue;
        };
        let ours: Vec<Value> = found
            .rows()
            .filter(|row| row.optional("correlationId").as_deref() == Some(reference))
            .map(|row| row.0.clone())
            .collect();
        if !ours.is_empty() {
            return order_reply(client, book, &Value::Array(ours)).await;
        }
    }
    Err(Error::OrderUnknown {
        reference: reference.to_owned(),
        source: Box::new(lost),
    })
}

/// Kite's answer to a new order. The slices of a large one follow the first.
async fn order_reply(client: &TejiClient, book: &str, reply: &Value) -> Result<Value> {
    let (mut good, mut bad) = (Vec::new(), Vec::new());
    for row in order_rows(reply) {
        let id = row.optional("orderId").unwrap_or_default();
        if row.optional("orderStatus").as_deref() != Some("REJECTED") {
            good.push((id, row.optional("orderStatus")));
            continue;
        }
        let mut why = row.optional("omsErrorDescription");
        if why.is_none()
            && let Ok(order) = get(client, &us::reason_path(book, &path_segment(&id)), &[]).await
        {
            why = order
                .rows()
                .find_map(|row| row.optional("omsErrorDescription"));
        }
        bad.push((id, why));
    }
    let mut good = good.into_iter();
    let Some((first, status)) = good.next() else {
        let (id, why) = bad.into_iter().next().unwrap_or_default();
        return Err(rejection(&id, why));
    };
    let children: Vec<Value> = good
        .map(|(id, _)| json!({ "order_id": id }))
        .chain(bad.into_iter().map(|(id, why)| {
            json!({ "order_id": id, "error": {
                "code": 400,
                "error_type": "OrderException",
                "message": why.unwrap_or_else(|| "rejected by Dhan".into()),
            }})
        }))
        .collect();
    let mut answer = json!({ "order_id": first, "status": status });
    if !children.is_empty() {
        answer["children"] = json!(children);
    }
    Ok(answer)
}

/// The margin for each order on its own, or for all of them together. These are
/// questions, so they work without trading turned on.
pub(super) async fn margins(client: &TejiClient, request: &Request, basket: bool) -> Result<Value> {
    let Body::Json(Value::Array(orders)) = request.body() else {
        return Err(refused("margins need a list of orders"));
    };
    let id = client_id(client.api_key())?;
    let names = instruments(client).await?;
    let mut asked = Vec::new();
    for order in orders {
        let Value::Object(order) = order else {
            return Err(refused("margins need a list of orders"));
        };
        asked.push(margin_question(
            &Fields(order.clone()),
            Some(names.as_ref()),
        )?);
    }
    if basket {
        let positions = request
            .query_pairs()
            .iter()
            .any(|(key, value)| key == "consider_positions" && value == "true");
        let body = json!({
            "dhanClientId": id,
            "includePosition": positions.to_string(),
            "includeOrder": "false",
            "scripList": asked,
        });
        let reply = ask(client, "/v2/margincalculator/multi", &body).await?;
        return basket_answer(&reply).map_err(|error| Error::decode(request.path(), error));
    }
    let mut answers = Vec::new();
    for (question, order) in asked.into_iter().zip(orders) {
        let mut body = question;
        body["dhanClientId"] = json!(id);
        let reply = ask(client, "/v2/margincalculator", &body).await?;
        answers.push(
            margin_answer(&reply, order).map_err(|error| Error::decode(request.path(), error))?,
        );
    }
    Ok(Value::Array(answers))
}

pub(super) async fn ask(client: &TejiClient, path: &str, body: &Value) -> Result<Value> {
    let http = client
        .http()
        .post(build_url_with(client.base_url(), path)?)
        .json(body);
    exchange(client, http, path, false).await
}

fn margin_question(order: &Fields, names: Names) -> Result<Value> {
    let price = order.number("price")?.unwrap_or_default();
    if price == 0.0 {
        return Err(refused("Dhan needs a price to work out the margin"));
    }
    let name = (order.text("exchange")?, order.text("tradingsymbol")?);
    let (segment, security) = traded(names, name.0, name.1)?;
    Ok(json!({
        "exchangeSegment": segment,
        "transactionType": side(order.text("transaction_type")?)?,
        "quantity": order.quantity()?,
        "productType": dhan_product(order.text("product")?, segment)?,
        "securityId": security,
        "price": price,
        "triggerPrice": order.number("trigger_price")?.unwrap_or_default(),
    }))
}

/// Dhan gives the brokerage but no taxes, so Kite's `charges` stay empty.
fn margin_answer(reply: &Value, order: &Value) -> super::Shaped<Value> {
    let row = Row(reply);
    Ok(json!({
        "tradingsymbol": order["tradingsymbol"],
        "exchange": order["exchange"],
        "span": row.num_or_zero("spanMargin")?,
        "exposure": row.num_or_zero("exposureMargin")?,
        "var": row.num_or_zero("variableMargin")?,
        "leverage": row.num_or_zero("leverage")?,
        "brokerage": row.num_or_zero("brokerage")?,
        "available": row.num_or_zero("availableBalance")?,
        "short_by": row.num_or_zero("insufficientBalance")?,
        "charges": null,
        "total": row.num("totalMargin")?,
    }))
}

/// Dhan gives one total for the basket, with any hedge benefit already in it.
fn basket_answer(reply: &Value) -> super::Shaped<Value> {
    let row = Row(reply);
    Ok(json!({
        "final": {
            "span": row.num_or_zero("spanMargin")?,
            "exposure": row.num_or_zero("exposure")?,
            "equity": row.num_or_zero("equityMargin")?,
            "derivatives": row.num_or_zero("foMargin")?,
            "short_by": row.num_or_zero("insufficientFund")?,
            "total": row.num("totalMargin")?,
        },
    }))
}

#[cfg(test)]
#[path = "trade/tests.rs"]
mod tests;
