//! Past options: Dhan keeps up to five years of them, by their distance from the money.

use crate::app::output::Output;
use crate::app::render::{self, Cell, Col, Doc, Table};
use crate::app::runtime::Runtime;
use crate::cli::{BacktestArgs, ExpiredArgs, ExpiredDayArgs, parse_minute};
use crate::instruments;
use crate::tui::format::{WallDate, datetime_ist_string, today_ist};
use crate::tui::replay;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Duration;
use teji_client::Request;

/// Dhan allows five data requests a second.
const PAUSE: Duration = Duration::from_millis(210);
/// The most minutes without a price before a day cannot be judged.
const GAP: u32 = 5;

/// One candle, in the order the client sends its fields.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct Bar {
    pub time: String,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: i64,
    pub oi: i64,
    pub iv: Option<f64>,
    pub spot: f64,
    pub strike: f64,
}

impl Bar {
    fn minute(&self) -> u32 {
        let clock = self.time.get(11..16).unwrap_or_default();
        parse_minute(clock).unwrap_or_default()
    }
}

/// The contracts of one underlying that expired together.
struct Series<'a> {
    rt: &'a Runtime,
    name: String,
    /// The underlying, as `NSE:NIFTY 50`.
    key: String,
    expiry: String,
    nth: u8,
    folder: Option<PathBuf>,
}

impl<'a> Series<'a> {
    fn new(rt: &'a Runtime, args: &ExpiredArgs) -> Self {
        let name = args.underlying.trim().to_ascii_uppercase();
        let exchange = match name.as_str() {
            "SENSEX" | "BANKEX" | "SENSEX50" => "BSE",
            _ => "NSE",
        };
        let symbol = match name.as_str() {
            "SENSEX50" => "SNSX50",
            name => instruments::index_symbol(name).unwrap_or(name),
        };
        let weekly = matches!(name.as_str(), "NIFTY" | "SENSEX");
        Self {
            rt,
            key: format!("{exchange}:{symbol}"),
            expiry: args
                .expiry
                .clone()
                .unwrap_or_else(|| if weekly { "week" } else { "month" }.to_owned())
                .to_ascii_uppercase(),
            nth: args.nth,
            folder: instruments::cache_path()
                .and_then(|path| Some(path.parent()?.join(instruments::OPTIONS_FOLDER))),
            name,
        }
    }

    /// How many strikes from the money Dhan keeps.
    fn reach(&self) -> i32 {
        let index = instruments::index_symbol(&self.name).is_some() || self.key.starts_with("BSE");
        if index && self.nth == 1 { 10 } else { 3 }
    }

    /// One day of the option that many strikes from the money. Empty for a holiday.
    /// A day is over for good, so it is fetched only once.
    async fn day(&self, date: &str, away: i32, call: bool, interval: &str) -> Result<Vec<Bar>> {
        let strike = if away == 0 {
            "ATM".to_owned()
        } else {
            format!("ATM{away:+}")
        };
        let kind = if call { "CE" } else { "PE" };
        let file = self.folder.as_ref().map(|folder| {
            // `M&M` and the like are fine in a file name, but a path is not.
            let name = self.name.replace(['/', '\\', '.'], "_");
            folder.join(name).join(format!(
                "{date}-{}{}-{strike}-{kind}-{interval}.json",
                self.expiry, self.nth
            ))
        });
        if let Some(kept) = file.as_ref().and_then(|file| std::fs::read(file).ok())
            && let Ok(bars) = serde_json::from_slice(&kept)
        {
            return Ok(bars);
        }
        let request = Request::get("/options/expired").query([
            ("i", self.key.as_str()),
            ("date", date),
            ("expiry", &self.expiry),
            ("nth", &self.nth.to_string()),
            ("strike", &strike),
            ("type", kind),
            ("interval", interval),
        ]);
        let mut reply = super::dhan::read(self.rt, request).await?;
        tokio::time::sleep(PAUSE).await;
        let rows = reply["candles"].take();
        let bars: Vec<Bar> =
            serde_json::from_value(rows.clone()).context("Dhan sent a candle without a price")?;
        if let Some(file) = file.filter(|_| !bars.is_empty()) {
            // Without a copy the day is only fetched again.
            let part = file.with_extension("part");
            let _ = file
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&part, rows.to_string()))
                .and_then(|()| std::fs::rename(&part, &file));
        }
        Ok(bars)
    }

    /// The option with the strike that is `away` from the money at `entry`, for as long
    /// as Dhan has it. Dhan's rows move to another strike with the price, so this one is
    /// put together from the rows around it.
    async fn held(
        &self,
        date: &str,
        away: i32,
        call: bool,
        (entry, exit): (u32, u32),
        money: &[Bar],
    ) -> Result<Option<Held>> {
        let own = self.day(date, away, call, "1").await?;
        let Some(strike) = strike_at(&own, entry) else {
            return Ok(None);
        };
        let mut held = Held {
            strike,
            prices: BTreeMap::new(),
        };
        held.take(&own);
        let missing: Vec<&Bar> = money
            .iter()
            .filter(|bar| (entry..=exit).contains(&bar.minute()))
            .filter(|bar| !held.prices.contains_key(&bar.minute()))
            .collect();
        if missing.is_empty() {
            return Ok(Some(held));
        }
        // How far apart the strikes are.
        let next = self.day(date, 1, call, "1").await?;
        held.take(&next);
        let Some(step) = strike_at(&next, entry)
            .zip(strike_at(money, entry))
            .map(|(next, at)| next - at)
            .filter(|step| *step > 0.0)
        else {
            return Ok(Some(held));
        };
        let wanted: BTreeSet<i32> = missing
            .iter()
            .map(|bar| strikes_between(bar.strike, strike, step))
            .filter(|off| off.abs() <= self.reach() && *off != away && *off != 1)
            .collect();
        for off in wanted {
            held.take(&self.day(date, off, call, "1").await?);
        }
        Ok(Some(held))
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a chain has a few hundred strikes"
)]
fn strikes_between(from: f64, to: f64, step: f64) -> i32 {
    ((to - from) / step).round() as i32
}

fn same(one: f64, other: f64) -> bool {
    (one - other).abs() < 0.001
}

fn strike_at(bars: &[Bar], minute: u32) -> Option<f64> {
    let bar = bars.iter().find(|bar| bar.minute() == minute)?;
    Some(bar.strike)
}

/// One strike through the day: the opening and closing price of each minute.
#[derive(Debug, Default)]
struct Held {
    strike: f64,
    prices: BTreeMap<u32, (f64, f64)>,
}

impl Held {
    fn take(&mut self, bars: &[Bar]) {
        for bar in bars.iter().filter(|bar| same(bar.strike, self.strike)) {
            self.prices.insert(bar.minute(), (bar.open, bar.close));
        }
    }
}

/// The call and the put of one strike as one price. Nobody recorded the highest and
/// lowest price of the two together, so a candle reaches only from its open to its close.
fn together(calls: Vec<Bar>, puts: &[Bar]) -> Vec<Bar> {
    calls
        .into_iter()
        .filter_map(|mut call| {
            let put = puts
                .iter()
                .find(|put| put.time == call.time && same(put.strike, call.strike))?;
            call.open += put.open;
            call.close += put.close;
            call.high = call.open.max(call.close);
            call.low = call.open.min(call.close);
            call.volume += put.volume;
            call.oi += put.oi;
            call.iv = call
                .iv
                .zip(put.iv)
                .map(|(call, put)| f64::midpoint(call, put));
            Some(call)
        })
        .collect()
}

async fn one_day(rt: &Runtime, args: &ExpiredDayArgs) -> Result<(String, Vec<Bar>)> {
    ensure!(
        args.date < today_ist(),
        "choose a day before today: Dhan keeps these prices once the day is over"
    );
    let series = Series::new(rt, &args.series);
    ensure!(
        args.strike.abs() <= series.reach(),
        "Dhan keeps only {} strikes each side of the money here",
        series.reach()
    );
    let side = |call| series.day(&args.date, args.strike, call, &args.interval);
    let bars = match args.option.as_str() {
        "ce" => side(true).await?,
        "pe" => side(false).await?,
        _ => together(side(true).await?, &side(false).await?),
    };
    if bars.is_empty() {
        bail!(
            "Dhan has no {} options for {}: it may be a holiday, more than five years ago, or a series that did not exist",
            series.name,
            args.date
        );
    }
    let away = match args.strike {
        0 => "at the money".to_owned(),
        away => format!("{away:+} strikes from the money"),
    };
    let title = format!("{} {} {away} · {}", series.name, args.option, args.date);
    Ok((title, bars))
}

pub(super) async fn history(rt: &Runtime, args: ExpiredDayArgs) -> Result<Output> {
    let (title, bars) = one_day(rt, &args).await?;
    let value = json!({ "title": title, "candles": bars });
    Ok(Output::view(value, |value, doc| {
        doc.title(render::s(value, "title"));
        let mut table = Table::new(vec![
            Col::text("TIME"),
            Col::decimal("SPOT"),
            Col::number("STRIKE"),
            Col::decimal("OPEN"),
            Col::decimal("HIGH").drop(1),
            Col::decimal("LOW").drop(1),
            Col::decimal("CLOSE"),
            Col::decimal("IV").drop(2),
            Col::number("VOLUME").drop(3),
            Col::number("OI").drop(4),
        ]);
        for row in value["candles"].as_array().into_iter().flatten() {
            let price = |key: &str| render::price_field(row, key);
            let clock = render::s(row, "time");
            table.row(vec![
                clock.get(11..16).unwrap_or(clock).into(),
                price("spot"),
                strike(&row["strike"]),
                price("open"),
                price("high"),
                price("low"),
                price("close"),
                price("iv"),
                render::qty_field(row, "volume"),
                render::qty_field(row, "oi"),
            ]);
        }
        doc.table(table);
    }))
}

pub(super) async fn play(rt: &Runtime, args: ExpiredDayArgs) -> Result<Output> {
    ensure!(!rt.json, "a replay has no JSON; use `teji options history`");
    let (title, bars) = one_day(rt, &args).await?;
    replay::run(&title, &args.interval, &bars)?;
    Ok(Output::None)
}

/// What a backtest does each day.
#[derive(Debug, Clone, Copy, Serialize)]
struct Rules {
    sell: bool,
    away: i32,
    #[serde(skip)]
    entry: u32,
    #[serde(skip)]
    exit: u32,
    stop: Option<f64>,
    target: Option<f64>,
}

/// How one day went, in points for one share.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct Day {
    date: String,
    call_strike: f64,
    put_strike: f64,
    opened_at: f64,
    closed_at: f64,
    /// `time`, `stop` or `target`.
    closed_by: &'static str,
    closed: String,
    points: f64,
    /// The worst it stood at the end of a minute.
    worst: f64,
}

/// Follows the two options through the day, or `None` if their prices have a hole in
/// them. A stop could have been hit in there.
fn follow(rules: Rules, call: &Held, put: &Held) -> Option<Day> {
    let both = |minute: &u32| {
        let (call, put) = (call.prices.get(minute)?, put.prices.get(minute)?);
        Some((call.0 + put.0, call.1 + put.1))
    };
    let (opened_at, _) = both(&rules.entry)?;
    let points = |price: f64| {
        let gain = price - opened_at;
        round(if rules.sell { -gain } else { gain })
    };
    let limit = |percent: Option<f64>| percent.map(|percent| opened_at * percent / 100.0);
    let (stop, target) = (limit(rules.stop), limit(rules.target));
    let (mut last, mut worst) = ((rules.entry, opened_at), 0.0_f64);
    let mut done = None;
    for minute in rules.entry..rules.exit {
        let Some((_, price)) = both(&minute) else {
            continue;
        };
        if minute - last.0 > GAP {
            return None;
        }
        // The price is from the end of this minute.
        last = (minute, price);
        worst = worst.min(points(price));
        if stop.is_some_and(|stop| points(price) <= -stop) {
            done = Some(("stop", minute + 1, price));
        } else if target.is_some_and(|target| points(price) >= target) {
            done = Some(("target", minute + 1, price));
        }
        if done.is_some() {
            break;
        }
    }
    let (closed_by, minute, closed_at) = match done {
        Some(done) => done,
        None if rules.exit - last.0 > GAP => return None,
        None => (
            "time",
            rules.exit,
            both(&rules.exit).map_or(last.1, |(open, _)| open),
        ),
    };
    Some(Day {
        date: String::new(),
        call_strike: call.strike,
        put_strike: put.strike,
        opened_at: round(opened_at),
        closed_at: round(closed_at),
        closed_by,
        closed: clock(minute),
        points: points(closed_at),
        worst: worst.min(points(closed_at)),
    })
}

fn clock(minute: u32) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// Drops the noise that adding prices leaves.
fn round(points: f64) -> f64 {
    (points * 100.0).round() / 100.0
}

/// The weekdays from one date to another.
fn weekdays(from: &str, to: &str) -> Vec<String> {
    let day = |text: &str| WallDate::parse(text).map_or(0, WallDate::epoch_day);
    (day(from)..=day(to))
        .filter(|day| !matches!((day + 4).rem_euclid(7), 0 | 6))
        .filter_map(|day| u64::try_from(day).ok())
        .map(|day| datetime_ist_string(day * 86_400)[..10].to_owned())
        .collect()
}

pub(super) async fn backtest(rt: &Runtime, args: BacktestArgs) -> Result<Output> {
    let today = today_ist();
    let to = args.to.unwrap_or_else(|| today.clone());
    let mut dates = weekdays(&args.from, &to);
    dates.retain(|date| *date < today);
    ensure!(
        !dates.is_empty(),
        "there is no past weekday between those dates"
    );
    ensure!(args.entry < args.exit, "--exit must be after --entry");
    let series = Series::new(rt, &args.series);
    ensure!(
        args.away <= series.reach(),
        "Dhan keeps only {} strikes each side of the money here",
        series.reach()
    );
    let rules = Rules {
        sell: args.side == "sell",
        away: args.away,
        entry: args.entry,
        exit: args.exit,
        stop: args.stop,
        target: args.target,
    };
    let (mut days, mut left_out) = (Vec::new(), Vec::new());
    for (done, date) in dates.iter().enumerate() {
        if done % 20 == 0 && done > 0 {
            eprintln!("{done} of {} weekdays read", dates.len());
        }
        let money = series.day(date, 0, true, "1").await?;
        let traded = money
            .iter()
            .any(|bar| (rules.entry..rules.exit).contains(&bar.minute()));
        if !traded {
            continue;
        }
        let window = (rules.entry, rules.exit);
        let call = series.held(date, rules.away, true, window, &money).await?;
        let put = series
            .held(date, -rules.away, false, window, &money)
            .await?;
        match call
            .zip(put)
            .and_then(|(call, put)| follow(rules, &call, &put))
        {
            Some(day) => days.push(Day {
                date: date.clone(),
                ..day
            }),
            None => left_out.push(date.clone()),
        }
    }
    let value = summary(&series.name, rules, &days, &left_out);
    Ok(Output::view(value, backtest_view))
}

fn summary(name: &str, rules: Rules, days: &[Day], left_out: &[String]) -> Value {
    let points = || days.iter().map(|day| day.points);
    let total: f64 = points().sum();
    let (mut now, mut peak, mut fall) = (0.0_f64, 0.0_f64, 0.0_f64);
    for day in points() {
        now += day;
        peak = peak.max(now);
        fall = fall.max(peak - now);
    }
    #[expect(clippy::cast_precision_loss, reason = "five years are 1,300 days")]
    let average = (!days.is_empty()).then(|| total / days.len() as f64);
    json!({
        "underlying": name,
        "rules": rules,
        "entry": clock(rules.entry),
        "exit": clock(rules.exit),
        "days": days,
        "left_out": left_out,
        "won": points().filter(|points| *points > 0.0).count(),
        "total": round(total),
        "average": average.map(round),
        "best": points().reduce(f64::max),
        "worst": points().reduce(f64::min),
        "largest_fall": round(fall),
    })
}

fn backtest_view(value: &Value, doc: &mut Doc) {
    let count = |key: &str| value[key].as_array().map_or(0, Vec::len);
    let rules = &value["rules"];
    doc.title(&format!(
        "{} · {} a {}",
        render::s(value, "underlying"),
        if rules["sell"] == true { "sell" } else { "buy" },
        match rules["away"].as_i64() {
            Some(0) | None => "straddle".to_owned(),
            Some(away) => format!("strangle {away} strikes out"),
        }
    ));
    if count("days") == 0 {
        doc.empty("No day could be tested.");
    } else {
        let mut table = Table::new(vec![
            Col::text("DATE"),
            Col::number("CALL"),
            Col::number("PUT"),
            Col::decimal("OPENED"),
            Col::decimal("CLOSED"),
            Col::text("AT"),
            Col::text("BY"),
            Col::decimal("POINTS"),
            Col::decimal("LOWEST").drop(1),
        ]);
        for day in value["days"].as_array().into_iter().flatten() {
            table.row(vec![
                render::s(day, "date").into(),
                strike(&day["call_strike"]),
                strike(&day["put_strike"]),
                points(&day["opened_at"]),
                points(&day["closed_at"]),
                render::s(day, "closed").into(),
                render::s(day, "closed_by").into(),
                points(&day["points"]),
                points(&day["worst"]),
            ]);
        }
        doc.table(table);
        doc.fields(vec![
            (
                "Days won",
                format!("{} of {}", value["won"], count("days")).into(),
            ),
            ("Total points", points(&value["total"])),
            ("Average day", points(&value["average"])),
            ("Best day", points(&value["best"])),
            ("Worst day", points(&value["worst"])),
            ("Largest fall", points(&value["largest_fall"])),
        ]);
    }
    if count("left_out") > 0 {
        doc.hint(&format!(
            "days left out: {}, because the price moved past the strikes that Dhan keeps or prices are missing. These are often the days with the largest moves, so the real result can differ a lot",
            count("left_out")
        ));
    }
    doc.hint("points are for one share, before brokerage, taxes and slippage");
}

fn strike(value: &Value) -> Cell {
    value
        .as_f64()
        .map_or_else(|| "–".into(), |strike| strike.to_string().into())
}

fn points(value: &Value) -> Cell {
    value
        .as_f64()
        .map_or_else(|| "–".into(), |points| format!("{points:.2}").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(strike: f64, prices: &[(u32, f64)]) -> Held {
        let prices = prices
            .iter()
            .map(|(minute, price)| (*minute, (*price, *price)));
        Held {
            strike,
            prices: prices.collect(),
        }
    }

    const RULES: Rules = Rules {
        sell: true,
        away: 0,
        entry: 560,
        exit: 565,
        stop: Some(20.0),
        target: None,
    };

    #[test]
    fn a_seller_is_stopped_out_and_a_buyer_reaches_the_target() {
        let call = held(100.0, &[(560, 10.0), (561, 11.0), (562, 15.0), (563, 2.0)]);
        let put = held(100.0, &[(560, 10.0), (561, 9.0), (562, 10.0), (563, 2.0)]);
        let day = follow(RULES, &call, &put).unwrap();
        assert_eq!((day.closed_by, day.closed.as_str()), ("stop", "09:23"));
        assert_eq!((day.opened_at, day.points, day.worst), (20.0, -5.0, -5.0));
        let buy = Rules {
            sell: false,
            stop: None,
            target: Some(25.0),
            ..RULES
        };
        let day = follow(buy, &call, &put).unwrap();
        assert_eq!((day.closed_by, day.points, day.worst), ("target", 5.0, 0.0));
    }

    #[test]
    fn it_closes_on_time_at_the_opening_price_of_that_minute() {
        let mut call = held(100.0, &[(560, 10.0), (563, 9.0)]);
        call.prices.insert(565, (6.0, 1.0));
        let put = held(100.0, &[(560, 10.0), (563, 9.0), (565, 6.0)]);
        let day = follow(RULES, &call, &put).unwrap();
        assert_eq!(
            (day.closed_by, day.closed_at, day.points),
            ("time", 12.0, 8.0)
        );
    }

    #[test]
    fn a_day_with_a_hole_in_its_prices_is_not_judged() {
        let hole = held(100.0, &[(560, 10.0), (561, 9.0), (570, 8.0)]);
        let rules = Rules { exit: 571, ..RULES };
        assert_eq!(follow(rules, &hole, &hole), None);
        let short = held(100.0, &[(560, 10.0)]);
        assert_eq!(follow(rules, &short, &short), None);
        assert_eq!(follow(RULES, &held(100.0, &[(561, 1.0)]), &short), None);
    }

    #[test]
    fn a_straddle_needs_both_options_at_one_strike() {
        let bar = |time: &str, strike: f64, open: f64, close: f64| Bar {
            time: time.into(),
            open,
            high: 99.0,
            low: 1.0,
            close,
            volume: 5,
            oi: 7,
            iv: Some(open),
            spot: 101.0,
            strike,
        };
        let calls = vec![bar("a", 100.0, 10.0, 12.0), bar("b", 150.0, 10.0, 12.0)];
        let puts = [bar("a", 100.0, 20.0, 15.0), bar("b", 100.0, 20.0, 15.0)];
        let both = together(calls, &puts);
        assert_eq!(both.len(), 1);
        let one = &both[0];
        assert_eq!(
            (one.open, one.high, one.low, one.close),
            (30.0, 30.0, 27.0, 27.0)
        );
        assert_eq!((one.volume, one.oi, one.iv), (10, 14, Some(15.0)));
    }

    #[test]
    fn weekends_are_skipped() {
        assert_eq!(
            weekdays("2026-02-27", "2026-03-03"),
            ["2026-02-27", "2026-03-02", "2026-03-03"]
        );
    }

    #[test]
    fn the_summary_adds_the_days_up() {
        let day = |points: f64| Day {
            date: "2026-10-27".into(),
            call_strike: 100.0,
            put_strike: 100.0,
            opened_at: 20.0,
            closed_at: 20.0,
            closed_by: "time",
            closed: "15:15".into(),
            points,
            worst: 0.0,
        };
        let days = [10.0, -4.0, -8.0, 5.0].map(day);
        let total = summary("NIFTY", RULES, &days, &["2026-10-28".into()]);
        assert_eq!((&total["won"], &total["total"]), (&json!(2), &json!(3.0)));
        assert_eq!(total["largest_fall"], json!(12.0));
        assert_eq!(
            (&total["best"], &total["worst"]),
            (&json!(10.0), &json!(-8.0))
        );
    }
}
