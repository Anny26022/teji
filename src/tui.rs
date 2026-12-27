pub(crate) mod alerts;
mod app;
mod candles;
mod company;
pub(crate) mod data;
mod deep_depth;
#[cfg(test)]
mod dhan_tests;
mod event;
mod form;
pub(crate) mod format;
mod greeks;
mod indicators;
mod instruments;
mod login;
mod marketwatch;
mod notes;
mod palette;
mod pane_state;
mod price_trail;
pub(crate) mod replay;
mod settings;
mod split;
mod statement;
mod subscriptions;
mod ticket;
pub(crate) mod ticks;
mod ui;
mod us_ticket;
mod workspace;

use crate::app::runtime::Runtime;
use crate::cli::TuiArgs;
use crate::on_fill::OnFill;
use crate::tui::app::{App, ToastLevel};
use crate::tui::event::{AppEvent, SessionChange};
use crate::tui::login::LoginReason;
use crate::tui::marketwatch::{WatchId, WatchItem};
use crate::tui::notes::Pad;
use crate::util::tui_tokens;
use anyhow::{Context, Result};
use crossterm::cursor::MoveTo;
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
};
use crossterm::execute;
use crossterm::terminal::{
    Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use std::io::{self, IsTerminal, Write};
use teji_client::TejiClient;
use tokio::sync::mpsc;

enum SessionExit {
    Quit,
    Relogin,
    Logout,
    SignedOut,
    Restart,
}

/// # Errors
/// Returns an error if login, client setup, terminal setup, or the session fails.
pub async fn run(rt: &Runtime, args: TuiArgs) -> Result<()> {
    if let Some(reason) = startup_login_reason(rt) {
        login::run_login(rt, reason).await?;
    }

    let mut results = Vec::new();
    loop {
        let exit = run_session(rt, &args, &mut results).await?;
        match exit {
            SessionExit::Quit => return Ok(()),
            SessionExit::Relogin => {
                login::run_login(rt, LoginReason::Expired).await?;
            }
            SessionExit::Logout => {
                eprintln!("teji: {}", crate::app::logout::end_session(rt)?.detail());
                return Ok(());
            }
            SessionExit::SignedOut => login::run_login(rt, LoginReason::SignedOut).await?,
            SessionExit::Restart => {}
        }
    }
}

/// `results` holds what became of the last changes of one session. The next
/// one shows them again, because its screen covers what was printed.
async fn run_session(
    rt: &Runtime,
    args: &TuiArgs,
    results: &mut Vec<(ToastLevel, String)>,
) -> Result<SessionExit> {
    let client = rt.client()?;

    let settings = settings::load();
    settings::set_theme(settings.theme());

    let tokens = tui_tokens(args.clone());
    let (watch, ephemeral) = if tokens.is_empty() {
        let user_id = rt.resolve_credentials()?.user_id.unwrap_or_default();
        let active = settings.selected_watch(&user_id).map(WatchId::from);
        (
            marketwatch::State::remote(Some(client.clone()), user_id, active),
            false,
        )
    } else {
        let rows = tokens.into_iter().map(WatchItem::from_token).collect();
        (marketwatch::State::ephemeral(rows), true)
    };

    let notes = if ephemeral {
        Pad::default()
    } else {
        notes::load()
    };

    let (events_tx, mut events_rx) = mpsc::channel::<AppEvent>(1024);

    let mut app = App::new(
        client.clone(),
        events_tx.clone(),
        watch,
        notes,
        ephemeral,
        &settings,
    );

    for (level, text) in results.drain(..) {
        app.toast(level, text);
    }

    let ticker_url = if rt.practice {
        None
    } else {
        let url = rt.resolve_credentials()?;
        Some(url::Url::parse(url.ticker_url()?).context("invalid ticker URL")?)
    };
    let in_use = rt.resolve_credentials()?.access_token;
    let saved = rt
        .saved_access_token()?
        .filter(|saved| in_use.as_ref() == Some(saved));
    let mut tasks =
        spawn_session_tasks(client, ticker_url, events_tx.clone(), &mut app, &settings)?;
    if let Some(token) = saved {
        tasks.push(event::spawn_session_watch(
            rt.clone(),
            token,
            std::time::Duration::from_secs(2),
            events_tx,
        ));
    }

    let mut terminal = match setup_terminal() {
        Ok(terminal) => terminal,
        Err(error) => {
            for task in tasks {
                task.abort();
            }
            return Err(error);
        }
    };
    let result = event_loop(&mut terminal, &mut app, &mut events_rx).await;

    for task in tasks {
        task.abort();
    }

    restore_terminal(&mut terminal);

    // `eprintln!` panics when the terminal is gone, which would skip the wait.
    if let Some(notice) = app.take_exit_notice() {
        let _ = writeln!(io::stderr(), "teji: {notice}");
    }

    // Closing the window must not end the wait. Windows gives a program a few
    // more seconds only while something listens for that.
    let (hold_tx, _hold) = mpsc::channel(1);
    let hold = event::spawn_shutdown_events(hold_tx);
    let stopped = finish_writes(
        &mut app,
        &mut events_rx,
        &mut io::stderr(),
        results,
        async {
            if tokio::signal::ctrl_c().await.is_err() {
                std::future::pending::<()>().await;
            }
        },
    )
    .await;
    if let Ok(task) = hold {
        task.abort();
    }

    match result {
        Ok(SessionExit::Logout) => result,
        // Ctrl-C means stop, not sign in again.
        Ok(_) if stopped => Ok(SessionExit::Quit),
        _ => result,
    }
}

/// Waits for the changes already sent to Dhan and prints what became of each.
/// Ending the session at once would drop the ones that have not left yet, such
/// as the rest of a batch. Each request has a timeout, so this ends.
///
/// Returns whether `stop` ended the wait. Printing can fail when the terminal
/// is gone. The changes matter more.
async fn finish_writes(
    app: &mut App,
    events: &mut mpsc::Receiver<AppEvent>,
    out: &mut impl io::Write,
    results: &mut Vec<(ToastLevel, String)>,
    stop: impl Future<Output = ()>,
) -> bool {
    let settle = |app: &mut App, event: AppEvent| {
        if matches!(&event, AppEvent::Data(data) if data.is_write_result()) {
            app.on_event(event);
        }
    };
    let mut announced = false;
    tokio::pin!(stop);
    loop {
        while let Ok(event) = events.try_recv() {
            settle(app, event);
        }
        for (level, text) in app.take_unread_results() {
            let _ = writeln!(out, "teji: {text}");
            results.push((level, text));
        }
        if !app.has_writes_in_flight() {
            return false;
        }
        if !announced {
            announced = true;
            let _ = writeln!(
                out,
                "teji: waiting for Dhan to answer your last change; press Ctrl-C to stop waiting"
            );
        }
        tokio::select! {
            Some(event) = events.recv() => settle(app, event),
            () = &mut stop => {
                let _ = writeln!(
                    out,
                    "teji: stopped waiting, so the outcome of your last change is unknown; check your orders, GTTs, alerts, positions and watchlists"
                );
                return true;
            }
        }
    }
}

fn spawn_session_tasks(
    client: TejiClient,
    ticker_url: Option<url::Url>,
    events_tx: mpsc::Sender<AppEvent>,
    app: &mut App,
    settings: &settings::Settings,
) -> Result<Vec<tokio::task::JoinHandle<()>>> {
    let movers_task = app.ensure_movers();

    let marketwatch_tasks = app.start_marketwatch();

    let mut tasks: Vec<tokio::task::JoinHandle<()>> = Vec::new();
    if client.trading_on() {
        app.check_order_ip();
    }
    if let Some(ticker_url) = ticker_url {
        let (ticker, ticker_events) = client.ticker().url(ticker_url).spawn()?;
        ticker.set_subscriptions(
            app.desired_subscriptions()
                .into_iter()
                .map(|(token, mode)| (token, mode.into()))
                .collect(),
        )?;
        app.ticker = Some(ticker);
        tasks.push(event::forward_ws_events(ticker_events, events_tx.clone()));
    } else {
        app.practise();
    }
    if client.is_dhan() && !client.is_sandbox() {
        let updates = crate::commands::stream::order_updates(&client)?;
        tasks.push(event::forward_dhan_orders(
            client.clone(),
            updates,
            settings.on_fill.clone().map(OnFill::new),
            events_tx.clone(),
        ));
    }
    tasks.extend([
        event::spawn_terminal_events(events_tx.clone()),
        event::spawn_timer(events_tx.clone()),
        event::spawn_shutdown_events(events_tx.clone())?,
    ]);
    tasks.extend(movers_task);
    tasks.extend(marketwatch_tasks);
    tasks.extend(data::spawn_pollers(
        client,
        events_tx.clone(),
        settings.poll_intervals(),
        app.alert_fetch_requests.clone(),
    ));
    if settings.update_check.unwrap_or(true) {
        tasks.push(data::spawn_release_check(events_tx.clone()));
    }
    tasks.push(data::spawn_load_instruments(events_tx));

    Ok(tasks)
}

/// Whether to log in before the session starts. This makes no request, so a slow
/// connection cannot delay the first frame. A saved session that Dhan rejects
/// ends with [`SessionExit::Relogin`] on the first reply.
fn startup_login_reason(rt: &Runtime) -> Option<LoginReason> {
    if !matches!(rt.resolve_credentials(), Ok(credentials) if credentials.access_token.is_some()) {
        return Some(LoginReason::FirstRun);
    }
    if !io::stdin().is_terminal() {
        return None;
    }
    rt.client().is_err().then_some(LoginReason::FirstRun)
}

async fn event_loop<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    app: &mut App,
    events: &mut mpsc::Receiver<AppEvent>,
) -> Result<SessionExit>
where
    B::Error: Send + Sync + 'static,
{
    let exit = drive(terminal, app, events).await;
    app.commit_open_editor();
    exit
}

async fn drive<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    app: &mut App,
    events: &mut mpsc::Receiver<AppEvent>,
) -> Result<SessionExit>
where
    B::Error: Send + Sync + 'static,
{
    loop {
        terminal.draw(|frame| ui::draw(frame, app))?;

        let event = loop {
            match events.recv().await {
                Some(AppEvent::Mouse(mouse)) if app.is_idle_move(mouse) => {}
                Some(event) => break event,
                None => return Ok(SessionExit::Quit),
            }
        };
        app.on_event(event);
        while let Ok(event) = events.try_recv() {
            app.on_event(event);
        }

        if app.should_quit {
            return Ok(SessionExit::Quit);
        }
        if app.should_logout {
            return Ok(SessionExit::Logout);
        }
        if app.ws_fatal.as_deref() == Some(app::SESSION_EXPIRED) {
            return Ok(SessionExit::Relogin);
        }
        match app.session_change {
            Some(SessionChange::SignedOut) => return Ok(SessionExit::SignedOut),
            Some(SessionChange::Replaced) => return Ok(SessionExit::Restart),
            None => {}
        }
    }
}

pub(crate) fn setup_terminal() -> Result<Terminal<ratatui::backend::CrosstermBackend<io::Stdout>>> {
    static PANIC_HOOK: std::sync::Once = std::sync::Once::new();
    enable_raw_mode().context("failed to enable raw terminal mode")?;
    let mut stdout = io::stdout();
    if let Err(error) = execute!(
        stdout,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste
    ) {
        restore_terminal_modes();
        return Err(error.into());
    }

    PANIC_HOOK.call_once(|| {
        let original_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore_terminal_modes();
            original_hook(info);
        }));
    });

    let backend = ratatui::backend::CrosstermBackend::new(stdout);
    match Terminal::new(backend) {
        Ok(terminal) => Ok(terminal),
        Err(error) => {
            restore_terminal_modes();
            Err(error.into())
        }
    }
}

fn restore_terminal_modes() {
    leave_screen(&mut io::stdout());
    // Last, because on Windows the end of mouse capture restores the console
    // mode from when it began, which was raw. Ctrl-C would then do nothing.
    let _ = disable_raw_mode();
}

fn leave_screen(out: &mut impl io::Write) {
    let _ = execute!(out, DisableMouseCapture);
    let _ = execute!(out, DisableBracketedPaste);
    // GNU screen and others can ignore the alternate screen, leaving the last frame behind.
    let _ = execute!(out, Clear(ClearType::All), MoveTo(0, 0));
    let _ = execute!(out, LeaveAlternateScreen);
}

pub(crate) fn restore_terminal(
    terminal: &mut Terminal<ratatui::backend::CrosstermBackend<io::Stdout>>,
) {
    restore_terminal_modes();
    let _ = terminal.show_cursor();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::app::{Modal, Side};
    use crate::tui::notes;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::backend::TestBackend;
    use std::path::{Path, PathBuf};
    use teji_client::{CloseReason, TickerEvent};

    fn session(
        name: &str,
    ) -> (
        App,
        Terminal<TestBackend>,
        mpsc::Sender<AppEvent>,
        mpsc::Receiver<AppEvent>,
        PathBuf,
    ) {
        let dir = std::env::temp_dir().join(format!("teji-loop-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let path = dir.join("notes.json");

        let client = teji_client::TejiClient::builder("test-key")
            .access_token(teji_client::AccessToken::new("tok").unwrap())
            .build()
            .expect("dummy client builds");
        let (events_tx, events_rx) = mpsc::channel(64);
        let mut app = App::new(
            client,
            events_tx.clone(),
            marketwatch::State::remote(None, String::new(), None),
            Pad::default(),
            false,
            &crate::tui::settings::Settings::default(),
        );
        app.notes_path = Some(path.clone());
        let terminal = Terminal::new(TestBackend::new(100, 30)).expect("test terminal");
        (app, terminal, events_tx, events_rx, path)
    }

    fn key(events_tx: &mpsc::Sender<AppEvent>, code: KeyCode, mods: KeyModifiers) {
        events_tx
            .try_send(AppEvent::Key(KeyEvent::new(code, mods)))
            .expect("channel has room");
    }

    fn type_into_a_new_note(events_tx: &mpsc::Sender<AppEvent>, text: &str) {
        key(events_tx, KeyCode::Char('n'), KeyModifiers::NONE); // open the pad
        key(events_tx, KeyCode::Char('n'), KeyModifiers::NONE); // start a draft
        for ch in text.chars() {
            key(events_tx, KeyCode::Char(ch), KeyModifiers::NONE);
        }
    }

    fn saved_bodies(path: &Path) -> Vec<String> {
        notes::load_from(path)
            .newest_first()
            .iter()
            .map(|note| note.body.clone())
            .collect()
    }

    #[cfg(unix)]
    #[test]
    fn leaving_clears_the_last_frame_before_the_alternate_screen() {
        let mut out = Vec::new();
        leave_screen(&mut out);
        assert!(
            String::from_utf8(out)
                .unwrap()
                .ends_with("\x1b[2J\x1b[1;1H\x1b[?1049l")
        );
    }

    #[tokio::test]
    async fn a_pointer_move_that_changes_nothing_draws_no_frame() {
        let (mut app, mut terminal, _held, _unused, _path) = session("idle-moves");
        // One slot, so the loop finds an empty queue after each event, as with a real pointer.
        let (events_tx, mut events_rx) = mpsc::channel(1);
        tokio::spawn(async move {
            for column in 0..50 {
                let _ = events_tx
                    .send(AppEvent::Mouse(crossterm::event::MouseEvent {
                        kind: crossterm::event::MouseEventKind::Moved,
                        column,
                        row: 0,
                        modifiers: KeyModifiers::NONE,
                    }))
                    .await;
            }
            let _ = events_tx.send(AppEvent::Timer).await;
            let _ = events_tx.send(AppEvent::Shutdown).await;
        });

        drive(&mut terminal, &mut app, &mut events_rx)
            .await
            .expect("the loop ends");

        let mut drawn = 0;
        terminal
            .draw(|frame| drawn = frame.count())
            .expect("a frame");
        assert_eq!(drawn, 2, "the first frame and the timer's");
    }

    #[tokio::test]
    async fn ctrl_c_saves_an_open_note_editor() {
        let (mut app, mut terminal, events_tx, mut events_rx, path) = session("ctrlc");
        type_into_a_new_note(&events_tx, "1520 is the level");
        key(&events_tx, KeyCode::Char('c'), KeyModifiers::CONTROL);

        let exit = event_loop(&mut terminal, &mut app, &mut events_rx)
            .await
            .expect("loop ends cleanly");
        assert!(matches!(exit, SessionExit::Quit));
        assert_eq!(
            saved_bodies(&path),
            vec!["1520 is the level".to_string()],
            "Ctrl-C threw away the open editor's text"
        );
    }

    #[tokio::test]
    async fn q_flushes_a_pad_with_unsaved_changes() {
        let (mut app, mut terminal, events_tx, mut events_rx, path) = session("quit-key");
        app.notes.upsert(None, "unflushed thought", None, 1_000);
        key(&events_tx, KeyCode::Char('q'), KeyModifiers::NONE);

        let exit = event_loop(&mut terminal, &mut app, &mut events_rx)
            .await
            .expect("loop ends cleanly");
        assert!(matches!(exit, SessionExit::Quit));
        assert_eq!(saved_bodies(&path), vec!["unflushed thought".to_string()]);
    }

    #[tokio::test]
    async fn a_relogin_teardown_saves_an_open_note_editor() {
        let (mut app, mut terminal, events_tx, mut events_rx, path) = session("relogin");
        type_into_a_new_note(&events_tx, "thesis for the swing");
        app.ws_fatal = Some("access token expired".to_string());
        events_tx
            .try_send(AppEvent::Timer)
            .expect("channel has room");

        let exit = event_loop(&mut terminal, &mut app, &mut events_rx)
            .await
            .expect("loop ends cleanly");
        assert!(
            matches!(exit, SessionExit::Relogin),
            "an expired token must end the session for re-login"
        );
        assert_eq!(
            saved_bodies(&path),
            vec!["thesis for the swing".to_string()],
            "a relogin teardown threw away the open editor's text"
        );
    }

    #[tokio::test]
    async fn queued_enters_cannot_send_an_order_whose_review_was_never_drawn() {
        let (mut app, mut terminal, events_tx, mut events_rx, _) = session("confirm");
        app.list_contracts_for_test(&[("NSE", "INFY", 1)]);
        app.open_ticket(Side::Buy, "NSE".into(), "INFY".into(), 1, 0, None);
        let Some(Modal::Ticket(ticket)) = app.modals.last_mut() else {
            panic!("a ticket opens");
        };
        ticket.qty = "10".to_string();
        ticket.price = "100".to_string();
        ticket.order_type = teji_client::OrderType::Limit;
        key(&events_tx, KeyCode::Enter, KeyModifiers::NONE);
        key(&events_tx, KeyCode::Enter, KeyModifiers::NONE);
        key(&events_tx, KeyCode::Char('c'), KeyModifiers::CONTROL);

        drive(&mut terminal, &mut app, &mut events_rx)
            .await
            .expect("loop ends cleanly");
        assert!(
            matches!(app.modals.last(), Some(Modal::Confirm(_))),
            "the review is still open"
        );
        assert!(!app.pending_action, "the order was sent before its review");

        app.should_quit = false;
        key(&events_tx, KeyCode::Enter, KeyModifiers::NONE);
        key(&events_tx, KeyCode::Char('c'), KeyModifiers::CONTROL);
        drive(&mut terminal, &mut app, &mut events_rx)
            .await
            .expect("loop ends cleanly");
        assert!(app.pending_action, "Enter on a drawn review sends it");
        assert!(app.modals.is_empty());
    }

    /// Confirms a cancel of five orders and quits before the next frame. Gives
    /// the app, its events, and the mock that counts the cancels.
    async fn quit_after_confirming_five_cancels<'a>(
        server: &'a httpmock::MockServer,
        name: &str,
    ) -> (App, mpsc::Receiver<AppEvent>, httpmock::Mock<'a>) {
        use crate::tui::data::CancelOrderTarget;
        use crate::tui::ticket::{ConfirmState, PendingAction};
        let cancels = server
            .mock_async(|when, then| {
                when.method(httpmock::Method::DELETE);
                then.status(200)
                    .json_body(serde_json::json!({"status": "success", "data": {"order_id": "1"}}));
            })
            .await;
        let (_, mut terminal, events_tx, mut events_rx, path) = session(name);
        let client = TejiClient::builder("test-key")
            .access_token(teji_client::AccessToken::new("tok").unwrap())
            .base_url(server.base_url())
            .build()
            .unwrap();
        let mut app = App::new(
            client,
            events_tx.clone(),
            marketwatch::State::remote(None, String::new(), None),
            Pad::default(),
            false,
            &crate::tui::settings::Settings::default(),
        );
        app.notes_path = Some(path);
        let targets = (1..=5)
            .map(|id| CancelOrderTarget {
                parent_order_id: None,
                variety: "regular".into(),
                order_id: id.to_string(),
            })
            .collect();
        app.modals.push(Modal::Confirm(Box::new(ConfirmState::plain(
            "Cancel 5 orders".into(),
            vec![("Orders".into(), "5".into())],
            PendingAction::CancelOrders { targets },
        ))));
        key(&events_tx, KeyCode::Char('y'), KeyModifiers::NONE);
        key(&events_tx, KeyCode::Char('q'), KeyModifiers::NONE);
        let exit = event_loop(&mut terminal, &mut app, &mut events_rx)
            .await
            .expect("loop ends cleanly");
        assert!(matches!(exit, SessionExit::Quit));
        (app, events_rx, cancels)
    }

    async fn finish(
        app: &mut App,
        events: &mut mpsc::Receiver<AppEvent>,
        stop: impl Future<Output = ()>,
    ) -> (bool, String, Vec<(ToastLevel, String)>) {
        let (mut out, mut results) = (Vec::new(), Vec::new());
        let stopped = finish_writes(app, events, &mut out, &mut results, stop).await;
        (stopped, String::from_utf8(out).unwrap(), results)
    }

    #[tokio::test]
    async fn quitting_sends_the_rest_of_a_confirmed_batch_and_prints_the_result() {
        let server = httpmock::MockServer::start_async().await;
        let (mut app, mut events, cancels) =
            quit_after_confirming_five_cancels(&server, "finish-batch").await;

        let (stopped, out, results) =
            finish(&mut app, &mut events, std::future::pending::<()>()).await;

        cancels.assert_calls_async(5).await;
        assert!(!stopped);
        assert_eq!(
            out,
            "teji: waiting for Dhan to answer your last change; press Ctrl-C to stop waiting\n\
             teji: 5 orders cancelled: 1, 2, 3, 4, 5\n"
        );
        assert_eq!(
            results,
            [(
                ToastLevel::Success,
                "5 orders cancelled: 1, 2, 3, 4, 5".to_string()
            )],
            "the next session shows it again"
        );
    }

    #[tokio::test]
    async fn a_result_that_arrives_just_before_quitting_is_printed() {
        use crate::tui::data::{DataEvent, OrderReply};
        let (mut app, mut terminal, events_tx, mut events, _) = session("result-then-quit");
        for event in [
            DataEvent::OrderPlaced(Ok(OrderReply {
                order_id: "151220000000000".into(),
                slice_problems: None,
            })),
            DataEvent::Orders(Err("offline".into())),
        ] {
            events_tx.try_send(AppEvent::Data(event)).unwrap();
        }
        key(&events_tx, KeyCode::Char('q'), KeyModifiers::NONE);
        event_loop(&mut terminal, &mut app, &mut events)
            .await
            .expect("loop ends cleanly");

        let (_, out, _) = finish(&mut app, &mut events, std::future::pending::<()>()).await;
        assert_eq!(out, "teji: order placed: 151220000000000\n");
    }

    #[tokio::test]
    async fn stopping_the_wait_says_the_outcome_is_unknown() {
        let server = httpmock::MockServer::start_async().await;
        let (mut app, mut events, _) =
            quit_after_confirming_five_cancels(&server, "stop-waiting").await;

        let (stopped, out, _) = finish(&mut app, &mut events, std::future::ready(())).await;
        assert!(stopped);
        assert!(
            out.ends_with("the outcome of your last change is unknown; check your orders, GTTs, alerts, positions and watchlists\n"),
            "{out}"
        );
    }

    #[tokio::test]
    async fn quitting_with_nothing_in_flight_prints_nothing() {
        use crate::tui::data::DataEvent;
        let (mut app, _, events_tx, mut events, _) = session("nothing-in-flight");
        events_tx
            .try_send(AppEvent::Data(DataEvent::Orders(Err("offline".into()))))
            .unwrap();

        let (_, out, _) = finish(&mut app, &mut events, std::future::pending::<()>()).await;
        assert_eq!(out, "");
    }

    #[tokio::test]
    async fn an_unsupported_ticker_auth_method_keeps_the_rest_session_open() {
        let (mut app, mut terminal, events_tx, mut events_rx, path) = session("ws-method");
        events_tx
            .try_send(AppEvent::Ws(TickerEvent::Closed(
                CloseReason::HandshakeRejected(
                    "Invalid auth token; check ticker authentication settings".into(),
                ),
            )))
            .unwrap();
        key(&events_tx, KeyCode::Char('q'), KeyModifiers::NONE);
        let exit = event_loop(&mut terminal, &mut app, &mut events_rx)
            .await
            .unwrap();
        assert!(matches!(exit, SessionExit::Quit));
        assert_ne!(app.ws_fatal.as_deref(), Some(app::SESSION_EXPIRED));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[tokio::test]
    async fn a_saved_session_change_ends_the_tui_session() {
        for (change, name) in [
            (SessionChange::SignedOut, "signed-out"),
            (SessionChange::Replaced, "replaced"),
        ] {
            let (mut app, mut terminal, events_tx, mut events_rx, path) = session(name);
            events_tx.try_send(AppEvent::Session(change)).unwrap();
            let exit = event_loop(&mut terminal, &mut app, &mut events_rx)
                .await
                .unwrap();
            match change {
                SessionChange::SignedOut => assert!(matches!(exit, SessionExit::SignedOut)),
                SessionChange::Replaced => assert!(matches!(exit, SessionExit::Restart)),
            }
            std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
        }
    }

    #[tokio::test]
    async fn a_ticker_auth_rejection_ends_the_session_for_recovery() {
        let (mut app, mut terminal, events_tx, mut events_rx, path) = session("ws-auth");
        events_tx
            .try_send(AppEvent::Ws(TickerEvent::Closed(
                CloseReason::AuthRejected("WebSocket auth rejected (HTTP 403)".into()),
            )))
            .unwrap();
        let exit = event_loop(&mut terminal, &mut app, &mut events_rx)
            .await
            .unwrap();
        assert!(matches!(exit, SessionExit::Relogin));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[tokio::test]
    async fn a_ticker_closed_for_good_stays_fatal_without_restarting() {
        for (name, reason) in [
            (
                "ws-refusal",
                CloseReason::HandshakeRejected(
                    "WebSocket handshake refused (HTTP 403); blocked by proxy".into(),
                ),
            ),
            ("ws-limit", CloseReason::SubscriptionLimit),
            ("ws-requested", CloseReason::Requested),
        ] {
            let expected = reason.to_string();
            let (mut app, mut terminal, events_tx, mut events_rx, path) = session(name);
            let sender = tokio::spawn(async move {
                events_tx
                    .send(AppEvent::Ws(TickerEvent::Closed(reason)))
                    .await
                    .unwrap();
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                key(&events_tx, KeyCode::Char('c'), KeyModifiers::CONTROL);
            });
            let exit = event_loop(&mut terminal, &mut app, &mut events_rx)
                .await
                .unwrap();
            assert!(matches!(exit, SessionExit::Quit), "{name}");
            assert_eq!(app.ws_fatal.as_deref(), Some(expected.as_str()), "{name}");
            assert_eq!(app.ws_state, crate::tui::event::WsState::Closed, "{name}");
            assert!(
                app.toasts().iter().any(|toast| toast.text == expected),
                "{name}"
            );
            sender.await.unwrap();
            std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
        }
    }

    #[tokio::test]
    async fn an_expired_fetch_ends_the_session_for_login() {
        use crate::tui::data::DataEvent;
        let (mut app, mut terminal, events_tx, mut events_rx, notes) = session("expired");
        events_tx
            .try_send(AppEvent::Data(DataEvent::Orders(Err(
                "orders: Dhan API error TokenException (HTTP 403): expired".into(),
            ))))
            .unwrap();
        let exit = event_loop(&mut terminal, &mut app, &mut events_rx)
            .await
            .unwrap();
        assert!(matches!(exit, SessionExit::Relogin));
        std::fs::remove_dir_all(notes.parent().unwrap()).unwrap();
    }
}
