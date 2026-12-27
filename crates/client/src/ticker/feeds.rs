//! Dhan's smaller live feeds. Each has an address and a packet of its own, and they
//! share one way to connect, subscribe and come back.

use super::conn;
use super::dhan::{close_reason, f64_at, price_at, u16_at, u32_at};
use super::{CloseReason, DepthEntry, MarketDepth, Tick};
use crate::dhan::dhan_segment;
use crate::error::sanitize_error;
use futures_util::StreamExt;
use reqwest::header::HeaderMap;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::tungstenite::Message;

/// Dhan pings every ten seconds, so a connection silent for this long is dead.
const SILENCE: Duration = Duration::from_secs(40);

/// News from one of the smaller feeds. It goes on until `Closed`, or until the
/// receiver is dropped.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum FeedEvent<T> {
    /// Connected and subscribed. After the first time, something may have been missed.
    Connected,
    /// What the feed sent.
    Update(T),
    /// The connection was lost, for this reason. What came before may be out of date.
    Reconnecting(String),
    /// Dhan refused the feed, and it does not try again. This is the last event.
    Closed(CloseReason),
}

/// Why a connection ended.
enum End {
    Lost(String),
    Refused(CloseReason),
    /// Nobody listens any more.
    Unheard,
}

/// Runs a feed whose subscriptions never change. `reader` makes a new reader for each
/// connection, so that nothing old is joined to what is new.
pub(super) fn stream<T: Send + 'static, R>(
    url: String,
    user_agent: String,
    hello: Vec<Value>,
    reader: impl Fn() -> R + Send + 'static,
) -> mpsc::Receiver<FeedEvent<T>>
where
    R: FnMut(&Message) -> Vec<Result<T, CloseReason>> + Send,
{
    let (tx, rx) = mpsc::channel(256);
    tokio::spawn(async move {
        let mut attempt = 0;
        loop {
            let started = Instant::now();
            let end = tokio::select! {
                () = tx.closed() => return,
                end = connection(&url, &user_agent, &hello, reader(), &tx) => end,
            };
            let news = match end {
                End::Lost(reason) => FeedEvent::Reconnecting(sanitize_error(&reason)),
                End::Refused(reason) => {
                    let _ = tx.send(FeedEvent::Closed(reason)).await;
                    return;
                }
                End::Unheard => return,
            };
            if started.elapsed() >= Duration::from_secs(60) {
                attempt = 0;
            }
            attempt += 1;
            if tx.send(news).await.is_err() {
                return;
            }
            tokio::select! {
                () = tx.closed() => return,
                () = sleep(conn::backoff(attempt)) => {}
            }
        }
    });
    rx
}

/// Forwards what `read` finds until the connection ends.
async fn connection<T>(
    url: &str,
    user_agent: &str,
    hello: &[Value],
    mut read: impl FnMut(&Message) -> Vec<Result<T, CloseReason>>,
    tx: &mpsc::Sender<FeedEvent<T>>,
) -> End {
    let mut stream = match conn::connect(url, user_agent, &HeaderMap::new()).await {
        Ok(conn::ConnectedWs { stream, .. }) => stream,
        Err(error) => {
            return conn::fatal_reason(&error).map_or_else(
                || End::Lost(format!("connect failed: {error}")),
                End::Refused,
            );
        }
    };
    for message in hello {
        if let Err(error) = conn::send_json(&mut stream, message.clone()).await {
            return End::Lost(format!("subscribe failed: {error}"));
        }
    }
    if tx.send(FeedEvent::Connected).await.is_err() {
        return End::Unheard;
    }
    loop {
        let message = match timeout(SILENCE, stream.next()).await {
            Ok(Some(Ok(Message::Close(_))) | None) => {
                return End::Lost("Dhan closed the connection".into());
            }
            Ok(Some(Ok(message))) => message,
            Ok(Some(Err(error))) => return End::Lost(error.to_string()),
            Err(_) => return End::Lost(format!("no data for {}s", SILENCE.as_secs())),
        };
        for update in read(&message) {
            let update = match update {
                Ok(update) => FeedEvent::Update(update),
                Err(reason) => return End::Refused(reason),
            };
            if tx.send(update).await.is_err() {
                return End::Unheard;
            }
        }
    }
}

/// A feed besides the one for prices and the one for orders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DhanFeed {
    /// Twenty levels of depth for up to 50 NSE instruments.
    Depth20,
    /// Two hundred levels for one.
    Depth200,
    /// The closing auction.
    Auction,
    /// Prices of US stocks.
    Us,
}

impl DhanFeed {
    /// Where Dhan serves it.
    #[must_use]
    pub fn url(self) -> &'static str {
        match self {
            Self::Depth20 => "wss://depth-api-feed.dhan.co/twentydepth",
            Self::Depth200 => "wss://full-depth-api.dhan.co/twohundreddepth",
            Self::Auction => "wss://api-feed.dhan.co",
            Self::Us => "wss://global-stocks-api-feed.dhan.co",
        }
    }

    /// The most instruments that one connection takes here.
    #[must_use]
    pub fn most(self) -> usize {
        match self {
            Self::Depth20 => 50,
            Self::Depth200 => 1,
            Self::Auction | Self::Us => 100,
        }
    }

    fn hello(self, tokens: &[u32]) -> Vec<Value> {
        let list = |segment: &str, id: &str| -> Vec<Value> {
            let one = |token: &u32| json!({ segment: dhan_segment(*token), id: (token / 16).to_string() });
            tokens.iter().map(one).collect()
        };
        let capitals = || list("ExchangeSegment", "SecurityId");
        match self {
            Self::Depth20 | Self::Auction => vec![json!({
                "RequestCode": 23,
                "InstrumentCount": tokens.len(),
                "InstrumentList": capitals(),
            })],
            Self::Depth200 => capitals()
                .into_iter()
                .map(|mut one| {
                    one["RequestCode"] = json!(23);
                    one
                })
                .collect(),
            // Trades, then the day's prices.
            Self::Us => [15, 17]
                .map(|code| {
                    json!({
                        "requestCode": code,
                        "instrumentCount": tokens.len(),
                        "instrumentList": list("exchangeSegment", "securityId"),
                    })
                })
                .into(),
        }
    }
}

/// The closing auction of one share, as it stands.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Auction {
    /// The instrument's number.
    pub instrument_token: u32,
    /// The price at which most shares would trade.
    pub price: f64,
    /// Shares wanted at that price.
    pub buy_quantity: u32,
    /// Shares offered at that price.
    pub sell_quantity: u32,
    /// Shares left over at that price.
    pub imbalance: i32,
    /// The price that the auction's limits are set from.
    pub reference_price: f64,
    /// The best five levels.
    pub depth: MarketDepth,
}

/// What a feed sends.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum DhanUpdate {
    /// Depth or a price, with whatever else is known of the instrument.
    Tick(Tick),
    /// The closing auction of a share.
    Auction(Auction),
    /// Where an index would close.
    Index {
        /// Dhan's name for the index, or its number.
        name: String,
        /// The value.
        value: f64,
    },
}

type Updates = Vec<Result<DhanUpdate, CloseReason>>;

pub(crate) fn dhan_feed(
    url: url::Url,
    user_agent: String,
    client_id: &str,
    token: &str,
    feed: DhanFeed,
    tokens: &[u32],
) -> mpsc::Receiver<FeedEvent<DhanUpdate>> {
    let url = super::dhan::url(url, client_id, token);
    stream(url, user_agent, feed.hello(tokens), move || {
        let mut known = HashMap::new();
        move |message: &Message| {
            let Message::Binary(data) = message else {
                return Vec::new();
            };
            match feed {
                DhanFeed::Depth20 | DhanFeed::Depth200 => {
                    depth(data, feed == DhanFeed::Depth200, &mut known)
                }
                DhanFeed::Auction => auction(data),
                DhanFeed::Us => us(data, &mut known),
            }
        }
    })
}

fn token(id: u32, segment: u8) -> Option<u32> {
    id.checked_mul(16)?.checked_add(u32::from(segment))
}

/// Cuts the first packet, of `size` bytes, off the front of the data.
fn cut<'a>(data: &mut &'a [u8], size: usize) -> Option<&'a [u8]> {
    let (packet, rest) = data.split_at_checked(size).filter(|_| size > 0)?;
    *data = rest;
    Some(packet)
}

fn closed(code: u16) -> Updates {
    close_reason(code).into_iter().map(Err).collect()
}

/// Bids and offers come in packets of their own. Each is sent on with the other side.
fn depth(mut data: &[u8], counted: bool, known: &mut HashMap<u32, Tick>) -> Updates {
    let mut updates = Vec::new();
    while data.len() >= 12 {
        let size = usize::from(u16_at(data, 0)).max(12);
        let Some(packet) = cut(&mut data, size) else {
            break;
        };
        if packet[2] == 50 && packet.len() >= 14 {
            updates.extend(closed(u16_at(packet, 12)));
        }
        let Some(token) =
            token(u32_at(packet, 4), packet[3]).filter(|_| matches!(packet[2], 41 | 51))
        else {
            continue;
        };
        // The deeper feed says how many of its rows are real.
        let rows = if counted {
            usize::try_from(u32_at(packet, 8)).unwrap_or_default()
        } else {
            usize::MAX
        };
        let levels = packet[12..]
            .as_chunks::<16>()
            .0
            .iter()
            .take(rows)
            .map(|level| DepthEntry {
                price: f64_at(level, 0),
                quantity: u32_at(level, 8),
                orders: u32_at(level, 12),
            })
            .filter(|level| level.quantity > 0)
            .collect();
        let tick = known.entry(token).or_insert_with(|| Tick {
            instrument_token: token,
            ..Tick::default()
        });
        let book = tick.depth.get_or_insert_default();
        if packet[2] == 41 {
            book.buy = levels;
        } else {
            book.sell = levels;
        }
        updates.push(Ok(DhanUpdate::Tick(tick.clone())));
    }
    updates
}

fn auction(mut data: &[u8]) -> Updates {
    let mut updates = Vec::new();
    while data.len() >= 4 {
        // The packet that names an index has its length first, and no other does.
        let named = u16_at(data, 0) == 33;
        let size = if named {
            33
        } else {
            usize::from(u16_at(data, 1))
        };
        let Some(packet) = cut(&mut data, size) else {
            break;
        };
        match (packet[0], packet.len()) {
            _ if named => updates.push(Ok(DhanUpdate::Index {
                name: String::from_utf8_lossy(&packet[4..25])
                    .trim_matches(['\0', ' '])
                    .to_owned(),
                value: f64_at(packet, 25),
            })),
            (9, 128..) => updates.extend(token(u32_at(packet, 4), packet[3]).map(|token| {
                Ok(DhanUpdate::Auction(Auction {
                    instrument_token: token,
                    price: price_at(packet, 8),
                    buy_quantity: u32_at(packet, 12),
                    sell_quantity: u32_at(packet, 16),
                    imbalance: u32_at(packet, 120).cast_signed(),
                    reference_price: price_at(packet, 124),
                    depth: super::dhan::depth(packet, 20),
                }))
            })),
            (10, 12..) => updates.push(Ok(DhanUpdate::Index {
                name: u32_at(packet, 4).to_string(),
                value: price_at(packet, 8),
            })),
            (50, 10..) => updates.extend(closed(u16_at(packet, 8))),
            _ => {}
        }
    }
    updates
}

fn us(mut data: &[u8], known: &mut HashMap<u32, Tick>) -> Updates {
    let mut updates = Vec::new();
    while data.len() >= 11 {
        let size = usize::from(data[9]).max(11);
        let Some(packet) = cut(&mut data, size) else {
            break;
        };
        let id = u32_at(packet, 1);
        if packet[10] == 50 && packet.len() >= 13 {
            updates.extend(closed(u16_at(packet, 11)));
        }
        // Dhan sends number 0 for what it does not know yet.
        let Some(token) = token(id, packet[0]).filter(|_| id != 0) else {
            continue;
        };
        let tick = known.entry(token).or_insert_with(|| Tick {
            instrument_token: token,
            ..Tick::default()
        });
        match (packet[10], packet.len()) {
            (1, 27..) => {
                tick.last_price = Some(price_at(packet, 11));
                tick.volume = Some(u64::from(u32_at(packet, 15)));
                tick.last_trade_time = Some(u32_at(packet, 19));
            }
            (3, 27..) => {
                tick.open = Some(price_at(packet, 11));
                tick.high = Some(price_at(packet, 19));
                tick.low = Some(price_at(packet, 23));
            }
            (32, 15..) => {
                tick.close = Some(price_at(packet, 11)).filter(|close| *close > 0.0);
            }
            _ => continue,
        }
        if tick.last_price.is_some() {
            updates.push(Ok(DhanUpdate::Tick(tick.clone())));
        }
    }
    updates
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::SinkExt;
    use tokio::net::TcpListener;

    fn side(code: u8, rows: u32, levels: &[(f64, u32, u32)]) -> Vec<u8> {
        let size = u16::try_from(12 + levels.len() * 16).unwrap();
        let mut packet = size.to_le_bytes().to_vec();
        packet.extend([code, 1]);
        packet.extend(1_594_u32.to_le_bytes());
        packet.extend(rows.to_le_bytes());
        for (price, quantity, orders) in levels {
            packet.extend(price.to_le_bytes());
            packet.extend(quantity.to_le_bytes());
            packet.extend(orders.to_le_bytes());
        }
        packet
    }

    #[tokio::test]
    async fn deep_depth_joins_both_sides_comes_back_and_says_why_it_was_refused() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let mut updates = dhan_feed(
            url.parse().unwrap(),
            "test".into(),
            "1000000132",
            "jwt",
            DhanFeed::Depth20,
            &[1_594 * 16 + 1],
        );
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let asked = ws.next().await.unwrap().unwrap().into_text().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(asked.as_str()).unwrap(),
            json!({ "RequestCode": 23, "InstrumentCount": 1,
                    "InstrumentList": [{ "ExchangeSegment": "NSE_EQ", "SecurityId": "1594" }] })
        );
        let mut frame = side(41, 7, &[(1500.5, 10, 70_000), (1500.0, 20, 2)]);
        frame.extend(side(51, 8, &[(1501.0, 5, 1), (0.0, 0, 0)]));
        ws.send(Message::Binary(frame.into())).await.unwrap();
        assert_eq!(updates.recv().await, Some(FeedEvent::Connected));
        updates.recv().await.unwrap();
        let Some(FeedEvent::Update(DhanUpdate::Tick(tick))) = updates.recv().await else {
            panic!("no depth");
        };
        let book = tick.depth.unwrap();
        assert_eq!((book.buy.len(), book.sell.len()), (2, 1));
        assert_eq!((book.buy[0].price, book.buy[0].orders), (1500.5, 70_000));
        ws.close(None).await.unwrap();
        let lost = "Dhan closed the connection".to_owned();
        assert_eq!(updates.recv().await, Some(FeedEvent::Reconnecting(lost)));

        // It comes back by itself, and keeps nothing of the old book.
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let bids = side(41, 7, &[(1500.5, 10, 1)]);
        ws.send(Message::Binary(bids.into())).await.unwrap();
        assert_eq!(updates.recv().await, Some(FeedEvent::Connected));
        let Some(FeedEvent::Update(DhanUpdate::Tick(tick))) = updates.recv().await else {
            panic!("no depth");
        };
        assert_eq!(tick.depth.unwrap().sell, []);

        // A refusal is final.
        let mut refusal = side(50, 0, &[]);
        refusal[0] = 14;
        refusal.extend(806_u16.to_le_bytes());
        ws.send(Message::Binary(refusal.into())).await.unwrap();
        let refused = FeedEvent::Closed(CloseReason::NoDataPlan);
        assert_eq!(updates.recv().await, Some(refused));
        assert_eq!(updates.recv().await, None);
    }

    #[test]
    fn the_deepest_feed_says_how_many_rows_are_real() {
        let packet = side(41, 1, &[(10.0, 1, 1), (9.0, 1, 1)]);
        let updates = depth(&packet, true, &mut HashMap::new());
        let Ok(DhanUpdate::Tick(tick)) = &updates[0] else {
            panic!("no depth");
        };
        assert_eq!(tick.depth.as_ref().unwrap().buy.len(), 1);
        assert_eq!(depth(&packet[..20], true, &mut HashMap::new()), []);
        let one = DhanFeed::Depth200.hello(&[1_594 * 16 + 1]);
        assert_eq!(
            one,
            [json!({ "RequestCode": 23, "ExchangeSegment": "NSE_EQ", "SecurityId": "1594" })]
        );
    }

    #[test]
    fn the_auction_and_its_indices_are_read() {
        let mut packet = vec![0_u8; 128];
        packet[..4].copy_from_slice(&[9, 128, 0, 1]);
        packet[4..8].copy_from_slice(&1_594_u32.to_le_bytes());
        packet[8..12].copy_from_slice(&1_500.55_f32.to_le_bytes());
        packet[12..16].copy_from_slice(&900_u32.to_le_bytes());
        packet[20..24].copy_from_slice(&11_u32.to_le_bytes());
        packet[32..36].copy_from_slice(&1_500.5_f32.to_le_bytes());
        packet[120..124].copy_from_slice(&(-40_i32).to_le_bytes());
        packet[124..128].copy_from_slice(&1_499.0_f32.to_le_bytes());
        let mut index = vec![33, 0, 10, 0];
        index.extend(b"NIFTY 50\0\0\0\0\0\0\0\0\0\0\0\0\0");
        index.extend(26_000.5_f64.to_le_bytes());
        packet.extend(index);
        let updates = auction(&packet);
        let Ok(DhanUpdate::Auction(share)) = &updates[0] else {
            panic!("no auction");
        };
        assert_eq!((share.price, share.buy_quantity), (1500.55, 900));
        assert_eq!((share.imbalance, share.reference_price), (-40, 1499.0));
        assert_eq!(
            (share.depth.buy[0].quantity, share.depth.buy[0].price),
            (11, 1500.5)
        );
        let nifty = DhanUpdate::Index {
            name: "NIFTY 50".into(),
            value: 26_000.5,
        };
        assert_eq!(updates[1], Ok(nifty));
    }

    #[test]
    fn us_prices_join_into_one_tick() {
        let packet = |code: u8, id: u32, body: &[[u8; 4]]| {
            let mut packet = vec![14];
            packet.extend(id.to_le_bytes());
            packet.extend(id.to_le_bytes());
            packet.extend([u8::try_from(11 + body.len() * 4).unwrap(), code]);
            packet.extend(body.concat());
            packet
        };
        let price = |price: f32| price.to_le_bytes();
        let mut frame = packet(32, 10_000_001, &[price(149.5)]);
        // Nothing is known of this one yet.
        frame.extend(packet(33, 0, &[price(0.0), price(0.0)]));
        let trade = [
            price(151.25),
            900_i32.to_le_bytes(),
            7_i32.to_le_bytes(),
            [0; 4],
        ];
        frame.extend(packet(1, 10_000_001, &trade));
        frame.extend(packet(
            3,
            10_000_001,
            &[150.0, 151.0, 152.0, 148.0].map(price),
        ));
        let updates = us(&frame, &mut HashMap::new());
        assert_eq!(updates.len(), 2, "a close alone is not a price");
        let Ok(DhanUpdate::Tick(tick)) = &updates[1] else {
            panic!("no price");
        };
        assert_eq!(tick.instrument_token, 10_000_001 * 16 + 14);
        assert_eq!((tick.last_price, tick.close), (Some(151.25), Some(149.5)));
        assert_eq!((tick.high, tick.low), (Some(152.0), Some(148.0)));
        assert_eq!(tick.volume, Some(900));
    }
}
