//! Watchlists in a private file on this computer. Dhan has no API for them, so
//! this answers the requests that Kite's server would.

use crate::instruments::{InstrumentStore, shared_store};
use crate::util::{lock_file, read_json, save_json_atomic};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use teji_client::dhan::LocalStore;
use teji_client::{Body, Request};

/// Starts the ID of a group. Its name follows, and rows in no group have an empty one.
const GROUP: &str = "GROUP:";

#[derive(Debug, Serialize, Deserialize)]
struct Saved {
    /// The number for the next list or item, so that no ID is used twice.
    next_id: u64,
    lists: Vec<List>,
}

#[derive(Debug, Serialize, Deserialize)]
struct List {
    id: String,
    name: String,
    items: Vec<Item>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Item {
    id: String,
    exchange: String,
    tradingsymbol: String,
    /// The name of its group. A group is there while a row names it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    group: String,
}

impl Default for Saved {
    /// A new user starts with one list of the main indices.
    fn default() -> Self {
        let indices = [
            ("NSE", "NIFTY 50"),
            ("NSE", "NIFTY BANK"),
            ("BSE", "SENSEX"),
        ];
        let mut saved = Self {
            next_id: 1,
            lists: Vec::new(),
        };
        let id = saved.new_id();
        let items = indices
            .map(|(exchange, symbol)| Item {
                id: saved.new_id(),
                exchange: exchange.into(),
                tradingsymbol: symbol.into(),
                group: String::new(),
            })
            .into();
        saved.lists.push(List {
            id,
            name: "Watchlist 1".into(),
            items,
        });
        saved
    }
}

/// Answers watchlist requests from the file at `path`.
pub(crate) fn local(path: PathBuf) -> LocalStore {
    LocalStore::new(move |request| {
        let path = path.clone();
        async move {
            // Only a list's rows need the instruments, for their tokens.
            let reads_rows = request.method() == "GET" && request.path().ends_with("/items");
            let store = if reads_rows {
                Some(shared_store().await?)
            } else {
                None
            };
            tokio::task::spawn_blocking(move || answer(&path, &request, store.as_deref()))
                .await
                .map_err(|err| err.to_string())?
        }
    })
}

fn answer(
    path: &Path,
    request: &Request,
    store: Option<&InstrumentStore>,
) -> Result<Value, String> {
    let _lock = lock_file(path)?;
    let mut saved: Saved = read_json(path)?;
    if request.method() == "GET" {
        return saved.get(request.path(), store);
    }
    let reply = saved.change(request)?;
    save_json_atomic(path, &saved)?;
    Ok(reply)
}

/// The parts of a path after `/api/marketwatch`. The IDs here are numbers, so
/// none of them needs decoding.
fn parts(path: &str) -> Vec<&str> {
    path.trim_start_matches(super::PATH)
        .split('/')
        .filter(|part| !part.is_empty())
        .collect()
}

fn unknown() -> String {
    "that watchlist no longer exists".to_owned()
}

impl Saved {
    fn new_id(&mut self) -> String {
        let id = self.next_id;
        self.next_id += 1;
        id.to_string()
    }

    fn list(&mut self, id: &str) -> Result<&mut List, String> {
        self.lists
            .iter_mut()
            .find(|list| list.id == id)
            .ok_or_else(unknown)
    }

    fn get(&self, path: &str, store: Option<&InstrumentStore>) -> Result<Value, String> {
        match parts(path)[..] {
            [] => Ok(json!([{ "items": self.lists.iter().map(|list| json!({
                "id": list.id, "name": list.name, "is_static": false,
            })).collect::<Vec<_>>() }])),
            [id, "items"] => {
                let list = self.lists.iter().find(|list| list.id == id);
                Ok(list.ok_or_else(unknown)?.rows(store))
            }
            _ => Err(unknown()),
        }
    }

    fn change(&mut self, request: &Request) -> Result<Value, String> {
        let form: &[(String, String)] = match request.body() {
            Body::Form(form) => form,
            _ => &[],
        };
        let field = |name: &str| {
            form.iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
                .ok_or_else(|| format!("the request has no {name}"))
        };
        match (request.method().as_str(), &parts(request.path())[..]) {
            ("POST", []) => {
                let id = self.new_id();
                self.lists.push(List {
                    id: id.clone(),
                    name: field("name")?,
                    items: Vec::new(),
                });
                return Ok(json!({ "id": id }));
            }
            ("PUT", [id]) => self.list(id)?.name = field("name")?,
            ("DELETE", [id]) => {
                self.list(id)?;
                self.lists.retain(|list| list.id != *id);
            }
            ("POST", [id, "items"]) => {
                let item = Item {
                    id: self.new_id(),
                    exchange: field("exchange")?,
                    tradingsymbol: field("tradingsymbol")?,
                    group: field("group")?.trim_start_matches(GROUP).into(),
                };
                self.list(id)?.items.push(item);
            }
            ("PUT", [id, "items"]) => {
                let weights: HashMap<&str, i64> = form
                    .iter()
                    .filter_map(|(item, weight)| Some((item.as_str(), weight.parse().ok()?)))
                    .collect();
                // An item added since the form was made goes last.
                self.list(id)?
                    .items
                    .sort_by_key(|item| weights.get(item.id.as_str()).copied().unwrap_or(i64::MAX));
            }
            ("PUT", [id, "items", item]) => {
                let name = field("group")?;
                let items = &mut self.list(id)?.items;
                // `banks` joins a group that is already called `Banks`.
                let known = items
                    .iter()
                    .find(|kept| kept.group.eq_ignore_ascii_case(&name));
                let name = known.map_or(name, |kept| kept.group.clone());
                let item = items.iter_mut().find(|kept| kept.id == *item);
                item.ok_or("that instrument is no longer on the list")?
                    .group = name;
            }
            ("DELETE", [id, "items", item]) => {
                self.list(id)?.items.retain(|kept| kept.id != *item);
            }
            _ => return Err(unknown()),
        }
        Ok(Value::Null)
    }
}

impl List {
    /// The list with a token for each row. A contract that has expired is no
    /// longer in Dhan's list: it stays as a row without a token or a price,
    /// because Dhan can give its old number to another instrument.
    fn rows(&self, store: Option<&InstrumentStore>) -> Value {
        // Rows without a group come first, so that a new row has a place to go.
        let mut groups: Vec<(&str, Vec<Value>)> = vec![("", Vec::new())];
        for (item, at) in self.items.iter().zip(1_u32..) {
            let listed = store.and_then(|store| {
                store
                    .by_exact_symbol(&item.tradingsymbol)
                    .into_iter()
                    .find(|listed| listed.exchange == item.exchange)
            });
            let row = json!({
                "id": item.id,
                "weight": 1.0 + f64::from(at) * super::WEIGHT_STEP,
                "exchange": item.exchange,
                "tradingsymbol": item.tradingsymbol,
                "segment": listed.map(|listed| &listed.segment),
                "instrument_token": listed.map(|listed| listed.instrument_token),
            });
            match groups.iter_mut().find(|(name, _)| *name == item.group) {
                Some((_, rows)) => rows.push(row),
                None => groups.push((&item.group, vec![row])),
            }
        }
        json!({
            "name": self.name,
            "is_static": false,
            "groups": groups.into_iter().map(|(name, items)| json!({
                "id": format!("{GROUP}{name}"), "name": name, "weight": 1, "items": items,
            })).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instruments::Instrument;
    use crate::watchlists::{Catalog, Detail, Mutation, WatchId};
    use std::fs;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("teji-{name}-{}", uuid::Uuid::new_v4()));
            Self(folder)
        }
        fn file(&self) -> PathBuf {
            self.0.join("watchlists.json")
        }
        fn send(&self, request: &Request) -> Result<Value, String> {
            answer(&self.file(), request, Some(&listed()))
        }
        fn apply(&self, mutation: &Mutation) -> Result<Value, String> {
            self.send(&mutation.request().unwrap())
        }
        fn catalog(&self) -> Catalog {
            serde_json::from_value(self.send(&Catalog::request()).unwrap()).unwrap()
        }
        fn detail(&self, id: &WatchId) -> Detail {
            let reply = self.send(&Detail::request(id).unwrap()).unwrap();
            serde_json::from_value(reply).unwrap()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn listed() -> InstrumentStore {
        let row = |token, exchange: &str, symbol: &str, segment: &str| Instrument {
            instrument_token: token,
            exchange: exchange.into(),
            tradingsymbol: symbol.into(),
            segment: segment.into(),
            name: symbol.into(),
            expiry: None,
            strike: None,
            tick_size: 0.05,
            lot_size: 1,
            instrument_type: "EQ".into(),
            freeze_quantity: None,
            max_order_quantity: None,
        };
        InstrumentStore::new(vec![
            row(208, "NSE", "NIFTY 50", "INDICES"),
            row(17, "NSE", "INFY", "NSE"),
            row(20, "BSE", "INFY", "BSE"),
        ])
    }

    fn symbols(detail: &Detail) -> Vec<&str> {
        detail
            .items()
            .map(|item| item.tradingsymbol.as_str())
            .collect()
    }

    #[test]
    fn the_first_list_has_the_indices_and_each_change_is_kept() {
        let folder = Folder::new("lists");
        let first = folder.catalog().summaries().next().unwrap().clone();
        assert_eq!(first.name, "Watchlist 1");
        let detail = folder.detail(&first.id);
        assert_eq!(symbols(&detail), ["NIFTY 50", "NIFTY BANK", "SENSEX"]);
        let nifty = detail.items().next().unwrap();
        assert_eq!(
            (nifty.instrument_token, nifty.segment.as_str()),
            (208, "INDICES")
        );
        assert!(!folder.file().exists(), "reading writes nothing");

        let add = detail
            .add(&first.id, Some(0), "BSE", "INFY", "BSE:INFY".into())
            .unwrap();
        folder.apply(&add).unwrap();
        let detail = folder.detail(&first.id);
        let infy = detail.items().last().unwrap();
        assert_eq!(
            infy.instrument_token, 20,
            "the exchange picks the instrument"
        );

        let mut moved = detail.clone();
        moved.move_row(3, -1).unwrap();
        folder
            .apply(&Mutation::Reorder {
                watch: first.id.clone(),
                form: moved.reorder_form(),
            })
            .unwrap();
        assert_eq!(
            symbols(&folder.detail(&first.id)),
            ["NIFTY 50", "NIFTY BANK", "INFY", "SENSEX"]
        );
        folder
            .apply(&Mutation::Remove {
                watch: first.id.clone(),
                item: nifty.id.clone(),
                label: String::new(),
            })
            .unwrap();
        assert_eq!(
            symbols(&folder.detail(&first.id)),
            ["NIFTY BANK", "INFY", "SENSEX"]
        );
    }

    #[test]
    fn rows_are_put_in_groups_and_taken_out() {
        let folder = Folder::new("groups");
        let first = folder.catalog().summaries().next().unwrap().id.clone();
        let ids: Vec<_> = folder
            .detail(&first)
            .items()
            .map(|item| item.id.clone())
            .collect();
        let group = |row: usize, name: &str| Mutation::Group {
            watch: first.clone(),
            item: ids[row].clone(),
            name: name.into(),
            label: String::new(),
        };
        let shown = || -> Vec<(String, usize)> {
            let groups = folder.detail(&first).groups.into_iter();
            groups
                .map(|group| (group.name, group.items.len()))
                .collect()
        };
        folder.apply(&group(1, "Banks")).unwrap();
        folder.apply(&group(0, "banks")).unwrap();
        assert_eq!(shown(), [(String::new(), 1), ("Banks".into(), 2)]);

        // A new row joins the group of the row it is added at.
        let detail = folder.detail(&first);
        let add = detail
            .add(&first, Some(2), "NSE", "INFY", String::new())
            .unwrap();
        folder.apply(&add).unwrap();
        assert_eq!(shown(), [(String::new(), 1), ("Banks".into(), 3)]);
        // One that names no row joins none, even when every row has a group.
        folder.apply(&group(2, "Broad")).unwrap();
        let detail = folder.detail(&first);
        let add = detail
            .add(&first, None, "BSE", "INFY", String::new())
            .unwrap();
        folder.apply(&add).unwrap();
        assert_eq!(
            shown(),
            [(String::new(), 1), ("Banks".into(), 3), ("Broad".into(), 1)]
        );

        // Moving a row keeps each row in its group.
        let mut moved = folder.detail(&first);
        moved.move_row(1, 1).unwrap();
        let form = moved.reorder_form();
        let watch = first.clone();
        folder.apply(&Mutation::Reorder { watch, form }).unwrap();
        let detail = folder.detail(&first);
        assert_eq!(
            symbols(&detail),
            ["INFY", "NIFTY BANK", "NIFTY 50", "INFY", "SENSEX"]
        );

        folder.apply(&group(2, "")).unwrap();
        assert_eq!(shown(), [(String::new(), 2), ("Banks".into(), 3)]);
    }

    #[test]
    fn lists_are_made_renamed_and_deleted() {
        let folder = Folder::new("names");
        let first = folder.catalog().summaries().next().unwrap().id.clone();
        let made = folder
            .apply(&Mutation::Create {
                name: "Swing".into(),
                weight: 1,
            })
            .unwrap();
        let swing = WatchId::from(made["id"].as_str().unwrap());
        assert_eq!(
            folder.detail(&swing).groups.len(),
            1,
            "an empty list takes rows"
        );
        folder
            .apply(&Mutation::Rename {
                watch: swing.clone(),
                name: "Long term".into(),
            })
            .unwrap();
        let delete = Mutation::Delete {
            watch: first,
            name: String::new(),
        };
        folder.apply(&delete).unwrap();
        assert!(folder.apply(&delete).is_err(), "it is already gone");
        let names: Vec<String> = folder
            .catalog()
            .summaries()
            .map(|summary| summary.name.clone())
            .collect();
        assert_eq!(names, ["Long term"]);
    }

    #[test]
    fn a_contract_that_expired_keeps_its_row_without_a_token() {
        let folder = Folder::new("expired");
        let first = folder.catalog().summaries().next().unwrap().id.clone();
        let detail = folder.detail(&first);
        let old = detail
            .add(&first, Some(0), "NFO", "NIFTY26NOVFUT", String::new())
            .unwrap();
        folder.apply(&old).unwrap();
        let detail = folder.detail(&first);
        assert_eq!(detail.items().last().unwrap().instrument_token, 0);
    }

    #[test]
    fn a_damaged_file_is_reported_and_left_alone() {
        let folder = Folder::new("damaged");
        folder.catalog();
        fs::write(folder.file(), "{\"lists\":").unwrap();
        let create = Mutation::Create {
            name: "Swing".into(),
            weight: 1,
        };
        let err = folder.apply(&create).unwrap_err();
        assert!(err.contains("is damaged"), "{err}");
        assert_eq!(fs::read_to_string(folder.file()).unwrap(), "{\"lists\":");
    }

    #[test]
    fn two_writers_do_not_lose_each_others_lists() {
        let folder = Folder::new("writers");
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    folder
                        .apply(&Mutation::Create {
                            name: "x".into(),
                            weight: 1,
                        })
                        .unwrap();
                });
            }
        });
        assert_eq!(folder.catalog().summaries().count(), 9);
    }
}
