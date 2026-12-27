//! Orders for US stocks. Prices and amounts are in dollars, and Dhan names a stock by its
//! number in a list of its own.

use super::{DhanWrite, Fields, new_reference, order_id, prices, refused, side};
use crate::dhan::{Rows, get};
use crate::{Error, Result, TejiClient};
use http::Method;
use serde_json::{Value, json};

pub(super) const ORDERS: &str = "/v2/globalstocks/orders";

/// Dhan asks for no static IP in its US pages, so it decides about the address itself.
fn write(method: Method, path: String, body: Value) -> DhanWrite {
    let mut write = DhanWrite::new(method, path, body);
    write.cancels = true;
    write
}

pub(super) fn place(fields: &Fields, client: &str) -> Result<DhanWrite> {
    let given = |key| Ok::<_, Error>(fields.number(key)?.filter(|number| *number > 0.0));
    let (quantity, amount) = (given("quantity")?, given("amount")?);
    if quantity.is_some() == amount.is_some() {
        return Err(refused("give a number of shares or an amount in dollars"));
    }
    let (price, trigger) = (fields.number("price")?, fields.number("trigger_price")?);
    let order_type = match (amount, price, trigger) {
        (Some(_), None, None) => "AMOUNT",
        (Some(_), ..) => {
            return Err(refused(
                "an order for an amount in dollars takes no price. Give a number of shares instead",
            ));
        }
        (None, Some(_), Some(_)) => "STOP_LOSS",
        (None, Some(_), None) => "LIMIT",
        (None, None, Some(_)) => "STOP_LOSS_MARKET",
        (None, None, None) => "MARKET",
    };
    let (price, trigger) = prices(order_type, price, trigger)?;
    let tag = fields.has("tag").then(|| fields.text("tag")).transpose()?;
    let reference = new_reference(tag)?;
    let body = json!({
        "dhanClientId": client,
        "correlationId": reference,
        "transactionType": side(fields.text("transaction_type")?)?,
        "orderType": order_type,
        "securityId": order_id(fields.text("security_id")?)?,
        "quantity": quantity.unwrap_or_default(),
        "price": price,
        "triggerPrice": trigger,
        "stopLossPrice": 0,
        "targetPrice": 0,
        "amount": amount.unwrap_or_default(),
        "afterMarketOrder": fields.has("after_market"),
    });
    let mut write = write(Method::POST, ORDERS.into(), body);
    write.reference = Some(reference);
    Ok(write)
}

/// Dhan takes the whole order again, so what does not change is read first.
pub(super) async fn modify(
    client: &TejiClient,
    fields: &Fields,
    id: &str,
    user: &str,
) -> Result<DhanWrite> {
    let path = format!("{ORDERS}/{}", order_id(id)?);
    let found = get(client, &path, &[]).await?;
    let row = found
        .rows()
        .next()
        .ok_or_else(|| refused(format!("Dhan has no US order {id} today")))?;
    let read = |error| Error::decode(&path, error);
    let order_type = row.text("orderType").map_err(read)?;
    let limit = matches!(order_type.as_str(), "LIMIT" | "STOP_LOSS");
    if order_type == "AMOUNT" {
        return Err(refused(
            "an order for an amount in dollars cannot change. Cancel it and place a new one",
        ));
    }
    if fields.has("price") && !limit {
        return Err(refused("a market order has no price to change"));
    }
    let now = |asked: Option<f64>, key| match asked {
        Some(asked) if asked > 0.0 => Ok(asked),
        Some(_) => Err(refused(format!("the {key} must be above zero"))),
        None => row.num_or_zero(key).map_err(read),
    };
    let price = now(fields.number("price")?, "price")?;
    let body = json!({
        "dhanClientId": user,
        "orderType": order_type,
        "transactionType": row.text("transactionType").map_err(read)?,
        "securityId": row.text("securityId").map_err(read)?,
        "quantity": now(fields.number("quantity")?, "quantity")?,
        "price": if limit { price } else { 0.0 },
        "legName": row.optional("legName").unwrap_or_else(|| "NA".into()),
    });
    let mut write = write(Method::PUT, path, body);
    write.note = order_type.starts_with("STOP_LOSS").then_some(
        "Dhan's change request for US orders has no trigger price. Check afterwards that the old one is still there",
    );
    Ok(write)
}

pub(super) fn cancel(id: &str) -> Result<DhanWrite> {
    Ok(DhanWrite::cancel(format!("{ORDERS}/{}", order_id(id)?)))
}

/// Where Dhan says why it rejected an order of this book.
pub(super) fn reason_path(book: &str, id: &str) -> String {
    let book = if book == ORDERS { ORDERS } else { "/v2/orders" };
    format!("{book}/{id}")
}

/// The name teji gives the orders of a path, for what it says next.
pub(super) fn variety(path: &str) -> Option<&'static str> {
    if path.starts_with(ORDERS) {
        Some("us")
    } else {
        path.starts_with(super::extras::SUPER).then_some("super")
    }
}
