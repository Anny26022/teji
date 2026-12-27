//! Dhan's list of US stocks. It is apart from the Indian one and has numbers of its own.

use super::cache::{cache_is_fresh, cache_path, download_bytes, download_client};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use teji_client::dhan::{DhanSegment, dhan_token};
use tokio::sync::OnceCell;

const URL: &str = "https://api-global-stocks.dhan.co/api-data/us-stock-scrip-master.csv";
pub(super) const FILE: &str = "us-stocks.csv";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsStock {
    #[serde(rename(deserialize = "SCRIP_CODE"))]
    pub security_id: u32,
    #[serde(rename(deserialize = "SYMBOL"))]
    pub symbol: String,
    #[serde(rename(deserialize = "CUSTOM_SYMBOL"))]
    pub name: String,
    #[serde(rename(deserialize = "CUSTOM_EXCH"))]
    pub exchange: String,
    /// Whether Dhan sells a part of one share.
    #[serde(rename(deserialize = "FRACTION"))]
    pub part_shares: bool,
}

impl UsStock {
    pub fn token(&self) -> Option<u32> {
        dhan_token(self.security_id, DhanSegment::Us)
    }

    /// The fields of an order that name this stock, unless the quantity is not possible.
    pub fn order(&self, quantity: Option<f64>) -> Result<[(&'static str, String); 2], String> {
        if quantity.is_some_and(|shares| shares.fract() != 0.0) && !self.part_shares {
            return Err(format!("{} is sold only in whole shares", self.symbol));
        }
        Ok([
            ("symbol", self.symbol.clone()),
            ("security_id", self.security_id.to_string()),
        ])
    }
}

#[derive(Debug)]
pub struct UsStocks(Vec<UsStock>);

static LIST: OnceCell<UsStocks> = OnceCell::const_new();

impl UsStocks {
    /// The list, if [`UsStocks::load`] is done.
    pub fn loaded() -> Option<&'static Self> {
        LIST.get()
    }

    #[cfg(test)]
    pub(crate) fn load_for_test() {
        let _ = LIST.set(Self::parse(tests::LIST).unwrap());
    }

    pub async fn load() -> Result<&'static Self, String> {
        LIST.get_or_try_init(|| async {
            let file = cache_path().map(|path| path.with_file_name(FILE));
            if let Some(file) = file.as_ref().filter(|file| cache_is_fresh(file))
                && let Ok(list) = std::fs::read(file)
                    .map_err(|err| err.to_string())
                    .and_then(|bytes| Self::parse(&bytes))
            {
                return Ok(list);
            }
            let bytes = download_bytes(URL, &download_client()?).await?;
            let list = Self::parse(&bytes)?;
            if let Some(file) = file {
                // Without a copy the list is only downloaded again.
                let _ = save(&file, &bytes);
            }
            Ok(list)
        })
        .await
    }

    pub(crate) fn parse(csv: &[u8]) -> Result<Self, String> {
        let rows: Result<Vec<UsStock>, _> = csv::Reader::from_reader(csv).deserialize().collect();
        match rows {
            Ok(rows) if rows.is_empty() => Err("Dhan's list of US stocks was empty".into()),
            Ok(rows) => Ok(Self(rows)),
            Err(err) => Err(format!("invalid list of US stocks: {err}")),
        }
    }

    pub fn find(&self, symbol: &str) -> Result<&UsStock, String> {
        self.0
            .iter()
            .find(|stock| stock.symbol.eq_ignore_ascii_case(symbol.trim()))
            .ok_or_else(|| {
                format!("Dhan has no US stock {symbol}. Look for it with `teji us search`")
            })
    }

    /// The stocks with these words in the symbol or the name, the closest first.
    pub fn search(&self, words: &str) -> Vec<&UsStock> {
        let words = words.trim().to_lowercase();
        let mut found: Vec<(u8, &UsStock)> = self
            .0
            .iter()
            .filter_map(|stock| {
                let (symbol, name) = (stock.symbol.to_lowercase(), stock.name.to_lowercase());
                let rank = if symbol == words {
                    0
                } else if name.starts_with(&words) {
                    1
                } else if symbol.starts_with(&words) {
                    2
                } else if name.contains(&words) {
                    3
                } else {
                    return None;
                };
                Some((rank, stock))
            })
            .collect();
        found.sort_by_key(|(rank, _)| *rank);
        found.into_iter().map(|(_, stock)| stock).collect()
    }
}

fn save(file: &PathBuf, bytes: &[u8]) -> std::io::Result<()> {
    let part = file.with_extension(format!("{}.part", std::process::id()));
    file.parent().map_or(Ok(()), std::fs::create_dir_all)?;
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, file)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const LIST: &[u8] = include_bytes!("../../tests/fixtures/dhan/us-stocks.csv");

    #[test]
    fn a_stock_is_found_by_its_symbol_or_a_part_of_its_name() {
        let list = UsStocks::parse(LIST).unwrap();
        let ford = list.find("f").unwrap();
        assert_eq!((ford.security_id, ford.part_shares), (10_003_455, true));
        assert_eq!(ford.token(), Some(10_003_455 * 16 + 14));
        assert!(list.find("FORD").is_err());
        let found = |words: &str| -> Vec<&str> {
            let found = list.search(words);
            found.iter().map(|stock| stock.symbol.as_str()).collect()
        };
        assert_eq!(found("f"), ["F", "FIG", "AAA"]);
        assert_eq!(found("ford"), ["F"]);
        assert_eq!(found("nothing"), [] as [&str; 0]);
        assert!(UsStocks::parse(b"SYMBOL\n").is_err());
    }

    #[test]
    fn only_some_stocks_are_sold_in_parts() {
        let list = UsStocks::parse(LIST).unwrap();
        assert!(list.find("F").unwrap().order(Some(0.5)).is_ok());
        let whole = list.find("AAA").unwrap();
        assert!(whole.order(Some(0.5)).is_err());
        assert!(whole.order(Some(2.0)).is_ok());
    }
}
