// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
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
//! off; replace it to unpair every phone. Both take effect at the next connection,
//! and the door follows the file within two seconds, so Settings pairs without a
//! restart. It asks for the tailnet address again at every look, so Tailscale starting
//! late or joining another tailnet moves the door, and only a listening door has a
//! pairing link; `<run>/phone/door.json` says `off`, `no_address`, `retrying` (address
//! and bind error) or `listening`. `<run>/phone/clients.json` lists the phones connected now, one row per
//! phone: `{"clients":[{device,address,since_ms,connections}]}`.
//!
//! A verified private test run with a phone/loopback marker uses an ephemeral
//! localhost port. Send mirror routes with a fresh id for a live heartbeat.
//!
//! The wire is newline-delimited JSON, one object per line, at most 64 KiB:
//!
//! ```text
//! Optional mirror v1 admission starts with challenge {nonce,mirror:1}. Verify
//! the signed proof against the pairing URL desktop key before sending hello
//! with mirror:1 and an install slot ULID. Each mirror request carries an id.
//! phone → {"hello":{"token":"<hex>","device":"iPhone"}}   mac → {"hello":{"host":"<name>"}}
//! phone → {"questions":{}}                                mac → {"questions":[InboxQuestion…]}
//! phone → {"answer":{seat,generation,item,op_id,reply}}  mac → {"answer":{"op_id":…,"result":…}}
//! phone → {"seats":{}}                                    mac → {"seats":[SeatRow…],"swarms":[{id,name,cwd}…]}
//! phone → {"steer":{"seat":…,"text":…}}                   mac → {"steer":{"seat":…,"message":…}}
//!                                                         mac → {"changed":{}}  (page questions)
//!                                                         mac → {"seats":[…]}   (when they change)
//! phone → {"usage":{}}                                    mac → {"usage":{machine,providers,…}}
//!                                                         mac → {"usage":{…}}   (when it changes)
//! phone → {"harness":{"seat":…}}                          mac → {"harness":{"seat":…}}, then a pipe
//! phone → {"blob":{"kind":"image"|"file","len":N,"name":…}} + N raw bytes
//!                                                         mac → {"blob":{"path":…}}
//! phone → {"transcribe":{"path":…}}                      mac → {"transcribed":{"text":…}}
//! phone → {"image":{"path":…}}                            mac → {"image":{"len":N}} + N raw bytes
//!                                                     or mac → {"image":{"error":…}}
//! phone → {"artifact":{"swarm":…,"id":…,"revision":N?,"known":N?,"root":…?}} on its own connection
//!                                                         mac → {"artifact":{id,revision,root,digest,len}} + len raw WASM bytes (zero when unchanged)
//! phone → {"catalog":{}}                                  mac → {"catalog":{harnesses,folders,rename_swarm,profiles,default_profile}}
//! phone → {"rename":{op_id,swarm,name}}                  mac → {"done":{op_id,result|error}}
//! phone → {"spawn":{op_id,swarm?,harness,role?,cwd?,profile?}}
//!                                                         mac → {"done":{op_id,result|error}}
//! phone → {"role":{op_id,seat,generation,role}}           mac → {"done":{"op_id":…}}
//! phone → {"close":{op_id,seat}}                          mac → {"done":{"op_id":…}}
//! phone → {"archive":{op_id,swarm}}                       mac → {"done":{"op_id":…}}
//!                                          on refusal, mac → {"done":{"op_id":…,"error":…}}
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
//! a `SeatRow` is `{id,generation,name,role,swarm,swarm_name,harness,rich,activity,title,detail}`
//! (`rich` when the seat has a harness socket to pipe) with `activity` in the
//! `SeatState` wire form (`{"kind":"active"}`, `{"kind":"waiting","waiting":"question"}`).
//! Steering is an operator DM to `seats/<id>/inbox`, as `ctl message dm` sends, issued
//! by `phone:<device>`; the seat reads it as the operator's message. Answers are
//! labelled `Phone (<device>)`, and the harness still applies only the first answer.
//! `transcribe` turns a recording the phone uploaded as a `file` blob (16 kHz mono
//! 16-bit WAV) into text with `bboxy450_audio` (whisper.cpp on this Mac, model in
//! `<data>/whisper`), deletes the recording and answers `{"transcribed":{"text":…}}`
//! or `{"transcribed":{"error":…}}`. Only a file under `<run>/phone/files` is read.
//!
//! The phone also runs the swarm (operator, 2026-12-07: "creation of everything, role
//! changing, swarm creation and deletion"), each through the path the window uses.
//! `catalog` lists each harness with its default and available roles (the Settings
//! role catalog) and the folders swarms already work in. `spawn` is the window's spawn,
//! and the window places the seat as it does a ctl spawn; without `swarm` it starts a
//! new swarm working in `cwd`. Without `cwd` a seat works in its swarm's folder, else
//! the home folder. `role` changes a live seat's role: its process and session stay.
//! `close` is the window's close, so the Mac keeps its undo. `archive` closes the
//! swarm's open seats, then deletes the swarm once their undo windows have passed (at
//! most two minutes). Terminal input, settings, tasks and messaging stay on the Mac.

mod mirror;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bbt_proto::{GuiSeat, gui::WindowSwarm, registry::SwarmRecord};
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
struct ArtifactRequest {
    swarm: Ulid,
    id: Ulid,
    revision: Option<u64>,
    known: Option<u64>,
    root: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Request {
    Mirror(mirror::Query),
    Artifact(ArtifactRequest),
    TaskDocument {
        swarm: Ulid,
        id: Ulid,
    },
    Questions {},
    Seats {},
    Usage {},
    Steer {
        seat: Ulid,
        text: String,
    },
    /// Watch one swarm's Tasks and Chat; a later `board` replaces it.
    Board {
        swarm: Ulid,
    },
    /// A message to every open seat of a swarm.
    Say {
        swarm: Ulid,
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
    Transcribe {
        path: String,
    },
    /// An image a seat named by path on this Mac (`file:///…`, `/…`, `~/…`), so
    /// the phone draws what the desktop draws.
    Image {
        path: String,
    },
    Catalog {},
    Spawn {
        op_id: Ulid,
        #[serde(default)]
        swarm: Option<Ulid>,
        harness: String,
        #[serde(default)]
        role: Option<String>,
        #[serde(default)]
        cwd: Option<String>,
        profile: Option<String>,
    },
    Role {
        op_id: Ulid,
        seat: Ulid,
        generation: u64,
        role: String,
    },
    Close {
        op_id: Ulid,
        seat: Ulid,
    },
    Rename {
        op_id: Ulid,
        swarm: Ulid,
        name: String,
    },
    Archive {
        op_id: Ulid,
        swarm: Ulid,
    },
}

/// One swarm-control request, carried out off the read loop.
enum Control {
    Spawn {
        swarm: Option<Ulid>,
        harness: String,
        role: Option<String>,
        cwd: Option<String>,
        profile: Option<String>,
    },
    Role {
        seat: Ulid,
        generation: u64,
        role: String,
    },
    Close {
        seat: Ulid,
    },
    Rename {
        swarm: Ulid,
        name: String,
    },
    Archive {
        swarm: Ulid,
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

/// One IPv4 interface address as `getifaddrs` reports it.
struct Iface {
    name: String,
    ip: std::net::Ipv4Addr,
    up: bool,
}

/// The tailnet address among `ifaces`: in 100.64.0.0/10 on an interface that is up, a
/// tunnel (`utun*`, `tailscale*`) before any other. Carrier NAT on a physical interface
/// uses the same range, so the range alone does not name the tailnet.
fn pick(ifaces: &[Iface]) -> Option<std::net::Ipv4Addr> {
    let tailnet = |iface: &&Iface| {
        let [a, b, ..] = iface.ip.octets();
        iface.up && a == 100 && (64..128).contains(&b)
    };
    let tunnel =
        |iface: &&Iface| iface.name.starts_with("utun") || iface.name.starts_with("tailscale");
    ifaces
        .iter()
        .filter(tailnet)
        .find(tunnel)
        .or_else(|| ifaces.iter().find(tailnet))
        .map(|iface| iface.ip)
}

/// The Mac's tailnet IPv4 address right now (`pick`). It changes when Tailscale starts,
/// stops or joins another tailnet, so the door asks again instead of remembering it.
pub fn tailscale_ipv4() -> Option<std::net::Ipv4Addr> {
    let mut addrs: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs fills a list we free below; we read only AF_INET entries.
    if unsafe { libc::getifaddrs(&mut addrs) } != 0 {
        return None;
    }
    let mut ifaces = Vec::new();
    let mut cursor = addrs;
    while !cursor.is_null() {
        // SAFETY: cursor walks the list getifaddrs returned and is non-null here.
        let entry = unsafe { &*cursor };
        if !entry.ifa_addr.is_null()
            && i32::from(unsafe { (*entry.ifa_addr).sa_family }) == libc::AF_INET
        {
            // SAFETY: an AF_INET address is a sockaddr_in.
            let sin = unsafe { &*(entry.ifa_addr as *const libc::sockaddr_in) };
            let running = (libc::IFF_UP | libc::IFF_RUNNING) as libc::c_uint;
            ifaces.push(Iface {
                // SAFETY: ifa_name is a NUL-terminated name owned by the list.
                name: unsafe { std::ffi::CStr::from_ptr(entry.ifa_name) }
                    .to_string_lossy()
                    .into_owned(),
                ip: std::net::Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr)),
                up: entry.ifa_flags & running == running,
            });
        }
        cursor = entry.ifa_next;
    }
    // SAFETY: addrs came from getifaddrs.
    unsafe { libc::freeifaddrs(addrs) };
    pick(&ifaces)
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
/// The phones connected now, mirrored to `<run>/phone/clients.json` for Settings.
#[derive(Clone)]
struct Clients {
    path: PathBuf,
    live: std::sync::Arc<std::sync::Mutex<Vec<(u64, Value)>>>,
}

/// One admitted connection; dropping it takes the phone off the list.
struct Joined(Clients, u64);

impl Clients {
    fn new(run_dir: &Path) -> Self {
        let clients = Self {
            path: run_dir.join("phone").join("clients.json"),
            live: Default::default(),
        };
        clients.write(&[]);
        clients
    }
    fn join(&self, device: &str, address: std::net::IpAddr) -> Joined {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let since = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        live.push((
            id,
            json!({"device": device, "address": address.to_string(), "since_ms": since}),
        ));
        self.write(&live);
        Joined(self.clone(), id)
    }
    /// One row per phone: a phone holds a connection for its list and one per open seat.
    fn rows(live: &[(u64, Value)]) -> Vec<Value> {
        let mut rows: Vec<Value> = Vec::new();
        for (_, client) in live {
            let same = |row: &&mut Value| {
                row["device"] == client["device"] && row["address"] == client["address"]
            };
            match rows.iter_mut().find(same) {
                Some(row) => {
                    row["connections"] = json!(row["connections"].as_u64().unwrap_or(1) + 1)
                }
                None => {
                    let mut row = client.clone();
                    row["connections"] = json!(1);
                    rows.push(row);
                }
            }
        }
        rows
    }
    fn write(&self, live: &[(u64, Value)]) {
        // Only where pairing has been set up; an unpaired Mac keeps no phone directory.
        if !self.path.parent().is_some_and(Path::is_dir) {
            return;
        }
        let temp = self.path.with_extension("json.tmp");
        let body = json!({"clients": Self::rows(live)}).to_string();
        if std::fs::write(&temp, body).is_ok() {
            let _ = std::fs::rename(&temp, &self.path);
        }
    }
}

impl Drop for Joined {
    fn drop(&mut self) {
        let mut live = self.0.live.lock().unwrap_or_else(|e| e.into_inner());
        live.retain(|(id, _)| *id != self.1);
        self.0.write(&live);
    }
}

/// Publish what the door is doing to `<run>/phone/door.json` for Settings:
/// `off`, `no_address`, `retrying` (with the bind error) or `listening`. True when it changed.
fn publish(
    run_dir: &Path,
    state: &str,
    address: Option<std::net::SocketAddr>,
    error: Option<&str>,
) -> bool {
    let path = run_dir.join("phone").join("door.json");
    let text = serde_json::json!({
        "state": state,
        "address": address.map(|a| a.to_string()),
        "error": error,
    })
    .to_string();
    if std::fs::read_to_string(&path).is_ok_and(|old| old == text) {
        return false;
    }
    let _ = std::fs::write(&path, text);
    true
}

/// One attempt to open the door: needs a token, the tailnet address `discover` reports
/// now, and a bind on it. Only a listening door has a pairing link: every other outcome
/// removes `pair-url`, so Settings never shows a code for an address nobody listens on.
async fn open(
    run_dir: &Path,
    discover: impl Fn() -> Option<std::net::Ipv4Addr>,
    port: u16,
) -> Option<(TcpListener, std::net::Ipv4Addr, String)> {
    let pair = run_dir.join("phone").join("pair-url");
    let Some(token) = read_token(run_dir) else {
        let _ = std::fs::remove_file(&pair);
        publish(run_dir, "off", None, None);
        return None;
    };
    let Some(ip) = discover() else {
        let _ = std::fs::remove_file(&pair);
        publish(run_dir, "no_address", None, None);
        return None;
    };
    let addr = std::net::SocketAddr::from((ip, port));
    let listener = match TcpListener::bind(addr).await {
        Ok(listener) => listener,
        Err(error) => {
            let _ = std::fs::remove_file(&pair);
            if publish(run_dir, "retrying", Some(addr), Some(&error.to_string())) {
                eprintln!("phone door: cannot bind {addr}: {error}");
            }
            return None;
        }
    };
    let addr = listener.local_addr().ok()?;
    let port = addr.port();
    let desktop = match mirror::desktop(run_dir) {
        Ok(key) => crate::identity::hex(key.verifying_key().as_bytes()),
        Err(error) => {
            let _ = std::fs::remove_file(&pair);
            publish(run_dir, "retrying", Some(addr), Some(&error.to_string()));
            return None;
        }
    };
    let url = format!(
        "bboxy://pair?host={ip}:{port}&token={token}&name={}&desktop={desktop}",
        host_name()
    );
    if let Err(error) = std::fs::write(&pair, format!("{url}\n")) {
        eprintln!("phone door: cannot write {}: {error}", pair.display());
    } else {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&pair, std::fs::Permissions::from_mode(0o600));
    }
    publish(run_dir, "listening", Some(addr), None);
    Some((listener, ip, token))
}

/// Run the door. It listens while a token exists and the Mac has a tailnet address, and
/// follows both every two seconds: a token created, replaced or deleted, and an address
/// that appears, moves or goes away, each reopen or close the door and its link.
pub(crate) fn start(
    handle: &tokio::runtime::Handle,
    client: LogicClient,
    run_dir: &Path,
) -> PhoneDoor {
    let run_dir = run_dir.to_path_buf();
    let clients = Clients::new(&run_dir);
    let task = handle.spawn(async move {
        let slots = std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_PEERS));
        loop {
            let loopback = run_dir.join("phone/loopback").exists();
            let verified = loopback && read_token(&run_dir).is_some()
                && client.gui_identity().await.is_ok_and(|id| id.private_test_run.is_some());
            let discover = || if loopback {
                verified.then_some(std::net::Ipv4Addr::LOCALHOST)
            } else {
                tailscale_ipv4()
            };
            let port = if loopback { 0 } else { PORT };
            let Some((listener, ip, token)) = open(&run_dir, discover, port).await else {
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            };
            let mut tick = tokio::time::interval(Duration::from_secs(2));
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        let Ok((stream, peer)) = accepted else { break };
                        let Ok(permit) = slots.clone().try_acquire_owned() else {
                            continue;
                        };
                        let (client, run_dir, clients) = (client.clone(), run_dir.clone(), clients.clone());
                        tokio::spawn(async move {
                            let _permit = permit;
                            let _ = serve(stream, peer.ip(), client, &run_dir, &clients).await;
                        });
                    }
                    _ = tick.tick() => {
                        if read_token(&run_dir).as_deref() != Some(token.as_str())
                            || run_dir.join("phone/loopback").exists() != loopback
                            || discover() != Some(ip)
                        {
                            break;
                        }
                    }
                }
            }
        }
    });
    PhoneDoor(task)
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
    // select! may cancel a partial read when a background reply wins.
    let n = (&mut *read)
        .take((MAX_LINE + 1 - line.len()) as u64)
        .read_until(b'\n', line)
        .await?;
    if line.len() > MAX_LINE {
        return Err(std::io::Error::other("phone line too long"));
    }
    Ok(n > 0 && line.ends_with(b"\n"))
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

/// The `seats` message: open seats as the phone shows them, in the order the Mac
/// lists them, and beside them every live swarm, so one with no seat still shows.
/// Each row carries its seat's live tasks, which the logic already put in the
/// seat's `attention.tasks` from the task index.
async fn seat_rows(client: &LogicClient) -> Result<Value, String> {
    let seats = client.gui_seats().await.map_err(|e| e.to_string())?;
    let origin = crate::mcp::Origin {
        door: crate::mcp::Door::Ctl,
        issued_by: Some("phone".into()),
    };
    let swarms = swarms(client, origin).await;
    let window = client
        .window_journal
        .as_ref()
        .and_then(|journal| journal.latest());
    let order = window
        .as_ref()
        .map_or(&[][..], |window| window.swarms.as_slice());
    Ok(seat_message(seats, swarms, order))
}

fn seat_message(
    mut seats: Vec<GuiSeat>,
    mut swarms: Vec<SwarmRecord>,
    order: &[WindowSwarm],
) -> Value {
    // These vectors are the order the desktop sidebar draws. Newly registered
    // rows follow in registry order until the window places them.
    if !order.is_empty() {
        let swarm_order: HashMap<_, _> = order
            .iter()
            .enumerate()
            .map(|(rank, swarm)| (swarm.id, rank))
            .collect();
        let seat_order: HashMap<_, _> = order
            .iter()
            .flat_map(|swarm| {
                swarm
                    .tabs
                    .iter()
                    .flat_map(|tab| tab.seats.iter())
                    .map(|seat| (swarm.id, *seat))
            })
            .enumerate()
            .map(|(rank, key)| (key, rank))
            .collect();
        swarms.sort_by_key(|swarm| swarm_order.get(&swarm.id).copied().unwrap_or(usize::MAX));
        seats.sort_by_key(|seat| {
            seat_order
                .get(&(seat.record.swarm, seat.record.id))
                .copied()
                .unwrap_or(usize::MAX)
        });
    }
    let swarm_name = |id: Ulid| {
        swarms
            .iter()
            .find(|swarm| swarm.id == id)
            .and_then(|swarm| swarm.name.clone().or_else(|| swarm.workdir.clone()))
            .unwrap_or_default()
    };
    let listed: Vec<Value> = swarms
        .iter()
        .filter(|swarm| !swarm.archived)
        .map(|swarm| json!({"id": swarm.id, "name": swarm.name, "cwd": swarm.workdir}))
        .collect();
    let rows: Vec<Value> = seats
        .into_iter()
        .filter(|seat| seat.record.lifecycle == bbt_proto::registry::Lifecycle::Open)
        .map(|seat| {
            let state = serde_json::to_value(&seat.state).unwrap_or(Value::Null);
            json!({
                "id": seat.record.id,
                "generation": seat.record.generation,
                "name": seat.record.name,
                "role": seat.record.role.name,
                "swarm": seat.record.swarm,
                "swarm_name": swarm_name(seat.record.swarm),
                "harness": seat.record.harness_kind,
                "rich": seat.rich_socket.is_some(),
                "activity": state.get("activity").cloned().unwrap_or(Value::Null),
                "title": seat.state.title,
                "detail": seat.state.detail,
                // What the seat is working on: its live tasks' titles.
                "tasks": seat.attention.as_ref()
                    .and_then(|attention| attention["tasks"].as_array())
                    .into_iter().flatten()
                    .filter_map(|task| task["title"].as_str().filter(|title| !title.is_empty()))
                    .collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({"seats": rows, "swarms": listed})
}

/// The `board` message: a swarm's tasks and its recent chat as the desktop's Tasks
/// and Chat panels read them. Either half that cannot be read is empty with a note.
async fn board(client: &LogicClient, origin: crate::mcp::Origin, swarm: Ulid) -> Value {
    const TASKS: usize = 30;
    const MESSAGES: usize = 30;
    let seats = client.gui_seats().await.unwrap_or_default();
    let name_of = |reference: &str| {
        let id = reference.rsplit('/').next().unwrap_or(reference);
        seats
            .iter()
            .find(|s| s.record.id.to_string() == id)
            .map_or_else(|| id.to_owned(), |s| s.record.name.clone())
    };
    let revision = swarms(client, origin.clone())
        .await
        .into_iter()
        .find(|record| record.id == swarm)
        .map(|record| record.revision);
    let mut notes = Vec::new();
    let tasks = match revision {
        None => {
            notes.push("swarm not found".to_owned());
            Vec::new()
        }
        Some(revision) => match client
            .gui_task_scoped(
                Ulid::new(),
                bbt_proto::messaging::TaskRequest::List {
                    unassigned: false,
                    include_unassigned: true,
                    swarm_id: Some(swarm),
                    status: None,
                    assignee: None,
                    after: None,
                    limit: Some(TASKS),
                },
                Some(bbt_proto::gui::SwarmScope { swarm, revision }),
                origin.clone(),
            )
            .await
        {
            Ok(bbt_proto::messaging::TaskResponse::Items { items, .. }) => items
                .iter()
                .map(|card| {
                    json!({
                        "id": card.id,
                        "path": card.path,
                        "title": card.title,
                        "status": card.status,
                        "assignee": card.assignee.as_deref().map(name_of),
                        "exit": card.verify.as_ref().map(|v| v.exit_code),
                    })
                })
                .collect(),
            Ok(_) => Vec::new(),
            Err(error) => {
                notes.push(format!("tasks: {error}"));
                Vec::new()
            }
        },
    };
    let messages = match client
        .gui_messaging(
            Ulid::new(),
            swarm,
            bbt_proto::messaging::Request::Recent {
                channel: None,
                before: None,
                limit: MESSAGES,
            },
            origin,
        )
        .await
    {
        Ok(crate::messaging::api::Response::Recent { rows, .. }) => rows
            .iter()
            .filter(|row| {
                !matches!(
                    row.kind,
                    bbt_proto::messaging::MessageKind::Presence
                        | bbt_proto::messaging::MessageKind::Chunk
                )
            })
            .map(|row| {
                let operator = matches!(
                    row.author.kind,
                    bbt_proto::messaging::AuthorKind::Operator
                        | bbt_proto::messaging::AuthorKind::OperatorLocal
                );
                let role = seats
                    .iter()
                    .find(|s| s.record.id.to_string() == row.author.id)
                    .map(|s| s.record.role.name.clone());
                json!({
                    "id": row.id,
                    "from": if operator { "operator".to_owned() } else { row.author.name.clone() },
                    "role": role,
                    "operator": operator,
                    "text": row.text,
                    "ts_ms": row.ts_ms,
                })
            })
            .collect(),
        Ok(_) => Vec::new(),
        Err(error) => {
            notes.push(format!("chat: {error}"));
            Vec::new()
        }
    };
    json!({"board": {"swarm": swarm, "tasks": tasks, "messages": messages, "notes": notes}})
}

fn broadcast_message(thread: Ulid, seat: Ulid, text: &str) -> bbt_proto::messaging::SendRequest {
    let mut message =
        bbt_proto::messaging::SendRequest::text(format!("seats/{seat}/inbox"), text.to_owned());
    // One operator request, distinct per-recipient delivery and retry IDs.
    message.thread_id = Some(thread);
    message
}

/// A message to every open seat of a swarm, answered as a `steer` is.
async fn say(client: &LogicClient, device: &str, swarm: Ulid, text: String) -> Value {
    const MAX_SEATS: usize = 32;
    let text = text.trim().to_string();
    if text.is_empty() || text.len() > MAX_STEER {
        return json!({"steer":{"swarm":swarm,"error":"message must be 1 to 16384 bytes"}});
    }
    let seats: Vec<Ulid> = match client.gui_seats().await {
        Ok(seats) => seats
            .iter()
            .filter(|s| {
                s.record.swarm == swarm
                    && s.record.lifecycle == bbt_proto::registry::Lifecycle::Open
            })
            .map(|s| s.record.id)
            .collect(),
        Err(error) => return json!({"steer":{"swarm":swarm,"error":error.to_string()}}),
    };
    if seats.is_empty() {
        return json!({"steer":{"swarm":swarm,"error":"this swarm has no open seat"}});
    }
    if seats.len() > MAX_SEATS {
        return json!({"steer":{"swarm":swarm,"error":"more than 32 seats; message one seat"}});
    }
    let origin = crate::mcp::Origin {
        door: crate::mcp::Door::Ctl,
        issued_by: Some(format!("phone:{device}")),
    };
    let thread = Ulid::new();
    let mut sent = Vec::new();
    for seat in seats {
        let message = broadcast_message(thread, seat, &text);
        let id = message.id;
        let request = bbt_proto::messaging::Request::Send { message };
        match client
            .gui_messaging(id, swarm, request, origin.clone())
            .await
        {
            Ok(_) => sent.push(id),
            Err(error) => {
                return json!({"steer":{"swarm":swarm,"sent":sent.len(),"error":error.to_string()}});
            }
        }
    }
    json!({"steer":{"swarm":swarm,"thread":thread,"messages":sent}})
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

/// Where this Mac keeps speech models: `<data>/whisper`, beside the run directory.
fn whisper_models(run_dir: &Path) -> PathBuf {
    run_dir.parent().unwrap_or(run_dir).join("whisper")
}

/// The speech model fetched on first run when `<data>/whisper` has none.
/// Pinned by the SHA-256 Hugging Face publishes for the file (Git LFS oid).
const SPEECH_MODEL: &str = "ggml-large-v3-turbo-q5_0.bin";
const SPEECH_MODEL_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin";
const SPEECH_MODEL_SHA256: &str =
    "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2";
const SPEECH_MODEL_BYTES: u64 = 574_041_195;
static SPEECH_FETCH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Start fetching the speech model in the background unless one is present
/// or a fetch already runs. A partial download resumes on the next start.
/// Only an installed release fetches: debug and test builds never download
/// 574 MB unasked. Returns whether a fetch is running.
pub fn prepare_speech(run_dir: &Path) -> bool {
    let models = whisper_models(run_dir);
    if cfg!(debug_assertions)
        || std::env::var_os("BBOXY_TEST_CUSTODY").is_some()
        || bboxy450_audio::WhisperCpp::model(&models).is_some()
    {
        return false;
    }
    if SPEECH_FETCH.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return true;
    }
    let spawned = std::thread::Builder::new()
        .name("speech-model".into())
        .spawn(move || {
            if let Err(error) = fetch_speech_model(&models) {
                eprintln!("speech model: {error}");
            }
            SPEECH_FETCH.store(false, std::sync::atomic::Ordering::SeqCst);
        });
    if spawned.is_err() {
        SPEECH_FETCH.store(false, std::sync::atomic::Ordering::SeqCst);
        return false;
    }
    true
}

fn fetch_speech_model(models: &Path) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    std::fs::create_dir_all(models).map_err(|e| e.to_string())?;
    let part = models.join(format!("{SPEECH_MODEL}.part"));
    let status = std::process::Command::new("/usr/bin/curl")
        .args(["-fsSL", "--retry", "3", "-C", "-", "-o"])
        .arg(&part)
        .arg(SPEECH_MODEL_URL)
        .status()
        .map_err(|e| format!("curl: {e}"))?;
    if !status.success() {
        return Err(format!(
            "curl exited with {status}; the partial file resumes next time"
        ));
    }
    let mut file = std::fs::File::open(&part).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let n = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    let got = format!("{:x}", hash.finalize());
    if got != SPEECH_MODEL_SHA256 {
        let _ = std::fs::remove_file(&part);
        return Err(format!(
            "downloaded model has sha256 {got}, pinned {SPEECH_MODEL_SHA256}"
        ));
    }
    std::fs::rename(&part, models.join(SPEECH_MODEL)).map_err(|e| e.to_string())
}

fn tilde(path: &Path) -> String {
    match std::env::var_os("HOME").map(std::path::PathBuf::from) {
        Some(home) if path.starts_with(&home) => {
            format!("~/{}", path.strip_prefix(&home).unwrap_or(path).display())
        }
        _ => path.display().to_string(),
    }
}

/// Shared local whisper.cpp backend. The caller owns the recording.
/// The most of one chat image the phone fetches, as the desktop reads it.
const MAX_CHAT_IMAGE: u64 = 16 * 1024 * 1024;

/// The bytes of an image a seat named by path: a bounded regular image file,
/// never a credential or repository-internal path.
fn chat_image(target: &str) -> Result<Vec<u8>, String> {
    let path = if let Some(url) = target.strip_prefix("file://") {
        let url = url.strip_prefix("localhost").unwrap_or(url);
        PathBuf::from(url.replace("%20", " "))
    } else if let Some(rest) = target.strip_prefix("~/") {
        PathBuf::from(std::env::var_os("HOME").ok_or("no home")?).join(rest)
    } else {
        PathBuf::from(target)
    };
    if !path.is_absolute() {
        return Err("an image path must be absolute".into());
    }
    let image = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["png", "jpg", "jpeg", "gif", "webp"].contains(&e.to_ascii_lowercase().as_str())
    });
    let private = path.components().any(|c| {
        c.as_os_str().to_str().is_none_or(|name| {
            [".git", ".env", ".ssh", ".aws", ".gnupg", ".kube"]
                .iter()
                .any(|p| name.eq_ignore_ascii_case(p))
        })
    });
    if !image || private {
        return Err("only image files outside credential paths are shown".into());
    }
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
        .map_err(|_| "image unavailable")?;
    let meta = file.metadata().map_err(|_| "image unavailable")?;
    if !meta.is_file() || meta.len() > MAX_CHAT_IMAGE {
        return Err("image must be a regular file of at most 16 MiB".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_CHAT_IMAGE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "image unreadable")?;
    if bytes.len() as u64 > MAX_CHAT_IMAGE {
        return Err("image grew past its bound".into());
    }
    Ok(bytes)
}

pub fn transcribe_recording(run_dir: &Path, recording: &Path) -> Result<String, String> {
    let models = whisper_models(run_dir);
    use bboxy450_audio::Transcriber;
    let said = match bboxy450_audio::WhisperCpp::find(&models) {
        Some(whisper) => whisper.transcribe(recording).map_err(|e| e.to_string()),
        None if bboxy450_audio::WhisperCpp::model(&models).is_none() && prepare_speech(run_dir) => {
            let have = std::fs::metadata(models.join(format!("{SPEECH_MODEL}.part")))
                .map_or(0, |m| m.len());
            Err(format!(
                "Downloading the speech model for first use: {} of {} MB. Try again when it finishes.",
                have / 1_000_000,
                SPEECH_MODEL_BYTES / 1_000_000
            ))
        }
        // Short, and one missing piece at a time: the pane shows one line.
        None if bboxy450_audio::WhisperCpp::model(&models).is_none() => Err(format!(
            "Dictation needs a speech model in {}",
            tilde(&models)
        )),
        None => Err(
            "Dictation needs whisper-cli: reinstall Singularity or brew install whisper-cpp".into(),
        ),
    };
    said.map(|result| result.text)
}

/// Turn one uploaded recording into text and delete it. Only a file directly under
/// `<run>/phone/files` is read: the phone names paths, so the door checks them.
async fn transcribe(run_dir: &Path, path: &str) -> Value {
    let files = run_dir.join("phone").join("files");
    let recording = match (Path::new(path).canonicalize(), files.canonicalize()) {
        (Ok(recording), Ok(files)) if recording.parent() == Some(files.as_path()) => recording,
        _ => return json!({"error":"not a recording uploaded to this Mac"}),
    };
    let root = run_dir.to_owned();
    let said = tokio::task::spawn_blocking(move || {
        let said = transcribe_recording(&root, &recording);
        let _ = std::fs::remove_file(&recording);
        said
    })
    .await;
    match said {
        Ok(Ok(said)) => json!({"text": said}),
        Ok(Err(error)) => json!({"error": error}),
        Err(error) => json!({"error": error.to_string()}),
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

async fn phone_scope(
    client: &LogicClient,
    origin: crate::mcp::Origin,
    swarm: Ulid,
) -> Result<bbt_proto::gui::SwarmScope, String> {
    let record = match client
        .gui_swarm(
            bbt_proto::GuiAction::SwarmGet {
                id: Ulid::new(),
                swarm,
            },
            origin,
        )
        .await
    {
        Ok(bbt_proto::GuiReply::Swarm {
            record: Some(record),
            ..
        }) if !record.archived => record,
        _ => return Err("swarm workspace unavailable".into()),
    };
    Ok(bbt_proto::gui::SwarmScope {
        swarm,
        revision: record.revision,
    })
}

async fn task_document(
    client: &LogicClient,
    origin: crate::mcp::Origin,
    swarm: Ulid,
    id: Ulid,
) -> Result<Value, String> {
    use bbt_proto::messaging::{TaskRequest, TaskResponse};
    let scope = phone_scope(client, origin.clone(), swarm).await?;
    match client
        .gui_task_scoped(
            Ulid::new(),
            TaskRequest::Status {
                task_id: Some(id),
                task_path: None,
            },
            Some(scope),
            origin,
        )
        .await
    {
        Ok(TaskResponse::Item { item }) if item.id == id => Ok(
            json!({"id":id,"swarm":swarm,"title":item.metadata["title"],"body":item.body,"truncated":item.body_truncated}),
        ),
        Ok(_) => Err("task document unavailable".into()),
        Err(error) => Err(error.to_string()),
    }
}

/// Read the same signed, scoped descriptor that feeds native panes. A phone
/// uses a separate connection for the binary reply, keeping chat responsive.
async fn phone_artifact(
    client: &LogicClient,
    origin: crate::mcp::Origin,
    run_dir: &Path,
    request: ArtifactRequest,
) -> Result<(Value, Vec<u8>), String> {
    let ArtifactRequest {
        swarm,
        id,
        revision,
        known,
        root,
    } = request;
    let root = root.as_deref();
    let scope = phone_scope(client, origin, swarm).await?;
    let value = client
        .gui_knowledge_scoped(
            "artifact_image".into(),
            json!({"id":id,"revision":revision}),
            Some(scope),
        )
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    let found: crate::artifact_images::Resolved =
        serde_json::from_value(value).map_err(|e| e.to_string())?;
    if found.id != id
        || revision.is_some_and(|rev| rev != found.revision)
        || root.is_some_and(|expected| expected != found.root)
        || found.media_type != crate::provenance::stored::WASM
        || found.bytes == 0
        || found.bytes > crate::provenance::stored::MAX_FILE
    {
        return Err("artifact unavailable in this workspace".into());
    }
    let unchanged = known == Some(found.revision) && root == Some(found.root.as_str());
    let header = json!({"artifact":{"id":id,"revision":found.revision,"root":found.root,
        "digest":found.digest,"len":if unchanged {0} else {found.bytes}}});
    let bytes = if unchanged {
        Vec::new()
    } else {
        let runtime = run_dir.to_owned();
        tokio::task::spawn_blocking(move || found.bytes(&runtime).map_err(|e| e.to_string()))
            .await
            .map_err(|e| e.to_string())??
    };
    Ok((header, bytes))
}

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

async fn swarms(client: &LogicClient, origin: crate::mcp::Origin) -> Vec<SwarmRecord> {
    match client
        .gui_swarm(bbt_proto::GuiAction::SwarmList { id: Ulid::new() }, origin)
        .await
    {
        Ok(bbt_proto::GuiReply::Swarms { records, .. }) => records,
        _ => Vec::new(),
    }
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_else(|_| "/".into())
}

/// What the phone may spawn: each harness with its roles, and the folders in use.
async fn catalog(client: &LogicClient, origin: crate::mcp::Origin) -> Value {
    let catalog = match client.role_catalog().await {
        Ok(catalog) => catalog,
        Err(error) => return json!({"error": error.to_string()}),
    };
    let harnesses: Vec<Value> = catalog
        .harnesses
        .iter()
        .map(|(kind, roles)| {
            json!({"kind": kind, "default_role": roles.default_role, "roles": roles.available_roles})
        })
        .collect();
    let mut folders: Vec<String> = swarms(client, origin)
        .await
        .into_iter()
        .filter(|swarm| !swarm.archived)
        .filter_map(|swarm| swarm.workdir)
        .collect();
    folders.push(home());
    let mut seen = std::collections::HashSet::new();
    folders.retain(|folder| seen.insert(folder.clone()));
    let (profiles, default) = crate::logic::harness_profiles()
        .ok()
        .map(|catalog| phone_profiles(&catalog))
        .unwrap_or_default();
    json!({"catalog": {
        "harnesses": harnesses,
        "folders": folders,
        "rename_swarm": true,
        "profiles": profiles,
        "default_profile": default,
    }})
}

/// Send only selectable names and the selected default across the paired link.
fn phone_profiles(catalog: &Value) -> (Vec<String>, Option<String>) {
    use crate::mcp::seats::{DEFAULT_APPROVED_PROFILE, validate_spawn_profiles};

    let names: Vec<_> = catalog["profiles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["name"].as_str())
        .filter(|name| validate_spawn_profiles(DEFAULT_APPROVED_PROFILE, Some(name)).is_ok())
        .map(str::to_owned)
        .collect();
    let default = catalog["default"]
        .as_str()
        .filter(|name| names.iter().any(|valid| valid == name))
        .map(str::to_owned);
    (names, default)
}

/// Carry out one swarm-control request through the window's own Mac path.
async fn control(
    client: LogicClient,
    origin: crate::mcp::Origin,
    op: Ulid,
    request: Control,
) -> Result<Value, String> {
    let error = |error: crate::store::Error| error.to_string();
    match request {
        Control::Spawn {
            swarm,
            harness,
            role,
            cwd,
            profile,
        } => {
            let env = if let Some(profile) = profile {
                crate::mcp::seats::validate_spawn_profiles(&harness, Some(&profile))?;
                crate::logic::spawn_harness_profile_env(&harness, "", Some(profile))
                    .map_err(error)?
                    .into_iter()
                    .collect()
            } else {
                Vec::new()
            };
            let records = swarms(&client, origin.clone()).await;
            let folder = cwd
                .or_else(|| {
                    swarm.and_then(|id| records.iter().find(|r| r.id == id)?.workdir.clone())
                })
                .unwrap_or_else(home);
            let folder = std::fs::canonicalize(&folder)
                .ok()
                .filter(|path| path.is_dir())
                .ok_or_else(|| format!("no folder {folder} on this Mac"))?
                .to_string_lossy()
                .into_owned();
            let new_swarm = swarm.is_none();
            let swarm = swarm.unwrap_or_else(Ulid::new);
            let spec = bbt_proto::SpawnSpec {
                swarm: bbt_proto::SwarmId::from_u128(swarm.0),
                harness_kind: harness,
                name: None,
                role,
                cwd: folder.clone(),
                via: None,
                location: bbt_proto::Where::Local,
                resume: None,
                placement: None,
                args: Vec::new(),
                command: None,
                env,
            };
            let seat = client
                .gui_spawn(op, spec.clone(), origin.door)
                .await
                .map_err(error)?;
            client.captures.spawned(op, seat, spec);
            if new_swarm {
                // The new swarm works, and is named, in the folder its first seat started in.
                let workdir = bbt_proto::GuiAction::SwarmWorkdir {
                    id: Ulid::new(),
                    swarm,
                    path: Some(folder),
                };
                client.gui_swarm(workdir, origin).await.map_err(error)?;
            }
            Ok(json!({"seat": Ulid(seat.0.0), "swarm": swarm}))
        }
        Control::Role {
            seat,
            generation,
            role,
        } => {
            let command = bbt_proto::gui::SeatControl::Role { name: role };
            client
                .seat_control(seat, generation, op, command, origin)
                .await
                .map_err(error)?;
            Ok(json!({}))
        }
        Control::Close { seat } => {
            client
                .operator_close(op, seat, false, origin)
                .await
                .map_err(error)?;
            Ok(json!({}))
        }
        Control::Rename { swarm, name } => client
            .gui_swarm(
                bbt_proto::GuiAction::SwarmRename {
                    id: op,
                    swarm,
                    name,
                },
                origin,
            )
            .await
            .map(|_| json!({}))
            .map_err(error),
        Control::Archive { swarm } => {
            let open: Vec<Ulid> = client
                .gui_seats()
                .await
                .map_err(error)?
                .into_iter()
                .filter(|s| {
                    s.record.swarm == swarm
                        && s.record.lifecycle == bbt_proto::registry::Lifecycle::Open
                })
                .map(|s| s.record.id)
                .collect();
            for seat in open {
                client
                    .operator_close(Ulid::new(), seat, false, origin.clone())
                    .await
                    .map_err(error)?;
            }
            // Closed seats stay undoable for a while; the swarm goes once none is.
            let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
            loop {
                let archive = bbt_proto::GuiAction::SwarmArchive {
                    id: Ulid::new(),
                    swarm,
                };
                match client.gui_swarm(archive, origin.clone()).await {
                    Ok(_) => return Ok(json!({})),
                    Err(e)
                        if e.to_string().contains("undoable")
                            && tokio::time::Instant::now() < deadline =>
                    {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                    Err(e) => return Err(error(e)),
                }
            }
        }
    }
}

async fn serve(
    stream: TcpStream,
    peer: std::net::IpAddr,
    client: LogicClient,
    run_dir: &Path,
    clients: &Clients,
) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read);
    let mut line = Vec::new();

    let Ok(Ok((device, session))) = tokio::time::timeout(
        Duration::from_secs(10),
        mirror::admit(run_dir, &mut read, &mut write),
    )
    .await
    else {
        return Ok(());
    };
    let mut mirrors = tokio::task::JoinSet::new();
    let _joined = clients.join(&device, peer);

    let by = bbt_proto::gui::QuestionClient {
        name: format!("Phone ({device})"),
        key: "phone:paired".into(),
    };
    let mut notices = client.inbox_notices.subscribe();
    let mut answers = tokio::task::JoinSet::new();
    let mut controls = tokio::task::JoinSet::new();
    let origin = crate::mcp::Origin {
        door: crate::mcp::Door::Ctl,
        issued_by: Some(format!("phone:{device}")),
    };
    // Seats are sent on request, then again whenever their rows change.
    let mut watching: Option<Value> = None;
    let mut watching_usage: Option<Value> = None;
    // One swarm's Tasks and Chat, re-read every third tick: a task read scans the
    // swarm's workspace, so it runs at a third of the seat rate.
    let mut watching_board: Option<(Ulid, Value)> = None;
    let mut board_tick = 0u8;
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            more = read_line(&mut read, &mut line) => {
                if !more? { return Ok(()); }
                let request = serde_json::from_slice::<Request>(&line);
                line.clear();
                match request {
                    Ok(Request::Mirror(query)) => {
                        let Some(session) = &session else {
                            send(&mut write, &json!({"error":"mirror not negotiated"})).await?;
                            continue;
                        };
                        if !session.current(run_dir) { return Ok(()); }
                        if mirrors.len() >= MAX_PEERS {
                            send(&mut write, &session.error(&query, "busy")).await?;
                        } else {
                            let (session, run) = (session.clone(), run_dir.to_owned());
                            mirrors.spawn_blocking(move || session.dispatch(&run, query));
                        }
                    }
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
                                rows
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
                    Ok(Request::Board { swarm }) => {
                        let reply = board(&client, origin.clone(), swarm).await;
                        send(&mut write, &reply).await?;
                        watching_board = Some((swarm, reply));
                    }
                    Ok(Request::Say { swarm, text }) => {
                        let reply = say(&client, &device, swarm, text).await;
                        send(&mut write, &reply).await?;
                        if let Some((watched, last)) = &mut watching_board
                            && *watched == swarm
                        {
                            let fresh = board(&client, origin.clone(), swarm).await;
                            if *last != fresh {
                                send(&mut write, &fresh).await?;
                                *last = fresh;
                            }
                        }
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
                    Ok(Request::TaskDocument { swarm, id }) => {
                        let result = task_document(&client, origin.clone(), swarm, id).await;
                        let payload = result.unwrap_or_else(|error| json!({"error":error}));
                        return send(&mut write, &json!({"task_document":payload})).await;
                    }
                    Ok(Request::Artifact(request)) => {
                        let reply=phone_artifact(&client, origin.clone(), run_dir, request).await;
                        return match reply {
                            Ok((header,bytes)) => {
                                send(&mut write,&header).await?;
                                write.write_all(&bytes).await
                            }
                            Err(error) => send(&mut write,&json!({"artifact":{"error":error}})).await,
                        };
                    }
                    Ok(Request::Harness { seat }) => {
                        return pipe_harness(read, write, &client, seat).await;
                    }
                    Ok(Request::Blob { kind, len, name }) => {
                        let reply = receive_blob(&mut read, run_dir, kind, len, &name).await?;
                        send(&mut write, &reply).await?;
                    }
                    Ok(Request::Transcribe { path }) => {
                        let reply = transcribe(run_dir, &path).await;
                        send(&mut write, &json!({"transcribed": reply})).await?;
                    }
                    Ok(Request::Image { path }) => {
                        match tokio::task::spawn_blocking(move || chat_image(&path)).await {
                            Ok(Ok(bytes)) => {
                                send(&mut write, &json!({"image":{"len":bytes.len()}})).await?;
                                write.write_all(&bytes).await?;
                            }
                            Ok(Err(error)) => send(&mut write, &json!({"image":{"error":error}})).await?,
                            Err(_) => send(&mut write, &json!({"image":{"error":"image read failed"}})).await?,
                        }
                    }
                    Ok(Request::Catalog {}) => {
                        send(&mut write, &catalog(&client, origin.clone()).await).await?;
                    }
                    Ok(request @ (Request::Spawn { .. } | Request::Role { .. } | Request::Close { .. } | Request::Rename { .. } | Request::Archive { .. })) => {
                        let (op_id, request) = match request {
                            Request::Spawn { op_id, swarm, harness, role, cwd, profile } => (op_id, Control::Spawn { swarm, harness, role, cwd, profile }),
                            Request::Role { op_id, seat, generation, role } => (op_id, Control::Role { seat, generation, role }),
                            Request::Close { op_id, seat } => (op_id, Control::Close { seat }),
                            Request::Rename { op_id, swarm, name } => (op_id, Control::Rename { swarm, name }),
                            Request::Archive { op_id, swarm } => (op_id, Control::Archive { swarm }),
                            _ => unreachable!("matched above"),
                        };
                        if controls.len() >= 8 {
                            send(&mut write, &json!({"done":{"op_id":op_id,"error":"busy; retry the same op_id"}})).await?;
                            continue;
                        }
                        let (client, origin) = (client.clone(), origin.clone());
                        controls.spawn(async move { (op_id, control(client, origin, op_id, request).await) });
                    }
                    Err(_) => {
                        send(&mut write, &json!({"error":"expected questions or answer"})).await?;
                    }
                }
            }
            Some(done) = mirrors.join_next(), if !mirrors.is_empty() => {
                if !session.as_ref().is_some_and(|s| s.current(run_dir)) { return Ok(()); }
                send(&mut write, &done.map_err(std::io::Error::other)?).await?;
            }
            Some(done) = answers.join_next(), if !answers.is_empty() => {
                let Ok((op_id, outcome)) = done else { continue };
                let reply = match outcome {
                    Ok(result) => json!({"answer":{"op_id":op_id,"result":result}}),
                    Err(error) => json!({"answer":{"op_id":op_id,"error":error.to_string()}}),
                };
                send(&mut write, &reply).await?;
            }
            Some(done) = controls.join_next(), if !controls.is_empty() => {
                let Ok((op_id, outcome)) = done else { continue };
                let reply = match outcome {
                    Ok(mut result) => {
                        result["op_id"] = json!(op_id);
                        json!({"done": result})
                    }
                    Err(error) => json!({"done":{"op_id":op_id,"error":error}}),
                };
                send(&mut write, &reply).await?;
            }
            _ = tick.tick(), if session.is_some() || watching.is_some() || watching_usage.is_some() || watching_board.is_some() => {
                if session.as_ref().is_some_and(|s| !s.current(run_dir)) { return Ok(()); }
                board_tick = (board_tick + 1) % 3;
                if board_tick == 0
                    && let Some((swarm, last)) = &mut watching_board
                {
                    let fresh = board(&client, origin.clone(), *swarm).await;
                    if *last != fresh {
                        send(&mut write, &fresh).await?;
                        *last = fresh;
                    }
                }
                if watching.is_some()
                    && let Ok(rows) = seat_rows(&client).await
                    && watching.as_ref() != Some(&rows)
                {
                    send(&mut write, &rows).await?;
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
    fn task_document_request_carries_both_identifiers() {
        let swarm = Ulid(1);
        let id = Ulid(2);
        let request: Request =
            serde_json::from_value(json!({"task_document":{"swarm":swarm,"id":id}})).unwrap();
        assert!(
            matches!(request, Request::TaskDocument { swarm: s, id: i } if s == swarm && i == id)
        );
        assert!(serde_json::from_value::<Request>(json!({"task_document":{"id":id}})).is_err());
    }

    #[test]
    fn phone_rows_follow_saved_swarm_and_tab_order() {
        use bbt_proto::{Activity, Grade, ProcessStatus, SeatState, registry::SeatRecord};

        let first = Ulid(2);
        let next = Ulid(1);
        let unplaced = Ulid(3);
        let seat = |number, swarm| GuiSeat {
            record: SeatRecord::new(Ulid(number), swarm, "Seat", "bboxy450-harness"),
            state: SeatState {
                generation: 1,
                process: ProcessStatus::Running { pid: 1 },
                activity: Activity::Idle,
                grade: Grade::Reported,
                title: String::new(),
                detail: None,
                stale: false,
                turn_open: false,
                observed_ms: 0,
                subagents: vec![],
            },
            rich_socket: None,
            attention: None,
            notification_episode: None,
        };
        let tab = |id, seat| {
            json!({
                "id": Ulid(id), "name": "Seat", "shortcut": null, "expanded": true,
                "seats": [Ulid(seat)], "tree": {"kind": "seat", "id": Ulid(seat)}
            })
        };
        let order: Vec<WindowSwarm> = serde_json::from_value(json!([
            {"id": first, "tabs": [tab(30, 9), tab(31, 7), tab(32, 8)]},
            {"id": next, "tabs": []}
        ]))
        .unwrap();
        // Seat 8 has moved since the snapshot. Seat 6 has yet to be placed.
        let seats = vec![
            seat(6, first),
            seat(7, first),
            seat(8, next),
            seat(9, first),
        ];
        let swarms = vec![
            SwarmRecord::new(next),
            SwarmRecord::new(first),
            SwarmRecord::new(unplaced),
        ];
        let ids = |rows: &Value| {
            rows.as_array()
                .unwrap()
                .iter()
                .map(|row| serde_json::from_value::<Ulid>(row["id"].clone()).unwrap())
                .collect::<Vec<_>>()
        };
        let unsaved = seat_message(seats.clone(), swarms.clone(), &[]);
        assert_eq!(ids(&unsaved["swarms"]), [next, first, unplaced]);
        assert_eq!(ids(&unsaved["seats"]), [Ulid(6), Ulid(7), Ulid(8), Ulid(9)]);
        // Seat 7 holds two live tasks; one has no title and shows nothing.
        let mut seats = seats;
        seats[1].attention = Some(json!({"tasks": [
            {"path": "tasks/a.den", "title": "Fix the header", "status": "claimed"},
            {"path": "tasks/b.den", "title": null, "status": "open"}]}));
        let saved = seat_message(seats, swarms, &order);
        assert_eq!(ids(&saved["swarms"]), [first, next, unplaced]);
        assert_eq!(ids(&saved["seats"]), [Ulid(9), Ulid(7), Ulid(6), Ulid(8)]);
        // Each row says what its seat is working on; a seat without a task says nothing.
        assert_eq!(saved["seats"][1]["tasks"], json!(["Fix the header"]));
        assert_eq!(saved["seats"][0]["tasks"], json!([]));
    }

    #[test]
    fn reactive_broadcast_shares_one_claim_key_without_reusing_delivery_ids() {
        let a = broadcast_message(Ulid(1), Ulid(2), "review");
        let b = broadcast_message(Ulid(1), Ulid(3), "review");
        assert_ne!(a.id, b.id);
        assert_ne!(a.destination, b.destination);
        assert_eq!(a.thread_id, Some(Ulid(1)));
        assert_eq!(a.thread_id, b.thread_id);
        assert_ne!(a.thread_id, broadcast_message(Ulid(4), Ulid(2), "review").thread_id);
    }

    #[test]
    fn board_and_say_requests_parse() {
        let swarm = Ulid::new();
        let board: Request = serde_json::from_value(json!({"board": {"swarm": swarm}})).unwrap();
        assert!(matches!(board, Request::Board { swarm: s } if s == swarm));
        let say: Request =
            serde_json::from_value(json!({"say": {"swarm": swarm, "text": "hi"}})).unwrap();
        assert!(matches!(say, Request::Say { swarm: s, text } if s == swarm && text == "hi"));
    }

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
        let swarm = Ulid::new();
        let id = Ulid::new();
        for (fields, expected) in [
            (json!({"swarm":swarm,"id":id}), (None, None, None)),
            (
                json!({"swarm":swarm,"id":id,"revision":3,"known":2,"root":"r"}),
                (Some(3), Some(2), Some("r")),
            ),
        ] {
            let Request::Artifact(request) =
                serde_json::from_value(json!({"artifact":fields})).unwrap()
            else {
                panic!("expected phone artifact request");
            };
            assert_eq!((request.swarm, request.id), (swarm, id));
            assert_eq!(
                (request.revision, request.known, request.root.as_deref()),
                expected
            );
        }
        let hello: mirror::Admission =
            serde_json::from_str(r#"{"hello":{"token":"t","device":"iPhone"}}"#).unwrap();
        assert!(matches!(hello, mirror::Admission::Hello { device, .. } if device == "iPhone"));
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
        assert!(matches!(
            serde_json::from_str(r#"{"catalog":{}}"#).unwrap(),
            Request::Catalog {}
        ));
        let id = Ulid::nil();
        let spawn = format!(r#"{{"spawn":{{"op_id":"{id}","harness":"codex"}}}}"#);
        assert!(matches!(
            serde_json::from_str(&spawn).unwrap(),
            Request::Spawn { swarm: None, role: None, cwd: None, profile: None, harness, .. } if harness == "codex"
        ));
        let spawn = format!(
            r#"{{"spawn":{{"op_id":"{id}","swarm":"{id}","harness":"bboxy450-harness","role":"oracle","cwd":"/tmp","profile":"claude"}}}}"#
        );
        assert!(matches!(
            serde_json::from_str(&spawn).unwrap(),
            Request::Spawn { swarm: Some(_), role: Some(role), cwd: Some(_), profile: Some(profile), .. }
                if role == "oracle" && profile == "claude"
        ));
        let role =
            format!(r#"{{"role":{{"op_id":"{id}","seat":"{id}","generation":3,"role":"qa"}}}}"#);
        assert!(matches!(
            serde_json::from_str(&role).unwrap(),
            Request::Role { generation: 3, role, .. } if role == "qa"
        ));
        let close = format!(r#"{{"close":{{"op_id":"{id}","seat":"{id}"}}}}"#);
        assert!(matches!(
            serde_json::from_str(&close).unwrap(),
            Request::Close { .. }
        ));
        let rename = format!(r#"{{"rename":{{"op_id":"{id}","swarm":"{id}","name":"Builds"}}}}"#);
        assert!(matches!(
            serde_json::from_str(&rename).unwrap(),
            Request::Rename { name, .. } if name == "Builds"
        ));
        let archive = format!(r#"{{"archive":{{"op_id":"{id}","swarm":"{id}"}}}}"#);
        assert!(matches!(
            serde_json::from_str(&archive).unwrap(),
            Request::Archive { .. }
        ));
        // Every control names its operation; terminal input and settings stay on the Mac.
        for other in [
            r#"{"spawn":{"harness":"codex"}}"#,
            r#"{"close":{}}"#,
            r#"{"input":{}}"#,
            r#"{"settings":{}}"#,
        ] {
            assert!(
                serde_json::from_str::<Request>(other).is_err(),
                "{other} is not reachable"
            );
        }
    }

    #[test]
    fn profile_catalog_keeps_only_valid_names_and_their_default() {
        let catalog = json!({
            "profiles": [{"name":"claude","agent_command":["private"]}, {"name":"codex"}, {"name":"unusable name"}],
            "default": "codex",
        });
        assert_eq!(
            phone_profiles(&catalog),
            (vec!["claude".into(), "codex".into()], Some("codex".into()))
        );
        assert_eq!(
            phone_profiles(&json!({"default": "removed"})),
            (vec![], None)
        );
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
    fn connected_phones_are_listed_once_each_and_leave_when_they_disconnect() {
        let dir = tempfile::tempdir().unwrap();
        let read = || -> Value {
            serde_json::from_slice(&std::fs::read(dir.path().join("phone/clients.json")).unwrap())
                .unwrap()
        };
        // An unpaired Mac has no phone directory, and none is created for the list.
        let clients = Clients::new(dir.path());
        drop(clients.join("iPhone", "100.64.0.9".parse().unwrap()));
        assert!(!dir.path().join("phone").exists());

        std::fs::create_dir(dir.path().join("phone")).unwrap();
        let clients = Clients::new(dir.path());
        assert_eq!(read(), json!({"clients": []}));
        let list = clients.join("iPhone", "100.64.0.9".parse().unwrap());
        let seat = clients.join("iPhone", "100.64.0.9".parse().unwrap());
        let other = clients.join("iPad", "100.64.0.10".parse().unwrap());
        let rows = read()["clients"].clone();
        assert_eq!(rows.as_array().unwrap().len(), 2);
        assert_eq!(rows[0]["device"], "iPhone");
        assert_eq!(rows[0]["connections"], 2);
        assert_eq!(rows[1]["address"], "100.64.0.10");
        drop(seat);
        assert_eq!(read()["clients"][0]["connections"], 1);
        drop(list);
        drop(other);
        assert_eq!(read(), json!({"clients": []}));
    }

    #[tokio::test]
    async fn only_an_uploaded_recording_is_transcribed_and_it_is_deleted_after() {
        let data = tempfile::tempdir().unwrap();
        let run = data.path().join("run");
        let files = run.join("phone").join("files");
        std::fs::create_dir_all(&files).unwrap();
        // A file outside the upload folder, and one that does not exist, are refused.
        let outside = data.path().join("secret.wav");
        std::fs::write(&outside, b"x").unwrap();
        for path in [
            outside.to_str().unwrap(),
            files.join("absent.wav").to_str().unwrap(),
            "../x",
        ] {
            assert_eq!(
                transcribe(&run, path).await,
                json!({"error":"not a recording uploaded to this Mac"})
            );
        }
        assert!(outside.exists());
        // An uploaded file reaches the backend check; with no model here the answer
        // says how to set it up (or, where whisper is set up, that this is no WAV).
        let staged = files.join("01-voice.wav");
        std::fs::write(&staged, b"not audio").unwrap();
        let reply = transcribe(&run, staged.to_str().unwrap()).await;
        assert!(reply["error"].is_string(), "{reply}");
        assert!(
            !staged.exists(),
            "the recording does not outlive its answer"
        );
        assert_eq!(whisper_models(&run), data.path().join("whisper"));
        assert!(matches!(
            serde_json::from_str(r#"{"transcribe":{"path":"/x"}}"#).unwrap(),
            Request::Transcribe { .. }
        ));
    }

    #[test]
    fn the_phone_reads_a_chat_image_by_path_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let shot = dir.path().join("zen 390.png");
        std::fs::write(&shot, b"\x89PNG\r\n\x1a\nfake").unwrap();
        let url = format!("file://{}", shot.display().to_string().replace(' ', "%20"));
        assert_eq!(chat_image(&url).unwrap(), b"\x89PNG\r\n\x1a\nfake");
        assert_eq!(chat_image(shot.to_str().unwrap()).unwrap().len(), 12);
        let notes = dir.path().join("notes.txt");
        std::fs::write(&notes, b"secret").unwrap();
        assert!(chat_image(notes.to_str().unwrap()).is_err(), "not an image");
        let ssh = dir.path().join(".ssh");
        std::fs::create_dir(&ssh).unwrap();
        std::fs::write(ssh.join("key.png"), b"x").unwrap();
        assert!(chat_image(ssh.join("key.png").to_str().unwrap()).is_err());
        assert!(chat_image("relative/shot.png").is_err());
        assert!(matches!(
            serde_json::from_str(r#"{"image":{"path":"/tmp/x.png"}}"#).unwrap(),
            Request::Image { .. }
        ));
    }

    #[test]
    fn the_tailnet_address_is_an_up_tunnel_in_the_shared_range() {
        let iface = |name: &str, ip: [u8; 4], up| Iface {
            name: name.into(),
            ip: ip.into(),
            up,
        };
        let ip = |octets: [u8; 4]| Some(std::net::Ipv4Addr::from(octets));
        // Carrier NAT on Wi-Fi and a tunnel that is down both sit in 100.64.0.0/10.
        let ifaces = [
            iface("en0", [100, 70, 1, 2], true),
            iface("utun3", [100, 64, 0, 6], false),
            iface("utun5", [100, 96, 233, 15], true),
            iface("utun6", [10, 0, 0, 1], true),
        ];
        assert_eq!(pick(&ifaces), ip([100, 96, 233, 15]));
        // With no tunnel up, an up interface in the range still counts (Linux names vary).
        assert_eq!(pick(&ifaces[..2]), ip([100, 70, 1, 2]));
        assert_eq!(
            pick(&ifaces[1..2]),
            None,
            "a down interface never qualifies"
        );
        assert_eq!(pick(&[iface("en0", [100, 128, 0, 1], true)]), None);
        if let Some(found) = tailscale_ipv4() {
            let [a, b, ..] = found.octets();
            assert!(a == 100 && (64..128).contains(&b));
        }
    }

    #[tokio::test]
    async fn the_door_reopens_on_the_address_it_has_now_and_a_closed_door_has_no_link() {
        use std::net::Ipv4Addr;
        let run = tempfile::tempdir().unwrap();
        let phone = run.path().join("phone");
        std::fs::create_dir(&phone).unwrap();
        let state = || -> Value {
            serde_json::from_slice(&std::fs::read(phone.join("door.json")).unwrap()).unwrap()
        };
        let link = || std::fs::read_to_string(phone.join("pair-url")).ok();
        let stale =
            || std::fs::write(phone.join("pair-url"), "bboxy://pair?host=100.64.0.6\n").unwrap();

        // No token: off, and a link left by an earlier run goes.
        stale();
        assert!(
            open(run.path(), || Some(Ipv4Addr::LOCALHOST), 0)
                .await
                .is_none()
        );
        assert_eq!(state()["state"], "off");
        assert_eq!(link(), None);

        // Paired before the network is ready: no address, no link.
        std::fs::write(phone.join("token"), "a".repeat(64)).unwrap();
        stale();
        assert!(open(run.path(), || None, 0).await.is_none());
        assert_eq!(state()["state"], "no_address");
        assert_eq!(link(), None);

        // An address this Mac no longer has (TEST-NET-1): the error is published, once.
        stale();
        let gone = || Some(Ipv4Addr::new(192, 0, 2, 1));
        assert!(open(run.path(), gone, 0).await.is_none());
        let refused = state();
        assert_eq!(refused["state"], "retrying");
        assert_eq!(refused["address"], "192.0.2.1:0");
        assert!(refused["error"].as_str().is_some_and(|e| !e.is_empty()));
        assert_eq!(link(), None, "a door that cannot listen publishes no link");
        assert!(!publish(
            run.path(),
            "retrying",
            Some(([192, 0, 2, 1], 0).into()),
            refused["error"].as_str()
        ));

        // The next attempt asks for the address again and recovers on the current one.
        let (listener, ip, token) = open(run.path(), || Some(Ipv4Addr::LOCALHOST), 0)
            .await
            .unwrap();
        assert_eq!(ip, Ipv4Addr::LOCALHOST);
        assert_eq!(listener.local_addr().unwrap().ip(), ip);
        let bound = listener.local_addr().unwrap();
        assert_ne!(bound.port(), 0);
        assert_eq!(state()["address"], bound.to_string());
        assert_eq!(state()["state"], "listening");
        assert!(state()["error"].is_null());
        assert!(
            link()
                .unwrap()
                .starts_with(&format!("bboxy://pair?host={bound}&token={token}"))
        );
    }
}
