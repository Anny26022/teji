//! What Dhan has and Kite does not: super orders, baskets, orders that wait for a
//! condition, the kill switch and the exit at a day's profit or loss.

use super::super::account;
use super::{
    DhanWrite, Fields, LOOKUPS, MARKET_NOTE, Names, UNIQUE, may_have_worked, order_id, place,
    prices, refused, rejection, tag,
};
use crate::dhan::{Row, Rows, Shaped, dhan_segment, get, invalid, read_order, segment};
use crate::{Error, Result, TejiClient};
use chrono::{DateTime, Days, NaiveDate};
use http::Method;
use serde_json::{Value, json};
use std::time::SystemTime;

pub(super) const SUPER: &str = "/v2/super/orders";
pub(super) const CONDITIONAL: &str = "/v2/alerts/orders";
/// The most orders that Dhan takes together.
const MOST_ORDERS: usize = 15;

/// Refuses exits on the wrong side of the entry, which would fire at once. Zero is an
/// exit that the order does not have.
fn check_exits(side: &str, entry: Option<f64>, target: f64, stop: f64, trail: f64) -> Result<()> {
    let (low, high) = if side == "BUY" {
        (stop, target)
    } else {
        (target, stop)
    };
    let known: Vec<f64> = [low, entry.unwrap_or_default(), high]
        .into_iter()
        .filter(|price| *price > 0.0)
        .collect();
    if !known.is_sorted_by(|one, next| one < next) {
        return Err(refused(if side == "BUY" {
            "a super order to buy needs its stop loss below the price and its target above"
        } else {
            "a super order to sell needs its target below the price and its stop loss above"
        }));
    }
    if target > 0.0 && stop > 0.0 && trail > (target - stop).abs() {
        return Err(refused(
            "the trailing jump is larger than the gap between the stop loss and the target",
        ));
    }
    Ok(())
}

pub(super) fn place_super(fields: &Fields, client: &str, names: Names) -> Result<DhanWrite> {
    let mut write = place(fields, "regular", client, names)?;
    if write.path != "/v2/orders" {
        return Err(refused("Dhan cannot slice a super order"));
    }
    let body = write.body.as_mut().unwrap_or(&mut Value::Null).take();
    let side = body["transactionType"].as_str().unwrap_or_default();
    if body["disclosedQuantity"] != 0 {
        return Err(refused("Dhan cannot disclose a part of a super order"));
    }
    if !matches!(body["orderType"].as_str(), Some("LIMIT" | "MARKET")) {
        return Err(refused("the entry of a super order is LIMIT or MARKET"));
    }
    if body["validity"] != "DAY" {
        return Err(refused("a super order is valid for the day"));
    }
    let given = |key| Ok::<f64, Error>(fields.number(key)?.unwrap_or_default());
    let (target, stop, trail) = (
        given("target_price")?,
        given("stoploss_price")?,
        given("trailing_jump")?,
    );
    if target <= 0.0 || stop <= 0.0 {
        return Err(refused("a super order needs a target and a stop loss"));
    }
    check_exits(side, body["price"].as_f64(), target, stop, trail)?;
    write.path = SUPER.into();
    write.body = Some(json!({
        "dhanClientId": client,
        "correlationId": body["correlationId"],
        "transactionType": side,
        "exchangeSegment": body["exchangeSegment"],
        "productType": body["productType"],
        "orderType": body["orderType"],
        "securityId": body["securityId"],
        "quantity": body["quantity"],
        "price": body["price"],
        "targetPrice": target,
        "stopLossPrice": stop,
        "trailingJump": trail,
    }));
    Ok(write)
}

/// The stop loss of its leg. Dhan's docs have it in `triggerPrice`, and its replies in
/// `price`.
fn stop_price(leg: Row) -> Shaped<f64> {
    let trigger = leg.num_or_zero("triggerPrice")?;
    if trigger > 0.0 {
        Ok(trigger)
    } else {
        leg.num_or_zero("price")
    }
}

/// How far the stop loss trails. Dhan's docs have it on the order, and its replies on
/// the leg.
fn trailing_jump(order: Row, stop: Option<Row>) -> Shaped<f64> {
    let jump = order.num_or_zero("trailingJump")?;
    match stop {
        Some(stop) if jump == 0.0 => stop.num_or_zero("trailingJump"),
        _ => Ok(jump),
    }
}

fn leg_of<'a>(order: Row<'a>, name: &str) -> Option<Row<'a>> {
    order.0["legDetails"]
        .as_array()
        .into_iter()
        .flatten()
        .map(Row)
        .find(|leg| leg.optional("legName").as_deref() == Some(name))
}

/// Sending zero could take the stop loss away.
fn need_stop(stop: f64) -> Result<()> {
    if stop > 0.0 {
        Ok(())
    } else {
        Err(refused(
            "Dhan shows no stop loss on this order; give its price as well",
        ))
    }
}

/// Changes the whole order while its entry waits, and one exit after that. `book` is
/// every super order that Dhan lists.
pub(super) fn modify_super(
    fields: &Fields,
    id: &str,
    client: &str,
    book: &Value,
) -> Result<DhanWrite> {
    let read = |error| Error::decode(SUPER, error);
    let row = book
        .rows()
        .find(|row| row.optional("orderId").as_deref() == Some(id))
        .ok_or_else(|| refused(format!("Dhan has no super order {id}")))?;
    let (target_leg, stop_leg) = (leg_of(row, "TARGET_LEG"), leg_of(row, "STOP_LOSS_LEG"));
    let exit = |key, now: Option<Shaped<f64>>| match fields.number(key)? {
        Some(price) if price <= 0.0 => Err(refused(
            "an exit needs a price above zero; to remove it, cancel its leg",
        )),
        Some(price) => Ok(price),
        None => now.unwrap_or(Ok(0.0)).map_err(read),
    };
    let target = exit(
        "target_price",
        target_leg.map(|leg| leg.num_or_zero("price")),
    )?;
    let stop = exit("stoploss_price", stop_leg.map(stop_price))?;
    let trail = match fields.number("trailing_jump")? {
        Some(jump) => jump,
        None => trailing_jump(row, stop_leg).map_err(read)?,
    };
    let side = row.text("transactionType").map_err(read)?;
    let status = row.text("orderStatus").map_err(read)?;
    let path = format!("{SUPER}/{}", order_id(id)?);
    let write = |body: Value| Ok(DhanWrite::new(Method::PUT, path, body));

    if account::waiting(&status) {
        need_stop(stop)?;
        let order_type = row.text("orderType").map_err(read)?;
        let wanted = fields.number("price")?;
        let (price, _) = prices(
            &order_type,
            wanted.or(Some(row.num_or_zero("price").map_err(read)?)),
            None,
        )?;
        check_exits(&side, Some(price), target, stop, trail)?;
        let quantity = if fields.has("quantity") {
            fields.quantity()?
        } else {
            account::whole(row.num("quantity").map_err(read)?)
        };
        return write(json!({
            "dhanClientId": client,
            "orderId": id,
            "orderType": order_type,
            "legName": "ENTRY_LEG",
            "quantity": quantity,
            "price": price,
            "targetPrice": target,
            "stopLossPrice": stop,
            "trailingJump": trail,
        }));
    }
    if status != "TRADED" {
        return Err(refused(format!(
            "super order {id} is {status}, so it cannot change"
        )));
    }
    if fields.has("price") || fields.has("quantity") {
        return Err(refused(
            "the entry has traded, so only the target, stop loss and trailing jump can change",
        ));
    }
    let open = |leg: Option<Row>| {
        leg.and_then(|leg| leg.optional("orderStatus"))
            .is_some_and(|status| account::waiting(&status))
    };
    let (moves_target, moves_stop) = (
        fields.has("target_price"),
        fields.has("stoploss_price") || fields.has("trailing_jump"),
    );
    check_exits(&side, None, target, stop, trail)?;
    if moves_stop {
        need_stop(stop)?;
    }
    // Dhan changes one leg in a request, and two requests could half succeed.
    match (moves_target, moves_stop) {
        (true, false) if open(target_leg) => write(json!({
            "dhanClientId": client,
            "orderId": id,
            "legName": "TARGET_LEG",
            "targetPrice": target,
        })),
        // Without the jump Dhan would stop trailing.
        (false, true) if open(stop_leg) => write(json!({
            "dhanClientId": client,
            "orderId": id,
            "legName": "STOP_LOSS_LEG",
            "stopLossPrice": stop,
            "trailingJump": trail,
        })),
        (true, true) => Err(refused(
            "the entry has traded, so Dhan changes one exit at a time: the target, or the stop loss with its jump",
        )),
        (false, false) => Err(refused("nothing in this change differs from the order")),
        _ => Err(refused("that leg of the super order is no longer open")),
    }
}

/// Kite's words for the legs, and Dhan's.
pub(super) fn cancel_super(id: &str, leg: &str) -> Result<DhanWrite> {
    let (leg, note) = match leg {
        "entry" => ("ENTRY_LEG", None),
        "target" => (
            "TARGET_LEG",
            Some("A cancelled target cannot be added to this super order again"),
        ),
        "stoploss" => (
            "STOP_LOSS_LEG",
            Some(
                "This removes the stop loss. The position stays open without it, and it cannot be added to this super order again",
            ),
        ),
        _ => return Err(refused("the leg is entry, target or stoploss")),
    };
    let mut write = DhanWrite::cancel(format!("{SUPER}/{}/{leg}", order_id(id)?));
    write.note = note;
    Ok(write)
}

/// Dhan's super orders, each as an order with its exits.
pub(in crate::dhan) fn super_orders(data: &Value, names: Names) -> Shaped<Value> {
    let mut orders = account::orders(data, names)?;
    let all = orders.as_array_mut().into_iter().flatten();
    for (order, row) in all.zip(data.rows()) {
        let stop = leg_of(row, "STOP_LOSS_LEG");
        // An order made in Dhan's app can have no target. Its leg is then at zero.
        let target = leg_of(row, "TARGET_LEG");
        for (name, leg, price) in [
            ("target", target, target.map(|leg| leg.num_or_zero("price"))),
            ("stoploss", stop, stop.map(stop_price)),
        ] {
            let (Some(leg), Some(price)) = (leg, price.transpose()?) else {
                continue;
            };
            if name == "target" && price == 0.0 {
                continue;
            }
            order[name] = json!({
                "price": price,
                "status": leg.optional("orderStatus"),
                "quantity": account::whole(leg.num_or_zero("quantity")?),
                "pending_quantity": account::whole(leg.num_or_zero("remainingQuantity")?),
            });
        }
        order["variety"] = json!("super");
        order["trailing_jump"] = json!(trailing_jump(row, stop)?);
    }
    Ok(orders)
}

/// One order of a basket or a conditional order, as [`place`] makes it. The app fills
/// what an order does not use with zeros, which say nothing.
fn part(order: &Value, client: &str, names: Names) -> Result<DhanWrite> {
    let Value::Object(order) = order else {
        return Err(refused("each order must be an object"));
    };
    let mut order = order.clone();
    let kept = order.remove("params");
    if let Some(Value::Object(params)) = kept {
        order.extend(params);
    }
    let gtt = order.remove("gtt").unwrap_or_default();
    if ["target", "stoploss"]
        .iter()
        .any(|leg| gtt[leg].as_f64().is_some_and(|value| value > 0.0))
    {
        return Err(refused(
            "Dhan cannot add a target or stop loss to these orders; use a super order",
        ));
    }
    order.retain(|_, value| value.as_f64() != Some(0.0) && *value != json!(""));
    let variety = order
        .get("variety")
        .and_then(Value::as_str)
        .unwrap_or("regular")
        .to_owned();
    let write = place(&Fields(order), &variety, client, names)?;
    if write.path != "/v2/orders" {
        return Err(refused("Dhan cannot slice an order inside a group"));
    }
    Ok(write)
}

fn parts(orders: &[Value], client: &str, names: Names) -> Result<Vec<DhanWrite>> {
    if orders.is_empty() || orders.len() > MOST_ORDERS {
        return Err(refused(format!(
            "Dhan takes 1 to {MOST_ORDERS} orders together, not {}",
            orders.len()
        )));
    }
    orders
        .iter()
        .zip(1..)
        .map(|(order, at)| {
            part(order, client, names).map_err(|error| refused(format!("order {at}: {error}")))
        })
        .collect()
}

fn note_of(parts: &[DhanWrite]) -> Option<&'static str> {
    parts
        .iter()
        .any(|part| part.note.is_some())
        .then_some(MARKET_NOTE)
}

/// The value of `key`, which a form sends as JSON text.
fn json_field(fields: &Fields, key: &str) -> Result<Value> {
    match fields.0.get(key) {
        Some(Value::String(text)) => serde_json::from_str(text)
            .map_err(|error| refused(format!("{key} is not valid JSON: {error}"))),
        Some(value) => Ok(value.clone()),
        None => Err(refused(format!("the request needs {key}"))),
    }
}

pub(super) fn basket(fields: &Fields, client: &str, names: Names) -> Result<DhanWrite> {
    let orders = json_field(fields, "orders")?;
    let orders = orders
        .as_array()
        .ok_or_else(|| refused("a basket is a list of orders"))?;
    let parts = parts(orders, client, names)?;
    let note = note_of(&parts);
    let orders: Vec<Value> = parts
        .into_iter()
        .zip(1..)
        .map(|(part, at)| {
            let mut order = part.body.unwrap_or_default();
            if let Some(order) = order.as_object_mut() {
                order.remove("dhanClientId");
                order.insert("sequence".into(), json!(at.to_string()));
            }
            order
        })
        .collect();
    let mut write = DhanWrite::new(
        Method::POST,
        "/v2/alerts/multi/orders",
        json!({ "dhanClientId": client, "orders": orders }),
    );
    write.weight = orders.len();
    write.note = note;
    Ok(write)
}

/// What a condition can compare, by Dhan's name.
pub const INDICATORS: [&str; 21] = [
    "SMA_5",
    "SMA_10",
    "SMA_20",
    "SMA_50",
    "SMA_100",
    "SMA_200",
    "EMA_5",
    "EMA_10",
    "EMA_20",
    "EMA_50",
    "EMA_100",
    "EMA_200",
    "BB_UPPER",
    "BB_LOWER",
    "RSI_14",
    "ATR_14",
    "STOCHASTIC",
    "STOCHRSI_14",
    "MACD_26",
    "MACD_12",
    "MACD_HIST",
];

/// Kite's sign for a comparison, or teji's word for one Kite does not have.
const OPERATORS: [(&str, &str); 9] = [
    (">=", "GREATER_THAN_EQUAL"),
    (">", "GREATER_THAN"),
    ("<=", "LESS_THAN_EQUAL"),
    ("<", "LESS_THAN"),
    ("==", "EQUAL"),
    ("!=", "NOT_EQUAL"),
    ("crosses-above", "CROSSING_UP"),
    ("crosses-below", "CROSSING_DOWN"),
    ("crosses", "CROSSING_ANY_SIDE"),
];

const TIMEFRAMES: [(&str, &str); 4] = [
    ("day", "DAY"),
    ("minute", "ONE_MIN"),
    ("5minute", "FIVE_MIN"),
    ("15minute", "FIFTEEN_MIN"),
];

fn dhan_word(table: &[(&str, &'static str)], asked: &str, what: &str) -> Result<&'static str> {
    table
        .iter()
        .find(|(ours, _)| *ours == asked)
        .map(|(_, dhan)| *dhan)
        .ok_or_else(|| {
            let known: Vec<_> = table.iter().map(|(ours, _)| *ours).collect();
            refused(format!("{what} is one of {}", known.join(", ")))
        })
}

fn our_word(table: &[(&'static str, &str)], dhan: &str) -> String {
    table
        .iter()
        .find(|(_, theirs)| *theirs == dhan)
        .map_or_else(|| dhan.to_owned(), |(ours, _)| (*ours).to_owned())
}

/// How long a conditional order lasts when the user does not say. Dhan needs a date.
const LASTS: Days = Days::new(365);

fn today() -> NaiveDate {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |now| now.as_secs())
        .cast_signed();
    // Dhan's days are India's, five and a half hours ahead.
    DateTime::from_timestamp(now + 19_800, 0).map_or(NaiveDate::MAX, |now| now.date_naive())
}

fn indicator(name: &str) -> Result<&str> {
    if INDICATORS.contains(&name) {
        Ok(name)
    } else {
        Err(refused(format!(
            "Dhan watches the last price or one of {}, not {name}",
            INDICATORS.join(", ")
        )))
    }
}

/// `before` is the condition being changed. What the request does not say stays.
fn condition(fields: &Fields, names: Names, before: &Value) -> Result<Value> {
    let exchange = match fields.text("lhs_exchange")? {
        "INDICES" => ["NSE", "BSE"].as_slice(),
        exchange => &[exchange],
    };
    let symbol = fields.text("lhs_tradingsymbol")?;
    let token = exchange
        .iter()
        .find_map(|exchange| names?.token(&format!("{exchange}:{symbol}")))
        .ok_or_else(|| refused(format!("{symbol} is not in Dhan's instrument list")))?;
    let watched = dhan_segment(token).unwrap_or_default();
    if !matches!(watched, "NSE_EQ" | "BSE_EQ" | "IDX_I") {
        return Err(refused(
            "Dhan watches shares and indices only. Its orders can still trade contracts",
        ));
    }
    let expires = if fields.has("expires") {
        let day = NaiveDate::parse_from_str(fields.text("expires")?, "%Y-%m-%d")
            .map_err(|_| refused("the expiry must be yyyy-mm-dd"))?;
        if day < today() {
            return Err(refused("the expiry has passed"));
        }
        day.to_string()
    } else {
        before["expDate"]
            .as_str()
            .map_or_else(|| (today() + LASTS).to_string(), ToOwned::to_owned)
    };
    let time_frame = if fields.has("timeframe") {
        dhan_word(&TIMEFRAMES, fields.text("timeframe")?, "the timeframe")?
    } else {
        "DAY"
    };
    let mut condition = json!({
        "exchangeSegment": watched,
        "securityId": (token / 16).to_string(),
        "timeFrame": time_frame,
        "operator": dhan_word(&OPERATORS, fields.text("operator")?, "the operator")?,
        "expDate": expires,
        "frequency": "ONCE",
        "userNote": before["userNote"],
    });
    let value = || {
        let value = &fields.0.get("rhs_constant").cloned().unwrap_or_default();
        value
            .as_f64()
            .or_else(|| value.as_str()?.parse().ok())
            .filter(|value: &f64| value.is_finite())
            .ok_or_else(|| refused("the condition needs a value to compare with"))
    };
    let attribute = fields.text("lhs_attribute")?;
    let against = fields.text("rhs_type")?;
    condition["comparisonType"] = json!(if attribute == "LastTradedPrice" {
        if against != "constant" {
            return Err(refused("Dhan compares a price with a value only"));
        }
        let value = value()?;
        if value <= 0.0 {
            return Err(refused("the price must be above zero"));
        }
        condition["comparingValue"] = json!(value);
        "PRICE_WITH_VALUE"
    } else {
        condition["indicatorName"] = json!(indicator(attribute)?);
        match against {
            "constant" => {
                condition["comparingValue"] = json!(value()?);
                "TECHNICAL_WITH_VALUE"
            }
            "close" => "TECHNICAL_WITH_CLOSE",
            "indicator" => {
                condition["comparingIndicatorName"] =
                    json!(indicator(fields.text("rhs_attribute")?)?);
                "TECHNICAL_WITH_INDICATOR"
            }
            _ => return Err(refused("Dhan cannot compare two instruments")),
        }
    });
    Ok(condition)
}

/// The user's name for a conditional order, with an end that finds it again.
fn user_note(name: &str) -> Result<String> {
    let reference = super::new_reference(None)?;
    let end = &reference[reference.len() - UNIQUE..];
    Ok(format!("{name}-{end}"))
}

/// The orders that a change leaves, after the app's list of edits. Without edits they
/// are the orders to place.
fn edited(basket: &Value, before: Vec<Value>) -> Vec<Value> {
    let Some(edits) = basket["items"].as_array() else {
        return basket.as_array().cloned().unwrap_or_default();
    };
    let mut kept: Vec<Option<Value>> = before.into_iter().map(Some).collect();
    for edit in edits {
        let at = edit["id"]
            .as_u64()
            .and_then(|id| usize::try_from(id).ok()?.checked_sub(1))
            .and_then(|at| kept.get_mut(at));
        match (edit["type"].as_str(), at) {
            (Some("delete"), Some(at)) => *at = None,
            (Some("update"), Some(at)) => *at = Some(edit.clone()),
            (Some("insert"), _) => kept.push(Some(edit.clone())),
            _ => {}
        }
    }
    kept.into_iter().flatten().collect()
}

/// `before` is how Dhan has the conditional order now, or null for a new one.
pub(super) fn conditional(
    fields: &Fields,
    client: &str,
    names: Names,
    before: &Value,
) -> Result<DhanWrite> {
    if fields.has("status") && fields.text("status")? != "enabled" {
        return Err(refused(PAUSE));
    }
    let read = |error| Error::decode(CONDITIONAL, error);
    let id = Row(before).optional("alertId");
    if id.is_some() {
        let status = Row(before).text("alertStatus").map_err(read)?;
        if status != "ACTIVE" {
            return Err(refused(format!(
                "this conditional order is {status}, so it cannot change"
            )));
        }
    }
    match fields.text("type")? {
        "ato" => {}
        _ => {
            return Err(refused(
                "a conditional order cannot become a plain alert. Delete it and create the alert",
            ));
        }
    }
    if !fields.has("lhs_exchange") {
        return Err(refused("this conditional order is already on"));
    }
    let mut watched = condition(fields, names, &before["condition"])?;
    let old_name = before["condition"]["userNote"].as_str();
    let name = fields.text("name")?;
    if old_name.is_none_or(|note| tag(note) != Some(name)) {
        watched["userNote"] = json!(user_note(name)?);
    }
    let now: Vec<Value> = before["orders"]
        .rows()
        .map(|order| basket_item(order, names))
        .collect::<Shaped<_>>()
        .map_err(read)?;
    // The app leaves the orders out when they stay as they are.
    let orders = if fields.has("basket") || id.is_none() {
        edited(&json_field(fields, "basket")?, now)
    } else {
        now
    };
    let parts = parts(&orders, client, names)?;
    let note = note_of(&parts);
    let mut orders = Vec::new();
    for part in parts {
        let order = part.body.unwrap_or_default();
        if order["afterMarketOrder"] == true {
            return Err(refused("a conditional order cannot be after-market"));
        }
        // These three go as text here, and as numbers everywhere else.
        let text = |key: &str| order[key].as_f64().unwrap_or_default().to_string();
        orders.push(json!({
            "transactionType": order["transactionType"],
            "exchangeSegment": order["exchangeSegment"],
            "productType": order["productType"],
            "orderType": order["orderType"],
            "securityId": order["securityId"],
            "quantity": order["quantity"],
            "validity": order["validity"],
            "price": text("price"),
            "discQuantity": text("disclosedQuantity"),
            "triggerPrice": text("triggerPrice"),
        }));
    }
    let mut body = json!({
        "dhanClientId": client,
        "condition": watched,
        "orders": orders,
    });
    let mut write = if let Some(id) = id {
        body["alertId"] = json!(id);
        DhanWrite::new(
            Method::PUT,
            format!("{CONDITIONAL}/{}", order_id(&id)?),
            body,
        )
    } else {
        DhanWrite::new(Method::POST, CONDITIONAL, body)
    };
    write.reference = watched["userNote"].as_str().map(ToOwned::to_owned);
    write.note = note;
    Ok(write)
}

/// Said when a conditional order is switched off.
pub(super) const PAUSE: &str =
    "Dhan cannot pause a conditional order. Delete it, and make it again later";

pub(super) fn cancel_conditional(id: &str) -> Result<DhanWrite> {
    Ok(DhanWrite::cancel(format!(
        "{CONDITIONAL}/{}",
        order_id(id)?
    )))
}

/// The exchange and name of what a row trades or watches.
fn named(row: Row, names: Names) -> (String, String, u32) {
    let dhan = row.optional("exchangeSegment").unwrap_or_default();
    let id = row.optional("securityId").unwrap_or_default();
    let code = match dhan.as_str() {
        "IDX_I" => Some(0),
        other => segment(other).map(|(_, code)| code as u32),
    };
    let token = code.and_then(|code| id.parse::<u32>().ok()?.checked_mul(16)?.checked_add(code));
    match token.and_then(|token| names?.by_token(token)) {
        Some(found) if dhan == "IDX_I" => ("INDICES".into(), found.tradingsymbol, found.token),
        Some(found) => (found.exchange, found.tradingsymbol, found.token),
        // Without the instrument list, Dhan's number is all there is.
        None => {
            let exchange = segment(&dhan).map_or(dhan.as_str(), |(exchange, _)| exchange);
            (exchange.to_owned(), id, token.unwrap_or_default())
        }
    }
}

fn basket_item(order: Row, names: Names) -> Shaped<Value> {
    let (exchange, tradingsymbol, token) = named(order, names);
    Ok(json!({
        "type": "insert",
        "exchange": exchange,
        "tradingsymbol": tradingsymbol,
        "instrument_token": token,
        "weight": 0,
        "params": {
            "variety": "regular",
            "transaction_type": order.text("transactionType")?,
            "product": account::product(&order.text("productType")?),
            "order_type": account::order_type(&order.text("orderType")?),
            "validity": order.optional("validity").unwrap_or_else(|| "DAY".into()),
            "validity_ttl": 0,
            "quantity": account::whole(order.num("quantity")?),
            "disclosed_quantity": account::whole(order.num_or_zero("discQuantity")?),
            "price": order.num_or_zero("price")?,
            "trigger_price": order.num_or_zero("triggerPrice")?,
            "squareoff": 0.0,
            "stoploss": 0.0,
            "trailing_stoploss": 0.0,
            "gtt": { "target": 0.0, "stoploss": 0.0 },
            "tags": [],
        },
    }))
}

/// A conditional order as Kite's alert that places orders.
fn conditional_alert(row: Row, names: Names) -> Shaped<Value> {
    let condition = Row(&row.0["condition"]);
    let (exchange, symbol, _) = named(condition, names);
    let note = condition.optional("userNote");
    let kind = condition.text("comparisonType")?;
    let (against, other) = match kind.as_str() {
        "TECHNICAL_WITH_INDICATOR" => ("indicator", condition.optional("comparingIndicatorName")),
        "TECHNICAL_WITH_CLOSE" => ("close", Some("ClosePrice".into())),
        _ => ("constant", None),
    };
    let status = row.text("alertStatus")?;
    let fired = row.optional("triggeredTime");
    // Kite's form of this list has no empty date.
    let created = row
        .optional("createdTime")
        .unwrap_or_else(|| "1970-01-01 00:00:00".into());
    let mut items = Vec::new();
    for (order, at) in row.0["orders"].rows().zip(1..) {
        let mut item = basket_item(order, names)?;
        item["id"] = json!(at);
        item["weight"] = json!(at - 1);
        items.push(item);
    }
    Ok(json!({
        "type": "ato",
        "user_id": "",
        "uuid": row.text("alertId")?,
        "name": note.as_deref().and_then(tag).unwrap_or(&symbol),
        "status": if status == "ACTIVE" { "enabled" } else { "disabled" },
        "disabled_reason": match (status.as_str(), &fired) {
            ("ACTIVE", _) => None,
            ("TRIGGERED", Some(time)) => Some(format!("Dhan placed its orders at {time}")),
            _ => Some(status.to_lowercase()),
        },
        "lhs_attribute": if kind == "PRICE_WITH_VALUE" {
            "LastTradedPrice".to_owned()
        } else {
            condition.optional("indicatorName").unwrap_or(kind)
        },
        "lhs_exchange": exchange,
        "lhs_tradingsymbol": symbol,
        "operator": our_word(&OPERATORS, &condition.text("operator")?),
        "rhs_type": against,
        "rhs_attribute": other,
        "rhs_exchange": null,
        "rhs_tradingsymbol": null,
        "rhs_constant": condition.num_or_zero("comparingValue")?,
        "alert_count": i32::from(status == "TRIGGERED"),
        "created_at": created,
        "updated_at": fired.as_ref().unwrap_or(&created),
        "timeframe": condition.optional("timeFrame").map(|frame| our_word(&TIMEFRAMES, &frame)),
        "expires": condition.optional("expDate"),
        "basket": { "name": "", "type": "alert", "tags": [], "items": items },
    }))
}

/// Every conditional order that was not deleted.
pub(in crate::dhan) fn conditional_alerts(data: &Value, names: Names) -> Shaped<Value> {
    data.rows()
        .filter(|row| row.optional("alertStatus").as_deref() != Some("CANCELLED"))
        .map(|row| conditional_alert(row, names))
        .collect()
}

/// What happened to a conditional order, in the shape of an alert's history.
pub(in crate::dhan) fn conditional_history(data: &Value, names: Names) -> Shaped<Value> {
    let mut fired = Vec::new();
    for row in data.rows() {
        let Some(time) = row.optional("triggeredTime") else {
            continue;
        };
        let alert = conditional_alert(row, names)?;
        let text = |key: &str| alert[key].as_str().unwrap_or_default().to_owned();
        let against = if alert["rhs_type"] == "constant" {
            alert["rhs_constant"].to_string()
        } else {
            text("rhs_attribute")
        };
        fired.push(json!({
            "uuid": alert["uuid"],
            "type": "ato",
            "meta": [],
            "condition": format!(
                "{}({}:{}) {} {against}",
                text("lhs_attribute"),
                text("lhs_exchange"),
                text("lhs_tradingsymbol"),
                text("operator"),
            ),
            "created_at": time,
            "order_meta": null,
        }));
    }
    Ok(Value::Array(fired))
}

/// How Dhan has one conditional order now.
pub(super) async fn read_conditional(client: &TejiClient, id: &str) -> Result<Value> {
    let found = get(client, &format!("{CONDITIONAL}/{}", order_id(id)?), &[]).await?;
    found
        .rows()
        .next()
        .map(|row| row.0.clone())
        .ok_or_else(|| refused(format!("Dhan has no conditional order {id}")))
}

/// Kite's answer to a new alert. A lost answer is looked for by the note that the
/// conditional order carries, and the order is never sent again.
pub(super) async fn conditional_placed(
    client: &TejiClient,
    write: &DhanWrite,
    reply: Result<Value>,
) -> Result<Value> {
    let answer = |id: String| json!({ "uuid": id, "note": write.note });
    let lost = match reply {
        Ok(reply) => match Row(&reply).optional("alertId") {
            Some(id) => return Ok(answer(id)),
            None => Error::decode(CONDITIONAL, invalid("alertId", &reply)),
        },
        Err(error) if may_have_worked(&error) => error,
        Err(error) => return Err(error),
    };
    for wait in LOOKUPS {
        tokio::time::sleep(wait).await;
        let Ok(all) = get(client, CONDITIONAL, &[]).await else {
            continue;
        };
        let ours = all.rows().find(|row| {
            row.0["condition"]["userNote"].as_str().is_some()
                && row.0["condition"]["userNote"].as_str() == write.reference.as_deref()
        });
        if let Some(id) = ours.and_then(|row| row.optional("alertId")) {
            return Ok(answer(id));
        }
    }
    Err(Error::OrderUnknown {
        reference: write.reference.clone().unwrap_or_default(),
        source: Box::new(lost),
    })
}

pub(super) fn kill_switch(fields: &Fields) -> Result<DhanWrite> {
    let (word, note) = match fields.text("status")? {
        "on" => (
            "ACTIVATE",
            Some(
                "This stops all trading on your account for the rest of the day, in every app. Dhan needs all positions closed and no pending orders first",
            ),
        ),
        "off" => ("DEACTIVATE", None),
        _ => return Err(refused("the kill switch is on or off")),
    };
    Ok(DhanWrite {
        body: None,
        note,
        // It places nothing, so an address check of ours must not stop it.
        cancels: true,
        ..DhanWrite::new(
            Method::POST,
            format!("/v2/killswitch?killSwitchStatus={word}"),
            Value::Null,
        )
    })
}

const PNL_EXIT: &str = "/v2/pnlExit";

pub(super) fn set_pnl_exit(fields: &Fields, client: &str) -> Result<DhanWrite> {
    let limit = |key: &str| {
        // Dhan does not say what it does without one of them, and a missing loss read
        // as zero would close everything.
        fields
            .number(key)?
            .filter(|value| *value > 0.0)
            .ok_or_else(|| refused("the exit needs a profit and a loss, both above zero"))
    };
    let mut products = Vec::new();
    for (key, name) in [("intraday", "INTRADAY"), ("delivery", "DELIVERY")] {
        if fields.0.get(key) == Some(&json!(true)) {
            products.push(name);
        }
    }
    if products.is_empty() {
        return Err(refused("choose intraday, delivery or both"));
    }
    let mut write = DhanWrite::new(
        Method::POST,
        PNL_EXIT,
        json!({
            "dhanClientId": client,
            "profitValue": limit("profit")?,
            "lossValue": limit("loss")?,
            "productType": products,
            "enableKillSwitch": fields.0.get("kill_switch") == Some(&json!(true)),
        }),
    );
    write.note = Some(
        "Dhan closes these positions by itself when the day's profit or loss reaches a limit, even with teji closed. If one is already reached, that can be at once. It ends with the trading day",
    );
    Ok(write)
}

pub(super) fn stop_pnl_exit() -> DhanWrite {
    DhanWrite::cancel(PNL_EXIT.into())
}

/// `on` or `off`. Any other answer is shown as it came, not guessed at.
pub(in crate::dhan) fn kill_switch_state(reply: &Value) -> Value {
    let status = Row(reply).optional("killSwitchStatus");
    json!({ "kill_switch": status.map(|status| match status.as_str() {
        "ACTIVE" | "ACTIVATE" => "on".to_owned(),
        "INACTIVE" | "DEACTIVATE" => "off".to_owned(),
        _ => status,
    }) })
}

pub(in crate::dhan) fn pnl_exit_state(reply: &Value) -> Value {
    let row = Row(reply);
    let status = row
        .optional("pnlExitStatus")
        .or_else(|| row.optional("status"));
    json!({
        "pnl_exit": status.map(|status| match status.as_str() {
            "ACTIVE" => "on".to_owned(),
            "INACTIVE" | "DISABLED" => "off".to_owned(),
            _ => status,
        }),
        "profit": row.num("profit").ok(),
        "loss": row.num("loss").ok(),
        "products": reply["productType"],
        "kill_switch": reply["enableKillSwitch"],
    })
}

/// The row of a reply or the order book that belongs to an order of a basket.
fn mine<'a>(order: Row, found: &'a Value) -> Option<Row<'a>> {
    found.rows().find(|row| {
        ["correlationId", "sequence"].iter().any(|key| {
            row.optional(key)
                .is_some_and(|value| order.optional(key) == Some(value))
        })
    })
}

/// Each order of a basket with its ID, or what went wrong. An order that Dhan's answer
/// leaves out is looked for in the order book.
pub(super) async fn basket_placed(
    client: &TejiClient,
    write: &DhanWrite,
    reply: Result<Value>,
) -> Result<Value> {
    let sent = &write.body.as_ref().unwrap_or(&Value::Null)["orders"];
    let (mut found, lost) = match reply {
        Ok(reply) => (reply["orders"].clone(), None),
        Err(error) if may_have_worked(&error) => (Value::Null, Some(error)),
        Err(error) => return Err(error),
    };
    let complete = |found: &Value| {
        sent.rows()
            .all(|order| mine(order, found).is_some_and(|row| row.optional("orderId").is_some()))
    };
    for wait in LOOKUPS {
        if complete(&found) {
            break;
        }
        tokio::time::sleep(wait).await;
        if let Ok(book) = get(client, "/v2/orders", &[]).await
            && sent.rows().any(|order| mine(order, &book).is_some())
        {
            let known: Vec<Value> = found
                .rows()
                .chain(book.rows())
                .map(|row| row.0.clone())
                .collect();
            found = Value::Array(known);
        }
    }
    let (mut orders, mut placed, mut why_not) = (Vec::new(), 0, None);
    for order in sent.rows() {
        let row = mine(order, &found);
        let id = row.and_then(|row| row.optional("orderId"));
        let status = row.and_then(|row| row.optional("orderStatus"));
        let mut error = row.and_then(|row| row.optional("omsErrorDescription"));
        if status.as_deref() == Some("REJECTED") {
            let id = id.clone().unwrap_or_default();
            if error.is_none()
                && let Ok(order) = read_order(client, &crate::client::path_segment(&id)).await
            {
                error = order
                    .rows()
                    .find_map(|row| row.optional("omsErrorDescription"));
            }
            why_not = Some(rejection(&id, error.clone()));
            error = Some(error.unwrap_or_else(|| "rejected by Dhan".into()));
        } else {
            placed += 1;
        }
        orders.push(json!({
            "order_id": id,
            "status": status.unwrap_or_else(|| "UNKNOWN".into()),
            "error": error,
            "reference": order.optional("correlationId"),
        }));
    }
    // Nothing at all came back, so nobody knows.
    if orders.iter().all(|order| order["order_id"].is_null()) {
        let all: Vec<_> = sent
            .rows()
            .filter_map(|order| order.optional("correlationId"))
            .collect();
        return Err(Error::OrderUnknown {
            reference: all.join(", "),
            source: Box::new(
                lost.unwrap_or_else(|| Error::decode(&write.path, invalid("basket reply", &found))),
            ),
        });
    }
    match why_not {
        Some(error) if placed == 0 => Err(error),
        _ => Ok(json!({ "orders": orders, "note": write.note })),
    }
}
