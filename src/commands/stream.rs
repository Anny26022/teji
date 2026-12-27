use crate::app::output::Output;
use crate::app::render::{self, Col, Table, Term};
use crate::app::runtime::Runtime;
use crate::cli::{StreamCommands, StreamTicksArgs, TuiArgs};
use crate::on_fill::OnFill;
use crate::util::stream_tokens;
use anyhow::{Context, Result, bail};
use serde_json::json;
use std::io::{self, Write};
use std::time::{Duration, Instant};
use teji_client::TejiClient;
use teji_client::ticker::{
    CloseReason, DhanFeed, DhanOrderUpdate, DhanUpdate, FeedEvent, Tick, TickerEvent,
};

pub async fn handle(rt: &Runtime, command: StreamCommands) -> Result<Output> {
    match command {
        StreamCommands::Ticks(args) => ticks(rt, args).await,
        StreamCommands::Orders { on_fill } => orders(rt, on_fill.map(OnFill::new)).await,
        StreamCommands::Depth {
            instruments,
            levels,
            watch,
        } => {
            let feed = if levels == "200" {
                DhanFeed::Depth200
            } else {
                DhanFeed::Depth20
            };
            let resolved = resolve_tokens(Vec::new(), &instruments).await?;
            watch_feed(rt, feed, resolved, watch).await
        }
        StreamCommands::Auction { instruments, watch } => {
            let resolved = resolve_tokens(Vec::new(), &instruments).await?;
            watch_feed(rt, DhanFeed::Auction, resolved, watch).await
        }
        StreamCommands::Tui(args) => tui(rt, args).await,
    }
}

pub async fn tui(rt: &Runtime, args: TuiArgs) -> Result<Output> {
    crate::tui::run(rt, args).await?;
    Ok(Output::None)
}

/// Every change to the account's orders.
pub(crate) fn order_updates(
    client: &TejiClient,
) -> Result<tokio::sync::mpsc::Receiver<FeedEvent<DhanOrderUpdate>>> {
    let url = std::env::var("TEJI_ORDER_UPDATE_URL")
        .unwrap_or_else(|_| teji_client::dhan::DHAN_ORDER_UPDATE_URL.to_owned());
    let url = url::Url::parse(&url).context("invalid TEJI_ORDER_UPDATE_URL")?;
    Ok(client.dhan_order_updates(&url)?)
}

async fn orders(rt: &Runtime, mut on_fill: Option<OnFill>) -> Result<Output> {
    if rt.practice {
        bail!(teji_client::dhan::NOT_IN_SANDBOX);
    }
    let client = rt.client()?;
    // The stream hides a failure, so a bad token must be found here.
    let before = rt.explain(client.orders().raw().await.map_err(Into::into))?;
    if let Some(on_fill) = &mut on_fill {
        on_fill.catch_up(&before)?;
    }
    let mut updates = order_updates(&client)?;
    if !rt.json {
        eprintln!("Waiting for changes to your orders; runs until interrupted");
    }
    while let Some(event) = updates.recv().await {
        // Something may have filled while there was no connection.
        if let (FeedEvent::Connected, Some(on_fill)) = (&event, &mut on_fill)
            && let Ok(orders) = client.orders().raw().await
        {
            on_fill.catch_up(&orders)?;
        }
        let Some(order) = arrived(event)? else {
            continue;
        };
        let value = json!({
            "order_id": order.order_id,
            "name": order.name,
            "side": order.side,
            "quantity": order.quantity,
            "status": order.status,
            "average_price": order.average_price,
            "reason": order.reason,
        });
        let mut out = io::stdout().lock();
        let written = if rt.json {
            writeln!(out, "{value}")
        } else {
            let line = format!(
                "{}  {} {} {}  {}  at {}  {}",
                order.order_id,
                order.side,
                order.quantity,
                order.name,
                order.status,
                order.average_price,
                order.reason.as_deref().unwrap_or_default()
            );
            writeln!(out, "{}", render::Cell::from(line).text.trim_end())
        };
        match written {
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => break,
            written => written?,
        }
        if let Some(on_fill) = &mut on_fill {
            on_fill
                .see(&order)
                .context("could not run the --on-fill command")?;
        }
    }
    Ok(Output::None)
}

/// Opens one of Dhan's other feeds.
pub(crate) fn open_feed(
    client: &TejiClient,
    feed: DhanFeed,
    tokens: &[u32],
) -> Result<tokio::sync::mpsc::Receiver<FeedEvent<DhanUpdate>>> {
    let url = std::env::var("TEJI_FEED_URL").unwrap_or_else(|_| feed.url().to_owned());
    let url = url::Url::parse(&url).context("invalid TEJI_FEED_URL")?;
    Ok(client.dhan_feed(url, feed, tokens)?)
}

/// The update in this event, if it has one. A lost connection is only mentioned, as the
/// feed comes back by itself.
fn arrived<T>(event: FeedEvent<T>) -> Result<Option<T>> {
    match event {
        FeedEvent::Update(update) => Ok(Some(update)),
        FeedEvent::Closed(reason) => Err(closed(reason)),
        FeedEvent::Reconnecting(reason) => {
            eprintln!("Reconnecting: {reason}");
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// How long to wait for the first update of each instrument.
const FIRST_UPDATE: Duration = Duration::from_secs(20);

/// Prints each instrument once, or every change with `watch`.
pub(super) async fn watch_feed(
    rt: &Runtime,
    feed: DhanFeed,
    (tokens, labels): (Vec<u32>, std::collections::HashMap<u32, String>),
    watch: bool,
) -> Result<Output> {
    if rt.practice {
        bail!(teji_client::dhan::NOT_IN_SANDBOX);
    }
    let mut updates = open_feed(&rt.client()?, feed, &tokens)?;
    let mut seen = std::collections::HashSet::new();
    let deadline = tokio::time::Instant::now() + FIRST_UPDATE;
    while watch || seen.len() < tokens.len() {
        let next = if seen.is_empty() || !watch {
            tokio::time::timeout_at(deadline, updates.recv())
                .await
                .map_err(|_| anyhow::anyhow!("nothing came from Dhan in 20 seconds. The market may be closed, or your plan may not have this feed"))?
        } else {
            updates.recv().await
        };
        let Some(event) = next else { break };
        let Some(update) = arrived(event)? else {
            continue;
        };
        let (token, value, view): (_, _, fn(&serde_json::Value, &mut render::Doc)) = match update {
            DhanUpdate::Tick(tick) if feed == DhanFeed::Us => {
                (tick.instrument_token, json!(tick), us_view)
            }
            DhanUpdate::Tick(tick) => {
                // Until both sides are here, half a book looks like a one-sided market.
                let Some(book) = tick.depth.filter(|book| !book.sell.is_empty() || watch) else {
                    continue;
                };
                (tick.instrument_token, json!({ "depth": book }), depth_view)
            }
            DhanUpdate::Auction(auction) => {
                (auction.instrument_token, json!(auction), auction_view)
            }
            DhanUpdate::Index { name, value } => {
                if watch {
                    let value = json!({ "index": name, "value": value });
                    print_update(rt, value, |value, doc| {
                        doc.title(&format!(
                            "{} would close at {}",
                            render::s(value, "index"),
                            value["value"]
                        ));
                    })?;
                }
                continue;
            }
            _ => continue,
        };
        if !watch && !seen.insert(token) {
            continue;
        }
        seen.insert(token);
        let mut value = value;
        value["instrument"] = json!(labels.get(&token));
        print_update(rt, value, view)?;
    }
    Ok(Output::None)
}

fn print_update(
    rt: &Runtime,
    value: serde_json::Value,
    view: fn(&serde_json::Value, &mut render::Doc),
) -> Result<()> {
    if rt.json {
        writeln!(io::stdout().lock(), "{value}")?;
        return Ok(());
    }
    crate::app::output::print(Output::view(value, view), false)
}

fn us_view(value: &serde_json::Value, doc: &mut render::Doc) {
    let last = render::f(value, "last_price");
    let mut line = vec![
        render::s(value, "instrument").into(),
        render::Cell::from(crate::tui::format::usd(last)),
    ];
    if let Some(close) = value["close"].as_f64().filter(|close| *close > 0.0) {
        line.push(render::change_pct((last / close - 1.0) * 100.0));
    }
    doc.line(line);
}

fn depth_view(value: &serde_json::Value, doc: &mut render::Doc) {
    doc.title(render::s(value, "instrument"));
    let mut table = Table::new(vec![
        Col::number("ORDERS").drop(1),
        Col::number("QTY"),
        Col::decimal("BID"),
        Col::decimal("ASK"),
        Col::number("QTY"),
        Col::number("ORDERS").drop(1),
    ]);
    let side = |name: &str| {
        value["depth"][name]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
    };
    let (bids, asks) = (side("buy"), side("sell"));
    for level in 0..bids.len().max(asks.len()) {
        let none = serde_json::Value::Null;
        let (bid, ask) = (
            bids.get(level).unwrap_or(&none),
            asks.get(level).unwrap_or(&none),
        );
        table.row(vec![
            render::qty_field(bid, "orders"),
            render::qty_field(bid, "quantity"),
            render::price_field(bid, "price"),
            render::price_field(ask, "price"),
            render::qty_field(ask, "quantity"),
            render::qty_field(ask, "orders"),
        ]);
    }
    doc.table(table);
}

fn auction_view(value: &serde_json::Value, doc: &mut render::Doc) {
    depth_view(value, doc);
    doc.fields(vec![
        ("Likely closing price", render::price_field(value, "price")),
        (
            "Reference price",
            render::price_field(value, "reference_price"),
        ),
        (
            "Wanted at that price",
            render::qty_field(value, "buy_quantity"),
        ),
        (
            "Offered at that price",
            render::qty_field(value, "sell_quantity"),
        ),
        ("Left over", render::field(value, "imbalance")),
    ]);
}

/// The error for a ticker that closed, with a login hint when Dhan rejected
/// the session. A close can arrive before or after the subscribe call.
fn closed(reason: CloseReason) -> anyhow::Error {
    match reason {
        CloseReason::AuthRejected(message) => {
            anyhow::anyhow!("{message}; run `teji auth login`")
        }
        reason => anyhow::anyhow!(reason),
    }
}

fn stream_deadline(seconds: u64) -> Result<Option<Instant>> {
    if seconds == 0 {
        return Ok(None);
    }
    Instant::now()
        .checked_add(Duration::from_secs(seconds))
        .map(Some)
        .context("--timeout-seconds is too large")
}

async fn ticks(rt: &Runtime, args: StreamTicksArgs) -> Result<Output> {
    if rt.practice {
        bail!(teji_client::dhan::NOT_IN_SANDBOX);
    }
    let (tokens, labels) = resolve_tokens(stream_tokens(&args), &args.instruments).await?;
    if tokens.is_empty() {
        bail!(
            "at least one instrument token is required; use `teji market resolve NSE:INFY` to find tokens"
        );
    }

    let deadline = stream_deadline(args.timeout_seconds)?;
    let client = rt.client()?;
    let url =
        url::Url::parse(rt.resolve_credentials()?.ticker_url()?).context("invalid ticker URL")?;
    let (ticker, mut rx) = client.ticker().url(url).spawn()?;
    if let Err(error) = ticker.subscribe(&tokens, args.mode.into()) {
        if let Some(TickerEvent::Closed(reason)) = rx.recv().await {
            return Err(closed(reason));
        }
        return Err(error.into());
    }

    let mut connected = false;
    let mut connection_failure = None;
    let mut ticks = Vec::new();
    let mut count = 0;
    let mut header = false;
    let symbol_width = symbol_width(&tokens, &labels);
    let started = Instant::now();
    if !rt.json {
        stream_status(&tokens, &labels, &args);
    }
    'events: loop {
        let next = match deadline {
            Some(deadline) => {
                if Instant::now() >= deadline {
                    break;
                }
                tokio::time::timeout_at(deadline.into(), rx.recv())
                    .await
                    .ok()
                    .flatten()
            }
            None => rx.recv().await,
        };
        let Some(event) = next else { break };
        match event {
            TickerEvent::Connected => connected = true,
            TickerEvent::Reconnecting { reason, .. } => connection_failure = Some(reason),
            TickerEvent::Ticks(batch) => {
                let mut out = io::stdout().lock();
                for tick in batch {
                    if !rt.json {
                        write_human_tick(&mut out, &tick, &labels, symbol_width, &mut header)?;
                        count += 1;
                        if args.limit > 0 && count >= args.limit {
                            break 'events;
                        }
                    } else if args.limit == 0 {
                        if !write_tick(&mut out, &tick)? {
                            return Ok(Output::None);
                        }
                    } else {
                        ticks.push(tick);
                        if ticks.len() >= args.limit {
                            break 'events;
                        }
                    }
                }
            }
            TickerEvent::Closed(CloseReason::Requested) => break,
            TickerEvent::Closed(reason) => return Err(closed(reason)),
            _ => {}
        }
    }

    if !connected {
        bail!(
            "ticker never connected: {}",
            connection_failure
                .as_deref()
                .unwrap_or("connection did not complete before the stream ended")
        );
    }

    if !rt.json {
        eprintln!("{count} ticks in {:.1}s", started.elapsed().as_secs_f64());
        Ok(Output::None)
    } else if args.limit == 0 {
        Ok(Output::None)
    } else {
        Ok(Output::view(
            json!({
                "mode": args.mode,
                "count": ticks.len(),
                "ticks": ticks,
            }),
            render::generic,
        ))
    }
}

fn symbol_width(tokens: &[u32], labels: &std::collections::HashMap<u32, String>) -> usize {
    tokens
        .iter()
        .map(|token| {
            labels
                .get(token)
                .cloned()
                .unwrap_or_else(|| format!("token={token}"))
        })
        .map(|symbol| crate::tui::format::display_width(&symbol))
        .max()
        .unwrap_or(10)
        .max(10)
}

fn write_human_tick(
    out: &mut impl Write,
    tick: &Tick,
    labels: &std::collections::HashMap<u32, String>,
    symbol_width: usize,
    header: &mut bool,
) -> io::Result<()> {
    if !*header {
        render::tick_header(out, symbol_width, Term::stdout())?;
        *header = true;
    }
    let received = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let symbol = labels
        .get(&tick.instrument_token)
        .cloned()
        .unwrap_or_else(|| format!("token={}", tick.instrument_token));
    render::tick_line(out, tick, &symbol, symbol_width, received, Term::stdout())?;
    Ok(())
}

fn stream_status(
    tokens: &[u32],
    labels: &std::collections::HashMap<u32, String>,
    args: &StreamTicksArgs,
) {
    let instruments = tokens
        .iter()
        .map(|token| {
            labels
                .get(token)
                .cloned()
                .unwrap_or_else(|| format!("token={token}"))
        })
        .collect::<Vec<_>>()
        .join(", ");
    let limit = if args.limit == 0 {
        "runs until interrupted".to_string()
    } else {
        format!("stops after {} ticks", args.limit)
    };
    eprintln!(
        "Streaming {instruments} in {} mode; {limit}",
        teji_client::ticker::Mode::from(args.mode)
    );
}

async fn resolve_tokens(
    mut tokens: Vec<u32>,
    instruments: &[String],
) -> Result<(Vec<u32>, std::collections::HashMap<u32, String>)> {
    let mut labels = std::collections::HashMap::new();
    if !instruments.is_empty() {
        let store = crate::instruments::load()
            .await
            .map_err(anyhow::Error::msg)?;
        for requested in instruments {
            let Some((exchange, symbol)) =
                requested.split_once(':').filter(|(exchange, symbol)| {
                    !exchange.trim().is_empty() && !symbol.trim().is_empty()
                })
            else {
                bail!("expected EXCHANGE:SYMBOL, got `{requested}`");
            };
            let instrument = store
                .by_exact_symbol(symbol)
                .into_iter()
                .find(|instrument| instrument.exchange.eq_ignore_ascii_case(exchange.trim()))
                .with_context(|| format!("instrument not found: {requested}"))?;
            if !tokens.contains(&instrument.instrument_token) {
                tokens.push(instrument.instrument_token);
            }
            labels.insert(
                instrument.instrument_token,
                render::Cell::from(instrument.label()).text,
            );
        }
    }
    Ok((tokens, labels))
}

fn write_tick(out: &mut impl Write, tick: &Tick) -> io::Result<bool> {
    let result = serde_json::to_writer(&mut *out, tick)
        .map_err(io::Error::from)
        .and_then(|()| writeln!(out));
    match result {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_rejected_session_asks_for_login_whenever_the_close_arrives() {
        use teji_client::ticker::CloseReason;
        assert_eq!(
            super::closed(CloseReason::AuthRejected("WebSocket auth rejected".into())).to_string(),
            "WebSocket auth rejected; run `teji auth login`"
        );
        let refused = super::closed(CloseReason::HandshakeRejected("refused".into())).to_string();
        assert!(!refused.contains("teji auth login"), "{refused}");
    }

    use super::*;

    #[test]
    fn zero_timeout_keeps_the_stream_open_without_a_deadline() {
        assert_eq!(stream_deadline(0).unwrap(), None);
    }

    #[test]
    fn tick_output_preserves_other_write_errors() {
        let mut out = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
        let error = write_tick(&mut out, &Tick::default()).unwrap_err();
        assert_ne!(error.kind(), io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn unlimited_stream_exits_when_reader_closes() {
        let (reader, mut writer) = io::pipe().unwrap();
        drop(reader);
        assert!(!write_tick(&mut writer, &Tick::default()).unwrap());
    }
}
