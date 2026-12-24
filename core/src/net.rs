//! HTTP and WebSocket, just enough of each to talk to a browser's debugging port.
//!
//! The only address in this file is the constant `127.0.0.1`. Callers choose a port and a path;
//! there is no way to name a host, so there is nothing a response could say that would make the
//! plugin connect somewhere else. These are plain sockets, so no system proxy sees them either.

use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::{Duration, Instant},
};

use crate::util::base64;

/// Windows retries a refused loopback connection for two seconds before saying so. The port is
/// closed for the first stretch of every launch, and a listening one answers at once.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
/// How long one whole exchange may take, however the bytes are spread over it.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(8);

const MAX_HEAD: u64 = 16 * 1024;
const MAX_MESSAGE: usize = 8 * 1024 * 1024;

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

/// A loopback socket whose reads and writes all fail once the deadline has passed.
struct Loopback {
    stream: TcpStream,
    deadline: Instant,
}

impl Loopback {
    fn connect(port: u16) -> io::Result<Self> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let stream = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)?;
        stream.set_nodelay(true)?;
        Ok(Self {
            stream,
            deadline: Instant::now() + EXCHANGE_TIMEOUT,
        })
    }

    fn remaining(&self) -> io::Result<Duration> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(left.max(Duration::from_millis(1)))
    }
}

impl Read for Loopback {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(Some(self.remaining()?))?;
        self.stream.read(buffer)
    }
}

impl Write for Loopback {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.stream.set_write_timeout(Some(self.remaining()?))?;
        self.stream.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

/// The status and headers of a response, read up to the blank line and no further.
struct Head {
    status: u16,
    headers: Vec<(String, String)>,
}

impl Head {
    fn read(from: &mut impl BufRead) -> io::Result<Self> {
        let mut limited = from.take(MAX_HEAD);
        let mut line = || {
            let mut line = String::new();
            limited.read_line(&mut line)?;
            match line.strip_suffix('\n') {
                Some(l) => Ok(l.trim_end().to_owned()),
                None => Err(bad("the response headers are cut short or too long")),
            }
        };
        let first = line()?;
        let status = first
            .strip_prefix("HTTP/1.")
            .and_then(|rest| rest.split(' ').nth(1))
            .and_then(|code| code.parse().ok())
            .ok_or_else(|| bad("that is not an HTTP response"))?;
        let mut headers = Vec::new();
        loop {
            let line = line()?;
            if line.is_empty() {
                return Ok(Self { status, headers });
            }
            if let Some((name, value)) = line.split_once(':') {
                headers.push((name.to_ascii_lowercase(), value.trim().to_owned()));
            }
        }
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// `path` goes into a request line, so it is only ever a constant or something checked first.
fn request(port: u16, path: &str, extra: &str) -> io::Result<(Head, BufReader<Loopback>)> {
    debug_assert!(path.starts_with('/') && !path.contains(|c: char| c <= ' '));
    let mut socket = Loopback::connect(port)?;
    // No Origin header. A browser always sends one, and Chromium refuses the upgrade when it
    // sees one it was not told to allow, which keeps web pages away from this port.
    let head = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{extra}\r\n");
    socket.write_all(head.as_bytes())?;
    let mut reader = BufReader::with_capacity(16 * 1024, socket);
    Ok((Head::read(&mut reader)?, reader))
}

/// Fetches a small text body.
pub fn get(port: u16, path: &str) -> io::Result<String> {
    let (head, reader) = request(port, path, "Connection: close\r\n")?;
    if head.status != 200 {
        return Err(bad(&format!("HTTP {}", head.status)));
    }
    if head.get("transfer-encoding").is_some() {
        return Err(bad("the response is chunked, which this port never does"));
    }
    let length = match head.get("content-length") {
        Some(v) => Some(v.parse::<usize>().map_err(|_| bad("bad content length"))?),
        None => None,
    };
    if length.is_some_and(|l| l > MAX_MESSAGE) {
        return Err(bad("the response is too large"));
    }
    let limit = length.unwrap_or(MAX_MESSAGE + 1);
    let mut body = Vec::new();
    reader.take(limit as u64).read_to_end(&mut body)?;
    if length.is_some_and(|l| l != body.len()) || body.len() > MAX_MESSAGE {
        return Err(bad("the response is cut short or too large"));
    }
    String::from_utf8(body).map_err(|_| bad("the response is not UTF-8"))
}

/// Random bytes for WebSocket keys and masks, from the seed the operating system gives every hash
/// map. The protocol wants these unpredictable to scripts in a page, not secret.
fn random() -> [u8; 8] {
    RandomState::new().build_hasher().finish().to_le_bytes()
}

const TEXT: u8 = 1;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

pub struct WebSocket {
    socket: BufReader<Loopback>,
}

impl WebSocket {
    pub fn connect(port: u16, path: &str) -> io::Result<Self> {
        let key = base64(&[random(), random()].concat());
        let extra = format!(
            "Upgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n"
        );
        let (head, socket) = request(port, path, &extra)?;
        if head.status != 101 {
            return Err(bad(&format!(
                "the upgrade was refused, HTTP {}",
                head.status
            )));
        }
        if head.get("sec-websocket-accept") != Some(accept_for(&key).as_str()) {
            return Err(bad("that is not a WebSocket server"));
        }
        Ok(Self { socket })
    }

    /// Starts a new exchange: everything until the next call to this shares one deadline.
    pub fn begin(&mut self) {
        self.socket.get_mut().deadline = Instant::now() + EXCHANGE_TIMEOUT;
    }

    pub fn send(&mut self, text: &str) -> io::Result<()> {
        self.frame(TEXT, text.as_bytes())
    }

    fn frame(&mut self, opcode: u8, payload: &[u8]) -> io::Result<()> {
        let [a, b, c, d, ..] = random();
        let mask = [a, b, c, d];
        let mut out = Vec::with_capacity(payload.len() + 14);
        out.push(0x80 | opcode);
        match payload.len() {
            n @ 0..=125 => out.push(0x80 | n as u8),
            n @ 126..=0xffff => {
                out.push(0x80 | 126);
                out.extend_from_slice(&(n as u16).to_be_bytes());
            }
            n => {
                out.push(0x80 | 127);
                out.extend_from_slice(&(n as u64).to_be_bytes());
            }
        }
        out.extend_from_slice(&mask);
        out.extend(payload.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m));
        self.socket.get_mut().write_all(&out)
    }

    /// The next whole text message, with fragments joined and pings answered.
    pub fn receive(&mut self) -> io::Result<String> {
        let mut message = Vec::new();
        let mut started = false;
        loop {
            let [first, second] = self.read_array()?;
            let (last, opcode) = (first & 0x80 != 0, first & 0x0f);
            if first & 0x70 != 0 || second & 0x80 != 0 {
                return Err(bad("malformed WebSocket frame"));
            }
            let length = match second {
                126 => u64::from(u16::from_be_bytes(self.read_array()?)),
                127 => u64::from_be_bytes(self.read_array()?),
                n => u64::from(n),
            };

            if opcode >= CLOSE {
                if !last || length > 125 {
                    return Err(bad("malformed WebSocket control frame"));
                }
                let mut payload = vec![0; length as usize];
                self.socket.read_exact(&mut payload)?;
                match opcode {
                    PING => self.frame(PONG, &payload)?,
                    PONG => {}
                    _ => return Err(bad("the debugger closed the connection")),
                }
                continue;
            }

            // A message is one text frame followed by continuations, which have opcode 0.
            if opcode != if started { 0 } else { TEXT } {
                return Err(bad("unexpected WebSocket frame"));
            }
            started = true;
            if length > (MAX_MESSAGE - message.len()) as u64 {
                return Err(bad("the message is too large"));
            }
            // Grows as bytes arrive, so a length on its own never allocates anything.
            let before = message.len();
            (&mut self.socket).take(length).read_to_end(&mut message)?;
            if (message.len() - before) as u64 != length {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            if last {
                return String::from_utf8(message).map_err(|_| bad("the message is not UTF-8"));
            }
        }
    }

    fn read_array<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut bytes = [0; N];
        self.socket.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

impl Drop for WebSocket {
    fn drop(&mut self) {
        // 1000, a normal closure. Nothing waits for the answer.
        let _ = self.frame(CLOSE, &1000u16.to_be_bytes());
    }
}

/// What a WebSocket server has to answer a key with (RFC 6455, 4.2.2).
fn accept_for(key: &str) -> String {
    base64(&sha1(
        format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
    ))
}

/// SHA-1, which the WebSocket handshake is defined in terms of. It proves that the other end
/// speaks the protocol and nothing more; no security rests on it, here or in the RFC.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut state = [
        0x6745_2301u32,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0,
    ];
    let mut padded = data.to_vec();
    padded.push(0x80);
    padded.resize(padded.len().next_multiple_of(64), 0);
    if padded.len() - data.len() < 9 {
        padded.resize(padded.len() + 64, 0);
    }
    let end = padded.len() - 8;
    padded[end..].copy_from_slice(&(data.len() as u64 * 8).to_be_bytes());

    for block in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for (word, bytes) in w.iter_mut().zip(block.as_chunks().0) {
            *word = u32::from_be_bytes(*bytes);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = state;
        for (i, word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..20 => (b & c | !b & d, 0x5a82_7999),
                20..40 => (b ^ c ^ d, 0x6ed9_eba1),
                40..60 => (b & c | b & d | c & d, 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6u32),
            };
            let next = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (s, v) in state.iter_mut().zip([a, b, c, d, e]) {
            *s = s.wrapping_add(v);
        }
    }

    let mut out = [0; 20];
    for (bytes, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        bytes.copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread};

    #[test]
    fn sha1_vectors() {
        let hex = |d: &[u8]| sha1(d).map(|b| format!("{b:02x}")).concat();
        assert_eq!(hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        for n in [55, 56, 63, 64, 65, 119, 120] {
            sha1(&vec![b'a'; n]); // every way the padding can fall
        }
        assert_eq!(
            hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
    }

    #[test]
    fn accept_matches_the_rfc() {
        assert_eq!(
            accept_for("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    /// Runs one connection against a server that sends `reply`, with `{accept}` filled in.
    fn serve(
        reply: impl Into<Vec<u8>>,
        after: &'static [u8],
    ) -> (u16, thread::JoinHandle<Vec<u8>>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let reply = reply.into();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut seen = Vec::new();
            let mut byte = [0];
            while !seen.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut byte).unwrap();
                seen.push(byte[0]);
            }
            let text = String::from_utf8(seen.clone()).unwrap();
            let key = text
                .lines()
                .find_map(|l| l.strip_prefix("Sec-WebSocket-Key: "))
                .unwrap_or("");
            let reply = String::from_utf8(reply)
                .unwrap()
                .replace("{accept}", &accept_for(key));
            stream.write_all(reply.as_bytes()).unwrap();
            stream.write_all(after).unwrap();
            let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
            let _ = stream.read_to_end(&mut seen);
            seen
        });
        (port, server)
    }

    const UPGRADE: &str = "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\
                           sec-websocket-accept: {accept}\r\n\r\n";

    #[test]
    fn get_reads_the_body_and_only_the_body() {
        let (port, server) = serve("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n[]", b"junk");
        assert_eq!(get(port, "/json/list").unwrap(), "[]");
        let seen = String::from_utf8(server.join().unwrap()).unwrap();
        assert!(seen.starts_with("GET /json/list HTTP/1.1\r\nHost: 127.0.0.1:"));
        assert!(!seen.to_lowercase().contains("origin"));
    }

    #[test]
    fn get_refuses_what_it_does_not_understand() {
        for reply in [
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_owned(),
            "HTTP/1.1 200 OK\r\nContent-Length: 99999999999\r\n\r\n".to_owned(),
            "HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n".to_owned(),
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n".to_owned(),
            "SSH-2.0-OpenSSH\r\n\r\n".to_owned(),
            format!("HTTP/1.1 200 OK\r\nX: {}\r\n\r\n", "x".repeat(20_000)),
        ] {
            let (port, server) = serve(reply.clone(), b"");
            assert!(get(port, "/json/list").is_err(), "accepted {reply:.60}");
            server.join().unwrap();
        }
    }

    #[test]
    fn the_handshake_has_to_answer_the_key() {
        let (port, server) = serve(UPGRADE.replace("{accept}", "bm90IGl0"), b"");
        assert!(WebSocket::connect(port, "/devtools/page/A").is_err());
        server.join().unwrap();
    }

    #[test]
    fn fragments_are_joined_and_pings_answered() {
        // "Hel", a ping in the middle, then "lo".
        let (port, server) = serve(UPGRADE, b"\x01\x03Hel\x89\x02hi\x80\x02lo");
        let mut ws = WebSocket::connect(port, "/devtools/page/A").unwrap();
        assert_eq!(ws.receive().unwrap(), "Hello");
        drop(ws);
        let seen = server.join().unwrap();
        // The pong, masked, with the ping's payload under the mask.
        let at = seen.windows(2).rposition(|w| w == [0x8a, 0x82]).unwrap();
        let (mask, body) = (&seen[at + 2..at + 6], &seen[at + 6..at + 8]);
        assert_eq!([body[0] ^ mask[0], body[1] ^ mask[1]], *b"hi");
    }

    #[test]
    fn malformed_frames_are_errors() {
        let frames: [&'static [u8]; 9] = [
            b"\x81\x82aaaahi",                           // masked by a server
            b"\xc1\x02hi",                               // a reserved bit
            b"\x80\x02hi",                               // a continuation of nothing
            b"\x01\x01a\x81\x01b",                       // a message inside a message
            b"\x82\x02hi",                               // binary
            b"\x09\x00",                                 // a fragmented ping
            b"\x81\x7f\xff\xff\xff\xff\xff\xff\xff\xff", // eighteen exabytes
            b"\x81\x02\xff\xfe",                         // not UTF-8
            b"\x88\x02\x03\xe8",                         // closed
        ];
        for frame in frames {
            let (port, server) = serve(UPGRADE, frame);
            let mut ws = WebSocket::connect(port, "/devtools/page/A").unwrap();
            assert!(ws.receive().is_err(), "accepted {frame:?}");
            drop(ws);
            server.join().unwrap();
        }
    }
}
