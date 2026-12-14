// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The EVM adapter, whole: keys, addresses, RLP, EIP-1559 signing and JSON-RPC.
//!
//! Base, Ethereum and every other EVM chain speak the same transaction format; a chain is
//! only a chain ID and an RPC URL. Nothing here hides behind a framework: the transaction is
//! the byte string `0x02 || rlp([...])` from EIP-1559
//! (<https://eips.ethereum.org/EIPS/eip-1559>), signed with secp256k1 over its Keccak-256.

use k256::ecdsa::{SigningKey, VerifyingKey};
use serde_json::{Value, json};
use sha3::{Digest, Keccak256};
#[cfg(feature = "rpc")]
use std::time::Duration;

/// Keccak-256, Ethereum's hash.
pub fn keccak(bytes: &[u8]) -> [u8; 32] {
    Keccak256::digest(bytes).into()
}

/// A 20-byte account address.
pub type Address = [u8; 20];

/// The address of a public key: the last 20 bytes of the hash of its uncompressed point.
pub fn address_of(key: &VerifyingKey) -> Address {
    let point = key.to_encoded_point(false);
    let hash = keccak(&point.as_bytes()[1..]);
    hash[12..].try_into().expect("20 bytes")
}

/// EIP-55 mixed-case hex, the form wallets display.
pub fn checksum(address: &Address) -> String {
    let lower = hex::encode(address);
    let hash = keccak(lower.as_bytes());
    let mut out = String::from("0x");
    for (i, c) in lower.chars().enumerate() {
        let nibble = (hash[i / 2] >> if i % 2 == 0 { 4 } else { 0 }) & 0xf;
        out.push(if c.is_ascii_alphabetic() && nibble >= 8 {
            c.to_ascii_uppercase()
        } else {
            c
        });
    }
    out
}

/// Parse `0x` + 40 hex digits, any case.
pub fn parse_address(text: &str) -> Option<Address> {
    let digits = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))?;
    if digits.len() != 40 {
        return None;
    }
    hex::decode(digits).ok()?.try_into().ok()
}

/// Parse `0x`-prefixed hex bytes (`0x` alone is empty).
pub fn parse_hex(text: &str) -> Option<Vec<u8>> {
    hex::decode(text.strip_prefix("0x")?).ok()
}

fn be(value: u128) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    let start = bytes.iter().position(|b| *b != 0).unwrap_or(bytes.len());
    bytes[start..].to_vec()
}

fn trim(bytes: &[u8]) -> &[u8] {
    let start = bytes.iter().position(|b| *b != 0).unwrap_or(bytes.len());
    &bytes[start..]
}

/// One RLP item: a byte string or a list.
pub enum Rlp {
    Bytes(Vec<u8>),
    List(Vec<Rlp>),
}

impl Rlp {
    /// An unsigned integer as its minimal big-endian bytes (zero is empty).
    pub fn int(value: u128) -> Self {
        Self::Bytes(be(value))
    }
    /// Serialize (<https://ethereum.org/en/developers/docs/data-structures-and-encoding/rlp/>).
    pub fn encode(&self) -> Vec<u8> {
        fn head(short: u8, len: usize) -> Vec<u8> {
            if len <= 55 {
                vec![short + len as u8]
            } else {
                let len = be(len as u128);
                let mut out = vec![short + 55 + len.len() as u8];
                out.extend(len);
                out
            }
        }
        match self {
            Self::Bytes(b) if b.len() == 1 && b[0] < 0x80 => b.clone(),
            Self::Bytes(b) => [head(0x80, b.len()), b.clone()].concat(),
            Self::List(items) => {
                let body: Vec<u8> = items.iter().flat_map(Rlp::encode).collect();
                [head(0xc0, body.len()), body].concat()
            }
        }
    }
}

/// An EIP-1559 transaction before signing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tx {
    pub chain_id: u64,
    pub nonce: u64,
    pub tip: u128,
    pub max_fee: u128,
    pub gas: u64,
    pub to: Address,
    pub value: u128,
    pub data: Vec<u8>,
}

impl Tx {
    fn fields(&self) -> Vec<Rlp> {
        vec![
            Rlp::int(self.chain_id.into()),
            Rlp::int(self.nonce.into()),
            Rlp::int(self.tip),
            Rlp::int(self.max_fee),
            Rlp::int(self.gas.into()),
            Rlp::Bytes(self.to.to_vec()),
            Rlp::int(self.value),
            Rlp::Bytes(self.data.clone()),
            Rlp::List(vec![]),
        ]
    }
    /// The hash the sender signs.
    pub fn signing_hash(&self) -> [u8; 32] {
        keccak(&[&[2u8][..], &Rlp::List(self.fields()).encode()].concat())
    }
    /// The raw signed transaction for `eth_sendRawTransaction`, and its hash.
    pub fn sign(&self, key: &SigningKey) -> Result<(Vec<u8>, [u8; 32]), String> {
        let (signature, recovery) = key
            .sign_prehash_recoverable(&self.signing_hash())
            .map_err(|e| format!("signing failed: {e}"))?;
        let (r, s) = signature.split_bytes();
        let mut fields = self.fields();
        fields.push(Rlp::int(recovery.is_y_odd().into()));
        fields.push(Rlp::Bytes(trim(&r).to_vec()));
        fields.push(Rlp::Bytes(trim(&s).to_vec()));
        let raw = [&[2u8][..], &Rlp::List(fields).encode()].concat();
        let hash = keccak(&raw);
        Ok((raw, hash))
    }
}

fn word(bytes: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[32 - bytes.len()..].copy_from_slice(bytes);
    out
}

/// ERC-20 `transfer(to, amount)` calldata.
pub fn erc20_transfer(to: &Address, amount: u128) -> Vec<u8> {
    [
        &[0xa9, 0x05, 0x9c, 0xbb][..],
        &word(to),
        &word(&amount.to_be_bytes()),
    ]
    .concat()
}

/// ERC-20 `balanceOf(owner)` calldata.
pub fn erc20_balance_of(owner: &Address) -> Vec<u8> {
    [&[0x70, 0xa0, 0x82, 0x31][..], &word(owner)].concat()
}

/// ERC-20 `decimals()` calldata.
pub const ERC20_DECIMALS: [u8; 4] = [0x31, 0x3c, 0xe5, 0x67];

/// Why an RPC call did not return a result. `Rejected` means the node answered with a
/// JSON-RPC error, so a submitted transaction did not enter its pool; `Transport` means
/// the outcome is unknown.
#[derive(Debug)]
pub enum RpcError {
    Rejected(String),
    Transport(String),
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rejected(m) => write!(f, "node rejected the call: {m}"),
            Self::Transport(m) => write!(f, "rpc transport failed: {m}"),
        }
    }
}

/// One JSON-RPC endpoint.
#[cfg(feature = "rpc")]
pub struct Rpc {
    url: String,
    agent: ureq::Agent,
}

#[cfg(feature = "rpc")]
impl Rpc {
    pub fn new(url: &str) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            url: url.to_owned(),
            agent,
        }
    }

    pub fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        let body = json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
        let mut response = self
            .agent
            .post(&self.url)
            .send_json(&body)
            .map_err(|e| RpcError::Transport(e.to_string()))?;
        let status = response.status().as_u16();
        let reply: Value = response
            .body_mut()
            .read_json()
            .map_err(|e| RpcError::Transport(format!("HTTP {status}: {e}")))?;
        if let Some(error) = reply.get("error") {
            return Err(RpcError::Rejected(
                error["message"].as_str().unwrap_or("error").to_owned(),
            ));
        }
        reply
            .get("result")
            .cloned()
            .ok_or_else(|| RpcError::Transport(format!("HTTP {status}: no result")))
    }
}

#[cfg(not(feature = "rpc"))]
pub struct Rpc;

#[cfg(not(feature = "rpc"))]
impl Rpc {
    pub fn new(_: &str) -> Self {
        Self
    }

    pub fn call(&self, _: &str, _: Value) -> Result<Value, RpcError> {
        Err(RpcError::Transport("wallet RPC disabled".into()))
    }
}

impl Rpc {
    pub fn quantity(&self, method: &str, params: Value) -> Result<u128, RpcError> {
        let value = self.call(method, params)?;
        value
            .as_str()
            .and_then(|s| s.strip_prefix("0x"))
            .and_then(|s| u128::from_str_radix(if s.is_empty() { "0" } else { s }, 16).ok())
            .ok_or_else(|| RpcError::Transport(format!("{method}: not a quantity: {value}")))
    }

    /// `eth_call` that returns one 32-byte word as an integer.
    pub fn call_word(&self, to: &Address, data: &[u8]) -> Result<u128, RpcError> {
        let value = self.call(
            "eth_call",
            json!([{"to":hex0x(to),"data":hex0x(data)},"latest"]),
        )?;
        let bytes = value.as_str().and_then(parse_hex).unwrap_or_default();
        if bytes.len() != 32 || bytes[..16].iter().any(|b| *b != 0) {
            return Err(RpcError::Transport(format!(
                "eth_call: not a 128-bit word: {value}"
            )));
        }
        Ok(u128::from_be_bytes(
            bytes[16..].try_into().expect("16 bytes"),
        ))
    }
}

pub fn hex0x(bytes: &[u8]) -> String {
    format!("0x{}", hex::encode(bytes))
}

pub fn quantity(value: u128) -> String {
    format!("0x{value:x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keccak_and_address_match_known_vectors() {
        assert_eq!(
            hex::encode(keccak(b"")),
            "c5d2460186f7233c927e7db2dcc703c0e500b653ca82273b7bfad8045d85a470"
        );
        let mut one = [0u8; 32];
        one[31] = 1;
        let key = SigningKey::from_slice(&one).unwrap();
        assert_eq!(
            checksum(&address_of(key.verifying_key())),
            "0x7E5F4552091A69125d5DfCb7b8C2659029395Bdf"
        );
        assert_eq!(
            parse_address("0x7e5f4552091a69125d5dfcb7b8c2659029395bdf"),
            Some(address_of(key.verifying_key()))
        );
    }

    #[test]
    fn rlp_matches_the_reference_examples() {
        let s = |t: &str| Rlp::Bytes(t.as_bytes().to_vec());
        assert_eq!(s("dog").encode(), b"\x83dog");
        assert_eq!(
            Rlp::List(vec![s("cat"), s("dog")]).encode(),
            b"\xc8\x83cat\x83dog"
        );
        assert_eq!(s("").encode(), [0x80]);
        assert_eq!(Rlp::List(vec![]).encode(), [0xc0]);
        assert_eq!(Rlp::int(0).encode(), [0x80]);
        assert_eq!(Rlp::int(15).encode(), [0x0f]);
        assert_eq!(Rlp::int(1024).encode(), [0x82, 0x04, 0x00]);
        let long = "Lorem ipsum dolor sit amet, consectetur adipisicing elit";
        assert_eq!(&s(long).encode()[..2], [0xb8, 0x38]);
    }

    #[test]
    fn erc20_calldata_is_selector_and_words() {
        let to = [0x11; 20];
        let data = erc20_transfer(&to, 1_000_000);
        assert_eq!(data.len(), 68);
        assert_eq!(hex::encode(&data[..4]), "a9059cbb");
        assert_eq!(&data[16..36], &to);
        assert_eq!(&data[61..68], &[0, 0, 0, 0, 0x0f, 0x42, 0x40]);
    }
}
