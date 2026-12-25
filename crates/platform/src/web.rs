//! Fetching documents, and new versions of the program.
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::E_INVALIDARG;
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

/// Shared WinHTTP session handle (documented thread-safe for concurrent requests).
struct Session(*mut c_void);
// SAFETY: WinHTTP session handles are thread-safe across concurrent `WinHttpConnect` calls.
unsafe impl Send for Session {}
unsafe impl Sync for Session {}

fn session() -> Result<*mut c_void> {
    use std::sync::OnceLock;
    static SESSION: OnceLock<std::result::Result<Session, (HRESULT, String)>> = OnceLock::new();
    let res = SESSION.get_or_init(|| unsafe {
        let agent = HSTRING::from(concat!("Smooth/", env!("CARGO_PKG_VERSION")));
        let p = WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0);
        if p.is_null() {
            let e = Error::from_thread();
            return Err((e.code(), e.message()));
        }
        if let Err(e) = WinHttpSetTimeouts(p, 5000, 5000, 5000, 10000) {
            let _ = WinHttpCloseHandle(p);
            return Err((e.code(), e.message()));
        }
        Ok(Session(p))
    });
    match res {
        Ok(s) => Ok(s.0),
        Err((code, msg)) => Err(Error::new(*code, msg.clone())),
    }
}

const LIMIT: usize = 8 << 20;

pub fn get(url: &str) -> Result<String> {
    fetch(url, LIMIT, |_| {}).map(|b| String::from_utf8_lossy(&b).into_owned())
}
/// The server has answered that there is no such thing.
pub fn missing(e: &Error) -> bool {
    e.code() == status(404)
}
fn status(code: u32) -> HRESULT {
    HRESULT(0x8019_0000u32 as i32 | code as i32)
}

/// Extract host and request path (including query string, excluding `#fragment`) safely.
fn url_parts(url: &str) -> Result<(HSTRING, HSTRING, u16)> {
    let url = url.split('#').next().unwrap_or(url);
    let wide: Vec<u16> = url.encode_utf16().collect();
    if wide.is_empty() {
        return Err(E_INVALIDARG.into());
    }
    unsafe {
        let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, dwExtraInfoLength: u32::MAX, ..Default::default() };
        WinHttpCrackUrl(&wide, 0, &mut u)?;
        // Nothing the shell fetches has a reason to travel unencrypted.
        if u.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS {
            return Err(E_INVALIDARG.into());
        }
        if u.lpszHostName.0.is_null() || u.dwHostNameLength == 0 {
            return Err(E_INVALIDARG.into());
        }
        let start = wide.as_ptr() as usize;
        let end = start + wide.len() * size_of::<u16>();
        let host_ptr = u.lpszHostName.0 as usize;
        let host_len = u.dwHostNameLength as usize;
        if host_ptr < start || host_ptr + host_len * size_of::<u16>() > end {
            return Err(E_INVALIDARG.into());
        }
        let host = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszHostName.0, host_len));
        let path = if !u.lpszUrlPath.0.is_null() && (u.dwUrlPathLength > 0 || u.dwExtraInfoLength > 0) {
            let p_ptr = u.lpszUrlPath.0 as usize;
            let p_len = u.dwUrlPathLength as usize + u.dwExtraInfoLength as usize;
            let extra_ok = u.dwExtraInfoLength == 0 || u.lpszExtraInfo.0 as usize == p_ptr + u.dwUrlPathLength as usize * size_of::<u16>();
            if extra_ok && p_ptr >= start && p_ptr + p_len * size_of::<u16>() <= end {
                let raw = String::from_utf16_lossy(std::slice::from_raw_parts(u.lpszUrlPath.0, p_len));
                if raw.starts_with('/') {
                    HSTRING::from(raw)
                } else {
                    HSTRING::from(format!("/{raw}"))
                }
            } else {
                HSTRING::from("/")
            }
        } else {
            HSTRING::from("/")
        };
        Ok((host, path, u.nPort))
    }
}

/// Not more than `limit` bytes. `so_far` hears how many there are.
pub fn fetch(url: &str, limit: usize, mut so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    let (host, path, port) = url_parts(url)?;
    let s = session()?;
    unsafe {
        // No compression: with it, reading fails on some machines, and the documents are small.
        let c = Handle::new(WinHttpConnect(s, &host, port, 0))?;
        let r = Handle::new(WinHttpOpenRequest(c.0, w!("GET"), &path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        WinHttpSendRequest(r.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
        if code != 200 {
            return Err(Error::new(status(code), format!("HTTP {code}")));
        }
        // Fail fast if Content-Length exceeds limit.
        let (mut content_len, mut cn) = (0u32, 4u32);
        if WinHttpQueryHeaders(r.0, WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut content_len as *mut _ as _), &mut cn, std::ptr::null_mut()).is_ok()
            && content_len as usize > limit
        {
            return Err(Error::new(E_INVALIDARG, "Response exceeds size limit"));
        }
        let mut out = vec![];
        let mut b = [0u8; 16384];
        loop {
            let mut n = 0;
            WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)?;
            if n == 0 {
                break;
            }
            if out.len().saturating_add(n as usize) > limit {
                return Err(Error::new(E_INVALIDARG, "Response exceeds size limit"));
            }
            out.extend_from_slice(&b[..n as usize]);
            so_far(out.len());
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn url_parts_rejects_http_and_strips_fragment() {
        assert!(url_parts("http://example.com/a").is_err());
        assert!(url_parts("").is_err());
        let (host, path, port) = url_parts("https://example.com/path/to?x=1#frag").unwrap();
        assert_eq!(host.to_string(), "example.com");
        assert_eq!(path.to_string(), "/path/to?x=1");
        assert_eq!(port, 443);
        let (host, path, _) = url_parts("https://example.com").unwrap();
        assert_eq!(host.to_string(), "example.com");
        assert_eq!(path.to_string(), "/");
        let (host, path, _) = url_parts("https://example.com?a=1#frag").unwrap();
        assert_eq!(host.to_string(), "example.com");
        assert_eq!(path.to_string(), "/?a=1");
    }
}
