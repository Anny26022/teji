mod cache;
mod chain;
mod dhan;
#[cfg(test)]
mod reference;
mod store;
mod table;
pub(crate) mod us;

pub(crate) use cache::last_publication_cutoff;
pub use cache::{OPTIONS_FOLDER, cache_info, cache_path, clear_cache, load, refresh};
pub use chain::{OptionChain, OptionLeg, OptionRow};
pub(crate) use dhan::{dhan_loader, latest_store, shared_store};
pub use store::{Instrument, InstrumentStore};
pub(crate) use store::{ist_date, today_ist};
pub(crate) use us::UsStocks;

const IST_OFFSET_SECS: u64 = 19_800;

/// The index behind an index contract, by the contract's `name`. Kite Web uses
/// the same names.
pub(crate) fn index_symbol(underlying: &str) -> Option<&'static str> {
    Some(match underlying {
        "NIFTY" => "NIFTY 50",
        "BANKNIFTY" => "NIFTY BANK",
        "FINNIFTY" => "NIFTY FIN SERVICE",
        "MIDCPNIFTY" => "NIFTY MID SELECT",
        "NIFTYNXT50" => "NIFTY NEXT 50",
        "NIFTYFPI" => "NIFTY FPI 150",
        "FOCIT" => "BSE FOCUSED IT",
        _ => return None,
    })
}
