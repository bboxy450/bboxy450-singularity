# bboxy450-wallet

Wallets a swarm can spend from without asking.

A wallet is a name, an adapter kind and an address (`<name>.json`). Its key lives in
owner-only file custody (`keys/`). Its ledger (`<name>.ledger`) is append-only JSON lines:
allowances granted, spends charged, and how each spend ended. Everything is a plain file.

An **allowance** is the delegation: a swarm may spend up to a budget of one asset on one
chain, optionally capped per transaction and until an expiry. Inside it, seats and WASM
cartridges of that swarm spend at once. A spend is charged before the signed transaction
leaves the machine and refunded only when the node rejected it, so a swarm can never spend
past its budget, even with many spenders at once.

Adapters: `evm` (Base, Base Sepolia, Ethereum, Sepolia, Optimism, Arbitrum, Polygon, and any
chain added to `chains.json`). `card` and `fiat` are named kinds with no adapter yet.

```rust,no_run
use bboxy450_wallet::{Grant, Spender, Transfer, Wallets};
let wallets = Wallets::open(std::path::Path::new("/tmp/wallets")).unwrap();
wallets.create("ops", "evm", "seat:oracle").unwrap();
```

In bboxy450-singularity the MCP tools `wallet_list`, `wallet_create`, `wallet_allow`,
`wallet_balance`, `wallet_send` and `wallet_ledger` (and so `bboxy.wallet_*` in Python), and the
`wallet` cartridge port, all reach this crate.
