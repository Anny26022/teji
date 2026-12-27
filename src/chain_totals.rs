//! What the open interest of a whole expiry adds up to. teji works these out; Dhan
//! does not give them.

use serde::Deserialize;

/// Open interest of one option.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
pub struct Interest {
    #[serde(default)]
    pub strike: Option<f64>,
    #[serde(default)]
    pub call: bool,
    #[serde(default)]
    pub oi: Option<f64>,
    /// At yesterday's close.
    #[serde(default)]
    pub previous_oi: Option<f64>,
}

impl Interest {
    #[must_use]
    pub fn day_change(&self) -> Option<f64> {
        Some(self.oi? - self.previous_oi?)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Totals {
    /// Open puts for each open call.
    pub pcr: Option<f64>,
    /// The strike at which all the options together would pay their holders least.
    pub max_pain: Option<f64>,
    /// The strikes with the most open calls and the most open puts.
    pub most_calls: Option<f64>,
    pub most_puts: Option<f64>,
    /// The largest open interest of one option.
    pub largest: f64,
}

#[must_use]
pub fn totals(all: &[Interest]) -> Totals {
    let open: Vec<(f64, bool, f64)> = all
        .iter()
        .filter_map(|leg| Some((leg.strike?, leg.call, leg.oi.filter(|oi| *oi > 0.0)?)))
        .collect();
    let sum = |call: bool| -> f64 {
        open.iter()
            .filter(|leg| leg.1 == call)
            .map(|leg| leg.2)
            .sum()
    };
    let most = |call: bool| {
        open.iter()
            .filter(|leg| leg.1 == call)
            .max_by(|one, other| one.2.total_cmp(&other.2))
            .map(|leg| leg.0)
    };
    let paid = |at: f64| -> f64 {
        open.iter()
            .map(|(strike, call, oi)| {
                let worth = if *call { at - strike } else { strike - at };
                worth.max(0.0) * oi
            })
            .sum()
    };
    let (calls, puts) = (sum(true), sum(false));
    Totals {
        pcr: (calls > 0.0).then(|| puts / calls),
        max_pain: open
            .iter()
            .map(|leg| (leg.0, paid(leg.0)))
            .min_by(|one, other| one.1.total_cmp(&other.1).then(one.0.total_cmp(&other.0)))
            .map(|(strike, _)| strike),
        most_calls: most(true),
        most_puts: most(false),
        largest: open.iter().map(|leg| leg.2).fold(0.0, f64::max),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_pain_is_where_the_options_pay_least() {
        let leg = |strike, call, oi| Interest {
            strike: Some(strike),
            call,
            oi: Some(oi),
            previous_oi: Some(1.0),
        };
        let all = [
            leg(100.0, true, 10.0),
            leg(110.0, true, 50.0),
            leg(120.0, true, 40.0),
            leg(100.0, false, 60.0),
            leg(110.0, false, 30.0),
            leg(120.0, false, 10.0),
        ];
        let totals = totals(&all);
        // At 100 the puts pay 500, at 110 it is 100 + 100, at 120 it is 700.
        assert_eq!(totals.max_pain, Some(110.0));
        assert_eq!(totals.pcr, Some(1.0));
        assert_eq!(
            (totals.most_calls, totals.most_puts),
            (Some(110.0), Some(100.0))
        );
        assert_eq!(totals.largest, 60.0);
        assert_eq!(all[0].day_change(), Some(9.0));
        assert_eq!(super::totals(&[]), Totals::default());
    }
}
