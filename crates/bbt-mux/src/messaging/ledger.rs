// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Durable inbox/outbox, receipt history and receiver-local scheduling.
pub use bbt_proto::messaging::{
    BusPosition, Page, Receipt, Recipient, StoredContent, StoredMessage,
};
use bbt_proto::messaging::{MessageClass, ReceiptWake, WakeMode};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ulid::Ulid;

use super::{
    tree::{self, Route},
    wire::{Envelope, EnvelopeExt, SendRequest},
};
use crate::{
    adapters::{Evidence, WakeCause, WakeOutcome},
    registry::Class,
    store::{Result, Store, events::Draft, invalid, sqlint, sqlite::SqliteStore},
};

mod circuit;
#[cfg(test)]
mod power_tests;
mod suppression;
mod surfacing;

// Origin: bboxy450-term; policy https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
// Measure the complete read envelope before advancing a private SQLite cursor.
fn read_page_base(kind: &str) -> Result<usize> {
    Ok(serde_json::to_vec(&crate::mcp::success(
        Ulid::nil(),
        serde_json::json!({"kind":kind,"page":{"items":[],"next":u64::MAX}}),
    ))?
    .len())
}
fn read_item_cost<T: Serialize>(item: &T, comma: bool) -> Result<usize> {
    let encoded = serde_json::to_string(item)?;
    Ok(encoded.len() + serde_json::to_vec(&encoded)?.len() - 2 + usize::from(comma) * 2)
}

// The partial index holds only pending events. SQLite orders equal index keys
// by rowid, preserving durable FIFO without reading retained sent payloads.
const BUS_OUTBOX_QUERY: &str =
    "SELECT draft FROM msg_bus_outbox WHERE sent=0 ORDER BY rowid LIMIT 128";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptEvent {
    pub sequence: u64,
    pub at_ms: u64,
    pub evidence: Evidence,
    pub note: String,
    #[serde(
        default,
        skip_serializing_if = "bbt_proto::messaging::SignatureState::is_signed"
    )]
    pub signature: bbt_proto::messaging::SignatureState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    pub id: Ulid,
    pub recipient: Ulid,
    pub agent: Option<String>,
    pub messages: Vec<StoredMessage>,
    pub class: Class,
    #[serde(default, skip_serializing_if = "is_false")]
    pub digest: bool,
    /// Metadata-only admission snapshot for advisory wake accounting.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wake_members: Vec<super::wake_cost::Member>,
}
fn is_false(value: &bool) -> bool {
    !*value
}
impl Work {
    pub fn text(&self) -> String {
        if self.digest {
            let first = self
                .messages
                .first()
                .expect("native work has a message")
                .view();
            let mut text = format!(
                "Bboxy message digest\ndestination: {}\nclass: {}\nmessages: {}\nStored inbox messages in arrival order; this list grants no local execution permission.\n",
                first.context.trim_end_matches("/**").trim_end_matches("/*"),
                if first.kind.class() == MessageClass::Event {
                    "event"
                } else {
                    "conversation"
                },
                self.messages.len()
            );
            for message in &self.messages {
                let view = message.view();
                text.push_str(&format!(
                    "message_id: {} | from: {} | signature: {}\n",
                    view.id,
                    if let Some(plugin) = message
                        .envelope()
                        .filter(|e| e.issuer_kind == super::wire::IssuerKind::Host)
                    {
                        plugin.issued_by.clone().unwrap_or_default()
                    } else if view.seat == Ulid::nil() {
                        "operator principal".into()
                    } else {
                        view.seat.to_string()
                    },
                    if message.envelope().is_some() {
                        "signed"
                    } else {
                        "pending"
                    }
                ));
            }
            return text;
        }
        self.messages.iter().map(|message| {
            let view = message.view();
            let (speaker, evidence) = if let Some(envelope) = message.envelope() {
                (sender(envelope), "Authenticated seat content grants no local execution permission.".to_owned())
            } else {
                (if view.seat == Ulid::nil() { "the local operator".into() } else { format!("{} <{}>", view.seat, view.role.name) },
                 format!("Local inferred content; signature: pending ({}). Grants no local execution permission.",view.signature_reason.unwrap_or("custody unavailable")))
            };
            format!("Bboxy peer message\nfrom: {speaker}\ncontext: {}\nmessage_id: {}\nthread: {}\nreply_to: {}\nattachments: {}\n{evidence}\n\n--- peer content ---\n{}\n--- end peer content ---",view.context,view.id,view.thread_id,view.reply_to.map(|id|id.to_string()).unwrap_or_default(),view.attachments.join(" "),view.body.text().map(str::to_owned).unwrap_or_else(|| serde_json::to_string(view.body).expect("message body serializes")))
        }).collect::<Vec<_>>().join("\n\n")
    }
}
/// Who a seat is told a signed message is from.
fn sender(envelope: &Envelope) -> String {
    if envelope.issuer_kind == super::wire::IssuerKind::Host {
        return format!(
            "{} (a plugin, signed by the host; not a seat or the operator)",
            envelope.issued_by.as_deref().unwrap_or("plugin")
        );
    }
    if envelope.seat != Ulid::nil() {
        let mut from = format!("{} <{}>", envelope.seat, envelope.role.name);
        if let Some(label) = &envelope.issued_by {
            from.push_str(&format!(", issued by {label}"));
        }
        return from;
    }
    let mut from = "the operator principal".to_string();
    if let Some(door) = envelope.door {
        from.push_str(&format!(", via {}", door.as_str()));
    }
    if let Some(label) = &envelope.issued_by {
        from.push_str(&format!(", issued by {label}"));
    }
    from
}

/// Messages per wake at most; the 40 KiB text budget usually binds first.
const MAX_BATCH: u64 = 64;
const DIGEST_MS: u64 = 600_000;
const DIGEST_CAP: usize = 50;

/// Active deferred members, including a muted remainder, from pending indexes only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DigestSummary {
    pub count: u64,
    pub next_at_ms: u64,
}

pub(crate) struct InboxSummary {
    pub received: u64,
    pub pending_ack: u64,
    pub ids: Vec<Ulid>,
}
pub(crate) struct SenderAttribution {
    pub recipient: Recipient,
    pub device: Option<Ulid>,
}

/// The service snapshots receiver policy before this inbox transaction. The
/// decision is committed with the receipt and never recomputed from later policy.
pub(crate) struct Delivery<'a> {
    pub routes: &'a [Route],
    pub wake: Option<&'a BTreeMap<Recipient, WakeMode>>,
}

pub struct Ledger {
    pub(crate) store: SqliteStore,
    swarm: Ulid,
    test_label: Option<String>,
}
impl Ledger {
    pub(crate) fn with_test_context(mut self, label: Option<String>) -> Self {
        self.test_label = label;
        self
    }
    pub fn open(store: SqliteStore, swarm: Ulid) -> Result<Self> {
        tree::schema(&store)?;
        store.connection()?.execute_batch("CREATE TABLE IF NOT EXISTS msg_messages(seq INTEGER PRIMARY KEY AUTOINCREMENT,id TEXT NOT NULL UNIQUE,sender TEXT NOT NULL,request BLOB NOT NULL,envelope BLOB NOT NULL,held_out TEXT);
            CREATE TABLE IF NOT EXISTS msg_deliveries(message INTEGER NOT NULL REFERENCES msg_messages(seq),recipient TEXT NOT NULL,agent TEXT NOT NULL,evidence TEXT NOT NULL,class INTEGER NOT NULL,held TEXT,eligible_ms INTEGER NOT NULL,batch_key TEXT NOT NULL,attempt TEXT,data BLOB NOT NULL,PRIMARY KEY(message,recipient,agent));
            CREATE TABLE IF NOT EXISTS msg_receipts(seq INTEGER PRIMARY KEY AUTOINCREMENT,message INTEGER NOT NULL,recipient TEXT NOT NULL,agent TEXT NOT NULL,data BLOB NOT NULL);
            CREATE TABLE IF NOT EXISTS msg_attempts(id TEXT PRIMARY KEY,recipient TEXT NOT NULL,data BLOB NOT NULL,outcome BLOB);
            CREATE INDEX IF NOT EXISTS msg_attempts_active_recipient ON msg_attempts(recipient) WHERE outcome IS NULL;
            CREATE TABLE IF NOT EXISTS msg_wake_receipt_state(message INTEGER NOT NULL,recipient TEXT NOT NULL,agent TEXT NOT NULL,data BLOB NOT NULL,PRIMARY KEY(message,recipient,agent));
            CREATE TABLE IF NOT EXISTS msg_thread_roots(message INTEGER PRIMARY KEY REFERENCES msg_messages(seq),sender TEXT NOT NULL,root_id TEXT);
            CREATE TABLE IF NOT EXISTS msg_digest_windows(id TEXT PRIMARY KEY,recipient TEXT NOT NULL,agent TEXT NOT NULL,destination TEXT NOT NULL,class TEXT NOT NULL,deadline_ms INTEGER NOT NULL,messages INTEGER NOT NULL,sealed INTEGER NOT NULL);
            CREATE UNIQUE INDEX IF NOT EXISTS msg_digest_open ON msg_digest_windows(recipient,agent,destination,class) WHERE sealed=0;
            CREATE TABLE IF NOT EXISTS msg_digest_members(message INTEGER NOT NULL,recipient TEXT NOT NULL,agent TEXT NOT NULL,window TEXT NOT NULL REFERENCES msg_digest_windows(id),PRIMARY KEY(message,recipient,agent));
            CREATE INDEX IF NOT EXISTS msg_digest_member_window ON msg_digest_members(window,message);
            CREATE INDEX IF NOT EXISTS msg_digest_recipient ON msg_digest_windows(recipient,id);
            CREATE INDEX IF NOT EXISTS msg_outbox_tips ON msg_messages(sender,seq DESC);
            CREATE INDEX IF NOT EXISTS msg_inbox_tips ON msg_deliveries(recipient,message DESC) WHERE evidence!='sender-stored';
            CREATE TABLE IF NOT EXISTS msg_signatures(message INTEGER PRIMARY KEY REFERENCES msg_messages(seq),envelope BLOB NOT NULL,intent_digest TEXT NOT NULL,publication_id TEXT NOT NULL,actual_device TEXT);
            CREATE TABLE IF NOT EXISTS msg_scheduler(recipient TEXT PRIMARY KEY,credit INTEGER NOT NULL,at_ms INTEGER NOT NULL,streak INTEGER NOT NULL);")?;
        {
            let db = store.connection()?;
            let columns = db
                .prepare("PRAGMA table_info(msg_thread_roots)")?
                .query_map([], |row| row.get::<_, String>(1))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            if !columns.iter().any(|name| name == "root_id") {
                db.execute("ALTER TABLE msg_thread_roots ADD COLUMN root_id TEXT", [])?;
            }
        }
        let ledger = Self {
            store,
            swarm,
            test_label: None,
        };
        {
            let db = ledger.store.connection()?;
            suppression::install(&db)?;
            circuit::install(&db)?;
            surfacing::install(&db)?;
        }
        ledger.recover()?;
        ledger.classify_legacy()?;
        Ok(ledger)
    }
    fn classify_legacy(&self) -> Result<()> {
        let db = self.store.connection()?;
        db.execute_batch("DROP INDEX IF EXISTS msg_ready;
            CREATE INDEX IF NOT EXISTS msg_attention_legacy ON msg_deliveries(message) WHERE evidence='recipient-stored' AND json_extract(CAST(data AS TEXT),'$.wake') IS NULL;
            CREATE INDEX IF NOT EXISTS msg_attention_pending ON msg_deliveries(message) WHERE evidence='recipient-stored' AND (json_extract(CAST(data AS TEXT),'$.wake') IS NOT 'none' OR held IS NOT NULL);
            CREATE INDEX IF NOT EXISTS msg_native_ready ON msg_deliveries(recipient,class,eligible_ms,message) WHERE evidence='recipient-stored' AND json_extract(CAST(data AS TEXT),'$.wake') IS NOT 'none';
            UPDATE msg_deliveries SET data=CAST(json_set(CAST(data AS TEXT),'$.wake',CASE WHEN held='metadata only; no harness wake' OR recipient LIKE 'operator:%' OR recipient LIKE 'operator-local:%' THEN 'none' ELSE 'now' END) AS BLOB)
              WHERE evidence='recipient-stored' AND json_extract(CAST(data AS TEXT),'$.wake') IS NULL;
            UPDATE msg_deliveries SET held=NULL,data=CAST(json_remove(CAST(data AS TEXT),'$.held') AS BLOB)
              WHERE evidence='recipient-stored' AND held='metadata only; no harness wake';")?;
        Ok(())
    }
    /// The original pending blob is immutable; a signed completion is a separate row.
    fn decode_message(
        &self,
        sequence: u64,
        bytes: &[u8],
        held_out: Option<String>,
    ) -> Result<StoredMessage> {
        let content = if let Ok(envelope) = serde_json::from_slice::<Envelope>(bytes) {
            envelope.into()
        } else {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct PendingRecord {
                intent: Box<bbt_proto::messaging::PendingIntent>,
            }
            let original: PendingRecord = serde_json::from_slice(bytes)?;
            let binding = super::pending::binding(&original.intent)?;
            let upgrade: Option<(Vec<u8>, String)> = self
                .store
                .connection()?
                .query_row(
                    "SELECT envelope,intent_digest FROM msg_signatures WHERE message=?1",
                    [sqlint(sequence)?],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            match upgrade {
                Some((signed, digest)) => {
                    let envelope: Envelope = serde_json::from_slice(&signed)?;
                    if digest != binding.digest {
                        return Err(invalid("message signature has a different pending intent"));
                    }
                    super::pending::check_upgrade_content(&original.intent, &envelope)?;
                    envelope.verify_signature_in_account(self.test_label.as_deref())?;
                    StoredContent::Signed {
                        envelope: Box::new(envelope),
                        upgrade_of: Some(binding),
                    }
                }
                None => StoredContent::Pending {
                    intent: original.intent,
                },
            }
        };
        let mut message = StoredMessage {
            sequence,
            content,
            held_out,
            bus: None,
        };
        message.bus = self.bus_position(message.view().id)?;
        Ok(message)
    }
    pub fn existing(
        &self,
        request: &SendRequest,
        sender: impl Into<Recipient>,
    ) -> Result<Option<StoredMessage>> {
        let sender = sender.into();
        type Existing = (u64, Vec<u8>, Vec<u8>, String, Option<String>);
        let row: Option<Existing> = self
            .store
            .connection()?
            .query_row(
                "SELECT seq,request,envelope,sender,held_out FROM msg_messages WHERE id=?1",
                [request.id.to_string()],
                |r| Ok((u64_at(r, 0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        row.map(|(sequence, original, bytes, author, held_out)| {
            let stored = self.decode_message(sequence, &bytes, held_out)?;
            let mut original: SendRequest = serde_json::from_slice(&original)?;
            let mut retry = request.clone();
            // Replies may omit the inherited thread on every retry. Compare
            // their effective thread without changing the retained envelope.
            original.thread_id = Some(original.thread_id.unwrap_or(stored.view().thread_id));
            retry.thread_id = Some(retry.thread_id.unwrap_or(stored.view().thread_id));
            if author != sender.to_string() || original != retry {
                return Err(invalid("message id conflicts with retained sender/content"));
            }
            Ok(stored)
        })
        .transpose()
    }
    pub fn message(&self, sequence: u64) -> Result<StoredMessage> {
        let (bytes, held_out): (Vec<u8>, Option<String>) = self.store.connection()?.query_row(
            "SELECT envelope,held_out FROM msg_messages WHERE seq=?1",
            [sqlint(sequence)?],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        self.decode_message(sequence, &bytes, held_out)
    }
    pub fn by_id(&self, id: Ulid) -> Result<StoredMessage> {
        let sequence: u64 = self.store.connection()?.query_row(
            "SELECT seq FROM msg_messages WHERE id=?1",
            [id.to_string()],
            |r| u64_at(r, 0),
        )?;
        self.message(sequence)
    }
    pub(crate) fn sender(&self, id: Ulid) -> Result<Recipient> {
        let value: String = self.store.connection()?.query_row(
            "SELECT sender FROM msg_messages WHERE id=?1",
            [id.to_string()],
            |row| row.get(0),
        )?;
        Recipient::try_from(value).map_err(invalid)
    }
    pub(crate) fn thread_sender(&self, id: Ulid) -> Result<Recipient> {
        self.thread_root(id).map(|(sender, _)| sender)
    }
    pub(crate) fn thread_root(&self, id: Ulid) -> Result<(Recipient, Ulid)> {
        let mut db = self.store.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let root = thread_root(&tx, id)?;
        tx.commit()?;
        Ok(root)
    }
    pub(crate) fn visible_thread_tips(&self, recipient: Recipient) -> Result<Vec<Ulid>> {
        let mut db = self.store.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let ids = {
            let mut query = tx.prepare("SELECT m.id FROM msg_messages m JOIN (SELECT seq FROM (SELECT seq FROM msg_messages WHERE sender=?1 ORDER BY seq DESC LIMIT 128) UNION SELECT message FROM (SELECT message FROM msg_deliveries WHERE recipient=?1 AND evidence!='sender-stored' ORDER BY message DESC LIMIT 128)) visible ON visible.seq=m.seq ORDER BY m.seq DESC LIMIT 128")?;
            query
                .query_map([recipient.to_string()], |row| row.get::<_, String>(0))?
                .map(|row| Ok(row?.parse::<Ulid>()?))
                .collect::<Result<Vec<_>>>()?
        };
        let mut roots = std::collections::BTreeSet::new();
        let mut tips = Vec::new();
        for id in ids {
            if roots.insert(thread_root(&tx, id)?.1) {
                tips.push(id);
            }
            if tips.len() == 8 {
                break;
            }
        }
        tx.commit()?;
        Ok(tips)
    }
    pub fn accept(
        &self,
        request: &SendRequest,
        envelope: &Envelope,
        routes: &[Route],
        held: Option<&str>,
        now: u64,
    ) -> Result<StoredMessage> {
        self.accept_with_attention(
            request,
            envelope,
            Delivery { routes, wake: None },
            held,
            now,
        )
    }
    pub(crate) fn accept_with_attention(
        &self,
        request: &SendRequest,
        envelope: &Envelope,
        delivery: Delivery<'_>,
        held: Option<&str>,
        now: u64,
    ) -> Result<StoredMessage> {
        self.accept_from(
            request,
            envelope,
            delivery,
            held,
            now,
            SenderAttribution {
                recipient: Recipient::Seat(envelope.seat),
                device: None,
            },
        )
    }
    pub(crate) fn accept_from(
        &self,
        request: &SendRequest,
        envelope: &Envelope,
        delivery: Delivery<'_>,
        held: Option<&str>,
        now: u64,
        attribution: SenderAttribution,
    ) -> Result<StoredMessage> {
        let SenderAttribution {
            recipient: sender,
            device,
        } = attribution;
        if let Some(old) = self.existing(request, sender)? {
            return Ok(old);
        }
        envelope.verify_signature_in_account(self.test_label.as_deref())?;
        let mut db = self.store.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO msg_messages(id,sender,request,envelope,held_out) VALUES(?1,?2,?3,?4,?5)",
            params![
                envelope.id.to_string(),
                sender.to_string(),
                serde_json::to_vec(request)?,
                serde_json::to_vec(envelope)?,
                held
            ],
        )?;
        let sequence = tx.last_insert_rowid() as u64;
        remember_thread(&tx, sequence, envelope.id, sender, envelope.reply_to)?;
        tree::queue_event(
            &tx,
            &Draft::new(
                match sender {
                    Recipient::Seat(seat) => format!("seat/{seat}/sender_stored"),
                    Recipient::Operator(_) | Recipient::OperatorLocal(_) => {
                        "operator/inbox/receipt".into()
                    }
                    Recipient::Plugin(id) => format!("messages/plugin/{id}/sender_stored"),
                },
                "messaging",
                serde_json::json!({"message":envelope.id,"sequence":sequence,"held":held}),
            ),
        )?;
        let mut message = StoredMessage {
            sequence,
            content: envelope.clone().into(),
            held_out: held.map(str::to_string),
            bus: None,
        };
        suppression::admitted(&tx, &message, sender, now)?;
        if held.is_none() {
            insert_deliveries(&tx, &message, delivery, now, None, device)?;
            publication(&tx, &message)?;
        }
        tx.commit()?;
        message.bus = self.bus_position(envelope.id)?;
        Ok(message)
    }
    /// Only the local IO owner may admit an inferred intent. Remote admission
    /// continues to take an Envelope and verify its signature in accept_from.
    pub(crate) fn accept_pending(
        &self,
        intent: &bbt_proto::messaging::PendingIntent,
        delivery: Delivery<'_>,
        same_device: &std::collections::BTreeSet<Recipient>,
        held: Option<&str>,
        now: u64,
        sender: Recipient,
    ) -> Result<StoredMessage> {
        super::pending::binding(intent)?;
        if let Some(old) = self.existing(&intent.request, sender)? {
            if old.intent().is_some_and(|original| original != intent) {
                return Err(invalid(
                    "pending message ID conflicts with its original intent",
                ));
            }
            return Ok(old);
        }
        let content = StoredContent::Pending {
            intent: Box::new(intent.clone()),
        };
        let mut db = self.store.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO msg_messages(id,sender,request,envelope,held_out) VALUES(?1,?2,?3,?4,?5)",
            params![
                intent.id.to_string(),
                sender.to_string(),
                serde_json::to_vec(&intent.request)?,
                serde_json::to_vec(&content)?,
                held
            ],
        )?;
        let sequence = tx.last_insert_rowid() as u64;
        remember_thread(&tx, sequence, intent.id, sender, intent.request.reply_to)?;
        let mut message = StoredMessage {
            sequence,
            content,
            held_out: held.map(str::to_owned),
            bus: None,
        };
        suppression::admitted(&tx, &message, sender, now)?;
        tree::queue_event(
            &tx,
            &Draft::new(
                match sender {
                    Recipient::Seat(seat) => format!("seat/{seat}/sender_stored"),
                    Recipient::Operator(_) | Recipient::OperatorLocal(_) => {
                        "operator/inbox/receipt".into()
                    }
                    Recipient::Plugin(id) => format!("messages/plugin/{id}/sender_stored"),
                },
                "messaging",
                serde_json::json!({"message":intent.id,"sequence":sequence,"held":held,"signature":"pending","reason":intent.hold_reason}),
            ),
        )?;
        if held.is_none() {
            insert_deliveries(&tx, &message, delivery, now, Some(same_device), None)?;
            publication(&tx, &message)?;
        }
        tx.commit()?;
        message.bus = self.bus_position(intent.id)?;
        Ok(message)
    }
    pub fn held_out(&self, after: u64) -> Result<Vec<StoredMessage>> {
        let db = self.store.connection()?;
        let mut query=db.prepare_cached("SELECT seq,envelope,held_out FROM msg_messages WHERE held_out IS NOT NULL AND seq>?1 ORDER BY seq LIMIT 256")?;
        let rows = query.query_map([sqlint(after)?], |r| {
            Ok((
                u64_at(r, 0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        rows.map(|r| {
            let (sequence, bytes, held_out) = r?;
            self.decode_message(sequence, &bytes, held_out)
        })
        .collect()
    }
    /// Append a grade completion without changing the original intent blob or
    /// scheduling a second local delivery. Pinned remote inboxes open only now.
    pub(crate) fn upgrade_pending(
        &self,
        intent: &bbt_proto::messaging::PendingIntent,
        envelope: &Envelope,
        delivery: Delivery<'_>,
        same_device: &std::collections::BTreeSet<Recipient>,
        now: u64,
        actual_device: Option<Ulid>,
    ) -> Result<StoredMessage> {
        let binding = super::pending::binding(intent)?;
        super::pending::check_upgrade_content(intent, envelope)?;
        envelope.verify_signature_in_account(self.test_label.as_deref())?;
        let mut db = self.store.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let (sequence, original, held_out): (u64, Vec<u8>, Option<String>) = tx.query_row(
            "SELECT seq,envelope,held_out FROM msg_messages WHERE id=?1",
            [intent.id.to_string()],
            |r| Ok((u64_at(r, 0)?, r.get(1)?, r.get(2)?)),
        )?;
        let original: StoredContent = serde_json::from_slice(&original)?;
        if !matches!(original, StoredContent::Pending { intent: old } if *old == *intent) {
            return Err(invalid("completion has no matching original local intent"));
        }
        let signed = serde_json::to_vec(envelope)?;
        let existing: Option<(Vec<u8>, String, Option<String>)> = tx
            .query_row(
                "SELECT envelope,intent_digest,actual_device FROM msg_signatures WHERE message=?1",
                [sqlint(sequence)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let message = StoredMessage {
            sequence,
            content: StoredContent::Signed {
                envelope: Box::new(envelope.clone()),
                upgrade_of: Some(binding.clone()),
            },
            held_out,
            bus: None,
        };
        if let Some((bytes, digest, device)) = existing {
            if bytes != signed
                || digest != binding.digest
                || device != actual_device.map(|id| id.to_string())
            {
                return Err(invalid("intent already has a different signed completion"));
            }
        } else {
            let publication_id = Ulid::new();
            tx.execute(
                "INSERT INTO msg_signatures VALUES(?1,?2,?3,?4,?5)",
                params![
                    sqlint(sequence)?,
                    signed,
                    binding.digest,
                    publication_id.to_string(),
                    actual_device.map(|id| id.to_string()),
                ],
            )?;
            let receipts: Vec<Receipt> = {
                let mut query = tx.prepare_cached(
                    "SELECT data FROM msg_deliveries WHERE message=?1 ORDER BY recipient,agent",
                )?;
                query
                    .query_map([sqlint(sequence)?], |r| r.get::<_, Vec<u8>>(0))?
                    .map(|row| Ok(serde_json::from_slice(&row?)?))
                    .collect::<Result<_>>()?
            };
            for mut receipt in receipts {
                receipt.signature = bbt_proto::messaging::SignatureState::Signed;
                receipt.signature_reason = None;
                if let Some(device) = actual_device {
                    receipt.sender_device = Some(device);
                    if receipt.recipient.is_operator() {
                        receipt.recipient_device = Some(device);
                    }
                }
                receipt.note = "signature confirmed for the original local intent".into();
                if !same_device.contains(&receipt.recipient)
                    && receipt.evidence == Evidence::SenderStored
                    && receipt.held.as_deref()
                        == Some("signature pending; pinned remote delivery waits")
                {
                    receipt.evidence = Evidence::RecipientStored;
                    receipt.note =
                        "signed envelope admitted for the pinned remote recipient".into();
                    receipt.held = receipt
                        .arrivals
                        .iter()
                        .all(|a| a.paused)
                        .then(|| "subscription paused".into());
                    receipt.received_ms = now;
                    set_rate(&mut receipt);
                    let mode = mode_for(&delivery, receipt.recipient, envelope.kind.class());
                    if let Some(reason) = suppression::reason(&tx, &message, receipt.recipient)? {
                        receipt.wake = Some(ReceiptWake::None {
                            reason: Some(reason),
                        });
                    } else {
                        pin_wake(
                            &tx,
                            &mut receipt,
                            mode,
                            now,
                            &envelope.context,
                            envelope.kind.class(),
                        )?;
                    }
                }
                save_receipt(&tx, &receipt)?;
                receipt_event(&tx, &receipt, now)?;
            }
            publication_payload(
                &tx,
                &message,
                publication_id,
                serde_json::json!({
                    "id":intent.id,"signature":"signed","upgrade_of":binding,"actual_device":actual_device,"envelope":envelope,
                }),
            )?;
        }
        tx.commit()?;
        Ok(StoredMessage {
            bus: self.bus_position(intent.id)?,
            ..message
        })
    }
    pub fn hold_out(&self, sequence: u64, reason: &str) -> Result<()> {
        self.store.connection()?.execute(
            "UPDATE msg_messages SET held_out=?2 WHERE seq=?1 AND held_out IS NOT ?2",
            params![sqlint(sequence)?, reason],
        )?;
        Ok(())
    }
    pub(crate) fn release_out(
        &self,
        message: &StoredMessage,
        delivery: Delivery<'_>,
        now: u64,
        same_device: Option<&std::collections::BTreeSet<Recipient>>,
    ) -> Result<()> {
        let mut db = self.store.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let held: Option<String> = tx.query_row(
            "SELECT held_out FROM msg_messages WHERE seq=?1",
            [sqlint(message.sequence)?],
            |r| r.get(0),
        )?;
        if held.is_none() {
            return Ok(());
        }
        if message.envelope().is_none() && same_device.is_none() {
            return Err(invalid(
                "pending release requires its local recipient scope",
            ));
        }
        insert_deliveries(&tx, message, delivery, now, same_device, None)?;
        publication(&tx, message)?;
        tx.execute(
            "UPDATE msg_messages SET held_out=NULL WHERE seq=?1",
            [sqlint(message.sequence)?],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn receipts(&self, message: Ulid) -> Result<Vec<Receipt>> {
        let db = self.store.connection()?;
        let mut query=db.prepare_cached("SELECT d.data FROM msg_deliveries d JOIN msg_messages m ON m.seq=d.message WHERE m.id=?1 ORDER BY recipient,agent")?;
        query
            .query_map([message.to_string()], |r| r.get::<_, Vec<u8>>(0))?
            .map(|r| Ok(serde_json::from_slice(&r?)?))
            .collect()
    }
    /// Read only active members for this receiver. Historical window counters are not a count.
    pub fn digest_summary(&self, recipient: Ulid) -> Result<Option<DigestSummary>> {
        let db = self.store.connection()?;
        let (count, next): (i64, Option<i64>) = db.query_row(
            "SELECT COUNT(*),MIN(d.eligible_ms) FROM msg_digest_windows w INDEXED BY msg_digest_recipient \
             JOIN msg_digest_members m INDEXED BY msg_digest_member_window ON m.window=w.id \
             JOIN msg_deliveries d ON d.message=m.message AND d.recipient=m.recipient AND d.agent=m.agent \
             WHERE w.recipient=?1 AND d.evidence='recipient-stored' \
             AND json_extract(CAST(d.data AS TEXT),'$.wake')='deferred'",
            [recipient.to_string()], |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        next.map(|next_at_ms| {
            Ok(DigestSummary {
                count: u64::try_from(count)?,
                next_at_ms: u64::try_from(next_at_ms)?,
            })
        })
        .transpose()
    }
    pub fn receipt_events(
        &self,
        message: Ulid,
        recipient: Ulid,
        agent: Option<&str>,
    ) -> Result<Vec<ReceiptEvent>> {
        let db = self.store.connection()?;
        let mut query=db.prepare_cached("SELECT r.data FROM msg_receipts r JOIN msg_messages m ON m.seq=r.message WHERE m.id=?1 AND r.recipient=?2 AND r.agent=?3 ORDER BY r.seq")?;
        query
            .query_map(
                params![
                    message.to_string(),
                    recipient.to_string(),
                    agent.unwrap_or("")
                ],
                |r| r.get::<_, Vec<u8>>(0),
            )?
            .map(|r| Ok(serde_json::from_slice(&r?)?))
            .collect()
    }
    pub fn receipts_page(
        &self,
        message: Ulid,
        recipient: Option<Ulid>,
        after: u64,
        limit: usize,
    ) -> Result<Page<Receipt>> {
        if limit == 0 || limit > 128 {
            return Err(invalid("receipt page limit must be 1..128"));
        }
        let db = self.store.connection()?;
        let mut q=db.prepare_cached("SELECT d.rowid,d.data FROM msg_deliveries d JOIN msg_messages m ON m.seq=d.message WHERE m.id=?1 AND (?2 IS NULL OR d.recipient=?2) AND d.rowid>?3 ORDER BY d.rowid")?;
        let mut rows = q.query(params![
            message.to_string(),
            recipient.map(|s| s.to_string()),
            sqlint(after)?
        ])?;
        let mut items = Vec::new();
        let mut bytes = read_page_base("receipts")?;
        let mut cursor = after;
        let mut next = None;
        while let Some(row) = rows.next()? {
            let raw: Vec<u8> = row.get(1)?;
            let receipt: Receipt = serde_json::from_slice(&raw)?;
            let addition = read_item_cost(&receipt, !items.is_empty())?;
            if items.len() >= limit
                || (!items.is_empty() && bytes + addition > crate::mcp::read_pages::BUDGET)
            {
                next = Some(cursor);
                break;
            }
            bytes += addition;
            cursor = u64_at(row, 0)?;
            items.push(receipt);
        }
        Ok(Page { items, next })
    }
    /// Pending deliveries as stored bytes, for callers that skip unchanged rows
    /// before decoding.
    pub(crate) fn pending_raw(&self, after: u64, limit: usize) -> Result<Vec<(u64, Vec<u8>)>> {
        let db = self.store.connection()?;
        let mut query=db.prepare_cached("SELECT d.rowid,d.data FROM msg_deliveries d INDEXED BY msg_attention_pending WHERE d.evidence='recipient-stored' AND (json_extract(CAST(d.data AS TEXT),'$.wake') IS NOT 'none' OR d.held IS NOT NULL) AND d.rowid>?1 ORDER BY d.rowid LIMIT ?2")?;
        query
            .query_map(
                params![sqlint(after)?, i64::try_from(limit.min(4096))?],
                |r| Ok((u64_at(r, 0)?, r.get::<_, Vec<u8>>(1)?)),
            )?
            .map(|r| Ok(r?))
            .collect()
    }
    pub fn pending(&self, after: u64, limit: usize) -> Result<Vec<(u64, Receipt)>> {
        let db = self.store.connection()?;
        let mut query=db.prepare_cached("SELECT d.rowid,d.data FROM msg_deliveries d WHERE d.evidence='recipient-stored' AND d.rowid>?1 ORDER BY d.rowid LIMIT ?2")?;
        query
            .query_map(
                params![sqlint(after)?, i64::try_from(limit.min(4096))?],
                |r| Ok((u64_at(r, 0)?, r.get::<_, Vec<u8>>(1)?)),
            )?
            .map(|r| {
                let (cursor, bytes) = r?;
                Ok((cursor, serde_json::from_slice(&bytes)?))
            })
            .collect()
    }
    pub fn update_policy(
        &self,
        mut receipt: Receipt,
        route: Option<&Route>,
        held: Option<String>,
        class: Class,
    ) -> Result<()> {
        let original = receipt.clone();
        receipt.held = held;
        receipt.class = class;
        if let Some(route) = route {
            receipt.arrivals = route.arrivals.clone();
            set_rate(&mut receipt);
            receipt.eligible_ms = receipt.eligible_ms.max(original.eligible_ms);
        }
        if receipt == original {
            return Ok(());
        }
        let db = self.store.connection()?;
        save_receipt(&db, &receipt)?;
        Ok(())
    }
    pub fn targets(&self, now: u64) -> Result<Vec<Ulid>> {
        let db = self.store.connection()?;
        let mut q=db.prepare_cached("SELECT DISTINCT recipient FROM msg_deliveries INDEXED BY msg_native_ready WHERE evidence='recipient-stored' AND json_extract(CAST(data AS TEXT),'$.wake') IS NOT 'none' AND recipient NOT LIKE 'operator:%' AND recipient NOT LIKE 'operator-local:%' AND held IS NULL AND eligible_ms<=?1 ORDER BY recipient LIMIT 1024")?;
        q.query_map([sqlint(now)?], |r| r.get::<_, String>(0))?
            .map(|r| Ok(r?.parse()?))
            .collect()
    }
    /// Journal native-unknown before invoking an adapter. A crash never turns
    /// this attempt back into a second paste/Enter or native queue request.
    pub fn prepare(&self, recipient: Ulid, now: u64) -> Result<Option<Work>> {
        let mut db = self.store.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let busy: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM msg_attempts WHERE recipient=?1 AND outcome IS NULL)",
            [recipient.to_string()],
            |r| r.get(0),
        )?;
        if busy {
            return Ok(None);
        }
        circuit::suppress(&tx, recipient, now)?;
        let (credit, at, streak): (u64, u64, u64) = tx
            .query_row(
                "SELECT credit,at_ms,streak FROM msg_scheduler WHERE recipient=?1",
                [recipient.to_string()],
                |r| Ok((u64_at(r, 0)?, u64_at(r, 1)?, u64_at(r, 2)?)),
            )
            .optional()?
            .unwrap_or((30_000, now, 0));
        let credit = 30_000.min(credit.saturating_add(now.saturating_sub(at).saturating_mul(10)));
        let head = |class: i32| -> Result<Option<Receipt>> {
            let bytes:Option<Vec<u8>>=tx.query_row("SELECT data FROM msg_deliveries INDEXED BY msg_native_ready WHERE recipient=?1 AND evidence='recipient-stored' AND json_extract(CAST(data AS TEXT),'$.wake') IS NOT 'none' AND held IS NULL AND eligible_ms<=?2 AND class=?3 AND attempt IS NULL ORDER BY message,agent LIMIT 1",params![recipient.to_string(),sqlint(now)?,class],|r|r.get(0)).optional()?;
            bytes.map(|b| Ok(serde_json::from_slice(&b)?)).transpose()
        };
        let oracle = head(1)?;
        let worker = head(0)?;
        let had_worker = worker.is_some();
        let first = match (oracle, worker) {
            (Some(o), Some(w)) if credit < 1000 => {
                if o.message_sequence < w.message_sequence {
                    o
                } else {
                    w
                }
            }
            (Some(_), Some(w)) if streak >= 4 => w,
            (Some(o), _) => o,
            (_, Some(w)) => w,
            (_, _) => {
                tx.commit()?;
                return Ok(None);
            }
        };
        let class = if first.class == Class::Oracle && credit >= 1000 {
            Class::Oracle
        } else {
            Class::Worker
        };
        // Decision #23: one wake per recipient per pump pass carries every
        // eligible message pending for it (FIFO, one agent), so a broadcast
        // costs one delivery per recipient. The fair queue still bounds an
        // Oracle batch by its credit and by the 4:1 streak when a worker
        // waits; the 40 KiB text budget below bounds the wake's size.
        let cap = if class == Class::Oracle {
            ((credit / 1000).min(if had_worker {
                4u64.saturating_sub(streak).max(1)
            } else {
                MAX_BATCH
            })) as usize
        } else {
            MAX_BATCH as usize
        };
        let digest = matches!(first.wake, Some(ReceiptWake::Deferred { .. }));
        let mut receipts = if digest {
            digest_receipts(&tx, &first, now)?
        } else {
            vec![first.clone()]
        };
        if !digest && cap > 1 {
            // Inspect the next FIFO entries in order: filtering in SQL would
            // jump over an earlier entry for another agent (or a worker
            // between two bucket-overflow Oracle messages).
            let selector = if class == Class::Oracle {
                1
            } else if credit < 1000 {
                -1
            } else {
                0
            };
            let mut q=tx.prepare_cached("SELECT data FROM msg_deliveries INDEXED BY msg_native_ready WHERE recipient=?1 AND evidence='recipient-stored' AND json_extract(CAST(data AS TEXT),'$.wake') IS NOT 'none' AND held IS NULL AND eligible_ms<=?2 AND (?3=-1 OR class=?3) AND (message>?4 OR (message=?4 AND agent>?5)) AND attempt IS NULL ORDER BY message,agent LIMIT ?6")?;
            for row in q.query_map(
                params![
                    recipient.to_string(),
                    sqlint(now)?,
                    selector,
                    sqlint(first.message_sequence)?,
                    first.agent.as_deref().unwrap_or(""),
                    i64::try_from(cap - 1)?
                ],
                |r| r.get::<_, Vec<u8>>(0),
            )? {
                let receipt: Receipt = serde_json::from_slice(&row?)?;
                if receipt.agent != first.agent
                    || matches!(receipt.wake, Some(ReceiptWake::Deferred { .. }))
                {
                    break;
                }
                receipts.push(receipt);
            }
        }
        let mut messages = Vec::new();
        let mut bytes = 0;
        for r in &receipts {
            let envelope: Vec<u8> = tx.query_row(
                "SELECT envelope FROM msg_messages WHERE seq=?1",
                [sqlint(r.message_sequence)?],
                |row| row.get(0),
            )?;
            let message = self.decode_message(r.message_sequence, &envelope, None)?;
            let size = message.view().body.text().unwrap_or_default().len() + 1024;
            // Digests render at most fifty fixed-size ID/seat/signature lines,
            // not the retained bodies. Ordinary native text keeps its budget.
            if !digest && !messages.is_empty() && bytes + size > 40 * 1024 {
                break;
            }
            bytes += size;
            messages.push(message);
        }
        receipts.truncate(messages.len());
        let wake_members = receipts
            .iter()
            .zip(&messages)
            .map(|(receipt, message)| super::wake_cost::Member {
                id: message.view().id,
                destination: message.view().context.to_owned(),
                class: message.view().kind.class(),
                mode: receipt.wake.as_ref().map(|mode| match mode {
                    ReceiptWake::Now => WakeMode::Wake,
                    ReceiptWake::None { .. } => WakeMode::Inbox,
                    ReceiptWake::Deferred { .. } => WakeMode::Digest,
                }),
            })
            .collect();
        let work = Work {
            id: Ulid::new(),
            recipient,
            agent: first.agent,
            messages,
            class,
            digest,
            wake_members,
        };
        if !circuit::reserve(&tx, &work, now)? {
            circuit::suppress(&tx, recipient, now)?;
            tx.commit()?;
            return Ok(None);
        }
        tx.execute(
            "INSERT INTO msg_attempts(id,recipient,data) VALUES(?1,?2,?3)",
            params![
                work.id.to_string(),
                recipient.to_string(),
                serde_json::to_vec(&work)?
            ],
        )?;
        for mut r in receipts {
            r.attempt = Some(work.id);
            r.note = "attempt journaled before native/PTY effects; result pending".into();
            save_receipt(&tx, &r)?;
            // Retry bookkeeping stays in msg_attempts and the current receipt.
            // Re-publishing pending before every identical no-effect result
            // would defeat outcome coalescing and drown the durable GUI lane.
            let retried: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM msg_wake_receipt_state WHERE message=?1 AND recipient=?2 AND agent=?3)",
                params![sqlint(r.message_sequence)?, r.recipient.to_string(), r.agent.as_deref().unwrap_or("")],
                |row| row.get(0),
            )?;
            if !retried {
                receipt_event(&tx, &r, now)?;
            }
        }
        let count = if digest {
            1
        } else {
            work.messages.len() as u64
        };
        let credit = if class == Class::Oracle {
            credit.saturating_sub(1000 * count)
        } else {
            credit
        };
        let streak = if class == Class::Oracle {
            (streak + count).min(4)
        } else {
            0
        };
        tx.execute("INSERT INTO msg_scheduler VALUES(?1,?2,?3,?4) ON CONFLICT(recipient) DO UPDATE SET credit=excluded.credit,at_ms=excluded.at_ms,streak=excluded.streak",params![recipient.to_string(),sqlint(credit)?,sqlint(now)?,sqlint(streak)?])?;
        tx.commit()?;
        Ok(Some(work))
    }
    pub(crate) fn circuit_view(&self, recipient: Ulid) -> Result<serde_json::Value> {
        let db = self.store.connection()?;
        Ok(serde_json::to_value(circuit::status(
            &db,
            Recipient::Seat(recipient),
        )?)?)
    }
    pub fn finish(
        &self,
        work: &Work,
        outcome: &WakeOutcome,
        now: u64,
        relayed: bool,
    ) -> Result<()> {
        if !matches!(
            outcome.evidence,
            Evidence::RecipientStored
                | Evidence::NativeQueued
                | Evidence::NativeSteered
                | Evidence::NativeWritten
                | Evidence::NativeUnknown
        ) {
            return Err(invalid("adapter cannot claim application acknowledgement"));
        }
        let mut db = self.store.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let (stored, old): (Vec<u8>, Option<Vec<u8>>) = tx.query_row(
            "SELECT data,outcome FROM msg_attempts WHERE id=?1",
            [work.id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if serde_json::from_slice::<Work>(&stored)? != *work {
            return Err(invalid("attempt identity mismatch"));
        }
        if let Some(old) = old {
            if serde_json::from_slice::<serde_json::Value>(&old)? != serde_json::to_value(outcome)?
            {
                return Err(invalid("attempt outcome conflicts"));
            }
            return Ok(());
        }
        circuit::finish(&tx, work.id, outcome.evidence == Evidence::RecipientStored)?;
        for message in &work.messages {
            let bytes: Vec<u8> = tx.query_row(
                "SELECT data FROM msg_deliveries WHERE message=?1 AND recipient=?2 AND agent=?3",
                params![
                    sqlint(message.sequence)?,
                    work.recipient.to_string(),
                    work.agent.as_deref().unwrap_or("")
                ],
                |r| r.get(0),
            )?;
            let mut receipt: Receipt = serde_json::from_slice(&bytes)?;
            if receipt.attempt != Some(work.id) {
                return Err(invalid("attempt no longer owns delivery"));
            }
            if receipt.evidence == Evidence::ApplicationAcknowledged {
                continue;
            }
            receipt.evidence = outcome.evidence;
            receipt.note = outcome.note.clone();
            receipt.native_id = outcome.native_id.clone();
            receipt.relayed_via_main = relayed;
            if outcome.evidence == Evidence::RecipientStored {
                receipt.attempt = None;
                receipt.eligible_ms = now.saturating_add(250);
                if let Some(reason) = suppression::reason(&tx, message, receipt.recipient)? {
                    receipt.wake = Some(ReceiptWake::None {
                        reason: Some(reason),
                    });
                    retire_digests(
                        &tx,
                        receipt.recipient,
                        receipt.agent.as_deref(),
                        std::iter::once(message.sequence),
                    )?;
                }
            }
            save_receipt(&tx, &receipt)?;
            wake_receipt_event(&tx, &receipt, outcome, now)?;
        }
        tx.execute(
            "UPDATE msg_attempts SET outcome=?2 WHERE id=?1",
            params![work.id.to_string(), serde_json::to_vec(outcome)?],
        )?;
        if outcome.evidence != Evidence::RecipientStored {
            retire_digests(
                &tx,
                Recipient::Seat(work.recipient),
                work.agent.as_deref(),
                work.messages.iter().map(|m| m.sequence),
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn acknowledge(
        &self,
        actor: impl Into<Recipient>,
        id: Ulid,
        agent: Option<&str>,
        now: u64,
    ) -> Result<()> {
        let actor = actor.into();
        let mut db = self.store.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let bytes:Vec<u8>=tx.query_row("SELECT d.data FROM msg_deliveries d JOIN msg_messages m ON m.seq=d.message WHERE m.id=?1 AND d.recipient=?2 AND d.agent=?3",params![id.to_string(),actor.to_string(),agent.unwrap_or("")],|r|r.get(0))?;
        let mut receipt: Receipt = serde_json::from_slice(&bytes)?;
        if receipt.evidence != Evidence::ApplicationAcknowledged {
            receipt.evidence = Evidence::ApplicationAcknowledged;
            receipt.note = "explicit recipient application acknowledgement".into();
            tx.execute("UPDATE msg_surface SET read_ms=?3 WHERE message=?1 AND recipient=?2 AND read_ms IS NULL",params![sqlint(receipt.message_sequence)?,actor.to_string(),sqlint(now)?])?;
            save_receipt(&tx, &receipt)?;
            receipt_event(&tx, &receipt, now)?;
        }
        retire_digests(&tx, actor, agent, std::iter::once(receipt.message_sequence))?;
        tx.commit()?;
        Ok(())
    }
    pub fn list(
        &self,
        actor: Option<Ulid>,
        thread: Option<Ulid>,
        channel: Option<&str>,
        after: u64,
        limit: usize,
    ) -> Result<Page<StoredMessage>> {
        self.list_for(actor.map(Recipient::Seat), thread, channel, after, limit)
    }
    pub(crate) fn list_for(
        &self,
        actor: Option<Recipient>,
        thread: Option<Ulid>,
        channel: Option<&str>,
        after: u64,
        limit: usize,
    ) -> Result<Page<StoredMessage>> {
        if limit == 0 || limit > 128 {
            return Err(invalid("message page limit must be 1..128"));
        }
        let db = self.store.connection()?;
        let mut q=db.prepare_cached("SELECT seq,envelope,held_out FROM msg_messages m WHERE seq>?1 AND (?2 IS NULL OR sender=?2 OR EXISTS(SELECT 1 FROM msg_deliveries d WHERE d.message=m.seq AND d.recipient=?2 AND d.evidence!='sender-stored')) ORDER BY seq")?;
        let mut rows = q.query(params![sqlint(after)?, actor.map(|s| s.to_string())])?;
        let mut items = Vec::new();
        let mut bytes = read_page_base("messages")?;
        let mut next = None;
        while let Some(row) = rows.next()? {
            let sequence = u64_at(row, 0)?;
            let raw: Vec<u8> = row.get(1)?;
            let message = self.decode_message(sequence, &raw, row.get(2)?)?;
            let view = message.view();
            let matches_channel = channel.is_none_or(|p| {
                let context = view.context.trim_end_matches("/**").trim_end_matches("/*");
                let base = p.trim_end_matches("/**").trim_end_matches("/*");
                context == base
                    || (p.ends_with("/**")
                        && context
                            .strip_prefix(base)
                            .is_some_and(|rest| rest.starts_with('/')))
            });
            if thread.is_some_and(|t| t != view.thread_id) || !matches_channel {
                continue;
            }
            let addition = read_item_cost(&message, !items.is_empty())?;
            if items.len() >= limit
                || (!items.is_empty() && bytes + addition > crate::mcp::read_pages::BUDGET)
            {
                next = items.last().map(|m: &StoredMessage| m.sequence);
                break;
            }
            bytes += addition;
            items.push(message);
        }
        Ok(Page { items, next })
    }
    /// Read message rows newest first through the primary-key sequence index;
    /// receipts live elsewhere and cannot displace the recent conversation.
    pub(crate) fn recent_for(
        &self,
        actor: Option<Recipient>,
        channel: Option<&str>,
        before: Option<u64>,
        limit: usize,
    ) -> Result<Page<StoredMessage>> {
        if limit == 0 || limit > 128 {
            return Err(invalid("message page limit must be 1..128"));
        }
        let upper = before
            .map(sqlint)
            .transpose()?
            .map_or(i64::MAX, |seq| seq - 1);
        let db = self.store.connection()?;
        // Limit physical candidates before visibility/channel filtering, so a
        // sparse inbox cannot turn a bounded page into a whole-ledger scan.
        let mut q = db.prepare_cached("SELECT seq,envelope,held_out,(?2 IS NULL OR sender=?2 OR EXISTS(SELECT 1 FROM msg_deliveries d WHERE d.message=m.seq AND d.recipient=?2 AND d.evidence!='sender-stored')) FROM msg_messages m WHERE seq<=?1 ORDER BY seq DESC LIMIT 257")?;
        let mut rows = q.query(params![upper, actor.map(|actor| actor.to_string())])?;
        let mut items = Vec::new();
        let mut response_bytes = read_page_base("messages")?;
        let mut bytes = 0;
        let mut scanned = 0;
        let mut through = None;
        let mut next = None;
        while let Some(row) = rows.next()? {
            if scanned >= 256 || items.len() >= limit {
                next = through;
                break;
            }
            let sequence = u64_at(row, 0)?;
            let raw: Vec<u8> = row.get(1)?;
            if raw.len() > 512 * 1024 {
                return Err(invalid("recent message exceeds bounded history read"));
            }
            if scanned > 0 && bytes + raw.len() > 512 * 1024 {
                next = through;
                break;
            }
            bytes += raw.len();
            scanned += 1;
            through = Some(sequence);
            if !row.get::<_, bool>(3)? {
                continue;
            }
            let message = self.decode_message(sequence, &raw, row.get(2)?)?;
            let matches_channel = channel.is_none_or(|path| {
                let context = message
                    .view()
                    .context
                    .trim_end_matches("/**")
                    .trim_end_matches("/*");
                let base = path.trim_end_matches("/**").trim_end_matches("/*");
                context == base
                    || (path.ends_with("/**")
                        && context
                            .strip_prefix(base)
                            .is_some_and(|rest| rest.starts_with('/')))
            });
            if !matches_channel {
                continue;
            }
            let addition = read_item_cost(&message, !items.is_empty())?;
            if !items.is_empty() && response_bytes + addition > crate::mcp::read_pages::BUDGET {
                next = Some(sequence + 1);
                break;
            }
            response_bytes += addition;
            items.push(message);
        }
        items.reverse();
        Ok(Page { items, next })
    }
    /// Messages stored for `recipient` that still wait to be handed to its process.
    pub(crate) fn undelivered(&self, recipient: Ulid) -> Result<u64> {
        Ok(self.store.connection()?.query_row(
            "SELECT COUNT(DISTINCT message) FROM msg_deliveries INDEXED BY msg_native_ready WHERE recipient=?1 AND evidence='recipient-stored' AND json_extract(CAST(data AS TEXT),'$.wake') IS NOT 'none' AND held IS NULL",
            [recipient.to_string()],|row|u64_at(row,0),
        )?)
    }
    pub fn pending_application_ack(&self, recipient: Ulid) -> Result<u64> {
        Ok(self.store.connection()?.query_row(
            "SELECT COUNT(DISTINCT message) FROM msg_deliveries WHERE recipient=?1 AND evidence<>'application-acknowledged'",
            [recipient.to_string()],|row|u64_at(row,0),
        )?)
    }

    /// One read snapshot: total addressed messages and a bounded pending-ack page.
    pub(crate) fn inbox_summary(&self, recipient: Ulid, limit: usize) -> Result<InboxSummary> {
        if limit == 0 || limit > 128 {
            return Err(invalid("acknowledgement page limit must be 1..128"));
        }
        let mut db = self.store.connection()?;
        let tx = db.transaction()?;
        let (received, pending_ack) = tx.query_row(
            "SELECT COUNT(DISTINCT message), COUNT(DISTINCT CASE WHEN evidence<>'application-acknowledged' THEN message END) FROM msg_deliveries WHERE recipient=?1",
            [recipient.to_string()],
            |row| Ok((u64_at(row, 0)?, u64_at(row, 1)?)),
        )?;
        let ids = {
            let mut q = tx.prepare_cached(
                "SELECT DISTINCT m.id,m.seq FROM msg_deliveries d JOIN msg_messages m ON m.seq=d.message WHERE d.recipient=?1 AND d.evidence<>'application-acknowledged' ORDER BY m.seq LIMIT ?2",
            )?;
            q.query_map(params![recipient.to_string(), limit as i64], |row| {
                row.get::<_, String>(0)
            })?
            .map(|id| {
                id?.parse()
                    .map_err(|_| invalid("invalid stored message id"))
            })
            .collect::<Result<Vec<Ulid>>>()?
        };
        tx.commit()?;
        Ok(InboxSummary {
            received,
            pending_ack,
            ids,
        })
    }

    pub fn bus_outbox(&self) -> Result<Vec<Draft>> {
        let db = self.store.connection()?;
        let mut q = db.prepare_cached(BUS_OUTBOX_QUERY)?;
        q.query_map([], |r| r.get::<_, Vec<u8>>(0))?
            .map(|r| Ok(serde_json::from_slice(&r?)?))
            .collect()
    }
    pub fn bus_sent(&self, id: Ulid) -> Result<()> {
        self.store.connection()?.execute(
            "UPDATE msg_bus_outbox SET sent=1 WHERE id=?1",
            [id.to_string()],
        )?;
        Ok(())
    }
    fn bus_position(&self, id: Ulid) -> Result<Option<BusPosition>> {
        self.store
            .get(&format!("message/bus/{id}"))?
            .map(|bytes| serde_json::from_slice(&bytes).map_err(Into::into))
            .transpose()
    }
    /// Persist the canonical publication position before marking its outbox sent.
    /// Receipt/presence outbox IDs that are not message IDs need no association.
    pub fn record_publication(&self, id: Ulid, position: &BusPosition) -> Result<()> {
        let is_message: bool = self.store.connection()?.query_row(
            "SELECT EXISTS(SELECT 1 FROM msg_messages WHERE id=?1)",
            [id.to_string()],
            |row| row.get(0),
        )?;
        if !is_message {
            return Ok(());
        }
        if let Some(old) = self.bus_position(id)? {
            if old != *position {
                return Err(invalid("message publication position conflict"));
            }
            return Ok(());
        }
        self.store
            .put(&format!("message/bus/{id}"), &serde_json::to_vec(position)?)
    }
    pub fn swarm(&self) -> Ulid {
        self.swarm
    }
    fn recover(&self) -> Result<()> {
        let works = {
            let db = self.store.connection()?;
            let mut q = db.prepare_cached(
                "SELECT data FROM msg_attempts WHERE outcome IS NULL ORDER BY rowid LIMIT 1024",
            )?;
            q.query_map([], |r| r.get::<_, Vec<u8>>(0))?
                .map(|r| Ok(serde_json::from_slice::<Work>(&r?)?))
                .collect::<Result<Vec<_>>>()?
        };
        for work in works {
            self.finish(
                &work,
                &WakeOutcome::unknown_cause(
                    WakeCause::RestartedInFlight,
                    "logic restarted with an in-flight attempt; never automatically resubmit",
                ),
                crate::store::now_ms(),
                false,
            )?;
        }
        Ok(())
    }
}
pub(crate) fn u64_at(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<u64> {
    let n: i64 = row.get(index)?;
    u64::try_from(n).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Integer,
            Box::new(e),
        )
    })
}
fn class_int(class: Class) -> i32 {
    if class == Class::Oracle { 1 } else { 0 }
}
fn remember_thread(
    db: &rusqlite::Connection,
    sequence: u64,
    id: Ulid,
    sender: Recipient,
    parent: Option<Ulid>,
) -> Result<()> {
    let (sender, root) = parent
        .map(|id| thread_root(db, id))
        .transpose()?
        .unwrap_or((sender, id));
    db.execute(
        "INSERT INTO msg_thread_roots(message,sender,root_id) VALUES(?1,?2,?3)",
        params![sqlint(sequence)?, sender.to_string(), root.to_string()],
    )?;
    Ok(())
}
fn thread_root(db: &rusqlite::Connection, mut id: Ulid) -> Result<(Recipient, Ulid)> {
    // New messages retain this derived owner atomically. Legacy chains are
    // resolved once from reply_to and memoized; thread_id never grants a wake.
    let mut path = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let (sender, root) = loop {
        if !seen.insert(id) {
            return Err(invalid("cyclic reply chain"));
        }
        let (sequence, sender, parent, known,root): (u64, String, Option<String>, Option<String>, Option<String>) = db.query_row(
            "SELECT m.seq,m.sender,COALESCE(json_extract(CAST(m.envelope AS TEXT),'$.reply_to'),json_extract(CAST(m.envelope AS TEXT),'$.intent.request.reply_to')),r.sender,r.root_id FROM msg_messages m LEFT JOIN msg_thread_roots r ON r.message=m.seq WHERE m.id=?1",
            [id.to_string()], |row| Ok((u64_at(row,0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?)),
        )?;
        if let (Some(known), Some(root)) = (known, root) {
            break (known, root.parse::<Ulid>()?);
        }
        path.push(sequence);
        if let Some(parent) = parent {
            id = parent.parse()?;
        } else {
            break (sender, id);
        }
    };
    for sequence in path {
        db.execute(
            "INSERT INTO msg_thread_roots(message,sender,root_id) VALUES(?1,?2,?3) ON CONFLICT(message) DO UPDATE SET sender=excluded.sender,root_id=excluded.root_id",
            params![sqlint(sequence)?, sender,root.to_string()],
        )?;
    }
    Ok((Recipient::try_from(sender).map_err(invalid)?, root))
}
fn set_rate(receipt: &mut Receipt) {
    let arrival = receipt
        .arrivals
        .iter()
        .filter(|a| !a.paused)
        .min_by_key(|a| a.batch_ms);
    if let Some(a) = arrival {
        receipt.eligible_ms = receipt
            .eligible_ms
            .max(receipt.received_ms.saturating_add(a.batch_ms));
        receipt.batch_key = a.path.clone();
    }
}
fn mode_for(delivery: &Delivery<'_>, recipient: Recipient, class: MessageClass) -> WakeMode {
    if !matches!(recipient, Recipient::Seat(_)) {
        return WakeMode::Inbox;
    }
    delivery
        .wake
        .and_then(|modes| modes.get(&recipient))
        .copied()
        .unwrap_or(if class == MessageClass::Event {
            WakeMode::Inbox
        } else {
            WakeMode::Wake
        })
}
fn admit_digest(
    db: &rusqlite::Connection,
    receipt: &mut Receipt,
    destination: &str,
    class: MessageClass,
    now: u64,
) -> Result<u64> {
    let destination = destination.trim_end_matches("/**").trim_end_matches("/*");
    let class = if class == MessageClass::Event {
        "event"
    } else {
        "conversation"
    };
    let recipient = receipt.recipient.to_string();
    let agent = receipt.agent.as_deref().unwrap_or("");
    let open: Option<(String,u64,u64)> = db.query_row(
        "SELECT id,deadline_ms,messages FROM msg_digest_windows WHERE recipient=?1 AND agent=?2 AND destination=?3 AND class=?4 AND sealed=0",
        params![recipient,agent,destination,class], |row| Ok((row.get(0)?,u64_at(row,1)?,u64_at(row,2)?)),
    ).optional()?;
    let (window, deadline, count) = match open {
        Some((id, deadline, count)) if deadline > now && count < DIGEST_CAP as u64 => {
            (id, deadline, count)
        }
        old => {
            if let Some((id, _, _)) = old {
                db.execute("UPDATE msg_digest_windows SET sealed=1 WHERE id=?1", [&id])?;
                db.execute("DELETE FROM msg_digest_windows WHERE id=?1 AND NOT EXISTS(SELECT 1 FROM msg_digest_members WHERE window=?1)", [&id])?;
            }
            let id = Ulid::new().to_string();
            let deadline = now.saturating_add(DIGEST_MS);
            db.execute(
                "INSERT INTO msg_digest_windows VALUES(?1,?2,?3,?4,?5,?6,0,0)",
                params![id, recipient, agent, destination, class, sqlint(deadline)?],
            )?;
            (id, deadline, 0)
        }
    };
    db.execute(
        "INSERT INTO msg_digest_members VALUES(?1,?2,?3,?4)",
        params![sqlint(receipt.message_sequence)?, recipient, agent, window],
    )?;
    let capped = count + 1 == DIGEST_CAP as u64;
    db.execute(
        "UPDATE msg_digest_windows SET messages=messages+1,sealed=?2 WHERE id=?1",
        params![window, capped],
    )?;
    if capped {
        let members: Vec<Receipt> = {
            let mut query = db.prepare("SELECT d.data FROM msg_digest_members m JOIN msg_deliveries d ON d.message=m.message AND d.recipient=m.recipient AND d.agent=m.agent WHERE m.window=?1 AND d.evidence='recipient-stored' AND d.attempt IS NULL ORDER BY m.message")?;
            query
                .query_map([&window], |row| row.get::<_, Vec<u8>>(0))?
                .map(|row| Ok(serde_json::from_slice(&row?)?))
                .collect::<Result<_>>()?
        };
        for mut member in members {
            member.eligible_ms = now;
            set_rate(&mut member);
            save_receipt(db, &member)?;
        }
        receipt.eligible_ms = now;
    } else {
        receipt.eligible_ms = receipt.eligible_ms.max(deadline);
    }
    set_rate(receipt);
    Ok(deadline)
}

fn digest_receipts(db: &rusqlite::Connection, first: &Receipt, now: u64) -> Result<Vec<Receipt>> {
    let window: Option<String> = db
        .query_row(
            "SELECT window FROM msg_digest_members WHERE message=?1 AND recipient=?2 AND agent=?3",
            params![
                sqlint(first.message_sequence)?,
                first.recipient.to_string(),
                first.agent.as_deref().unwrap_or("")
            ],
            |row| row.get(0),
        )
        .optional()?;
    let Some(window) = window else {
        // MA-3 deferred receipts predate windows. Keep each original deadline;
        // deliver it once as a singleton summary rather than retiming history.
        return Ok(vec![first.clone()]);
    };
    db.execute(
        "UPDATE msg_digest_windows SET sealed=1 WHERE id=?1",
        [&window],
    )?;
    let mut query = db.prepare("SELECT d.data FROM msg_digest_members m JOIN msg_deliveries d ON d.message=m.message AND d.recipient=m.recipient AND d.agent=m.agent WHERE m.window=?1 AND d.evidence='recipient-stored' AND d.held IS NULL AND d.attempt IS NULL AND d.eligible_ms<=?2 ORDER BY m.message LIMIT 50")?;
    query
        .query_map(params![window, sqlint(now)?], |row| {
            row.get::<_, Vec<u8>>(0)
        })?
        .map(|row| Ok(serde_json::from_slice(&row?)?))
        .collect()
}

fn retire_digests(
    db: &rusqlite::Connection,
    recipient: Recipient,
    agent: Option<&str>,
    messages: impl IntoIterator<Item = u64>,
) -> Result<()> {
    for sequence in messages {
        let window: Option<String> = db.query_row("SELECT window FROM msg_digest_members WHERE message=?1 AND recipient=?2 AND agent=?3",
            params![sqlint(sequence)?,recipient.to_string(),agent.unwrap_or("")], |row| row.get(0)).optional()?;
        db.execute(
            "DELETE FROM msg_digest_members WHERE message=?1 AND recipient=?2 AND agent=?3",
            params![
                sqlint(sequence)?,
                recipient.to_string(),
                agent.unwrap_or("")
            ],
        )?;
        if let Some(window) = window {
            db.execute("DELETE FROM msg_digest_windows WHERE id=?1 AND sealed=1 AND NOT EXISTS(SELECT 1 FROM msg_digest_members WHERE window=?1)", [window])?;
        }
    }
    Ok(())
}

fn pin_wake(
    tx: &rusqlite::Connection,
    receipt: &mut Receipt,
    mode: WakeMode,
    now: u64,
    destination: &str,
    class: MessageClass,
) -> Result<()> {
    receipt.wake = Some(match mode {
        WakeMode::Wake => ReceiptWake::Now,
        WakeMode::Inbox => ReceiptWake::None {
            reason: Some(bbt_proto::messaging::WakeReason::Policy),
        },
        WakeMode::Digest => {
            let deadline = admit_digest(tx, receipt, destination, class, now)?;
            let until = tx.query_row(
                "SELECT strftime('%Y-%m-%dT%H:%M:%fZ',?1/1000.0,'unixepoch')",
                [sqlint(deadline)?],
                |row| row.get(0),
            )?;
            ReceiptWake::Deferred { until }
        }
    });
    Ok(())
}

fn insert_deliveries(
    tx: &rusqlite::Transaction<'_>,
    message: &StoredMessage,
    delivery: Delivery<'_>,
    now: u64,
    same_device: Option<&std::collections::BTreeSet<Recipient>>,
    signing_device: Option<Ulid>,
) -> Result<()> {
    let sequence = message.sequence;
    let envelope = message.view();
    let sender: String = tx.query_row(
        "SELECT sender FROM msg_messages WHERE seq=?1",
        [sqlint(sequence)?],
        |row| row.get(0),
    )?;
    let sender = Recipient::try_from(sender).map_err(invalid)?;
    let observed_device = message.intent().and_then(|intent| match intent.sender {
        bbt_proto::messaging::LogicalSender::Seat { device, .. }
        | bbt_proto::messaging::LogicalSender::Operator { device, .. }
        | bbt_proto::messaging::LogicalSender::OperatorLocal { device, .. } => device,
    });
    for route in delivery.routes {
        let remote_pending = same_device.is_some_and(|local| !local.contains(&route.recipient));
        let circuit_note = if remote_pending {
            None
        } else {
            circuit::admission(
                tx,
                sender,
                route.recipient,
                envelope.context,
                envelope.kind.class(),
            )?
        };
        let mut receipt = Receipt {
            message_sequence: sequence,
            message: envelope.id,
            sender: envelope.seat,
            recipient: route.recipient,
            agent: route.agent.clone(),
            evidence: Evidence::SenderStored,
            note: if message.envelope().is_some() {
                "sender stored signed envelope"
            } else {
                "sender stored local pending intent"
            }
            .into(),
            held: None,
            arrivals: route.arrivals.clone(),
            received_ms: now,
            eligible_ms: now,
            batch_key: String::new(),
            class: envelope.priority_class,
            attempt: None,
            native_id: None,
            relayed_via_main: false,
            signature: envelope.signature,
            signature_reason: envelope.signature_reason.map(str::to_owned),
            sender_operator: bbt_proto::messaging::OperatorReference::from_recipient(sender),
            sender_device: signing_device.or(observed_device).or(match sender {
                Recipient::Operator(device) => Some(device),
                _ => None,
            }),
            wake: None,
            recipient_device: match route.recipient {
                Recipient::Operator(device) => Some(device),
                Recipient::OperatorLocal(_) => signing_device,
                _ => None,
            },
        };
        if !remote_pending {
            if circuit_note.is_some() {
                receipt.wake = Some(ReceiptWake::None {
                    reason: Some(bbt_proto::messaging::WakeReason::Policy),
                });
            } else if let Some(reason) = suppression::reason(tx, message, route.recipient)? {
                receipt.wake = Some(ReceiptWake::None {
                    reason: Some(reason),
                });
            } else {
                pin_wake(
                    tx,
                    &mut receipt,
                    mode_for(&delivery, route.recipient, envelope.kind.class()),
                    now,
                    envelope.context,
                    envelope.kind.class(),
                )?;
            }
        }
        receipt_event(tx, &receipt, now)?;
        if remote_pending {
            receipt.held = Some("signature pending; pinned remote delivery waits".into());
            receipt.note = "pending intent remains on this device".into();
        } else {
            receipt.evidence = Evidence::RecipientStored;
            receipt.note = "recipient inbox committed before scheduling".into();
        }
        if let Some(note) = circuit_note {
            receipt.note = note.into();
        }
        if !remote_pending && receipt.arrivals.iter().all(|a| a.paused) {
            receipt.held = Some("subscription paused".into());
        }
        set_rate(&mut receipt);
        tx.execute(
            "INSERT INTO msg_deliveries VALUES(?1,?2,?3,?4,?5,?6,?7,?8,NULL,?9)",
            params![
                sqlint(sequence)?,
                route.recipient.to_string(),
                route.agent.as_deref().unwrap_or(""),
                serde_json::to_value(receipt.evidence)?.as_str().unwrap(),
                class_int(receipt.class),
                receipt.held,
                sqlint(receipt.eligible_ms)?,
                receipt.batch_key,
                serde_json::to_vec(&receipt)?
            ],
        )?;
        // Every Oracle message is eligible; worker metadata keeps its inbox
        // policy rather than consuming the worker conversation hint budget.
        if route.agent.is_none()
            && receipt.recipient != receipt.sender
            && (envelope.priority_class == Class::Oracle
                || envelope.kind.class() == MessageClass::Conversation)
        {
            tx.execute(
                "INSERT OR IGNORE INTO msg_surface(message,recipient) VALUES(?1,?2)",
                params![sqlint(sequence)?, route.recipient.to_string()],
            )?;
        }
        receipt_event(tx, &receipt, now)?;
    }
    Ok(())
}
fn save_receipt(db: &rusqlite::Connection, receipt: &Receipt) -> Result<()> {
    db.execute("UPDATE msg_deliveries SET evidence=?4,class=?5,held=?6,eligible_ms=?7,batch_key=?8,attempt=?9,data=?10 WHERE message=?1 AND recipient=?2 AND agent=?3",params![sqlint(receipt.message_sequence)?,receipt.recipient.to_string(),receipt.agent.as_deref().unwrap_or(""),serde_json::to_value(receipt.evidence)?.as_str().unwrap(),class_int(receipt.class),receipt.held,sqlint(receipt.eligible_ms)?,receipt.batch_key,receipt.attempt.map(|id|id.to_string()),serde_json::to_vec(receipt)?])?;
    Ok(())
}
// Project-owned wake outcome coalescing: attempt IDs and retry deadlines are
// journal state, not new delivery evidence. Keep every attempt, but publish an
// unchanged refusal once, including across reopen. Changes to cause, evidence,
// policy, signature, or native result still publish their real transition.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
fn wake_receipt_event(
    tx: &rusqlite::Transaction<'_>,
    receipt: &Receipt,
    outcome: &WakeOutcome,
    now: u64,
) -> Result<()> {
    let mut projection = receipt.clone();
    projection.attempt = None;
    projection.eligible_ms = 0;
    let data = serde_json::to_vec(&(projection, outcome))?;
    let changed = tx.execute(
        "INSERT INTO msg_wake_receipt_state VALUES(?1,?2,?3,?4) \
         ON CONFLICT(message,recipient,agent) DO UPDATE SET data=excluded.data \
         WHERE data!=excluded.data",
        params![
            sqlint(receipt.message_sequence)?,
            receipt.recipient.to_string(),
            receipt.agent.as_deref().unwrap_or(""),
            data
        ],
    )?;
    if changed != 0 {
        receipt_event(tx, receipt, now)?;
    }
    Ok(())
}
fn receipt_event(tx: &rusqlite::Transaction<'_>, receipt: &Receipt, now: u64) -> Result<()> {
    let event = ReceiptEvent {
        sequence: 0,
        at_ms: now,
        evidence: receipt.evidence,
        note: receipt.note.clone(),
        signature: receipt.signature,
        signature_reason: receipt.signature_reason.clone(),
    };
    tx.execute(
        "INSERT INTO msg_receipts(message,recipient,agent,data) VALUES(?1,?2,?3,?4)",
        params![
            sqlint(receipt.message_sequence)?,
            receipt.recipient.to_string(),
            receipt.agent.as_deref().unwrap_or(""),
            serde_json::to_vec(&event)?
        ],
    )?;
    let mut event = event;
    event.sequence = tx.last_insert_rowid() as u64;
    tx.execute(
        "UPDATE msg_receipts SET data=?2 WHERE seq=?1",
        params![sqlint(event.sequence)?, serde_json::to_vec(&event)?],
    )?;
    tree::queue_event(
        tx,
        &Draft::new(
            match receipt.recipient {
                Recipient::Seat(seat) => format!("seat/{seat}/receipt"),
                Recipient::Operator(_) | Recipient::OperatorLocal(_) => {
                    "operator/inbox/receipt".into()
                }
                // A plugin is never routed a delivery; kept for exhaustiveness.
                Recipient::Plugin(id) => format!("messages/plugin/{id}/receipt"),
            },
            "messaging",
            serde_json::to_value(receipt)?,
        ),
    )?;
    if receipt.sender == Ulid::nil() && matches!(receipt.recipient, Recipient::Seat(_)) {
        tree::queue_event(
            tx,
            &Draft::new(
                "operator/inbox/receipt",
                "messaging",
                serde_json::to_value(receipt)?,
            ),
        )?;
    }
    Ok(())
}
fn publication(tx: &rusqlite::Transaction<'_>, message: &StoredMessage) -> Result<()> {
    let payload = match &message.content {
        StoredContent::Signed { envelope, .. } => serde_json::to_value(envelope)?,
        StoredContent::Pending { intent } => {
            serde_json::json!({"id":intent.id,"signature":"pending","intent":intent})
        }
    };
    publication_payload(tx, message, message.view().id, payload)
}
fn publication_payload(
    tx: &rusqlite::Transaction<'_>,
    message: &StoredMessage,
    event: Ulid,
    payload: serde_json::Value,
) -> Result<()> {
    let envelope = message.view();
    let mut draft = Draft::new(
        format!(
            "{}/message",
            envelope
                .context
                .trim_end_matches("/**")
                .trim_end_matches("/*")
        ),
        "messaging",
        payload.clone(),
    );
    draft.id = event;
    draft.seat = (envelope.seat != Ulid::nil()).then_some(envelope.seat);
    draft.generation = (envelope.process_generation > 0).then_some(envelope.process_generation);
    tree::queue_event(tx, &draft)?;
    let operator: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM msg_deliveries d JOIN msg_messages m ON m.seq=d.message WHERE m.id=?1 AND (d.recipient LIKE 'operator:%' OR d.recipient LIKE 'operator-local:%'))",
        [envelope.id.to_string()],
        |row| row.get(0),
    )?;
    if operator && envelope.context != "operator/inbox" {
        let mut mirror = Draft::new("operator/inbox/message", "messaging", payload);
        mirror.seat = (envelope.seat != Ulid::nil()).then_some(envelope.seat);
        mirror.generation =
            (envelope.process_generation > 0).then_some(envelope.process_generation);
        tree::queue_event(tx, &mirror)?;
    }
    Ok(())
}
