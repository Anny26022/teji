//! The binary's order commands against a mock Dhan.

use httpmock::prelude::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::Command;

struct Setup {
    home: PathBuf,
    server: MockServer,
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

impl Setup {
    fn new(name: &str) -> Self {
        let home =
            std::env::temp_dir().join(format!("teji-dhan-trading-{name}-{}", std::process::id()));
        std::fs::create_dir(&home).unwrap();
        Self {
            home,
            server: MockServer::start(),
        }
    }

    /// The exit code, then what the command printed.
    fn run(&self, args: &str) -> (i32, String) {
        self.run_with(args, &[("TEJI_ACCESS_TOKEN", "jwt")])
    }

    fn run_with(&self, args: &str, env: &[(&str, &str)]) -> (i32, String) {
        self.run_args(&args.split_whitespace().collect::<Vec<_>>(), env)
    }

    fn run_args(&self, args: &[&str], env: &[(&str, &str)]) -> (i32, String) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_teji"));
        command.env_clear();
        #[cfg(windows)]
        if let Some(value) = std::env::var_os("SYSTEMROOT") {
            command.env("SYSTEMROOT", value);
        }
        let output = command
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("XDG_CACHE_HOME", &self.home)
            .env("TEJI_CONFIG", self.home.join("config.json"))
            .env("TEJI_API_ROOT", self.server.base_url())
            .env("TEJI_RELEASES", self.server.base_url())
            .envs(env.iter().copied())
            .env("TEJI_USER_ID", "1000000132")
            .env("NO_COLOR", "")
            .args(args)
            .output()
            .unwrap();
        let text = [output.stdout, output.stderr].concat();
        (
            output.status.code().unwrap(),
            String::from_utf8_lossy(&text).into_owned(),
        )
    }

    fn ip(&self, reply: Value) -> httpmock::Mock<'_> {
        self.server.mock(|when, then| {
            when.method(GET).path("/v2/ip/getIP");
            then.json_body(reply);
        })
    }
}

#[test]
fn an_order_needs_trading_turned_on_and_a_confirmation() {
    let setup = Setup::new("switch");
    let cancel = setup.server.mock(|when, then| {
        when.method(DELETE)
            .path("/v2/orders/112111182198")
            .header("access-token", "jwt");
        then.json_body(json!({ "orderId": "112111182198", "orderStatus": "CANCELLED" }));
    });
    setup.ip(json!({ "detectedIP": "10.0.0.9", "ordersAllowed": false }));
    let order = "orders cancel --order-id 112111182198";

    let (code, text) = setup.run("trading");
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("read-only"), "{text}");
    let (code, text) = setup.run(&format!("{order} --confirm"));
    assert_ne!(code, 0, "--confirm cannot override the switch: {text}");
    assert!(text.contains("teji trading on"), "{text}");
    let (code, text) = setup.run(order);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("nothing was sent to Dhan"), "{text}");
    assert!(text.contains("DELETE /v2/orders/112111182198"), "{text}");
    assert!(text.contains("read-only"), "{text}");

    let (code, text) = setup.run("trading on");
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("on, but locked"), "{text}");
    assert!(text.contains("10.0.0.9"), "{text}");
    let (_, text) = setup.run(order);
    assert!(text.contains("add --confirm to cancel the order"), "{text}");
    cancel.assert_calls(0);
    let (code, text) = setup.run(&format!("{order} --confirm"));
    assert_eq!(code, 0, "{text}");
    cancel.assert_calls(1);

    setup.run("trading off");
    let (code, _) = setup.run(&format!("{order} --confirm"));
    assert_ne!(code, 0);
    cancel.assert_calls(1);
}

#[test]
fn a_change_shows_the_whole_order_dhan_would_get() {
    let setup = Setup::new("modify");
    setup.server.mock(|when, then| {
        when.method(GET).path("/v2/orders/7");
        then.json_body(json!({
            "orderId": "7", "orderStatus": "PENDING", "exchangeSegment": "NSE_EQ",
            "orderType": "LIMIT", "validity": "DAY", "quantity": 100, "price": 12.0,
            "triggerPrice": 0, "disclosedQuantity": 0, "legName": "NA"
        }));
    });
    let (code, text) =
        setup.run("--json orders modify --order-id 7 --order-type MARKET --quantity 40");
    assert_eq!(code, 0, "{text}");
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["method"], "PUT");
    assert_eq!(value["trading"], false);
    assert_eq!(
        value["body"]["json"],
        json!({
            "dhanClientId": "1000000132", "orderId": "7", "orderType": "MARKET", "legName": "NA",
            "quantity": 40, "price": 0.0, "disclosedQuantity": 0, "triggerPrice": 0.0,
            "validity": "DAY"
        })
    );
    assert!(
        value["note"].as_str().unwrap().contains("price-protection"),
        "{value}"
    );
}

#[test]
fn doctor_says_whether_orders_can_be_sent() {
    let setup = Setup::new("doctor");
    setup.server.mock(|when, then| {
        when.method(GET).path("/v2/profile");
        then.json_body(json!({ "dhanClientId": "1000000132" }));
    });
    let ip = setup.ip(json!({ "ordersAllowed": true }));
    let (_, text) = setup.run("doctor --no-live");
    assert!(text.contains("read-only"), "{text}");
    ip.assert_calls(0);
    setup.run("trading on");
    ip.assert_calls(1);
    let (_, text) = setup.run("doctor --no-live");
    assert!(text.contains("Dhan was not asked"), "{text}");
    ip.assert_calls(1);
}

#[test]
fn doctor_says_when_a_newer_teji_is_out() {
    let setup = Setup::new("release");
    setup.server.mock(|when, then| {
        when.method(GET).path("/v2/profile");
        then.json_body(json!({ "dhanClientId": "1000000132" }));
    });
    let (code, text) = setup.run("doctor");
    assert_eq!(code, 0, "a failed lookup is not a problem: {text}");
    assert!(text.contains("GitHub named no release"), "{text}");

    let latest = setup.server.mock(|when, then| {
        when.method(GET).path("/latest");
        then.status(302).header(
            "location",
            "https://github.com/x/teji/releases/tag/v9999.0.0",
        );
    });
    let (code, text) = setup.run("doctor");
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("9999.0.0 is out"), "{text}");
    assert!(text.contains("run the installer again"), "{text}");
    latest.assert_calls(1);
    setup.run("doctor --no-live");
    latest.assert_calls(1);
}

#[test]
fn a_dry_run_shows_every_value_of_a_repeated_field() {
    let setup = Setup::new("repeated");
    for json in ["--json ", ""] {
        let (_, text) = setup.run(&format!(
            "{json}request post /x --form tag=one --form tag=two"
        ));
        assert!(text.contains("one") && text.contains("two"), "{text}");
    }
}

#[test]
fn the_kill_switch_and_the_exit_warn_before_they_are_sent() {
    let setup = Setup::new("kill");
    let kill = setup.server.mock(|when, then| {
        when.method(POST)
            .path("/v2/killswitch")
            .query_param("killSwitchStatus", "ACTIVATE");
        then.json_body(json!({ "killSwitchStatus": "ACTIVATE" }));
    });
    let exit = setup.server.mock(|when, then| {
        when.method(POST).path("/v2/pnlExit");
        then.json_body(json!({ "pnlExitStatus": "ACTIVE", "message": "set" }));
    });
    setup.ip(json!({ "ordersAllowed": true }));
    let (code, text) = setup.run("killswitch on");
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("stops all trading"), "{text}");
    let set = "pnl-exit set --profit 5000 --loss 2000 --intraday";
    let (_, text) = setup.run(set);
    assert!(text.contains("closes these positions by itself"), "{text}");
    let (code, _) = setup.run(&format!("{set} --confirm"));
    assert_ne!(code, 0, "trading is off");
    let (code, _) = setup.run("pnl-exit set --profit 5000 --intraday");
    assert_ne!(code, 0, "a loss is needed");
    kill.assert_calls(0);
    exit.assert_calls(0);
    setup.run("trading on");
    let (code, text) = setup.run(&format!("{set} --confirm"));
    assert_eq!(code, 0, "{text}");
    assert!(!text.contains('–'), "no empty rows: {text}");
    exit.assert_calls(1);
}

#[test]
fn a_saved_token_is_renewed_and_never_printed() {
    let setup = Setup::new("renew");
    let config = setup.home.join("config.json");
    let saved = json!({ "access_token": "old-jwt", "user_id": "1000000132", "trading": true });
    std::fs::write(&config, saved.to_string()).unwrap();
    let mut renewal = setup.server.mock(|when, then| {
        when.method(GET)
            .path("/v2/RenewToken")
            .header("access-token", "old-jwt")
            .header("dhanClientId", "1000000132");
        then.json_body(json!({
            "dhanClientId": "1000000132", "accessToken": "new-jwt",
            "expiryTime": "2026-12-27T09:00:00.000"
        }));
    });
    let now = || -> Value { serde_json::from_slice(&std::fs::read(&config).unwrap()).unwrap() };

    // A token from the environment is not the saved one.
    let (code, text) = setup.run("auth renew");
    assert_ne!(code, 0, "{text}");
    renewal.assert_calls(0);

    let (code, text) = setup.run_with("auth renew", &[]);
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("2026-12-27") && !text.contains("jwt"),
        "{text}"
    );
    renewal.assert_calls(1);
    assert_eq!(now()["access_token"], "new-jwt");
    assert_eq!(now()["trading"], true);

    // A refusal leaves the saved token alone.
    renewal.delete();
    setup.server.mock(|when, then| {
        when.path("/v2/RenewToken");
        then.status(401)
            .json_body(json!({ "errorCode": "DH-901", "errorMessage": "Token expired" }));
    });
    let (code, text) = setup.run_with("auth renew", &[]);
    assert_ne!(code, 0);
    assert!(text.contains("teji auth login"), "{text}");
    assert_eq!(now()["access_token"], "new-jwt");
}

impl Setup {
    /// A practice login beside a real one. Only a debug build lets the config name a server.
    fn with_practice_login(&self) -> String {
        let real = json!({ "access_token": "real-jwt", "user_id": "1000000132" }).to_string();
        std::fs::write(self.home.join("config.json"), &real).unwrap();
        std::fs::create_dir(self.home.join("practice")).unwrap();
        let practice = json!({
            "api_root": self.server.base_url(), "access_token": "sandbox-jwt", "user_id": "2000000007"
        });
        std::fs::write(self.home.join("practice/config.json"), practice.to_string()).unwrap();
        real
    }
}

#[test]
fn practice_never_uses_the_real_login() {
    let setup = Setup::new("practice");
    let real_account = MockServer::start();
    let any = real_account.mock(|when, then| {
        when.any_request();
        then.status(500);
    });
    let env = [
        ("TEJI_ACCESS_TOKEN", "real-jwt"),
        ("TEJI_API_ROOT", &real_account.base_url()),
    ];
    let order = "--practice orders cancel --order-id 7";

    let (code, text) = setup.run_with(&format!("{order} --confirm"), &env);
    assert_ne!(code, 0, "the real token is no practice login: {text}");
    assert!(text.contains("not logged in"), "{text}");

    let real = setup.with_practice_login();
    let cancel = setup.server.mock(|when, then| {
        when.method(DELETE)
            .path("/v2/orders/7")
            .header("access-token", "sandbox-jwt");
        then.json_body(json!({ "orderId": "7", "orderStatus": "CANCELLED" }));
    });
    let (code, text) = setup.run_with(order, &env);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("no order is real"), "{text}");
    cancel.assert_calls(0);
    let (code, text) = setup.run_with(&format!("{order} --confirm"), &env);
    assert_eq!(code, 0, "practice needs no `trading on`: {text}");
    cancel.assert_calls(1);

    let (code, text) = setup.run_with("--practice trading on", &env);
    assert_ne!(code, 0, "{text}");
    let (_, text) = setup.run_with("--json --practice orders cancel --order-id 7", &env);
    serde_json::from_str::<Value>(&text).expect("only JSON is printed");
    let after = std::fs::read_to_string(setup.home.join("config.json")).unwrap();
    assert_eq!(
        after, real,
        "the real login and its switch stay as they were"
    );
    any.assert_calls(0);
}

#[test]
fn practice_says_what_the_sandbox_does_not_have() {
    let setup = Setup::new("practice-missing");
    setup.with_practice_login();
    setup.server.mock(|when, then| {
        when.path("/v2/super/orders");
        then.status(404).json_body(json!({
            "timestamp": 1, "status": 404, "error": "Not Found", "path": "/v2/super/orders"
        }));
    });
    setup.server.mock(|when, then| {
        when.path("/v2/orders/7");
        then.status(404)
            .json_body(json!({ "errorCode": "DH-906", "errorMessage": "No such order" }));
    });
    let missing = "sandbox does not have this";
    let (code, text) = setup.run("--practice super list");
    assert!(code != 0 && text.contains(missing), "{text}");
    let (code, text) = setup.run("--practice stream ticks --token 25505");
    assert!(code != 0 && text.contains(missing), "{text}");
    let (code, text) = setup.run("--practice orders cancel --order-id 7 --confirm");
    assert!(code != 0 && text.contains("No such order"), "{text}");
}

#[test]
fn a_static_ip_is_set_once_and_then_changed() {
    let setup = Setup::new("static-ip");
    let mut now = setup.ip(json!({ "ordersAllowed": false, "detectedIP": "203.0.113.7" }));
    let set = setup.server.mock(|when, then| {
        when.method(POST).path("/v2/ip/setIP").json_body(json!({
            "dhanClientId": "1000000132", "ip": "203.0.113.7", "ipFlag": "PRIMARY"
        }));
        then.json_body(json!({ "status": "SUCCESS", "message": "saved" }));
    });
    let change = setup.server.mock(|when, then| {
        when.method(PUT).path("/v2/ip/modifyIP").json_body(json!({
            "dhanClientId": "1000000132", "ip": "203.0.113.9", "ipFlag": "SECONDARY"
        }));
        then.json_body(json!({ "status": "SUCCESS" }));
    });
    let (code, text) = setup.run("static-ip set");
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("7 days"), "{text}");
    let (code, text) = setup.run("static-ip set --confirm");
    assert!(code != 0 && text.contains("teji trading on"), "{text}");
    setup.run("trading on");
    let (code, text) = setup.run("static-ip set 192.168.1.5 --confirm");
    assert!(
        code != 0 && text.contains("inside your own network"),
        "{text}"
    );
    set.assert_calls(0);
    let (code, text) = setup.run("static-ip set --confirm");
    assert_eq!(
        code, 0,
        "an address Dhan refuses can still be registered: {text}"
    );
    set.assert_calls(1);

    now.delete();
    setup.ip(json!({
        "ordersAllowed": true, "detectedIP": "203.0.113.7",
        "primaryIP": "203.0.113.7", "secondaryIP": "203.0.113.8"
    }));
    let (code, text) = setup.run("static-ip set --confirm");
    assert!(code != 0 && text.contains("already registered"), "{text}");
    let (code, text) = setup.run("static-ip set 203.0.113.9 --backup --confirm");
    assert_eq!(code, 0, "{text}");
    change.assert_calls(1);
}

#[test]
fn edis_names_the_shares_it_reports() {
    let setup = Setup::new("edis");
    setup.server.mock(|when, then| {
        when.method(GET).path("/v2/edis/tpin");
        then.status(202);
    });
    setup.server.mock(|when, then| {
        when.method(GET).path("/v2/edis/inquire/ALL");
        then.json_body(json!([{
            "clientId": "1000000132", "isin": "INE009A01021", "totalQty": "5",
            "aprvdQty": "5", "status": "SUCCESS", "remark": "done"
        }]));
    });
    setup.server.mock(|when, then| {
        when.method(GET).path("/v2/holdings");
        then.json_body(json!([{
            "exchange": "NSE", "tradingSymbol": "INFY", "securityId": "1594",
            "isin": "INE009A01021", "totalQty": 5, "dpQty": 5, "t1Qty": 0,
            "availableQty": 5, "collateralQty": 0, "avgCostPrice": 1500.0,
            "lastTradedPrice": 1500.0
        }]));
    });
    let (code, text) = setup.run("edis tpin");
    assert!(code == 0 && text.contains("SMS"), "{text}");
    let (code, text) = setup.run("edis status");
    assert!(code == 0 && text.contains("INFY"), "{text}");
    let (code, _) = setup.run("--json edis approve");
    assert_ne!(code, 0, "it needs a browser");
}

#[test]
fn closing_everything_needs_the_typed_words() {
    let setup = Setup::new("exit-all");
    setup.server.mock(|when, then| {
        when.method(GET).path("/v2/positions");
        then.json_body(json!([]));
    });
    setup.server.mock(|when, then| {
        when.method(GET).path("/v2/orders");
        then.json_body(json!([{
            "orderId": "7", "orderStatus": "PENDING", "exchangeSegment": "NSE_EQ",
            "tradingSymbol": "INFY", "securityId": "1594", "transactionType": "BUY",
            "productType": "CNC", "orderType": "LIMIT", "validity": "DAY", "quantity": 100,
            "filledQty": 0, "price": 12.0, "triggerPrice": 0, "disclosedQuantity": 0,
            "averageTradedPrice": 0, "createTime": "2026-12-26 10:00:00",
            "updateTime": "2026-12-26 10:00:00"
        }]));
    });
    let exit = setup.server.mock(|when, then| {
        when.method(DELETE).path("/v2/positions");
        then.status(202);
    });
    setup.run("trading on");
    let (code, text) = setup.run("portfolio exit-all");
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("INFY") && text.contains("Nothing was sent"),
        "{text}"
    );
    let (code, _) = setup.run("portfolio exit-all --confirm yes");
    assert_ne!(code, 0);
    exit.assert_calls(0);
    let (code, text) = setup.run_args(
        &["portfolio", "exit-all", "--confirm", "EXIT ALL"],
        &[("TEJI_ACCESS_TOKEN", "jwt")],
    );
    assert_eq!(code, 0, "{text}");
    exit.assert_calls(1);
    setup.run("trading off");
    let (code, _) = setup.run_args(
        &["portfolio", "exit-all", "--confirm", "EXIT ALL"],
        &[("TEJI_ACCESS_TOKEN", "jwt")],
    );
    assert_ne!(code, 0);
    exit.assert_calls(1);
}

#[test]
fn a_us_order_names_its_stock_and_is_sent_once_from_any_address() {
    let setup = Setup::new("us");
    std::fs::create_dir(setup.home.join("teji")).unwrap();
    let list = include_bytes!("fixtures/dhan/us-stocks.csv");
    std::fs::write(setup.home.join("teji/us-stocks.csv"), list).unwrap();
    setup.ip(json!({ "detectedIP": "10.0.0.9", "ordersAllowed": false }));
    let place = setup.server.mock(|when, then| {
        when.method(POST)
            .path("/v2/globalstocks/orders")
            .json_body_includes(
                json!({ "securityId": "10000025", "orderType": "AMOUNT", "amount": 50.0 })
                    .to_string(),
            );
        then.json_body(json!({ "orderId": "12", "orderStatus": "TRANSIT" }));
    });
    setup.server.mock(|when, then| {
        when.method(GET).path("/v2/globalstocks/holdings");
        then.json_body(json!([{
            "tradingSymbol": "AAPL", "displayName": "Apple", "securityId": "10000025",
            "quantity": 0.25, "avgCostPrice": 200.0, "currentValue": 62.5, "gainValue": 12.5,
            "ltp": 250.0
        }]));
    });

    let (code, text) = setup.run("us search appl");
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("AAPL") && text.contains("yes"), "{text}");
    let (code, text) = setup.run("us holdings");
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("0.25") && text.contains("$12.50"), "{text}");

    let buy = "us buy aapl --amount 50";
    let (code, text) = setup.run(buy);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("BUY $50 of AAPL"), "{text}");
    assert!(text.contains("nothing was sent to Dhan"), "{text}");
    let (code, text) = setup.run(&format!("{buy} --confirm"));
    assert_ne!(code, 0, "trading is off: {text}");
    place.assert_calls(0);
    setup.run("trading on");
    let (code, text) = setup.run(&format!("{buy} --confirm"));
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("teji us orders 12"), "{text}");
    place.assert_calls(1);

    for (wrong, why) in [
        ("us buy AAA --quantity 0.5", "whole shares"),
        ("us buy NOPE --quantity 1", "teji us search"),
        ("us buy AAPL --amount 50 --price 200", "cannot be used with"),
        ("us buy AAPL", "required"),
    ] {
        let (code, text) = setup.run(wrong);
        assert_ne!(code, 0, "{wrong}: {text}");
        assert!(text.contains(why), "{wrong}: {text}");
    }
}
