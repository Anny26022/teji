//! Reads Dhan's instrument list, one CSV row per instrument, as [`Instrument`]s.

use super::store::{MONTH_NAMES, iso_month_day, today_ist};
use super::{Instrument, InstrumentStore, index_symbol};
use serde::Deserialize;
use std::collections::HashSet;
use std::io::Read;
use std::sync::Arc;
use std::time::SystemTime;
use teji_client::dhan::{
    DhanInstrument, DhanInstrumentLoader, DhanInstruments, DhanSegment, dhan_token,
};

/// The publication an instrument list belongs to, and the list.
type Kept = Option<(u64, Arc<InstrumentStore>)>;

/// The instrument list, loaded when it is first needed and again when Dhan
/// publishes a new one. An old list is better than none, so it outlives a failure.
pub(crate) async fn shared_store() -> Result<Arc<InstrumentStore>, String> {
    load_shared().await.or_else(|(err, old)| old.ok_or(err))
}

/// The same list, but a failure is reported even when there is an old one, so that
/// the caller can say so and try again.
pub(crate) async fn latest_store() -> Result<Arc<InstrumentStore>, String> {
    load_shared().await.map_err(|(err, _)| err)
}

async fn load_shared() -> Result<Arc<InstrumentStore>, (String, Option<Arc<InstrumentStore>>)> {
    static STORE: tokio::sync::Mutex<Kept> = tokio::sync::Mutex::const_new(None);
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |now| now.as_secs());
    let published = super::last_publication_cutoff(now);
    keep_latest(&mut *STORE.lock().await, published, super::load()).await
}

/// Takes the list from `load` unless the one kept is from the latest publication. A
/// failure comes with the old list, if there is one.
async fn keep_latest(
    kept: &mut Kept,
    published: u64,
    load: impl Future<Output = Result<InstrumentStore, String>>,
) -> Result<Arc<InstrumentStore>, (String, Option<Arc<InstrumentStore>>)> {
    if let Some((from, store)) = kept
        && *from == published
    {
        return Ok(store.clone());
    }
    match load.await {
        Ok(store) => {
            let store = Arc::new(store);
            *kept = Some((published, store.clone()));
            Ok(store)
        }
        Err(err) => Err((err, kept.as_ref().map(|(_, old)| old.clone()))),
    }
}

/// Gives the Dhan client the instrument list.
pub(crate) fn dhan_loader() -> DhanInstrumentLoader {
    DhanInstrumentLoader::new(|| async { Ok(shared_store().await? as Arc<dyn DhanInstruments>) })
}

impl DhanInstruments for InstrumentStore {
    fn by_token(&self, token: u32) -> Option<DhanInstrument> {
        let item = Self::by_token(self, token)?;
        Some(DhanInstrument {
            token,
            kind: self.dhan_kind(item),
            exchange: item.exchange.clone(),
            tradingsymbol: item.tradingsymbol.clone(),
        })
    }

    fn token(&self, name: &str) -> Option<u32> {
        let (exchange, symbol) = name.split_once(':')?;
        self.by_exact_symbol(symbol)
            .into_iter()
            .find(|item| item.exchange.eq_ignore_ascii_case(exchange))
            .map(|item| item.instrument_token)
    }

    /// Every one of them has a future, and the future's name is the share's symbol.
    fn fno_shares(&self) -> Vec<DhanInstrument> {
        self.contract_names("NFO", "FUT")
            .into_iter()
            .filter_map(|name| {
                let share = self.by_exact_symbol(name).into_iter().find(|item| {
                    item.exchange == "NSE" && !item.is_index() && item.expiry.is_none()
                })?;
                DhanInstruments::by_token(self, share.instrument_token)
            })
            .collect()
    }

    fn next_expiry(&self, kind: &str) -> Option<String> {
        let exchange = if matches!(kind, "FUTCOM" | "OPTFUT") {
            "MCX"
        } else {
            "NFO"
        };
        let side = if kind.starts_with("FUT") { "FUT" } else { "CE" };
        let today = crate::tui::format::today_ist();
        self.contract_names(exchange, side)
            .into_iter()
            .filter_map(|name| {
                let of_side =
                    |item: &&Instrument| item.exchange == exchange && item.instrument_type == side;
                let first = self.named(name).find(of_side)?;
                if self.dhan_kind(first) != kind {
                    return None;
                }
                self.named(name)
                    .filter(of_side)
                    .filter_map(|item| item.expiry.as_deref())
                    .filter(|expiry| *expiry >= today.as_str())
                    .min()
            })
            .min()
            .map(str::to_owned)
    }
}

impl InstrumentStore {
    /// Dhan's `INSTRUMENT` value. A contract on a stock has the stock's symbol as
    /// its name, and one on an index has a name that no stock has.
    fn dhan_kind(&self, item: &Instrument) -> &'static str {
        if item.is_index() {
            return "INDEX";
        }
        if item.expiry.is_none() {
            return "EQUITY";
        }
        let future = item.instrument_type == "FUT";
        let kinds = match item.exchange.as_str() {
            "CDS" | "BCD" => ("FUTCUR", "OPTCUR"),
            "MCX" if item.name.starts_with("MCX") => ("FUTIDX", "OPTIDX"),
            "MCX" => ("FUTCOM", "OPTFUT"),
            _ if self
                .by_exact_symbol(&item.name)
                .iter()
                .any(|cash| !cash.is_index() && cash.expiry.is_none()) =>
            {
                ("FUTSTK", "OPTSTK")
            }
            _ => ("FUTIDX", "OPTIDX"),
        };
        if future { kinds.0 } else { kinds.1 }
    }
}

#[derive(Deserialize)]
struct Row<'a> {
    #[serde(rename = "EXCH_ID")]
    exchange: &'a str,
    #[serde(rename = "SEGMENT")]
    segment: &'a str,
    #[serde(rename = "SECURITY_ID")]
    security_id: u32,
    #[serde(rename = "INSTRUMENT")]
    instrument: &'a str,
    #[serde(rename = "UNDERLYING_SYMBOL")]
    symbol: &'a str,
    #[serde(rename = "DISPLAY_NAME")]
    display_name: &'a str,
    #[serde(rename = "SERIES")]
    series: &'a str,
    #[serde(rename = "LOT_SIZE")]
    lot_size: f64,
    #[serde(rename = "SM_EXPIRY_DATE")]
    expiry: &'a str,
    #[serde(rename = "STRIKE_PRICE")]
    strike: Option<f64>,
    #[serde(rename = "OPTION_TYPE")]
    option_type: &'a str,
    #[serde(rename = "TICK_SIZE")]
    tick_size: f64,
    #[serde(rename = "EXPIRY_FLAG")]
    expiry_flag: &'a str,
    #[serde(rename = "SM_FREEZE_QTY")]
    freeze_quantity: f64,
}

/// Read the list, without contracts that have expired.
pub(super) fn parse(reader: impl Read) -> Result<Vec<Instrument>, String> {
    parse_as_of(reader, &today_ist())
}

fn parse_as_of(reader: impl Read, today: &str) -> Result<Vec<Instrument>, String> {
    let mut csv = csv::ReaderBuilder::new().flexible(true).from_reader(reader);
    let invalid = |err: csv::Error| format!("invalid Dhan instrument list: {err}");
    let headers = csv.headers().map_err(invalid)?.clone();
    let mut record = csv::StringRecord::new();
    let mut instruments = Vec::new();
    while csv.read_record(&mut record).map_err(invalid)? {
        let row: Row = record.deserialize(Some(&headers)).map_err(invalid)?;
        instruments.extend(instrument(&row, today));
    }
    if instruments.is_empty() {
        return Err("instrument payload was empty".to_string());
    }
    name_indices_apart(&mut instruments);
    Ok(instruments)
}

/// Dhan gives some BSE indices the symbol of an ETF on the same exchange, such as
/// `METAL`. A symbol must find one instrument, so that index becomes `BSE METAL`.
fn name_indices_apart(instruments: &mut [Instrument]) {
    let traded: HashSet<String> = instruments
        .iter()
        .filter(|item| !item.is_index() && item.expiry.is_none())
        .map(Instrument::label)
        .collect();
    for item in instruments {
        if item.is_index() && traded.contains(&item.label()) {
            item.tradingsymbol = format!("{} {}", item.exchange, item.tradingsymbol);
        }
    }
}

/// `None` for a row teji cannot show: an expired contract, an exchange test
/// symbol, or a segment without prices (NSE commodity and gold receipts).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a float to integer cast saturates, and lots and freeze limits are whole"
)]
fn instrument(row: &Row, today: &str) -> Option<Instrument> {
    use DhanSegment::{BseCurrency, BseEq, BseFno, Index, Mcx, NseCurrency, NseEq, NseFno};
    let (exchange, segment) = match (row.exchange, row.segment) {
        ("NSE", "E") => ("NSE", NseEq),
        ("BSE", "E") => ("BSE", BseEq),
        ("NSE", "D") => ("NFO", NseFno),
        ("BSE", "D") => ("BFO", BseFno),
        ("NSE", "C") => ("CDS", NseCurrency),
        ("BSE", "C") => ("BCD", BseCurrency),
        ("MCX", "M") => ("MCX", Mcx),
        ("NSE" | "BSE", "I") => (row.exchange, Index),
        _ => return None,
    };
    if row.symbol.contains("NSETEST") {
        return None;
    }
    let mut item = Instrument {
        instrument_token: dhan_token(row.security_id, segment)?,
        tradingsymbol: row.symbol.to_owned(),
        name: row.display_name.to_owned(),
        exchange: exchange.to_owned(),
        expiry: None,
        strike: None,
        // Paise, except for indices.
        tick_size: row.tick_size / 100.0,
        lot_size: row.lot_size as u32,
        instrument_type: "EQ".to_owned(),
        segment: exchange.to_owned(),
        // Dhan gives the first quantity that is too large.
        freeze_quantity: (row.freeze_quantity > 1.0).then(|| row.freeze_quantity as u32 - 1),
        max_order_quantity: None,
    };
    if segment == Index {
        "INDICES".clone_into(&mut item.segment);
        item.tick_size = row.tick_size;
        item.freeze_quantity = None;
        if let Some(name) = index_symbol(row.symbol) {
            name.clone_into(&mut item.tradingsymbol);
        }
    } else if row.instrument.starts_with("FUT") || row.instrument.starts_with("OPT") {
        if row.expiry < today {
            return None;
        }
        let (kind, suffix) = if row.instrument.starts_with("FUT") {
            ("FUT", "FUT".to_owned())
        } else {
            item.strike = row.strike;
            (
                row.option_type,
                format!("{}{}", row.strike?, row.option_type),
            )
        };
        item.tradingsymbol = format!(
            "{}{}{suffix}",
            row.symbol,
            expiry_code(row.expiry, row.expiry_flag)?
        );
        row.symbol.clone_into(&mut item.name);
        item.expiry = Some(row.expiry.to_owned());
        kind.clone_into(&mut item.instrument_type);
        item.segment = format!("{exchange}-{}", if kind == "FUT" { "FUT" } else { "OPT" });
    } else if exchange == "NSE" && !matches!(row.series, "EQ" | "NA" | "") {
        item.tradingsymbol = format!("{}-{}", row.symbol, row.series);
    }
    Some(item)
}

/// `26DEC` for a monthly contract and `26D29` for a weekly one. Dhan has no
/// short contract name, so teji writes them the way Kite users already read them.
fn expiry_code(expiry: &str, flag: &str) -> Option<String> {
    let (month, day) = iso_month_day(expiry)?;
    let year = expiry.get(2..4)?;
    let month = usize::from(month) - 1;
    Some(if flag == "W" {
        let month = b"123456789OND"[month] as char;
        format!("{year}{month}{day:02}")
    } else {
        format!("{year}{}", MONTH_NAMES[month])
    })
}

#[cfg(test)]
mod tests {
    use super::{DhanSegment, dhan_token};
    use super::{Instrument, InstrumentStore, keep_latest, parse_as_of};
    use std::collections::HashSet;
    use std::sync::Arc;

    const LIST: &str = include_str!("../../tests/fixtures/dhan/instruments.csv");

    fn list() -> Vec<Instrument> {
        parse_as_of(LIST.as_bytes(), "2026-12-25").unwrap()
    }

    fn find(symbol: &str) -> Instrument {
        list()
            .into_iter()
            .find(|item| item.tradingsymbol == symbol)
            .unwrap_or_else(|| panic!("{symbol} is missing"))
    }

    #[tokio::test]
    async fn a_failed_reload_is_reported_with_the_old_list_and_tried_again() {
        let store = || InstrumentStore::new(list());
        let mut kept = None;
        let first = keep_latest(&mut kept, 1, async { Ok(store()) }).await;
        let first = first.unwrap();

        let failed = keep_latest(&mut kept, 2, async { Err("offline".into()) }).await;
        let (err, old) = failed.unwrap_err();
        assert_eq!(err, "offline");
        assert!(Arc::ptr_eq(&old.unwrap(), &first), "the old list is kept");

        let second = keep_latest(&mut kept, 2, async { Ok(store()) }).await;
        assert!(!Arc::ptr_eq(&second.unwrap(), &first), "the retry loads");
        let again = keep_latest(&mut kept, 2, async { panic!("loaded twice") }).await;
        assert!(again.is_ok());
    }

    #[test]
    fn a_stock_keeps_its_symbol_and_a_paise_tick_becomes_rupees() {
        let idea = find("IDEA");
        assert_eq!((&*idea.exchange, &*idea.name), ("NSE", "Vodafone Idea"));
        assert_eq!(idea.instrument_token, 14366 * 16 + 1);
        assert!((idea.tick_size - 0.01).abs() < 1e-12);
        assert_eq!(idea.instrument_type, "EQ");
    }

    #[test]
    fn contracts_are_named_from_their_expiry_and_strike() {
        let call = find("BANKNIFTY26DEC69400CE");
        assert_eq!((&*call.segment, &*call.name), ("NFO-OPT", "BANKNIFTY"));
        assert_eq!(call.expiry.as_deref(), Some("2026-12-29"));
        assert_eq!(call.strike, Some(69400.0));
        assert_eq!((call.lot_size, call.freeze_quantity), (30, Some(600)));
        let future = find("BANKNIFTY27JANFUT");
        assert_eq!((&*future.segment, future.strike), ("NFO-FUT", None));
        assert!((future.tick_size - 0.2).abs() < 1e-12);
        assert_eq!(find("GOLD26DEC169000CE").exchange, "MCX");
        // A weekly contract carries its day.
        assert_eq!(
            super::expiry_code("2026-10-06", "W").as_deref(),
            Some("26O06")
        );
    }

    #[test]
    fn an_index_takes_the_name_its_contracts_look_up() {
        let bank = find("NIFTY BANK");
        assert!(bank.is_index());
        assert_eq!(bank.instrument_token, 25 * 16);
        assert!((bank.tick_size - 0.05).abs() < 1e-12);
    }

    #[test]
    fn an_index_that_shares_an_etf_symbol_is_renamed() {
        assert!(!find("METAL").is_index());
        assert!(find("BSE METAL").is_index());
    }

    #[test]
    fn expired_test_and_unpriced_rows_are_left_out() {
        let list = list();
        assert!(
            list.iter()
                .all(|item| item.expiry.as_deref().is_none_or(|day| day >= "2026-12-25"))
        );
        assert!(list.iter().all(|item| !item.name.contains("TEST")));
        assert!(list.iter().all(|item| item.exchange != "NCO"));
    }

    /// `TEJI_DHAN_LIST=path cargo test --release -- --ignored whole_dhan_list --nocapture`
    #[test]
    #[ignore = "needs a downloaded Dhan instrument list"]
    fn the_whole_dhan_list_has_unique_tokens_and_symbols() {
        let path = std::env::var("TEJI_DHAN_LIST").unwrap();
        let kinds: std::collections::HashMap<u32, String> = csv::Reader::from_path(&path)
            .unwrap()
            .records()
            .filter_map(|row| {
                let row = row.unwrap();
                // The first five columns: exchange, segment, ID, ISIN, instrument.
                let segment = match (&row[0], &row[1]) {
                    (_, "I") => DhanSegment::Index,
                    ("NSE", "E") => DhanSegment::NseEq,
                    ("BSE", "E") => DhanSegment::BseEq,
                    ("NSE", "D") => DhanSegment::NseFno,
                    ("BSE", "D") => DhanSegment::BseFno,
                    ("NSE", "C") => DhanSegment::NseCurrency,
                    ("BSE", "C") => DhanSegment::BseCurrency,
                    ("MCX", "M") => DhanSegment::Mcx,
                    _ => return None,
                };
                Some((
                    dhan_token(row[2].parse().ok()?, segment)?,
                    row[4].to_owned(),
                ))
            })
            .collect();
        let started = std::time::Instant::now();
        let list = super::parse(std::fs::File::open(path).unwrap()).unwrap();
        println!("{} instruments read in {:?}", list.len(), started.elapsed());
        let tokens: HashSet<_> = list.iter().map(|item| item.instrument_token).collect();
        let symbols: HashSet<_> = list.iter().map(Instrument::label).collect();
        assert_eq!((tokens.len(), symbols.len()), (list.len(), list.len()));
        let started = std::time::Instant::now();
        let store = super::super::InstrumentStore::new(list);
        println!("store built in {:?}", started.elapsed());
        let mut wrong = std::collections::BTreeMap::new();
        // The kind follows from these alone, so each set is checked once.
        let mut checked = HashSet::new();
        for token in &tokens {
            let item = store.by_token(*token).unwrap();
            let want = &kinds[token];
            if !checked.insert((
                &item.exchange,
                &item.name,
                &item.instrument_type,
                item.is_index(),
                want,
            )) {
                continue;
            }
            let got = store.dhan_kind(item);
            if got != want {
                let entry = wrong
                    .entry((item.exchange.clone(), want.clone(), got))
                    .or_insert((0, item.label()));
                entry.0 += 1;
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        for query in [
            "idea",
            "nifty 25000 ce",
            "banknifty dec fut",
            "gold",
            "reliance",
            "26dec",
        ] {
            let started = std::time::Instant::now();
            let found = store.search(query, 20);
            let elapsed = started.elapsed();
            let first: Vec<_> = found.iter().take(4).map(|item| item.label()).collect();
            println!("{query:?} {elapsed:?} {first:?}");
        }
        for (name, exchange) in [("NIFTY", "NFO"), ("BANKNIFTY", "NFO"), ("SENSEX", "BFO")] {
            println!(
                "{name} spot: {:?}",
                store.option_spot(name, exchange).map(Instrument::label)
            );
        }
    }
}
