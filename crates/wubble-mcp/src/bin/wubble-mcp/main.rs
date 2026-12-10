//! `wubble-mcp`: wubble's agent sessions for an agent app. MCP on stdio (the app starts it, as
//! `npx -y wubble-mcp` does), Chrome's DevTools protocol on the running browser's private socket
//! (`<user-data-dir>/mcp.sock`, there while Settings > Agents (MCP) > Host wubble's MCP server is
//! on). It never starts the browser, never edits a config and makes no network request; it appends one line per call
//! (tool, site, outcome, never an argument) to `mcp-activity.jsonl` beside the socket, for Agent activity.
//!
//! The protocol is answered at once; tool calls run one at a time, in order, on a thread of
//! their own. When stdin closes, the sessions' tabs close and the relay exits.

mod cdp;
mod exec;
mod log;

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, mpsc};

use serde_json::Value;
use wubble_mcp::activity::Entry;
use wubble_mcp::session::socket_path;
use wubble_mcp::{AgentCall, CallId, Incoming, LineFramer, Peer, encode_line, tool_response};

const USAGE: &str = "wubble-mcp: Wubble's agent sessions, for an agent app (MCP on stdio).

usage: wubble-mcp [--profile DIR]

  --profile DIR  the browser's user-data directory, when not the default
                 ($WUBBLE_CONFIG_HOME/wubble, $XDG_CONFIG_HOME/wubble or ~/.config/wubble;
                 macOS: ~/Library/Application Support/Wubble;
                 Windows: %LOCALAPPDATA%\\Wubble\\User Data)

The running Wubble must host agent sessions: Settings > Agents (MCP) > Host Wubble's MCP server.
Each connection waits for its owner to allow it in the browser.";

/// Stdout, one message per line, from either thread.
#[derive(Default)]
pub struct Out(Mutex<()>);

impl Out {
    pub fn send(&self, message: &Value) {
        let _held = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = io::stdout().lock();
        // a closed stdout ends the relay with stdin
        _ = out.write_all(encode_line(message).as_bytes());
        _ = out.flush();
    }
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut profile: Option<PathBuf> = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("wubble-mcp {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "--profile" => profile = args.next().map(PathBuf::from),
            _ => match a.strip_prefix("--profile=") {
                Some(p) => profile = Some(PathBuf::from(p)),
                None => {
                    eprintln!("wubble-mcp: unknown argument {a:?}\n\n{USAGE}");
                    return ExitCode::from(2);
                }
            },
        }
    }
    let socket = socket_path(profile.as_deref(), |k| std::env::var(k).ok());
    let out = Arc::new(Out::default());
    let (calls, queue) = mpsc::channel::<(CallId, AgentCall, Option<String>)>();
    let worker = {
        let out = out.clone();
        std::thread::spawn(move || {
            let log = log::Log::open(socket.as_deref());
            let mut exec = exec::Exec::new(socket, out.clone());
            for (id, call, client) in queue {
                exec.client = client;
                let result = exec.run(&id, call.clone());
                log.append(&Entry::of(
                    &call,
                    exec.client.as_deref(),
                    log::now_ms(),
                    &result,
                ));
                out.send(&tool_response(&id, &result));
            }
            exec.close();
        })
    };
    let mut peer = Peer::default();
    let mut framer = LineFramer::default();
    let mut stdin = io::stdin().lock();
    let mut buf = vec![0u8; 64 << 10];
    loop {
        let n = match stdin.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        for line in framer.push(&buf[..n]) {
            let Ok(line) = line else {
                eprintln!("wubble-mcp: dropped a line too long or not UTF-8");
                continue;
            };
            match peer.handle(&line) {
                Incoming::Reply(reply) => out.send(&reply),
                Incoming::Call { id, call } => {
                    _ = calls.send((id, call, peer.client().map(str::to_owned)));
                }
                Incoming::Ignore => {}
            }
        }
    }
    drop(calls);
    _ = worker.join();
    ExitCode::SUCCESS
}
