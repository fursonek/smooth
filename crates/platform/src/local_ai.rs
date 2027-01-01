//! A bounded, direct loopback request. No proxy, redirects, DNS, subprocess, or network fallback.
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

const MAX_HEADER: usize = 8192;
const MAX_REQUEST: usize = 16 * 1024;
const WAIT: Duration = Duration::from_secs(18);
fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid local model response")
}

/// The server must provide non-streaming OpenAI-compatible JSON with Content-Length.
pub fn ask(body: &[u8], port: u16, limit: usize, key: &str) -> io::Result<Vec<u8>> {
    if body.len() > MAX_REQUEST || limit > 32 * 1024 || !(16..=128).contains(&key.len()) || !key.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
        return Err(bad());
    }
    let deadline = Instant::now() + WAIT;
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
    s.set_write_timeout(Some(Duration::from_secs(3)))?;
    s.write_all(format!("POST /v1/chat/completions HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {key}\r\nContent-Type: application/json\r\nAccept: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes())?;
    s.write_all(body)?;
    let mut buf = Vec::new();
    let mut chunk = [0; 4096];
    let (start, len) = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            if i > MAX_HEADER {
                return Err(bad());
            }
            let header = std::str::from_utf8(&buf[..i]).map_err(|_| bad())?;
            let mut lines = header.split("\r\n");
            let status = lines.next().ok_or_else(bad)?;
            let mut words = status.split_whitespace();
            if !matches!(words.next(), Some("HTTP/1.1" | "HTTP/1.0")) || words.next() != Some("200") {
                return Err(bad());
            }
            let mut len = None;
            for line in lines {
                let (k, v) = line.split_once(':').ok_or_else(bad)?;
                if k.eq_ignore_ascii_case("transfer-encoding") {
                    return Err(bad());
                }
                if k.eq_ignore_ascii_case("content-length") {
                    if len.is_some() {
                        return Err(bad());
                    }
                    len = Some(v.trim().parse::<usize>().map_err(|_| bad())?);
                }
            }
            let len = len.filter(|n| *n <= limit).ok_or_else(bad)?;
            break (i + 4, len);
        }
        if buf.len() > MAX_HEADER {
            return Err(bad());
        }
        read(&mut s, &mut buf, &mut chunk, deadline)?;
    };
    if buf.len() > start + len {
        return Err(bad());
    }
    while buf.len() < start + len {
        read(&mut s, &mut buf, &mut chunk, deadline)?;
        if buf.len() > start + len {
            return Err(bad());
        }
    }
    Ok(buf.split_off(start))
}
fn read(stream: &mut TcpStream, buf: &mut Vec<u8>, chunk: &mut [u8], deadline: Instant) -> io::Result<()> {
    let timeout = deadline.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()).ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "local model timeout"))?;
    stream.set_read_timeout(Some(timeout))?;
    let n = stream.read(chunk)?;
    if n == 0 {
        return Err(bad());
    }
    buf.extend_from_slice(&chunk[..n]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    fn server(response: &'static [u8], limit: usize) -> io::Result<Vec<u8>> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let thread = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut b = [0u8; 256];
            while !request.ends_with(b"{}") {
                let n = s.read(&mut b).unwrap();
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&b[..n]);
            }
            assert!(request.starts_with(b"POST /v1/chat/completions HTTP/1.1"));
            assert!(String::from_utf8_lossy(&request).contains("Authorization: Bearer test_key_123456789\r\n"));
            s.write_all(response).unwrap();
        });
        let result = ask(b"{}", port, limit, "test_key_123456789");
        thread.join().unwrap();
        result
    }
    #[test]
    fn rejects_bad_key_without_a_connection() {
        assert!(ask(b"{}", 1, 8, "invalid\r\nAuthorization: new").is_err());
        assert!(ask(b"{}", 1, 8, "").is_err());
    }
    #[test]
    fn reads_complete_json_and_rejects_redirects_and_oversize() {
        assert_eq!(server(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}", 8).unwrap(), b"{}");
        assert!(server(b"FAKE 200 OK\r\nContent-Length: 2\r\n\r\n{}", 8).is_err());
        assert!(server(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n", 8).is_err());
        assert!(server(b"HTTP/1.1 302 Found\r\nLocation: https://example.com\r\nContent-Length: 0\r\n\r\n", 8).is_err());
        assert!(server(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n", 8).is_err());
        assert!(server(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n{}", 8).is_err());
        assert!(server(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 1\r\n\r\n{}", 8).is_err());
    }
}
