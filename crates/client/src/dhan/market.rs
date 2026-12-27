//! Quotes and candles. Dhan charges for these: they need its data plan.

use super::account::{round, whole};
use super::{DhanInstrument, DhanInstruments, dhan_segment, invalid, read_data};
use crate::{Error, Request, Result, TejiClient};
use chrono::{DateTime, Days, FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use serde_json::{Map, Value, json};
use std::time::Duration;

/// The price requests, which Dhan takes as POST. Naming them here keeps every
/// other POST, such as an order, impossible to send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DataPath {
    Ltp,
    Ohlc,
    Quote,
    Daily,
    Intraday,
    Chain,
    Movers,
    News,
    Company,
    Technical,
    ExpiredOption,
}

impl DataPath {
    pub(super) fn path(self) -> &'static str {
        match self {
            Self::Ltp => "/v2/marketfeed/ltp",
            Self::Ohlc => "/v2/marketfeed/ohlc",
            Self::Quote => "/v2/marketfeed/quote",
            Self::Daily => "/v2/charts/historical",
            Self::Intraday => "/v2/charts/intraday",
            Self::Chain => "/v2/optionchain",
            Self::Movers => "/v2/data/marketmovers",
            Self::News => "/v2/data/newsheadline",
            Self::Company => "/v2/data/companyinfo",
            Self::Technical => "/v2/data/technical",
            Self::ExpiredOption => "/v2/charts/rollingoption",
        }
    }
}

/// Quotes for the `i` values of a quote request, keyed as they were asked.
/// Like Kite, an instrument without a quote is left out.
pub(super) async fn quotes(
    client: &TejiClient,
    request: &Request,
    path: DataPath,
    names: &dyn DhanInstruments,
) -> Result<Value> {
    let asked: Vec<(&str, u32)> = request
        .query_pairs()
        .iter()
        .filter(|(key, _)| key == "i")
        .filter_map(|(_, name)| {
            // Kite takes a bare token as well as a name.
            let token = name.parse().ok().or_else(|| names.token(name))?;
            Some((name.as_str(), token))
        })
        .collect();
    if asked.is_empty() {
        return Ok(json!({}));
    }
    let mut body: Map<String, Value> = Map::new();
    for (_, token) in &asked {
        let Some(segment) = dhan_segment(*token) else {
            continue;
        };
        let ids = body.entry(segment).or_insert_with(|| json!([]));
        if let Some(ids) = ids.as_array_mut()
            && !ids.contains(&json!(token / 16))
        {
            ids.push(json!(token / 16));
        }
    }
    client.wait_for_quote().await;
    let reply = read_data(client, path, &Value::Object(body)).await?;
    let mut quotes = Map::new();
    for (name, token) in asked {
        let found = dhan_segment(token)
            .and_then(|segment| reply["data"][segment][(token / 16).to_string()].as_object());
        let Some(quote) = found else { continue };
        let mut quote = quote.clone();
        quote.insert("instrument_token".into(), json!(token));
        // `13/11/2026 15:29:59` to Kite's `2026-11-13 15:29:59`.
        if let Some(time) = quote.get_mut("last_trade_time") {
            *time = time
                .as_str()
                .and_then(|time| NaiveDateTime::parse_from_str(time, "%d/%m/%Y %H:%M:%S").ok())
                .filter(|time| time.date() > NaiveDate::default())
                .map_or(Value::Null, |time| json!(time.to_string()));
        }
        quotes.insert(name.to_owned(), Value::Object(quote));
    }
    Ok(Value::Object(quotes))
}

/// The most days of minute candles in one Dhan request.
const INTRADAY_DAYS: u64 = 90;
/// Dhan allows five data requests a second.
const PAUSE: Duration = Duration::from_millis(210);

/// The Dhan interval to ask for, and the minutes to join its candles into.
fn interval(asked: &str) -> Option<(DataPath, u32, Option<u32>)> {
    use DataPath::{Daily, Intraday};
    Some(match asked {
        "minute" => (Intraday, 1, None),
        "3minute" => (Intraday, 1, Some(3)),
        "5minute" => (Intraday, 5, None),
        "10minute" => (Intraday, 5, Some(10)),
        "15minute" => (Intraday, 15, None),
        "30minute" => (Intraday, 15, Some(30)),
        "60minute" => (Intraday, 60, None),
        "day" => (Daily, 0, None),
        _ => return None,
    })
}

/// A date alone means the whole day, at either end.
fn moment(text: &str, end: bool) -> Result<NaiveDateTime> {
    ["%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M"]
        .into_iter()
        .find_map(|format| NaiveDateTime::parse_from_str(text, format).ok())
        .or_else(|| {
            let day = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
            Some(if end {
                day.and_time(NaiveTime::from_hms_opt(23, 59, 59)?)
            } else {
                day.and_time(NaiveTime::MIN)
            })
        })
        .ok_or(Error::InvalidInput(
            "candle times must be yyyy-mm-dd or yyyy-mm-dd hh:mm:ss",
        ))
}

pub(super) async fn candles(
    client: &TejiClient,
    request: &Request,
    names: &dyn DhanInstruments,
) -> Result<Value> {
    let mut parts = request
        .path()
        .trim_start_matches("/instruments/historical/")
        .split('/');
    let instrument = parts
        .next()
        .and_then(|token| token.parse().ok())
        .and_then(|token| names.by_token(token))
        .ok_or(Error::InvalidInput(
            "that token is not in Dhan's instrument list; find it with `teji market resolve`",
        ))?;
    let (path, minutes, join) = parts
        .next()
        .and_then(interval)
        .ok_or(Error::InvalidInput("unknown candle interval"))?;
    let query = |key: &str| {
        request
            .query_pairs()
            .iter()
            .find(|(name, _)| name == key)
            .map_or("", |(_, value)| value)
    };
    if query("continuous") == "1" {
        return Err(Error::InvalidInput(
            "Dhan has no continuous futures candles; ask for one contract",
        ));
    }
    let (from, to) = (moment(query("from"), false)?, moment(query("to"), true)?);
    if from > to {
        return Err(Error::InvalidInput(
            "the candle range ends before it starts",
        ));
    }
    let oi = query("oi") == "1";

    let mut rows: Vec<Bar> = Vec::new();
    let mut nothing = None;
    let mut start = from.date();
    while start <= to.date() {
        // Dhan leaves the end date out.
        let last = to.date() + Days::new(1);
        let end = if path == DataPath::Daily {
            last
        } else {
            last.min(start + Days::new(INTRADAY_DAYS))
        };
        if start != from.date() {
            tokio::time::sleep(PAUSE).await;
        }
        let body = candle_body(&instrument, path, minutes, oi, start, end)?;
        match read_data(client, path, &body).await {
            Ok(reply) => bars(&reply, &mut rows).map_err(|err| Error::decode(path.path(), err))?,
            // One reply for a wrong request and for days without a trade, such as
            // a weekend. Only an answer with no candles at all reports it.
            Err(Error::Api(error)) if error.message.contains("no data present") => {
                nothing = Some(error);
            }
            Err(error) => return Err(error),
        }
        start = end;
    }
    if rows.is_empty()
        && let Some(error) = nothing
    {
        return Err(error.into());
    }
    rows.retain(|bar| (from..=to).contains(&bar.time.naive_local()));
    if let Some(join) = join {
        rows = joined(rows, join, session_open(&instrument.exchange));
    }
    let candles: Vec<Value> = rows.iter().map(|bar| bar.row(oi)).collect();
    Ok(json!({ "candles": candles }))
}

fn candle_body(
    instrument: &DhanInstrument,
    path: DataPath,
    minutes: u32,
    oi: bool,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<Value> {
    let segment = dhan_segment(instrument.token).ok_or(Error::InvalidInput(
        "Dhan has no candles for that instrument",
    ))?;
    let mut body = json!({
        "securityId": (instrument.token / 16).to_string(),
        "exchangeSegment": segment,
        "instrument": instrument.kind,
        "oi": oi,
        "fromDate": start.to_string(),
        "toDate": end.to_string(),
    });
    if path == DataPath::Daily {
        body["expiryCode"] = json!(0);
    } else {
        body["interval"] = json!(minutes.to_string());
    }
    Ok(body)
}

#[derive(Debug, Clone, PartialEq)]
struct Bar {
    /// Where it is in Dhan's reply.
    index: usize,
    time: DateTime<FixedOffset>,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    volume: f64,
    oi: f64,
}

impl Bar {
    fn row(&self, oi: bool) -> Value {
        let mut row = vec![
            json!(self.time.format("%Y-%m-%dT%H:%M:%S%z").to_string()),
            json!(self.open),
            json!(self.high),
            json!(self.low),
            json!(self.close),
            json!(whole(self.volume)),
        ];
        if oi {
            row.push(json!(whole(self.oi)));
        }
        Value::Array(row)
    }
}

const IST: FixedOffset = FixedOffset::east_opt(19_800).unwrap();

/// Appends the candles in a reply, which Dhan sends as one list per field. A
/// candle at or before the last one repeats the end of the request before it.
fn bars(reply: &Value, bars: &mut Vec<Bar>) -> std::result::Result<(), serde_json::Error> {
    let times = reply["timestamp"]
        .as_array()
        .ok_or_else(|| invalid("timestamp", &reply["timestamp"]))?;
    for (index, time) in times.iter().enumerate() {
        let number = |key: &str| {
            let value = &reply[key][index];
            value.as_f64().ok_or_else(|| invalid(key, value))
        };
        let time = time
            .as_f64()
            .and_then(|seconds| DateTime::from_timestamp(whole(seconds), 0))
            .ok_or_else(|| invalid("timestamp", time))?
            .with_timezone(&IST);
        if bars.last().is_some_and(|last| time <= last.time) {
            continue;
        }
        bars.push(Bar {
            index,
            time,
            open: number("open")?,
            high: number("high")?,
            low: number("low")?,
            close: number("close")?,
            volume: number("volume")?,
            oi: number("open_interest").unwrap_or(0.0),
        });
    }
    Ok(())
}

/// One day of an option by its distance from the money, such as `ATM+1`. The strike
/// follows the price of the underlying, so each row says which one it is.
pub(super) async fn expired_option(
    client: &TejiClient,
    request: &Request,
    names: &dyn DhanInstruments,
) -> Result<Value> {
    let query = |key: &str| {
        let mut pairs = request.query_pairs().iter();
        pairs
            .find(|(name, _)| name == key)
            .map_or("", |(_, value)| value)
    };
    let underlying = names
        .token(query("i"))
        .and_then(|token| names.by_token(token))
        .ok_or(Error::InvalidInput(
            "that name is not in Dhan's instrument list",
        ))?;
    let index = dhan_segment(underlying.token) == Some("IDX_I");
    let day = moment(query("date"), false)?.date();
    let side = if query("type") == "CE" { "ce" } else { "pe" };
    let body = json!({
        "exchangeSegment": if underlying.exchange == "BSE" { "BSE_FNO" } else { "NSE_FNO" },
        "interval": query("interval"),
        "securityId": (underlying.token / 16).to_string(),
        "instrument": if index { "OPTIDX" } else { "OPTSTK" },
        "expiryFlag": query("expiry"),
        "expiryCode": query("nth"),
        "strike": query("strike"),
        "drvOptionType": if side == "ce" { "CALL" } else { "PUT" },
        "requiredData": ["open", "high", "low", "close", "iv", "volume", "strike", "oi", "spot"],
        "fromDate": day.to_string(),
        "toDate": (day + Days::new(1)).to_string(),
    });
    let mut reply = match read_data(client, DataPath::ExpiredOption, &body).await {
        Ok(mut reply) => reply["data"][side].take(),
        // A holiday, or further from the money than Dhan keeps.
        Err(Error::Api(error)) if error.message.contains("no data present") => Value::Null,
        Err(error) => return Err(error),
    };
    let mut candles = Vec::new();
    if reply.is_object() {
        reply["open_interest"] = reply["oi"].take();
        bars(&reply, &mut candles)
            .map_err(|error| Error::decode(DataPath::ExpiredOption.path(), error))?;
    }
    let rows = candles.iter().map(|bar| {
        let at = |key: &str| reply[key][bar.index].clone();
        let mut row = bar.row(true);
        if let Some(row) = row.as_array_mut() {
            row.extend([at("iv"), at("spot"), at("strike")]);
        }
        row
    });
    Ok(json!({ "candles": rows.collect::<Vec<_>>() }))
}

/// The minute of the day that candles count from.
fn session_open(exchange: &str) -> u32 {
    if matches!(exchange, "MCX" | "CDS" | "BCD") {
        9 * 60
    } else {
        9 * 60 + 15
    }
}

/// Joins candles into longer ones that start where the session does, as Kite's do.
fn joined(bars: Vec<Bar>, minutes: u32, open: u32) -> Vec<Bar> {
    let start = |bar: &Bar| {
        let minute = bar.time.hour() * 60 + bar.time.minute();
        // Before the session, count from midnight.
        let open = if minute < open { open % minutes } else { open };
        let into = minute.saturating_sub(open) % minutes;
        bar.time - Duration::from_secs(u64::from(into) * 60 + u64::from(bar.time.second()))
    };
    let mut out: Vec<Bar> = Vec::new();
    for bar in bars {
        let time = start(&bar);
        match out.last_mut() {
            Some(last) if last.time == time => {
                last.high = last.high.max(bar.high);
                last.low = last.low.min(bar.low);
                last.close = bar.close;
                last.volume = round(last.volume + bar.volume);
                last.oi = bar.oi;
            }
            _ => out.push(Bar { time, ..bar }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(minute: u32, close: f64) -> Bar {
        let time = NaiveDate::from_ymd_opt(2026, 11, 13)
            .unwrap()
            .and_hms_opt(minute / 60, minute % 60, 0)
            .unwrap()
            .and_local_timezone(IST)
            .unwrap();
        Bar {
            index: 0,
            time,
            open: close - 1.0,
            high: close + 2.0,
            low: close - 2.0,
            close,
            volume: 10.0,
            oi: close,
        }
    }

    #[test]
    fn candles_join_from_the_session_open_even_when_one_is_missing() {
        let nine_fifteen = 9 * 60 + 15;
        // The 9:15 candle is missing, so the first group starts with 9:30.
        let bars: Vec<Bar> = [30, 45, 60].map(|m| bar(9 * 60 + m, f64::from(m))).into();
        let joined = joined(bars, 30, nine_fifteen);
        let times: Vec<_> = joined.iter().map(|b| b.time.time().to_string()).collect();
        assert_eq!(times, ["09:15:00", "09:45:00"]);
        assert_eq!(joined[0].close, 30.0);
        let last = &joined[1];
        assert_eq!(
            (
                last.open,
                last.high,
                last.low,
                last.close,
                last.volume,
                last.oi
            ),
            (44.0, 62.0, 43.0, 60.0, 20.0, 60.0)
        );
    }

    #[test]
    fn commodity_candles_count_from_nine() {
        let bars = vec![
            bar(9 * 60, 5.0),
            bar(9 * 60 + 15, 6.0),
            bar(9 * 60 + 30, 7.0),
        ];
        assert_eq!(joined(bars, 30, session_open("MCX")).len(), 2);
    }

    #[test]
    fn a_date_alone_covers_the_whole_day() {
        assert_eq!(
            moment("2026-11-13", false).unwrap().to_string(),
            "2026-11-13 00:00:00"
        );
        assert_eq!(
            moment("2026-11-13", true).unwrap().to_string(),
            "2026-11-13 23:59:59"
        );
        assert!(moment("13/11/2026", true).is_err());
    }
}
