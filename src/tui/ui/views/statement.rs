use super::book_state::{BookState, book_state};
use super::table::{TableRows, right, right_styled, selectable_table, symbol_cell, symbol_cells};
use crate::tui::app::App;
use crate::tui::format;
use crate::tui::statement::{Section, State};
use crate::tui::ui;
use crate::tui::ui::columns::{
    self, FitCol, col, fit_constraints, fit_header, fit_row, table_budget,
};
use crate::tui::ui::pane::PaneHits;
use crate::tui::workspace::PaneId;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Row, Table};
use serde_json::Value;

const TEXT_MIN: u16 = 12;
const TEXT_MAX: u16 = 48;

const TRADE_COLS: [FitCol; 8] = [
    col(16, 5),       // TIME
    col(4, 1),        // SIDE
    col(TEXT_MIN, 0), // SYMBOL
    col(5, 7),        // PROD
    col(8, 2),        // QTY
    col(11, 3),       // PRICE
    col(14, 6),       // VALUE
    col(10, 4),       // CHARGES
];
const TRADE_LABELS: [(&str, bool); 8] = [
    ("TIME", false),
    ("SIDE", false),
    ("SYMBOL", false),
    ("PROD", false),
    ("QTY", true),
    ("PRICE", true),
    ("VALUE", true),
    ("CHARGES", true),
];

const SUPER_COLS: [FitCol; 10] = [
    col(16, 8),       // TIME
    col(4, 1),        // SIDE
    col(TEXT_MIN, 0), // SYMBOL
    col(7, 3),        // QTY
    col(10, 2),       // ENTRY
    col(10, 4),       // TARGET
    col(10, 5),       // STOP
    col(7, 9),        // TRAIL
    col(16, 6),       // STATUS
    col(24, 7),       // EXITS
];
const SUPER_LABELS: [(&str, bool); 10] = [
    ("TIME", false),
    ("SIDE", false),
    ("SYMBOL", false),
    ("QTY", true),
    ("ENTRY", true),
    ("TARGET", true),
    ("STOP", true),
    ("TRAIL", true),
    ("STATUS", false),
    ("TARGET / STOP", false),
];

const US_SHARE_COLS: [FitCol; 6] = [
    col(TEXT_MIN, 0), // STOCK
    col(10, 1),       // QTY
    col(11, 5),       // AVG
    col(11, 3),       // LTP
    col(13, 4),       // VALUE
    col(12, 2),       // GAIN
];
const US_SHARE_LABELS: [(&str, bool); 6] = [
    ("STOCK", false),
    ("QTY", true),
    ("AVG", true),
    ("LTP", true),
    ("VALUE", true),
    ("GAIN", true),
];

const US_ORDER_COLS: [FitCol; 7] = [
    col(16, 6),       // TIME
    col(4, 1),        // SIDE
    col(TEXT_MIN, 0), // STOCK
    col(16, 5),       // TYPE
    col(11, 2),       // SIZE
    col(11, 3),       // PRICE
    col(12, 4),       // STATUS
];
const US_ORDER_LABELS: [(&str, bool); 7] = [
    ("TIME", false),
    ("SIDE", false),
    ("STOCK", false),
    ("TYPE", false),
    ("SIZE", true),
    ("PRICE", true),
    ("STATUS", false),
];

const NEWS_COLS: [FitCol; 4] = [
    col(16, 3),       // TIME
    col(12, 1),       // SYMBOL
    col(TEXT_MIN, 0), // HEADLINE
    col(9, 2),        // SENTIMENT
];
const NEWS_LABELS: [(&str, bool); 4] = [
    ("TIME", false),
    ("SYMBOL", false),
    ("HEADLINE", false),
    ("SENTIMENT", false),
];

const LEDGER_COLS: [FitCol; 6] = [
    col(10, 1),       // DATE
    col(TEXT_MIN, 0), // DESCRIPTION
    col(16, 5),       // TYPE
    col(14, 3),       // DEBIT
    col(14, 4),       // CREDIT
    col(15, 2),       // BALANCE
];
const LEDGER_LABELS: [(&str, bool); 6] = [
    ("DATE", false),
    ("DESCRIPTION", false),
    ("TYPE", false),
    ("DEBIT", true),
    ("CREDIT", true),
    ("BALANCE", true),
];

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("–")
}

/// Dhan writes a debit or a credit that there was not as zero.
fn money(row: &Value, key: &str) -> Cell<'static> {
    match row[key].as_f64() {
        Some(amount) if amount != 0.0 => right(format::price(amount)),
        _ => right_styled("–", format::dim()),
    }
}

fn dollars(row: &Value, key: &str) -> Cell<'static> {
    match row[key].as_f64() {
        Some(amount) if amount != 0.0 => right(format::usd(amount)),
        _ => right_styled("–", format::dim()),
    }
}

fn us_share_row(row: &Value, fit: &columns::ColumnFit) -> Row<'static> {
    let gain = row["gainValue"].as_f64().unwrap_or_default();
    let color = if gain < 0.0 {
        format::down()
    } else {
        format::up()
    };
    fit_row(
        fit,
        &[
            &|| Cell::from(us_name(row)),
            &|| right(row["quantity"].to_string()),
            &|| dollars(row, "avgCostPrice"),
            &|| dollars(row, "ltp"),
            &|| dollars(row, "currentValue"),
            &|| right_styled(format::usd(gain), Style::default().fg(color)),
        ],
    )
}

fn us_name(row: &Value) -> String {
    format!(
        "{} {}",
        text(row, "tradingSymbol"),
        text(row, "displayName")
    )
}

fn us_order_row(row: &Value, fit: &columns::ColumnFit) -> Row<'static> {
    fit_row(
        fit,
        &[
            &|| Cell::from(text(row, "createTime").chars().take(16).collect::<String>()),
            &|| side_cell(text(row, "transactionType")),
            &|| Cell::from(us_name(row)),
            &|| {
                Cell::from(Span::styled(
                    text(row, "orderType").to_owned(),
                    format::dim(),
                ))
            },
            &|| {
                if row["orderType"] == "AMOUNT" {
                    dollars(row, "amount")
                } else {
                    right(row["quantity"].to_string())
                }
            },
            &|| dollars(row, "price"),
            &|| Cell::from(text(row, "orderStatus").to_owned()),
        ],
    )
}

fn side_cell(side: &str) -> Cell<'static> {
    let style = if side == "BUY" {
        format::up()
    } else {
        format::down()
    };
    Cell::from(Span::styled(side.to_owned(), style))
}

fn super_row(row: &Value, fit: &columns::ColumnFit, symbol_width: u16) -> Row<'static> {
    let leg = |name: &str| text(&row[name], "status").to_lowercase();
    fit_row(
        fit,
        &[
            &|| {
                Cell::from(
                    text(row, "order_timestamp")
                        .chars()
                        .take(16)
                        .collect::<String>(),
                )
            },
            &|| side_cell(text(row, "transaction_type")),
            &|| {
                symbol_cell(
                    text(row, "exchange"),
                    text(row, "tradingsymbol"),
                    symbol_width,
                )
            },
            &|| right(row["quantity"].to_string()),
            &|| money(row, "price"),
            &|| money(&row["target"], "price"),
            &|| money(&row["stoploss"], "price"),
            &|| {
                if row["trailing_jump"].as_f64() == Some(0.0) {
                    right("–".to_owned())
                } else {
                    money(row, "trailing_jump")
                }
            },
            &|| Cell::from(text(row, "status").to_owned()),
            &|| {
                Cell::from(Span::styled(
                    format!("{} / {}", leg("target"), leg("stoploss")),
                    format::dim(),
                ))
            },
        ],
    )
}

fn news_row(row: &Value, fit: &columns::ColumnFit) -> Row<'static> {
    let sentiment = text(row, "sentiment");
    let style = match sentiment.to_ascii_lowercase().as_str() {
        "positive" => Style::default().fg(format::up()),
        "negative" => Style::default().fg(format::down()),
        _ => format::dim(),
    };
    fit_row(
        fit,
        &[
            &|| {
                Cell::from(
                    text(row, "published_at")
                        .chars()
                        .take(16)
                        .collect::<String>(),
                )
            },
            &|| Cell::from(text(row, "tradingsymbol").to_owned()),
            &|| Cell::from(text(row, "title").to_owned()),
            &|| Cell::from(Span::styled(sentiment.to_owned(), style)),
        ],
    )
}

fn trade_row(row: &Value, fit: &columns::ColumnFit, symbol_width: u16) -> Row<'static> {
    fit_row(
        fit,
        &[
            &|| Cell::from(text(row, "time").chars().take(16).collect::<String>()),
            &|| side_cell(text(row, "transaction_type")),
            &|| {
                symbol_cell(
                    text(row, "exchange"),
                    text(row, "tradingsymbol"),
                    symbol_width,
                )
            },
            &|| Cell::from(Span::styled(text(row, "product").to_owned(), format::dim())),
            &|| right(row["quantity"].to_string()),
            &|| money(row, "price"),
            &|| money(row, "value"),
            &|| money(row, "charges"),
        ],
    )
}

fn ledger_row(row: &Value, fit: &columns::ColumnFit) -> Row<'static> {
    fit_row(
        fit,
        &[
            &|| Cell::from(text(row, "date").to_owned()),
            &|| Cell::from(text(row, "description").to_owned()),
            &|| Cell::from(Span::styled(text(row, "type").to_owned(), format::dim())),
            &|| money(row, "debit"),
            &|| money(row, "credit"),
            &|| right(row["balance"].as_f64().map_or("–".into(), format::price)),
        ],
    )
}

/// The section names and the period, over the top border of the panel.
fn draw_tabs(frame: &mut Frame, area: Rect, state: &State, hits: &PaneHits<'_>) {
    let line = Rect {
        x: area.x + 1,
        width: area.width.saturating_sub(2),
        height: 1,
        ..area
    };
    let mut x = line.x;
    for section in Section::ALL {
        let label = format!(" {} ", section.title());
        let width = u16::try_from(label.len())
            .unwrap_or(u16::MAX)
            .min(line.right().saturating_sub(x));
        let rect = Rect { x, width, ..line };
        hits.push(rect, ui::HitAction::StatementSection(section));
        x += width;
        let style = if section == state.section {
            format::bold().fg(format::accent())
        } else {
            format::dim()
        };
        frame.render_widget(Span::styled(label, style), rect);
    }
    if matches!(state.section, Section::Trades | Section::Ledger) {
        let period = format!(" last {} days ", state.days());
        let width = u16::try_from(period.len()).unwrap_or(u16::MAX);
        if x + width <= line.right() {
            let rect = Rect {
                x: line.right() - width,
                width,
                ..line
            };
            frame.render_widget(Span::styled(period, format::dim()), rect);
        }
    }
}

/// What the rows add up to, for the bottom border.
fn summary(section: Section, rows: &[Value], privacy: bool) -> String {
    let total = |key: &str, side: Option<&str>| -> f64 {
        rows.iter()
            .filter(|row| side.is_none_or(|side| row["transaction_type"] == side))
            .filter_map(|row| row[key].as_f64())
            .sum()
    };
    let count = rows.len();
    match section {
        _ if privacy => format!(" {count} in all "),
        Section::Trades => format!(
            " {count} in all · bought {} · sold {} · charges {} ",
            format::inr(total("value", Some("BUY"))),
            format::inr(total("value", Some("SELL"))),
            format::inr(total("charges", None)),
        ),
        Section::UsHoldings => format!(
            " {count} in all · value {} · gain {} ",
            format::usd(total("currentValue", None)),
            format::usd(total("gainValue", None)),
        ),
        _ => format!(" {count} in all "),
    }
}

pub fn draw_statement_leaf(frame: &mut Frame, area: Rect, app: &App, pane: PaneId, focused: bool) {
    let hits = PaneHits::new(&app.hit, pane);
    let state = &app.statement;
    draw_rows(frame, area, app, pane, focused, &hits);
    draw_tabs(frame, area, state, &hits);
}

fn draw_rows(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    pane: PaneId,
    focused: bool,
    hits: &PaneHits<'_>,
) {
    let state = &app.statement;
    let section = state.section;
    let report = state.report();
    let rows = match (report.rows.as_deref(), report.error.as_deref()) {
        (Some([]), _) => {
            let empty = match section {
                Section::Trades => "No trades in this period",
                Section::Ledger => "No ledger entries in this period",
                Section::Supers => "No super orders",
                Section::News => "No news",
                Section::UsHoldings => "No US shares",
                Section::UsOrders => "No US orders today",
            };
            book_state(
                frame,
                area,
                section.title(),
                BookState::Empty(empty),
                focused,
            );
            return;
        }
        (Some(rows), _) => rows,
        (None, Some(error)) => {
            book_state(
                frame,
                area,
                section.title(),
                BookState::Failed(error),
                focused,
            );
            return;
        }
        (None, None) => {
            book_state(
                frame,
                area,
                section.title(),
                BookState::Empty("Loading…"),
                focused,
            );
            return;
        }
    };
    // The last list has the columns that privacy mode masks.
    let (cols, labels, grow, account): (&[FitCol], &[(&str, bool)], _, &[usize]) = match section {
        Section::Trades => (&TRADE_COLS, &TRADE_LABELS, 2, &[4, 6, 7]),
        Section::Ledger => (&LEDGER_COLS, &LEDGER_LABELS, 1, &[3, 4, 5]),
        Section::Supers => (&SUPER_COLS, &SUPER_LABELS, 2, &[3]),
        Section::News => (&NEWS_COLS, &NEWS_LABELS, 2, &[]),
        Section::UsHoldings => (&US_SHARE_COLS, &US_SHARE_LABELS, 0, &[1, 2, 4, 5]),
        Section::UsOrders => (&US_ORDER_COLS, &US_ORDER_LABELS, 2, &[4]),
    };
    let cols = &mut cols.to_vec();
    columns::mask_account(cols, app.privacy, account);
    let widest = columns::widest(rows.iter().map(|row| match section {
        Section::Trades | Section::Supers => {
            symbol_cells(text(row, "exchange"), text(row, "tradingsymbol"))
        }
        Section::Ledger => format::display_width(text(row, "description")),
        Section::News => format::display_width(text(row, "title")),
        Section::UsHoldings | Section::UsOrders => format::display_width(&us_name(row)),
    }));
    let fit = columns::fit_columns(table_budget(area.width), 1, cols);
    // A headline says little when it is cut.
    let text_max = if section == Section::News {
        u16::MAX
    } else {
        TEXT_MAX
    };
    let layout = columns::spread(&fit, cols, &[columns::text(grow, widest, text_max)]);
    let table_rows = rows.iter().map(|row| match section {
        Section::Trades => trade_row(row, &fit, layout.width(grow)),
        Section::Ledger => ledger_row(row, &fit),
        Section::Supers => super_row(row, &fit, layout.width(grow)),
        Section::News => news_row(row, &fit),
        Section::UsHoldings => us_share_row(row, &fit),
        Section::UsOrders => us_order_row(row, &fit),
    });
    let table = Table::new(table_rows, fit_constraints(&fit, &layout))
        .header(fit_header(&fit, labels))
        .column_spacing(layout.spacing)
        .block(
            ui::focus_panel(section.title(), focused).title_bottom(Line::styled(
                summary(section, rows, app.privacy),
                format::dim().not_bold(),
            )),
        );
    selectable_table(
        frame,
        area,
        table,
        &layout,
        TableRows {
            selected: Some(app.pane_row(pane)),
            count: rows.len(),
            viewport: Some(app.statement_pane.viewport()),
        },
        hits,
    );
}
