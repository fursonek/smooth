//! Fetching documents, and new versions of the program.
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::*;
use windows::Win32::Foundation::{ERROR_FILE_TOO_LARGE, E_INVALIDARG};
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Handle> {
        if p.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Handle(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

const LIMIT: usize = 8 << 20;

pub fn get(url: &str) -> Result<String> {
    get_up_to(url, LIMIT)
}
/// The same for what may be longer.
pub fn get_up_to(url: &str, limit: usize) -> Result<String> {
    fetch(url, limit, |_| {}).map(|b| String::from_utf8_lossy(&b).into_owned())
}
/// The server has answered that there is no such thing.
pub fn missing(e: &Error) -> bool {
    e.code() == status(404)
}
fn status(code: u32) -> HRESULT {
    HRESULT(0x8019_0000u32 as i32 | code as i32)
}

/// What is longer than `limit` bytes is an error: a part of it could be taken for the whole. `so_far` hears how many there are.
pub fn fetch(url: &str, limit: usize, so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    fetch_with_headers(url, &[], limit, so_far)
}

/// Fetches an HTTPS URL with custom request headers (for example API keys that must not appear in the URL).
pub fn get_with_headers(url: &str, headers: &[(&str, &str)], limit: usize) -> Result<Vec<u8>> {
    fetch_with_headers(url, headers, limit, |_| {})
}

fn fetch_with_headers(url: &str, headers: &[(&str, &str)], limit: usize, mut so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    unsafe {
        let wide: Vec<u16> = url.encode_utf16().collect();
        // A length of 0 tells WinHTTP to look for a terminating NUL, which wide does not have.
        if wide.is_empty() {
            return Err(E_INVALIDARG.into());
        }
        let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, ..Default::default() };
        WinHttpCrackUrl(&wide, 0, &mut u)?;
        // Nothing the shell fetches has a reason to travel unencrypted.
        if u.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS {
            return Err(E_INVALIDARG.into());
        }
        let host = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszHostName.0, u.dwHostNameLength as usize));
        // SAFETY: the host pointer lies inside wide, which outlives this block.
        let after = u.lpszHostName.0.offset_from(wide.as_ptr()) as usize + u.dwHostNameLength as usize;
        let path = HSTRING::from_wide(&request_path(&wide[after..]));
        let agent = HSTRING::from(concat!("Smooth/", env!("CARGO_PKG_VERSION")));
        let s = Handle::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(s.0, 5000, 5000, 5000, 10000)?;
        // No compression: with it, reading fails on some machines, and the documents are small.
        let c = Handle::new(WinHttpConnect(s.0, &host, u.nPort, 0))?;
        let r = Handle::new(WinHttpOpenRequest(c.0, w!("GET"), &path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        let hdrs_wide = if headers.is_empty() {
            None
        } else {
            let mut hdrs = String::new();
            for (k, v) in headers {
                hdrs.push_str(k);
                hdrs.push_str(": ");
                hdrs.push_str(v);
                hdrs.push_str("\r\n");
            }
            Some(hdrs.encode_utf16().collect::<Vec<u16>>())
        };
        WinHttpSendRequest(r.0, hdrs_wide.as_deref(), None, 0, 0, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
        if code != 200 {
            return Err(Error::new(status(code), format!("HTTP {code}")));
        }
        let mut out = vec![];
        let mut b = [0u8; 16384];
        loop {
            let mut n = 0;
            WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)?;
            if n == 0 {
                break;
            }
            if out.len() + n as usize > limit {
                return Err(ERROR_FILE_TOO_LARGE.into());
            }
            out.extend_from_slice(&b[..n as usize]);
            so_far(out.len());
        }
        Ok(out)
    }
}

#[derive(Debug)]
pub enum StreamError {
    Cancelled,
    Http(u32, Vec<u8>),
    Transport(String),
}

/// Streams a POST request body over HTTPS and delivers response chunks as they arrive.
pub fn post_stream(url: &str, headers: &[(&str, &str)], body: &[u8], cancel: &AtomicBool, mut on_chunk: impl FnMut(&[u8])) -> std::result::Result<(), StreamError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(StreamError::Cancelled);
    }
    unsafe {
        let wide: Vec<u16> = url.encode_utf16().collect();
        if wide.is_empty() {
            return Err(StreamError::Transport("empty URL".into()));
        }
        let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, ..Default::default() };
        WinHttpCrackUrl(&wide, 0, &mut u).map_err(|e| StreamError::Transport(e.to_string()))?;
        if u.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS {
            return Err(StreamError::Transport("HTTPS required".into()));
        }
        let host = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszHostName.0, u.dwHostNameLength as usize));
        let after = u.lpszHostName.0.offset_from(wide.as_ptr()) as usize + u.dwHostNameLength as usize;
        let path = HSTRING::from_wide(&request_path(&wide[after..]));
        let agent = HSTRING::from(concat!("Smooth/", env!("CARGO_PKG_VERSION")));
        let s = Handle::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0)).map_err(|e| StreamError::Transport(e.to_string()))?;
        WinHttpSetTimeouts(s.0, 10_000, 10_000, 15_000, 120_000).map_err(|e| StreamError::Transport(e.to_string()))?;
        let c = Handle::new(WinHttpConnect(s.0, &host, u.nPort, 0)).map_err(|e| StreamError::Transport(e.to_string()))?;
        let r = Handle::new(WinHttpOpenRequest(c.0, w!("POST"), &path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE)).map_err(|e| StreamError::Transport(e.to_string()))?;
        let mut hdrs = String::from("Content-Type: application/json\r\nAccept: text/event-stream\r\n");
        for (k, v) in headers {
            hdrs.push_str(k);
            hdrs.push_str(": ");
            hdrs.push_str(v);
            hdrs.push_str("\r\n");
        }
        let hdrs_wide: Vec<u16> = hdrs.encode_utf16().collect();
        let body_ptr = (!body.is_empty()).then_some(body.as_ptr() as *const c_void);
        let body_len = u32::try_from(body.len()).map_err(|_| StreamError::Transport("request body too large".into()))?;
        WinHttpSendRequest(r.0, Some(&hdrs_wide), body_ptr, body_len, body_len, 0).map_err(|e| StreamError::Transport(e.to_string()))?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).map_err(|e| StreamError::Transport(e.to_string()))?;
        if cancel.load(Ordering::Relaxed) {
            return Err(StreamError::Cancelled);
        }
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())
            .map_err(|e| StreamError::Transport(e.to_string()))?;
        if code != 200 {
            let mut err_body = Vec::new();
            let mut buf = [0u8; 4096];
            const ERR_LIMIT: usize = 64 * 1024;
            while err_body.len() < ERR_LIMIT {
                let mut got = 0u32;
                if WinHttpReadData(r.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut got).is_err() || got == 0 {
                    break;
                }
                let take = (got as usize).min(ERR_LIMIT - err_body.len());
                err_body.extend_from_slice(&buf[..take]);
            }
            return Err(StreamError::Http(code, err_body));
        }
        let mut buf = [0u8; 4096];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(StreamError::Cancelled);
            }
            let mut got = 0u32;
            WinHttpReadData(r.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut got).map_err(|e| StreamError::Transport(e.to_string()))?;
            if cancel.load(Ordering::Relaxed) {
                return Err(StreamError::Cancelled);
            }
            if got == 0 {
                break;
            }
            on_chunk(&buf[..got as usize]);
        }
        Ok(())
    }
}

/// What follows the host in a URL, as the path of a request: `:port` is dropped, a missing path
/// becomes `/` (also before a query), and the `#fragment` is never sent.
fn request_path(rest: &[u16]) -> Vec<u16> {
    let rest = rest.strip_prefix(&[b':' as u16]).map_or(rest, |r| {
        let n = r.iter().take_while(|c| (b'0' as u16..=b'9' as u16).contains(c)).count();
        &r[n..]
    });
    let rest = &rest[..rest.iter().position(|c| *c == b'#' as u16).unwrap_or(rest.len())];
    let mut out = vec![];
    if rest.first() != Some(&(b'/' as u16)) {
        out.push(b'/' as u16);
    }
    out.extend_from_slice(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn path(s: &str) -> String {
        String::from_utf16(&request_path(&s.encode_utf16().collect::<Vec<_>>())).unwrap()
    }
    #[test]
    fn a_missing_path_is_the_root() {
        assert_eq!(path(""), "/");
        assert_eq!(path("?ics=1"), "/?ics=1");
        assert_eq!(path(":8443"), "/");
        assert_eq!(path(":8443?x=1#f"), "/?x=1");
    }
    #[test]
    fn paths_stay_and_fragments_go() {
        assert_eq!(path("/a/b?x=1#frag"), "/a/b?x=1");
        assert_eq!(path(":443/cal.ics#top"), "/cal.ics");
    }
    #[test]
    fn only_https_is_fetched() {
        assert!(fetch("http://example.com/a", 10, |_| {}).is_err());
        assert!(get_with_headers("http://example.com/a", &[("x-test", "1")], 10).is_err());
        assert!(fetch("", 10, |_| {}).is_err());
    }
    #[test]
    fn post_stream_rejects_non_https_and_honors_cancel() {
        let off = AtomicBool::new(false);
        assert!(matches!(post_stream("http://example.com/a", &[], b"{}", &off, |_| {}), Err(StreamError::Transport(_))));
        assert!(matches!(post_stream("", &[], b"{}", &off, |_| {}), Err(StreamError::Transport(_))));
        let on = AtomicBool::new(true);
        assert!(matches!(post_stream("https://example.com/a", &[], b"{}", &on, |_| {}), Err(StreamError::Cancelled)));
    }
}
