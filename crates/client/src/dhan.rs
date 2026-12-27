//! Speaks Dhan's `DhanHQ` v2 API in place of Kite's.
//!
//! The rest of the crate builds Kite requests and decodes Kite envelopes. A client
//! built with [`crate::TejiClientBuilder::dhan`] sends each request through here:
//! `route` swaps the path, and the reply is reshaped into the envelope the
//! caller expects. A request without a route is refused and never sent, so an
//! unconverted call cannot reach a Dhan account. Orders go through `trade`, which
//! has its own checks.

use crate::client::{build_url_with, transport_error};
use crate::error::{ApiError, ErrorKind};
use crate::{AccessToken, Body, Error, RawResponse, Request, Result, TejiClient};
use http::Method;
use market::DataPath;
use reqwest::header::{ACCEPT, HeaderValue};
use serde::Deserialize;
use serde_json::{Value, json};
use std::borrow::Cow;
use std::pin::Pin;
use std::sync::Arc;

mod account;
mod insights;
mod market;
mod trade;
pub use account::{order_type, product};
pub use trade::{
    DhanWrite, INDICATORS, MARKET_NOTE, OrderIp, READ_ONLY, TradingSwitch, untradable,
};
pub(crate) use trade::{Sender, order_ip};

/// Dhan's REST API root.
pub const DHAN_BASE_URL: &str = "https://api.dhan.co";
/// Dhan's sign-in service.
pub const DHAN_AUTH_URL: &str = "https://auth.dhan.co";
/// Dhan's test environment. Its tokens are its own, and it has no prices or static IP.
pub const DHAN_SANDBOX_URL: &str = "https://sandbox.dhan.co";
/// Dhan's live feed.
pub const DHAN_TICKER_URL: &str = "wss://api-feed.dhan.co";
/// Dhan's stream of order updates.
pub const DHAN_ORDER_UPDATE_URL: &str = "wss://api-order-update.dhan.co";

/// Dhan answers an account without holdings with this error, not an empty list.
const NO_HOLDINGS: &str = "DH-1111";

/// Exchange segments, by the code Dhan's live feed uses for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum DhanSegment {
    /// NSE and BSE indices.
    Index = 0,
    /// NSE cash.
    NseEq = 1,
    /// NSE futures and options.
    NseFno = 2,
    /// NSE currency.
    NseCurrency = 3,
    /// BSE cash.
    BseEq = 4,
    /// MCX.
    Mcx = 5,
    /// BSE currency.
    BseCurrency = 7,
    /// BSE futures and options.
    BseFno = 8,
    /// US stocks.
    Us = 14,
}

/// One number for a Dhan instrument. Dhan reuses a security ID across segments,
/// so the ID alone does not identify an instrument.
///
/// Returns `None` if the ID is too large to combine.
#[must_use]
pub fn dhan_token(security_id: u32, segment: DhanSegment) -> Option<u32> {
    security_id.checked_mul(16)?.checked_add(segment as u32)
}

/// An instrument from Dhan's list, as the adapter needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DhanInstrument {
    /// The number [`dhan_token`] gives it.
    pub token: u32,
    /// Kite's name for its exchange, such as `NFO`.
    pub exchange: String,
    /// The name teji shows and searches by.
    pub tradingsymbol: String,
    /// What Dhan's candle request calls it, such as `EQUITY` or `OPTIDX`.
    pub kind: &'static str,
}

/// Looks instruments up in Dhan's list. Dhan asks for prices by number, and the
/// callers of this crate ask by name.
pub trait DhanInstruments: Send + Sync {
    /// The instrument with this token.
    fn by_token(&self, token: u32) -> Option<DhanInstrument>;
    /// The token of an `EXCHANGE:SYMBOL` name.
    fn token(&self, name: &str) -> Option<u32>;
    /// The NSE shares that have futures and options.
    fn fno_shares(&self) -> Vec<DhanInstrument> {
        Vec::new()
    }
    /// The next expiry, as `yyyy-mm-dd`, of the contracts that Dhan calls `kind`,
    /// such as `OPTSTK`.
    fn next_expiry(&self, _kind: &str) -> Option<String> {
        None
    }
}

/// The instrument list, or why it could not be loaded.
pub type LoadedInstruments = std::result::Result<Arc<dyn DhanInstruments>, String>;

/// Loads the instrument list. Only a request that needs it calls this.
#[derive(Clone)]
pub struct DhanInstrumentLoader(
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = LoadedInstruments> + Send>> + Send + Sync>,
);

impl DhanInstrumentLoader {
    /// Wraps an async function that loads the list.
    pub fn new<F, Fut>(load: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = LoadedInstruments> + Send + 'static,
    {
        Self(Arc::new(move || Box::pin(load())))
    }
}

impl std::fmt::Debug for DhanInstrumentLoader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DhanInstrumentLoader")
    }
}

type LocalAnswer = Pin<Box<dyn Future<Output = std::result::Result<Value, String>> + Send>>;

/// Answers some requests from this computer, with the `data` that Kite would send:
/// `/api/marketwatch`, as Dhan has watchlists in its apps but no API for them, and the
/// `/alerts` that only tell, as each of Dhan's own must place an order.
#[derive(Clone)]
pub struct LocalStore(Arc<dyn Fn(Request) -> LocalAnswer + Send + Sync>);

impl LocalStore {
    /// Wraps an async function that answers one request.
    pub fn new<F, Fut>(answer: F) -> Self
    where
        F: Fn(Request) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = std::result::Result<Value, String>> + Send + 'static,
    {
        Self(Arc::new(move |request| Box::pin(answer(request))))
    }
}

type Shaped<T> = std::result::Result<T, serde_json::Error>;
type Names<'a> = Option<&'a dyn DhanInstruments>;
type Reshape = fn(&Value, Names) -> Shaped<Value>;

/// How to answer a Kite request from Dhan.
enum Route<'a> {
    /// Read this path, then turn the reply into Kite's `data`.
    Read(Cow<'a, str>, Reshape),
    /// Read every forever order and pick one.
    ForeverOrder(&'a str),
    Quotes(DataPath),
    Candles,
    Margins {
        basket: bool,
    },
    Trade(trade::Plan<'a>),
    Presets,
    /// A ranking of shares, by its preset or by what the request sorts on.
    Movers(Option<&'a str>),
    Company,
    News,
    Technical,
    ExpiredOption,
    Greeks,
    /// A question that Dhan takes as POST: the page where the user lets shares leave their
    /// demat account, or what a US order would cost.
    Ask,
    /// Sends the user a T-PIN by SMS.
    EdisPin,
}

fn route(request: &Request) -> Result<Route<'_>> {
    let refused = || Error::NotConverted {
        method: request.method().to_string(),
        path: request
            .path()
            .split('?')
            .next()
            .unwrap_or_default()
            .to_owned(),
    };
    if let Some(plan) = trade::plan(request) {
        return Ok(Route::Trade(plan));
    }
    match (request.method(), request.path().split('?').next()) {
        (&Method::GET, _) => {}
        (&Method::POST, Some("/margins/orders")) => return Ok(Route::Margins { basket: false }),
        (&Method::POST, Some("/margins/basket")) => return Ok(Route::Margins { basket: true }),
        (
            &Method::POST,
            Some(
                "/v2/edis/bulkform"
                | "/v2/globalstocks/margincalculator"
                | "/v2/globalstocks/transEstimate",
            ),
        ) => return Ok(Route::Ask),
        (&Method::POST, Some("/screener/instruments")) => return Ok(Route::Movers(None)),
        (&Method::POST, Some("/charges/orders")) => {
            return Err(Error::Refused(
                "Dhan's API does not give charges. `teji margins orders` shows the brokerage"
                    .into(),
            ));
        }
        _ => return Err(refused()),
    }
    if !matches!(request.body(), Body::None) {
        return Err(refused());
    }
    let read = |path: &'static str, reshape: Reshape| Ok(Route::Read(path.into(), reshape));
    let path = request.path();
    if path == "/v2/edis/tpin" {
        return Ok(Route::EdisPin);
    }
    // Read any Dhan path as it is.
    if path.starts_with("/v2/") {
        return Ok(Route::Read(path.into(), |data, _| Ok(data.clone())));
    }
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match parts[..] {
        ["portfolio", "holdings"] => read("/v2/holdings", |data, _| holdings(data)),
        ["portfolio", "positions"] => read("/v2/positions", account::positions),
        ["user", "profile"] => read("/v2/profile", account::profile),
        ["user", "margins"] => read("/v2/fundlimit", account::funds),
        ["user", "margins", _] => read("/v2/fundlimit", account::segment_funds),
        ["orders"] => read("/v2/orders", account::orders),
        ["trades"] => read("/v2/trades", account::trades),
        ["orders", id] => Ok(Route::Read(
            format!("/v2/orders/{id}").into(),
            account::orders,
        )),
        ["orders", id, "trades"] => Ok(Route::Read(
            format!("/v2/trades/{id}").into(),
            account::trades,
        )),
        ["gtt", "triggers"] => read("/v2/forever/orders", account::forever),
        ["gtt", "triggers", id] => Ok(Route::ForeverOrder(id)),
        ["quote"] => Ok(Route::Quotes(DataPath::Quote)),
        ["quote", "ltp"] => Ok(Route::Quotes(DataPath::Ltp)),
        ["quote", "ohlc"] => Ok(Route::Quotes(DataPath::Ohlc)),
        ["instruments", "historical", _, _] => Ok(Route::Candles),
        ["screener", "presets"] => Ok(Route::Presets),
        ["screener", "presets", key] => Ok(Route::Movers(Some(key))),
        ["company"] => Ok(Route::Company),
        ["news"] => Ok(Route::News),
        ["technical"] => Ok(Route::Technical),
        ["options", "expired"] => Ok(Route::ExpiredOption),
        ["option-chain"] => Ok(Route::Greeks),
        ["super", "orders"] => read("/v2/super/orders", trade::super_orders),
        ["static-ip"] => read("/v2/ip/getIP", |data, _| Ok(trade::static_ip(data))),
        ["killswitch"] => read("/v2/killswitch", |data, _| {
            Ok(trade::kill_switch_state(data))
        }),
        ["pnl-exit"] => read("/v2/pnlExit", |data, _| Ok(trade::pnl_exit_state(data))),
        _ => Err(refused()),
    }
}

/// The path of every watchlist request.
const WATCHLISTS: &str = "/api/marketwatch";

pub(crate) async fn send(client: &TejiClient, request: &Request) -> Result<RawResponse> {
    if let Some(watchlists) = client.local_watchlists()
        && request.path().starts_with(WATCHLISTS)
    {
        return ask_local(watchlists, request)
            .await
            .map(|data| success(&data));
    }
    if let Some(store) = client.local_alerts()
        && (request.path() == ALERTS || request.path().starts_with("/alerts/"))
        && let Some(data) = alerts(client, store, request).await?
    {
        return Ok(success(&data));
    }
    let data = match route(request)? {
        Route::Read(path, reshape) => shaped(client, request, &path, reshape).await?,
        Route::ForeverOrder(id) => {
            let all = shaped(client, request, "/v2/forever/orders", account::forever).await?;
            all.as_array()
                .and_then(|all| all.iter().find(|one| one["id"].as_i64() == id.parse().ok()))
                .cloned()
                .ok_or(Error::InvalidInput(
                    "Dhan has no forever order with that ID",
                ))?
        }
        Route::Quotes(path) => {
            let names = instruments(client).await?;
            market::quotes(client, request, path, names.as_ref()).await?
        }
        Route::Candles => {
            let names = instruments(client).await?;
            market::candles(client, request, names.as_ref()).await?
        }
        Route::Margins { basket } => trade::margins(client, request, basket).await?,
        Route::Trade(plan) => trade::send(client, request, plan).await?,
        Route::Presets => insights::presets(),
        Route::Movers(key) => insights::movers(client, request, key).await?,
        Route::Company => insights::company(client, request).await?,
        Route::News => insights::news(client, request).await?,
        Route::Technical => insights::technical(client, request).await?,
        Route::Greeks => insights::greeks(client, request).await?,
        Route::ExpiredOption => {
            let names = instruments(client).await?;
            market::expired_option(client, request, names.as_ref()).await?
        }
        Route::Ask => {
            let Body::Json(body) = request.body() else {
                return Err(Error::InvalidInput("this request needs a JSON body"));
            };
            trade::ask(client, request.path(), body).await?
        }
        Route::EdisPin => {
            let http = client
                .http()
                .get(build_url_with(client.base_url(), request.path())?);
            // Dhan answers with no body.
            exchange(client, http, request.path(), true).await?
        }
    };
    Ok(success(&data))
}

const ALERTS: &str = "/alerts";
/// Every conditional order of Dhan.
const CONDITIONAL: &str = "/v2/alerts/orders";

async fn ask_local(store: &LocalStore, request: &Request) -> Result<Value> {
    (store.0)(request.clone())
        .await
        .map_err(|message| ApiError::new(ErrorKind::Input, message, 400, None).into())
}

/// Answers for the alerts on this computer and Dhan's conditional orders together.
/// `None` leaves the request to the order sender.
async fn alerts(
    client: &TejiClient,
    store: &LocalStore,
    request: &Request,
) -> Result<Option<Value>> {
    let pairs = request.query_pairs();
    if request.method() == Method::GET {
        let parts: Vec<&str> = request.path().split('/').skip(2).collect();
        let id = match parts[..] {
            [id] | [id, "history"] if trade::is_conditional(id) => id,
            [] => {
                let mut all = ask_local(store, request).await?;
                // The app watches its own alerts even when Dhan does not answer.
                if pairs.iter().any(|(key, _)| key == "local") {
                    return Ok(Some(all));
                }
                let theirs = conditional(client, CONDITIONAL, trade::conditional_alerts).await?;
                let status = pairs.iter().find(|(key, _)| key == "status");
                let theirs = theirs.as_array().into_iter().flatten().filter(|alert| {
                    status.is_none_or(|(_, status)| alert["status"] == status.as_str())
                });
                if let Some(all) = all.as_array_mut() {
                    all.extend(theirs.cloned());
                }
                return Ok(Some(all));
            }
            _ => return ask_local(store, request).await.map(Some),
        };
        let path = format!("{CONDITIONAL}/{id}");
        if parts.len() == 2 {
            return conditional(client, &path, trade::conditional_history)
                .await
                .map(Some);
        }
        let found = conditional(client, &path, trade::conditional_alerts).await?;
        return match found.get(0) {
            Some(alert) => Ok(Some(alert.clone())),
            None => Err(Error::Refused(format!(
                "Dhan has no conditional order {id}"
            ))),
        };
    }
    if trade::plan(request).is_some() {
        return Ok(None);
    }
    // One request may delete some of each kind. Dhan deletes one at a time.
    let (theirs, ours): (Vec<_>, Vec<_>) = pairs
        .iter()
        .partition(|(key, id)| key == "uuid" && trade::is_conditional(id));
    if theirs.is_empty() {
        return ask_local(store, request).await.map(Some);
    }
    if !ours.is_empty() {
        let ours = ours
            .into_iter()
            .map(|(key, id)| (key.as_str(), id.as_str()));
        ask_local(store, &Request::delete(ALERTS).query(ours)).await?;
    }
    for (_, id) in theirs {
        let one = Request::delete(ALERTS).query([("uuid", id.as_str())]);
        trade::send(client, &one, trade::Plan::CancelConditional { id }).await?;
    }
    Ok(Some(json!(true)))
}

/// Reads conditional orders, whose instruments only the list can name.
async fn conditional(client: &TejiClient, path: &str, reshape: Reshape) -> Result<Value> {
    let reply = get(client, path, &[]).await?;
    let names = if reply.rows().next().is_some() {
        instruments(client).await.ok()
    } else {
        None
    };
    reshape(&reply, names.as_deref()).map_err(|source| Error::decode(path, source))
}

/// What an order request would send to Dhan, or `None` for any other request. This
/// may read the account, and changes nothing.
pub(crate) async fn preview(client: &TejiClient, request: &Request) -> Result<Option<DhanWrite>> {
    match trade::plan(request) {
        Some(plan) => trade::prepare(client, request, plan).await.map(Some),
        None => Ok(None),
    }
}

/// `data` in Kite's envelope.
fn success(data: &Value) -> RawResponse {
    RawResponse {
        status: 200,
        content_type: Some("application/json".into()),
        body: json!({ "status": "success", "data": data })
            .to_string()
            .into_bytes(),
    }
}

async fn shaped(
    client: &TejiClient,
    request: &Request,
    path: &str,
    reshape: Reshape,
) -> Result<Value> {
    let reply = match get(client, path, request.query_pairs()).await {
        Err(Error::Api(error))
            if path.ends_with("/holdings") && error.message.starts_with(NO_HOLDINGS) =>
        {
            json!([])
        }
        reply => reply?,
    };
    // Only contracts take their name from the list. Without the list they keep
    // Dhan's own name, so a failed download does not hide the account.
    let contracts = reply.rows().any(|row| {
        row.optional("exchangeSegment")
            .is_some_and(|segment| !segment.ends_with("_EQ"))
    });
    let names = if contracts {
        instruments(client).await.ok()
    } else {
        None
    };
    reshape(&reply, names.as_deref()).map_err(|source| Error::decode(path, source))
}

async fn instruments(client: &TejiClient) -> Result<Arc<dyn DhanInstruments>> {
    let loader = client.dhan_instruments().ok_or(Error::InvalidInput(
        "this client has no Dhan instrument list",
    ))?;
    (loader.0)().await.map_err(|message| {
        ApiError::new(
            ErrorKind::Network,
            format!("Dhan's instrument list did not load: {message}"),
            0,
            None,
        )
        .into()
    })
}

async fn get(client: &TejiClient, path: &str, query: &[(String, String)]) -> Result<Value> {
    let request = client
        .http()
        .get(build_url_with(client.base_url(), path)?)
        .query(query);
    exchange(client, request, path, false).await
}

/// A new token from Dhan.
#[derive(Debug)]
#[non_exhaustive]
pub struct NewToken {
    /// Whose it is, if Dhan says.
    pub client_id: Option<String>,
    /// The new token.
    pub token: AccessToken,
    /// When it stops working, as Dhan writes it.
    pub valid_until: Option<String>,
}

/// Swaps the client's token, which must still work, for one with another 24 hours.
/// Never sent twice: the first answer may be the only one that has the new token.
pub(crate) async fn renew_token(client: &TejiClient) -> Result<NewToken> {
    let path = "/v2/RenewToken";
    let request = client
        .http()
        .get(build_url_with(client.base_url(), path)?)
        .header("dhanClientId", client_id(client.api_key())?);
    let reply = exchange(client, request, path, false).await?;
    new_token(path, &reply)
}

fn new_token(path: &str, reply: &Value) -> Result<NewToken> {
    let row = Row(reply);
    let token = row
        .optional("accessToken")
        .ok_or_else(|| no_answer(path, reply))?;
    Ok(NewToken {
        client_id: row.optional("dhanClientId"),
        token: AccessToken::new(token)?,
        valid_until: row.optional("expiryTime"),
    })
}

/// The sign-in service can refuse with a message in a reply that looks like a success.
fn no_answer(path: &str, reply: &Value) -> Error {
    use serde::de::Error as _;
    match Row(reply).optional("message") {
        Some(why) => Error::Refused(format!("Dhan did not sign you in: {why}")),
        None => Error::decode(path, serde_json::Error::custom("no token in the reply")),
    }
}

/// A step of signing in. The client must point at [`DHAN_AUTH_URL`] and have no token.
#[derive(Clone, Copy)]
pub enum SignIn<'a> {
    /// The user's PIN, and the code their authenticator app shows now.
    Pin {
        /// The PIN of the Dhan account.
        pin: &'a str,
        /// The six-digit code.
        code: &'a str,
    },
    /// The user has signed in on Dhan's page, which gave this token ID.
    ApiKey {
        /// The API key.
        key: &'a str,
        /// Its secret.
        secret: &'a str,
        /// The `tokenId` in the address Dhan sent the browser to.
        token_id: &'a str,
    },
}

/// Asks for a token. Dhan wants the PIN in the address, so no error may show that.
pub(crate) async fn sign_in(client: &TejiClient, how: SignIn<'_>) -> Result<NewToken> {
    let (path, query, keys) = match how {
        SignIn::Pin { pin, code } => (
            "/app/generateAccessToken",
            vec![
                ("dhanClientId", client_id(client.api_key())?),
                ("pin", pin),
                ("totp", code),
            ],
            None,
        ),
        SignIn::ApiKey {
            key,
            secret,
            token_id,
        } => (
            "/app/consumeApp-consent",
            vec![("tokenId", token_id)],
            Some((key, secret)),
        ),
    };
    let reply = ask_auth(client, path, &query, keys).await?;
    new_token(path, &reply)
}

/// Starts signing in with an API key, and returns the page where the user goes on.
pub(crate) async fn sign_in_page(client: &TejiClient, key: &str, secret: &str) -> Result<url::Url> {
    let path = "/app/generate-consent";
    let query = [("client_id", client_id(client.api_key())?)];
    let reply = ask_auth(client, path, &query, Some((key, secret))).await?;
    let consent = Row(&reply)
        .optional("consentAppId")
        .ok_or_else(|| no_answer(path, &reply))?;
    let mut page = build_url_with(client.base_url(), "/login/consentApp-login")?;
    page.query_pairs_mut().append_pair("consentAppId", &consent);
    Ok(page)
}

async fn ask_auth(
    client: &TejiClient,
    path: &str,
    query: &[(&str, &str)],
    keys: Option<(&str, &str)>,
) -> Result<Value> {
    let mut request = client
        .http()
        .post(build_url_with(client.base_url(), path)?)
        .query(query);
    if let Some((key, secret)) = keys {
        for (name, value) in [("app_id", key), ("app_secret", secret)] {
            let mut value = HeaderValue::from_str(value)
                .map_err(|_| Error::InvalidInput("invalid Dhan API key or secret"))?;
            value.set_sensitive(true);
            request = request.header(name, value);
        }
    }
    exchange(client, request, path, false).await
}

/// One order of today. Dhan answers with the order, or a list that holds it.
async fn read_order(client: &TejiClient, id: &str) -> Result<Value> {
    get(client, &format!("/v2/orders/{id}"), &[]).await
}

/// The client ID that price and order requests carry. It is a number, so anything else means
/// the caller did not have it.
pub(crate) fn client_id(api_key: &str) -> Result<&str> {
    if !api_key.is_empty() && api_key.bytes().all(|byte| byte.is_ascii_digit()) {
        Ok(api_key)
    } else {
        Err(Error::InvalidInput(
            "Dhan needs your client ID for this; run `teji auth login`, or set TEJI_USER_ID",
        ))
    }
}

/// Asks for prices. Dhan takes these as POST, and wants the client ID as well.
async fn read_data(client: &TejiClient, path: DataPath, body: &Value) -> Result<Value> {
    let path = path.path();
    let request = client
        .http()
        .post(build_url_with(client.base_url(), path)?)
        .header("client-id", client_id(client.api_key())?)
        .json(body);
    exchange(client, request, path, false).await
}

/// Sends one request. Only a write `may_be_empty`: Dhan answers some with no body.
async fn exchange(
    client: &TejiClient,
    mut request: reqwest::RequestBuilder,
    path: &str,
    may_be_empty: bool,
) -> Result<Value> {
    request = request.header(ACCEPT, "application/json");
    if let Some(token) = client.access_token() {
        let mut token = HeaderValue::from_str(token.expose())
            .map_err(|_| Error::InvalidInput("invalid Dhan access token"))?;
        token.set_sensitive(true);
        request = request.header("access-token", token);
    }
    let response = request.send().await.map_err(transport_error)?;
    let status = response.status().as_u16();
    let body = response.bytes().await.map_err(transport_error)?;
    if client.is_sandbox() && sandbox_lacks(status, path, &body) {
        return Err(Error::Refused(NOT_IN_SANDBOX.into()));
    }
    if !(200..300).contains(&status) {
        return Err(api_error(status, path, &body));
    }
    if may_be_empty && body.is_empty() {
        return Ok(Value::Null);
    }
    let reply: Value = serde_json::from_slice(&body).map_err(|err| Error::decode(path, err))?;
    // The price requests can fail inside a successful reply.
    if matches!(reply["status"].as_str(), Some("failed" | "failure")) {
        return Err(api_error(status, path, &body));
    }
    Ok(reply)
}

/// Said when practice mode asks for something the sandbox does not have.
pub const NOT_IN_SANDBOX: &str = "Dhan's sandbox does not have this, so practice mode cannot do it";

/// Whether the sandbox has no such request. Dhan's own errors have a code, and this has
/// none. The sandbox turns the kill switch but does not say how it is set.
fn sandbox_lacks(status: u16, path: &str, body: &[u8]) -> bool {
    status == 404 && serde_json::from_slice::<DhanError>(body).is_err()
        || status == 400 && path == "/v2/killswitch"
}

/// One Dhan object. Dhan is not strict about types, so a number may arrive as text.
#[derive(Clone, Copy)]
struct Row<'a>(&'a Value);

fn invalid(key: &str, value: &Value) -> serde_json::Error {
    use serde::de::Error as _;
    serde_json::Error::custom(format!("unexpected {key} from Dhan: {value}"))
}

impl Row<'_> {
    fn text(self, key: &str) -> Shaped<String> {
        match &self.0[key] {
            Value::String(text) => Ok(text.clone()),
            Value::Number(number) => Ok(number.to_string()),
            other => Err(invalid(key, other)),
        }
    }

    /// `None` for the ways Dhan writes nothing: `""`, `NA` and year one.
    fn optional(self, key: &str) -> Option<String> {
        self.text(key)
            .ok()
            .filter(|text| !matches!(text.as_str(), "" | "NA") && !text.starts_with("0001-"))
    }

    fn num(self, key: &str) -> Shaped<f64> {
        let value = &self.0[key];
        value
            .as_f64()
            .or_else(|| value.as_str()?.trim().parse().ok())
            .filter(|number| number.is_finite())
            .ok_or_else(|| invalid(key, value))
    }

    /// For a field Dhan may leave out when it has nothing to say.
    fn num_or_zero(self, key: &str) -> Shaped<f64> {
        if self.0[key].is_null() {
            Ok(0.0)
        } else {
            self.num(key)
        }
    }
}

trait Rows {
    /// The rows of a list, or one object as the only row.
    fn rows(&self) -> impl Iterator<Item = Row<'_>>;
}

impl Rows for Value {
    fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        self.as_array()
            .map_or_else(|| std::slice::from_ref(self), Vec::as_slice)
            .iter()
            .filter(|row| row.is_object())
            .map(Row)
    }
}

/// Kite's exchange and the segment for a Dhan `exchangeSegment`.
#[must_use]
pub fn segment(name: &str) -> Option<(&'static str, DhanSegment)> {
    Some(match name {
        "NSE_EQ" => ("NSE", DhanSegment::NseEq),
        "BSE_EQ" => ("BSE", DhanSegment::BseEq),
        "NSE_FNO" => ("NFO", DhanSegment::NseFno),
        "BSE_FNO" => ("BFO", DhanSegment::BseFno),
        "NSE_CURRENCY" => ("CDS", DhanSegment::NseCurrency),
        "BSE_CURRENCY" => ("BCD", DhanSegment::BseCurrency),
        "MCX_COMM" => ("MCX", DhanSegment::Mcx),
        _ => return None,
    })
}

/// Dhan's name for the segment in a [`dhan_token`].
#[must_use]
pub fn dhan_segment(token: u32) -> Option<&'static str> {
    Some(match token % 16 {
        0 => "IDX_I",
        1 => "NSE_EQ",
        2 => "NSE_FNO",
        3 => "NSE_CURRENCY",
        4 => "BSE_EQ",
        5 => "MCX_COMM",
        7 => "BSE_CURRENCY",
        8 => "BSE_FNO",
        14 => "INX_EQ",
        _ => return None,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DhanError {
    error_code: String,
    #[serde(default)]
    error_message: String,
}

/// The price requests answer `{"data":{"806":"Data APIs not Subscribed"},"status":"failed"}`.
fn data_error(body: &[u8]) -> Option<DhanError> {
    let reply: Value = serde_json::from_slice(body).ok()?;
    let (code, message) = reply["data"].as_object()?.iter().next()?;
    code.parse::<u16>().ok()?;
    Some(DhanError {
        error_code: code.clone(),
        error_message: message.as_str().unwrap_or_default().to_owned(),
    })
}

/// What Dhan's code means, for the ones a user can act on.
fn advice(code: &str, path: &str) -> &'static str {
    let data = [
        "/v2/marketfeed",
        "/v2/charts",
        "/v2/optionchain",
        "/v2/data/companyinfo",
    ]
    .iter()
    .any(|start| path.starts_with(start));
    let pro = [DataPath::Movers, DataPath::News, DataPath::Technical]
        .iter()
        .any(|pro| path == pro.path());
    match code {
        "806" | "DH-902" if pro => NEEDS_PRO_PLAN,
        "806" => NEEDS_DATA_PLAN,
        "DH-902" if data => NEEDS_DATA_PLAN,
        "DH-911" => ". Dhan takes orders only from your account's static IP",
        _ => "",
    }
}

/// Ends every error that means the account does not have the larger data plan.
pub const NEEDS_PRO_PLAN: &str = ". News, movers and technical data need Dhan's ₹999 data plan";

/// Ends every error that means the account has no data plan.
pub const NEEDS_DATA_PLAN: &str =
    ". Quotes, candles, option chains and live prices need Dhan's paid data plan";

/// Said after a refusal that can mean the shares are not approved for sale.
pub const APPROVE_SHARES: &str =
    "if you have not approved these shares for sale today, run `teji edis approve`";

/// Whether Dhan's reason for refusing an order can mean that. Dhan does not document the
/// words, so this looks for the names of the approval and for a short holding.
#[must_use]
pub fn may_need_approval(reason: &str) -> bool {
    let reason = reason.to_ascii_lowercase();
    [
        "edis",
        "tpin",
        "t-pin",
        "cdsl",
        "ddpi",
        "insufficient holding",
        "scrip limit insufficient",
    ]
    .iter()
    .any(|words| reason.contains(words))
}

fn api_error(status: u16, path: &str, body: &[u8]) -> Error {
    let parsed = serde_json::from_slice::<DhanError>(body).ok();
    let Some(error) = parsed.or_else(|| data_error(body)) else {
        return Error::Http {
            status,
            path: path.split('?').next().unwrap_or_default().to_owned(),
        };
    };
    let kind = match error.error_code.as_str() {
        "DH-901" | "807" | "808" | "809" | "810" => ErrorKind::Token,
        "DH-902" | "DH-911" | "806" => ErrorKind::Permission,
        "DH-903" => ErrorKind::User,
        "DH-904" | "DH-909" | "805" => ErrorKind::Network,
        "DH-905" | "804" | "811" | "812" | "813" | "814" => ErrorKind::Input,
        "DH-906" => ErrorKind::Order,
        "DH-907" => ErrorKind::Data,
        _ => ErrorKind::General,
    };
    ApiError::new(
        kind,
        format!(
            "{}: {}{}",
            error.error_code,
            error.error_message,
            advice(&error.error_code, path)
        ),
        status,
        None,
    )
    .into()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DhanHolding {
    exchange: String,
    trading_symbol: String,
    security_id: String,
    isin: Option<String>,
    total_qty: f64,
    dp_qty: f64,
    #[serde(rename = "t1Qty")]
    t1_qty: f64,
    #[serde(default, rename = "mtf_t1_qty")]
    mtf_t1_qty: f64,
    #[serde(default, rename = "mtf_qty")]
    mtf_qty: f64,
    collateral_qty: f64,
    avg_cost_price: f64,
    last_traded_price: f64,
}

fn holdings(data: &Value) -> std::result::Result<Value, serde_json::Error> {
    let rows: Vec<DhanHolding> = Vec::deserialize(data)?;
    rows.iter()
        .map(holding)
        .collect::<std::result::Result<Vec<_>, _>>()
        .map(Value::Array)
}

/// Dhan has no previous close, so the day's change is left out, not sent as zero.
fn holding(row: &DhanHolding) -> std::result::Result<Value, serde_json::Error> {
    use serde::de::Error as _;
    // `ALL` is a stock listed on both exchanges, under its NSE security ID.
    let (exchange, segment) = match row.exchange.as_str() {
        "ALL" | "NSE" => ("NSE", DhanSegment::NseEq),
        "BSE" => ("BSE", DhanSegment::BseEq),
        "MCX" => ("MCX", DhanSegment::Mcx),
        other => {
            return Err(serde_json::Error::custom(format!(
                "unknown holding exchange {other:?}"
            )));
        }
    };
    let token = row
        .security_id
        .parse()
        .ok()
        .and_then(|id| dhan_token(id, segment))
        .ok_or_else(|| {
            serde_json::Error::custom(format!("invalid security ID {:?}", row.security_id))
        })?;
    let mtf = row.mtf_qty + row.mtf_t1_qty;
    let free = row.total_qty - row.t1_qty - row.collateral_qty;
    // Dhan does not say whether its total counts MTF shares, and the rest must
    // add up. Such a row is shown, but kept out of the totals.
    let discrepancy =
        mtf > 0.0 || free < 0.0 || (row.total_qty - row.dp_qty - row.t1_qty).abs() > 0.5;
    Ok(json!({
        "tradingsymbol": row.trading_symbol,
        "exchange": exchange,
        "instrument_token": token,
        "isin": row.isin.as_deref().unwrap_or_default(),
        "product": "CNC",
        "price": 0.0,
        "used_quantity": 0,
        "quantity": free.max(0.0),
        "t1_quantity": row.t1_qty,
        "realised_quantity": row.dp_qty,
        "authorised_quantity": 0,
        "opening_quantity": row.total_qty,
        "collateral_quantity": row.collateral_qty,
        "collateral_type": "",
        "discrepancy": discrepancy,
        "average_price": row.avg_cost_price,
        "last_price": row.last_traded_price,
        "close_price": 0.0,
        "pnl": (row.last_traded_price - row.avg_cost_price) * row.total_qty,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Exchange, Holding, OrderParams, Variety};
    use httpmock::Method::{GET, POST};
    use httpmock::MockServer;

    fn client(server: &MockServer) -> TejiClient {
        TejiClient::builder("dhan")
            .dhan()
            .base_url(server.base_url())
            .access_token(AccessToken::new("jwt").unwrap())
            .build()
            .unwrap()
    }

    /// `(token, name, kind)` rows.
    struct List(Vec<(u32, &'static str, &'static str)>);

    impl DhanInstruments for List {
        fn by_token(&self, token: u32) -> Option<DhanInstrument> {
            let (token, name, kind) = self.0.iter().find(|row| row.0 == token)?;
            let (exchange, tradingsymbol) = name.split_once(':')?;
            Some(DhanInstrument {
                token: *token,
                exchange: exchange.into(),
                tradingsymbol: tradingsymbol.into(),
                kind,
            })
        }
        fn token(&self, name: &str) -> Option<u32> {
            Some(self.0.iter().find(|row| row.1 == name)?.0)
        }
    }

    const IDEA: u32 = 14_366 * 16 + 1;
    const NIFTY_CALL: u32 = 42_528 * 16 + 2;
    const GOLD: u32 = 440_000 * 16 + 5;

    fn listed(server: &MockServer) -> TejiClient {
        TejiClient::builder("1000000132")
            .dhan()
            .base_url(server.base_url())
            .dhan_instruments(DhanInstrumentLoader::new(|| async {
                Ok(Arc::new(List(vec![
                    (IDEA, "NSE:IDEA", "EQUITY"),
                    (NIFTY_CALL, "NFO:NIFTY26DEC25000CE", "OPTIDX"),
                    (GOLD, "MCX:GOLDM27JANFUT", "FUTCOM"),
                ])) as Arc<dyn DhanInstruments>)
            }))
            .access_token(AccessToken::new("jwt").unwrap())
            .build()
            .unwrap()
    }

    async fn serve(server: &MockServer, path: &str, status: u16, body: Value) {
        server
            .mock_async(|when, then| {
                when.path(path).header("access-token", "jwt");
                then.status(status).json_body(body);
            })
            .await;
    }

    /// Checks one number without comparing floats exactly.
    #[track_caller]
    fn close(got: f64, want: f64) {
        assert!((got - want).abs() < 1e-9, "{got} is not {want}");
    }

    fn position(segment: &str, id: &str, change: &Value) -> Value {
        let mut row = json!({
            "dhanClientId": "1000000132", "tradingSymbol": "Dhan-Name", "securityId": id,
            "positionType": "LONG", "exchangeSegment": segment, "productType": "MARGIN",
            "buyAvg": 100.0, "costPrice": 100.0, "buyQty": 150, "sellAvg": 0.0, "sellQty": 0,
            "netQty": 150, "realizedProfit": 0.0, "unrealizedProfit": 1500.0,
            "rbiReferenceRate": 1.0, "multiplier": 1, "carryForwardBuyQty": 0,
            "carryForwardSellQty": 0, "carryForwardBuyValue": 0.0, "carryForwardSellValue": 0.0,
            "dayBuyQty": 150, "daySellQty": 0, "dayBuyValue": 15000.0, "daySellValue": 0.0,
            "drvExpiryDate": "2026-12-29", "drvOptionType": "CALL", "drvStrikePrice": 25000.0,
            "crossCurrency": false
        });
        row.as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        row
    }

    #[tokio::test]
    async fn positions_take_their_name_and_last_price() {
        let server = MockServer::start_async().await;
        let carried = json!({"carryForwardBuyQty": 150, "dayBuyQty": 0, "dayBuyValue": 0.0});
        let closed = json!({"netQty": 0, "sellQty": 150, "sellAvg": 110.0, "realizedProfit": 1500.0,
                            "unrealizedProfit": 0.0});
        serve(
            &server,
            "/v2/positions",
            200,
            json!([
                position("NSE_FNO", "42528", &json!({})),
                position("NSE_FNO", "42528", &carried),
                position("MCX_COMM", "440000", &json!({"multiplier": 10})),
                position("NSE_FNO", "42529", &closed),
            ]),
        )
        .await;
        let net = listed(&server).positions().await.unwrap().net;
        let [today, carried, gold, closed] = &net[..] else {
            panic!("{net:?}")
        };
        assert_eq!(
            (&*today.exchange, &*today.tradingsymbol),
            ("NFO", "NIFTY26DEC25000CE")
        );
        assert_eq!((today.quantity, &*today.product), (150, "NRML"));
        close(today.last_price, 110.0);
        close(today.pnl, 1500.0);
        assert_eq!(today.m2m, Some(1500.0));
        // For a carried position the day's profit is unknown, not zero.
        assert_eq!((carried.m2m, carried.overnight_quantity), (None, 150));
        assert_eq!(gold.tradingsymbol, "GOLDM27JANFUT");
        close(gold.last_price, 0.0);
        close(gold.pnl, 1500.0);
        // Not in the list, so it keeps Dhan's name.
        assert_eq!(closed.tradingsymbol, "Dhan-Name");
        close(closed.pnl, 1500.0);
    }

    #[tokio::test]
    async fn positions_still_load_without_the_instrument_list() {
        let server = MockServer::start_async().await;
        serve(
            &server,
            "/v2/positions",
            200,
            json!([position("NSE_FNO", "42528", &json!({}))]),
        )
        .await;
        let net = client(&server).positions().await.unwrap().net;
        assert_eq!(net[0].tradingsymbol, "Dhan-Name");
    }

    #[tokio::test]
    async fn funds_are_one_balance() {
        let server = MockServer::start_async().await;
        serve(
            &server,
            "/v2/fundlimit",
            200,
            json!({
                "dhanClientId": "1000000132", "availabelBalance": 98440.0, "sodLimit": 113_642,
                "collateralAmount": 0.0, "receiveableAmount": 0.0, "utilizedAmount": 15202.0,
                "blockedPayoutAmount": 0.0, "withdrawableBalance": 98310.0
            }),
        )
        .await;
        let api = listed(&server);
        let raw = api.margins().raw().await.unwrap();
        assert!(raw.get("commodity").is_none());
        close(api.margins().await.unwrap().equity.net, 98440.0);
        assert_eq!(raw["equity"]["available"]["withdrawable"], 98310.0);
        let one = api
            .call(Request::get("/user/margins/equity"))
            .raw()
            .await
            .unwrap();
        assert_eq!(one, raw["equity"]);
        assert_eq!(one["utilised"]["debits"], 15202.0);
    }

    /// The sample reply in Dhan's documentation, as a stop order that is part filled.
    fn order() -> Value {
        json!({
            "dhanClientId": "1000000132", "orderId": "112111182198", "correlationId": "",
            "orderStatus": "PENDING", "transactionType": "BUY", "exchangeSegment": "NSE_EQ",
            "productType": "INTRADAY", "orderType": "STOP_LOSS", "validity": "DAY",
            "tradingSymbol": "IDEA", "securityId": "14366", "quantity": 5,
            "disclosedQuantity": 0, "price": 13.0, "triggerPrice": 12.9,
            "afterMarketOrder": false, "boProfitValue": 0.0, "boStopLossValue": 0.0,
            "legName": null, "createTime": "2026-11-24 13:33:03",
            "updateTime": "2026-11-24 13:33:03", "exchangeTime": "2026-11-24 13:33:03",
            "drvExpiryDate": null, "drvOptionType": null, "drvStrikePrice": 0.0,
            "omsErrorCode": null, "omsErrorDescription": null, "algoId": "string",
            "remainingQuantity": 3, "averageTradedPrice": 0, "filledQty": 2
        })
    }

    #[tokio::test]
    async fn orders_use_kite_words() {
        let server = MockServer::start_async().await;
        serve(&server, "/v2/orders", 200, json!([order()])).await;
        let mut traded = order();
        traded["orderStatus"] = json!("TRADED");
        // Dhan answers for one order with an object, not a list.
        serve(&server, "/v2/orders/112111182198", 200, traded).await;
        let api = listed(&server);
        let order = &api.orders().await.unwrap()[0];
        assert_eq!(
            (&*order.status, &*order.order_type),
            ("TRIGGER PENDING", "SL")
        );
        assert_eq!((order.filled_quantity, order.pending_quantity), (2.0, 3.0));
        assert_eq!((&*order.product, order.tag.as_deref()), ("MIS", None));
        let history = api.order_history("112111182198").await.unwrap();
        assert_eq!((history.len(), &*history[0].status), (1, "COMPLETE"));
    }

    #[tokio::test]
    async fn an_order_that_was_modified_is_still_open() {
        let server = MockServer::start_async().await;
        let mut modified = order();
        modified["orderStatus"] = json!("MODIFIED");
        let mut limit = modified.clone();
        limit["orderType"] = json!("LIMIT");
        serve(&server, "/v2/orders", 200, json!([modified, limit])).await;
        let orders = listed(&server).orders().await.unwrap();
        assert_eq!(
            [&*orders[0].status, &*orders[1].status],
            ["TRIGGER PENDING", "OPEN"]
        );
        assert_eq!(orders[0].pending_quantity, 3.0);
    }

    #[tokio::test]
    async fn trades_decode() {
        let server = MockServer::start_async().await;
        serve(
            &server,
            "/v2/trades",
            200,
            json!([{
                "dhanClientId": "1000000132", "orderId": "112111182045",
                "exchangeOrderId": "15112111182045", "exchangeTradeId": "15112111182045",
                "transactionType": "BUY", "exchangeSegment": "NSE_EQ", "productType": "CNC",
                "orderType": "LIMIT", "tradingSymbol": "IDEA", "securityId": "14366",
                "tradedQuantity": 40, "tradedPrice": 12.95, "createTime": "2026-11-10 11:20:06",
                "updateTime": "2026-11-25 17:35:12", "exchangeTime": "2026-11-10 11:25:20"
            }]),
        )
        .await;
        let trade = &listed(&server).trades().await.unwrap()[0];
        assert_eq!((&*trade.tradingsymbol, trade.quantity), ("IDEA", 40.0));
        close(trade.average_price, 12.95);
    }

    #[tokio::test]
    async fn an_oco_forever_order_is_one_trigger_with_its_prices_in_order() {
        let server = MockServer::start_async().await;
        let row = |id: &str, kind: &str, leg: &str, trigger: f64| {
            json!({
                "dhanClientId": "1000000132", "orderId": id, "orderStatus": "CONFIRM",
                "transactionType": "SELL", "exchangeSegment": "NSE_EQ", "productType": "CNC",
                "orderType": kind, "tradingSymbol": "IDEA", "securityId": "14366",
                "quantity": 10, "price": trigger, "triggerPrice": trigger, "legName": leg,
                "createTime": "2026-08-05 12:41:19", "updateTime": null, "exchangeTime": null,
                "drvExpiryDate": null, "drvOptionType": null, "drvStrikePrice": 0
            })
        };
        serve(
            &server,
            "/v2/forever/orders",
            200,
            json!([
                row("1132208051115", "OCO", "TARGET_LEG", 15.0),
                row("1132208051116", "SINGLE", "ENTRY_LEG", 11.0),
                row("1132208051115", "OCO", "STOP_LOSS_LEG", 12.0),
            ]),
        )
        .await;
        let api = listed(&server);
        let all = api.gtts().await.unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].condition.trigger_values, [12.0, 15.0]);
        let one = api.gtt(1_132_208_051_115).raw().await.unwrap();
        assert_eq!(
            (&one["type"], &one["status"]),
            (&json!("two-leg"), &json!("active"))
        );
        assert_eq!(one["orders"][0]["leg"], "STOP_LOSS_LEG");
        assert_eq!(one["orders"][1]["leg"], "TARGET_LEG");
        assert!(api.gtt(5).raw().await.is_err());
    }

    #[tokio::test]
    async fn quotes_ask_by_number_and_answer_by_name() {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(|when, then| {
                when.method(POST)
                    .path("/v2/marketfeed/quote")
                    .header("client-id", "1000000132")
                    .header("access-token", "jwt")
                    .json_body(json!({"NSE_EQ": [14366], "NSE_FNO": [42528]}));
                then.status(200).json_body(json!({
                    "data": {"NSE_FNO": {"42528": {
                        "average_price": 0, "buy_quantity": 1825, "sell_quantity": 0,
                        "depth": {"buy": [{"quantity": 1825, "orders": 1, "price": 77.55}],
                                  "sell": [{"quantity": 0, "orders": 0, "price": 0}]},
                        "last_price": 368.15, "last_quantity": 0,
                        "last_trade_time": "13/11/2026 15:29:59",
                        "lower_circuit_limit": 48.25, "upper_circuit_limit": 510.85,
                        "net_change": 0, "volume": 0, "oi": 5, "oi_day_high": 0, "oi_day_low": 0,
                        "ohlc": {"open": 0, "close": 368.15, "high": 0, "low": 0}
                    }}}, "status": "success"
                }));
            })
            .await;
        let quotes = listed(&server)
            .quote(&["NSE:IDEA", "NFO:NIFTY26DEC25000CE", "NSE:NOBODY"])
            .await
            .unwrap();
        mock.assert_async().await;
        assert_eq!(quotes.len(), 1);
        let quote = &quotes["NFO:NIFTY26DEC25000CE"];
        assert_eq!(quote.instrument_token, NIFTY_CALL);
        close(quote.last_price, 368.15);
        assert_eq!(quote.timestamp, None);
    }

    #[tokio::test]
    async fn quote_requests_are_a_second_apart() {
        let server = MockServer::start_async().await;
        let body = json!({"data": {}, "status": "success"});
        serve(&server, "/v2/marketfeed/ltp", 200, body).await;
        let api = listed(&server);
        let started = std::time::Instant::now();
        let ask = async || api.ltp(&["NSE:IDEA"]).await.unwrap();
        tokio::join!(ask(), ask());
        assert!(started.elapsed() >= std::time::Duration::from_secs(1));
    }

    #[tokio::test]
    async fn prices_without_a_client_id_say_what_to_do() {
        let server = MockServer::start_async().await;
        let mut api = listed(&server);
        api = TejiClient::builder("dhan")
            .dhan()
            .base_url(server.base_url())
            .dhan_instruments(api.dhan_instruments().unwrap().clone())
            .access_token(AccessToken::new("jwt").unwrap())
            .build()
            .unwrap();
        let error = api.ltp(&["NSE:IDEA"]).await.unwrap_err();
        assert!(error.to_string().contains("client ID"), "{error}");
        assert!(api.ticker().spawn().is_err());
    }

    #[tokio::test]
    async fn no_data_plan_is_explained() {
        for (status, body) in [
            (
                200,
                json!({"data": {"806": "Data APIs not Subscribed"}, "status": "failed"}),
            ),
            (
                401,
                json!({"data": {"806": "Data APIs not Subscribed"}, "status": "failed"}),
            ),
            (
                400,
                json!({"errorType": "Invalid_Access", "errorCode": "DH-902",
                         "errorMessage": "User has not subscribed to Data APIs"}),
            ),
        ] {
            let server = MockServer::start_async().await;
            serve(&server, "/v2/marketfeed/ltp", status, body).await;
            let error = listed(&server).ltp(&["NSE:IDEA"]).await.unwrap_err();
            assert!(!error.is_session_expired(), "{error}");
            assert!(error.to_string().contains("paid data plan"), "{error}");
        }
    }

    #[tokio::test]
    async fn minute_candles_are_asked_for_in_ninety_day_parts() {
        let server = MockServer::start_async().await;
        let part = async |from: &str, to: &str, time: i64| {
            let body = json!({
                "securityId": "42528", "exchangeSegment": "NSE_FNO", "instrument": "OPTIDX",
                "interval": "5", "oi": true, "fromDate": from, "toDate": to
            });
            server
                .mock_async(|when, then| {
                    when.method(POST)
                        .path("/v2/charts/intraday")
                        .json_body(body);
                    then.status(200).json_body(json!({
                        "open": [10.0], "high": [12.0], "low": [9.0], "close": [11.0],
                        "volume": [75], "timestamp": [time], "open_interest": [500]
                    }));
                })
                .await
                .id
        };
        // 9:15 on 1 September, and 9:15 on 1 December.
        part("2026-09-01", "2026-11-30", 1_788_234_300).await;
        part("2026-11-30", "2026-12-02", 1_796_096_700).await;
        let day = |text: &str| moment_of(text);
        let candles = listed(&server)
            .historical_data(
                NIFTY_CALL,
                "5minute",
                day("2026-09-01 00:00:00"),
                day("2026-12-01 23:59:59"),
                false,
                true,
            )
            .raw()
            .await
            .unwrap();
        assert_eq!(
            candles["candles"],
            json!([
                ["2026-09-01T09:15:00+0530", 10.0, 12.0, 9.0, 11.0, 75, 500],
                ["2026-12-01T09:15:00+0530", 10.0, 12.0, 9.0, 11.0, 75, 500]
            ])
        );
    }

    fn moment_of(text: &str) -> chrono::NaiveDateTime {
        text.replace(' ', "T").parse().unwrap()
    }

    /// The sample reply in Dhan's documentation.
    fn idea() -> Value {
        json!({
            "exchange": "ALL", "tradingSymbol": "IDEA", "securityId": "14366",
            "isin": "INE669E01016", "totalQty": 1, "dpQty": 1, "t1Qty": 0,
            "mtf_t1_qty": 0, "mtf_qty": 0, "availableQty": 1, "collateralQty": 0,
            "avgCostPrice": 12.97, "lastTradedPrice": 13.97
        })
    }

    async fn fetch(status: u16, body: Value) -> Result<Vec<Holding>> {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(|when, then| {
                when.method(GET)
                    .path("/v2/holdings")
                    .header("access-token", "jwt")
                    .header_missing("authorization")
                    .header_missing("x-kite-version");
                then.status(status).json_body(body);
            })
            .await;
        let result = client(&server).holdings().await;
        mock.assert_async().await;
        result
    }

    #[tokio::test]
    async fn the_documented_holding_decodes_as_a_kite_holding() {
        let rows = fetch(200, json!([idea()])).await.unwrap();
        let row = &rows[0];
        assert_eq!((&*row.tradingsymbol, &*row.exchange), ("IDEA", "NSE"));
        assert_eq!(row.instrument_token, 14366 * 16 + 1);
        assert_eq!((row.quantity, row.t1_quantity), (1, 0));
        assert!((row.pnl - 1.0).abs() < 1e-9);
        assert!(!row.discrepancy);
        assert_eq!(row.day_change, None);
        assert_eq!(row.day_change_percentage, None);
    }

    #[tokio::test]
    async fn unsettled_and_pledged_shares_are_counted_once() {
        let mut row = idea();
        row["totalQty"] = json!(100);
        row["dpQty"] = json!(90);
        row["t1Qty"] = json!(10);
        row["collateralQty"] = json!(40);
        let rows = fetch(200, json!([row])).await.unwrap();
        let row = &rows[0];
        assert_eq!(
            (row.quantity, row.t1_quantity, row.collateral_quantity),
            (50, 10, 40)
        );
        assert!(!row.discrepancy);
    }

    #[tokio::test]
    async fn quantities_that_do_not_add_up_are_flagged() {
        for change in [
            json!({"mtf_qty": 5}),
            json!({"totalQty": 7}),
            json!({"collateralQty": 3}),
        ] {
            let mut row = idea();
            row.as_object_mut()
                .unwrap()
                .extend(change.as_object().unwrap().clone());
            assert!(
                fetch(200, json!([row])).await.unwrap()[0].discrepancy,
                "{change}"
            );
        }
    }

    #[tokio::test]
    async fn an_account_without_holdings_is_empty() {
        let body = json!({"errorType": "HOLDING_ERROR", "errorCode": "DH-1111", "errorMessage": "No holdings available"});
        assert!(fetch(500, body).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_rejected_token_is_an_expired_session() {
        let error = fetch(
            401,
            json!({"errorType": "Invalid_Authentication", "errorCode": "DH-901",
                   "errorMessage": "Client ID or user generated access token is invalid or expired."}),
        )
        .await
        .unwrap_err();
        assert!(error.is_session_expired());
        assert!(error.to_string().contains("DH-901"), "{error}");
    }

    #[tokio::test]
    async fn an_unconverted_call_is_never_sent() {
        let server = MockServer::start_async().await;
        let any = server
            .mock_async(|when, then| {
                when.any_request();
                then.status(200).json_body(json!({}));
            })
            .await;
        let api = client(&server);
        let order = OrderParams::new()
            .exchange(Exchange::Nse)
            .tradingsymbol("IDEA")
            .quantity(1);
        let refused = |error: Error| {
            assert!(matches!(
                error,
                Error::NotConverted { .. } | Error::Refused(_)
            ));
        };
        refused(api.place_order(Variety::Regular, order).await.unwrap_err());
        for method in [Method::POST, Method::PUT, Method::DELETE, Method::PATCH] {
            for path in [
                "/v2/orders",
                "/v2/marketfeed/ltp",
                "/orders",
                "/orders/1",
                "/gtt/triggers",
                "/gtt/triggers/1",
                "/portfolio/positions",
                "/quote",
            ] {
                let request = Request::new(method.clone(), path);
                refused(api.call(request).raw().await.unwrap_err());
            }
        }
        for path in [
            "/mf/orders",
            "/portfolio/auctions",
            "/user/profile/full",
            "/orders/1/2/3",
        ] {
            refused(api.call(Request::get(path)).raw().await.unwrap_err());
        }
        any.assert_calls_async(0).await;
    }

    #[tokio::test]
    async fn any_dhan_path_can_be_read() {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(GET).path("/v2/profile");
                then.status(200)
                    .json_body(json!({"dhanClientId": "1000000132"}));
            })
            .await;
        let value = client(&server)
            .call(Request::get("/v2/profile"))
            .raw()
            .await
            .unwrap();
        assert_eq!(value["dhanClientId"], "1000000132");
    }

    #[test]
    fn the_segment_keeps_a_shared_security_id_apart() {
        assert_ne!(
            dhan_token(13, DhanSegment::Index),
            dhan_token(13, DhanSegment::NseEq)
        );
        assert_eq!(dhan_token(u32::MAX, DhanSegment::Index), None);
    }

    /// Watchlists are answered here, and nothing about them goes to Dhan.
    #[tokio::test]
    async fn watchlist_requests_stay_on_this_computer() {
        let server = MockServer::start_async().await;
        let any = server
            .mock_async(|_, then| {
                then.status(200).json_body(json!([]));
            })
            .await;
        let api = TejiClient::builder("1000000132")
            .dhan()
            .base_url(server.base_url())
            .access_token(AccessToken::new("jwt").unwrap())
            .local_watchlists(LocalStore::new(|request| async move {
                match request.method().as_str() {
                    "GET" => Ok(json!([{"items": []}])),
                    _ => Err("no such watchlist".to_owned()),
                }
            }))
            .build()
            .unwrap();
        let listed = api.call(Request::get("/api/marketwatch")).raw().await;
        assert_eq!(listed.unwrap(), json!([{"items": []}]));
        let refused = api.call(Request::delete("/api/marketwatch/9")).raw().await;
        assert!(
            refused
                .unwrap_err()
                .to_string()
                .contains("no such watchlist")
        );
        // Without a local store the request is refused, not sent.
        let bare = client(&server).call(Request::get("/api/marketwatch")).raw();
        assert!(matches!(bare.await, Err(Error::NotConverted { .. })));
        assert_eq!(any.calls_async().await, 0);
    }

    #[tokio::test]
    async fn a_quote_can_be_asked_by_token() {
        let server = MockServer::start_async().await;
        serve(
            &server,
            "/v2/marketfeed/ltp",
            200,
            json!({"status": "success", "data": {"NSE_EQ": {"14366": {"last_price": 12.97}}}}),
        )
        .await;
        let quotes = listed(&server).ltp(&[&IDEA.to_string()]).await.unwrap();
        close(quotes[&IDEA.to_string()].last_price, 12.97);
    }

    #[tokio::test]
    async fn signing_in_never_shows_the_pin_or_the_secret() {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(POST)
                    .path("/app/generateAccessToken")
                    .query_param("dhanClientId", "1000000132")
                    .query_param("pin", "913577")
                    .query_param("totp", "424242");
                then.json_body(json!({
                    "dhanClientId": "1000000132", "accessToken": "new-jwt",
                    "expiryTime": "2026-12-27T09:00:00.000"
                }));
            })
            .await;
        server
            .mock_async(|when, then| {
                when.path("/app/generateAccessToken")
                    .query_param("totp", "000000");
                then.json_body(json!({ "status": "error", "message": "Invalid TOTP" }));
            })
            .await;
        let at = |url: String| {
            let client = TejiClient::builder("1000000132").dhan().base_url(url);
            client.build().unwrap()
        };
        let client = at(server.base_url());
        let pin = |code| SignIn::Pin {
            pin: "913577",
            code,
        };
        let new = client.dhan_sign_in(pin("424242")).await.unwrap();
        assert_eq!(new.token.expose(), "new-jwt");
        assert_eq!(new.client_id.as_deref(), Some("1000000132"));
        let wrong = client.dhan_sign_in(pin("000000")).await.unwrap_err();
        assert!(wrong.to_string().contains("Invalid TOTP"), "{wrong}");

        // Nothing listens there, and nothing matches here.
        let lost = at("http://127.0.0.1:1".into());
        let key = SignIn::ApiKey {
            key: "key",
            secret: "hush-hush",
            token_id: "id-913577",
        };
        for error in [
            lost.dhan_sign_in(pin("1")).await.unwrap_err(),
            client.dhan_sign_in(pin("1")).await.unwrap_err(),
            client.dhan_sign_in(key).await.unwrap_err(),
        ] {
            let mut shown = format!("{error:?} {error}");
            let mut cause = std::error::Error::source(&error);
            while let Some(source) = cause {
                shown = format!("{shown} {source:?} {source}");
                cause = source.source();
            }
            assert!(
                !shown.contains("913577") && !shown.contains("hush"),
                "{shown}"
            );
        }
    }
}
