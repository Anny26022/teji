use super::extras::on;
use super::*;

pub(super) fn order(side: &str, fields: &[(&'static str, &str)]) -> Request {
    let first = [("transaction_type", side), ("security_id", "10003455")];
    Request::post("/us/orders").form(first.into_iter().chain(fields.iter().copied()))
}

#[tokio::test]
async fn the_fields_that_are_given_decide_the_kind_of_a_us_order() {
    let server = MockServer::start_async().await;
    let client = trading(&server);
    for (fields, kind, numbers) in [
        (&[("quantity", "0.5")][..], "MARKET", [0.5, 0.0, 0.0, 0.0]),
        (&[("amount", "50")], "AMOUNT", [0.0, 50.0, 0.0, 0.0]),
        (
            &[("quantity", "1"), ("price", "12.3")],
            "LIMIT",
            [1.0, 0.0, 12.3, 0.0],
        ),
        (
            &[("quantity", "1"), ("trigger_price", "12")],
            "STOP_LOSS_MARKET",
            [1.0, 0.0, 0.0, 12.0],
        ),
        (
            &[
                ("quantity", "1"),
                ("price", "12.3"),
                ("trigger_price", "12"),
            ],
            "STOP_LOSS",
            [1.0, 0.0, 12.3, 12.0],
        ),
    ] {
        let sent = body(&client, &order("BUY", fields)).await.unwrap();
        assert_eq!(sent["orderType"], kind);
        assert_eq!(sent["securityId"], "10003455");
        assert_eq!(sent["afterMarketOrder"], false);
        let keys = ["quantity", "amount", "price", "triggerPrice"];
        assert_eq!(keys.map(|key| sent[key].as_f64().unwrap()), numbers);
    }
    for fields in [
        &[][..],
        &[("quantity", "0")],
        &[("quantity", "1"), ("amount", "50")],
        &[("amount", "50"), ("price", "12")],
        &[("quantity", "1"), ("price", "0")],
    ] {
        why(body(&client, &order("SELL", fields)).await);
    }
    why(body(&client, &order("HOLD", &[("quantity", "1")])).await);
}

#[tokio::test]
async fn a_us_order_leaves_the_address_to_dhan_and_still_needs_trading_on() {
    let server = MockServer::start_async().await;
    let place = on(
        &server,
        POST,
        "/v2/globalstocks/orders",
        json!({ "orderId": "12", "orderStatus": "TRANSIT" }),
    )
    .await;
    let off = client(&server, TradingSwitch::new(|| false));
    let request = order("BUY", &[("amount", "50")]);
    why(off.call(request.clone()).raw().await);
    place.assert_calls_async(0).await;
    // There is no answer about the address here, so asking for it would fail.
    let placed: Value = trading(&server).call(request).raw().await.unwrap();
    assert_eq!(
        (&placed["order_id"], &placed["variety"]),
        (&json!("12"), &json!("us"))
    );
    place.assert_calls_async(1).await;
}

#[tokio::test]
async fn a_rejected_us_order_says_why_from_its_own_book() {
    let server = MockServer::start_async().await;
    let rejected = json!({ "orderId": "12", "orderStatus": "REJECTED" });
    let _place = on(&server, POST, "/v2/globalstocks/orders", rejected).await;
    let _book = on(
        &server,
        GET,
        "/v2/globalstocks/orders/12",
        json!([{ "orderId": "12", "omsErrorDescription": "Not enough dollars" }]),
    )
    .await;
    let answer = trading(&server).call(order("BUY", &[("amount", "50")]));
    assert!(why(answer.raw().await).contains("Not enough dollars"));
}

#[tokio::test]
async fn a_change_of_a_us_order_keeps_the_rest_of_it() {
    let row = |kind: &str| {
        json!([{ "orderId": "12", "orderType": kind, "transactionType": "BUY",
                 "securityId": "10003455", "quantity": 1.5, "price": 12.3, "legName": "NA" }])
    };
    for (kind, fields, outcome) in [
        ("LIMIT", ("price", "12.25"), Ok([1.5, 12.25])),
        ("LIMIT", ("quantity", "2"), Ok([2.0, 12.3])),
        ("MARKET", ("quantity", "2"), Ok([2.0, 0.0])),
        ("MARKET", ("price", "12"), Err("no price")),
        ("AMOUNT", ("quantity", "2"), Err("Cancel it")),
        ("LIMIT", ("quantity", "0"), Err("above zero")),
    ] {
        let server = MockServer::start_async().await;
        let _book = on(&server, GET, "/v2/globalstocks/orders/12", row(kind)).await;
        let change = Request::put("/us/orders/12").form([fields]);
        let sent = body(&trading(&server), &change).await;
        match outcome {
            Ok(numbers) => {
                let sent = sent.unwrap();
                assert_eq!(
                    ["quantity", "price"].map(|key| sent[key].as_f64().unwrap()),
                    numbers
                );
                assert_eq!(sent["orderType"], kind);
            }
            Err(reason) => assert!(why(sent).contains(reason), "{kind} {fields:?}"),
        }
    }
}

#[tokio::test]
async fn what_a_us_order_costs_can_be_asked_while_trading_is_off() {
    let server = MockServer::start_async().await;
    let path = "/v2/globalstocks/transEstimate";
    let _estimate = on(&server, POST, path, json!({ "brokerage": 0.5 })).await;
    let client = client(&server, TradingSwitch::new(|| false));
    let ask = |path: &str| {
        client
            .call(Request::post(path).json(json!({ "securityId": "10003455" })))
            .raw()
    };
    assert_eq!(ask(path).await.unwrap()["brokerage"], 0.5);
    // Any other POST stays impossible to send.
    assert!(matches!(
        ask("/v2/globalstocks/orders").await,
        Err(Error::NotConverted { .. })
    ));
}
