// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Paired desktop mirror v1. Only typed reads and question answers cross the link.
use super::{host_name, read_line, read_token, same, send};
use crate::identity::hex;
use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};
use tokio::{
    io::BufReader,
    net::tcp::{OwnedReadHalf, OwnedWriteHalf},
};
use ulid::Ulid;

// A separate private seed: every phone knows the pairing token.
pub(super) fn desktop(run: &Path) -> io::Result<SigningKey> {
    let path = run.join("phone/desktop.key");
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
    {
        Ok(mut file) => {
            let mut seed = [0; 32];
            getrandom::fill(&mut seed).map_err(io::Error::other)?;
            file.write_all(&seed)?;
            Ok(SigningKey::from_bytes(&seed))
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let seed = fs::read(path)?
                .try_into()
                .map_err(|_| io::Error::other("invalid desktop seed"))?;
            Ok(SigningKey::from_bytes(&seed))
        }
        Err(e) => Err(e),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Admission {
    Challenge {
        nonce: String,
        mirror: u8,
    },
    Hello {
        token: String,
        device: String,
        mirror: Option<u8>,
        slot: Option<Ulid>,
    },
}

#[derive(Clone)]
pub(super) struct Session {
    desktop: String,
    token: String,
    slot: Ulid,
    epoch: Ulid,
}

pub(super) async fn admit(
    run: &Path,
    read: &mut BufReader<OwnedReadHalf>,
    write: &mut OwnedWriteHalf,
) -> io::Result<(String, Option<Session>)> {
    let mut pin = None;
    let mut line = Vec::new();
    while read_line(read, &mut line).await? {
        match serde_json::from_slice(&line) {
            Ok(Admission::Challenge { nonce, mirror: 1 })
                if pin.is_none()
                    && nonce.len() == 64
                    && nonce
                        .bytes()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()) =>
            {
                let key = desktop(run)?;
                pin = Some(hex(key.verifying_key().as_bytes()));
                let signature = key.sign(format!("bboxy-phone-mirror/1:{nonce}").as_bytes());
                send(write,&json!({"proof":{"desktop":pin,"mirror":1,"signature":hex(&signature.to_bytes())}})).await?;
                line.clear();
            }
            Ok(Admission::Hello {
                token,
                device,
                mirror,
                slot,
            }) if read_token(run)
                .is_some_and(|expected| same(&token.to_ascii_lowercase(), &expected)) =>
            {
                let mut hello = json!({"host":host_name()});
                let session = match (pin, mirror, slot) {
                    (Some(desktop), Some(1), Some(slot)) => {
                        hello["desktop"] = json!(desktop);
                        hello["mirror"] = json!(1);
                        Some(Session {
                            desktop,
                            token: token.to_ascii_lowercase(),
                            slot,
                            epoch: Ulid::new(),
                        })
                    }
                    (_, None, _) => None,
                    _ => break,
                };
                send(write, &json!({"hello":hello})).await?;
                return Ok((
                    device
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(64)
                        .collect(),
                    session,
                ));
            }
            _ => break,
        }
    }
    send(write, &json!({"error":"phone not paired with this Mac"})).await?;
    Err(io::Error::other("phone admission failed"))
}

#[derive(Deserialize)]
pub(super) struct Query {
    id: Ulid,
    machine: Option<String>,
    #[serde(flatten)]
    action: Action,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Routes {},
    Summary {
        swarm: Ulid,
        node: Option<String>,
        cursor: Option<String>,
    },
    Questions {
        swarm: Ulid,
        node: String,
        cursor: Option<String>,
    },
    Follow {
        swarm: Ulid,
        node: String,
        seat: Ulid,
        generation: u64,
        cursor: Option<String>,
    },
    Answer {
        swarm: Ulid,
        node: String,
        seat: Ulid,
        generation: u64,
        item: Ulid,
        op_id: Ulid,
        reply: Value,
    },
    #[serde(rename(serialize = "answer_status", deserialize = "status"))]
    Status {
        swarm: Ulid,
        node: String,
        op_id: Ulid,
    },
}

impl Session {
    pub(super) fn current(&self, run: &Path) -> bool {
        read_token(run).is_some_and(|token| same(&self.token, &token))
    }

    pub(super) fn error(&self, q: &Query, error: &str) -> Value {
        json!({"mirror":{"id":q.id,"desktop":self.desktop,"stale":true,"error":error.chars().take(512).collect::<String>()}})
    }

    pub(super) fn dispatch(&self, run: &Path, q: Query) -> Value {
        if !self.current(run) {
            return self.error(&q, "unpaired");
        }
        let routes = crate::wormhole::mirrors(run);
        let reply = self.forward(&q, &routes, |machine, request| {
            let request_swarm = request["swarm"].as_str().ok_or("missing swarm")?.to_owned();
            let response = crate::wormhole::phone_call(run, machine, request)?;
            if !crate::wormhole::mirrors(run).contains(&(machine.into(), request_swarm)) {
                return Err("mirror disconnected".into());
            }
            Ok(response)
        });
        match reply {
            Ok(value) => value,
            Err(error) => self.error(&q, &error),
        }
    }

    fn forward(
        &self,
        q: &Query,
        routes: &[(String, String)],
        call: impl FnOnce(&str, Value) -> Result<Value, String>,
    ) -> Result<Value, String> {
        let mut out = json!({"id":q.id,"desktop":self.desktop,"stale":false});
        if matches!(q.action, Action::Routes {}) {
            out["routes"] = routes
                .iter()
                .map(|(machine, swarm)| json!({"machine":machine,"swarm":swarm}))
                .collect();
        } else {
            let mut request = serde_json::to_value(&q.action).map_err(|e| e.to_string())?;
            let machine = q.machine.as_deref().ok_or("missing machine")?;
            if let Some(fields) = request.as_object_mut() {
                fields.retain(|k, value| k == "reply" || !value.is_null());
            }
            if !routes
                .iter()
                .any(|(m, s)| m == machine && request["swarm"] == *s)
            {
                return Err("mirror disconnected".into());
            }
            request["id"] = json!(q.id);
            request["slot"] = json!(self.slot);
            request["slot_epoch"] = json!(self.epoch);
            let node = request["node"].clone();
            if node.as_str() == Some("") || (node.is_null() && !request["cursor"].is_null()) {
                return Err("missing node".into());
            }
            out["machine"] = json!(machine);
            out["swarm"] = request["swarm"].clone();
            let result = call(machine, request)?;
            if let Some(error) = result["error"].as_str() {
                return Err(error.into());
            }
            if result["stale"] == true
                || (!matches!(q.action, Action::Answer { .. } | Action::Status { .. })
                    && result["node"].is_null())
                || (!result["swarm"].is_null() && result["swarm"] != out["swarm"])
                || (!result["node"].is_null() && !node.is_null() && result["node"] != node)
            {
                return Err("stale mirror".into());
            }
            out["node"] = if node.is_null() {
                result["node"].clone()
            } else {
                node
            };
            if out["node"].as_str().is_none_or(str::is_empty) {
                return Err("missing node".into());
            }
            match &q.action {
                Action::Summary { .. } | Action::Questions { .. } => {
                    let rows = if matches!(q.action, Action::Summary { .. }) {
                        "seats"
                    } else {
                        "questions"
                    };
                    let items = result[rows].as_array().ok_or("missing mirror rows")?;
                    if items.iter().any(|row| row["swarm"] != out["swarm"]) {
                        return Err("wrong swarm".into());
                    }
                    out[rows] = result[rows].clone();
                    out["next"] = result["next"].clone();
                    if rows == "seats" {
                        out["swarms"] = result["swarms"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|row| row["id"] == out["swarm"])
                            .cloned()
                            .collect();
                        out["epoch"] = result["epoch"].clone();
                        out["cursor"] = result["cursor"].clone();
                    }
                }
                Action::Follow {
                    seat, generation, ..
                } => {
                    if result["seat"] != json!(seat) || result["generation"] != *generation {
                        return Err("stale follower".into());
                    }
                    for k in ["seat", "generation", "lines", "cursor", "reset"] {
                        out[k] = result[k].clone();
                    }
                }
                Action::Answer { op_id, .. } | Action::Status { op_id, .. } => {
                    if result["op_id"] != json!(op_id) {
                        return Err("unknown outcome".into());
                    }
                    out["op_id"] = json!(op_id);
                    out["result"] = result["result"].clone();
                }
                Action::Routes {} => unreachable!(),
            }
        }
        // The owner abbreviates oversized rows and issues snapshot cursors.
        let count = ["seats", "swarms", "questions", "routes"]
            .iter()
            .filter_map(|k| out[*k].as_array())
            .map(Vec::len)
            .sum::<usize>();
        let page = json!({"mirror":out});
        if count > 128 || serde_json::to_vec(&page).unwrap().len() >= 48 * 1024 {
            return Err("mirror page too large".into());
        }
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::{TcpListener, TcpStream};

    #[tokio::test]
    async fn proof_precedes_credentials_and_rotation_ends_slot() {
        let dir = tempfile::tempdir().unwrap();
        let run = dir.path();
        fs::create_dir(run.join("phone")).unwrap();
        let token = "a".repeat(64);
        fs::write(run.join("phone/token"), &token).unwrap();
        let key = desktop(run).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let slot = Ulid::new();
        let mut prior = None;
        for (challenge, mirror) in [
            (false, false),
            (false, true),
            (true, false),
            (true, true),
            (true, true),
        ] {
            let (reader, mut writer) = TcpStream::connect(listener.local_addr().unwrap())
                .await
                .unwrap()
                .into_split();
            let mut reader = BufReader::new(reader);
            let (server, mut output) = listener.accept().await.unwrap().0.into_split();
            let mut input = BufReader::new(server);
            let phone = async {
                if challenge {
                    let nonce = hex(&Ulid::new().to_bytes()).repeat(2);
                    send(
                        &mut writer,
                        &json!({"challenge":{"mirror":1,"nonce":nonce}}),
                    )
                    .await
                    .unwrap();
                    let mut line = vec![];
                    assert!(read_line(&mut reader, &mut line).await.unwrap());
                    let proof: Value = serde_json::from_slice(&line).unwrap();
                    assert_eq!(
                        proof["proof"]["desktop"],
                        hex(key.verifying_key().as_bytes())
                    );
                    let expected = key.sign(format!("bboxy-phone-mirror/1:{nonce}").as_bytes());
                    assert_eq!(proof["proof"]["signature"], hex(&expected.to_bytes()));
                }
                let mut hello = json!({"token":token,"device":"test"});
                if mirror {
                    hello["mirror"] = json!(1);
                    hello["slot"] = json!(slot);
                }
                send(&mut writer, &json!({"hello":hello})).await.unwrap();
            };
            let (_, result) = tokio::join!(phone, admit(run, &mut input, &mut output));
            if mirror && !challenge {
                assert!(result.is_err());
                continue;
            }
            let (_, session) = result.unwrap();
            assert_eq!(session.is_some(), mirror);
            if let Some(session) = session {
                assert_eq!(session.slot, slot);
                assert_ne!(prior, Some(session.epoch));
                prior = Some(session.epoch);
                assert!(session.current(run));
                fs::write(run.join("phone/token"), "b".repeat(64)).unwrap();
                assert!(!session.current(run));
                fs::write(run.join("phone/token"), &token).unwrap();
            }
        }
    }

    #[test]
    fn closed_methods_and_scoped_replies() {
        let session = Session {
            desktop: "pin".into(),
            token: String::new(),
            slot: Ulid::new(),
            epoch: Ulid::new(),
        };
        let swarm = Ulid::new();
        let seat = Ulid::new();
        let routes = vec![("east".into(), swarm.to_string())];
        let mut query = json!({"id":Ulid::new(),"machine":"east","swarm":swarm,"method":"summary"});
        let parse = |q: &Value| serde_json::from_value::<Query>(q.clone()).unwrap();
        let heartbeat = parse(&json!({"method":"routes","id":query["id"]}));
        let live = session
            .forward(&heartbeat, &routes, |_, _| panic!())
            .unwrap();
        assert_eq!(live["mirror"]["id"], query["id"]);
        assert_eq!(live["mirror"]["desktop"], "pin");
        assert_eq!(live["mirror"]["stale"], false);
        assert_eq!(live["mirror"]["routes"][0]["machine"], "east");
        let summary = parse(&query);
        assert!(session.forward(&summary, &[], |_, _| panic!()).is_err());
        let page=session.forward(&summary,&routes,|machine,r|{
            assert_eq!(machine,"east");
            assert_eq!(r["slot"],json!(session.slot));
            assert_eq!(r["slot_epoch"],json!(session.epoch));
            assert!(r.get("node").is_none());
            Ok(json!({"node":"N","seats":[{"id":seat,"swarm":swarm}],"swarms":[{"id":swarm},{"id":Ulid::new()}],"next":"more"}))
        }).unwrap();
        assert_eq!(page["mirror"]["next"], "more");
        assert_eq!(page["mirror"]["swarms"].as_array().unwrap().len(), 1);
        assert!(session.forward(&summary,&routes,|_,_|Ok(json!({"node":"N","seats":[{"swarm":swarm,"id":seat,"title":"x".repeat(50000)}]}))).is_err());
        query["method"] = json!("questions");
        assert!(serde_json::from_value::<Query>(query.clone()).is_err());
        query["node"] = json!("N");
        for bad in [
            json!({"node":"other","questions":[]}),
            json!({"node":"N","questions":[{"swarm":Ulid::new()}]}),
        ] {
            assert!(
                session
                    .forward(&parse(&query), &routes, |_, _| Ok(bad))
                    .is_err()
            );
        }
        query["seat"] = json!(seat);
        query["generation"] = json!(4);
        query["method"] = json!("follow");
        for method in [
            "input", "take", "resize", "steer", "harness", "spawn", "follow",
        ] {
            let mut raw = query.clone();
            raw["method"] = json!(method);
            raw["bytes"] = json!([65]);
            assert!(serde_json::from_value::<Query>(raw).is_err());
        }
        let follow = parse(&query);
        for gen_num in [3, 4] {
            let result=session.forward(&follow,&routes,|_,_|Ok(json!({"node":"N","seat":seat,"generation":gen_num,"lines":["hello"],"cursor":"1","reset":false})));
            assert_eq!(result.is_ok(), gen_num == 4);
        }
        let op = Ulid::new();
        query["method"] = json!("answer");
        query["item"] = json!(Ulid::new());
        query["reply"] = json!({"choice":1});
        query["op_id"] = json!(op);
        let status = parse(
            &json!({"id":Ulid::new(),"machine":"east","swarm":swarm,"method":"status","node":"N","op_id":op}),
        );
        session
            .forward(&status, &routes, |_, r| {
                assert_eq!(r["method"], "answer_status");
                Ok(json!({"op_id":op,"result":{"status":"applied"}}))
            })
            .unwrap();
        let answer = parse(&query);
        let reply = session
            .forward(&answer, &routes, |_, r| {
                assert_eq!(r["node"], "N");
                assert_eq!(r["op_id"], json!(op));
                Ok(json!({"op_id":op,"result":"applied"}))
            })
            .unwrap();
        assert_eq!(reply["mirror"]["result"], "applied");
    }
}
