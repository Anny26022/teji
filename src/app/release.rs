//! Finds out whether a newer teji has been released.

use anyhow::{Context, Result};
use reqwest::header::LOCATION;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::future::Future;
use std::path::Path;
use std::time::Duration;

/// The installers read the same variable. Tests set it, so that they never call GitHub.
const RELEASES_ENV: &str = "TEJI_RELEASES";
const RELEASES: &str = "https://github.com/Anny26022/teji/releases";
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);
const CHECK_EVERY_SECS: u64 = 24 * 60 * 60;

/// A release such as 0.1.2, ordered by its numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Version([u64; 3]);

impl Version {
    /// Reads `0.1.2` or `v0.1.2`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let numbers: Option<Vec<u64>> = text
            .strip_prefix('v')
            .unwrap_or(text)
            .split('.')
            .map(|part| part.parse().ok())
            .collect();
        Some(Self(numbers?.try_into().ok()?))
    }

    #[must_use]
    pub fn is_newer_than_this(self) -> bool {
        Self::parse(env!("CARGO_PKG_VERSION")).is_some_and(|installed| self > installed)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

/// Finds the latest release.
///
/// # Errors
/// Returns an error when GitHub cannot be reached or names no release.
pub async fn latest() -> Result<Version> {
    let releases = std::env::var(RELEASES_ENV).unwrap_or_else(|_| RELEASES.to_owned());
    // GitHub sends /releases/latest on to /releases/tag/<tag>, as install.sh relies on.
    let reply = super::http::client_builder(LOOKUP_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .get(format!("{releases}/latest"))
        .send()
        .await
        .context("could not reach GitHub")?;
    reply
        .headers()
        .get(LOCATION)
        .and_then(|location| location.to_str().ok()?.rsplit_once("/tag/"))
        .and_then(|(_, tag)| Version::parse(tag))
        .context("GitHub named no release")
}

#[derive(Serialize, Deserialize)]
struct Lookup {
    checked_at: u64,
    latest: Version,
}

/// The latest release if it is newer than this one, asking GitHub once a day at most.
pub async fn newer() -> Option<Version> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let path = crate::instruments::cache_path()?.with_file_name("release.json");
    remembered(&path, now, latest)
        .await
        .filter(|latest| latest.is_newer_than_this())
}

/// The latest release from the last day's lookup, or a new one. Without a
/// connection, an older lookup still counts.
async fn remembered<F: Future<Output = Result<Version>>>(
    path: &Path,
    now: u64,
    look: impl FnOnce() -> F,
) -> Option<Version> {
    let known = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Lookup>(&bytes).ok());
    if let Some(known) = &known
        && now
            .checked_sub(known.checked_at)
            .is_some_and(|age| age < CHECK_EVERY_SECS)
    {
        return Some(known.latest);
    }
    let Ok(latest) = look().await else {
        return known.map(|known| known.latest);
    };
    let lookup = Lookup {
        checked_at: now,
        latest,
    };
    // Without the file, the next start asks again.
    let _ = crate::util::save_json_atomic(path, &lookup);
    Some(latest)
}

#[cfg(test)]
mod tests {
    use super::{CHECK_EVERY_SECS, Version, remembered};

    #[test]
    fn versions_are_read_and_ordered_by_their_numbers() {
        let read = |text| Version::parse(text).unwrap();
        assert!(read("v0.2.0") < read("0.10.0"));
        assert!(read("0.10.0") < read("1.0.0"));
        assert_eq!(read("v0.1.2").to_string(), "0.1.2");
        for wrong in ["", "v", "1.2", "1.2.3.4", "1.2.x", "1.2.3-rc1"] {
            assert_eq!(Version::parse(wrong), None, "{wrong:?}");
        }
        assert!(read("9999.0.0").is_newer_than_this());
        assert!(!read(env!("CARGO_PKG_VERSION")).is_newer_than_this());
    }

    #[tokio::test]
    async fn github_is_asked_once_a_day_and_a_failure_keeps_the_last_answer() {
        let folder = std::env::temp_dir().join(format!("teji-release-{}", std::process::id()));
        let path = folder.join("release.json");
        let (old, new) = (Version([0, 2, 0]), Version([0, 3, 0]));
        let offline = || async { anyhow::bail!("offline") };
        let start = 10 * CHECK_EVERY_SECS;
        let day_later = start + CHECK_EVERY_SECS;

        assert_eq!(remembered(&path, start, offline).await, None);
        assert_eq!(
            remembered(&path, start, || async { Ok(old) }).await,
            Some(old)
        );
        let same_day = remembered(&path, day_later - 1, || async { Ok(new) }).await;
        assert_eq!(same_day, Some(old), "no second lookup");
        assert_eq!(remembered(&path, day_later, offline).await, Some(old));
        assert_eq!(
            remembered(&path, day_later, || async { Ok(new) }).await,
            Some(new)
        );
        let clock_set_back = remembered(&path, start, || async { Ok(old) }).await;
        assert_eq!(
            clock_set_back,
            Some(old),
            "a lookup from the future is not trusted"
        );

        std::fs::remove_dir_all(folder).unwrap();
    }
}
