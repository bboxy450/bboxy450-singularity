// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Wallets a swarm can spend from without asking.
//!
//! Three things, all plain files in one directory you can read with `cat`:
//!
//! | thing | file | what it is |
//! |---|---|---|
//! | wallet | `<name>.json` | a name, an adapter kind and its public address |
//! | key | `keys/wallet-<name>` | the secret, in owner-only file custody ([`bboxy450_keychain`]) |
//! | ledger | `<name>.ledger` | append-only JSON lines: allowances granted, spends charged, their outcomes |
//! | chains | `chains.json` (optional) | extra or overriding chains: `{"name":{"id":…,"rpc":"…","usdc":"0x…"}}` |
//!
//! **An allowance is the delegation.** An Oracle grants a swarm a budget in one asset on one
//! chain (optionally a per-transaction cap and an expiry). Inside it, any seat or cartridge of
//! that swarm spends at once: no approval step, no human in the loop. Outside it, nothing moves.
//! Granting again replaces the allowance; a zero budget revokes it.
//!
//! **Charge before broadcast.** A spend is written to the ledger, charged to its allowance,
//! before the signed transaction leaves the machine; it is refunded only when the node
//! answered that it rejected it. A crash or a lost reply keeps the charge, so the ledger can
//! over-count but never under-count what left: `charged <= budget` always holds. One lock per
//! wallet serializes the check, the charge and the nonce. The model is
//! `verification/wallet_allowance_model.rs`.
//!
//! **One operation, one outcome.** A spend carries its caller's operation ID; repeating it
//! returns the recorded outcome and never sends twice.
//!
//! Adapters: `evm` (Base, Ethereum and every EVM chain: [`evm`]). Cards and fiat are kinds
//! the ledger already speaks; their adapters are next and refuse with `no_adapter` today.

#![allow(
    clippy::disallowed_methods,
    reason = "wallet IO is file and network IO its callers run on a blocking worker, never a UI thread"
)]

pub mod evm;

/// Where wallets live under an application's run directory.
pub const DIR: &str = "wallets";

use k256::ecdsa::SigningKey;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// A refused or failed wallet operation: a stable code and a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub code: &'static str,
    pub message: String,
}

impl Error {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

fn io(error: std::io::Error) -> Error {
    Error::new("wallet_io", error.to_string())
}

/// The adapter kinds a wallet can have. Only `evm` has an adapter today.
pub const KINDS: &[(&str, &str)] = &[
    (
        "evm",
        "secp256k1 key; Base, Ethereum and any EVM chain over JSON-RPC",
    ),
    (
        "card",
        "no adapter yet: a virtual card or a Stripe shared payment token",
    ),
    ("fiat", "no adapter yet: a bank or payment-provider balance"),
];

/// One EVM chain: everything that differs between Base and Ethereum.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Chain {
    pub id: u64,
    pub rpc: String,
    #[serde(default = "eth")]
    pub native: String,
    #[serde(default)]
    pub usdc: Option<String>,
}

fn eth() -> String {
    "ETH".into()
}

/// The chains every wallet knows. `chains.json` beside the wallets adds or overrides any.
pub fn builtin_chains() -> BTreeMap<String, Chain> {
    let chain = |id, rpc: &str, native: &str, usdc: &str| Chain {
        id,
        rpc: rpc.into(),
        native: native.into(),
        usdc: Some(usdc.into()),
    };
    BTreeMap::from([
        (
            "base".into(),
            chain(
                8453,
                "https://mainnet.base.org",
                "ETH",
                "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913",
            ),
        ),
        (
            "base-sepolia".into(),
            chain(
                84532,
                "https://sepolia.base.org",
                "ETH",
                "0x036CbD53842c5426634e7929541eC2318f3dCF7e",
            ),
        ),
        (
            "ethereum".into(),
            chain(
                1,
                "https://ethereum-rpc.publicnode.com",
                "ETH",
                "0xA0b86991c6218b36c1d19D4a2e9Eb0cE3606eB48",
            ),
        ),
        (
            "sepolia".into(),
            chain(
                11155111,
                "https://ethereum-sepolia-rpc.publicnode.com",
                "ETH",
                "0x1c7D4B196Cb0C7B01d743Fbc6116a902379C7238",
            ),
        ),
        (
            "optimism".into(),
            chain(
                10,
                "https://mainnet.optimism.io",
                "ETH",
                "0x0b2C639c533813f4Aa9D7837CAf62653d097Ff85",
            ),
        ),
        (
            "arbitrum".into(),
            chain(
                42161,
                "https://arb1.arbitrum.io/rpc",
                "ETH",
                "0xaf88d065e77c8cC2239327C5EDb3A432268e5831",
            ),
        ),
        (
            "polygon".into(),
            chain(
                137,
                "https://polygon-rpc.com",
                "POL",
                "0x3c499c542cEF5E3811e1192ce70d8cC03d5c3359",
            ),
        ),
    ])
}

/// Who is spending: the swarm whose allowance pays, and the seat or cartridge acting for it.
#[derive(Clone, Debug)]
pub struct Spender {
    pub swarm: String,
    pub by: String,
}

/// An allowance to grant. Amounts are decimal strings in the asset's own units (`"2.5"` USDC).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    pub wallet: String,
    pub swarm: String,
    pub chain: String,
    pub asset: String,
    pub budget: String,
    #[serde(default)]
    pub per_tx: Option<String>,
    #[serde(default)]
    pub expires_ms: Option<u64>,
}

/// A transfer, or a contract call when `data` is set (native asset only).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transfer {
    pub wallet: String,
    pub chain: String,
    pub asset: String,
    pub to: String,
    pub amount: String,
    #[serde(default)]
    pub data: Option<String>,
    /// Sign and price it, charge nothing, send nothing; return the raw transaction.
    #[serde(default)]
    pub dry_run: bool,
    /// Overrides, normally read from the chain.
    #[serde(default)]
    pub nonce: Option<u64>,
    #[serde(default)]
    pub gas: Option<u64>,
    #[serde(default)]
    pub max_fee: Option<String>,
    #[serde(default)]
    pub tip: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Meta {
    name: String,
    kind: String,
    address: String,
    created_ms: u64,
    created_by: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    /// The node accepted it into its pool.
    Sent,
    /// The node refused it; the charge is refunded.
    Rejected,
    /// The reply was lost; the charge stays and the hash says where to look.
    Unknown,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum Event {
    Allow {
        id: u64,
        at: u64,
        by: String,
        swarm: String,
        chain: String,
        asset: String,
        budget: String,
        #[serde(default)]
        per_tx: Option<String>,
        #[serde(default)]
        expires_ms: Option<u64>,
    },
    Spend {
        op: String,
        allowance: u64,
        at: u64,
        by: String,
        swarm: String,
        chain: String,
        asset: String,
        to: String,
        amount: String,
        charge: String,
        nonce: u64,
        tx: String,
    },
    Settle {
        op: String,
        at: u64,
        outcome: Outcome,
        #[serde(default)]
        detail: Option<String>,
    },
}

#[derive(Default)]
struct Book {
    allowances: Vec<(Event, u128)>,
    spends: BTreeMap<String, (Event, Option<Event>)>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn base_units(text: &str) -> Result<u128> {
    text.parse()
        .map_err(|_| Error::new("wallet_ledger", format!("bad amount {text}")))
}

/// `"1.5"` with 6 decimals is 1500000. More fractional digits than the asset has is refused.
pub fn parse_units(text: &str, decimals: u32) -> Result<u128> {
    let bad = || Error::new("invalid_amount", format!("not an amount: {text:?}"));
    let (whole, frac) = text.trim().split_once('.').unwrap_or((text.trim(), ""));
    if whole.is_empty() && frac.is_empty()
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err(bad());
    }
    if frac.len() > decimals as usize {
        return Err(Error::new(
            "invalid_amount",
            format!("{text} has more than {decimals} decimals"),
        ));
    }
    let scale = 10u128.checked_pow(decimals).ok_or_else(bad)?;
    let whole: u128 = if whole.is_empty() {
        0
    } else {
        whole.parse().map_err(|_| bad())?
    };
    let frac: u128 = if frac.is_empty() {
        0
    } else {
        format!("{frac:0<width$}", width = decimals as usize)
            .parse()
            .map_err(|_| bad())?
    };
    whole
        .checked_mul(scale)
        .and_then(|w| w.checked_add(frac))
        .ok_or_else(bad)
}

/// The inverse of [`parse_units`], without trailing zeros.
pub fn format_units(value: u128, decimals: u32) -> String {
    let scale = 10u128.pow(decimals);
    let frac = value % scale;
    if frac == 0 {
        return (value / scale).to_string();
    }
    let frac = format!("{frac:0>width$}", width = decimals as usize);
    format!("{}.{}", value / scale, frac.trim_end_matches('0'))
}

/// An asset on a chain: the chain's native coin, or an ERC-20 token.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asset {
    Native,
    Token(evm::Address),
}

impl Asset {
    /// The ledger's name for it: `native` or the lowercase token address.
    fn key(&self) -> String {
        match self {
            Self::Native => "native".into(),
            Self::Token(a) => evm::hex0x(a),
        }
    }
}

/// The wallets in one directory.
pub struct Wallets {
    dir: PathBuf,
}

impl Wallets {
    /// Open (creating) the owner-only wallet directory. `dir` must be absolute.
    pub fn open(dir: &Path) -> Result<Self> {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        // Owner-only on Unix; the key slots below enforce their own custody everywhere.
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        match builder.create(dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(io(e)),
        }
        Ok(Self {
            dir: dir.to_owned(),
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The built-in chains with `chains.json` applied over them.
    pub fn chains(&self) -> Result<BTreeMap<String, Chain>> {
        let mut chains = builtin_chains();
        match std::fs::read(self.dir.join("chains.json")) {
            Ok(bytes) => {
                let extra: BTreeMap<String, Chain> = serde_json::from_slice(&bytes)
                    .map_err(|e| Error::new("invalid_chains", format!("chains.json: {e}")))?;
                chains.extend(extra);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(io(e)),
        }
        Ok(chains)
    }

    fn chain(&self, name: &str) -> Result<Chain> {
        self.chains()?.remove(name).ok_or_else(|| {
            Error::new(
                "unknown_chain",
                format!("no chain {name:?}; add it to chains.json"),
            )
        })
    }

    fn custody(&self) -> Result<Box<dyn bboxy450_keychain::Store>> {
        bboxy450_keychain::open(bboxy450_keychain::Backend::File {
            directory: self.dir.join("keys"),
        })
        .map_err(|e| Error::new("wallet_custody", e.to_string()))
    }

    fn meta(&self, name: &str) -> Result<Meta> {
        valid_name(name)?;
        let bytes = std::fs::read(self.dir.join(format!("{name}.json"))).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Error::new("unknown_wallet", format!("no wallet {name:?}"))
            } else {
                io(e)
            }
        })?;
        serde_json::from_slice(&bytes).map_err(|e| Error::new("wallet_ledger", e.to_string()))
    }

    fn key(&self, name: &str) -> Result<SigningKey> {
        let secret = self
            .custody()?
            .get(&format!("wallet-{name}"))
            .map_err(|e| Error::new("wallet_custody", e.to_string()))?
            .ok_or_else(|| Error::new("wallet_custody", format!("no key for {name}")))?;
        SigningKey::from_slice(secret.as_bytes())
            .map_err(|_| Error::new("wallet_custody", "stored key is not a secp256k1 key"))
    }

    /// Make a wallet with a fresh key. Fund it by sending to the returned address.
    pub fn create(&self, name: &str, kind: &str, by: &str) -> Result<Value> {
        valid_name(name)?;
        if kind != "evm" {
            let known = KINDS.iter().find(|(k, _)| *k == kind);
            return Err(Error::new(
                "no_adapter",
                match known {
                    Some((_, what)) => format!("{kind}: {what}"),
                    None => format!("unknown wallet kind {kind:?}"),
                },
            ));
        }
        let _lock = self.lock(name)?;
        let path = self.dir.join(format!("{name}.json"));
        if path.exists() {
            return Err(Error::new(
                "wallet_exists",
                format!("wallet {name:?} exists"),
            ));
        }
        let mut secret = [0u8; 32];
        let key = loop {
            getrandom::fill(&mut secret)
                .map_err(|e| Error::new("wallet_custody", e.to_string()))?;
            if let Ok(key) = SigningKey::from_slice(&secret) {
                break key;
            }
        };
        self.custody()?
            .put(
                &format!("wallet-{name}"),
                &secret,
                bboxy450_keychain::Acl::OwnerOnly,
            )
            .map_err(|e| Error::new("wallet_custody", e.to_string()))?;
        secret.fill(0);
        let meta = Meta {
            name: name.into(),
            kind: kind.into(),
            address: evm::checksum(&evm::address_of(key.verifying_key())),
            created_ms: now_ms(),
            created_by: by.into(),
        };
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(io)?;
        serde_json::to_writer_pretty(&mut file, &meta).map_err(|e| io(e.into()))?;
        file.sync_all().map_err(io)?;
        Ok(json!({"wallet":meta.name,"kind":meta.kind,"address":meta.address}))
    }

    fn lock(&self, name: &str) -> Result<File> {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.join(format!("{name}.lock")))
            .map_err(io)?;
        file.lock().map_err(io)?;
        Ok(file)
    }

    fn book(&self, name: &str) -> Result<Book> {
        let file = match File::open(self.dir.join(format!("{name}.ledger"))) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Book::default()),
            Err(e) => return Err(io(e)),
        };
        let mut book = Book::default();
        for line in BufReader::new(file).lines() {
            let line = line.map_err(io)?;
            if line.trim().is_empty() {
                continue;
            }
            let event: Event = serde_json::from_str(&line)
                .map_err(|e| Error::new("wallet_ledger", format!("{name}.ledger: {e}")))?;
            match &event {
                Event::Allow { .. } => book.allowances.push((event, 0)),
                Event::Spend {
                    op,
                    allowance,
                    charge,
                    ..
                } => {
                    let slot = book
                        .allowances
                        .iter_mut()
                        .find(|(a, _)| matches!(a, Event::Allow { id, .. } if id == allowance))
                        .ok_or_else(|| Error::new("wallet_ledger", "spend without allowance"))?;
                    slot.1 += base_units(charge)?;
                    book.spends.insert(op.clone(), (event, None));
                }
                Event::Settle { op, outcome, .. } => {
                    let (spend, settled) = book
                        .spends
                        .get_mut(op)
                        .ok_or_else(|| Error::new("wallet_ledger", "settle without spend"))?;
                    if let (
                        Outcome::Rejected,
                        Event::Spend {
                            allowance, charge, ..
                        },
                    ) = (outcome, &*spend)
                    {
                        let slot = book
                            .allowances
                            .iter_mut()
                            .find(|(a, _)| matches!(a, Event::Allow { id, .. } if id == allowance))
                            .expect("spend checked its allowance");
                        slot.1 -= base_units(charge)?;
                    }
                    *settled = Some(event);
                }
            }
        }
        Ok(book)
    }

    fn append(&self, name: &str, event: &Event) -> Result<()> {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join(format!("{name}.ledger")))
            .map_err(io)?;
        let mut line = serde_json::to_vec(event).map_err(|e| io(e.into()))?;
        line.push(b'\n');
        file.write_all(&line).map_err(io)?;
        file.sync_data().map_err(io)
    }

    fn asset(&self, chain: &Chain, text: &str) -> Result<Asset> {
        let lower = text.to_ascii_lowercase();
        if lower == "native" || lower == chain.native.to_ascii_lowercase() {
            return Ok(Asset::Native);
        }
        let address = if lower == "usdc" {
            chain
                .usdc
                .clone()
                .ok_or_else(|| Error::new("unknown_asset", "this chain names no USDC"))?
        } else {
            lower
        };
        evm::parse_address(&address)
            .map(Asset::Token)
            .ok_or_else(|| {
                Error::new(
                    "unknown_asset",
                    format!("asset is native, usdc or a token address, not {text:?}"),
                )
            })
    }

    fn decimals(&self, chain: &Chain, asset: &Asset, rpc: &evm::Rpc) -> Result<u32> {
        match asset {
            Asset::Native => Ok(18),
            Asset::Token(a)
                if chain
                    .usdc
                    .as_deref()
                    .and_then(evm::parse_address)
                    .is_some_and(|u| u == *a) =>
            {
                Ok(6)
            }
            Asset::Token(a) => {
                rpc.call_word(a, &evm::ERC20_DECIMALS)
                    .map_err(rpc_error)
                    .and_then(|d| {
                        u32::try_from(d).ok().filter(|d| *d <= 36).ok_or_else(|| {
                            Error::new("unknown_asset", "token decimals out of range")
                        })
                    })
            }
        }
    }

    /// Grant (or replace, or with budget 0 revoke) a swarm's allowance on one wallet.
    pub fn allow(&self, grant: &Grant, by: &str) -> Result<Value> {
        let meta = self.meta(&grant.wallet)?;
        let chain = self.chain(&grant.chain)?;
        let asset = self.asset(&chain, &grant.asset)?;
        let decimals = self.decimals(&chain, &asset, &evm::Rpc::new(&chain.rpc))?;
        let budget = parse_units(&grant.budget, decimals)?;
        let per_tx = grant
            .per_tx
            .as_deref()
            .map(|p| parse_units(p, decimals))
            .transpose()?;
        let _lock = self.lock(&meta.name)?;
        let book = self.book(&meta.name)?;
        let event = Event::Allow {
            id: book.allowances.len() as u64 + 1,
            at: now_ms(),
            by: by.into(),
            swarm: grant.swarm.clone(),
            chain: grant.chain.clone(),
            asset: asset.key(),
            budget: budget.to_string(),
            per_tx: per_tx.map(|p| p.to_string()),
            expires_ms: grant.expires_ms,
        };
        self.append(&meta.name, &event)?;
        Ok(allowance_view(&event, 0, decimals, None))
    }

    /// Every wallet, its address and its allowances (newest per swarm, chain and asset).
    pub fn list(&self, swarm: Option<&str>) -> Result<Value> {
        let mut wallets = Vec::new();
        let mut entries: Vec<_> = std::fs::read_dir(&self.dir)
            .map_err(io)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .filter(|p| p.file_name().is_some_and(|f| f != "chains.json"))
            .collect();
        entries.sort();
        let chains = self.chains()?;
        for path in entries {
            let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let meta = self.meta(name)?;
            let book = self.book(name)?;
            let allowances: Vec<Value> = current(&book)
                .into_iter()
                .map(|(a, charged)| {
                    let decimals = known_decimals(&chains, a);
                    let mut view = allowance_view(a, charged, decimals.unwrap_or(0), swarm);
                    if decimals.is_none() {
                        view["units"] = json!("base units (token decimals not read)");
                    }
                    view
                })
                .collect();
            wallets.push(json!({
                "wallet":meta.name,"kind":meta.kind,"address":meta.address,
                "created_by":meta.created_by,"allowances":allowances,
                "spends":book.spends.len()
            }));
        }
        Ok(json!({
            "wallets":wallets,
            "chains":chains.keys().collect::<Vec<_>>(),
            "kinds":KINDS.iter().map(|(k,w)|json!({"kind":k,"adapter":w})).collect::<Vec<_>>()
        }))
    }

    /// Balances on one chain: the native coin and the chain's USDC unless assets are named.
    pub fn balance(&self, name: &str, chain_name: &str, assets: &[String]) -> Result<Value> {
        let meta = self.meta(name)?;
        let chain = self.chain(chain_name)?;
        let rpc = evm::Rpc::new(&chain.rpc);
        let owner = evm::parse_address(&meta.address)
            .ok_or_else(|| Error::new("wallet_ledger", "stored address is malformed"))?;
        let mut wanted = assets.to_vec();
        if wanted.is_empty() {
            wanted.push("native".into());
            if chain.usdc.is_some() {
                wanted.push("usdc".into());
            }
        }
        let mut out = Vec::new();
        for text in wanted {
            let asset = self.asset(&chain, &text)?;
            let decimals = self.decimals(&chain, &asset, &rpc)?;
            let raw = match &asset {
                Asset::Native => rpc.quantity("eth_getBalance", json!([meta.address, "latest"])),
                Asset::Token(token) => rpc.call_word(token, &evm::erc20_balance_of(&owner)),
            }
            .map_err(rpc_error)?;
            out.push(json!({"asset":text,"token":asset.key(),"balance":format_units(raw, decimals),"raw":raw.to_string()}));
        }
        Ok(
            json!({"wallet":meta.name,"address":meta.address,"chain":chain_name,"chain_id":chain.id,"balances":out}),
        )
    }

    /// Spend from `spender.swarm`'s allowance: sign an EIP-1559 transaction and broadcast it.
    pub fn send(&self, spender: &Spender, op: &str, t: &Transfer) -> Result<Value> {
        let meta = self.meta(&t.wallet)?;
        let chain = self.chain(&t.chain)?;
        let asset = self.asset(&chain, &t.asset)?;
        let to = evm::parse_address(&t.to)
            .ok_or_else(|| Error::new("invalid_address", format!("not an address: {}", t.to)))?;
        let data = match (&t.data, &asset) {
            (None, _) => None,
            (Some(d), Asset::Native) => Some(
                evm::parse_hex(d)
                    .ok_or_else(|| Error::new("invalid_data", "data is 0x-prefixed hex"))?,
            ),
            (Some(_), Asset::Token(_)) => {
                return Err(Error::new(
                    "invalid_data",
                    "contract data rides on the native asset; send the token with asset native and its calldata",
                ));
            }
        };
        let rpc = evm::Rpc::new(&chain.rpc);
        let decimals = self.decimals(&chain, &asset, &rpc)?;
        let amount = parse_units(&t.amount, decimals)?;

        let _lock = self.lock(&meta.name)?;
        let book = self.book(&meta.name)?;
        if let Some((spend, settled)) = book.spends.get(op) {
            let mut view = spend_view(spend, settled.as_ref());
            view["replayed"] = json!(true);
            return Ok(view);
        }
        let now = now_ms();
        let (allowance, charged) = live(&book, &spender.swarm, &t.chain, &asset.key(), now)
            .ok_or_else(|| {
                Error::new(
                    "no_allowance",
                    format!(
                        "swarm {} holds no live allowance for {} on {} from wallet {}",
                        spender.swarm, t.asset, t.chain, meta.name
                    ),
                )
            })?;
        let Event::Allow {
            id, budget, per_tx, ..
        } = allowance
        else {
            unreachable!("live returns allowances")
        };
        let budget = base_units(budget)?;
        if let Some(cap) = per_tx.as_deref().map(base_units).transpose()?
            && amount > cap
        {
            return Err(Error::new(
                "over_per_tx",
                format!(
                    "{} exceeds the per-transaction cap {}",
                    t.amount,
                    format_units(cap, decimals)
                ),
            ));
        }

        if !cfg!(feature = "rpc") && !t.dry_run {
            return Err(Error::new("rpc_disabled", "wallet RPC disabled"));
        }
        let from = evm::parse_address(&meta.address)
            .ok_or_else(|| Error::new("wallet_ledger", "stored address is malformed"))?;
        let (call_to, value, call_data) = match (&asset, data) {
            (Asset::Native, data) => (to, amount, data.unwrap_or_default()),
            (Asset::Token(token), _) => (*token, 0, evm::erc20_transfer(&to, amount)),
        };
        let nonce = match t.nonce {
            Some(n) => n,
            None => rpc
                .quantity("eth_getTransactionCount", json!([meta.address, "pending"]))
                .map_err(rpc_error)? as u64,
        };
        let tip = match &t.tip {
            Some(v) => parse_units(v, 0)?,
            None => rpc
                .quantity("eth_maxPriorityFeePerGas", json!([]))
                .unwrap_or(1_000_000),
        };
        let max_fee = match &t.max_fee {
            Some(v) => parse_units(v, 0)?,
            None => {
                let block = rpc
                    .call("eth_getBlockByNumber", json!(["latest", false]))
                    .map_err(rpc_error)?;
                let base = block["baseFeePerGas"]
                    .as_str()
                    .and_then(|s| s.strip_prefix("0x"))
                    .and_then(|s| u128::from_str_radix(s, 16).ok())
                    .unwrap_or(0);
                base * 2 + tip
            }
        };
        let gas = match t.gas {
            Some(g) => g,
            None => {
                let estimate = rpc
                    .quantity(
                        "eth_estimateGas",
                        json!([{"from":meta.address,"to":evm::hex0x(&call_to),
                            "value":evm::quantity(value),"data":evm::hex0x(&call_data)}]),
                    )
                    .map_err(rpc_error)? as u64;
                estimate + estimate / 5
            }
        };
        // Native spends pay their own gas out of the allowance; token spends charge the token.
        let charge = match asset {
            Asset::Native => amount
                .checked_add(u128::from(gas).saturating_mul(max_fee))
                .ok_or_else(|| Error::new("invalid_amount", "amount overflows"))?,
            Asset::Token(_) => amount,
        };
        if charged.saturating_add(charge) > budget {
            return Err(Error::new(
                "over_budget",
                format!(
                    "charge {} would exceed the allowance: {} of {} left",
                    format_units(charge, decimals),
                    format_units(budget - charged, decimals),
                    format_units(budget, decimals)
                ),
            ));
        }
        let tx = evm::Tx {
            chain_id: chain.id,
            nonce,
            tip,
            max_fee,
            gas,
            to: call_to,
            value,
            data: call_data,
        };
        let key = self.key(&meta.name)?;
        if evm::address_of(key.verifying_key()) != from {
            return Err(Error::new(
                "wallet_custody",
                "key does not match the wallet address",
            ));
        }
        let (raw, hash) = tx.sign(&key).map_err(|e| Error::new("wallet_sign", e))?;
        if t.dry_run {
            return Ok(json!({
                "dry_run":true,"wallet":meta.name,"from":meta.address,"chain":t.chain,
                "chain_id":chain.id,"asset":t.asset,"to":evm::checksum(&to),"amount":t.amount,
                "charge":format_units(charge, decimals),
                "remaining":format_units(budget - charged, decimals),
                "nonce":nonce,"gas":gas,"max_fee":max_fee.to_string(),"tip":tip.to_string(),
                "tx":evm::hex0x(&hash),"raw":evm::hex0x(&raw)
            }));
        }
        let spend = Event::Spend {
            op: op.into(),
            allowance: *id,
            at: now,
            by: spender.by.clone(),
            swarm: spender.swarm.clone(),
            chain: t.chain.clone(),
            asset: asset.key(),
            to: evm::checksum(&to),
            amount: amount.to_string(),
            charge: charge.to_string(),
            nonce,
            tx: evm::hex0x(&hash),
        };
        // The charge is durable before a byte leaves the machine.
        self.append(&meta.name, &spend)?;
        let (outcome, detail) = match rpc.call("eth_sendRawTransaction", json!([evm::hex0x(&raw)]))
        {
            Ok(_) => (Outcome::Sent, None),
            Err(evm::RpcError::Rejected(m)) => (Outcome::Rejected, Some(m)),
            Err(evm::RpcError::Transport(m)) => (Outcome::Unknown, Some(m)),
        };
        let settle = Event::Settle {
            op: op.into(),
            at: now_ms(),
            outcome,
            detail,
        };
        self.append(&meta.name, &settle)?;
        let mut view = spend_view(&spend, Some(&settle));
        let left = match outcome {
            Outcome::Rejected => budget - charged,
            _ => budget - charged - charge,
        };
        view["remaining"] = json!(format_units(left, decimals));
        view["amount"] = json!(t.amount);
        view["charge"] = json!(format_units(charge, decimals));
        Ok(view)
    }

    /// One short line per wallet and chain for a glance: `("ops", "0.042 ETH · 12.5 USDC")`.
    /// A wallet shows the chains its allowances name, else Base; other chains suffix the name.
    /// A chain that cannot be read says `unavailable`. Blocking: chain RPC per line.
    pub fn summary(&self) -> Result<Vec<(String, String)>> {
        let chains = self.chains()?;
        let list = self.list(None)?;
        let mut lines = Vec::new();
        for wallet in list["wallets"].as_array().into_iter().flatten() {
            let name = wallet["wallet"].as_str().unwrap_or_default();
            let mut on: Vec<&str> = wallet["allowances"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|a| a["chain"].as_str())
                .collect();
            on.sort_unstable();
            on.dedup();
            if on.is_empty() {
                on.push("base");
            }
            for chain in on {
                let label = if chain == "base" {
                    name.to_owned()
                } else {
                    format!("{name} · {chain}")
                };
                let native = chains.get(chain).map_or("ETH", |c| c.native.as_str());
                let text = match self.balance(name, chain, &[]) {
                    Ok(view) => view["balances"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|b| {
                            let symbol = match b["asset"].as_str().unwrap_or_default() {
                                "native" => native.to_owned(),
                                "usdc" => "USDC".to_owned(),
                                token => token.chars().take(8).collect(),
                            };
                            format!("{} {symbol}", short(b["balance"].as_str().unwrap_or("?")))
                        })
                        .collect::<Vec<_>>()
                        .join(" · "),
                    Err(_) => "unavailable".into(),
                };
                lines.push((label, text));
            }
        }
        Ok(lines)
    }

    /// The ledger lines of one wallet, newest last, at most `limit`.
    pub fn ledger(&self, name: &str, limit: usize) -> Result<Value> {
        let meta = self.meta(name)?;
        let text = match std::fs::read_to_string(self.dir.join(format!("{name}.ledger"))) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(io(e)),
        };
        let lines: Vec<Value> = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        let skip = lines.len().saturating_sub(limit);
        Ok(json!({"wallet":meta.name,"total":lines.len(),"events":lines[skip..]}))
    }
}

/// A decimal cut to four places for display: `0.00103024` is `0.001`, dust is `<0.0001`.
pub fn short(amount: &str) -> String {
    let Some((whole, frac)) = amount.split_once('.') else {
        return amount.to_owned();
    };
    let cut = frac[..frac.len().min(4)].trim_end_matches('0');
    match (cut.is_empty(), whole == "0") {
        (true, true) => "<0.0001".into(),
        (true, false) => whole.to_owned(),
        (false, _) => format!("{whole}.{cut}"),
    }
}

fn rpc_error(error: evm::RpcError) -> Error {
    Error::new("rpc_failed", error.to_string())
}

fn valid_name(name: &str) -> Result<()> {
    let ok = (1..=40).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-');
    if ok {
        Ok(())
    } else {
        Err(Error::new(
            "invalid_wallet",
            "a wallet name is 1-40 of a-z, 0-9 and -",
        ))
    }
}

/// The newest allowance per (swarm, chain, asset), with what is charged to it.
fn current(book: &Book) -> Vec<(&Event, u128)> {
    let mut newest: BTreeMap<(String, String, String), (&Event, u128)> = BTreeMap::new();
    for (event, charged) in &book.allowances {
        if let Event::Allow {
            swarm,
            chain,
            asset,
            ..
        } = event
        {
            newest.insert(
                (swarm.clone(), chain.clone(), asset.clone()),
                (event, *charged),
            );
        }
    }
    newest.into_values().collect()
}

fn live<'a>(
    book: &'a Book,
    swarm: &str,
    chain: &str,
    asset: &str,
    now: u64,
) -> Option<(&'a Event, u128)> {
    current(book).into_iter().find(|(event, _)| {
        matches!(event, Event::Allow { swarm: s, chain: c, asset: a, budget, expires_ms, .. }
            if s == swarm && c == chain && a == asset && budget != "0"
                && expires_ms.is_none_or(|e| now < e))
    })
}

fn known_decimals(chains: &BTreeMap<String, Chain>, allow: &Event) -> Option<u32> {
    let Event::Allow { chain, asset, .. } = allow else {
        return None;
    };
    if asset == "native" {
        return Some(18);
    }
    let usdc = chains.get(chain)?.usdc.as_deref()?.to_ascii_lowercase();
    (usdc == *asset).then_some(6)
}

fn allowance_view(event: &Event, charged: u128, decimals: u32, swarm: Option<&str>) -> Value {
    let Event::Allow {
        id,
        at,
        by,
        swarm: owner,
        chain,
        asset,
        budget,
        per_tx,
        expires_ms,
    } = event
    else {
        return Value::Null;
    };
    let budget = budget.parse::<u128>().unwrap_or(0);
    let mut view = json!({
        "id":id,"swarm":owner,"chain":chain,"asset":asset,
        "budget":format_units(budget, decimals),
        "spent":format_units(charged, decimals),
        "remaining":format_units(budget.saturating_sub(charged), decimals),
        "per_tx":per_tx.as_deref().and_then(|p| p.parse().ok()).map(|p| format_units(p, decimals)),
        "expires_ms":expires_ms,"granted_by":by,"granted_ms":at,
        "revoked":budget == 0
    });
    if let Some(swarm) = swarm {
        view["yours"] = json!(swarm == owner);
    }
    view
}

fn spend_view(spend: &Event, settled: Option<&Event>) -> Value {
    let Event::Spend {
        op,
        allowance,
        by,
        swarm,
        chain,
        asset,
        to,
        amount,
        nonce,
        tx,
        ..
    } = spend
    else {
        return Value::Null;
    };
    let (outcome, detail) = match settled {
        Some(Event::Settle {
            outcome, detail, ..
        }) => (json!(outcome), json!(detail)),
        _ => (
            json!("unknown"),
            json!("no settlement recorded (crash after charge)"),
        ),
    };
    json!({"op":op,"allowance":allowance,"by":by,"swarm":swarm,"chain":chain,"asset":asset,
        "to":to,"amount_base_units":amount,"nonce":nonce,"tx":tx,"outcome":outcome,"detail":detail})
}

#[cfg(all(test, feature = "rpc"))]
mod tests;

#[cfg(all(test, not(feature = "rpc")))]
#[test]
fn offline_send_does_not_charge_even_with_all_fee_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let wallets = Wallets::open(dir.path()).unwrap();
    wallets.create("ops", "evm", "fixture").unwrap();
    let spender = Spender {
        swarm: "local".into(),
        by: "fixture".into(),
    };
    let grant = serde_json::from_value(json!({
        "wallet":"ops","swarm":"local","chain":"base","asset":"native","budget":"1"
    }))
    .unwrap();
    wallets.allow(&grant, "fixture").unwrap();
    let mut transfer: Transfer = serde_json::from_value(json!({
        "wallet":"ops","chain":"base","asset":"native","amount":"0.001",
        "to":"0x0000000000000000000000000000000000000001",
        "nonce":0,"gas":21000,"max_fee":"1000000000","tip":"1000000"
    }))
    .unwrap();
    let before = wallets.ledger("ops", 10).unwrap();
    assert_eq!(
        wallets.send(&spender, "send", &transfer).unwrap_err().code,
        "rpc_disabled"
    );
    transfer.dry_run = true;
    assert_eq!(
        wallets.send(&spender, "dry", &transfer).unwrap()["dry_run"],
        true
    );
    assert_eq!(before, wallets.ledger("ops", 10).unwrap());
}
