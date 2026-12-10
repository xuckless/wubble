//! A synchronous client of Chrome's DevTools protocol on the browser's Unix socket: one WebSocket
//! (tungstenite) to the browser endpoint, flat sessions, commands answered in order and events
//! kept until read.

use std::collections::VecDeque;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use tungstenite::handshake::HandshakeError;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::{Message, WebSocket};
#[cfg(windows)]
use uds_windows::UnixStream;

/// How long a command may take before the relay gives up on it.
const COMMAND: Duration = Duration::from_secs(60);
/// How long the owner may take to answer wubble's sheet (Allow or Deny).
pub const APPROVAL: Duration = Duration::from_secs(600);
/// How often a wait reports progress.
pub const BEAT: Duration = Duration::from_secs(5);
/// The largest message: a full-page screenshot, base64.
const LARGEST: usize = 512 << 20;

/// Why the relay cannot reach the browser.
#[derive(Debug)]
pub enum Refused {
    /// Nothing listens at the socket: the browser does not run, or does not host.
    NotHosting,
    /// The socket is not this user's, or not a socket.
    Foreign(String),
    /// The owner refused the connection (wubble's sheet, or Chrome's dialog).
    Denied,
    Failed(String),
}

pub struct Cdp {
    ws: WebSocket<UnixStream>,
    next: u64,
    events: VecDeque<Value>,
    /// False once the connection is gone: the relay forgets it and its sessions.
    alive: bool,
}

/// A socket only this user could have made.
#[cfg(unix)]
fn private_to_me(path: &Path) -> Result<(), Refused> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let meta = stat(path)?;
    // SAFETY: geteuid has no preconditions and cannot fail.
    let me = unsafe { libc::geteuid() };
    if !meta.file_type().is_socket() || meta.uid() != me {
        return Err(Refused::Foreign(format!(
            "{} is not a socket of this user's",
            path.display()
        )));
    }
    Ok(())
}

/// On Windows the user-data directory under `%LOCALAPPDATA%` is the user's alone (its ACL), and the browser checks the
/// peer's user itself: all that is left to see here is that the path is there and no link.
#[cfg(windows)]
fn private_to_me(path: &Path) -> Result<(), Refused> {
    if stat(path)?.file_type().is_symlink() {
        return Err(Refused::Foreign(format!(
            "{} is a link, not Wubble's socket",
            path.display()
        )));
    }
    Ok(())
}

/// What is at `path`, itself and not what a link points to.
fn stat(path: &Path) -> Result<std::fs::Metadata, Refused> {
    std::fs::symlink_metadata(path).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => Refused::NotHosting,
        _ => Refused::Failed(format!("{}: {e}", path.display())),
    })
}

impl Cdp {
    /// Connects to the browser at `path`, naming the agent app `client` for the sheet that asks
    /// its owner. The browser holds the handshake until the owner answers; `beat` is called every
    /// [`BEAT`] meanwhile.
    pub fn connect(
        path: &Path,
        client: Option<&str>,
        beat: &mut dyn FnMut(&str),
    ) -> Result<Cdp, Refused> {
        private_to_me(path)?;
        let stream = UnixStream::connect(path).map_err(|e| match e.kind() {
            io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound => Refused::NotHosting,
            _ => Refused::Failed(format!("{}: {e}", path.display())),
        })?;
        stream
            .set_read_timeout(Some(BEAT))
            .map_err(|e| Refused::Failed(e.to_string()))?;
        let config = WebSocketConfig::default()
            .max_message_size(Some(LARGEST))
            .max_frame_size(Some(LARGEST));
        // No Origin (Chrome refuses a WebSocket with one) and Host: localhost (it serves only
        // IP or localhost hosts).
        let started = Instant::now();
        let url = match client {
            Some(c) => format!("ws://localhost/devtools/browser?client={}", escape(c)),
            None => "ws://localhost/devtools/browser".into(),
        };
        let mut round = tungstenite::client::client_with_config(url.as_str(), stream, Some(config));
        let ws = loop {
            match round {
                Ok((ws, _)) => break ws,
                Err(HandshakeError::Interrupted(mid)) if started.elapsed() < APPROVAL => {
                    beat("waiting for the browser's owner to allow the connection");
                    round = mid.handshake();
                }
                Err(HandshakeError::Interrupted(_)) => {
                    return Err(Refused::Failed(
                        "the browser's owner did not answer in time".into(),
                    ));
                }
                Err(HandshakeError::Failure(tungstenite::Error::Http(r))) if r.status() == 403 => {
                    return Err(Refused::Denied);
                }
                Err(HandshakeError::Failure(tungstenite::Error::Protocol(
                    tungstenite::error::ProtocolError::HandshakeIncomplete,
                ))) => {
                    return Err(Refused::Failed(
                        "the browser closed the connection before its owner answered".into(),
                    ));
                }
                Err(HandshakeError::Failure(e)) => return Err(Refused::Failed(e.to_string())),
            }
        };
        Ok(Cdp {
            ws,
            next: 0,
            events: VecDeque::new(),
            alive: true,
        })
    }

    pub fn alive(&self) -> bool {
        self.alive
    }

    fn lost(&mut self, e: tungstenite::Error) -> String {
        self.alive = false;
        match e {
            tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => {
                "the browser closed the connection (its setting was turned off, or it quit)".into()
            }
            e => format!("the connection to the browser failed: {e}"),
        }
    }

    fn send(&mut self, message: &Value) -> Result<(), String> {
        let sent = self.ws.send(Message::text(message.to_string()));
        sent.map_err(|e| self.lost(e))
    }

    /// One message, or none by `deadline`.
    fn read(&mut self, deadline: Instant) -> Result<Option<Value>, String> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            self.ws
                .get_ref()
                .set_read_timeout(Some(left))
                .map_err(|e| e.to_string())?;
            match self.ws.read() {
                Ok(Message::Text(t)) => {
                    return serde_json::from_str(t.as_str())
                        .map(Some)
                        .map_err(|e| e.to_string());
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                Err(e) => return Err(self.lost(e)),
            }
        }
    }

    /// Sends `method` (on flat session `session`, else to the browser) and returns its result;
    /// events read meanwhile are kept for [`Cdp::event`].
    pub fn call(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        self.call_until(
            session,
            method,
            params,
            Instant::now() + COMMAND,
            &mut || {},
        )
    }

    /// [`Cdp::call`] for a command that may wait for the browser's owner: answered by `deadline`,
    /// `beat` called every [`BEAT`] meanwhile.
    pub fn call_until(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
        deadline: Instant,
        beat: &mut dyn FnMut(),
    ) -> Result<Value, String> {
        self.next += 1;
        let id = self.next;
        let mut message = json!({"id": id, "method": method, "params": params});
        if let Some(s) = session {
            message["sessionId"] = json!(s);
        }
        self.send(&message)?;
        loop {
            let Some(mut m) = self.read(deadline.min(Instant::now() + BEAT))? else {
                if Instant::now() >= deadline {
                    return Err(format!("{method}: the browser did not answer"));
                }
                beat();
                continue;
            };
            if m.get("id").and_then(Value::as_u64) != Some(id) {
                if m.get("method").is_some() {
                    self.events.push_back(m);
                }
                continue;
            }
            if let Some(e) = m.get("error") {
                let message = e.get("message").and_then(Value::as_str).unwrap_or("error");
                return Err(format!("{method}: {message}"));
            }
            return Ok(m["result"].take());
        }
    }

    /// The next event, waiting for one until `deadline`.
    pub fn event(&mut self, deadline: Instant) -> Result<Option<Value>, String> {
        if let Some(e) = self.events.pop_front() {
            return Ok(Some(e));
        }
        while let Some(m) = self.read(deadline)? {
            if m.get("method").is_some() {
                return Ok(Some(m));
            }
        }
        Ok(None)
    }
}

/// `text` as a URL query value: unreserved bytes as they are, every other byte `%XX`.
fn escape(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}
