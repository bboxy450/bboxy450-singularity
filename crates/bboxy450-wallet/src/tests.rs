// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Wallet witnesses against a local JSON-RPC node that answers like Base.
use super::*;
use std::io::Read;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

const USDC: &str = "0x036cbd53842c5426634e7929541ec2318f3dcf7e";

/// How the mock answers `eth_sendRawTransaction`.
#[derive(Clone, Copy, PartialEq)]
enum Broadcast {
    Accept,
    Reject,
    Drop,
}

struct Node {
    url: String,
    raw: Arc<Mutex<Vec<String>>>,
    mode: Arc<Mutex<Broadcast>>,
}

fn node() -> Node {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let raw = Arc::new(Mutex::new(Vec::new()));
    let mode = Arc::new(Mutex::new(Broadcast::Accept));
    let (seen, how) = (raw.clone(), mode.clone());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let (seen, how) = (seen.clone(), how.clone());
            std::thread::spawn(move || {
                loop {
                    let mut head = Vec::new();
                    let mut byte = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") {
                        if stream.read(&mut byte).unwrap_or(0) == 0 {
                            return;
                        }
                        head.push(byte[0]);
                    }
                    let head = String::from_utf8_lossy(&head).to_ascii_lowercase();
                    let len: usize = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .map_or(0, |v| v.trim().parse().unwrap());
                    let mut body = vec![0u8; len];
                    stream.read_exact(&mut body).unwrap();
                    let request: Value = serde_json::from_slice(&body).unwrap();
                    let result = match request["method"].as_str().unwrap() {
                        "eth_getTransactionCount" => json!("0x7"),
                        "eth_maxPriorityFeePerGas" => json!("0x3b9aca00"),
                        "eth_getBlockByNumber" => json!({"baseFeePerGas":"0x5f5e100"}),
                        "eth_estimateGas" => json!("0x5208"),
                        "eth_getBalance" => json!("0xde0b6b3a7640000"),
                        "eth_call" => json!(format!("0x{:064x}", 2_500_000u64)),
                        "eth_sendRawTransaction" => {
                            let raw = request["params"][0].as_str().unwrap().to_owned();
                            seen.lock().unwrap().push(raw.clone());
                            match *how.lock().unwrap() {
                                Broadcast::Accept => {
                                    json!(evm::hex0x(&evm::keccak(&evm::parse_hex(&raw).unwrap())))
                                }
                                Broadcast::Reject => {
                                    let reply = json!({"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"insufficient funds for gas * price + value"}});
                                    respond(&mut stream, &reply);
                                    continue;
                                }
                                Broadcast::Drop => return,
                            }
                        }
                        other => panic!("unexpected {other}"),
                    };
                    respond(
                        &mut stream,
                        &json!({"jsonrpc":"2.0","id":request["id"],"result":result}),
                    );
                }
            });
        }
    });
    Node { url, raw, mode }
}

fn respond(stream: &mut std::net::TcpStream, reply: &Value) {
    let body = serde_json::to_vec(reply).unwrap();
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(&body);
}

fn wallets(node: &Node) -> (tempfile::TempDir, Wallets) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("wallets");
    let w = Wallets::open(&root).unwrap();
    std::fs::write(
        root.join("chains.json"),
        serde_json::to_vec(&json!({"test":{"id":84532,"rpc":node.url,"usdc":USDC}})).unwrap(),
    )
    .unwrap();
    (dir, w)
}

fn grant(swarm: &str, asset: &str, budget: &str, per_tx: Option<&str>) -> Grant {
    Grant {
        wallet: "ops".into(),
        swarm: swarm.into(),
        chain: "test".into(),
        asset: asset.into(),
        budget: budget.into(),
        per_tx: per_tx.map(Into::into),
        expires_ms: None,
    }
}

fn transfer(asset: &str, amount: &str) -> Transfer {
    Transfer {
        wallet: "ops".into(),
        chain: "test".into(),
        asset: asset.into(),
        to: "0x000000000000000000000000000000000000dEaD".into(),
        amount: amount.into(),
        data: None,
        dry_run: false,
        nonce: None,
        gas: None,
        max_fee: None,
        tip: None,
    }
}

fn swarm(name: &str) -> Spender {
    Spender {
        swarm: name.into(),
        by: format!("seat:{name}-worker"),
    }
}

/// Decode a top-level RLP list into its items' payloads (no nesting needed beyond one level).
fn rlp_items(bytes: &[u8]) -> Vec<Vec<u8>> {
    fn item(b: &[u8]) -> (Vec<u8>, usize) {
        match b[0] {
            p @ 0..=0x7f => (vec![p], 1),
            p @ 0x80..=0xb7 => {
                let n = (p - 0x80) as usize;
                (b[1..1 + n].to_vec(), 1 + n)
            }
            p @ 0xb8..=0xbf => {
                let l = (p - 0xb7) as usize;
                let n = b[1..1 + l]
                    .iter()
                    .fold(0usize, |a, x| a * 256 + *x as usize);
                (b[1 + l..1 + l + n].to_vec(), 1 + l + n)
            }
            p @ 0xc0..=0xf7 => {
                let n = (p - 0xc0) as usize;
                (b[1..1 + n].to_vec(), 1 + n)
            }
            p => {
                let l = (p - 0xf7) as usize;
                let n = b[1..1 + l]
                    .iter()
                    .fold(0usize, |a, x| a * 256 + *x as usize);
                (b[1 + l..1 + l + n].to_vec(), 1 + l + n)
            }
        }
    }
    let (body, _) = item(bytes);
    let mut out = Vec::new();
    let mut at = 0;
    while at < body.len() {
        let (payload, used) = item(&body[at..]);
        out.push(payload);
        at += used;
    }
    out
}

fn int(bytes: &[u8]) -> u128 {
    bytes.iter().fold(0, |a, b| a * 256 + u128::from(*b))
}

/// Recover the signer of a raw EIP-1559 transaction and return its decoded fields.
fn signer(raw: &str) -> (evm::Address, Vec<Vec<u8>>) {
    let raw = evm::parse_hex(raw).unwrap();
    assert_eq!(raw[0], 2, "typed EIP-1559 envelope");
    let fields = rlp_items(&raw[1..]);
    assert_eq!(fields.len(), 12);
    let unsigned = evm::Tx {
        chain_id: int(&fields[0]) as u64,
        nonce: int(&fields[1]) as u64,
        tip: int(&fields[2]),
        max_fee: int(&fields[3]),
        gas: int(&fields[4]) as u64,
        to: fields[5].clone().try_into().unwrap(),
        value: int(&fields[6]),
        data: fields[7].clone(),
    };
    let mut rs = [0u8; 64];
    rs[32 - fields[10].len()..32].copy_from_slice(&fields[10]);
    rs[64 - fields[11].len()..].copy_from_slice(&fields[11]);
    let signature = k256::ecdsa::Signature::from_slice(&rs).unwrap();
    let recovery = k256::ecdsa::RecoveryId::new(int(&fields[9]) == 1, false);
    let key = k256::ecdsa::VerifyingKey::recover_from_prehash(
        &unsigned.signing_hash(),
        &signature,
        recovery,
    )
    .unwrap();
    (evm::address_of(&key), fields)
}

#[test]
fn units_round_trip_and_refuse_extra_precision() {
    assert_eq!(parse_units("1.5", 6).unwrap(), 1_500_000);
    assert_eq!(parse_units("0.000001", 6).unwrap(), 1);
    assert_eq!(parse_units("2", 18).unwrap(), 2_000_000_000_000_000_000);
    assert_eq!(parse_units(".5", 1).unwrap(), 5);
    assert_eq!(
        parse_units("1.0000001", 6).unwrap_err().code,
        "invalid_amount"
    );
    assert_eq!(parse_units("-1", 6).unwrap_err().code, "invalid_amount");
    assert_eq!(parse_units("", 6).unwrap_err().code, "invalid_amount");
    assert_eq!(format_units(1_500_000, 6), "1.5");
    assert_eq!(format_units(1, 6), "0.000001");
    assert_eq!(format_units(0, 18), "0");
}

#[test]
fn create_keeps_the_key_in_custody_and_refuses_kinds_without_adapters() {
    let node = node();
    let (_dir, w) = wallets(&node);
    let made = w.create("ops", "evm", "seat:oracle").unwrap();
    let address = made["address"].as_str().unwrap();
    let key = w.key("ops").unwrap();
    assert_eq!(
        evm::checksum(&evm::address_of(key.verifying_key())),
        address
    );
    let meta = std::fs::read_to_string(w.dir().join("ops.json")).unwrap();
    assert!(
        !meta.contains(&hex::encode(key.to_bytes())),
        "no secret beside the address"
    );
    assert_eq!(
        w.create("ops", "evm", "x").unwrap_err().code,
        "wallet_exists"
    );
    assert_eq!(
        w.create("visa", "card", "x").unwrap_err().code,
        "no_adapter"
    );
    assert_eq!(
        w.create("Bad Name", "evm", "x").unwrap_err().code,
        "invalid_wallet"
    );
    let listed = w.list(Some("a")).unwrap();
    assert_eq!(listed["wallets"][0]["address"], address);
    assert!(
        listed["chains"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "base")
    );
}

#[test]
fn a_swarm_spends_inside_its_allowance_without_asking() {
    let node = node();
    let (_dir, w) = wallets(&node);
    let address = w.create("ops", "evm", "seat:oracle").unwrap()["address"]
        .as_str()
        .unwrap()
        .to_owned();
    let t = transfer("native", "0.001");
    assert_eq!(
        w.send(&swarm("a"), "op1", &t).unwrap_err().code,
        "no_allowance"
    );
    w.allow(&grant("a", "native", "0.01", Some("0.005")), "seat:oracle")
        .unwrap();
    assert_eq!(
        w.send(&swarm("b"), "op1", &t).unwrap_err().code,
        "no_allowance"
    );

    let sent = w.send(&swarm("a"), "op1", &t).unwrap();
    assert_eq!(sent["outcome"], "sent", "{sent}");
    let raws = node.raw.lock().unwrap().clone();
    assert_eq!(raws.len(), 1);
    let (from, fields) = signer(&raws[0]);
    assert_eq!(
        evm::checksum(&from),
        address,
        "the wallet's own key signed it"
    );
    assert_eq!(int(&fields[0]), 84532);
    assert_eq!(int(&fields[1]), 7, "pending nonce from the node");
    assert_eq!(int(&fields[4]), 21000 + 21000 / 5, "estimate plus margin");
    assert_eq!(int(&fields[6]), 1_000_000_000_000_000);
    assert_eq!(
        sent["tx"],
        evm::hex0x(&evm::keccak(&evm::parse_hex(&raws[0]).unwrap()))
    );
    // charge = value + gas * (2 * base + tip) = 0.001 + 25200 * 1.2 gwei
    assert_eq!(sent["charge"], "0.00103024");
    assert_eq!(sent["remaining"], "0.00896976");

    let again = w.send(&swarm("a"), "op1", &t).unwrap();
    assert_eq!(again["replayed"], true);
    assert_eq!(node.raw.lock().unwrap().len(), 1, "one op, one broadcast");

    assert_eq!(
        w.send(&swarm("a"), "op2", &transfer("native", "0.006"))
            .unwrap_err()
            .code,
        "over_per_tx"
    );
    // Each spend charges 0.00103024: nine fit in 0.01, the tenth does not.
    let mut sent = 1;
    let refusal = loop {
        match w.send(
            &swarm("a"),
            &format!("more{sent}"),
            &transfer("native", "0.001"),
        ) {
            Ok(_) => sent += 1,
            Err(e) => break e,
        }
        assert!(sent < 20, "the budget never stopped a spend");
    };
    assert_eq!(refusal.code, "over_budget");
    assert_eq!(sent, 9);
    let view = w.list(Some("a")).unwrap();
    assert_eq!(view["wallets"][0]["allowances"][0]["spent"], "0.00927216");
    assert_eq!(view["wallets"][0]["allowances"][0]["yours"], true);
}

#[test]
fn rejection_refunds_and_a_lost_reply_keeps_the_charge() {
    let node = node();
    let (_dir, w) = wallets(&node);
    w.create("ops", "evm", "o").unwrap();
    w.allow(&grant("a", "native", "1", None), "o").unwrap();
    *node.mode.lock().unwrap() = Broadcast::Reject;
    let rejected = w
        .send(&swarm("a"), "r", &transfer("native", "0.1"))
        .unwrap();
    assert_eq!(rejected["outcome"], "rejected");
    assert_eq!(rejected["remaining"], "1");
    *node.mode.lock().unwrap() = Broadcast::Drop;
    let lost = w
        .send(&swarm("a"), "u", &transfer("native", "0.1"))
        .unwrap();
    assert_eq!(lost["outcome"], "unknown");
    let spent = &w.list(None).unwrap()["wallets"][0]["allowances"][0]["spent"];
    assert_eq!(
        spent, "0.10003024",
        "the unknown spend stays charged, the rejected one does not"
    );
    assert!(
        lost["tx"].as_str().unwrap().starts_with("0x"),
        "the hash says where to look"
    );
}

#[test]
fn usdc_moves_by_erc20_transfer_and_charges_only_the_token() {
    let node = node();
    let (_dir, w) = wallets(&node);
    w.create("ops", "evm", "o").unwrap();
    w.allow(&grant("a", "usdc", "5", Some("2")), "o").unwrap();
    assert_eq!(
        w.send(&swarm("a"), "n", &transfer("native", "0.1"))
            .unwrap_err()
            .code,
        "no_allowance",
        "a USDC allowance does not spend ETH"
    );
    let sent = w
        .send(&swarm("a"), "u1", &transfer("usdc", "1.25"))
        .unwrap();
    assert_eq!(sent["remaining"], "3.75");
    let (_, fields) = signer(&node.raw.lock().unwrap()[0]);
    assert_eq!(evm::hex0x(&fields[5]), USDC, "sent to the token contract");
    assert_eq!(int(&fields[6]), 0, "no ETH value");
    assert_eq!(
        fields[7],
        evm::erc20_transfer(
            &evm::parse_address("0x000000000000000000000000000000000000dead").unwrap(),
            1_250_000
        )
    );
    let balance = w.balance("ops", "test", &[]).unwrap();
    assert_eq!(balance["balances"][0]["balance"], "1");
    assert_eq!(balance["balances"][1]["balance"], "2.5");
}

#[test]
fn revoke_expiry_and_dry_run() {
    let node = node();
    let (_dir, w) = wallets(&node);
    w.create("ops", "evm", "o").unwrap();
    w.allow(&grant("a", "native", "1", None), "o").unwrap();
    let mut dry = transfer("native", "0.5");
    dry.dry_run = true;
    let view = w.send(&swarm("a"), "d", &dry).unwrap();
    assert_eq!(view["dry_run"], true);
    assert!(
        node.raw.lock().unwrap().is_empty(),
        "a dry run sends nothing"
    );
    assert!(
        w.ledger("ops", 10).unwrap()["events"]
            .as_array()
            .unwrap()
            .len()
            == 1
    );
    signer(view["raw"].as_str().unwrap());

    w.allow(&grant("a", "native", "0", None), "o").unwrap();
    assert_eq!(
        w.send(&swarm("a"), "x", &transfer("native", "0.1"))
            .unwrap_err()
            .code,
        "no_allowance"
    );
    let mut past = grant("a", "native", "1", None);
    past.expires_ms = Some(1);
    w.allow(&past, "o").unwrap();
    assert_eq!(
        w.send(&swarm("a"), "y", &transfer("native", "0.1"))
            .unwrap_err()
            .code,
        "no_allowance"
    );
}

#[test]
fn concurrent_spenders_never_overspend() {
    let node = node();
    let (_dir, w) = wallets(&node);
    w.create("ops", "evm", "o").unwrap();
    // Each 0.1 ETH spend charges 0.10003024 with gas: three fit in 0.35, a fourth does not.
    w.allow(&grant("a", "native", "0.35", None), "o").unwrap();
    let dir = w.dir().to_owned();
    let handles: Vec<_> = (0..8)
        .map(|i| {
            let dir = dir.clone();
            std::thread::spawn(move || {
                let w = Wallets::open(&dir).unwrap();
                w.send(&swarm("a"), &format!("c{i}"), &transfer("native", "0.1"))
                    .map(|v| v["outcome"] == "sent")
            })
        })
        .collect();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    let sent = results.iter().filter(|r| matches!(r, Ok(true))).count();
    assert_eq!(sent, 3, "{results:?}");
    assert!(
        results
            .iter()
            .filter(|r| r.is_err())
            .all(|r| r.as_ref().unwrap_err().code == "over_budget")
    );
    let raws = node.raw.lock().unwrap().clone();
    assert_eq!(raws.len(), 3);
}

/// Live, read-only: `cargo test -p bboxy450-wallet -- --ignored live_base`.
#[test]
#[ignore = "talks to the public Base RPC"]
fn live_base_balance_reads_a_real_chain() {
    let dir = tempfile::tempdir().unwrap();
    let w = Wallets::open(&dir.path().join("w")).unwrap();
    w.create("live", "evm", "test").unwrap();
    let view = w.balance("live", "base", &[]).unwrap();
    assert_eq!(view["chain_id"], 8453);
    assert_eq!(
        view["balances"][0]["balance"], "0",
        "a fresh key holds nothing"
    );
    assert_eq!(view["balances"][1]["balance"], "0");
}

/// Live: a real Base Sepolia node parses and recovers our signature, then refuses the
/// unfunded key for funds. A bad signature would be refused as an invalid sender instead.
#[test]
#[ignore = "talks to the public Base Sepolia RPC"]
fn live_base_sepolia_recovers_our_signature() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("w");
    let w = Wallets::open(&root).unwrap();
    w.create("ops", "evm", "test").unwrap();
    let mut g = grant("a", "native", "1", None);
    g.chain = "base-sepolia".into();
    w.allow(&g, "test").unwrap();
    let mut t = transfer("native", "0.0001");
    t.chain = "base-sepolia".into();
    t.gas = Some(21000);
    let view = w.send(&swarm("a"), "live", &t).unwrap();
    eprintln!("{view}");
    assert_eq!(view["outcome"], "rejected");
    let detail = view["detail"].as_str().unwrap().to_ascii_lowercase();
    assert!(detail.contains("insufficient funds"), "{detail}");
}

#[test]
fn summary_is_one_short_line_per_wallet_and_chain() {
    assert_eq!(short("0.00103024"), "0.001");
    assert_eq!(short("0.00001"), "<0.0001");
    assert_eq!(short("12.5"), "12.5");
    assert_eq!(short("3.00001"), "3");
    assert_eq!(short("7"), "7");
    let node = node();
    let (_dir, w) = wallets(&node);
    w.create("ops", "evm", "o").unwrap();
    w.allow(&grant("a", "usdc", "5", None), "o").unwrap();
    assert_eq!(
        w.summary().unwrap(),
        vec![("ops · test".to_owned(), "1 ETH · 2.5 USDC".to_owned())]
    );
}
