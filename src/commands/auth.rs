use crate::app::errors::SignInRefused;
use crate::app::logout::end_session;
use crate::app::output::Output;
use crate::app::render;
use crate::app::runtime::{Runtime, SESSION_FIELDS, Session};
use crate::cli::{AuthCommands, LoginWay};
use anyhow::{Context, Result, bail};
use serde_json::json;
use std::io::{self, IsTerminal, Write};
use std::time::Duration;
use teji_client::dhan::{DHAN_AUTH_URL, DHAN_BASE_URL, NewToken, SignIn};
use teji_client::error::ErrorKind;

pub async fn handle(rt: &Runtime, command: AuthCommands) -> Result<Output> {
    match command {
        AuthCommands::Login { with } => {
            let creds = rt.resolve_credentials()?;
            creds.api_root()?;
            creds.api_key()?;
            if rt.json || !io::stdin().is_terminal() {
                bail!(
                    "interactive `auth login` cannot run under --json or without a TTY; run it in an interactive terminal"
                );
            }
            dhan_login(rt, with).await?;
            Ok(Output::None)
        }
        AuthCommands::Renew => renew(rt).await,
        AuthCommands::Logout { .. } => logout(rt),
    }
}

async fn renew(rt: &Runtime) -> Result<Output> {
    let creds = rt.resolve_credentials()?;
    let saved = rt.saved_access_token()?;
    if creds.access_token.is_some() && creds.access_token != saved {
        bail!("TEJI_ACCESS_TOKEN is set, and only a saved token can be renewed");
    }
    let client = rt.client()?;
    let user_id = creds
        .user_id
        .context("the saved session has no client ID")?;
    let renewed = rt.explain(client.dhan_renew_token().await.map_err(Into::into))?;
    let path = rt
        .save_session(&Session {
            user_id,
            access_token: renewed.token.expose().to_owned(),
            user_name: None,
        })
        .context("Dhan renewed the token, but it could not be saved; run `teji auth login`")?;
    let until = renewed.valid_until;
    Ok(Output::view(
        json!({ "renewed": true, "valid_until": until, "path": path }),
        move |_, doc| {
            doc.success("Token renewed");
            if let Some(until) = until {
                doc.line(vec![format!("  It works until {until}").into()]);
            }
        },
    ))
}

fn logout(rt: &Runtime) -> Result<Output> {
    let end = end_session(rt)?;
    let detail = end.detail();
    Ok(Output::view(
        json!({
            "logged_out": true,
            "revoked": false,
            "cleared_config_fields": SESSION_FIELDS,
            "path": end.path,
        }),
        move |_, doc| {
            doc.success("Logged out");
            doc.line(vec![format!("  {detail}").into()]);
        },
    ))
}

/// Signs in to Dhan. Without a way, that is the saved API key, or else a token.
pub async fn dhan_login(rt: &Runtime, with: Option<LoginWay>) -> Result<()> {
    if rt.practice {
        return practice_login(rt)
            .await
            .map_err(|error| refused(error, NEW_TOKEN));
    }
    let saved = rt.login_key()?;
    let (done, help) = match with {
        Some(LoginWay::Pin) => (
            pin_login(rt).await,
            "check the PIN and the code, and that TOTP is on in Dhan Web",
        ),
        way if way == Some(LoginWay::ApiKey) || (way.is_none() && saved.is_some()) => (
            key_login(rt, saved).await,
            "if the API key is over a year old, make a new one and run `teji auth logout`, then `teji auth login --with api-key`",
        ),
        _ => (token_login(rt).await, NEW_TOKEN),
    };
    done.map_err(|error| refused(error, help))
}

const NEW_TOKEN: &str = "make a new token and paste all of it";

/// Adds `help` when Dhan answered no, rather than being out of reach or too busy.
fn refused(error: anyhow::Error, help: &'static str) -> anyhow::Error {
    let said_no = match error.downcast_ref() {
        Some(teji_client::Error::Api(api)) => api.status < 500 && api.kind != ErrorKind::Network,
        Some(teji_client::Error::Http { status, .. }) => {
            (400..500).contains(status) && *status != 429
        }
        Some(teji_client::Error::Refused(_)) => true,
        _ => false,
    };
    if said_no {
        error.context(SignInRefused(help))
    } else {
        error
    }
}

/// Dhan's sign-in service. A server that stands in for Dhan's API stands in for it too.
fn auth_client(rt: &Runtime, user_id: &str) -> Result<teji_client::TejiClient> {
    let creds = rt.resolve_credentials()?;
    let root = match creds.api_root()? {
        root if root.trim_end_matches('/') == DHAN_BASE_URL => DHAN_AUTH_URL,
        root => root,
    };
    Ok(teji_client::TejiClient::builder(user_id)
        .dhan()
        .base_url(root)
        .user_agent(crate::app::http::user_agent())
        .build()?)
}

fn prompt_client_id(message: &str) -> Result<String> {
    render::prompt(message)?;
    let mut id = String::new();
    io::stdin().read_line(&mut id)?;
    let id = id.trim();
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        bail!("a client ID has only digits");
    }
    Ok(id.to_owned())
}

fn save(rt: &Runtime, user_id: &str, new: &NewToken) -> Result<()> {
    if new.client_id.as_ref().is_some_and(|id| id != user_id) {
        bail!("Dhan signed in another client ID, so nothing was saved");
    }
    let path = rt.save_session(&Session {
        access_token: new.token.expose().to_owned(),
        user_name: None,
        user_id: user_id.to_owned(),
    })?;
    eprintln!(
        "Logged in as {user_id}\n  Session saved to {}",
        path.display()
    );
    if let Some(until) = &new.valid_until {
        eprintln!("  The token works until {until}");
    }
    Ok(())
}

async fn pin_login(rt: &Runtime) -> Result<()> {
    eprintln!(
        "Log in with your PIN\n  First turn on TOTP on https://web.dhan.co, under DhanHQ Trading APIs. teji sends the PIN and the code to Dhan and keeps neither. This can end the token you use in another app."
    );
    let user_id = prompt_client_id("Dhan client ID: ")?;
    let pin = prompt_masked("PIN: ")?;
    let code = prompt_masked("Code from your authenticator app: ")?;
    let new = {
        let _status = render::Status::start("Signing in…", rt.json);
        auth_client(rt, &user_id)?
            .dhan_sign_in(SignIn::Pin {
                pin: &pin,
                code: &code,
            })
            .await?
    };
    save(rt, &user_id, &new)
}

/// Where Dhan sends the browser once the user has signed in there.
const RETURN_TO: &str = "localhost:8717";

async fn key_login(rt: &Runtime, saved: Option<(String, (String, String))>) -> Result<()> {
    let (user_id, (key, secret)) = if let Some(saved) = saved {
        saved
    } else {
        eprintln!(
            "Log in with an API key\n  1. Sign in at https://web.dhan.co\n  2. Click Profile, then Trading & Data APIs, and switch to API key\n  3. Enter http://{RETURN_TO} as the Redirect URL and make the key. It lasts a year, and teji keeps it on this computer."
        );
        (
            prompt_client_id("Dhan client ID: ")?,
            (prompt_masked("API key: ")?, prompt_masked("API secret: ")?),
        )
    };
    let client = auth_client(rt, &user_id)?;
    let page = client.dhan_sign_in_page(&key, &secret).await?;
    // Another program may have the port. The user can still paste the address.
    let listener = std::net::TcpListener::bind(RETURN_TO.replace("localhost", "127.0.0.1")).ok();
    if let Some(listener) = &listener {
        listener.set_nonblocking(true)?;
    }
    crate::util::open_in_browser(page.as_str());
    eprintln!(
        "Sign in to Dhan in your browser. If it did not open, go to\n  {page}\nteji goes on by itself. If the browser ends on an error page, paste the address of that page here."
    );
    let address = read_masked("Waiting for Dhan: ", || returned(listener.as_ref()?))?;
    let token_id = token_id(&address).context("that address has no tokenId in it")?;
    let new = client
        .dhan_sign_in(SignIn::ApiKey {
            key: &key,
            secret: &secret,
            token_id: &token_id,
        })
        .await?;
    save(rt, &user_id, &new)?;
    rt.save_login_key(key, secret)?;
    Ok(())
}

fn token_id(address: &str) -> Option<String> {
    let (_, query) = address.split_once('?')?;
    let query = query.split_whitespace().next()?;
    url::form_urlencoded::parse(query.as_bytes())
        .find(|(key, value)| key == "tokenId" && !value.is_empty())
        .map(|(_, value)| value.into_owned())
}

/// The first line of the browser's request, once Dhan has sent it back with a token ID.
fn returned(listener: &std::net::TcpListener) -> Option<String> {
    use std::io::{BufRead, BufReader, Read};
    let (stream, _) = listener.accept().ok()?;
    stream.set_nonblocking(false).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let mut line = String::new();
    BufReader::new((&stream).take(8_192))
        .read_line(&mut line)
        .ok()?;
    let found = token_id(&line).is_some();
    let text = if found {
        "Signed in. You can close this page and go back to teji."
    } else {
        "teji is still waiting for Dhan."
    };
    let _ = write!(
        &stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
    found.then_some(line)
}

/// Saves an access token that the user made on Dhan's website, once Dhan accepts it.
async fn token_login(rt: &Runtime) -> Result<()> {
    eprintln!(
        "Log in to Dhan\n  1. Sign in at https://web.dhan.co\n  2. Click Profile, then Trading & Data APIs\n  3. Click Generate Access Token and paste the token here. It works for 24 hours, and `teji auth renew` adds another 24 while it still works."
    );
    let token = prompt_masked("Access token: ")?;
    let profile = {
        let _status = render::Status::start("Checking the token…", rt.json);
        let creds = rt.resolve_credentials()?;
        teji_client::TejiClient::builder("dhan")
            .dhan()
            .base_url(creds.api_root()?)
            .user_agent(crate::app::http::user_agent())
            .access_token(teji_client::AccessToken::new(token.clone())?)
            .build()?
            .call(teji_client::Request::get("/v2/profile"))
            .raw()
            .await?
    };
    let user_id = profile["dhanClientId"]
        .as_str()
        .context("Dhan's profile has no client ID")?;
    let path = rt.save_session(&Session {
        user_id: user_id.to_owned(),
        access_token: token,
        user_name: None,
    })?;
    eprintln!(
        "Logged in as {user_id}\n  Session saved to {}",
        path.display()
    );
    if let Some(until) = profile["tokenValidity"].as_str() {
        eprintln!("  The token works until {until}");
    }
    Ok(())
}

/// Saves a sandbox token, once the sandbox accepts it. The sandbox has no documented way
/// to ask whose token it is, so the user says.
async fn practice_login(rt: &Runtime) -> Result<()> {
    eprintln!(
        "Log in to practice mode\n  1. Sign in at https://cloud.dhanhq.co and open Sandbox\n  2. Copy the Sandbox Client ID\n  3. Generate a token and paste it here. This is not the token of your real account."
    );
    let user_id = prompt_client_id("Sandbox Client ID: ")?;
    let token = prompt_masked("Sandbox token: ")?;
    {
        let _status = render::Status::start("Checking the token…", rt.json);
        teji_client::TejiClient::builder(user_id.as_str())
            .dhan_sandbox()
            .base_url(rt.resolve_credentials()?.api_root()?)
            .user_agent(crate::app::http::user_agent())
            .access_token(teji_client::AccessToken::new(token.clone())?)
            .build()?
            .call(teji_client::Request::get("/v2/fundlimit"))
            .raw()
            .await?;
    }
    let path = rt.save_session(&Session {
        user_id: user_id.clone(),
        access_token: token,
        user_name: None,
    })?;
    eprintln!(
        "Logged in to practice mode as {user_id}\n  Session saved to {}\n  Your real login is unchanged",
        path.display()
    );
    Ok(())
}

fn prompt_masked(message: &str) -> Result<String> {
    loop {
        let value = read_masked(message, || None)?;
        let trimmed = value.trim().to_string();
        if !trimmed.is_empty() {
            return Ok(trimmed);
        }
        eprintln!("That cannot be empty. Please try again.");
    }
}

/// Reads without showing it. `other` can answer in the user's place.
fn read_masked(message: &str, mut other: impl FnMut() -> Option<String>) -> Result<String> {
    use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
    use crossterm::terminal::{disable_raw_mode, enable_raw_mode};

    render::prompt(message)?;
    enable_raw_mode().context("failed to enable raw mode for masked input")?;

    let mut input = String::new();
    let mut cancelled = false;
    let mut read_err: Option<io::Error> = None;

    loop {
        if let Some(answer) = other() {
            input = answer;
            break;
        }
        if matches!(event::poll(Duration::from_millis(200)), Ok(false)) {
            continue;
        }
        match event::read() {
            Ok(Event::Key(key)) if key.kind == KeyEventKind::Press => {
                match (key.code, key.modifiers) {
                    (KeyCode::Char('c'), KeyModifiers::CONTROL) => {
                        cancelled = true;
                        break;
                    }
                    (KeyCode::Char('d'), KeyModifiers::CONTROL) if input.is_empty() => {
                        cancelled = true;
                        break;
                    }
                    (KeyCode::Enter, _) => break,
                    (KeyCode::Backspace, _) if input.pop().is_some() => {
                        eprint!("\u{8} \u{8}");
                        let _ = io::stderr().flush();
                    }
                    (KeyCode::Char(c), modifiers)
                        if !modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                    {
                        input.push(c);
                        eprint!("*");
                        let _ = io::stderr().flush();
                    }
                    _ => {}
                }
            }
            Ok(_) => {}
            Err(err) => {
                read_err = Some(err);
                break;
            }
        }
    }

    let _ = disable_raw_mode();
    eprintln!();

    if let Some(err) = read_err {
        return Err(anyhow::Error::from(err).context("failed to read masked input"));
    }
    if cancelled {
        eprintln!("Login cancelled.");
        std::process::exit(130);
    }
    Ok(input)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::runtime::ConfigFile;
    use crate::cli::Cli;
    use clap::Parser;

    #[test]
    fn the_token_id_comes_from_the_browser_or_from_a_pasted_address() {
        use std::io::Read;
        assert_eq!(
            token_id("http://localhost:8717/?tokenId=b7e2-1f&x=1").as_deref(),
            Some("b7e2-1f")
        );
        for wrong in [
            "",
            "b7e2",
            "http://localhost:8717/?tokenId=",
            "GET /favicon.ico HTTP/1.1",
        ] {
            assert_eq!(token_id(wrong), None, "{wrong}");
        }
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let ask = |line: &str| {
            let mut browser = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            write!(browser, "GET {line} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
            let line = returned(&listener);
            let mut page = String::new();
            let _ = browser.read_to_string(&mut page);
            (line.and_then(|line| token_id(&line)), page)
        };
        assert_eq!(ask("/favicon.ico").0, None);
        let (id, page) = ask("/?tokenId=b7e2");
        assert_eq!(id.as_deref(), Some("b7e2"));
        assert!(page.contains("You can close this page"), "{page}");
        assert!(!page.contains("b7e2"), "{page}");
    }

    #[tokio::test]
    async fn logout_without_a_saved_token_reports_no_revocation() {
        let _env = crate::app::runtime::TestEnv::clear().await;
        let dir = std::env::temp_dir().join(format!("teji-logout-empty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let cli = Cli::parse_from([
            "teji",
            "--config",
            path.to_str().unwrap(),
            "auth",
            "logout",
            "--confirm",
        ]);
        let rt = Runtime::from_cli(&cli);
        rt.save_config(&ConfigFile {
            api_key: Some("saved-key".into()),
            ..Default::default()
        })
        .unwrap();
        let Output::View(output, _) = logout(&rt).unwrap() else {
            panic!("expected JSON logout output");
        };
        assert_eq!(output["revoked"], false);
        assert_eq!(output["logged_out"], true);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
