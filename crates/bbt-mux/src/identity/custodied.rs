// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Production startup may have public history but no signing secret yet.
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use ed25519_dalek::SigningKey;
use ulid::Ulid;

use super::{
    DeviceKeyStore, IdentityRuntime, LocalIssuerOutcome, PendingReason, local_dev_issuer,
    local_dev_issuer_with_store,
};
use crate::{
    messaging::{
        keys::SeatKeys,
        wire::{Envelope, Issuer, IssuerKind},
    },
    store::{Result, Store, invalid, object_dir, sqlite::SqliteStore},
};

#[derive(Clone)]
pub(super) struct Retry {
    root: PathBuf,
    store: Option<Arc<dyn DeviceKeyStore + Send + Sync>>,
    handle: tokio::runtime::Handle,
    #[cfg(test)]
    fail_next_reopen: Arc<std::sync::atomic::AtomicBool>,
}
impl Retry {
    pub(super) fn store(
        &self,
        custody: super::Custody,
    ) -> super::Result<Arc<dyn DeviceKeyStore + Send + Sync>> {
        self.store
            .clone()
            .map(Ok)
            .unwrap_or_else(|| super::io::process_store(Some(custody)))
    }
    pub(super) fn reopen(&self) -> Result<IdentityRuntime> {
        #[cfg(test)]
        if self
            .fail_next_reopen
            .swap(false, std::sync::atomic::Ordering::AcqRel)
        {
            return Err(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
                None,
            )
            .into());
        }
        self.open_mode(true)
    }
    pub(super) fn custody_label(&self, recorded: Option<super::Custody>) -> Option<&'static str> {
        self.store
            .as_ref()
            .filter(|store| Some(store.custody()) == recorded)
            .map(|store| store.custody_label())
    }
    fn load(&self) -> LocalIssuerOutcome {
        match &self.store {
            Some(store) => local_dev_issuer_with_store(&self.root, store.as_ref()),
            None => local_dev_issuer(&self.root),
        }
    }
    fn open(&self) -> Result<IdentityRuntime> {
        self.open_mode(false)
    }
    fn open_mode(&self, reopening: bool) -> Result<IdentityRuntime> {
        let account = SqliteStore::open(&object_dir(&self.root, "account")?)?;
        let reason = match self.load() {
            LocalIssuerOutcome::Ready(key) => {
                match IdentityRuntime::open_with_store(
                    &self.root,
                    *key,
                    self.handle.clone(),
                    self.store.clone(),
                ) {
                    Ok(mut runtime) => {
                        runtime.retry = Some(self.clone());
                        return Ok(runtime);
                    }
                    Err(error) if reopening => return Err(error),
                    Err(_) => PendingReason::InvalidProof,
                }
            }
            LocalIssuerOutcome::Pending(reason) => reason,
        };
        let hint = if let Some(bytes) = account.get("messaging/issuer")? {
            serde_json::from_slice(&bytes)?
        } else {
            Issuer {
                kind: IssuerKind::LocalDev,
                key: String::new(),
            }
        };
        Ok(IdentityRuntime {
            dream_fence: super::status::PublicFenceReader::new(account.clone(), None),
            account,
            keys: Arc::new(Unavailable { hint, reason }),
            chain: None,
            retry: Some(self.clone()),
            pending: Some(reason),
            bus_key: None,
            observed_status: Default::default(),
            reopen_failed: None,
        })
    }
}
impl IdentityRuntime {
    pub fn open_custodied(root: &Path, handle: tokio::runtime::Handle) -> Result<Self> {
        Retry {
            root: root.into(),
            store: super::io::process_test_store().map(super::io::bounded_store),
            handle,
            #[cfg(test)]
            fail_next_reopen: Default::default(),
        }
        .open()
    }
    /// Explicit custody, including a persistent per-run file store. A selected
    /// store's failure is held; it never selects native or replacement keys.
    pub fn open_custodied_with_store(
        root: &Path,
        store: Arc<dyn DeviceKeyStore + Send + Sync>,
        handle: tokio::runtime::Handle,
    ) -> Result<Self> {
        Retry {
            root: root.into(),
            store: Some(super::io::bounded_store(store)),
            handle,
            #[cfg(test)]
            fail_next_reopen: Default::default(),
        }
        .open()
    }
    /// Called by the IO owner every 30 seconds. A still-pending retry leaves
    /// the terminal owner and its public history intact.
    pub fn retry_custody(&mut self) -> Result<()> {
        bbt_rt::assert_not_ui_thread();
        if (self.pending.is_some() || self.reopening_failed())
            && let Some(retry) = self.retry.clone()
        {
            if self.reopening_failed() {
                match retry.reopen() {
                    Ok(mut runtime) => {
                        runtime.inherit_dream_fence(self);
                        *self = runtime;
                    }
                    Err(error) => self.note_reopen_failed(super::unlock::reopen_failure(&error)),
                }
            } else {
                let mut runtime = retry.open()?;
                runtime.inherit_dream_fence(self);
                *self = runtime;
            }
        }
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn fail_next_native_reopen(&self) {
        self.retry
            .as_ref()
            .expect("custodied fixture")
            .fail_next_reopen
            .store(true, std::sync::atomic::Ordering::Release);
    }
}
struct Unavailable {
    hint: Issuer,
    reason: PendingReason,
}
impl SeatKeys for Unavailable {
    fn issuer(&self) -> Issuer {
        self.hint.clone()
    }
    fn ready_issuer(&self) -> Option<Issuer> {
        None
    }
    fn signing_hold(&self) -> Option<String> {
        Some(self.reason.to_string())
    }
    fn leaf(&self, _: Ulid, _: u64) -> Result<SigningKey> {
        Err(invalid(self.reason.label()))
    }
    fn verify(&self, _: &Envelope) -> Result<()> {
        Err(invalid(self.reason.label()))
    }
}
