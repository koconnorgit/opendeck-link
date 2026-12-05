//! Native messaging host for the OpenDeck Link Firefox extension, a browser
//! control point for OpenDeck plugins.
//!
//! Firefox starts this program when the extension connects. It opens a Unix
//! socket, `$XDG_RUNTIME_DIR/opendeck-link/firefox-<pid>.sock`, and relays
//! between programs that connect there and the extension:
//!
//!  - a line `{"op": …}` from a program goes to the extension, and the
//!    extension's answer comes back as one line `{"ok": …}`;
//!  - `{"op":"subscribe"}` is answered here, and from then on that connection
//!    also receives every event the extension pushes (`{"event": …}` lines);
//!  - `{"op":"hello"}` is answered here with the protocol and versions.
//!
//! Run as `opendeck-link-host install` it registers itself with Firefox instead.
//!
//! In host mode stdout carries only native-messaging frames, so nothing here
//! may print to it.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

/// Name Firefox knows this host by; must match `HOST` in the extension.
const HOST_NAME: &str = "opendeck_link";
const EXTENSION_ID: &str = "opendeck-link@koconnorgit";
/// Bumped when a change to the messages would break an existing program.
/// The extension reports its own; programs should check both.
const PROTOCOL: u64 = 1;

type Pending = Arc<Mutex<HashMap<u64, mpsc::Sender<Value>>>>;
/// A client connection's write half, shared between its own replies and event broadcasts.
type Client = Arc<Mutex<UnixStream>>;

/// State shared by the extension reader and the client connections.
#[derive(Default)]
struct Shared {
    pending: Pending,
    subscribers: Mutex<Vec<Client>>,
    /// The extension's `hello`, kept for programs that connect later.
    extension: Mutex<Option<Value>>,
    next_id: AtomicU64,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let outcome = match args.first().map(String::as_str) {
        Some("install") => install(),
        Some("--help" | "-h" | "help") => {
            println!(
                "opendeck-link-host {}\n\n\
                 Started by Firefox for the OpenDeck Link extension; not meant to be run by hand.\n\n\
                 Usage: opendeck-link-host install    register this program with Firefox",
                env!("CARGO_PKG_VERSION")
            );
            Ok(())
        }
        // Firefox passes the manifest path and the extension id.
        _ => serve(),
    };
    if let Err(e) = outcome {
        eprintln!("opendeck-link-host: {e}");
        std::process::exit(1);
    }
}

fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("opendeck-link")
}

fn serve() -> std::io::Result<()> {
    let dir = runtime_dir();
    std::fs::create_dir_all(&dir)?;
    // Named after the Firefox process so the name survives extension reloads,
    // and so a program can tell which browser's audio streams it describes.
    let sock = dir.join(format!("firefox-{}.sock", std::os::unix::process::parent_id()));
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock)?;

    let shared = Arc::new(Shared { next_id: AtomicU64::new(1), ..Shared::default() });

    {
        let shared = shared.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let shared = shared.clone();
                std::thread::spawn(move || {
                    let _ = serve_client(stream, &shared);
                });
            }
        });
    }

    // Messages from the extension arrive on stdin until Firefox closes it.
    let mut stdin = std::io::stdin().lock();
    loop {
        let mut len = [0u8; 4];
        if stdin.read_exact(&mut len).is_err() {
            break;
        }
        let mut body = vec![0u8; u32::from_ne_bytes(len) as usize];
        if stdin.read_exact(&mut body).is_err() {
            break;
        }
        let Ok(msg) = serde_json::from_slice::<Value>(&body) else { continue };
        if msg.get("event").is_some() {
            if msg["event"] == "hello" {
                *shared.extension.lock().unwrap() = Some(msg.clone());
            }
            // A subscriber that has gone away, or stopped reading, is dropped.
            let line = format!("{msg}\n");
            shared
                .subscribers
                .lock()
                .unwrap()
                .retain(|client| client.lock().unwrap().write_all(line.as_bytes()).is_ok());
        } else if let Some(tx) =
            msg["id"].as_u64().and_then(|id| shared.pending.lock().unwrap().remove(&id))
        {
            let _ = tx.send(msg);
        }
    }
    let _ = std::fs::remove_file(&sock);
    Ok(())
}

fn serve_client(stream: UnixStream, shared: &Shared) -> std::io::Result<()> {
    let writer = stream.try_clone()?;
    // So one stalled subscriber can't hold up event delivery to the others.
    writer.set_write_timeout(Some(Duration::from_secs(1)))?;
    let out: Client = Arc::new(Mutex::new(writer));
    let reply = |value: Value| -> std::io::Result<()> { writeln!(out.lock().unwrap(), "{value}") };

    for line in BufReader::new(stream).lines() {
        let mut req: Value = match serde_json::from_str(&line?) {
            Ok(v @ Value::Object(_)) => v,
            _ => {
                reply(json!({ "ok": false, "error": "request must be a JSON object" }))?;
                continue;
            }
        };
        // Two requests are answered here rather than by the extension.
        if req["op"] == "hello" {
            let extension = shared.extension.lock().unwrap().clone();
            reply(json!({ "ok": true, "result": {
                "protocol": PROTOCOL,
                "host": env!("CARGO_PKG_VERSION"),
                "extension": extension.as_ref().map(|e| e["version"].clone()),
                "extension_protocol": extension.as_ref().map(|e| e["protocol"].clone()),
            }}))?;
            continue;
        }
        if req["op"] == "subscribe" {
            let mut subscribers = shared.subscribers.lock().unwrap();
            if !subscribers.iter().any(|s| Arc::ptr_eq(s, &out)) {
                subscribers.push(out.clone());
            }
            drop(subscribers);
            reply(json!({ "ok": true, "result": null }))?;
            continue;
        }

        let id = shared.next_id.fetch_add(1, Ordering::Relaxed);
        req["id"] = id.into();
        let (tx, rx) = mpsc::channel();
        shared.pending.lock().unwrap().insert(id, tx);

        let body = serde_json::to_vec(&req)?;
        {
            let mut stdout = std::io::stdout().lock();
            stdout.write_all(&(body.len() as u32).to_ne_bytes())?;
            stdout.write_all(&body)?;
            stdout.flush()?;
        }

        let mut answer = rx.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| {
            shared.pending.lock().unwrap().remove(&id);
            json!({ "ok": false, "error": "the extension did not answer" })
        });
        // The id is ours, not the program's.
        if let Some(fields) = answer.as_object_mut() {
            fields.remove("id");
        }
        reply(answer)?;
    }
    Ok(())
}

/// Tell Firefox where this program is, so the extension can start it.
fn install() -> std::io::Result<()> {
    let home = PathBuf::from(std::env::var_os("HOME").ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, "HOME is not set")
    })?);
    let exe = std::env::current_exe()?;
    let body = serde_json::to_string_pretty(&json!({
        "name": HOST_NAME,
        "description": "OpenDeck Link native host",
        "path": exe,
        "type": "stdio",
        "allowed_extensions": [EXTENSION_ID],
    }))?;

    // Firefox reads per-user host manifests from ~/.mozilla even when its
    // profiles live in the XDG config dir (checked on Firefox 161; a
    // ~/.mozilla holding only this folder does not move the profiles). The
    // XDG copy is for versions that adopt the newer location.
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    for base in [home.join(".mozilla"), config.join("mozilla")] {
        let dir = base.join("native-messaging-hosts");
        std::fs::create_dir_all(&dir)?;
        let manifest = dir.join(format!("{HOST_NAME}.json"));
        std::fs::write(&manifest, &body)?;
        println!("Wrote {}", manifest.display());
    }
    println!("Firefox will start {} when the extension loads.", exe.display());
    Ok(())
}
