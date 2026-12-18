// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Wallet tools: the MCP face of [`bboxy450_wallet`]. Python reaches them as `bboxy.wallet_*`.
//!
//! Authority comes from admission only: the spender's swarm is the caller's swarm, and only an
//! Oracle-class seat creates wallets or grants allowances. Spending inside an allowance asks
//! nobody. Every call does network IO, so it runs on a blocking worker, never on logic.
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

use super::{Call, SeatActor, tools};

pub(crate) fn handles(tool: &str) -> bool {
    matches!(
        tool,
        "wallet_list"
            | "wallet_create"
            | "wallet_allow"
            | "wallet_balance"
            | "wallet_send"
            | "wallet_ledger"
    )
}

/// The wallet directory under a run directory.
pub(crate) fn dir(run_dir: &Path) -> std::path::PathBuf {
    run_dir.join(bboxy450_wallet::DIR)
}

pub(crate) fn catalogue() -> Vec<Value> {
    let name =
        json!({"type":"string","minLength":1,"maxLength":40,"pattern":"^[a-z0-9][a-z0-9-]*$"});
    let chain = json!({"type":"string","minLength":1,"maxLength":64,"description":"base, base-sepolia, ethereum, sepolia, optimism, arbitrum, polygon, or a chain added to the wallets' chains.json"});
    let asset = json!({"type":"string","minLength":1,"maxLength":64,"description":"native (ETH/POL), usdc, or an ERC-20 token address"});
    let amount = json!({"type":"string","minLength":1,"maxLength":80,"pattern":"^[0-9]*\\.?[0-9]*$","description":"decimal in the asset's own units, e.g. \"2.5\""});
    [
        ("wallet_list", "List every wallet on this machine: its address, adapter kind, and allowances (budget, spent, remaining; `yours` marks your swarm's). Also the known chains and adapter kinds.", json!({}), json!([]), true),
        ("wallet_create", "Oracle only. Make a wallet with a fresh key held in owner-only file custody; fund it by sending to the returned address. kind evm covers Base and every EVM chain; card and fiat have no adapter yet.", json!({"wallet":name,"kind":{"type":"string","enum":["evm","card","fiat"]}}), json!(["wallet"]), false),
        ("wallet_allow", "Oracle only. Delegate a wallet to a swarm: a budget of one asset on one chain, an optional per-transaction cap and expiry (ms since epoch). Inside it the swarm's seats and cartridges spend without asking. Granting again replaces the allowance; budget \"0\" revokes it. swarm defaults to yours.", json!({"wallet":name,"swarm":{"type":"string","minLength":1,"maxLength":64},"chain":chain,"asset":asset,"budget":amount,"per_tx":amount,"expires_ms":{"type":"integer","minimum":0}}), json!(["wallet","chain","asset","budget"]), false),
        ("wallet_balance", "Read a wallet's on-chain balances: the native coin and USDC unless assets names others.", json!({"wallet":name,"chain":chain,"assets":{"type":"array","items":asset,"maxItems":8}}), json!(["wallet","chain"]), true),
        ("wallet_send", "Spend from your swarm's allowance: sign and broadcast a transfer of native coin or an ERC-20 token, or a contract call (data, native asset). Charged to the allowance before broadcast; refunded only when the node rejects it. Retrying with the same op_id returns the recorded outcome and never sends twice. dry_run signs and prices without charging or sending. outcome is sent, rejected (refunded) or unknown (charged; look up tx).", json!({"wallet":name,"chain":chain,"asset":asset,"to":{"type":"string","pattern":"^0[xX][0-9a-fA-F]{40}$"},"amount":amount,"data":{"type":"string","pattern":"^0x([0-9a-fA-F]{2})*$","maxLength":65538},"dry_run":{"type":"boolean"},"nonce":{"type":"integer","minimum":0},"gas":{"type":"integer","minimum":21000},"max_fee":{"type":"string","pattern":"^[0-9]+$","description":"wei per gas"},"tip":{"type":"string","pattern":"^[0-9]+$","description":"wei per gas"}}), json!(["wallet","chain","asset","to","amount"]), false),
        ("wallet_ledger", "Read a wallet's append-only ledger: allowances granted, spends charged, and how each ended. Newest last.", json!({"wallet":name,"limit":{"type":"integer","minimum":1,"maximum":500}}), json!(["wallet"]), true),
    ]
    .into_iter()
    .map(|(name, description, properties, required, read)| {
        json!({"name":name,"description":description,
            "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},
            "outputSchema":{"type":"object","additionalProperties":true},
            "annotations":{"readOnlyHint":read,"destructiveHint":!read,"idempotentHint":read || name == "wallet_send","openWorldHint":true}})
    })
    .collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    wallet: String,
    #[serde(default = "evm")]
    kind: String,
}

fn evm() -> String {
    "evm".into()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Allow {
    wallet: String,
    #[serde(default)]
    swarm: Option<String>,
    chain: String,
    asset: String,
    budget: String,
    #[serde(default)]
    per_tx: Option<String>,
    #[serde(default)]
    expires_ms: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Balance {
    wallet: String,
    chain: String,
    #[serde(default)]
    assets: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ledger {
    wallet: String,
    #[serde(default)]
    limit: Option<usize>,
}

/// Run one wallet call for an admitted seat. Blocking: call it off the logic thread.
pub(crate) fn run(dir: &Path, actor: &SeatActor, call: &Call) -> Value {
    let op = call.op_id;
    let mut args = call.args.clone();
    super::take_intent(&mut args);
    if let Some(obj) = args.as_object_mut() {
        obj.remove("op_id");
    }
    let oracle = actor.role.class == crate::registry::Class::Oracle;
    let by = format!("seat:{}", actor.seat_id);
    let swarm = actor.swarm_id.to_string();
    let result = (|| -> Result<Value, (String, String)> {
        let refuse = |code: &str, m: String| (code.to_owned(), m);
        let schema = |e: String| refuse("invalid_arguments", e);
        let wallets = bboxy450_wallet::Wallets::open(dir).map_err(|e| refuse(e.code, e.message))?;
        let w = |r: bboxy450_wallet::Result<Value>| r.map_err(|e| refuse(e.code, e.message));
        match call.tool.as_str() {
            "wallet_list" => {
                let _: tools::Empty = tools::parse(&args).map_err(schema)?;
                w(wallets.list(Some(&swarm)))
            }
            "wallet_create" | "wallet_allow" if !oracle => Err(refuse(
                "forbidden",
                "only an Oracle-class seat creates wallets and grants allowances".into(),
            )),
            "wallet_create" => {
                let c: Create = tools::parse(&args).map_err(schema)?;
                w(wallets.create(&c.wallet, &c.kind, &by))
            }
            "wallet_allow" => {
                let a: Allow = tools::parse(&args).map_err(schema)?;
                let grant = bboxy450_wallet::Grant {
                    wallet: a.wallet,
                    swarm: a.swarm.unwrap_or_else(|| swarm.clone()),
                    chain: a.chain,
                    asset: a.asset,
                    budget: a.budget,
                    per_tx: a.per_tx,
                    expires_ms: a.expires_ms,
                };
                w(wallets.allow(&grant, &by))
            }
            "wallet_balance" => {
                let b: Balance = tools::parse(&args).map_err(schema)?;
                w(wallets.balance(&b.wallet, &b.chain, &b.assets))
            }
            "wallet_send" => {
                let t: bboxy450_wallet::Transfer = tools::parse(&args).map_err(schema)?;
                let spender = bboxy450_wallet::Spender {
                    swarm: swarm.clone(),
                    by: by.clone(),
                };
                w(wallets.send(&spender, &op.to_string(), &t))
            }
            "wallet_ledger" => {
                let l: Ledger = tools::parse(&args).map_err(schema)?;
                w(wallets.ledger(&l.wallet, l.limit.unwrap_or(50).min(500)))
            }
            other => Err(refuse(
                "unknown_tool",
                format!("not a wallet tool: {other}"),
            )),
        }
    })();
    match result {
        Ok(data) => super::success(op, data),
        Err((code, message)) => super::error(op, &code, &message),
    }
}
