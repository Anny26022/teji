use super::*;

async fn asked<'a>(server: &'a MockServer, path: &str, body: Value, reply: Value) -> Mock<'a> {
    server
        .mock_async(|when, then| {
            when.method(POST)
                .path(path)
                .json_body_includes(body.to_string());
            then.json_body(reply);
        })
        .await
}

fn gainers(tag: &str) -> Request {
    Request::post("/screener/instruments").form([
        ("per_page", "2"),
        ("query", "market_cap>=0"),
        ("order_by", "change_percent"),
        ("order", "desc"),
        ("tags", tag),
    ])
}

#[tokio::test]
async fn movers_come_from_dhan() {
    let server = MockServer::start_async().await;
    let row = json!({ "tradingSymbol": "RELIANCE", "ltp": 1452.6, "changePercent": 2.72, "volume": 12_456_780 });
    let nifty = asked(
        &server,
        "/v2/data/marketmovers",
        json!({ "category": "PRICE_GAINERS", "universe": "NIFTY_50", "limit": 2 }),
        json!({ "data": [row] }),
    )
    .await;
    let client = trading(&server);
    let found = client.call(gainers("Nifty 50")).await.unwrap();
    assert_eq!(
        found["results"][0],
        json!({ "exchange": "NSE", "tradingsymbol": "RELIANCE", "last_price": 1452.6,
                "change_percent": 2.72, "volume": 12_456_780 })
    );
    // Dhan ranks only contracts by volume.
    let refusal = why(client
        .call(Request::get("/screener/presets/top_volume"))
        .await);
    assert!(refusal.contains("by volume"), "{refusal}");
    nifty.assert_calls_async(1).await;
    let presets = client
        .call(Request::get("/screener/presets"))
        .await
        .unwrap();
    // Three of shares, four of each kind of option and three of each kind of future.
    assert_eq!(presets["presets"].as_array().unwrap().len(), 24);
    assert!(
        client
            .call(Request::get("/screener/presets/other"))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn futures_and_options_are_ranked_for_one_expiry() {
    let server = MockServer::start_async().await;
    let row = json!({ "securityId": "42528", "displayName": "NIFTY 29 DEC 25000 CALL", "ltp": 140.2,
        "changePercent": -7.3, "volume": 500, "openInterest": 6_234_500, "openInterestChangePercent": 12.5 });
    let next = asked(
        &server,
        "/v2/data/marketmovers",
        json!({ "exchangeSegment": "NSE_FNO", "instrument": ["OPTSTK"], "category": "HIGHEST_OI",
                "expiry": "2026-12-29" }),
        json!({ "data": [row] }),
    )
    .await;
    let gold = asked(
        &server,
        "/v2/data/marketmovers",
        json!({ "exchangeSegment": "MCX_COMM", "instrument": ["FUTCOM"], "category": "OI_LOSERS",
                "expiry": "2027-01-05" }),
        json!({ "data": [] }),
    )
    .await;
    let client = trading(&server);
    let preset = |key: &str| Request::get(format!("/screener/presets/{key}"));
    let found = client
        .call(preset("stock_options_highest_oi"))
        .await
        .unwrap();
    assert_eq!(found["expiry"], "2026-12-29");
    assert_eq!(found["results"][0]["oi"], 6_234_500);
    assert_eq!(found["results"][0]["oi_change_percent"], 12.5);
    // The name is teji's, which its other commands take, not Dhan's.
    assert_eq!(found["results"][0]["exchange"], "NFO");
    assert_ne!(
        found["results"][0]["tradingsymbol"],
        "NIFTY 29 DEC 25000 CALL"
    );
    let losers = preset("commodity_futures_oi_losers").query([("expiry", "2027-01-05")]);
    client.call(losers).await.unwrap();
    next.assert_calls_async(1).await;
    gold.assert_calls_async(1).await;
    // Dhan has no such ranking of futures, and the list has no such contracts.
    for key in ["stock_futures_highest_oi", "index_futures_volume"] {
        assert!(client.call(preset(key)).await.is_err(), "{key}");
    }
}

#[tokio::test]
async fn technical_data_asks_for_every_indicator() {
    let server = MockServer::start_async().await;
    let reply = json!({ "SMA": [{ "period": 20, "value": 12.84, "action": "BULLISH" }] });
    let _technical = asked(
        &server,
        "/v2/data/technical",
        json!({ "securityId": "14366", "exchangeSegment": "NSE_EQ", "instrument": "EQUITY", "timeframe": "15" }),
        json!({ "data": reply }),
    )
    .await;
    let client = trading(&server);
    let ask = |name: &str| Request::get("/technical").query([("i", name), ("timeframe", "15")]);
    let found = client.call(ask("NSE:IDEA")).await.unwrap();
    assert_eq!(found["indicators"], reply);
    assert!(client.call(ask("MCX:GOLDM27JANFUT")).await.is_err());
}

#[tokio::test]
async fn without_the_larger_plan_the_fno_shares_are_ranked_here() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST).path("/v2/data/marketmovers");
            then.status(401)
                .json_body(json!({ "errorCode": "DH-902", "errorMessage": "Not subscribed" }));
        })
        .await;
    let quote = |price: f64, change: f64| json!({ "last_price": price, "net_change": change, "volume": price });
    let _quotes = asked(
        &server,
        "/v2/marketfeed/quote",
        json!({ "NSE_EQ": [1, 2, 3] }),
        json!({ "data": { "NSE_EQ": { "1": quote(110.0, 10.0), "2": quote(90.0, -10.0), "3": quote(150.0, 50.0) } }, "status": "success" }),
    )
    .await;
    let client = trading(&server);
    let found = client.call(gainers("Nifty F&O Stocks")).await.unwrap();
    let rows: Vec<_> = found["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["tradingsymbol"].as_str().unwrap(),
                row["change_percent"].as_f64().unwrap(),
            )
        })
        .collect();
    assert_eq!(rows, [("SBIN", 50.0), ("IDEA", 10.0)]);
    assert_eq!(found["source"], "quotes");
    let volume = Request::get("/screener/presets/top_volume").query([("tags", "Nifty F&O Stocks")]);
    let found = client.call(volume).await.unwrap();
    assert_eq!(found["results"][0]["tradingsymbol"], "SBIN");
    let refusal = why(client.call(gainers("Nifty 50")).await);
    assert!(refusal.contains("₹999"), "{refusal}");
}

#[tokio::test]
async fn company_facts_and_news_are_reshaped() {
    let server = MockServer::start_async().await;
    let _company = asked(
        &server,
        "/v2/data/companyinfo",
        json!({ "securityId": "14366", "exchangeSegment": "NSE_EQ", "instrument": "EQUITY" }),
        json!({ "data": {
            "CO": { "FIFTY_TWO_WEEK_HIGH": "15.79", "FIFTY_TWO_WEEK_LOW": "8.13", "INDUSTRY": "Telecom", "EPS": "-2.61" },
            "SHP": { "REPORTING_PERIOD": "202603" }
        }}),
    )
    .await;
    let news = asked(
        &server,
        "/v2/data/newsheadline",
        json!({ "dhanClientId": "1000000132", "categories": ["ALL"], "limit": 20, "stockList": ["14366"] }),
        json!({ "data": { "latestNews": [{
            "newsObject": { "overallSentiment": "NEUTRAL", "title": "Tariffs rise", "text": "More" },
            "category": "COMPANIES", "publishDate": "2026-11-13 10:42:00", "displaySymbol": "IDEA"
        }]}}),
    )
    .await;
    let client = trading(&server);
    let company = client
        .call(Request::get("/company").query([("i", "NSE:IDEA")]))
        .await
        .unwrap();
    assert_eq!(company["overview"]["fifty_two_week_high"], 15.79);
    assert_eq!(company["overview"]["industry"], "Telecom");
    assert_eq!(company["shareholding"]["reporting_period"], "202603");
    assert!(company["ratios"].is_null());
    let rows = client
        .call(Request::get("/news").query([("i", "NSE:IDEA")]))
        .await
        .unwrap();
    assert_eq!(
        (&rows[0]["title"], &rows[0]["sentiment"]),
        (&json!("Tariffs rise"), &json!("neutral"))
    );
    news.assert_calls_async(1).await;
    for request in [
        Request::get("/company"),
        Request::get("/company").query([("i", "NFO:NIFTY26DEC25000CE")]),
        Request::get("/news").query([("limit", "51")]),
    ] {
        assert!(client.call(request).await.is_err());
    }
}

#[tokio::test]
async fn greeks_are_keyed_by_contract_and_missing_ones_stay_missing() {
    let server = MockServer::start_async().await;
    let _chain = asked(
        &server,
        "/v2/optionchain",
        json!({ "UnderlyingScrip": 13, "UnderlyingSeg": "IDX_I", "Expiry": "2026-12-29" }),
        json!({ "status": "success", "data": { "last_price": 25_812.4, "oc": { "25000.000000": {
            "ce": { "security_id": 42_528, "implied_volatility": 13.7,
                    "greeks": { "delta": 0.52, "theta": -14.8, "gamma": 0.0011, "vega": 12.6 } },
            "pe": { "security_id": 42_529, "implied_volatility": 0,
                    "greeks": { "delta": 0, "theta": 0, "gamma": 0, "vega": 0 } }
        }}}}),
    )
    .await;
    let found = trading(&server)
        .call(Request::get("/option-chain").query([
            ("token", (13 * 16).to_string()),
            ("exchange", "NFO".into()),
            ("expiry", "2026-12-29".into()),
        ]))
        .await
        .unwrap();
    let call = &found[(42_528 * 16 + 2).to_string()];
    assert_eq!((&call["delta"], &call["iv"]), (&json!(0.52), &json!(13.7)));
    let put = &found[(42_529 * 16 + 2).to_string()];
    assert!(put["delta"].is_null() && put["iv"].is_null(), "{put}");
}

#[tokio::test]
async fn a_past_option_keeps_its_strike_and_spot() {
    let server = MockServer::start_async().await;
    let _day = asked(
        &server,
        "/v2/charts/rollingoption",
        json!({
            "exchangeSegment": "NSE_FNO", "interval": "1", "securityId": "14366",
            "instrument": "OPTSTK", "expiryFlag": "MONTH", "expiryCode": "1", "strike": "ATM-1",
            "drvOptionType": "PUT", "fromDate": "2026-10-27", "toDate": "2026-10-28",
        }),
        json!({ "data": { "ce": null, "pe": {
            "timestamp": [1_793_072_700], "open": [2.5], "high": [3], "low": [2], "close": [2.75],
            "volume": [70], "oi": [900], "iv": [31.5], "spot": [12.8], "strike": [12.0],
        } } }),
    )
    .await;
    let request = Request::get("/options/expired").query([
        ("i", "NSE:IDEA"),
        ("date", "2026-10-27"),
        ("expiry", "MONTH"),
        ("nth", "1"),
        ("strike", "ATM-1"),
        ("type", "PE"),
        ("interval", "1"),
    ]);
    assert_eq!(
        trading(&server).call(request).await.unwrap()["candles"],
        json!([[
            "2026-10-27T09:15:00+0530",
            2.5,
            3.0,
            2.0,
            2.75,
            70,
            900,
            31.5,
            12.8,
            12.0
        ]])
    );
}
