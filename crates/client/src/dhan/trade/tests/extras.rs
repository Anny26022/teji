use super::super::extras::INDICATORS;
use super::*;
use crate::dhan::LocalStore;
use httpmock::{HttpMockRequest, HttpMockResponse};

/// Dhan's answer to one request.
pub(super) async fn on<'a>(
    server: &'a MockServer,
    method: httpmock::Method,
    path: &str,
    reply: Value,
) -> Mock<'a> {
    server
        .mock_async(|when, then| {
            when.method(method).path(path);
            then.json_body(reply);
        })
        .await
}

fn super_order(fields: &[(&'static str, &str)]) -> Request {
    let mut form = vec![
        ("exchange", "NSE"),
        ("tradingsymbol", "IDEA"),
        ("transaction_type", "BUY"),
        ("order_type", "LIMIT"),
        ("product", "CNC"),
        ("quantity", "10"),
        ("price", "13"),
        ("target_price", "14"),
        ("stoploss_price", "12.5"),
    ];
    for (key, value) in fields {
        form.retain(|(known, _)| known != key);
        form.push((key, value));
    }
    Request::post("/super/orders").form(form)
}

#[tokio::test]
async fn a_super_order_carries_its_target_and_stop() {
    let server = MockServer::start_async().await;
    let client = trading(&server);
    let mut sent = body(&client, &super_order(&[("trailing_jump", "0.1")]))
        .await
        .unwrap();
    let reference = sent["correlationId"].take();
    assert!(reference.as_str().unwrap().starts_with("teji-"));
    assert_eq!(
        sent,
        json!({
            "dhanClientId": "1000000132", "correlationId": null, "transactionType": "BUY",
            "exchangeSegment": "NSE_EQ", "productType": "CNC", "orderType": "LIMIT",
            "securityId": "14366", "quantity": 10, "price": 13.0, "targetPrice": 14.0,
            "stopLossPrice": 12.5, "trailingJump": 0.1
        })
    );
    // Each of these would fire at once, or place something else.
    for (fields, reason) in [
        (&[("stoploss_price", "13.5")][..], "below the price"),
        (&[("target_price", "12.9")], "below the price"),
        (&[("transaction_type", "SELL")], "target below the price"),
        (&[("target_price", "")], "needs a target"),
        (&[("stoploss_price", "0")], "needs a target"),
        (&[("trailing_jump", "5")], "trailing jump"),
        (
            &[("order_type", "SL"), ("trigger_price", "12")],
            "LIMIT or MARKET",
        ),
        (&[("validity", "IOC")], "valid for the day"),
        (&[("disclosed_quantity", "5")], "disclose"),
        (&[("autoslice", "true")], "slice"),
        (
            &[
                ("order_type", "MARKET"),
                ("target_price", "12"),
                ("price", ""),
            ],
            "below the price",
        ),
    ] {
        let refusal = why(body(&client, &super_order(fields)).await);
        assert!(refusal.contains(reason), "{fields:?}: {refusal}");
    }
}

#[tokio::test]
async fn a_super_order_with_a_lost_answer_is_found_in_its_own_book() {
    let server = MockServer::start_async().await;
    let _ip = allow(&server).await;
    let place = server
        .mock_async(|when, then| {
            when.method(POST).path("/v2/super/orders");
            then.status(502);
        })
        .await;
    let book = on(&server, GET, "/v2/super/orders", json!([])).await;
    let client = trading(&server);
    let lost = client.call(super_order(&[])).await;
    assert!(matches!(lost, Err(Error::OrderUnknown { .. })), "{lost:?}");
    place.assert_calls_async(1).await;
    book.assert_calls_async(3).await;
}

fn super_row(status: &str, target: &str, stop: &str) -> Value {
    json!([{
        "orderId": "77", "orderStatus": status, "transactionType": "BUY",
        "correlationId": "swing-abc123xyz", "exchangeSegment": "NSE_EQ", "securityId": "14366",
        "tradingSymbol": "IDEA", "productType": "CNC", "orderType": "LIMIT", "validity": "DAY",
        "quantity": 10, "price": 13.0, "trailingJump": 0.1, "legName": "ENTRY_LEG",
        "createTime": "2026-11-13 09:15:02",
        "legDetails": [
            { "legName": "TARGET_LEG", "orderStatus": target, "quantity": 10,
              "remainingQuantity": 10, "price": 14.0, "triggerPrice": 0.0 },
            { "legName": "STOP_LOSS_LEG", "orderStatus": stop, "quantity": 10,
              "remainingQuantity": 10, "price": 0.0, "triggerPrice": 12.5 }
        ]
    }])
}

async fn changed(book: Value, fields: &[(&'static str, &str)]) -> Result<Value> {
    let server = MockServer::start_async().await;
    let _book = on(&server, GET, "/v2/super/orders", book).await;
    let request = Request::put("/super/orders/77").form(fields.to_vec());
    body(&trading(&server), &request).await
}

#[tokio::test]
async fn a_super_order_changes_whole_until_its_entry_trades_and_by_leg_after() {
    let waiting = || super_row("PENDING", "PENDING", "PENDING");
    let whole = changed(waiting(), &[("price", "13.2")]).await.unwrap();
    assert_eq!(
        whole,
        json!({
            "dhanClientId": "1000000132", "orderId": "77", "orderType": "LIMIT",
            "legName": "ENTRY_LEG", "quantity": 10, "price": 13.2, "targetPrice": 14.0,
            "stopLossPrice": 12.5, "trailingJump": 0.1
        })
    );
    let traded = || super_row("TRADED", "PENDING", "PENDING");
    let target = changed(traded(), &[("target_price", "15")]).await.unwrap();
    assert_eq!(target["legName"], "TARGET_LEG");
    assert_eq!(target["targetPrice"], 15.0);
    // A new stop keeps trailing, and the stop may be above the entry by now.
    let stop = changed(traded(), &[("stoploss_price", "13.4")])
        .await
        .unwrap();
    assert_eq!(stop["legName"], "STOP_LOSS_LEG");
    assert_eq!(
        (&stop["stopLossPrice"], &stop["trailingJump"]),
        (&json!(13.4), &json!(0.1))
    );
    let still = changed(traded(), &[("trailing_jump", "0")]).await.unwrap();
    assert_eq!(
        (&still["stopLossPrice"], &still["trailingJump"]),
        (&json!(12.5), &json!(0.0))
    );

    for (book, fields, reason) in [
        (traded(), &[("price", "12")][..], "entry has traded"),
        (
            traded(),
            &[("target_price", "15"), ("stoploss_price", "13")],
            "one exit at a time",
        ),
        (traded(), &[("stoploss_price", "14.5")], "below the price"),
        (
            super_row("TRADED", "CANCELLED", "PENDING"),
            &[("target_price", "15")],
            "no longer open",
        ),
        (
            super_row("CLOSED", "TRADED", "CANCELLED"),
            &[("price", "12")],
            "is CLOSED",
        ),
        (json!([]), &[("price", "12")], "no super order 77"),
    ] {
        let refusal = why(changed(book, fields).await);
        assert!(refusal.contains(reason), "{fields:?}: {refusal}");
    }
}

/// A real reply, unlike the sample in Dhan's docs: the stop loss and its jump are in
/// `price` and `trailingJump` of the leg, and the order has no target.
fn real_row(entry: &str) -> Value {
    let leg = |name: &str, price: f64, jump: f64| {
        json!({ "legName": name, "orderId": "77", "orderStatus": "PENDING", "price": price,
                "remainingQuantity": 10, "trailingJump": jump, "transactionType": "SELL" })
    };
    let mut book = super_row(entry, "", "");
    let row = book[0].as_object_mut().unwrap();
    row.remove("trailingJump");
    row.insert(
        "legDetails".into(),
        json!([leg("STOP_LOSS_LEG", 12.5, 0.2), leg("TARGET_LEG", 0.0, 0.0)]),
    );
    book
}

#[tokio::test]
async fn an_order_with_only_a_stop_loss_is_read_and_changed() {
    let server = MockServer::start_async().await;
    let _book = on(&server, GET, "/v2/super/orders", real_row("TRADED")).await;
    let all = trading(&server)
        .call(Request::get("/super/orders"))
        .await
        .unwrap();
    assert_eq!(all[0]["stoploss"]["price"], 12.5);
    assert_eq!(all[0]["trailing_jump"], 0.2);
    assert!(all[0]["target"].is_null());

    // The new stop still trails.
    let stop = changed(real_row("TRADED"), &[("stoploss_price", "12.8")])
        .await
        .unwrap();
    assert_eq!(
        stop,
        json!({ "dhanClientId": "1000000132", "orderId": "77", "legName": "STOP_LOSS_LEG",
                "stopLossPrice": 12.8, "trailingJump": 0.2 })
    );
    let still = changed(real_row("TRADED"), &[("trailing_jump", "0")])
        .await
        .unwrap();
    assert_eq!(still["stopLossPrice"], 12.5);
    // Changing the entry keeps the stop loss.
    let whole = changed(real_row("PENDING"), &[("price", "13.2")])
        .await
        .unwrap();
    assert_eq!(
        (&whole["stopLossPrice"], &whole["trailingJump"]),
        (&json!(12.5), &json!(0.2))
    );

    let mut unknown = real_row("PENDING");
    unknown[0]["legDetails"][0]["price"] = json!(0.0);
    for (book, fields, reason) in [
        (unknown, [("price", "13.2")], "no stop loss"),
        (
            real_row("TRADED"),
            [("stoploss_price", "0")],
            "cancel its leg",
        ),
        (
            real_row("PENDING"),
            [("stoploss_price", "13.5")],
            "below the price",
        ),
    ] {
        let refusal = why(changed(book, &fields).await);
        assert!(refusal.contains(reason), "{fields:?}: {refusal}");
    }
}

#[tokio::test]
async fn a_leg_is_cancelled_by_name_and_a_removed_stop_is_pointed_out() {
    let server = MockServer::start_async().await;
    let client = trading(&server);
    let cancel = |leg: &str| Request::delete(format!("/super/orders/77/{leg}"));
    let stop = client
        .dhan_preview(&cancel("stoploss"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stop.path, "/v2/super/orders/77/STOP_LOSS_LEG");
    assert!(
        stop.note
            .unwrap()
            .contains("position stays open without it")
    );
    assert!(client.dhan_preview(&cancel("all")).await.is_err());
    assert!(
        client
            .dhan_preview(&Request::delete("/super/orders/x/entry"))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn super_orders_are_read_with_their_exits() {
    let server = MockServer::start_async().await;
    let _book = on(
        &server,
        GET,
        "/v2/super/orders",
        super_row("TRADED", "PENDING", "PENDING"),
    )
    .await;
    let all = trading(&server)
        .call(Request::get("/super/orders"))
        .await
        .unwrap();
    let order = &all[0];
    assert_eq!(order["status"], "COMPLETE");
    assert_eq!(order["variety"], "super");
    assert_eq!(order["tag"], "swing");
    assert_eq!(order["target"]["price"], 14.0);
    assert_eq!(order["stoploss"]["price"], 12.5);
    assert_eq!(order["trailing_jump"], 0.1);
}

fn leg(quantity: i64) -> Value {
    json!({
        "exchange": "NSE", "tradingsymbol": "IDEA", "transaction_type": "BUY",
        "product": "CNC", "order_type": "LIMIT", "quantity": quantity, "price": 12.9
    })
}

fn basket(orders: &Value) -> Request {
    Request::post("/basket/orders").form([("orders", orders.to_string())])
}

#[tokio::test]
async fn a_basket_numbers_its_orders_and_gives_each_its_own_reference() {
    let server = MockServer::start_async().await;
    let client = trading(&server);
    let sent = body(&client, &basket(&json!([leg(1), leg(2)])))
        .await
        .unwrap();
    let orders = sent["orders"].as_array().unwrap();
    assert_eq!(
        (&orders[0]["sequence"], &orders[1]["sequence"]),
        (&json!("1"), &json!("2"))
    );
    assert_ne!(orders[0]["correlationId"], orders[1]["correlationId"]);
    assert_eq!(orders[1]["quantity"], 2);
    assert!(orders[0].get("dhanClientId").is_none());

    let sixteen: Vec<Value> = (1..=16).map(leg).collect();
    for (orders, reason) in [
        (json!([]), "1 to 15"),
        (json!(sixteen), "1 to 15"),
        (
            json!([leg(1), leg(0)]),
            "order 2: the order needs a quantity",
        ),
        (json!({}), "a list of orders"),
    ] {
        let refusal = why(body(&client, &basket(&orders)).await);
        assert!(refusal.contains(reason), "{refusal}");
    }
}

/// Places a basket of two. `reply` is Dhan's answer, and `listed` how many of the two
/// its order book holds.
async fn basket_of_two(status: u16, reply: Value, listed: usize) -> (Result<Value>, usize) {
    let server = MockServer::start_async().await;
    let _ip = allow(&server).await;
    let sent: Arc<std::sync::Mutex<Vec<Value>>> = Arc::default();
    let seen = sent.clone();
    let place = server
        .mock_async(move |when, then| {
            when.method(POST).path("/v2/alerts/multi/orders").is_true(
                move |request: &HttpMockRequest| {
                    let body: Value = serde_json::from_slice(request.body_ref()).unwrap();
                    *seen.lock().unwrap() = body["orders"].as_array().unwrap().clone();
                    true
                },
            );
            then.status(status).json_body(reply);
        })
        .await;
    let _why = on(
        &server,
        GET,
        "/v2/orders/12",
        json!({ "orderId": "12", "omsErrorDescription": "Margin short" }),
    )
    .await;
    let _book = server
        .mock_async(move |when, then| {
            when.method(GET).path("/v2/orders");
            then.respond_with(move |_: &HttpMockRequest| {
                let sent = sent.lock().unwrap();
                let rows: Vec<Value> = sent
                    .iter()
                    .take(listed)
                    .zip(21..)
                    .map(|(order, id)| {
                        json!({ "orderId": id.to_string(), "orderStatus": "PENDING",
                                "correlationId": order["correlationId"] })
                    })
                    .collect();
                HttpMockResponse::builder()
                    .status(200)
                    .body(json!(rows).to_string())
                    .build()
            });
        })
        .await;
    let result = trading(&server)
        .call(basket(&json!([leg(1), leg(2)])))
        .await;
    (result, place.calls_async().await)
}

#[tokio::test]
async fn every_order_of_a_basket_is_accounted_for() {
    let ids = |answer: &Value| -> Vec<Value> {
        let orders = answer["orders"].as_array().unwrap().iter();
        orders.map(|order| order["order_id"].clone()).collect()
    };
    // One of two is refused by Dhan.
    let half = json!({ "orders": [
        { "orderId": "12", "orderStatus": "REJECTED", "sequence": "2" },
        { "orderId": "11", "orderStatus": "TRANSIT", "sequence": "1" }
    ]});
    let (answer, _) = basket_of_two(200, half, 0).await;
    let answer = answer.unwrap();
    assert_eq!(ids(&answer), ["11", "12"]);
    assert_eq!(answer["orders"][1]["error"], "Margin short");
    assert!(answer["orders"][0]["error"].is_null());

    // The answer is lost: both, one or none are in the book.
    let (answer, sent) = basket_of_two(504, json!({}), 2).await;
    assert_eq!(
        (ids(&answer.unwrap()), sent),
        (vec![json!("21"), json!("22")], 1)
    );
    let (answer, sent) = basket_of_two(504, json!({}), 1).await;
    let answer = answer.unwrap();
    assert_eq!((ids(&answer), sent), (vec![json!("21"), Value::Null], 1));
    assert_eq!(answer["orders"][1]["status"], "UNKNOWN");
    let (lost, sent) = basket_of_two(504, json!({}), 0).await;
    assert!(matches!(lost, Err(Error::OrderUnknown { .. })), "{lost:?}");
    assert_eq!(sent, 1);

    let all = json!({ "orders": [
        { "orderId": "12", "orderStatus": "REJECTED", "sequence": "1" },
        { "orderId": "12", "orderStatus": "REJECTED", "sequence": "2" }
    ]});
    assert!(why(basket_of_two(200, all, 0).await.0).contains("Margin short"));
}

#[tokio::test(start_paused = true)]
async fn a_basket_counts_as_all_its_orders() {
    let server = MockServer::start();
    let client = trading(&server);
    let start = Instant::now();
    wait_for_turn(&client, 15).await.unwrap();
    assert_eq!(start.elapsed(), Duration::ZERO);
    wait_for_turn(&client, 1).await.unwrap();
    assert!(start.elapsed() >= Duration::from_secs(1));
}

fn conditional(fields: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    let mut form = vec![
        ("type", "ato".to_owned()),
        ("name", "Dip".into()),
        ("lhs_exchange", "NSE".into()),
        ("lhs_tradingsymbol", "IDEA".into()),
        ("lhs_attribute", "LastTradedPrice".into()),
        ("operator", ">=".into()),
        ("rhs_type", "constant".into()),
        ("rhs_constant", "14".into()),
        ("basket", json!([leg(1)]).to_string()),
    ];
    for (key, value) in fields {
        form.retain(|(known, _)| known != key);
        form.push((key, (*value).to_owned()));
    }
    form
}

#[tokio::test]
async fn an_alert_with_orders_becomes_dhans_conditional_order() {
    let server = MockServer::start_async().await;
    let client = trading(&server);
    let of = |fields: &[(&'static str, &str)]| Request::post("/alerts").form(conditional(fields));
    let mut sent = body(&client, &of(&[("expires", "2099-12-31")]))
        .await
        .unwrap();
    let note = sent["condition"]["userNote"].take();
    assert_eq!(tag(note.as_str().unwrap()), Some("Dip"));
    assert_eq!(
        sent,
        json!({
            "dhanClientId": "1000000132",
            "condition": {
                "comparisonType": "PRICE_WITH_VALUE", "exchangeSegment": "NSE_EQ",
                "securityId": "14366", "timeFrame": "DAY", "operator": "GREATER_THAN_EQUAL",
                "comparingValue": 14.0, "expDate": "2099-12-31", "frequency": "ONCE",
                "userNote": null
            },
            "orders": [{
                "transactionType": "BUY", "exchangeSegment": "NSE_EQ", "productType": "CNC",
                "orderType": "LIMIT", "securityId": "14366", "quantity": 1, "validity": "DAY",
                "price": "12.9", "discQuantity": "0", "triggerPrice": "0"
            }]
        })
    );
    // The full screen app sends its orders as a list of additions, with unused zeros.
    let items = json!({ "name": "", "type": "alert", "tags": [], "items": [{
        "type": "insert", "exchange": "NFO", "tradingsymbol": "NIFTY26DEC25000CE", "weight": 0,
        "params": {
            "variety": "regular", "transaction_type": "SELL", "product": "NRML",
            "order_type": "MARKET", "validity": "DAY", "validity_ttl": 0, "quantity": 65,
            "disclosed_quantity": 0, "price": 0.0, "trigger_price": 0.0, "squareoff": 0.0,
            "stoploss": 0.0, "trailing_stoploss": 0.0,
            "gtt": { "target": 0.0, "stoploss": 0.0 }, "tags": []
        }
    }]});
    let index = body(
        &client,
        &of(&[
            ("lhs_exchange", "INDICES"),
            ("lhs_tradingsymbol", "NIFTY 50"),
            ("operator", "crosses-below"),
            ("lhs_attribute", "SMA_20"),
            ("rhs_type", "indicator"),
            ("rhs_attribute", "SMA_50"),
            ("timeframe", "15minute"),
            ("basket", &items.to_string()),
        ]),
    )
    .await
    .unwrap();
    assert_eq!(index["condition"]["exchangeSegment"], "IDX_I");
    assert_eq!(
        index["condition"]["comparisonType"],
        "TECHNICAL_WITH_INDICATOR"
    );
    assert_eq!(index["condition"]["operator"], "CROSSING_DOWN");
    assert_eq!(index["condition"]["timeFrame"], "FIFTEEN_MIN");
    assert_eq!(index["orders"][0]["exchangeSegment"], "NSE_FNO");
    assert_eq!(index["orders"][0]["price"], "0");

    let bracket = items
        .to_string()
        .replace("\"target\":0.0", "\"target\":2.0");
    for (fields, reason) in [
        (&[("lhs_attribute", "VolumeTraded")][..], "not VolumeTraded"),
        (
            &[
                ("lhs_exchange", "NFO"),
                ("lhs_tradingsymbol", "NIFTY26DEC25000CE"),
            ],
            "shares and indices only",
        ),
        (&[("rhs_type", "instrument")], "a price with a value"),
        (&[("rhs_constant", "0")], "above zero"),
        (&[("expires", "2020-01-01")], "has passed"),
        (&[("status", "disabled")], "cannot pause"),
        (&[("basket", &bracket)], "use a super order"),
        (&[("operator", "~")], "the operator is one of"),
    ] {
        let refusal = why(body(&client, &of(fields)).await);
        assert!(refusal.contains(reason), "{fields:?}: {refusal}");
    }
    assert_eq!(INDICATORS.len(), 21);
}

fn stored(status: &str, fired: &str) -> Value {
    json!({
        "alertId": "1100000123", "alertStatus": status, "createdTime": "2026-11-13 09:20:00",
        "triggeredTime": fired, "lastPrice": 12.97,
        "condition": {
            "comparisonType": "PRICE_WITH_VALUE", "exchangeSegment": "NSE_EQ",
            "securityId": "14366", "indicatorName": "", "timeFrame": "DAY",
            "operator": "GREATER_THAN_EQUAL", "comparingValue": 14, "comparingIndicatorName": "",
            "expDate": "2099-12-31", "frequency": "ONCE", "userNote": "Dip-abc123xyz"
        },
        "orders": [
            { "transactionType": "BUY", "exchangeSegment": "NSE_EQ", "productType": "CNC",
              "orderType": "LIMIT", "securityId": "14366", "quantity": 1, "validity": "DAY",
              "price": "14.05", "discQuantity": "0", "triggerPrice": "0" },
            { "transactionType": "BUY", "exchangeSegment": "NSE_EQ", "productType": "CNC",
              "orderType": "MARKET", "securityId": "14366", "quantity": 2, "validity": "DAY",
              "price": "0", "discQuantity": "0", "triggerPrice": "0" }
        ]
    })
}

/// A client whose own alerts are the one named `local-1`.
fn with_own_alerts(server: &MockServer, asked: Arc<std::sync::Mutex<Vec<String>>>) -> TejiClient {
    TejiClient::builder("1000000132")
        .dhan()
        .base_url(server.base_url())
        .trading(TradingSwitch::new(|| true))
        .dhan_instruments(DhanInstrumentLoader::new(|| async {
            Ok(Arc::new(List) as Arc<dyn DhanInstruments>)
        }))
        .local_alerts(LocalStore::new(move |request| {
            asked
                .lock()
                .unwrap()
                .push(format!("{} {}", request.method(), request.path()));
            async { Ok(json!([{ "uuid": "local-1", "status": "enabled" }])) }
        }))
        .access_token(AccessToken::new("jwt").unwrap())
        .build()
        .unwrap()
}

#[tokio::test]
async fn both_kinds_of_alert_come_in_one_list_and_are_kept_apart_after() {
    let server = MockServer::start_async().await;
    let gone = stored("CANCELLED", "");
    let list = on(
        &server,
        GET,
        "/v2/alerts/orders",
        json!([
            stored("ACTIVE", ""),
            stored("TRIGGERED", "2026-11-14 10:00:00"),
            gone
        ]),
    )
    .await;
    let asked: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let client = with_own_alerts(&server, asked.clone());
    let all = client.call(Request::get("/alerts")).await.unwrap();
    let all = all.as_array().unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!(all[0]["uuid"], "local-1");
    assert_eq!(
        (&all[1]["uuid"], &all[1]["name"]),
        (&json!("1100000123"), &json!("Dip"))
    );
    assert_eq!(
        (&all[1]["operator"], &all[1]["status"]),
        (&json!(">="), &json!("enabled"))
    );
    assert_eq!(all[1]["basket"]["items"][0]["tradingsymbol"], "IDEA");
    assert_eq!(
        (&all[2]["alert_count"], &all[2]["status"]),
        (&json!(1), &json!("disabled"))
    );
    // Kite's own type can hold it.
    serde_json::from_value::<crate::Alert>(all[1].clone()).unwrap();

    let own = client
        .call(Request::get("/alerts").query([("local", "1")]))
        .await
        .unwrap();
    assert_eq!(own.as_array().unwrap().len(), 1);
    list.assert_calls_async(1).await;
    let disabled = client
        .call(Request::get("/alerts").query([("status", "disabled")]))
        .await
        .unwrap();
    assert!(
        disabled
            .as_array()
            .unwrap()
            .iter()
            .any(|alert| alert["alert_count"] == 1)
    );
    assert!(
        !disabled
            .as_array()
            .unwrap()
            .iter()
            .any(|alert| alert["name"] == "Dip" && alert["status"] == "enabled")
    );

    // A plain alert places nothing, so it needs no trading and no static IP.
    client
        .call(Request::post("/alerts").form([("type", "simple"), ("name", "x")]))
        .await
        .unwrap();
    client
        .call(Request::delete("/alerts").query([("uuid", "local-1")]))
        .await
        .unwrap();
    assert_eq!(
        asked.lock().unwrap()[3..],
        ["POST /alerts", "DELETE /alerts"]
    );

    let delete = on(
        &server,
        DELETE,
        "/v2/alerts/orders/1100000123",
        json!({ "alertId": "1100000123", "alertStatus": "CANCELLED" }),
    )
    .await;
    client
        .call(Request::delete("/alerts").query([("uuid", "local-1"), ("uuid", "1100000123")]))
        .await
        .unwrap();
    delete.assert_calls_async(1).await;
    assert_eq!(asked.lock().unwrap().len(), 6);
}

#[tokio::test]
async fn a_conditional_order_is_changed_in_place() {
    let server = MockServer::start_async().await;
    let now = on(
        &server,
        GET,
        "/v2/alerts/orders/1100000123",
        stored("ACTIVE", ""),
    )
    .await;
    let client = trading(&server);
    let of = |form: Vec<(&'static str, String)>| Request::put("/alerts/1100000123").form(form);
    // Without a word about the orders or the date, both stay.
    let mut form = conditional(&[("rhs_constant", "15")]);
    form.retain(|(key, _)| *key != "basket");
    let sent = body(&client, &of(form)).await.unwrap();
    assert_eq!(sent["alertId"], "1100000123");
    assert_eq!(sent["condition"]["comparingValue"], 15.0);
    assert_eq!(sent["condition"]["expDate"], "2099-12-31");
    assert_eq!(sent["condition"]["userNote"], "Dip-abc123xyz");
    assert_eq!(sent["orders"].as_array().unwrap().len(), 2);
    assert_eq!(sent["orders"][0]["price"], "14.05");

    let mut update = leg(5);
    update["type"] = json!("update");
    update["id"] = json!(2);
    let edits = json!({ "items": [{ "type": "delete", "id": 1 }, update] });
    let sent = body(&client, &of(conditional(&[("basket", &edits.to_string())])))
        .await
        .unwrap();
    assert_eq!(sent["orders"].as_array().unwrap().len(), 1);
    assert_eq!(sent["orders"][0]["quantity"], 5);

    let plain = why(body(&client, &of(conditional(&[("type", "simple")]))).await);
    assert!(plain.contains("cannot become a plain alert"), "{plain}");
    let pause = why(body(
        &client,
        &of(vec![("status", "disabled".into()), ("type", "ato".into())]),
    )
    .await);
    assert!(pause.contains("cannot pause"), "{pause}");
    now.delete_async().await;
    let _fired = on(
        &server,
        GET,
        "/v2/alerts/orders/1100000123",
        stored("TRIGGERED", "2026-11-14 10:00:00"),
    )
    .await;
    let fired = why(body(&client, &of(conditional(&[]))).await);
    assert!(fired.contains("is TRIGGERED"), "{fired}");
}

#[tokio::test]
async fn a_conditional_order_with_a_lost_answer_is_found_by_its_note() {
    let server = MockServer::start_async().await;
    let _ip = allow(&server).await;
    let note: Arc<std::sync::Mutex<Value>> = Arc::default();
    let seen = note.clone();
    let place = server
        .mock_async(move |when, then| {
            when.method(POST).path("/v2/alerts/orders").is_true(
                move |request: &HttpMockRequest| {
                    let body: Value = serde_json::from_slice(request.body_ref()).unwrap();
                    *seen.lock().unwrap() = body["condition"]["userNote"].clone();
                    true
                },
            );
            then.status(500);
        })
        .await;
    let _book = server
        .mock_async(move |when, then| {
            when.method(GET).path("/v2/alerts/orders");
            then.respond_with(move |_: &HttpMockRequest| {
                let mut row = stored("ACTIVE", "");
                row["condition"]["userNote"] = note.lock().unwrap().clone();
                HttpMockResponse::builder()
                    .status(200)
                    .body(json!([row]).to_string())
                    .build()
            });
        })
        .await;
    let made = trading(&server)
        .call(Request::post("/alerts").form(conditional(&[])))
        .await
        .unwrap();
    assert_eq!(made["uuid"], "1100000123");
    place.assert_calls_async(1).await;
}

#[tokio::test]
async fn the_kill_switch_and_the_exit_say_what_they_do() {
    let server = MockServer::start_async().await;
    let client = trading(&server);
    let switch = |to: &str| Request::post("/killswitch").form([("status", to)]);
    let on_write = client.dhan_preview(&switch("on")).await.unwrap().unwrap();
    assert_eq!(on_write.path, "/v2/killswitch?killSwitchStatus=ACTIVATE");
    assert!(on_write.body.is_none());
    assert!(on_write.note.unwrap().contains("rest of the day"));
    assert!(client.dhan_preview(&switch("maybe")).await.is_err());

    let exit = |form: &[(&str, &str)]| {
        let mut fields = json!({ "intraday": true, "kill_switch": false });
        for (key, value) in form {
            fields[*key] = json!(value);
        }
        Request::post("/pnl-exit").json(fields)
    };
    let sent = body(&client, &exit(&[("profit", "1500"), ("loss", "500")]))
        .await
        .unwrap();
    assert_eq!(
        sent,
        json!({
            "dhanClientId": "1000000132", "profitValue": 1500.0, "lossValue": 500.0,
            "productType": ["INTRADAY"], "enableKillSwitch": false
        })
    );
    for form in [
        &[("profit", "1500")][..],
        &[("profit", "1500"), ("loss", "0")],
    ] {
        assert!(why(body(&client, &exit(form)).await).contains("a profit and a loss"));
    }
    let _state = on(
        &server,
        GET,
        "/v2/pnlExit",
        json!({
            "pnlExitStatus": "ACTIVE", "productType": ["INTRADAY"], "profit": "1500.00",
            "loss": "500.00", "enableKillSwitch": true
        }),
    )
    .await;
    let state = client.call(Request::get("/pnl-exit")).await.unwrap();
    assert_eq!(
        (&state["pnl_exit"], &state["loss"]),
        (&json!("on"), &json!(500.0))
    );
    let _switch = on(
        &server,
        GET,
        "/v2/killswitch",
        json!({ "killSwitchStatus": "INACTIVE" }),
    )
    .await;
    let state = client.call(Request::get("/killswitch")).await.unwrap();
    assert_eq!(state["kill_switch"], "off");
}

/// Everything here is behind the same switch and address check as an order.
#[tokio::test]
async fn nothing_new_gets_past_the_switch_or_the_address_check() {
    let requests = || {
        vec![
            super_order(&[]),
            basket(&json!([leg(1)])),
            Request::post("/alerts").form(conditional(&[])),
            Request::post("/pnl-exit").json(json!({ "intraday": true, "profit": 1, "loss": 1 })),
        ]
    };
    let taking_back = || {
        vec![
            Request::delete("/super/orders/77/entry"),
            Request::delete("/alerts").query([("uuid", "1100000123")]),
            Request::post("/killswitch").form([("status", "on")]),
            Request::delete("/pnl-exit"),
        ]
    };
    let server = MockServer::start_async().await;
    let anything = server
        .mock_async(|when, then| {
            when.path_matches("/v2/(super|alerts|killswitch|pnlExit).*");
            then.json_body(json!({}));
        })
        .await;
    let off = client(&server, TradingSwitch::new(|| false));
    for request in requests().into_iter().chain(taking_back()) {
        assert!(why(off.call(request).await).contains("read-only"));
    }
    let _ip = on(
        &server,
        GET,
        "/v2/ip/getIP",
        json!({ "ordersAllowed": false }),
    )
    .await;
    let on_client = trading(&server);
    for request in requests() {
        assert!(why(on_client.call(request).await).contains("static IP"));
    }
    anything.assert_calls_async(0).await;
    for request in taking_back() {
        on_client.call(request).await.unwrap();
    }
    anything.assert_calls_async(4).await;
}
