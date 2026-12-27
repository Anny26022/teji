use crate::{Call, Exchange, Product, Request, TejiClient, TransactionType};
use chrono::NaiveDateTime;
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};

/// Holding returned by GET /portfolio/holdings.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[non_exhaustive]
pub struct Holding {
    /// Trading symbol of the instrument.
    pub tradingsymbol: String,
    /// Exchange the instrument trades on.
    pub exchange: String,
    /// Numeric instrument token.
    pub instrument_token: u32,
    /// ISIN of the instrument.
    pub isin: String,
    /// Product type of the holding.
    pub product: String,
    /// Price reported for the holding.
    pub price: f64,
    /// Quantity of the holding in use.
    #[serde(deserialize_with = "whole_number")]
    pub used_quantity: i64,
    /// Quantity held.
    #[serde(deserialize_with = "whole_number")]
    pub quantity: i64,
    /// Quantity bought and pending settlement (T1).
    #[serde(deserialize_with = "whole_number")]
    pub t1_quantity: i64,
    /// Realised (settled) quantity.
    #[serde(deserialize_with = "whole_number")]
    pub realised_quantity: i64,
    /// Quantity authorised for sale.
    #[serde(deserialize_with = "whole_number")]
    pub authorised_quantity: i64,
    /// Date and time of the sale authorisation, if any.
    #[serde(default, with = "crate::time::optional_datetime")]
    pub authorised_date: Option<NaiveDateTime>,
    /// Quantity at the start of the day.
    #[serde(deserialize_with = "whole_number")]
    pub opening_quantity: i64,
    /// Quantity pledged as collateral.
    #[serde(deserialize_with = "whole_number")]
    pub collateral_quantity: i64,
    /// Type of collateral.
    pub collateral_type: String,
    /// Whether the holding has a discrepancy.
    pub discrepancy: bool,
    /// Average buy price.
    pub average_price: f64,
    /// Last traded price.
    pub last_price: f64,
    /// Previous close price.
    pub close_price: f64,
    /// Profit and loss.
    pub pnl: f64,
    /// Change in last price from the previous close.
    pub day_change: Option<f64>,
    /// Day change as a percentage, if the previous close is known.
    pub day_change_percentage: Option<f64>,
    /// MTF (margin trading facility) details, if any.
    pub mtf: Option<MtfHolding>,
}

/// `MtfHolding` returned by GET /portfolio/holdings.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[non_exhaustive]
pub struct MtfHolding {
    /// Quantity held under MTF.
    #[serde(deserialize_with = "whole_number")]
    pub quantity: i64,
    /// MTF quantity in use.
    #[serde(deserialize_with = "whole_number")]
    pub used_quantity: i64,
    /// Average price of the MTF holding.
    pub average_price: f64,
    /// Value of the MTF holding.
    pub value: f64,
    /// Initial margin for the MTF holding.
    pub initial_margin: f64,
}

/// `HoldingSummary` returned by GET /portfolio/holdings/summary.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[non_exhaustive]
pub struct HoldingSummary {
    /// Total profit and loss across holdings.
    pub total_pnl: f64,
    /// Total profit and loss as a percentage.
    pub total_pnl_percent: f64,
    /// Profit and loss for the day.
    pub today_pnl: f64,
    /// Profit and loss for the day as a percentage.
    pub today_pnl_percent: f64,
    /// Total invested amount.
    pub invested_amount: f64,
    /// Current value of all holdings.
    pub current_value: f64,
}

/// Position returned by GET /portfolio/positions.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[non_exhaustive]
pub struct Position {
    /// Trading symbol of the instrument.
    pub tradingsymbol: String,
    /// Exchange the instrument trades on.
    pub exchange: String,
    /// Numeric instrument token.
    pub instrument_token: u32,
    /// Product type of the position.
    pub product: String,
    /// Net quantity of the position.
    pub quantity: i64,
    /// Quantity carried over from the previous day.
    pub overnight_quantity: i64,
    /// Contract multiplier.
    pub multiplier: f64,
    /// Average buy price.
    pub average_price: f64,
    /// Previous close price.
    pub close_price: f64,
    /// Last traded price.
    pub last_price: f64,
    /// Value of the position.
    pub value: f64,
    /// Profit and loss.
    pub pnl: f64,
    /// Mark-to-market profit and loss. Dhan does not send it.
    pub m2m: Option<f64>,
    /// Unrealised profit and loss.
    pub unrealised: f64,
    /// Realised profit and loss.
    pub realised: f64,
    /// Total quantity bought.
    pub buy_quantity: i64,
    /// Average buy price.
    pub buy_price: f64,
    /// Total buy value.
    pub buy_value: f64,
    /// Mark-to-market profit and loss on buys.
    pub buy_m2m: f64,
    /// Total quantity sold.
    pub sell_quantity: i64,
    /// Average sell price.
    pub sell_price: f64,
    /// Total sell value.
    pub sell_value: f64,
    /// Mark-to-market profit and loss on sells.
    pub sell_m2m: f64,
    /// Quantity bought during the day.
    pub day_buy_quantity: i64,
    /// Average buy price for the day.
    pub day_buy_price: f64,
    /// Buy value for the day.
    pub day_buy_value: f64,
    /// Quantity sold during the day.
    pub day_sell_quantity: i64,
    /// Average sell price for the day.
    pub day_sell_price: f64,
    /// Sell value for the day.
    pub day_sell_value: f64,
}

/// Positions returned by GET /portfolio/positions.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[non_exhaustive]
pub struct Positions {
    /// Net positions.
    #[serde(default)]
    pub net: Vec<Position>,
    /// Day positions.
    #[serde(default)]
    pub day: Vec<Position>,
}

/// `PositionType` sent to the portfolio endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[non_exhaustive]
#[serde(rename_all = "lowercase")]
pub enum PositionType {
    /// Wire value `day`.
    Day,
    /// Wire value `overnight`.
    Overnight,
}

impl std::fmt::Display for PositionType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Day => "day",
            Self::Overnight => "overnight",
        })
    }
}

/// Parameters for PUT /portfolio/positions.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ConvertPositionParams {
    /// Exchange of the position.
    pub exchange: Exchange,
    /// Trading symbol of the instrument.
    pub tradingsymbol: String,
    /// Current product of the position.
    pub old_product: Product,
    /// Product to convert the position to.
    pub new_product: Product,
    /// Position type (day or overnight).
    pub position_type: PositionType,
    /// Transaction type (buy or sell).
    pub transaction_type: TransactionType,
    /// Quantity to convert.
    pub quantity: i64,
}

impl ConvertPositionParams {
    /// Creates parameters for converting a position.
    pub fn new(
        exchange: Exchange,
        tradingsymbol: impl Into<String>,
        old_product: Product,
        new_product: Product,
        position_type: PositionType,
        transaction_type: TransactionType,
        quantity: i64,
    ) -> Self {
        Self {
            exchange,
            tradingsymbol: tradingsymbol.into(),
            old_product,
            new_product,
            position_type,
            transaction_type,
            quantity,
        }
    }
}

impl TejiClient {
    /// `GET /portfolio/holdings`.
    pub fn holdings(&self) -> Call<Vec<Holding>> {
        Call::new(self.clone(), Request::get("/portfolio/holdings"))
    }
    /// `GET /portfolio/holdings/summary`.
    pub fn holdings_summary(&self) -> Call<HoldingSummary> {
        Call::new(self.clone(), Request::get("/portfolio/holdings/summary"))
    }
    /// `GET /portfolio/positions`.
    pub fn positions(&self) -> Call<Positions> {
        Call::new(self.clone(), Request::get("/portfolio/positions"))
    }
    /// `PUT /portfolio/positions`.
    pub fn convert_position(&self, params: ConvertPositionParams) -> Call<bool> {
        let form: Vec<(String, String)> = vec![
            ("exchange".into(), params.exchange.to_string()),
            ("tradingsymbol".into(), params.tradingsymbol),
            ("old_product".into(), params.old_product.to_string()),
            ("new_product".into(), params.new_product.to_string()),
            ("position_type".into(), params.position_type.to_string()),
            (
                "transaction_type".into(),
                params.transaction_type.to_string(),
            ),
            ("quantity".into(), params.quantity.to_string()),
        ];
        Call::with_decoder(
            self.clone(),
            Request::put("/portfolio/positions").form(form),
            crate::call::success_bool,
        )
    }
}

/// Decodes an integer that some backends send as a whole float, such as `-0.0`.
fn whole_number<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<i64, D::Error> {
    let number = serde_json::Number::deserialize(deserializer)?;
    if let Some(value) = number.as_i64() {
        return Ok(value);
    }
    match number.as_f64() {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the value is whole and within the exact f64 integer range"
        )]
        Some(value) if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 => {
            Ok(value as i64)
        }
        _ => Err(D::Error::custom(format!(
            "expected a whole number, got {number}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use httpmock::{
        Method::{GET, PUT},
        MockServer,
    };
    use serde_json::{Value, json};

    const HOLDINGS: &str = include_str!("../mock_responses/holdings.json");
    const SUMMARY: &str = include_str!("../mock_responses/holdings_summary.json");
    const POSITIONS: &str = include_str!("../mock_responses/positions.json");
    const CONVERT: &str = include_str!("../mock_responses/convert_position.json");

    fn data(fixture: &str) -> Value {
        serde_json::from_str::<Value>(fixture).unwrap()["data"].clone()
    }

    fn client(server: &MockServer) -> TejiClient {
        TejiClient::builder("test-api-key")
            .base_url(server.base_url())
            .build()
            .unwrap()
    }

    #[test]
    fn fixtures_decode_literal_values() {
        let holdings: Vec<Holding> = serde_json::from_value(data(HOLDINGS)).unwrap();
        assert_eq!(holdings.len(), 2);
        assert_eq!(holdings[0].tradingsymbol, "AARON");
        assert_eq!(holdings[0].instrument_token, 263_681);
        assert_eq!(holdings[0].last_price.to_bits(), f64::to_bits(352.95));
        assert_eq!(
            holdings[0].authorised_date,
            Some(
                NaiveDate::from_ymd_opt(2025, 1, 17)
                    .unwrap()
                    .and_hms_opt(0, 0, 0)
                    .unwrap()
            )
        );
        let mtf = holdings[0].mtf.as_ref().unwrap();
        assert_eq!(mtf.quantity, 1000);
        assert_eq!(mtf.value.to_bits(), f64::to_bits(100_000.0));
        assert_eq!(mtf.average_price.to_bits(), f64::to_bits(100.0));
        let summary: HoldingSummary = serde_json::from_value(data(SUMMARY)).unwrap();
        assert_eq!(
            summary.invested_amount.to_bits(),
            f64::to_bits(41_044.404_05)
        );
        assert_eq!(
            summary.current_value.to_bits(),
            f64::to_bits(47_842.640_000_000_01)
        );
        let positions: Positions = serde_json::from_value(data(POSITIONS)).unwrap();
        assert_eq!(positions.net[0].tradingsymbol, "LEADMINI17DECFUT");
        assert_eq!(positions.net[0].quantity, 1);
        assert_eq!(
            positions.net[0].buy_value.to_bits(),
            f64::to_bits(161_050.0)
        );
        assert_eq!(positions.day[0].instrument_token, 53_505_799);
    }

    #[test]
    fn required_numbers_fail_and_optional_fields_accept_absence() {
        let mut holding = data(HOLDINGS)[0].clone();
        holding.as_object_mut().unwrap().remove("price");
        assert!(serde_json::from_value::<Holding>(holding).is_err());
        let mut summary = data(SUMMARY);
        summary.as_object_mut().unwrap().remove("current_value");
        assert!(serde_json::from_value::<HoldingSummary>(summary).is_err());
        for empty in [Value::Null, json!("")] {
            let mut holding = data(HOLDINGS)[0].clone();
            holding["authorised_date"] = empty;
            holding.as_object_mut().unwrap().remove("mtf");
            holding["product"] = json!("FUTURE_PRODUCT");
            let holding: Holding = serde_json::from_value(holding).unwrap();
            assert!(holding.authorised_date.is_none());
            assert!(holding.mtf.is_none());
            assert_eq!(holding.product, "FUTURE_PRODUCT");
        }
    }

    #[test]
    fn holding_quantities_accept_whole_floats_and_reject_fractions() {
        let mut holding = data(HOLDINGS)[0].clone();
        holding["used_quantity"] = json!(-0.0);
        holding["quantity"] = json!(2.0);
        holding["mtf"]["used_quantity"] = json!(-0.0);
        let holding: Holding = serde_json::from_value(holding).unwrap();
        assert_eq!(holding.used_quantity, 0);
        assert_eq!(holding.quantity, 2);
        assert_eq!(holding.mtf.unwrap().used_quantity, 0);
        let mut holding = data(HOLDINGS)[0].clone();
        holding["quantity"] = json!(1.5);
        assert!(serde_json::from_value::<Holding>(holding).is_err());
    }

    #[test]
    fn input_enums_match_wire_values() {
        for (value, wire) in [
            (PositionType::Day, "day"),
            (PositionType::Overnight, "overnight"),
        ] {
            assert_eq!(serde_json::to_value(value).unwrap(), json!(wire));
            assert_eq!(value.to_string(), wire);
        }
        assert!(serde_json::from_value::<PositionType>(json!("invalid")).is_err());
    }

    #[tokio::test]
    async fn holdings_checks_route_and_decodes() {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(|when, then| {
                when.method(GET).path("/portfolio/holdings");
                then.status(200)
                    .header("content-type", "application/json")
                    .body(HOLDINGS);
            })
            .await;
        let result = client(&server).holdings().await.unwrap();
        assert_eq!(result[0].tradingsymbol, "AARON");
        mock.assert_calls_async(1).await;
    }

    #[tokio::test]
    async fn holdings_summary_checks_route_and_decodes() {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(|when, then| {
                when.method(GET).path("/portfolio/holdings/summary");
                then.status(200)
                    .header("content-type", "application/json")
                    .body(SUMMARY);
            })
            .await;
        let result = client(&server).holdings_summary().await.unwrap();
        assert_eq!(
            result.invested_amount.to_bits(),
            f64::to_bits(41_044.404_05)
        );
        mock.assert_calls_async(1).await;
    }

    #[tokio::test]
    async fn positions_checks_route_and_decodes() {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(|when, then| {
                when.method(GET).path("/portfolio/positions");
                then.status(200)
                    .header("content-type", "application/json")
                    .body(POSITIONS);
            })
            .await;
        let result = client(&server).positions().await.unwrap();
        assert_eq!(result.net[0].quantity, 1);
        mock.assert_calls_async(1).await;
    }

    #[tokio::test]
    async fn convert_position_checks_form_and_success() {
        let server = MockServer::start_async().await;
        let mock = server.mock_async(|when, then| {
            when.method(PUT).path("/portfolio/positions")
                .body("exchange=NSE&tradingsymbol=INFY&old_product=MIS&new_product=CNC&position_type=day&transaction_type=BUY&quantity=1");
            then.status(200).header("content-type", "application/json").body(CONVERT);
        }).await;
        let params = ConvertPositionParams::new(
            Exchange::Nse,
            "INFY",
            Product::Mis,
            Product::Cnc,
            PositionType::Day,
            TransactionType::Buy,
            1,
        );
        assert!(client(&server).convert_position(params).await.unwrap());
        mock.assert_calls_async(1).await;
    }
}
