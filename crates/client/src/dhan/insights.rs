//! Market movers, news, company facts and option Greeks.

use super::market::{self, DataPath};
use super::{
    DhanInstrument, DhanInstruments, DhanSegment, Row, Rows, dhan_segment, instruments, invalid,
    read_data,
};
use crate::error::ErrorKind;
use crate::{Body, Error, Request, Result, TejiClient};
use serde_json::{Map, Value, json};

/// The rankings of shares, as Kite's screener presets. Dhan ranks shares by price only,
/// and `None` marks the one that teji works out.
const PRESETS: [(&str, &str, Option<&str>, &str, &str); 3] = [
    (
        "top_gainers",
        "Top gainers",
        Some("PRICE_GAINERS"),
        "change_percent",
        "desc",
    ),
    (
        "top_losers",
        "Top losers",
        Some("PRICE_LOSERS"),
        "change_percent",
        "asc",
    ),
    ("top_volume", "Top volume", None, "volume", "desc"),
];

/// The contracts that Dhan ranks: teji's word, the name shown, and Dhan's word.
const CONTRACTS: [(&str, &str, &str); 6] = [
    ("index_options", "Index options", "OPTIDX"),
    ("stock_options", "Stock options", "OPTSTK"),
    ("commodity_options", "Commodity options", "OPTFUT"),
    ("index_futures", "Index futures", "FUTIDX"),
    ("stock_futures", "Stock futures", "FUTSTK"),
    ("commodity_futures", "Commodity futures", "FUTCOM"),
];

/// How it ranks them. The last is for options only.
const RANKINGS: [(&str, &str, &str); 4] = [
    ("oi_gainers", "OI up most", "OI_GAINERS"),
    ("oi_losers", "OI down most", "OI_LOSERS"),
    ("volume", "most traded", "TOP_VOLUME"),
    ("highest_oi", "highest OI", "HIGHEST_OI"),
];

/// The contracts and the ranking that a preset such as `stock_futures_volume` names.
fn contract_preset(key: &str) -> Option<(&'static str, &'static str)> {
    let (word, _, kind) = CONTRACTS.iter().find(|row| key.starts_with(row.0))?;
    let ranking = key.strip_prefix(word)?.strip_prefix('_')?;
    let (_, _, category) = RANKINGS.iter().find(|row| row.0 == ranking)?;
    (kind.starts_with("OPT") || *category != "HIGHEST_OI").then_some((kind, category))
}

/// The most quotes Dhan gives in one request.
const MOST_QUOTES: usize = 1_000;

pub(super) fn presets() -> Value {
    let shares = PRESETS.iter().map(|(key, name, _, order_by, order)| {
        json!({
            "key": key,
            "name": name,
            "type": "preset",
            "query": "market_cap>=0",
            "order_by": order_by,
            "order": order,
        })
    });
    let contracts = CONTRACTS.iter().flat_map(|(word, name, kind)| {
        RANKINGS
            .iter()
            .filter(|row| kind.starts_with("OPT") || row.0 != "highest_oi")
            .map(move |(ranking, title, _)| {
                json!({
                    "key": format!("{word}_{ranking}"),
                    "name": format!("{name}: {title}"),
                    "type": "contracts",
                })
            })
    });
    let presets: Vec<Value> = shares.chain(contracts).collect();
    json!({ "presets": presets })
}

/// One ranking, from Dhan or from quotes when the account's plan has no rankings.
/// `key` names a preset; without one the request says what to sort by.
pub(super) async fn movers(
    client: &TejiClient,
    request: &Request,
    key: Option<&str>,
) -> Result<Value> {
    let pairs = match request.body() {
        Body::Form(form) => form,
        _ => request.query_pairs(),
    };
    let given = |key: &str| {
        pairs
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    };
    let most = given("per_page")
        .and_then(|most| most.parse::<usize>().ok())
        .unwrap_or(25)
        .clamp(1, 100);
    if let Some((kind, category)) = key.and_then(contract_preset) {
        return contracts(client, kind, category, given("expiry"), most).await;
    }
    let &(_, _, category, order_by, order) = PRESETS
        .iter()
        .find(|preset| match key {
            Some(key) => preset.0 == key,
            None => given("order_by") == Some(preset.3) && given("order") == Some(preset.4),
        })
        .ok_or(Error::InvalidInput("Dhan has no such ranking"))?;
    let universe = match given("tags") {
        None => "ALL",
        Some("Nifty 50") => "NIFTY_50",
        Some("Nifty 100") => "NIFTY_100",
        Some("Nifty 500") => "NIFTY_500",
        Some("Nifty F&O Stocks") => FNO,
        // Dhan's own word for one of its other lists.
        Some(word)
            if word
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') =>
        {
            word
        }
        Some(_) => return Err(Error::InvalidInput("Dhan has no such list of shares")),
    };
    let Some(category) = category else {
        if universe != FNO {
            return Err(Error::Refused(
                "Dhan does not rank shares by volume. teji can rank the F&O stocks itself".into(),
            ));
        }
        return ranked(client, order_by, order == "desc", most).await;
    };
    let body = json!({
        "exchangeSegment": "NSE_EQ",
        "instrument": ["EQUITY"],
        "category": category,
        "universe": universe,
        "limit": most,
    });
    let reply = match read_data(client, DataPath::Movers, &body).await {
        Err(Error::Api(error)) if error.kind == ErrorKind::Permission => {
            if universe != FNO {
                return Err(Error::Refused(
                    "Dhan ranks this list only on its ₹999 data plan. teji can rank the F&O stocks itself"
                        .into(),
                ));
            }
            return ranked(client, order_by, order == "desc", most).await;
        }
        reply => reply?,
    };
    let rows = reply["data"]
        .rows()
        .map(|row| {
            Ok(json!({
                "exchange": "NSE",
                "tradingsymbol": row.text("tradingSymbol")?,
                "last_price": row.num("ltp")?,
                "change_percent": row.num("changePercent")?,
                "volume": super::account::whole(row.num_or_zero("volume")?),
            }))
        })
        .collect::<super::Shaped<Vec<Value>>>()
        .map_err(|error| Error::decode(DataPath::Movers.path(), error))?;
    Ok(json!({ "results": rows, "source": "dhan" }))
}

/// A ranking of futures or options that expire on one day, the next unless one is given.
async fn contracts(
    client: &TejiClient,
    kind: &str,
    category: &str,
    expiry: Option<&str>,
    most: usize,
) -> Result<Value> {
    let names = instruments(client).await?;
    let expiry = expiry
        .map(str::to_owned)
        .or_else(|| names.next_expiry(kind))
        .ok_or(Error::InvalidInput(
            "no such contracts are in the instrument list",
        ))?;
    let segment = if matches!(kind, "OPTFUT" | "FUTCOM") {
        "MCX_COMM"
    } else {
        "NSE_FNO"
    };
    let body = json!({
        "exchangeSegment": segment,
        "instrument": [kind],
        "category": category,
        "expiry": expiry,
        "limit": most,
    });
    let reply = read_data(client, DataPath::Movers, &body).await?;
    let rows = reply["data"]
        .rows()
        .map(|row| {
            let known = super::segment(segment)
                .and_then(|(_, segment)| {
                    super::dhan_token(row.text("securityId").ok()?.parse().ok()?, segment)
                })
                .and_then(|token| names.by_token(token));
            let (exchange, symbol) = match known {
                Some(known) => (known.exchange, known.tradingsymbol),
                None => (segment.to_owned(), row.text("displayName")?),
            };
            Ok(json!({
                "exchange": exchange,
                "tradingsymbol": symbol,
                "last_price": row.num("ltp")?,
                "change_percent": row.num("changePercent")?,
                "volume": super::account::whole(row.num_or_zero("volume")?),
                "oi": super::account::whole(row.num_or_zero("openInterest")?),
                "oi_change_percent": row.num("openInterestChangePercent").ok(),
            }))
        })
        .collect::<super::Shaped<Vec<Value>>>()
        .map_err(|error| Error::decode(DataPath::Movers.path(), error))?;
    Ok(json!({ "results": rows, "source": "dhan", "expiry": expiry }))
}

/// Everything Dhan works out from an instrument's candles.
const INDICATORS: [&str; 24] = [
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
    "RSI_14",
    "MACD_HIST",
    "STOCH",
    "STOCHRSI_14",
    "ATR_14",
    "ADX_14",
    "UO",
    "ROC",
    "WILLR",
    "PIVOT_CLASSIC",
    "PIVOT_FIBONACCI",
    "PIVOT_CAMARILLA",
];

pub(super) async fn technical(client: &TejiClient, request: &Request) -> Result<Value> {
    let given = |key: &str| {
        let mut pairs = request.query_pairs().iter();
        pairs
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    };
    let names = instruments(client).await?;
    let found = given("i")
        .and_then(|name| names.token(name))
        .and_then(|token| names.by_token(token))
        .filter(|found| matches!(dhan_segment(found.token), Some("NSE_EQ" | "IDX_I")))
        .ok_or(Error::InvalidInput(
            "Dhan has technical data for NSE shares and indices, such as NSE:INFY",
        ))?;
    let body = json!({
        "securityId": (found.token / 16).to_string(),
        "exchangeSegment": dhan_segment(found.token),
        "instrument": found.kind,
        "timeframe": given("timeframe").unwrap_or("D"),
        "indicators": INDICATORS,
    });
    let mut reply = read_data(client, DataPath::Technical, &body).await?;
    Ok(json!({
        "exchange": found.exchange,
        "tradingsymbol": found.tradingsymbol,
        "timeframe": given("timeframe").unwrap_or("D"),
        "indicators": reply["data"].take(),
    }))
}

const FNO: &str = "FNO_STOCKS";

/// Ranks the shares that have futures and options by their own quotes.
async fn ranked(client: &TejiClient, by: &str, descending: bool, most: usize) -> Result<Value> {
    let names = instruments(client).await?;
    let shares = names.fno_shares();
    let mut asked = Request::get("/quote");
    asked = asked.query(
        shares
            .iter()
            .take(MOST_QUOTES)
            .map(|share| ("i", share.token.to_string())),
    );
    let quotes = market::quotes(client, &asked, DataPath::Quote, names.as_ref()).await?;
    let mut rows: Vec<(f64, Value)> = Vec::new();
    for share in &shares {
        let quote = Row(&quotes[share.token.to_string()]);
        let (Ok(price), Ok(change), Ok(volume)) = (
            quote.num("last_price"),
            quote.num("net_change"),
            quote.num_or_zero("volume"),
        ) else {
            continue;
        };
        let before = price - change;
        if price <= 0.0 || before <= 0.0 {
            continue;
        }
        let percent = change / before * 100.0;
        let wanted = by == "volume" || (percent > 0.0) == descending && percent != 0.0;
        if wanted {
            rows.push((
                if by == "volume" { volume } else { percent },
                json!({
                    "exchange": share.exchange,
                    "tradingsymbol": share.tradingsymbol,
                    "last_price": price,
                    "change_percent": super::account::round(percent),
                    "volume": super::account::whole(volume),
                }),
            ));
        }
    }
    rows.sort_by(|one, other| {
        let order = one.0.total_cmp(&other.0);
        if descending { order.reverse() } else { order }
    });
    let rows: Vec<Value> = rows.into_iter().take(most).map(|(_, row)| row).collect();
    Ok(json!({ "results": rows, "source": "quotes" }))
}

/// The share that `i` names in a request.
fn share(request: &Request, names: &dyn DhanInstruments) -> Result<Option<DhanInstrument>> {
    let Some((_, name)) = request.query_pairs().iter().find(|(key, _)| key == "i") else {
        return Ok(None);
    };
    names
        .token(name)
        .and_then(|token| names.by_token(token))
        .filter(|found| {
            found.kind == "EQUITY" && matches!(dhan_segment(found.token), Some("NSE_EQ" | "BSE_EQ"))
        })
        .map(Some)
        .ok_or_else(|| {
            Error::Refused(format!(
                "{name} is not a share in Dhan's instrument list; try NSE:INFY"
            ))
        })
}

/// Dhan writes these numbers as text.
fn plain(section: &Value) -> Value {
    let Some(section) = section.as_object() else {
        return Value::Null;
    };
    let fields = section.iter().map(|(key, value)| {
        let number = value
            .as_str()
            .and_then(|text| text.trim().parse::<f64>().ok());
        let value = match number.filter(|number| number.is_finite()) {
            // A period is a name, not an amount.
            Some(number) if key != "REPORTING_PERIOD" => json!(number),
            _ => value.clone(),
        };
        (key.to_lowercase(), value)
    });
    Value::Object(fields.collect())
}

pub(super) async fn company(client: &TejiClient, request: &Request) -> Result<Value> {
    let names = instruments(client).await?;
    let share = share(request, names.as_ref())?
        .ok_or(Error::InvalidInput("name one share, such as NSE:INFY"))?;
    let body = json!({
        "securityId": (share.token / 16).to_string(),
        "exchangeSegment": dhan_segment(share.token),
        "instrument": "EQUITY",
        "metrics": ["CO", "RATIOS", "SHP"],
    });
    let reply = read_data(client, DataPath::Company, &body).await?;
    let data = &reply["data"];
    if !data.is_object() {
        return Err(Error::decode(
            DataPath::Company.path(),
            invalid("data", data),
        ));
    }
    Ok(json!({
        "exchange": share.exchange,
        "tradingsymbol": share.tradingsymbol,
        "overview": plain(&data["CO"]),
        "ratios": plain(&data["RATIOS"]),
        "shareholding": plain(&data["SHP"]),
    }))
}

pub(super) async fn news(client: &TejiClient, request: &Request) -> Result<Value> {
    let given = |key: &str| {
        request
            .query_pairs()
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    };
    let most = given("limit")
        .map_or(Some(20), |most| most.parse::<u32>().ok())
        .filter(|most| (1..=50).contains(most))
        .ok_or(Error::InvalidInput("Dhan gives 1 to 50 headlines"))?;
    let mut body = json!({
        "dhanClientId": super::client_id(client.api_key())?,
        "categories": [given("category").unwrap_or("ALL")],
        "limit": most,
    });
    if given("i").is_some() {
        let names = instruments(client).await?;
        let share = share(request, names.as_ref())?;
        body["stockList"] = json!([share.map(|share| (share.token / 16).to_string())]);
    }
    if let Some(universe) = given("universe") {
        body["universe"] = json!(universe);
    }
    let reply = read_data(client, DataPath::News, &body).await?;
    let latest = &reply["data"]["latestNews"];
    if !latest.is_array() && !latest.is_null() {
        return Err(Error::decode(
            DataPath::News.path(),
            invalid("latestNews", latest),
        ));
    }
    let news: Vec<Value> = latest
        .rows()
        .map(|row| {
            let headline = Row(&row.0["newsObject"]);
            json!({
                "published_at": row.optional("publishDate"),
                "tradingsymbol": row.optional("displaySymbol"),
                "company": row.optional("stockName"),
                "title": headline.optional("title"),
                "text": headline.optional("text"),
                "sentiment": headline.optional("overallSentiment").map(|word| word.to_lowercase()),
                "category": row.optional("category"),
            })
        })
        .collect();
    Ok(Value::Array(news))
}

/// The Greeks of every contract of one expiry, by the contract's token.
pub(super) async fn greeks(client: &TejiClient, request: &Request) -> Result<Value> {
    let given = |key: &str| {
        request
            .query_pairs()
            .iter()
            .find(|(name, _)| name == key)
            .map_or("", |(_, value)| value)
    };
    let underlying: u32 = given("token")
        .parse()
        .map_err(|_| Error::InvalidInput("the option chain needs its underlying"))?;
    let segment = dhan_segment(underlying).unwrap_or_default();
    let contracts = match given("exchange") {
        "NFO" => DhanSegment::NseFno,
        "BFO" => DhanSegment::BseFno,
        "MCX" => DhanSegment::Mcx,
        _ => {
            return Err(Error::InvalidInput(
                "Dhan has option chains for NFO, BFO and MCX",
            ));
        }
    };
    let body = json!({
        "UnderlyingScrip": underlying / 16,
        "UnderlyingSeg": segment,
        "Expiry": given("expiry"),
    });
    client.wait_for_chain().await;
    let reply = read_data(client, DataPath::Chain, &body).await?;
    let strikes = reply["data"]["oc"].as_object().ok_or_else(|| {
        Error::decode(
            DataPath::Chain.path(),
            invalid("option chain", &reply["data"]),
        )
    })?;
    let mut all = Map::new();
    for (strike, call, option) in strikes
        .iter()
        .flat_map(|(strike, sides)| [(strike, true, &sides["ce"]), (strike, false, &sides["pe"])])
        .filter(|(_, _, option)| option.is_object())
    {
        let row = Row(option);
        let token = row
            .text("security_id")
            .ok()
            .and_then(|id| super::dhan_token(id.parse().ok()?, contracts));
        let Some(token) = token else { continue };
        let greeks = Row(&option["greeks"]);
        // Dhan sends zeros for an option it has no volatility for.
        let volatility = row.num("implied_volatility").ok().filter(|iv| *iv > 0.0);
        let greek = |key| greeks.num(key).ok().filter(|_| volatility.is_some());
        all.insert(
            token.to_string(),
            json!({
                "iv": volatility,
                "delta": greek("delta"),
                "gamma": greek("gamma"),
                "theta": greek("theta"),
                "vega": greek("vega"),
                "strike": strike.parse::<f64>().ok(),
                "call": call,
                "oi": row.num("oi").ok(),
                "previous_oi": row.num("previous_oi").ok(),
            }),
        );
    }
    Ok(Value::Object(all))
}
