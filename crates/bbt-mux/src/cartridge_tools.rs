// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Native tools exposed on explicitly granted cartridge ports: `workspace` reads files,
//! `wallet` spends from the swarm's delegated wallet allowances.
use crate::knowledge::BboxySource;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
};

const MAX_REQUEST_BYTES: usize = 4096;
const MAX_READ_BYTES: usize = 32 * 1024;

#[derive(Clone, Debug)]
pub struct WorkspaceRead(Arc<File>);

impl WorkspaceRead {
    /// Construct on the IO worker after the pane owner has granted this root.
    pub fn new(root: &Path) -> crate::knowledge::data_source::Result<Self> {
        bbt_rt::assert_not_ui_thread();
        Ok(Self(Arc::new(BboxySource::resource_directory(root)?)))
    }

    /// Dispatch at most one guest request on the cartridge's IO worker.
    /// A full inbox leaves the next request in the outbox for a later turn.
    pub fn serve_one(&self, cart: &mut bboxy450_wasm::Cart) -> bool {
        bbt_rt::assert_not_ui_thread();
        if !cart.can_receive("workspace") {
            return false;
        }
        let port = cart.port("workspace").expect("inbox capacity checked");
        let Some(bytes) = port.outbox.pop_front() else {
            return false;
        };
        let reply = serde_json::to_vec(&self.request(&bytes)).expect("tool response is JSON");
        port.inbox.push_back(reply);
        true
    }

    /// Serve one bounded request on the IO worker. The workspace is selected
    /// by the host grant; the request can select a relative path and byte range.
    pub fn request(&self, bytes: &[u8]) -> Value {
        bbt_rt::assert_not_ui_thread();
        if bytes.len() > MAX_REQUEST_BYTES {
            return error(None, "request_too_large", "request exceeds 4096 bytes");
        }
        let Ok(request) = serde_json::from_slice::<Request>(bytes) else {
            return error(None, "invalid_request", "expected a versioned tool request");
        };
        if request.version != 1 {
            return error(
                Some(request.id),
                "invalid_version",
                "expected tool protocol version 1",
            );
        }
        let data = match request.call {
            Call::List => Ok(json!({"tools":[{"name":"read","max_bytes":MAX_READ_BYTES}]})),
            Call::Read {
                path,
                offset,
                length,
            } => self.read(&path, offset, length),
        };
        match data {
            Ok(data) => json!({"version":1,"id":request.id,"result":data}),
            Err((code, reason)) => error(Some(request.id), code, reason),
        }
    }

    fn read(
        &self,
        path: &str,
        offset: u64,
        length: usize,
    ) -> Result<Value, (&'static str, String)> {
        if length == 0 || length > MAX_READ_BYTES {
            return Err((
                "read_limit",
                format!("length must be between 1 and {MAX_READ_BYTES}"),
            ));
        }
        let dir = self
            .0
            .try_clone()
            .map_err(|e| ("file_unavailable", e.to_string()))?;
        let (mut file, size) = BboxySource::open_resource_at(dir, Path::new(path))
            .map_err(|reason| ("file_unavailable", reason.to_string()))?;
        if offset > size {
            return Err(("read_range", "offset exceeds file size".into()));
        }
        file.seek(SeekFrom::Start(offset))
            .map_err(|reason| ("file_read_failed", reason.to_string()))?;
        let mut bytes = Vec::new();
        file.take(length as u64)
            .read_to_end(&mut bytes)
            .map_err(|reason| ("file_read_failed", reason.to_string()))?;
        let next = offset + bytes.len() as u64;
        Ok(
            json!({"data":STANDARD.encode(bytes),"encoding":"base64","next":next,"eof":next >= size}),
        )
    }
}

/// The `wallet` port: a cartridge spends from its granting swarm's allowances.
///
/// The pane owner grants the port for one swarm; the cartridge never names its swarm.
/// Requests are `{"version":1,"id":N,"method":"list"|"balance"|"send",...}` with the
/// `wallet_*` tool arguments; `send` takes an optional `op` (at most 64 bytes) so a cartridge
/// can retry a spend without paying twice. Replies are the tool's data or error.
#[derive(Clone, Debug)]
pub struct WalletPort {
    dir: std::path::PathBuf,
    spender: bboxy450_wallet::Spender,
}

impl WalletPort {
    /// `run_dir` is the mux run directory; `swarm` the granting swarm; `by` names the pane.
    pub fn new(run_dir: &Path, swarm: &str, by: &str) -> Self {
        Self {
            dir: crate::mcp::wallet::dir(run_dir),
            spender: bboxy450_wallet::Spender {
                swarm: swarm.into(),
                by: by.into(),
            },
        }
    }

    /// Serve at most one guest request on the cartridge's IO worker.
    pub fn serve_one(&self, cart: &mut bboxy450_wasm::Cart) -> bool {
        bbt_rt::assert_not_ui_thread();
        if !cart.can_receive("wallet") {
            return false;
        }
        let port = cart.port("wallet").expect("inbox capacity checked");
        let Some(bytes) = port.outbox.pop_front() else {
            return false;
        };
        let reply = serde_json::to_vec(&self.request(&bytes)).expect("tool response is JSON");
        port.inbox.push_back(reply);
        true
    }

    /// One request, blocking on chain RPC: call it on the IO worker.
    pub fn request(&self, bytes: &[u8]) -> Value {
        bbt_rt::assert_not_ui_thread();
        if bytes.len() > MAX_REQUEST_BYTES {
            return error(None, "request_too_large", "request exceeds 4096 bytes");
        }
        let Ok(Value::Object(mut args)) = serde_json::from_slice::<Value>(bytes) else {
            return error(None, "invalid_request", "expected a versioned tool request");
        };
        let id = args.remove("id").and_then(|v| v.as_u64()).map(|v| v as u32);
        let Some(id) = id else {
            return error(None, "invalid_request", "expected a request id");
        };
        if args.remove("version") != Some(json!(1)) {
            return error(
                Some(id),
                "invalid_version",
                "expected tool protocol version 1",
            );
        }
        let method = args.remove("method");
        let op = args.remove("op");
        let result = (|| -> bboxy450_wallet::Result<Value> {
            let wallets = bboxy450_wallet::Wallets::open(&self.dir)?;
            let invalid = |e: serde_json::Error| bboxy450_wallet::Error {
                code: "invalid_request",
                message: e.to_string(),
            };
            match method.as_ref().and_then(Value::as_str) {
                Some("list") => wallets.list(Some(&self.spender.swarm)),
                Some("balance") => {
                    let b: WalletBalance =
                        serde_json::from_value(Value::Object(args)).map_err(invalid)?;
                    wallets.balance(&b.wallet, &b.chain, &b.assets)
                }
                Some("send") => {
                    let op = match op {
                        Some(Value::String(op)) if !op.is_empty() && op.len() <= 64 => {
                            format!("{}:{op}", self.spender.by)
                        }
                        None => ulid::Ulid::new().to_string(),
                        Some(_) => {
                            return Err(bboxy450_wallet::Error {
                                code: "invalid_request",
                                message: "op is a string of 1-64 bytes".into(),
                            });
                        }
                    };
                    let t: bboxy450_wallet::Transfer =
                        serde_json::from_value(Value::Object(args)).map_err(invalid)?;
                    wallets.send(&self.spender, &op, &t)
                }
                _ => Err(bboxy450_wallet::Error {
                    code: "invalid_request",
                    message: "method is list, balance or send".into(),
                }),
            }
        })();
        match result {
            Ok(data) => json!({"version":1,"id":id,"result":data}),
            Err(e) => error(Some(id), e.code, e.message),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WalletBalance {
    wallet: String,
    chain: String,
    #[serde(default)]
    assets: Vec<String>,
}

#[derive(Deserialize)]
struct Request {
    version: u16,
    id: u32,
    #[serde(flatten)]
    call: Call,
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Call {
    List,
    Read {
        path: String,
        offset: u64,
        length: usize,
    },
}

fn error(id: Option<u32>, code: &str, message: impl Into<String>) -> Value {
    json!({"version":1,"id":id,"error":{"code":code,"message":message.into()}})
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use tempfile::tempdir;

    #[test]
    fn real_guest_receives_only_its_granted_workspace_reply() {
        use bboxy450_wasm::{Cart, Input, Limits};
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("part"), b"CAD").unwrap();
        let grant = WorkspaceRead::new(dir.path()).unwrap();
        let request =
            br#"{"version":1,"id":92,"method":"read","path":"part","offset":0,"length":3}"#;
        let encoded = request
            .iter()
            .map(|b| format!("\\{b:02x}"))
            .collect::<String>();
        let request_len = request.len();
        let module = wat::parse_str(format!(
            r#"(module
          (import "bboxy" "send" (func $send (param i32 i32 i32 i32) (result i32)))
          (import "bboxy" "recv" (func $recv (param i32 i32 i32 i32) (result i32)))
          (memory (export "memory") 1)
          (data (i32.const 0) "workspace")
          (data (i32.const 16) "{encoded}")
          (global $phase (mut i32) (i32.const 0))
          (func (export "state") (result i32) i32.const 1024)
          (func (export "state_size") (result i32) i32.const 516)
          (func (export "frame") (param f32)
            i32.const 1024
            global.get $phase i32.eqz
            if (result i32)
              i32.const 0 i32.const 9 i32.const 16 i32.const {request_len} call $send
              i32.const 1 global.set $phase
            else
              i32.const 0 i32.const 9 i32.const 1028 i32.const 512 call $recv
            end
            i32.store))"#
        ))
        .unwrap();
        let input = Input::default();
        let mut denied = Cart::new(&module, &[], Limits::default()).unwrap();
        denied.frame(0., &input).unwrap();
        assert!(!grant.serve_one(&mut denied));
        assert_eq!(&denied.state().unwrap()[..4], &(-1_i32).to_le_bytes());
        let mut cart = Cart::new(
            &module,
            &["workspace"],
            Limits {
                queue: 1,
                ..Limits::default()
            },
        )
        .unwrap();
        cart.frame(0., &input).unwrap();
        cart.port("workspace")
            .unwrap()
            .inbox
            .push_back(b"pending".to_vec());
        assert!(!grant.serve_one(&mut cart));
        assert_eq!(cart.port("workspace").unwrap().outbox.len(), 1);
        cart.port("workspace").unwrap().inbox.clear();
        assert!(grant.serve_one(&mut cart));
        assert!(!grant.serve_one(&mut cart));
        cart.frame(0., &input).unwrap();
        let state = cart.state().unwrap();
        let len = u32::from_le_bytes(state[..4].try_into().unwrap()) as usize;
        let reply: Value = serde_json::from_slice(&state[4..4 + len]).unwrap();
        assert_eq!(reply["id"], 92);
        assert_eq!(reply["result"]["data"], STANDARD.encode(b"CAD"));
    }

    #[test]
    fn workspace_grant_tracks_the_open_directory() {
        let fixture = tempdir().unwrap();
        let root = fixture.path().join("work");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("part"), b"original").unwrap();
        let grant = WorkspaceRead::new(&root).unwrap();
        let renamed = fixture.path().join("moved");
        fs::rename(&root, &renamed).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(root.join("part"), b"replacement").unwrap();
        symlink(root.join("part"), renamed.join("alias")).unwrap();
        let call = |name: &str, length: usize| {
            grant.request(
                &serde_json::to_vec(&json!({
                    "version":1,"id":7,"method":"read","path":name,"offset":1,"length":length
                }))
                .unwrap(),
            )
        };
        let reply = call("part", 3);
        assert_eq!(reply["result"]["data"], STANDARD.encode(b"rig"));
        assert_eq!(reply["result"]["next"], 4);
        assert_eq!(reply["result"]["eof"], false);
        assert_eq!(reply["id"], 7);
        for name in ["alias", "../work/part", root.join("part").to_str().unwrap()] {
            assert_eq!(call(name, 3)["error"]["code"], "file_unavailable");
        }
        assert_eq!(
            call("part", MAX_READ_BYTES + 1)["error"]["code"],
            "read_limit"
        );
        assert_eq!(
            grant.request(&vec![0; MAX_REQUEST_BYTES + 1])["error"]["code"],
            "request_too_large"
        );
    }

    #[test]
    fn real_guest_spends_only_through_its_granted_wallet_port() {
        use bboxy450_wasm::{Cart, Input, Limits};
        let run = tempdir().unwrap();
        let wallets = bboxy450_wallet::Wallets::open(&crate::mcp::wallet::dir(run.path())).unwrap();
        wallets.create("ops", "evm", "seat:oracle").unwrap();
        let grant = |swarm: &str| bboxy450_wallet::Grant {
            wallet: "ops".into(),
            swarm: swarm.into(),
            chain: "base".into(),
            asset: "native".into(),
            budget: "0.01".into(),
            per_tx: None,
            expires_ms: None,
        };
        wallets.allow(&grant("swarm-a"), "seat:oracle").unwrap();
        // Every chain read is supplied, so this witness never leaves the machine.
        let request = br#"{"version":1,"id":5,"method":"send","op":"buy-1","wallet":"ops","chain":"base","asset":"native","to":"0x000000000000000000000000000000000000dEaD","amount":"0.001","dry_run":true,"nonce":0,"gas":21000,"max_fee":"1000000000","tip":"1000000"}"#;
        let encoded = request
            .iter()
            .map(|b| format!("\\{b:02x}"))
            .collect::<String>();
        let module = wat::parse_str(format!(
            r#"(module
          (import "bboxy" "send" (func $send (param i32 i32 i32 i32) (result i32)))
          (memory (export "memory") 1)
          (data (i32.const 0) "wallet")
          (data (i32.const 16) "{encoded}")
          (func (export "frame") (param f32)
            i32.const 0 i32.const 6 i32.const 16 i32.const {len} call $send drop))"#,
            len = request.len()
        ))
        .unwrap();
        let input = Input::default();
        let port = WalletPort::new(run.path(), "swarm-a", "pane:test");
        let mut denied = Cart::new(&module, &[], Limits::default()).unwrap();
        denied.frame(0., &input).unwrap();
        assert!(!port.serve_one(&mut denied), "no grant, no port");
        let mut cart = Cart::new(&module, &["wallet"], Limits::default()).unwrap();
        cart.frame(0., &input).unwrap();
        assert!(port.serve_one(&mut cart));
        let reply: Value =
            serde_json::from_slice(&cart.port("wallet").unwrap().inbox.pop_front().unwrap())
                .unwrap();
        assert_eq!(reply["id"], 5);
        assert_eq!(reply["result"]["dry_run"], true, "{reply}");
        assert!(reply["result"]["raw"].as_str().unwrap().starts_with("0x02"));
        assert_eq!(reply["result"]["charge"], "0.001021");

        let other = WalletPort::new(run.path(), "swarm-b", "pane:other");
        let refused = other.request(request);
        assert_eq!(
            refused["error"]["code"], "no_allowance",
            "another swarm's grant spends nothing"
        );
        let listed = port.request(br#"{"version":1,"id":6,"method":"list"}"#);
        assert_eq!(
            listed["result"]["wallets"][0]["allowances"][0]["yours"],
            true
        );
        assert_eq!(
            port.request(br#"{"version":2,"id":7,"method":"list"}"#)["error"]["code"],
            "invalid_version"
        );
    }
}
