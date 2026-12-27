//! Dhan's live feed: JSON requests out, little-endian binary packets in.

use super::{CloseReason, DepthEntry, MarketDepth, Mode, Tick};
use crate::dhan::dhan_segment;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::SystemTime;

/// The most instruments Dhan takes in one message.
const BATCH: usize = 100;

pub(super) fn url(mut url: url::Url, client_id: &str, token: &str) -> String {
    url.query_pairs_mut()
        .append_pair("version", "2")
        .append_pair("token", token)
        .append_pair("clientId", client_id)
        .append_pair("authType", "2");
    url.to_string()
}

fn subscribe_code(mode: Mode) -> u8 {
    match mode {
        Mode::Ltp => 15,
        Mode::Quote => 17,
        Mode::Full => 21,
    }
}

/// The messages that turn the `current` subscriptions into the `desired` ones.
/// Dhan has no message to change a mode, so that is an end and a new start.
pub(super) fn requests(current: &HashMap<u32, Mode>, desired: &HashMap<u32, Mode>) -> Vec<Value> {
    let mut by_code: HashMap<u8, Vec<u32>> = HashMap::new();
    for (token, mode) in current {
        if desired.get(token) != Some(mode) {
            // The code that ends each subscription follows the one that starts it.
            let code = subscribe_code(*mode) + 1;
            by_code.entry(code).or_default().push(*token);
        }
    }
    for (token, mode) in desired {
        if current.get(token) != Some(mode) {
            let code = subscribe_code(*mode);
            by_code.entry(code).or_default().push(*token);
        }
    }
    let mut groups: Vec<_> = by_code.into_iter().collect();
    // Even codes end a subscription, and must go first.
    groups.sort_by_key(|(code, _)| (code % 2, *code));
    let mut messages = Vec::new();
    for (code, mut tokens) in groups {
        tokens.sort_unstable();
        let instruments: Vec<Value> = tokens
            .into_iter()
            .filter_map(|token| {
                Some(json!({
                    // Token 0 is a row whose instrument is not known.
                    "ExchangeSegment": dhan_segment(token).filter(|_| token != 0)?,
                    "SecurityId": (token / 16).to_string(),
                }))
            })
            .collect();
        for batch in instruments.chunks(BATCH) {
            messages.push(json!({
                "RequestCode": code,
                "InstrumentCount": batch.len(),
                "InstrumentList": batch,
            }));
        }
    }
    messages
}

/// Joins Dhan's packets into whole ticks. The previous close and the open
/// interest come in packets of their own, so each is kept for the next price.
#[derive(Debug, Default)]
pub(super) struct Feed {
    last: HashMap<u32, Tick>,
}

/// What a frame holds.
#[derive(Debug, Default)]
pub(super) struct Frame {
    pub ticks: Vec<Tick>,
    /// Dhan's code for closing the connection.
    pub closed: Option<u16>,
}

impl Feed {
    pub(super) fn read(&mut self, mut data: &[u8]) -> Frame {
        let mut frame = Frame::default();
        while let Some(size) = data.first().and_then(|code| packet_size(*code)) {
            let Some((packet, rest)) = data.split_at_checked(size) else {
                break;
            };
            data = rest;
            if packet[0] == 50 {
                frame.closed = Some(u16_at(packet, 8));
            } else {
                frame.ticks.extend(self.packet(packet));
            }
        }
        frame
    }

    fn packet(&mut self, packet: &[u8]) -> Option<Tick> {
        let token = u32_at(packet, 4)
            .checked_mul(16)?
            .checked_add(u32::from(packet[3]))?;
        let tick = self.last.entry(token).or_insert_with(|| Tick {
            instrument_token: token,
            is_index: packet[3] == 0,
            ..Tick::default()
        });
        match packet[0] {
            2 => {
                tick.last_price = Some(price_at(packet, 8));
                tick.last_trade_time = Some(trade_time(u32_at(packet, 12), now()));
            }
            5 => {
                tick.oi = Some(u64::from(u32_at(packet, 8)));
                return None;
            }
            6 => {
                tick.close = Some(price_at(packet, 8)).filter(|close| *close > 0.0);
                // The close can follow the first price.
                return tick.last_price.is_some().then(|| tick.clone());
            }
            4 => {
                trade(tick, packet);
                prices(tick, packet, 34);
            }
            8 => {
                trade(tick, packet);
                tick.oi = Some(u64::from(u32_at(packet, 34)));
                tick.oi_day_high = Some(u64::from(u32_at(packet, 38)));
                tick.oi_day_low = Some(u64::from(u32_at(packet, 42)));
                prices(tick, packet, 46);
                tick.depth = Some(depth(packet, 62));
            }
            _ => return None,
        }
        Some(tick.clone())
    }
}

/// `None` for a packet teji does not know, which ends the frame.
fn packet_size(code: u8) -> Option<usize> {
    Some(match code {
        2 | 6 => 16,
        4 => 50,
        5 => 12,
        7 => 8,
        8 => 162,
        50 => 10,
        _ => return None,
    })
}

fn trade(tick: &mut Tick, packet: &[u8]) {
    tick.last_price = Some(price_at(packet, 8));
    tick.last_quantity = Some(u32::from(u16_at(packet, 12)));
    tick.last_trade_time = Some(trade_time(u32_at(packet, 14), now()));
    tick.average_price = Some(price_at(packet, 18));
    tick.volume = Some(u64::from(u32_at(packet, 22)));
    tick.sell_quantity = Some(u64::from(u32_at(packet, 26)));
    tick.buy_quantity = Some(u64::from(u32_at(packet, 30)));
}

/// The day's prices. The one at `at + 4` is today's close, sent only once the
/// market shuts. It is not the previous close, so it is not used.
fn prices(tick: &mut Tick, packet: &[u8], at: usize) {
    tick.open = Some(price_at(packet, at));
    tick.high = Some(price_at(packet, at + 8));
    tick.low = Some(price_at(packet, at + 12));
}

/// Five levels of depth, which start `at` this byte.
pub(super) fn depth(packet: &[u8], at: usize) -> MarketDepth {
    let side = |quantity: usize, orders: usize, price: usize| {
        (0..5)
            .map(|level| at + level * 20)
            .map(|level| DepthEntry {
                quantity: u32_at(packet, level + quantity),
                orders: u32::from(u16_at(packet, level + orders)),
                price: price_at(packet, level + price),
            })
            .collect()
    };
    MarketDepth {
        buy: side(0, 8, 12),
        sell: side(4, 10, 16),
    }
}

/// Why Dhan closed the feed. `None` when a new connection can help.
pub(super) fn close_reason(code: u16) -> Option<CloseReason> {
    Some(match code {
        805 => CloseReason::HandshakeRejected(
            "Dhan closed the live feed (805): five feeds were already open. Close one, then try again".into(),
        ),
        806 => CloseReason::NoDataPlan,
        807..=810 => CloseReason::AuthRejected(format!(
            "Dhan refused the live feed ({code}); the access token may have expired"
        )),
        _ => return None,
    })
}

/// The UTC time of a trade. Dhan counts from midnight in India, five and a half hours
/// ahead, but on 20 November 2026 it sent UTC for a day. So a time that is about now
/// is taken as it is.
fn trade_time(sent: u32, now: u32) -> u32 {
    if sent.abs_diff(now) <= 30 {
        sent
    } else {
        sent.saturating_sub(19_800)
    }
}

fn now() -> u32 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .and_then(|now| u32::try_from(now.as_secs()).ok())
        .unwrap_or_default()
}

pub(super) fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

pub(super) fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

pub(super) fn f64_at(bytes: &[u8], at: usize) -> f64 {
    let mut eight = [0; 8];
    eight.copy_from_slice(&bytes[at..at + 8]);
    f64::from_le_bytes(eight)
}

/// Dhan sends prices as 32-bit floats. The shortest decimal that names the float
/// is the price that was sent: 12.97, not 12.970000267.
pub(super) fn price_at(bytes: &[u8], at: usize) -> f64 {
    f32::from_bits(u32_at(bytes, at))
        .to_string()
        .parse()
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// IDEA on NSE.
    const IDEA: u32 = 14_366 * 16 + 1;

    fn packet(code: u8, segment: u8, id: u32, body: &[&[u8]]) -> Vec<u8> {
        let body = body.concat();
        let mut packet = vec![code];
        packet.extend(u16::try_from(body.len() + 8).unwrap().to_le_bytes());
        packet.push(segment);
        packet.extend(id.to_le_bytes());
        packet.extend(body);
        packet
    }

    fn quote(ltp: f32) -> Vec<u8> {
        packet(
            4,
            1,
            14_366,
            &[
                &ltp.to_le_bytes(),
                &500_u16.to_le_bytes(),
                &1_794_561_300_u32.to_le_bytes(),
                &12.95_f32.to_le_bytes(),
                &312_450_000_u32.to_le_bytes(),
                &38_760_000_u32.to_le_bytes(),
                &41_250_000_u32.to_le_bytes(),
                &12.88_f32.to_le_bytes(),
                &99.0_f32.to_le_bytes(),
                &13.05_f32.to_le_bytes(),
                &12.84_f32.to_le_bytes(),
            ],
        )
    }

    #[test]
    fn a_quote_carries_the_close_that_came_before_it() {
        let mut feed = Feed::default();
        let close = packet(
            6,
            1,
            14_366,
            &[&12.88_f32.to_le_bytes(), &0_u32.to_le_bytes()],
        );
        assert_eq!(feed.read(&close).ticks.len(), 0);
        let ticks = feed.read(&quote(12.97)).ticks;
        let [tick] = &ticks[..] else {
            panic!("{ticks:?}")
        };
        assert_eq!(tick.instrument_token, IDEA);
        assert_eq!(tick.last_price, Some(12.97));
        assert_eq!(tick.close, Some(12.88));
        assert_eq!(
            (tick.open, tick.high, tick.low),
            (Some(12.88), Some(13.05), Some(12.84))
        );
        assert_eq!(
            (tick.buy_quantity, tick.sell_quantity),
            (Some(41_250_000), Some(38_760_000))
        );
        assert_eq!(tick.volume, Some(312_450_000));
        assert!(!tick.is_index);
    }

    #[test]
    fn a_close_that_comes_late_is_sent_with_the_price() {
        let mut feed = Feed::default();
        assert_eq!(feed.read(&quote(12.97)).ticks[0].close, None);
        let close = packet(
            6,
            1,
            14_366,
            &[&12.88_f32.to_le_bytes(), &0_u32.to_le_bytes()],
        );
        let ticks = feed.read(&close).ticks;
        assert_eq!(
            (ticks[0].last_price, ticks[0].close),
            (Some(12.97), Some(12.88))
        );
    }

    #[test]
    fn a_trade_time_is_utc_whichever_way_dhan_counts() {
        let now = 1_794_541_500;
        assert_eq!(trade_time(now + 19_800, now), now);
        assert_eq!(trade_time(now, now), now);
        // An hour ago.
        assert_eq!(trade_time(now + 19_800 - 3_600, now), now - 3_600);
        assert_eq!(trade_time(0, now), 0);
        // 09:15 on 13 November 2026 in India, as Dhan sends it.
        let tick = Feed::default().read(&quote(12.97)).ticks.remove(0);
        assert_eq!(tick.last_trade_time, Some(1_794_541_500));
    }

    #[test]
    fn one_id_in_two_segments_is_two_instruments() {
        let mut feed = Feed::default();
        let ltp = |segment| {
            packet(
                2,
                segment,
                25,
                &[&100.5_f32.to_le_bytes(), &1_u32.to_le_bytes()],
            )
        };
        let ticks = feed.read(&[ltp(0), ltp(1)].concat()).ticks;
        assert_eq!(ticks.len(), 2);
        assert!(ticks[0].is_index && !ticks[1].is_index);
        assert_ne!(ticks[0].instrument_token, ticks[1].instrument_token);
    }

    #[test]
    fn a_full_packet_has_depth_and_open_interest() {
        let level = |n: u16| {
            [
                (u32::from(n) * 100).to_le_bytes().to_vec(),
                (u32::from(n) * 200).to_le_bytes().to_vec(),
                n.to_le_bytes().to_vec(),
                (n + 10).to_le_bytes().to_vec(),
                (140.0 - f32::from(n) / 10.0).to_le_bytes().to_vec(),
                (140.0 + f32::from(n) / 10.0).to_le_bytes().to_vec(),
            ]
            .concat()
        };
        let mut body = quote(140.0)[8..34].to_vec();
        for oi in [6_234_500_u32, 6_300_000, 6_000_000] {
            body.extend(oi.to_le_bytes());
        }
        for price in [138.0_f32, 0.0, 151.3, 131.0] {
            body.extend(price.to_le_bytes());
        }
        (1..=5).for_each(|n| body.extend(level(n)));
        let full = packet(8, 2, 42_528, &[&body]);
        assert_eq!(full.len(), 162);
        let tick = Feed::default().read(&full).ticks.remove(0);
        assert_eq!(
            (tick.oi, tick.oi_day_low),
            (Some(6_234_500), Some(6_000_000))
        );
        assert_eq!(
            (tick.open, tick.high, tick.low),
            (Some(138.0), Some(151.3), Some(131.0))
        );
        let depth = tick.depth.unwrap();
        let (bid, ask) = (&depth.buy[0], &depth.sell[4]);
        assert_eq!((bid.quantity, bid.orders, bid.price), (100, 1, 139.9));
        assert_eq!((ask.quantity, ask.orders, ask.price), (1_000, 15, 140.5));
    }

    #[test]
    fn a_short_or_unknown_packet_is_dropped() {
        let mut feed = Feed::default();
        for bytes in [&[][..], &[4, 0], &quote(1.0)[..49], &[99; 40]] {
            assert_eq!(feed.read(bytes).ticks.len(), 0);
        }
    }

    #[test]
    fn an_error_that_quotes_the_address_hides_the_token() {
        let url = url("ws://x.invalid/".parse().unwrap(), "1000000132", "SENTINEL");
        assert!(url.contains("token=SENTINEL&clientId=1000000132"), "{url}");
        assert!(!crate::error::sanitize_error(&format!("cannot open {url}")).contains("SENTINEL"));
    }

    #[test]
    fn a_disconnect_says_why() {
        let closed = packet(50, 0, 0, &[&806_u16.to_le_bytes()]);
        assert_eq!(Feed::default().read(&closed).closed, Some(806));
        assert!(close_reason(806).unwrap().to_string().contains("data plan"));
        assert!(matches!(
            close_reason(807),
            Some(CloseReason::AuthRejected(_))
        ));
        assert!(close_reason(800).is_none());
    }

    #[test]
    fn subscriptions_go_out_in_hundreds_and_a_mode_change_ends_the_old_one_first() {
        let desired: HashMap<u32, Mode> = (1..=150).map(|id| (id * 16 + 1, Mode::Quote)).collect();
        let messages = requests(&HashMap::new(), &desired);
        let counts: Vec<_> = messages
            .iter()
            .map(|m| m["InstrumentCount"].clone())
            .collect();
        assert_eq!(counts, [100, 50]);
        assert_eq!(messages[0]["RequestCode"], 17);

        let from = HashMap::from([(IDEA, Mode::Ltp)]);
        let to = HashMap::from([(IDEA, Mode::Full)]);
        let messages = requests(&from, &to);
        let codes: Vec<_> = messages.iter().map(|m| m["RequestCode"].clone()).collect();
        assert_eq!(codes, [16, 21]);
        assert_eq!(
            messages[1]["InstrumentList"],
            json!([{"ExchangeSegment": "NSE_EQ", "SecurityId": "14366"}])
        );
        assert_eq!(requests(&to, &to).len(), 0);
    }
}
