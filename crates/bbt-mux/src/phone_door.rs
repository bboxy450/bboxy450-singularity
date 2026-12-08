// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-Respectful-Slop-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The phone door: seat status, the inbox and steering messages for a paired phone
//! on the tailnet. Most work stays on the Mac; the phone watches and nudges.
//!
//! On only while `<run>/phone/token` exists (64 hex characters, mode 0600). It binds
//! the Mac's Tailscale IPv4 address (100.64.0.0/10), never a LAN or loopback address,
//! and writes the pairing link to `<run>/phone/pair-url`. Delete the token to turn it
//! off; replace it to unpair every phone. Both take effect at the next connection.
//!
//! The wire is newline-delimited JSON, one object per line, at most 64 KiB:
//!
//! ```text
//! phone → {"hello":{"token":"<hex>","device":"iPhone"}}   mac → {"hello":{"host":"<name>"}}
//! phone → {"questions":{}}                                mac → {"questions":[InboxQuestion…]}
//! phone → {"answer":{seat,generation,item,op_id,reply}}  mac → {"answer":{"op_id":…,"result":…}}
//! phone → {"seats":{}}                                    mac → {"seats":[SeatRow…]}
//! phone → {"steer":{"seat":…,"text":…}}                   mac → {"steer":{"seat":…,"message":…}}
//!                                                         mac → {"changed":{}}  (page questions)
//!                                                         mac → {"seats":[…]}   (when they change)
//! phone → {"usage":{}}                                    mac → {"usage":{machine,providers,…}}
//!                                                         mac → {"usage":{…}}   (when it changes)
//! phone → {"harness":{"seat":…}}                          mac → {"harness":{"seat":…}}, then a pipe
//! phone → {"blob":{"kind":"image"|"file","len":N,"name":…}} + N raw bytes
//!                                                         mac → {"blob":{"path":…}}
//! ```
//!
//! `usage` is the window's last usage sample (`<run>/usage.json`: each AI tool's limit
//! windows and the machine's load), or `{"available":false}` before the first sample.
//! `harness` turns its connection into a byte pipe to that seat's bboxy450-harness
//! rich socket (`GuiSeat::rich_socket`): the phone runs the harness's own view over
//! it, as the Mac pane does, so it shows and does what that pane can. `blob` stages
//! an upload on the Mac: a PNG into the harness's private image intake directory
//! (deleted after ten minutes; the harness copies it on admission), any other file
//! under `<run>/phone/files`. The reply names the Mac path the phone then refers to.
//!
//! An `InboxQuestion` and a `QuestionAnswerResult` have their `bbt_proto::gui` shapes;
//! a `SeatRow` is `{id,name,role,swarm,swarm_name,harness,rich,activity,title,detail}`
//! (`rich` when the seat has a harness socket to pipe) with `activity` in the
//! `SeatState` wire form (`{"kind":"active"}`, `{"kind":"waiting","waiting":"question"}`).
//! Steering is an operator DM to `seats/<id>/inbox`, as `ctl message dm` sends, issued
//! by `phone:<device>`; the seat reads it as the operator's message. Answers are
//! labelled `Phone (<device>)`, and the harness still applies only the first answer.
//! Nothing else is reachable: no spawn, close, terminal input or settings (operator,
//! 2026-12-07: "see swarms, all harnesses in swarms, if they are bboxy being able to
//! see their output, if not just send the message").

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use ulid::Ulid;

use crate::logic::LogicClient;

/// The port the phone dials on the Mac's tailnet address.
pub const PORT: u16 = 47450;
const MAX_LINE: usize = 64 * 1024;
const MAX_ITEMS: usize = 256;
const MAX_PEERS: usize = 24;
const MAX_IMAGE: u64 = 16 * 1024 * 1024;
const MAX_FILE: u64 = 64 * 1024 * 1024;
const MAX_STEER: usize = bbt_proto::messaging::MAX_TEXT;

/// The listening task; dropping it closes the door.
pub(crate) struct PhoneDoor(tokio::task::JoinHandle<()>);

impl Drop for PhoneDoor {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Request {
    Hello {
        token: String,
        device: String,
    },
    Questions {},
    Seats {},
    Usage {},
    Steer {
        seat: Ulid,
        text: String,
    },
    Answer {
        seat: Ulid,
        generation: u64,
        item: Ulid,
        op_id: Ulid,
        reply: Value,
    },
    Harness {
        seat: Ulid,
    },
    Blob {
        kind: BlobKind,
        len: u64,
        #[serde(default)]
        name: String,
    },
}

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
enum BlobKind {
    Image,
    File,
}

fn token_path(run_dir: &Path) -> PathBuf {
    run_dir.join("phone").join("token")
}

fn read_token(run_dir: &Path) -> Option<String> {
    let token = std::fs::read_to_string(token_path(run_dir)).ok()?;
    let token = token.trim().to_ascii_lowercase();
    (token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit())).then_some(token)
}

/// Equal-time comparison, so a wrong token learns nothing from the reply time.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/// The Mac's Tailscale IPv4 address: the first interface address in 100.64.0.0/10.
pub fn tailscale_ipv4() -> Option<std::net::Ipv4Addr> {
    let mut addrs: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs fills a list we free below; we read only AF_INET entries.
    if unsafe { libc::getifaddrs(&mut addrs) } != 0 {
        return None;
    }
    let mut found = None;
    let mut cursor = addrs;
    while !cursor.is_null() && found.is_none() {
        // SAFETY: cursor walks the list getifaddrs returned and is non-null here.
        let entry = unsafe { &*cursor };
        if !entry.ifa_addr.is_null()
            && i32::from(unsafe { (*entry.ifa_addr).sa_family }) == libc::AF_INET
        {
            // SAFETY: an AF_INET address is a sockaddr_in.
            let sin = unsafe { &*(entry.ifa_addr as *const libc::sockaddr_in) };
            let ip = std::net::Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
            let [a, b, ..] = ip.octets();
            if a == 100 && (64..128).contains(&b) {
                found = Some(ip);
            }
        }
        cursor = entry.ifa_next;
    }
    // SAFETY: addrs came from getifaddrs.
    unsafe { libc::freeifaddrs(addrs) };
    found
}

fn host_name() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: gethostname writes at most buf.len() bytes into buf.
    if unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } != 0 {
        return "Mac".into();
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    let name = String::from_utf8_lossy(&buf[..end]);
    name.trim_end_matches(".local").to_string()
}

/// Open the door when a token exists and the Mac is on a tailnet. `None` means off.
pub(crate) fn start(
    handle: &tokio::runtime::Handle,
    client: LogicClient,
    run_dir: &Path,
) -> Option<PhoneDoor> {
    let token = read_token(run_dir)?;
    let ip = tailscale_ipv4()?;
    let addr = std::net::SocketAddr::from((ip, PORT));
    let listener = match std::net::TcpListener::bind(addr) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("phone door: cannot bind {addr}: {error}");
            return None;
        }
    };
    listener.set_nonblocking(true).ok()?;
    let url = format!(
        "bboxy://pair?host={ip}:{PORT}&token={token}&name={}",
        host_name()
    );
    let pair = run_dir.join("phone").join("pair-url");
    if let Err(error) = std::fs::write(&pair, format!("{url}\n")) {
        eprintln!("phone door: cannot write {}: {error}", pair.display());
    } else {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&pair, std::fs::Permissions::from_mode(0o600));
    }
    let run_dir = run_dir.to_path_buf();
    let task = handle.spawn(async move {
        let Ok(listener) = TcpListener::from_std(listener) else {
            return;
        };
        let slots = std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_PEERS));
        while let Ok((stream, _)) = listener.accept().await {
            let Ok(permit) = slots.clone().try_acquire_owned() else {
                continue;
            };
            let (client, run_dir) = (client.clone(), run_dir.clone());
            tokio::spawn(async move {
                let _permit = permit;
                let _ = serve(stream, client, &run_dir).await;
            });
        }
    });
    Some(PhoneDoor(task))
}

async fn send(write: &mut tokio::net::tcp::OwnedWriteHalf, value: &Value) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    tokio::time::timeout(Duration::from_secs(10), write.write_all(&line))
        .await
        .map_err(|_| std::io::Error::other("phone write timed out"))?
}

async fn read_line(
    read: &mut BufReader<tokio::net::tcp::OwnedReadHalf>,
    line: &mut Vec<u8>,
) -> std::io::Result<bool> {
    line.clear();
    let n = (&mut *read)
        .take(MAX_LINE as u64 + 1)
        .read_until(b'\n', line)
        .await?;
    if line.len() > MAX_LINE {
        return Err(std::io::Error::other("phone line too long"));
    }
    Ok(n > 0)
}

async fn all_questions(client: &LogicClient) -> Result<Vec<Value>, String> {
    let mut items = Vec::new();
    let mut after = None;
    loop {
        let (page, cursor) = client
            .gui_questions(after)
            .await
            .map_err(|e| e.to_string())?;
        items.extend(page.iter().filter_map(|q| serde_json::to_value(q).ok()));
        match cursor {
            Some(next) if items.len() < MAX_ITEMS && Some(next) != after => after = Some(next),
            _ => return Ok(items),
        }
    }
}

/// Open seats as the phone shows them, in the order the Mac lists them.
async fn seat_rows(client: &LogicClient) -> Result<Vec<Value>, String> {
    let seats = client.gui_seats().await.map_err(|e| e.to_string())?;
    let origin = crate::mcp::Origin {
        door: crate::mcp::Door::Ctl,
        issued_by: Some("phone".into()),
    };
    let swarms = match client
        .gui_swarm(bbt_proto::GuiAction::SwarmList { id: Ulid::new() }, origin)
        .await
    {
        Ok(bbt_proto::GuiReply::Swarms { records, .. }) => records,
        _ => Vec::new(),
    };
    let swarm_name = |id: Ulid| {
        swarms
            .iter()
            .find(|swarm| swarm.id == id)
            .and_then(|swarm| swarm.name.clone().or_else(|| swarm.workdir.clone()))
            .unwrap_or_default()
    };
    Ok(seats
        .into_iter()
        .filter(|seat| seat.record.lifecycle == bbt_proto::registry::Lifecycle::Open)
        .map(|seat| {
            let state = serde_json::to_value(&seat.state).unwrap_or(Value::Null);
            json!({
                "id": seat.record.id,
                "name": seat.record.name,
                "role": seat.record.role.name,
                "swarm": seat.record.swarm,
                "swarm_name": swarm_name(seat.record.swarm),
                "harness": seat.record.harness_kind,
                "rich": seat.rich_socket.is_some(),
                "activity": state.get("activity").cloned().unwrap_or(Value::Null),
                "title": seat.state.title,
                "detail": seat.state.detail,
            })
        })
        .collect())
}

async fn steer(client: &LogicClient, device: &str, seat: Ulid, text: String) -> Value {
    let text = text.trim().to_string();
    if text.is_empty() || text.len() > MAX_STEER {
        return json!({"steer":{"seat":seat,"error":"message must be 1 to 16384 bytes"}});
    }
    let swarm = match client.gui_seats().await {
        Ok(seats) => seats
            .iter()
            .find(|s| {
                s.record.id == seat && s.record.lifecycle == bbt_proto::registry::Lifecycle::Open
            })
            .map(|s| s.record.swarm),
        Err(error) => return json!({"steer":{"seat":seat,"error":error.to_string()}}),
    };
    let Some(swarm) = swarm else {
        return json!({"steer":{"seat":seat,"error":"no open seat with that id"}});
    };
    let message = bbt_proto::messaging::SendRequest::text(format!("seats/{seat}/inbox"), text);
    let id = message.id;
    let origin = crate::mcp::Origin {
        door: crate::mcp::Door::Ctl,
        issued_by: Some(format!("phone:{device}")),
    };
    match client
        .gui_messaging(
            id,
            swarm,
            bbt_proto::messaging::Request::Send { message },
            origin,
        )
        .await
    {
        Ok(_) => json!({"steer":{"seat":seat,"message":id}}),
        Err(error) => json!({"steer":{"seat":seat,"error":error.to_string()}}),
    }
}

/// The window's last usage sample, as the phone shows it. Absent or unreadable is
/// "not available", never an error that ends the connection.
fn usage(run_dir: &Path) -> Value {
    const MAX: u64 = 256 * 1024;
    let path = run_dir.join("usage.json");
    let sample = std::fs::metadata(&path)
        .ok()
        .filter(|meta| meta.len() <= MAX)
        .and_then(|_| std::fs::read(&path).ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .filter(Value::is_object);
    sample.unwrap_or_else(|| json!({"available": false}))
}

/// The harness's private image intake directory (`store/intake.rs` in bboxy450-harness):
/// `/tmp/bboxy450-harness-intake-<euid>`, mode 0700, files named by a ULID, mode 0600.
fn image_intake() -> PathBuf {
    // SAFETY: geteuid has no preconditions.
    PathBuf::from("/tmp").join(format!("bboxy450-harness-intake-{}", unsafe {
        libc::geteuid()
    }))
}

fn private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let meta = std::fs::symlink_metadata(dir)?;
    // SAFETY: geteuid has no preconditions.
    if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0 {
        return Err(std::io::Error::other("upload directory is not private"));
    }
    Ok(())
}

/// Where an upload lands. A file keeps a safe form of its name after a fresh ULID.
fn blob_path(run_dir: &Path, kind: BlobKind, name: &str) -> std::io::Result<PathBuf> {
    let id = Ulid::new();
    match kind {
        BlobKind::Image => {
            let dir = image_intake();
            private_dir(&dir)?;
            Ok(dir.canonicalize()?.join(id.to_string()))
        }
        BlobKind::File => {
            let dir = run_dir.join("phone").join("files");
            private_dir(&dir)?;
            let name: String = name
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .chars()
                .filter(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' '))
                .take(96)
                .collect();
            let name = name.trim_matches(['.', ' ']);
            Ok(dir.join(if name.is_empty() {
                id.to_string()
            } else {
                format!("{id}-{name}")
            }))
        }
    }
}

/// Read exactly `len` upload bytes into a new private file and name it.
async fn receive_blob(
    read: &mut BufReader<tokio::net::tcp::OwnedReadHalf>,
    run_dir: &Path,
    kind: BlobKind,
    len: u64,
    name: &str,
) -> std::io::Result<Value> {
    let limit = if kind == BlobKind::Image {
        MAX_IMAGE
    } else {
        MAX_FILE
    };
    if len == 0 || len > limit {
        // The bytes that follow cannot be skipped safely: close the connection.
        return Err(std::io::Error::other("upload size out of range"));
    }
    let mut bytes = vec![0u8; len as usize];
    tokio::time::timeout(Duration::from_secs(120), read.read_exact(&mut bytes))
        .await
        .map_err(|_| std::io::Error::other("upload timed out"))??;
    if kind == BlobKind::Image && !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok(json!({"blob":{"error":"an image upload must be a PNG"}}));
    }
    let path = blob_path(run_dir, kind, name)?;
    let target = path.clone();
    tokio::task::spawn_blocking(move || {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&target)?;
        file.write_all(&bytes)
    })
    .await
    .map_err(std::io::Error::other)??;
    if kind == BlobKind::Image {
        // The harness copies an admitted image into its session store; the staged
        // file is ours to remove.
        let staged = path.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(600)).await;
            let _ = tokio::fs::remove_file(staged).await;
        });
    }
    Ok(json!({"blob":{"path":path}}))
}

/// Become a byte pipe between the phone and one seat's harness socket.
async fn pipe_harness(
    mut read: BufReader<tokio::net::tcp::OwnedReadHalf>,
    mut write: tokio::net::tcp::OwnedWriteHalf,
    client: &LogicClient,
    seat: Ulid,
) -> std::io::Result<()> {
    let socket = match client.gui_seats().await {
        Ok(seats) => seats
            .into_iter()
            .find(|s| {
                s.record.id == seat && s.record.lifecycle == bbt_proto::registry::Lifecycle::Open
            })
            .and_then(|s| s.rich_socket),
        Err(_) => None,
    };
    let harness = match socket {
        Some(path) => tokio::net::UnixStream::connect(path).await.ok(),
        None => None,
    };
    let Some(harness) = harness else {
        return send(
            &mut write,
            &json!({"harness":{"seat":seat,"error":"no harness output for that seat"}}),
        )
        .await;
    };
    send(&mut write, &json!({"harness":{"seat":seat}})).await?;
    let (mut from_harness, mut to_harness) = harness.into_split();
    // Either direction ending ends the pipe; the phone reconnects from its cursor.
    tokio::select! {
        result = tokio::io::copy(&mut read, &mut to_harness) => result.map(drop),
        result = tokio::io::copy(&mut from_harness, &mut write) => result.map(drop),
    }
}

async fn serve(stream: TcpStream, client: LogicClient, run_dir: &Path) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read);
    let mut line = Vec::new();

    // Admission: the first line must carry the current token, within ten seconds.
    let hello =
        tokio::time::timeout(Duration::from_secs(10), read_line(&mut read, &mut line)).await;
    let device = match (hello, read_token(run_dir)) {
        (Ok(Ok(true)), Some(expected)) => match serde_json::from_slice::<Request>(&line) {
            Ok(Request::Hello { token, device })
                if same(&token.to_ascii_lowercase(), &expected) =>
            {
                device
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(64)
                    .collect::<String>()
            }
            _ => {
                send(
                    &mut write,
                    &json!({"error":"phone not paired with this Mac"}),
                )
                .await?;
                return Ok(());
            }
        },
        _ => return Ok(()),
    };
    send(&mut write, &json!({"hello":{"host":host_name()}})).await?;

    let by = bbt_proto::gui::QuestionClient {
        name: format!("Phone ({device})"),
        key: "phone:paired".into(),
    };
    let mut notices = client.inbox_notices.subscribe();
    let mut answers = tokio::task::JoinSet::new();
    // Seats are sent on request, then again whenever their rows change.
    let mut watching: Option<Vec<Value>> = None;
    let mut watching_usage: Option<Value> = None;
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            more = read_line(&mut read, &mut line) => {
                if !more? { return Ok(()); }
                match serde_json::from_slice::<Request>(&line) {
                    Ok(Request::Questions {}) => {
                        let reply = match all_questions(&client).await {
                            Ok(items) => json!({"questions": items}),
                            Err(error) => json!({"error": error}),
                        };
                        send(&mut write, &reply).await?;
                    }
                    Ok(Request::Seats {}) => {
                        let reply = match seat_rows(&client).await {
                            Ok(rows) => {
                                watching = Some(rows.clone());
                                json!({"seats": rows})
                            }
                            Err(error) => json!({"error": error}),
                        };
                        send(&mut write, &reply).await?;
                    }
                    Ok(Request::Usage {}) => {
                        let sample = usage(run_dir);
                        send(&mut write, &json!({"usage": sample})).await?;
                        watching_usage = Some(sample);
                    }
                    Ok(Request::Steer { seat, text }) => {
                        let reply = steer(&client, &device, seat, text).await;
                        send(&mut write, &reply).await?;
                    }
                    Ok(Request::Answer { seat, generation, item, op_id, reply }) => {
                        if answers.len() >= 8 {
                            send(&mut write, &json!({"answer":{"op_id":op_id,"error":"busy; retry the same op_id"}})).await?;
                            continue;
                        }
                        let (client, by) = (client.clone(), by.clone());
                        answers.spawn(async move {
                            let request = crate::logic::inbox::AnswerRequest { seat, generation, item, op: op_id, reply, by };
                            (op_id, client.gui_answer(request).await)
                        });
                    }
                    Ok(Request::Harness { seat }) => {
                        return pipe_harness(read, write, &client, seat).await;
                    }
                    Ok(Request::Blob { kind, len, name }) => {
                        let reply = receive_blob(&mut read, run_dir, kind, len, &name).await?;
                        send(&mut write, &reply).await?;
                    }
                    Ok(Request::Hello { .. }) | Err(_) => {
                        send(&mut write, &json!({"error":"expected questions or answer"})).await?;
                    }
                }
            }
            Some(done) = answers.join_next(), if !answers.is_empty() => {
                let Ok((op_id, outcome)) = done else { continue };
                let reply = match outcome {
                    Ok(result) => json!({"answer":{"op_id":op_id,"result":result}}),
                    Err(error) => json!({"answer":{"op_id":op_id,"error":error.to_string()}}),
                };
                send(&mut write, &reply).await?;
            }
            _ = tick.tick(), if watching.is_some() || watching_usage.is_some() => {
                if watching.is_some()
                    && let Ok(rows) = seat_rows(&client).await
                    && watching.as_ref() != Some(&rows)
                {
                    send(&mut write, &json!({"seats": rows})).await?;
                    watching = Some(rows);
                }
                if watching_usage.is_some() {
                    let sample = usage(run_dir);
                    if watching_usage.as_ref() != Some(&sample) {
                        send(&mut write, &json!({"usage": sample})).await?;
                        watching_usage = Some(sample);
                    }
                }
            }
            notice = notices.recv() => {
                match notice {
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        send(&mut write, &json!({"changed":{}})).await?;
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return Ok(()),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_must_be_64_hex_and_compares_exactly() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_token(dir.path()), None);
        std::fs::create_dir(dir.path().join("phone")).unwrap();
        std::fs::write(token_path(dir.path()), "abc\n").unwrap();
        assert_eq!(
            read_token(dir.path()),
            None,
            "short token keeps the door shut"
        );
        let token = "AB".repeat(32);
        std::fs::write(token_path(dir.path()), format!("{token}\n")).unwrap();
        let read = read_token(dir.path()).unwrap();
        assert_eq!(read, "ab".repeat(32));
        assert!(same(&read, &"ab".repeat(32)));
        assert!(!same(&read, &"ab".repeat(31)));
        assert!(!same(&read, &format!("{}ac", "ab".repeat(31))));
    }

    #[test]
    fn requests_parse_as_the_wire_documents() {
        let hello: Request =
            serde_json::from_str(r#"{"hello":{"token":"t","device":"iPhone"}}"#).unwrap();
        assert!(matches!(hello, Request::Hello { device, .. } if device == "iPhone"));
        assert!(matches!(
            serde_json::from_str(r#"{"questions":{}}"#).unwrap(),
            Request::Questions {}
        ));
        let answer = format!(
            r#"{{"answer":{{"seat":"{0}","generation":2,"item":"{0}","op_id":"{0}","reply":"deny"}}}}"#,
            Ulid::nil()
        );
        assert!(matches!(
            serde_json::from_str(&answer).unwrap(),
            Request::Answer { generation: 2, .. }
        ));
        assert!(matches!(
            serde_json::from_str(r#"{"seats":{}}"#).unwrap(),
            Request::Seats {}
        ));
        let steer = format!(
            r#"{{"steer":{{"seat":"{}","text":"stop and summarise"}}}}"#,
            Ulid::nil()
        );
        assert!(
            matches!(serde_json::from_str(&steer).unwrap(), Request::Steer { text, .. } if text == "stop and summarise")
        );
        assert!(matches!(
            serde_json::from_str(r#"{"usage":{}}"#).unwrap(),
            Request::Usage {}
        ));
        let harness = format!(r#"{{"harness":{{"seat":"{}"}}}}"#, Ulid::nil());
        assert!(matches!(
            serde_json::from_str(&harness).unwrap(),
            Request::Harness { .. }
        ));
        assert!(matches!(
            serde_json::from_str(r#"{"blob":{"kind":"image","len":9}}"#).unwrap(),
            Request::Blob {
                kind: BlobKind::Image,
                len: 9,
                ..
            }
        ));
        for other in [r#"{"spawn":{}}"#, r#"{"input":{}}"#, r#"{"close":{}}"#] {
            assert!(
                serde_json::from_str::<Request>(other).is_err(),
                "{other} is not reachable"
            );
        }
    }

    #[test]
    fn uploaded_files_keep_a_safe_name_under_the_private_phone_directory() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("phone")).unwrap();
        let path = blob_path(dir.path(), BlobKind::File, "../../etc/pass wd?.pdf").unwrap();
        assert_eq!(
            path.parent().unwrap(),
            dir.path().join("phone").join("files")
        );
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.ends_with("-pass wd.pdf"), "{name}");
        let bare = blob_path(dir.path(), BlobKind::File, "..").unwrap();
        assert!(
            bare.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .parse::<Ulid>()
                .is_ok()
        );
        use std::os::unix::fs::MetadataExt;
        let mode = std::fs::metadata(path.parent().unwrap()).unwrap().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn usage_is_the_window_sample_or_plainly_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(usage(dir.path()), json!({"available": false}));
        std::fs::write(dir.path().join("usage.json"), "not json").unwrap();
        assert_eq!(usage(dir.path()), json!({"available": false}));
        let sample =
            json!({"machine":{"cpu":32},"providers":{"claude":{"used":77}},"sampled_at":7});
        std::fs::write(dir.path().join("usage.json"), sample.to_string()).unwrap();
        assert_eq!(usage(dir.path()), sample);
    }

    /// A loopback pair standing in for the phone's connection.
    async fn pair() -> (TcpStream, BufReader<tokio::net::tcp::OwnedReadHalf>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let phone = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (door, _) = listener.accept().await.unwrap();
        (phone, BufReader::new(door.into_split().0))
    }

    #[tokio::test]
    async fn an_upload_lands_whole_in_a_private_file_and_the_next_line_still_parses() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("phone")).unwrap();
        let (mut phone, mut read) = pair().await;
        phone.write_all(b"notes for the seat").await.unwrap();
        phone.write_all(b"{\"seats\":{}}\n").await.unwrap();
        let reply = receive_blob(&mut read, dir.path(), BlobKind::File, 18, "notes.txt")
            .await
            .unwrap();
        let path = PathBuf::from(reply["blob"]["path"].as_str().unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), b"notes for the seat");
        use std::os::unix::fs::MetadataExt;
        assert_eq!(std::fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        // Exactly `len` bytes were taken: the request after the upload is intact.
        let mut line = Vec::new();
        assert!(read_line(&mut read, &mut line).await.unwrap());
        assert!(matches!(
            serde_json::from_slice(&line).unwrap(),
            Request::Seats {}
        ));
    }

    #[tokio::test]
    async fn an_image_upload_must_be_a_png_and_sizes_are_bounded() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("phone")).unwrap();
        let (mut phone, mut read) = pair().await;
        phone.write_all(b"GIF89a....").await.unwrap();
        let reply = receive_blob(&mut read, dir.path(), BlobKind::Image, 10, "")
            .await
            .unwrap();
        assert_eq!(reply["blob"]["error"], "an image upload must be a PNG");
        for len in [0, MAX_IMAGE + 1] {
            assert!(
                receive_blob(&mut read, dir.path(), BlobKind::Image, len, "")
                    .await
                    .is_err(),
                "{len} bytes closes the connection"
            );
        }
        assert!(
            receive_blob(&mut read, dir.path(), BlobKind::File, MAX_FILE + 1, "x")
                .await
                .is_err()
        );
    }

    #[test]
    fn only_tailnet_addresses_qualify() {
        if let Some(ip) = tailscale_ipv4() {
            let [a, b, ..] = ip.octets();
            assert_eq!(a, 100);
            assert!((64..128).contains(&b));
        }
    }
}
