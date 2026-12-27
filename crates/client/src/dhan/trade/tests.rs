use super::*;
use crate::dhan::{DhanInstrument, DhanInstrumentLoader, DhanInstruments};
use crate::{
    AccessToken, ConvertPositionParams, Exchange, GttParams, GttTrigger, GttTriggerParams,
    OrderParams, OrderType, PositionType, Product, TransactionType, Validity, Variety,
};
use httpmock::Method::{DELETE, GET, POST, PUT};
use httpmock::{Mock, MockServer};
use std::sync::atomic::{AtomicBool, Ordering};

#[path = "tests/extras.rs"]
mod extras;
#[path = "tests/insights.rs"]
mod insights;
#[path = "tests/us.rs"]
mod us;

const LIST: [(&str, u32); 5] = [
    ("NSE:IDEA", 14_366 * 16 + 1),
    ("NFO:NIFTY26DEC25000CE", 42_528 * 16 + 2),
    ("CDS:USDINR26DECFUT", 77 * 16 + 3),
    ("MCX:GOLDM27JANFUT", 440_000 * 16 + 5),
    ("NSE:NIFTY 50", 13 * 16),
];

struct List;

impl DhanInstruments for List {
    fn by_token(&self, token: u32) -> Option<DhanInstrument> {
        let (name, token) = LIST.into_iter().find(|row| row.1 == token)?;
        let (exchange, tradingsymbol) = name.split_once(':')?;
        Some(DhanInstrument {
            token,
            exchange: exchange.into(),
            tradingsymbol: tradingsymbol.into(),
            kind: if name.starts_with("NSE") {
                "EQUITY"
            } else {
                ""
            },
        })
    }
    fn token(&self, name: &str) -> Option<u32> {
        Some(LIST.into_iter().find(|row| row.0 == name)?.1)
    }
    fn fno_shares(&self) -> Vec<DhanInstrument> {
        ["IDEA", "INFY", "SBIN"]
            .into_iter()
            .zip(1..)
            .map(|(name, id)| DhanInstrument {
                token: id * 16 + 1,
                exchange: "NSE".into(),
                tradingsymbol: name.into(),
                kind: "EQUITY",
            })
            .collect()
    }
    fn next_expiry(&self, kind: &str) -> Option<String> {
        (kind == "OPTSTK").then(|| "2026-12-29".into())
    }
}

fn client(server: &MockServer, switch: TradingSwitch) -> TejiClient {
    TejiClient::builder("1000000132")
        .dhan()
        .base_url(server.base_url())
        .trading(switch)
        .dhan_instruments(DhanInstrumentLoader::new(|| async {
            Ok(Arc::new(List) as Arc<dyn DhanInstruments>)
        }))
        .access_token(AccessToken::new("jwt").unwrap())
        .build()
        .unwrap()
}

fn trading(server: &MockServer) -> TejiClient {
    client(server, TradingSwitch::new(|| true))
}

/// Dhan accepts orders from here.
async fn allow(server: &MockServer) -> Mock<'_> {
    server
        .mock_async(|when, then| {
            when.method(GET).path("/v2/ip/getIP");
            then.json_body(json!({
                "primaryIP": "10.0.0.1", "detectedIP": "10.0.0.1",
                "ipMatchStatus": "PRIMARY_MATCH", "ordersAllowed": true
            }));
        })
        .await
}

fn buy() -> OrderParams {
    OrderParams::new()
        .exchange(Exchange::Nse)
        .tradingsymbol("IDEA")
        .transaction_type(TransactionType::Buy)
        .order_type(OrderType::Limit)
        .product(Product::Cnc)
        .quantity(10)
        .price(12.9)
}

async fn body(client: &TejiClient, request: &Request) -> Result<Value> {
    Ok(client
        .dhan_preview(request)
        .await?
        .expect("an order request")
        .body
        .unwrap_or_default())
}

fn why(result: Result<Value>) -> String {
    match result {
        Err(Error::Refused(why)) => why,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[tokio::test]
async fn an_order_reaches_dhan_in_its_own_words() {
    let server = MockServer::start_async().await;
    let ip = allow(&server).await;
    let place = server
        .mock_async(|when, then| {
            when.method(POST)
                .path("/v2/orders")
                .header("access-token", "jwt")
                .json_body_includes(
                    json!({
                        "dhanClientId": "1000000132", "transactionType": "BUY",
                        "exchangeSegment": "NSE_EQ", "productType": "CNC", "orderType": "LIMIT",
                        "validity": "DAY", "securityId": "14366", "quantity": 10,
                        "disclosedQuantity": 0, "price": 12.9, "triggerPrice": 0.0,
                        "afterMarketOrder": false
                    })
                    .to_string(),
                );
            then.json_body(json!({ "orderId": "112111182198", "orderStatus": "TRANSIT" }));
        })
        .await;
    let client = trading(&server);
    for _ in 0..2 {
        let placed = client.place_order(Variety::Regular, buy()).await.unwrap();
        assert_eq!(placed.order_id, "112111182198");
        assert!(placed.children.is_empty());
    }
    place.assert_calls_async(2).await;
    ip.assert_calls_async(1).await;
}

#[tokio::test]
async fn each_kind_of_order_maps_to_dhans_fields() {
    let server = MockServer::start_async().await;
    let client = trading(&server);
    let option = OrderParams::new()
        .exchange(Exchange::Nfo)
        .tradingsymbol("NIFTY26DEC25000CE")
        .transaction_type(TransactionType::Sell)
        .product(Product::Nrml)
        .quantity(1_800);
    let cases = [
        (
            Variety::Regular,
            buy()
                .order_type(OrderType::SlM)
                .trigger_price(13.1)
                .product(Product::Mis)
                .market_protection(-1.0),
            "/v2/orders",
            json!({ "orderType": "STOP_LOSS_MARKET", "price": 0.0, "triggerPrice": 13.1,
                    "productType": "INTRADAY" }),
        ),
        (
            Variety::Regular,
            option
                .clone()
                .order_type(OrderType::Sl)
                .price(90.0)
                .trigger_price(91.0)
                .validity(Validity::Ioc)
                .autoslice(true),
            "/v2/orders/slicing",
            json!({ "orderType": "STOP_LOSS", "price": 90.0, "triggerPrice": 91.0,
                    "productType": "MARGIN", "exchangeSegment": "NSE_FNO", "securityId": "42528",
                    "transactionType": "SELL", "validity": "IOC", "quantity": 1_800 }),
        ),
        (
            Variety::Amo,
            buy().product(Product::Mtf).disclosed_quantity(4),
            "/v2/orders",
            json!({ "afterMarketOrder": true, "amoTime": "OPEN", "productType": "MTF",
                    "disclosedQuantity": 4 }),
        ),
    ];
    for (variety, params, path, wanted) in cases {
        let request = client.place_order(variety, params).request().clone();
        let write = client.dhan_preview(&request).await.unwrap().unwrap();
        assert_eq!(write.path, path);
        let body = write.body.unwrap();
        for (key, value) in wanted.as_object().unwrap() {
            assert_eq!(body[key], *value, "{key} in {body}");
        }
        assert_eq!(
            write.note.is_some(),
            body["orderType"] == "STOP_LOSS_MARKET",
            "only a market order is price protected"
        );
    }
}

#[tokio::test]
async fn nothing_leaves_while_trading_is_off() {
    let server = MockServer::start_async().await;
    let any = server
        .mock_async(|_, then| {
            then.status(200).json_body(json!({}));
        })
        .await;
    let trigger = GttParams::new(
        "IDEA",
        Exchange::Nse,
        12.0,
        TransactionType::Buy,
        GttTrigger::Single(GttTriggerParams::new(11.0, 11.0, 1)),
    );
    let convert = ConvertPositionParams::new(
        Exchange::Nse,
        "IDEA",
        Product::Mis,
        Product::Cnc,
        PositionType::Day,
        TransactionType::Buy,
        1,
    );
    let without_switch = TejiClient::builder("1000000132")
        .dhan()
        .base_url(server.base_url())
        .access_token(AccessToken::new("jwt").unwrap())
        .build()
        .unwrap();
    for client in [
        client(&server, TradingSwitch::new(|| false)),
        without_switch,
    ] {
        for request in [
            client
                .place_order(Variety::Regular, buy())
                .request()
                .clone(),
            client
                .modify_order(Variety::Regular, "1", OrderParams::new().price(1.0))
                .request()
                .clone(),
            client
                .cancel_order(Variety::Regular, "1", None)
                .request()
                .clone(),
            client.place_gtt(trigger.clone()).request().clone(),
            client.modify_gtt(1, trigger.clone()).request().clone(),
            client.delete_gtt(1).request().clone(),
            client.convert_position(convert.clone()).request().clone(),
        ] {
            assert_eq!(why(client.call(request).await), READ_ONLY);
        }
    }
    any.assert_calls_async(0).await;
}

#[tokio::test]
async fn turning_trading_off_stops_an_order_on_its_way() {
    let server = MockServer::start_async().await;
    let _ip = allow(&server).await;
    let place = server
        .mock_async(|when, then| {
            when.method(POST);
            then.json_body(json!({ "orderId": "1", "orderStatus": "TRANSIT" }));
        })
        .await;
    // On when the order starts, off by the time it would leave.
    let first = AtomicBool::new(true);
    let client = client(
        &server,
        TradingSwitch::new(move || first.swap(false, Ordering::Relaxed)),
    );
    let request = client
        .place_order(Variety::Regular, buy())
        .request()
        .clone();
    assert_eq!(why(client.call(request).await), READ_ONLY);
    place.assert_calls_async(0).await;
}

#[tokio::test]
async fn dhans_no_to_this_address_stops_orders_and_not_cancellations() {
    for (status, reply, wanted) in [
        (
            200,
            json!({ "detectedIP": "10.0.0.9", "ipMatchStatus": "NOT_CONFIGURED", "ordersAllowed": false }),
            "your account has none set. This computer's address is 10.0.0.9",
        ),
        (
            200,
            json!({ "primaryIP": "10.0.0.1", "secondaryIP": "10.0.0.2", "detectedIP": "10.0.0.9",
                    "ipMatchStatus": "MISMATCH", "ordersAllowed": false }),
            "only from 10.0.0.1 or 10.0.0.2, and this computer's address is 10.0.0.9",
        ),
        (500, json!({}), "could not check your static IP"),
    ] {
        let server = MockServer::start_async().await;
        let _ip = server
            .mock_async(|when, then| {
                when.method(GET).path("/v2/ip/getIP");
                then.status(status).json_body(reply);
            })
            .await;
        let place = server
            .mock_async(|when, then| {
                when.method(POST);
                then.json_body(json!({ "orderId": "1", "orderStatus": "TRANSIT" }));
            })
            .await;
        let cancel = server
            .mock_async(|when, then| {
                when.method(DELETE).path("/v2/orders/77");
                then.json_body(json!({ "orderId": "77", "orderStatus": "CANCELLED" }));
            })
            .await;
        let client = trading(&server);
        let request = client
            .place_order(Variety::Regular, buy())
            .request()
            .clone();
        let said = why(client.call(request).await);
        assert!(said.contains(wanted), "{said}");
        place.assert_calls_async(0).await;
        let cancelled = client
            .cancel_order(Variety::Regular, "77", None)
            .await
            .unwrap();
        assert_eq!(cancelled.order_id, "77");
        cancel.assert_calls_async(1).await;
    }
}

/// The reply in Dhan's docs has no yes or no in it.
#[tokio::test]
async fn an_address_that_dhan_says_nothing_about_is_left_to_dhan() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(GET).path("/v2/ip/getIP");
            then.json_body(json!({ "primaryIP": "10.0.0.1" }));
        })
        .await;
    assert_eq!(
        trading(&server).dhan_order_ip().await.unwrap().problem(),
        None
    );
}

#[tokio::test]
async fn an_order_dhan_cannot_take_is_refused_before_it_is_sent() {
    let server = MockServer::start_async().await;
    let any = server
        .mock_async(|_, then| {
            then.json_body(json!({}));
        })
        .await;
    let client = trading(&server);
    let on = |exchange, symbol: &str| buy().exchange(exchange).tradingsymbol(symbol);
    for (variety, params, wanted) in [
        (Variety::Iceberg, buy(), "no iceberg orders"),
        (Variety::Co, buy(), "no co orders"),
        (Variety::Auction, buy(), "no auction orders"),
        (Variety::Regular, buy().iceberg_legs(2), "iceberg"),
        (Variety::Regular, buy().auction_number("1"), "auction"),
        (Variety::Regular, buy().squareoff(1.0), "bracket"),
        (
            Variety::Regular,
            buy().validity(Validity::Ttl).validity_ttl(5),
            "minutes",
        ),
        (Variety::Regular, buy().validity(Validity::Ttl), "TTL"),
        (Variety::Regular, buy().market_protection(2.0), "itself"),
        (
            Variety::Regular,
            buy().product(Product::Nrml),
            "no NRML for shares",
        ),
        (Variety::Regular, buy().quantity(0), "quantity above zero"),
        (Variety::Regular, buy().price(0.0), "price above zero"),
        (
            Variety::Regular,
            buy().order_type(OrderType::Sl),
            "trigger price above zero",
        ),
        (Variety::Regular, buy().disclosed_quantity(3), "above 30%"),
        (
            Variety::Regular,
            buy().disclosed_quantity(11),
            "above the whole",
        ),
        (Variety::Regular, buy().tag("a/b"), "a tag can have"),
        (Variety::Regular, buy().tag("a b"), "a tag can have"),
        (
            Variety::Regular,
            on(Exchange::Nse, "NOPE"),
            "not in Dhan's instrument list",
        ),
        (
            Variety::Regular,
            on(Exchange::Nse, "NIFTY 50"),
            "cannot be traded",
        ),
        (
            Variety::Regular,
            on(Exchange::Nfo, "NIFTY26DEC25000CE"),
            "no CNC for contracts",
        ),
        (
            Variety::Regular,
            on(Exchange::Cds, "USDINR26DECFUT"),
            "currency",
        ),
        (
            Variety::Regular,
            on(Exchange::Mcx, "GOLDM27JANFUT"),
            "lots or units",
        ),
    ] {
        let request = client.place_order(variety, params).request().clone();
        let said = why(body(&client, &request).await);
        assert!(said.contains(wanted), "wanted {wanted:?}: {said}");
        assert_eq!(
            why(client.call(request).await),
            said,
            "sending says the same"
        );
    }
    for id in ["", "..", "1/2", "all", "all?x=1"] {
        let request = Request::delete(format!("/orders/regular/{id}"));
        assert!(client.call(request).await.is_err(), "{id}");
    }
    // Dhan's own write paths have no way around the checks.
    for request in [
        Request::post("/v2/orders").json(json!({})),
        Request::delete("/v2/positions"),
        Request::post("/v2/killswitch"),
    ] {
        assert!(matches!(
            client.call(request).await,
            Err(Error::NotConverted { .. })
        ));
    }
    any.assert_calls_async(0).await;
}

#[tokio::test]
async fn a_change_sends_the_whole_order_with_its_full_quantity() {
    let server = MockServer::start_async().await;
    let _ip = allow(&server).await;
    let order = |id: &str, status: &str, segment: &str, leg: &str| {
        json!([{ "orderId": id, "orderStatus": status, "exchangeSegment": segment, "legName": leg,
                 "orderType": "STOP_LOSS", "validity": "DAY", "quantity": 100, "filledQty": 40,
                 "remainingQuantity": 60, "disclosedQuantity": 0, "price": 12.0,
                 "triggerPrice": 11.5 }])
    };
    for (id, status, segment, leg) in [
        ("1", "PART_TRADED", "NSE_EQ", "NA"),
        ("2", "TRADED", "NSE_EQ", "NA"),
        ("3", "PENDING", "MCX_COMM", ""),
        ("4", "PENDING", "NSE_EQ", "STOP_LOSS_LEG"),
        ("5", "MODIFIED", "NSE_EQ", "NA"),
    ] {
        server
            .mock_async(|when, then| {
                when.method(GET).path(format!("/v2/orders/{id}"));
                then.json_body(order(id, status, segment, leg));
            })
            .await;
    }
    let client = trading(&server);
    let change = |id: &str, params: OrderParams| {
        client
            .modify_order(Variety::Regular, id, params)
            .request()
            .clone()
    };
    let new_price = OrderParams::new().price(12.5);
    assert_eq!(
        body(&client, &change("1", new_price.clone()))
            .await
            .unwrap(),
        json!({ "dhanClientId": "1000000132", "orderId": "1", "orderType": "STOP_LOSS",
                "legName": "NA", "quantity": 100, "price": 12.5, "disclosedQuantity": 0,
                "triggerPrice": 11.5, "validity": "DAY" })
    );
    assert!(body(&client, &change("5", new_price.clone())).await.is_ok());
    let to_market = body(
        &client,
        &change(
            "1",
            OrderParams::new()
                .order_type(OrderType::Market)
                .quantity(80),
        ),
    )
    .await
    .unwrap();
    assert_eq!(
        (
            &to_market["price"],
            &to_market["triggerPrice"],
            &to_market["quantity"]
        ),
        (&json!(0.0), &json!(0.0), &json!(80))
    );
    // The price of an MCX order may change. Its quantity unit is what is unknown.
    assert_eq!(
        body(&client, &change("3", new_price.clone()))
            .await
            .unwrap()["quantity"],
        100
    );
    for (id, params, wanted) in [
        ("2", new_price.clone(), "is TRADED"),
        ("3", OrderParams::new().quantity(2), "lots or units"),
        ("4", new_price.clone(), "super order"),
    ] {
        let said = why(body(&client, &change(id, params)).await);
        assert!(said.contains(wanted), "{said}");
    }
    let put = server
        .mock_async(|when, then| {
            when.method(PUT)
                .path("/v2/orders/1")
                .json_body_includes(json!({ "quantity": 100, "price": 12.5 }).to_string());
            then.json_body(json!({ "orderId": "1", "orderStatus": "TRANSIT" }));
        })
        .await;
    let changed = client.call(change("1", new_price)).await.unwrap();
    assert_eq!(changed["order_id"], "1");
    put.assert_calls_async(1).await;
}

/// Dhan's book, holding an order with the reference that the placed one carried.
async fn lost_answer(
    book: &'static str,
    status: u16,
    reply: &str,
    listed: bool,
) -> (Result<Value>, usize) {
    let server = MockServer::start_async().await;
    let _ip = allow(&server).await;
    let sent: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let seen = sent.clone();
    let reply = reply.to_owned();
    let place = server
        .mock_async(move |when, then| {
            when.method(POST).path(book).is_true(move |request| {
                let body: Value = serde_json::from_slice(request.body_ref()).unwrap();
                let reference = body["correlationId"].as_str().unwrap().to_owned();
                seen.lock().unwrap().push(reference);
                true
            });
            then.status(status).body(reply);
        })
        .await;
    let _book = server
        .mock_async(move |when, then| {
            when.method(GET).path(book);
            then.respond_with(move |_: &httpmock::HttpMockRequest| {
                let reference = if listed {
                    sent.lock().unwrap()[0].clone()
                } else {
                    "someone.else00000".into()
                };
                httpmock::HttpMockResponse::builder()
                    .status(200)
                    .body(
                        json!([
                            { "orderId": "8", "orderStatus": "TRADED", "correlationId": "NA" },
                            { "orderId": "9", "orderStatus": "PENDING", "correlationId": reference }
                        ])
                        .to_string(),
                    )
                    .build()
            });
        })
        .await;
    let client = trading(&server);
    let request = if book == "/v2/orders" {
        client
            .place_order(Variety::Regular, buy())
            .request()
            .clone()
    } else {
        us::order("BUY", &[("amount", "50")])
    };
    let result = client.call(request).await;
    (result, place.calls_async().await)
}

#[tokio::test]
async fn an_order_with_a_lost_answer_is_looked_up_and_never_sent_again() {
    for (status, reply) in [
        (500, r#"{"errorCode":"DH-908","errorMessage":"Internal"}"#),
        (504, "<html>gateway timeout</html>"),
        (200, "not json"),
        (200, ""),
        (200, "{}"),
    ] {
        let (found, sent) = lost_answer("/v2/orders", status, reply, true).await;
        assert_eq!(found.unwrap()["order_id"], "9", "{status} {reply}");
        assert_eq!(sent, 1);
        let (missing, sent) = lost_answer("/v2/orders", status, reply, false).await;
        assert!(
            matches!(&missing, Err(Error::OrderUnknown { reference, .. }) if reference.starts_with("teji-")),
            "{missing:?}"
        );
        assert_eq!(sent, 1);
    }
    // A clear no is not a lost answer.
    let (refusal, sent) = lost_answer(
        "/v2/orders",
        400,
        r#"{"errorCode":"DH-906","errorMessage":"Market is closed"}"#,
        true,
    )
    .await;
    assert!(
        refusal
            .unwrap_err()
            .to_string()
            .contains("Market is closed")
    );
    assert_eq!(sent, 1);
    let (found, sent) = lost_answer("/v2/globalstocks/orders", 504, "", true).await;
    assert_eq!((found.unwrap()["order_id"].as_str(), sent), (Some("9"), 1));
}

#[tokio::test]
async fn a_redirect_is_not_followed_with_an_order() {
    let server = MockServer::start_async().await;
    let _ip = allow(&server).await;
    let place = server
        .mock_async(|when, then| {
            when.method(POST).path("/v2/orders");
            then.status(307).header("location", "/elsewhere");
        })
        .await;
    let elsewhere = server
        .mock_async(|when, then| {
            when.path("/elsewhere");
            then.json_body(json!({ "orderId": "1", "orderStatus": "TRANSIT" }));
        })
        .await;
    let client = trading(&server);
    assert!(client.place_order(Variety::Regular, buy()).await.is_err());
    place.assert_calls_async(1).await;
    elsewhere.assert_calls_async(0).await;
}

#[tokio::test]
async fn slices_and_rejections_are_told_apart() {
    let slices = |rows: Value| async move {
        let server = MockServer::start_async().await;
        let _ip = allow(&server).await;
        server
            .mock_async(|when, then| {
                when.method(POST).path("/v2/orders/slicing");
                then.json_body(rows);
            })
            .await;
        server
            .mock_async(|when, then| {
                when.method(GET).path("/v2/orders/2");
                then.json_body(json!({ "orderId": "2", "omsErrorDescription": "Margin short" }));
            })
            .await;
        let client = trading(&server);
        let request = client
            .place_order(Variety::Regular, buy().autoslice(true))
            .request()
            .clone();
        client.call(request).await
    };
    let some = slices(json!([
        { "orderId": "2", "orderStatus": "REJECTED" },
        { "orderId": "1", "orderStatus": "PENDING" },
        { "orderId": "3", "orderStatus": "TRANSIT" }
    ]))
    .await
    .unwrap();
    assert_eq!(some["order_id"], "1", "an accepted slice comes first");
    assert_eq!(some["children"][0]["order_id"], "3");
    assert_eq!(some["children"][1]["error"]["message"], "Margin short");
    let none = slices(json!([{ "orderId": "2", "orderStatus": "REJECTED" }])).await;
    assert_eq!(why(none), "Dhan rejected order 2: Margin short");
    let short = json!([{
        "orderId": "2", "orderStatus": "REJECTED",
        "omsErrorDescription": "RMS: Insufficient Holding Quantity"
    }]);
    let short = why(slices(short).await);
    assert!(
        short.ends_with("Quantity; if you have not approved these shares for sale today, run `teji edis approve`"),
        "{short}"
    );
}

#[tokio::test]
async fn a_position_converts_even_when_dhan_answers_with_no_body() {
    let server = MockServer::start_async().await;
    let _ip = allow(&server).await;
    let convert = server
        .mock_async(|when, then| {
            when.method(POST)
                .path("/v2/positions/convert")
                .json_body(json!({
                    "dhanClientId": "1000000132", "fromProductType": "INTRADAY",
                    "exchangeSegment": "NSE_EQ", "positionType": "SHORT", "securityId": "14366",
                    "convertQty": 5, "toProductType": "CNC"
                }));
            then.status(202);
        })
        .await;
    let params = ConvertPositionParams::new(
        Exchange::Nse,
        "IDEA",
        Product::Mis,
        Product::Cnc,
        PositionType::Day,
        TransactionType::Sell,
        5,
    );
    let client = trading(&server);
    assert!(client.convert_position(params).await.unwrap());
    let to_mtf = ConvertPositionParams::new(
        Exchange::Nse,
        "IDEA",
        Product::Mis,
        Product::Mtf,
        PositionType::Day,
        TransactionType::Buy,
        5,
    );
    let refusal = why(client
        .call(client.convert_position(to_mtf).request().clone())
        .await);
    assert!(refusal.contains("not MTF"), "{refusal}");
    convert.assert_calls_async(1).await;
}

fn trigger(side: TransactionType, trigger: GttTrigger) -> GttParams {
    GttParams::new("IDEA", Exchange::Nse, 12.0, side, trigger)
}

fn leg(at: f64) -> GttTriggerParams {
    GttTriggerParams::new(at, at, 7)
}

#[tokio::test]
async fn a_forever_order_has_one_leg_and_says_when_a_sale_needs_ddpi() {
    let server = MockServer::start_async().await;
    let _ip = allow(&server).await;
    server
        .mock_async(|when, then| {
            when.method(GET).path("/v2/profile");
            then.json_body(json!({ "dhanClientId": "1000000132", "ddpi": "Deactive" }));
        })
        .await;
    let place =
        server
            .mock_async(|when, then| {
                when.method(POST).path("/v2/forever/orders").json_body_includes(
                json!({
                    "dhanClientId": "1000000132", "orderFlag": "SINGLE", "transactionType": "SELL",
                    "exchangeSegment": "NSE_EQ", "productType": "CNC", "orderType": "LIMIT",
                    "validity": "DAY", "securityId": "14366", "quantity": 7, "price": 11.0,
                    "triggerPrice": 11.0
                })
                .to_string(),
            );
                then.json_body(json!({ "orderId": "5132208051112", "orderStatus": "PENDING" }));
            })
            .await;
    let client = trading(&server);
    let sell = trigger(TransactionType::Sell, GttTrigger::Single(leg(11.0)));
    let request = client.place_gtt(sell).request().clone();
    let preview = client.dhan_preview(&request).await.unwrap().unwrap();
    assert!(preview.note.unwrap().contains("DDPI"));
    assert_eq!(
        client.call(request).await.unwrap()["trigger_id"],
        5_132_208_051_112_i64
    );
    place.assert_calls_async(1).await;

    let buy = trigger(TransactionType::Buy, GttTrigger::Single(leg(11.0)));
    let request = client.place_gtt(buy).request().clone();
    assert_eq!(
        client.dhan_preview(&request).await.unwrap().unwrap().note,
        None
    );

    for (kind, wanted) in [
        (
            GttTrigger::TwoLeg {
                lower: leg(11.0),
                upper: leg(13.0),
            },
            "which leg is the stop loss",
        ),
        (
            GttTrigger::TrailingSingle {
                leg: leg(11.0),
                trailing_points: 1.0,
            },
            "no trailing",
        ),
    ] {
        let request = client
            .place_gtt(trigger(TransactionType::Sell, kind))
            .request()
            .clone();
        let said = why(client.call(request).await);
        assert!(said.contains(wanted), "{said}");
    }
    place.assert_calls_async(1).await;
}

#[tokio::test]
async fn a_forever_order_changes_only_what_dhan_can_change() {
    let server = MockServer::start_async().await;
    let _ip = allow(&server).await;
    let row = |id: &str, kind: &str, status: &str, leg: &str, side: &str| {
        json!({ "orderId": id, "orderType": kind, "orderStatus": status, "legName": leg,
                "transactionType": side, "exchangeSegment": "NSE_EQ", "securityId": "14366",
                "productType": "CNC", "quantity": 7, "price": 11.0, "triggerPrice": 11.0 })
    };
    server
        .mock_async(|when, then| {
            when.method(GET).path("/v2/forever/orders");
            then.json_body(json!([
                row("1", "SINGLE", "PENDING", "ENTRY_LEG", "BUY"),
                row("2", "OCO", "PENDING", "TARGET_LEG", "BUY"),
                row("2", "OCO", "PENDING", "STOP_LOSS_LEG", "BUY"),
                row("3", "SINGLE", "TRADED", "NA", "BUY"),
                row("4", "SINGLE", "CONFIRM", "NA", "SELL"),
            ]));
        })
        .await;
    let put = server
        .mock_async(|when, then| {
            when.method(PUT)
                .path("/v2/forever/orders/1")
                .json_body(json!({
                    "dhanClientId": "1000000132", "orderId": "1", "orderFlag": "SINGLE",
                    "orderType": "LIMIT", "legName": "ENTRY_LEG", "quantity": 7,
                    "disclosedQuantity": 0, "price": 10.5, "triggerPrice": 10.5, "validity": "DAY"
                }));
            then.json_body(json!({ "orderId": "1", "orderStatus": "PENDING" }));
        })
        .await;
    let client = trading(&server);
    let change = trigger(TransactionType::Buy, GttTrigger::Single(leg(10.5)));
    assert_eq!(
        client
            .modify_gtt(1, change.clone())
            .await
            .unwrap()
            .trigger_id,
        1
    );
    put.assert_calls_async(1).await;
    for (id, wanted) in [
        (2, "which leg is the stop loss"),
        (3, "is TRADED"),
        (4, "cannot change the instrument, side or product"),
        (5, "no forever order 5"),
    ] {
        let request = client.modify_gtt(id, change.clone()).request().clone();
        let said = why(client.call(request).await);
        assert!(said.contains(wanted), "{said}");
    }
    let delete = server
        .mock_async(|when, then| {
            when.method(DELETE).path("/v2/forever/orders/2");
            then.json_body(json!({ "orderId": "2", "orderStatus": "CANCELLED" }));
        })
        .await;
    assert_eq!(client.delete_gtt(2).await.unwrap().trigger_id, 2);
    delete.assert_calls_async(1).await;
}

#[tokio::test]
async fn margins_are_questions_that_work_in_the_read_only_mode() {
    let server = MockServer::start_async().await;
    let single = server
        .mock_async(|when, then| {
            when.method(POST).path("/v2/margincalculator").json_body(json!({
                "dhanClientId": "1000000132", "exchangeSegment": "NSE_EQ", "transactionType": "BUY",
                "quantity": 10, "productType": "CNC", "securityId": "14366", "price": 12.97,
                "triggerPrice": 0.0
            }));
            then.json_body(json!({
                "totalMargin": 129.7, "spanMargin": 0.0, "exposureMargin": 0.0,
                "availableBalance": 100.0, "variableMargin": 129.7, "insufficientBalance": 29.7,
                "brokerage": 0.0, "leverage": "1.00"
            }));
        })
        .await;
    let multi = server
        .mock_async(|when, then| {
            when.method(POST)
                .path("/v2/margincalculator/multi")
                .json_body_includes(json!({ "includePosition": "true" }).to_string());
            then.json_body(json!({ "totalMargin": 129.7, "equityMargin": 129.7 }));
        })
        .await;
    let client = client(&server, TradingSwitch::new(|| false));
    let order = json!([{ "exchange": "NSE", "tradingsymbol": "IDEA", "transaction_type": "BUY",
                         "product": "CNC", "order_type": "LIMIT", "variety": "regular",
                         "quantity": 10, "price": 12.97 }]);
    let one = client
        .call(Request::post("/margins/orders").json(order.clone()))
        .await
        .unwrap();
    assert_eq!(one[0]["total"], 129.7);
    assert_eq!(one[0]["short_by"], 29.7);
    assert_eq!(one[0]["leverage"], 1.0);
    let all = client
        .call(
            Request::post("/margins/basket")
                .query([("consider_positions", "true")])
                .json(order.clone()),
        )
        .await
        .unwrap();
    assert_eq!(all["final"]["total"], 129.7);
    single.assert_calls_async(1).await;
    multi.assert_calls_async(1).await;
    let charges = client
        .call(Request::post("/charges/orders").json(order))
        .await;
    assert!(why(charges).contains("does not give charges"));
}

#[tokio::test(start_paused = true)]
async fn orders_keep_within_dhans_limits() {
    let server = MockServer::start();
    let client = trading(&server);
    let start = Instant::now();
    for _ in 0..25 {
        wait_for_turn(&client, 1).await.unwrap();
    }
    let taken = start.elapsed();
    assert!(taken >= Duration::from_secs(2), "ten a second: {taken:?}");
    // The minute's limit is a long wait, so it is said instead.
    let mut sent = 25;
    let refusal = loop {
        match wait_for_turn(&client, 1).await {
            Ok(()) => sent += 1,
            Err(refusal) => break refusal,
        }
    };
    assert_eq!(sent, 250);
    assert!(refusal.to_string().contains("order limit is reached"));
    tokio::time::sleep(Duration::from_secs(60)).await;
    wait_for_turn(&client, 1).await.unwrap();
}

#[test]
fn a_reference_is_unique_and_gives_the_users_tag_back() {
    let (one, two) = (
        new_reference(Some("swing-1")).unwrap(),
        new_reference(Some("swing-1")).unwrap(),
    );
    assert_ne!(one, two);
    assert!(new_reference(Some(&"x".repeat(20))).unwrap().len() <= 30);
    assert_eq!(tag(&one), Some("swing-1"));
    assert_eq!(tag(&new_reference(None).unwrap()), None);
    assert_eq!(tag("from.another.app"), Some("from.another.app"));
}
