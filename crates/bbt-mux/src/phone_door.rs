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
//! ```
//!
//! An `InboxQuestion` and a `QuestionAnswerResult` have their `bbt_proto::gui` shapes;
//! a `SeatRow` is `{id,name,role,swarm,activity,title,detail}` with `activity` in the
//! `SeatState` wire form (`{"kind":"active"}`, `{"kind":"waiting","waiting":"question"}`).
//! Steering is an operator DM to `seats/<id>/inbox`, as `ctl message dm` sends, issued
//! by `phone:<device>`; the seat reads it as the operator's message. Answers are
//! labelled `Phone (<device>)`, and the harness still applies only the first answer.
//! Nothing else is reachable: no spawn, close, input or settings (operator, 2026-12-07:
//! "see if harnesses are active, get notified about their status ... send a voice
//! note or input to steer them").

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
const MAX_PEERS: usize = 8;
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
            _ = tick.tick(), if watching.is_some() => {
                if let Ok(rows) = seat_rows(&client).await
                    && watching.as_ref() != Some(&rows)
                {
                    send(&mut write, &json!({"seats": rows})).await?;
                    watching = Some(rows);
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
        for other in [r#"{"spawn":{}}"#, r#"{"input":{}}"#, r#"{"close":{}}"#] {
            assert!(
                serde_json::from_str::<Request>(other).is_err(),
                "{other} is not reachable"
            );
        }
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
