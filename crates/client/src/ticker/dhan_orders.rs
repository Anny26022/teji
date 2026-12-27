//! Dhan's order updates, which come over a connection of their own.

use super::feeds::{FeedEvent, stream};
use crate::dhan::{dhan_token, segment};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

/// One change to an order, wherever it was placed from.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DhanOrderUpdate {
    /// The instrument's number, as [`dhan_token`] gives it.
    pub instrument_token: Option<u32>,
    /// Dhan's own name for the instrument.
    pub name: String,
    /// The order's new status, in capitals, such as `TRADED`.
    pub status: String,
    /// Dhan's number for the order.
    pub order_id: String,
    /// `BUY` or `SELL`.
    pub side: &'static str,
    /// How many were asked for.
    pub quantity: String,
    /// The average price of what has traded.
    pub average_price: String,
    /// Why, when Dhan gives a reason for a rejection.
    pub reason: Option<String>,
}

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "Type")]
    kind: String,
    #[serde(rename = "Data")]
    data: Value,
}

impl DhanOrderUpdate {
    /// Reads one message. `None` if it is not an order update.
    #[must_use]
    pub fn parse(message: &str) -> Option<Self> {
        let Envelope { kind, data } = serde_json::from_str(message).ok()?;
        if kind != "order_alert" {
            return None;
        }
        let text = |key: &str| match &data[key] {
            Value::String(text) => text.trim().to_owned(),
            Value::Number(number) => number.to_string(),
            _ => String::new(),
        };
        let kind = match text("Segment").as_str() {
            "E" => "EQ",
            "D" => "FNO",
            "C" => "CURRENCY",
            "M" => "COMM",
            _ => "",
        };
        let status = text("Status").to_uppercase();
        let instrument_token = segment(&format!("{}_{kind}", text("Exchange")))
            .and_then(|(_, segment)| dhan_token(text("SecurityId").parse().ok()?, segment));
        let name = [text("DisplayName"), text("Symbol"), text("SecurityId")]
            .into_iter()
            .find(|name| !name.is_empty())
            .unwrap_or_default();
        let reason = Some(text("ReasonDescription"))
            .filter(|reason| status == "REJECTED" && !reason.is_empty());
        (!status.is_empty()).then_some(Self {
            instrument_token,
            name,
            status,
            order_id: text("OrderNo"),
            side: if text("TxnType") == "S" {
                "SELL"
            } else {
                "BUY"
            },
            quantity: text("Quantity"),
            average_price: text("AvgTradedPrice"),
            reason,
        })
    }
}

/// Runs until the receiver is dropped.
pub(crate) fn order_updates(
    url: &url::Url,
    user_agent: String,
    client_id: &str,
    token: &str,
) -> mpsc::Receiver<FeedEvent<DhanOrderUpdate>> {
    let login = json!({
        "LoginReq": { "MsgCode": 42, "ClientId": client_id, "Token": token },
        "UserType": "SELF",
    });
    stream(url.to_string(), user_agent, vec![login], || {
        |message: &Message| {
            let update = match message {
                Message::Text(text) => DhanOrderUpdate::parse(text.as_str()),
                // The documentation says JSON, but not in which kind of frame.
                Message::Binary(bytes) => std::str::from_utf8(bytes)
                    .ok()
                    .and_then(DhanOrderUpdate::parse),
                _ => None,
            };
            update.map(Ok).into_iter().collect()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::{SinkExt, StreamExt};
    use tokio::net::TcpListener;

    /// The sample in Dhan's documentation, shortened.
    fn alert(change: &Value) -> String {
        let mut data = json!({
            "Exchange": "NSE", "Segment": "E", "SecurityId": "14366",
            "OrderNo": "1124091136546", "Product": "C", "TxnType": "B", "Quantity": 1,
            "ReasonDescription": "CONFIRMED", "Symbol": "IDEA", "Status": "Cancelled",
            "StrikePrice": null, "DisplayName": "Vodafone Idea",
        });
        data.as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        json!({ "Data": data, "Type": "order_alert" }).to_string()
    }

    #[test]
    fn the_documented_message_reads_as_an_update() {
        let update = DhanOrderUpdate::parse(&alert(&json!({}))).unwrap();
        assert_eq!(update.instrument_token, Some(14_366 * 16 + 1));
        assert_eq!(
            (update.name.as_str(), update.status.as_str()),
            ("Vodafone Idea", "CANCELLED")
        );
        assert_eq!(update.reason, None, "only a rejection needs its reason");
        let rejected = DhanOrderUpdate::parse(&alert(&json!({
            "Segment": "D", "SecurityId": 42_528, "Status": "REJECTED",
            "ReasonDescription": "RMS: margin"
        })))
        .unwrap();
        assert_eq!(rejected.instrument_token, Some(42_528 * 16 + 2));
        assert_eq!(rejected.reason.as_deref(), Some("RMS: margin"));
        for other in ["", "[]", r#"{"Type":"login","Data":{}}"#] {
            assert_eq!(DhanOrderUpdate::parse(other), None, "{other}");
        }
    }

    #[tokio::test]
    async fn it_logs_in_and_comes_back_after_a_lost_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let mut updates = order_updates(&url.parse().unwrap(), "test".into(), "1000000132", "jwt");
        for status in ["PENDING", "TRADED"] {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            let login = ws.next().await.unwrap().unwrap().into_text().unwrap();
            let login: Value = serde_json::from_str(login.as_str()).unwrap();
            assert_eq!(
                login,
                json!({"LoginReq": {"MsgCode": 42, "ClientId": "1000000132", "Token": "jwt"},
                       "UserType": "SELF"})
            );
            let message = alert(&json!({ "Status": status }));
            ws.send(Message::Text(message.into())).await.unwrap();
            assert!(matches!(updates.recv().await, Some(FeedEvent::Connected)));
            let Some(FeedEvent::Update(order)) = updates.recv().await else {
                panic!("no order");
            };
            assert_eq!(order.status, status);
            if status == "PENDING" {
                // Dropping the socket is a network failure.
                drop(ws);
                assert!(matches!(
                    updates.recv().await,
                    Some(FeedEvent::Reconnecting(_))
                ));
            }
        }
    }
}
