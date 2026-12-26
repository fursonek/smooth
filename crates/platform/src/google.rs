//! Google OAuth 2.0 (PKCE + loopback), DPAPI token storage, Calendar (with colors & secondary calendars) & Tasks (with lists & due dates) sync.
use crate::{util, web};
use smooth_core::date::Date;
use smooth_core::google::{self, GoogleTask, GoogleTaskList, Tokens};
use smooth_core::ics::Event;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::time::Duration;
use windows::Win32::Foundation::LocalFree;
use windows::Win32::Security::Cryptography::*;

pub type SyncData = (Vec<Event>, Vec<GoogleTaskList>, Vec<GoogleTask>);

fn token_path() -> PathBuf {
    util::data_dir().join("google.bin")
}

fn dpapi_protect(plain: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: plain.len() as u32, pbData: plain.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(windows::Win32::Foundation::HLOCAL(out.pbData as _)));
        Some(bytes)
    }
}

fn dpapi_unprotect(cipher: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: cipher.len() as u32, pbData: cipher.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(windows::Win32::Foundation::HLOCAL(out.pbData as _)));
        Some(bytes)
    }
}

fn save_tokens(t: &Tokens) -> Result<(), String> {
    let json = t.to_bytes()?;
    let enc = dpapi_protect(&json).ok_or_else(|| "DPAPI encrypt failed".to_string())?;
    smooth_core::store::write_atomic(&token_path(), &enc).map_err(|e| e.to_string())
}

fn load_tokens() -> Option<Tokens> {
    let enc = std::fs::read(token_path()).ok()?;
    let plain = dpapi_unprotect(&enc)?;
    Tokens::from_bytes(&plain)
}

pub fn is_connected() -> bool {
    load_tokens().is_some_and(|t| !t.refresh_token.is_empty() || !t.access_token.is_empty())
}

pub fn disconnect() {
    let _ = std::fs::remove_file(token_path());
}

fn random_bytes(len: usize) -> Vec<u8> {
    let mut buf = vec![0u8; len];
    let _ = unsafe { BCryptGenRandom(None, &mut buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    buf
}

fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut sum = [0u8; 32];
    let _ = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut sum) };
    sum
}

/// Interactive OAuth 2.0 PKCE flow using a temporary `127.0.0.1` loopback listener.
pub fn connect(client_id: &str, client_secret: &str) -> Result<(), String> {
    let client_id = client_id.trim();
    if client_id.is_empty() {
        return Err("Enter your Google OAuth Client ID first".into());
    }
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}/callback");

    let verifier = google::base64url(&random_bytes(32));
    let challenge = google::base64url(&sha256_bytes(verifier.as_bytes()));
    let state = google::base64url(&random_bytes(16));
    let url = google::auth_url(client_id, &redirect, &challenge, &state);
    util::open(&url);

    listener.set_nonblocking(false).map_err(|e| e.to_string())?;
    let (mut stream, _) = listener.accept().map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line).map_err(|e| e.to_string())?;

    let result = google::parse_callback(&line);
    let html = match &result {
        Ok((_, st)) if st == &state => {
            "<html><body style='font-family:Segoe UI,sans-serif;text-align:center;padding:48px'><h2>Connected to Smooth</h2><p>You can close this tab now.</p></body></html>"
        }
        _ => "<html><body style='font-family:Segoe UI,sans-serif;text-align:center;padding:48px'><h2>Could not connect</h2><p>Return to Smooth and try again.</p></body></html>",
    };
    let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len());
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();

    let (code, got_state) = result?;
    if got_state != state {
        return Err("OAuth state mismatch".into());
    }
    let mut params = vec![("client_id", client_id), ("code", code.as_str()), ("code_verifier", verifier.as_str()), ("grant_type", "authorization_code"), ("redirect_uri", redirect.as_str())];
    let secret = client_secret.trim();
    if !secret.is_empty() {
        params.push(("client_secret", secret));
    }
    let body = google::form_encode(&params);
    let raw = web::request("POST", google::TOKEN_ENDPOINT, &[("Content-Type", "application/x-www-form-urlencoded")], Some(body.as_bytes())).map_err(|e| e.message())?;
    let (access_token, refresh_token, expires_in) = google::parse_token_response(&raw)?;
    save_tokens(&Tokens { access_token, refresh_token: refresh_token.unwrap_or_default(), expires_at: util::now() + expires_in - 60 })
}

fn valid_access_token(client_id: &str, client_secret: &str) -> Result<String, String> {
    let mut t = load_tokens().ok_or_else(|| "Google account not connected".to_string())?;
    if util::now() < t.expires_at && !t.access_token.is_empty() {
        return Ok(t.access_token);
    }
    if t.refresh_token.is_empty() {
        return Err("Session expired; reconnect Google".into());
    }
    let mut params = vec![("client_id", client_id.trim()), ("refresh_token", t.refresh_token.as_str()), ("grant_type", "refresh_token")];
    let secret = client_secret.trim();
    if !secret.is_empty() {
        params.push(("client_secret", secret));
    }
    let body = google::form_encode(&params);
    let raw = web::request("POST", google::TOKEN_ENDPOINT, &[("Content-Type", "application/x-www-form-urlencoded")], Some(body.as_bytes())).map_err(|e| e.message())?;
    let (access_token, _, expires_in) = google::parse_token_response(&raw)?;
    t.access_token = access_token;
    t.expires_at = util::now() + expires_in - 60;
    let _ = save_tokens(&t);
    Ok(t.access_token)
}

/// Fetch Google Calendar events across selected calendars (with colors, descriptions & links)
/// and all Google Tasks lists + tasks (with due dates & notes).
pub fn sync(client_id: &str, client_secret: &str) -> Result<SyncData, String> {
    let token = valid_access_token(client_id, client_secret)?;
    let auth = format!("Bearer {token}");
    let now = util::now();
    let tmin = google::utc_to_rfc3339(now - 7 * 86_400);
    let tmax = google::utc_to_rfc3339(now + 60 * 86_400);

    // Fetch calendar list so secondary calendars and each calendar's own color work seamlessly;
    // falls back cleanly to `primary` if the older token only had `calendar.events` scope.
    let calendars = web::request("GET", "https://www.googleapis.com/calendar/v3/users/me/calendarList?maxResults=25", &[("Authorization", &auth)], None)
        .ok()
        .map(|raw| google::parse_calendar_list(&raw))
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| vec![("primary".to_string(), None)]);

    let mut events = vec![];
    for (cal_id, cal_color) in calendars.into_iter().take(15) {
        let cal_url = format!(
            "https://www.googleapis.com/calendar/v3/calendars/{}/events?singleEvents=true&orderBy=startTime&maxResults=250&timeMin={}&timeMax={}",
            smooth_core::search::encode(&cal_id),
            smooth_core::search::encode(&tmin),
            smooth_core::search::encode(&tmax)
        );
        if let Ok(cal_json) = web::request("GET", &cal_url, &[("Authorization", &auth)], None) {
            events.extend(google::parse_calendar_events_with_color(&cal_json, cal_color, &util::to_local));
        }
    }
    events.sort_by(|a, b| a.start.cmp(&b.start).then(a.title.cmp(&b.title)));

    let mut lists = web::request("GET", "https://tasks.googleapis.com/tasks/v1/users/@me/lists?maxResults=10", &[("Authorization", &auth)], None)
        .ok()
        .map(|raw| google::parse_task_lists(&raw))
        .unwrap_or_default();
    if lists.is_empty() {
        lists.push(GoogleTaskList { id: "@default".into(), title: "Tasks".into() });
    }
    let mut tasks = vec![];
    for list in lists.iter().take(6) {
        let url = format!("https://tasks.googleapis.com/tasks/v1/lists/{}/tasks?showCompleted=true&showHidden=false&maxResults=100", smooth_core::search::encode(&list.id));
        if let Ok(raw) = web::request("GET", &url, &[("Authorization", &auth)], None) {
            tasks.extend(google::parse_tasks_in(&raw, &list.id));
        }
    }
    Ok((events, lists, tasks))
}

pub fn add_task(client_id: &str, client_secret: &str, list_id: &str, title: &str, due: Option<Date>) -> Result<GoogleTask, String> {
    let token = valid_access_token(client_id, client_secret)?;
    let auth = format!("Bearer {token}");
    let list_id = if list_id.is_empty() { "@default" } else { list_id };
    let body = google::build_task_json(title, false, due);
    let url = format!("https://tasks.googleapis.com/tasks/v1/lists/{}/tasks", smooth_core::search::encode(list_id));
    let raw = web::request("POST", &url, &[("Authorization", &auth), ("Content-Type", "application/json")], Some(body.as_bytes())).map_err(|e| e.message())?;
    let id = google::parse_created_task_id(&raw);
    Ok(GoogleTask { id, list_id: list_id.to_string(), title: title.to_string(), done: false, notes: String::new(), due })
}

pub fn toggle_task(client_id: &str, client_secret: &str, list_id: &str, id: &str, title: &str, done: bool) -> Result<(), String> {
    let token = valid_access_token(client_id, client_secret)?;
    let auth = format!("Bearer {token}");
    let list_id = if list_id.is_empty() { "@default" } else { list_id };
    let body = google::build_task_json(title, done, None);
    let url = format!("https://tasks.googleapis.com/tasks/v1/lists/{}/tasks/{}", smooth_core::search::encode(list_id), smooth_core::search::encode(id));
    web::request("PATCH", &url, &[("Authorization", &auth), ("Content-Type", "application/json")], Some(body.as_bytes())).map_err(|e| e.message())?;
    Ok(())
}

pub fn delete_task(client_id: &str, client_secret: &str, list_id: &str, id: &str) -> Result<(), String> {
    let token = valid_access_token(client_id, client_secret)?;
    let auth = format!("Bearer {token}");
    let list_id = if list_id.is_empty() { "@default" } else { list_id };
    let url = format!("https://tasks.googleapis.com/tasks/v1/lists/{}/tasks/{}", smooth_core::search::encode(list_id), smooth_core::search::encode(id));
    web::request("DELETE", &url, &[("Authorization", &auth)], None).map_err(|e| e.message())?;
    Ok(())
}

pub fn add_event(client_id: &str, client_secret: &str, title: &str, start_local: i64) -> Result<(), String> {
    let token = valid_access_token(client_id, client_secret)?;
    let auth = format!("Bearer {token}");
    let offset = util::to_local(util::now()) - util::now();
    let start_utc = start_local - offset;
    let body = google::build_calendar_event_json(title, start_utc, start_utc + 3600);
    web::request("POST", "https://www.googleapis.com/calendar/v3/calendars/primary/events", &[("Authorization", &auth), ("Content-Type", "application/json")], Some(body.as_bytes()))
        .map_err(|e| e.message())?;
    Ok(())
}
