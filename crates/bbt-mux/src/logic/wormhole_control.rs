// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
// License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
//! One writer per supervisor attachment. Only the logic worker admits effects.
use super::*;
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Owner {
    Native,
    Remote(String, String),
}

pub(super) struct Writer {
    revision: Ulid,
    owner: Option<Owner>,
    pending: Option<oneshot::Receiver<()>>,
    interrupts: BTreeSet<Ulid>,
    lost: bool,
}

impl Default for Writer {
    fn default() -> Self {
        Self {
            revision: Ulid::new(),
            owner: None,
            pending: None,
            interrupts: BTreeSet::new(),
            lost: false,
        }
    }
}

impl Writer {
    fn rotate(&mut self, owner: Option<Owner>) {
        self.owner = owner;
        self.revision = Ulid::new();
    }

    fn disconnect(&mut self, who: &Owner) {
        if self.owner.as_ref() == Some(who) {
            self.rotate(None);
        }
    }

    // Busy describes the new request only. The earlier write can still be unknown.
    fn ready(&mut self) -> Result<()> {
        let busy = |message: &str| -> crate::store::Error {
            Box::new(crate::Failure {
                code: crate::FailureCode::Busy,
                message: message.into(),
            })
        };
        if let Some(rx) = &mut self.pending {
            match rx.try_recv() {
                Ok(()) => self.pending = None,
                Err(oneshot::error::TryRecvError::Empty) => return Err(busy("writer pending")),
                Err(oneshot::error::TryRecvError::Closed) => self.lose(),
            }
        }
        if self.lost {
            return Err(busy("writer unavailable until reattach"));
        }
        Ok(())
    }

    pub(super) fn lose(&mut self) {
        self.lost = true;
        self.pending = None;
        self.rotate(None);
    }

    fn check(&mut self, who: &Owner, revision: Ulid, take: bool) -> Result<()> {
        self.ready()?;
        if revision != self.revision || (!take && self.owner.as_ref() != Some(who)) {
            return Err(invalid(format!(
                "stale or foreign control revision; current {}",
                self.revision
            )));
        }
        if !self.interrupts.is_empty() {
            return Err(invalid("interrupt pending"));
        }
        Ok(())
    }

    pub(super) fn native(&mut self, input: bool) -> Result<()> {
        self.ready()?;
        match self.owner {
            Some(Owner::Remote(..)) => return Err(invalid("terminal controlled remotely")),
            None if input => self.rotate(Some(Owner::Native)),
            _ => {}
        }
        Ok(())
    }

    pub(super) fn start_interrupt(&mut self, id: Ulid) -> Result<()> {
        self.native(true)?;
        self.interrupts.insert(id);
        Ok(())
    }

    pub(super) fn finish_interrupt(&mut self, id: Ulid) {
        self.interrupts.remove(&id);
    }

    // Dropping the sender without a terminal receipt fences this attachment.
    // Never sleep on the worker or hold the supervisor link between requests.
    pub(super) fn send(
        &mut self,
        handle: &tokio::runtime::Handle,
        connections: &mut Connections,
        host: &HostId,
        action: Action,
    ) -> Result<crate::InputReceipt> {
        self.ready()?;
        let (Action::Input {
            attachment,
            input_id,
            ..
        }
        | Action::GuardedInput {
            attachment,
            input_id,
            ..
        }) = &action
        else {
            return Err(invalid("expected PTY input"));
        };
        let (seat, generation, input_id) = (attachment.seat, attachment.generation, *input_id);
        let receipt = match connections.request(host, action) {
            Ok(Reply::Input { receipt }) if receipt.input_id == input_id => receipt,
            Err(e) if refused(&e) => return Err(e),
            other => {
                self.lose();
                return Err(other
                    .err()
                    .unwrap_or_else(|| invalid("input receipt mismatch")));
            }
        };
        if receipt.state != crate::InputState::Pending {
            return Ok(receipt);
        }
        let link = connections.link(host)?;
        let (tx, rx) = oneshot::channel();
        self.pending = Some(rx);
        handle.spawn(async move {
            while !tx.is_closed() {
                tokio::time::sleep(Duration::from_millis(20)).await;
                let connection = link.clone();
                let reply = tokio::task::spawn_blocking(move || {
                    retry_capture(|| {
                        connection
                            .lock()
                            .map_err(|_| invalid("supervisor link owner stopped"))?
                            .request(Action::InputStatus {
                                seat,
                                generation,
                                input_id,
                            })
                    })
                })
                .await;
                let receipt = match reply {
                    Ok(Ok(Reply::Input { receipt })) => receipt,
                    // A full retry window of unsent reads still says nothing about the write.
                    Ok(Err(error)) if is_capture_busy(&error) => continue,
                    _ => return,
                };
                if receipt.input_id != input_id {
                    return;
                }
                if receipt.state != crate::InputState::Pending {
                    let _ = tx.send(());
                    return;
                }
            }
        });
        Ok(receipt)
    }
}

pub(super) fn refused(e: &crate::store::Error) -> bool {
    use crate::FailureCode::*;
    e.downcast_ref::<crate::Failure>()
        .is_some_and(|f| matches!(f.code, Busy | Invalid | Limit | InputConflict))
}

impl LogicClient {
    pub(crate) async fn wormhole_control(
        &self,
        principal: String,
        attachment: String,
        request: Value,
    ) -> std::result::Result<Value, String> {
        if principal.is_empty() || attachment.is_empty() {
            return Err("missing control identity".into());
        }
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Command::Wormhole(
                Owner::Remote(principal, attachment),
                request,
                tx,
            ))
            .await
            .map_err(|_| "logic stopped")?;
        rx.await
            .map_err(|_| "control outcome unknown")?
            .map_err(|e| e.to_string())
    }
}

fn id(request: &Value, field: &str) -> Result<Ulid> {
    let value: Ulid = serde_json::from_value(request[field].clone())?;
    if value == Ulid::nil() {
        return Err(invalid(format!("nil {field}")));
    }
    Ok(value)
}

impl Worker {
    pub(super) fn writer(&mut self, seat: Ulid, generation: u64) -> Result<&mut Writer> {
        self.check_gui_generation(seat, generation)?;
        if self
            .attachments
            .get(&seat)
            .is_none_or(|a| a.generation != generation)
            || self
                .views
                .get(&seat)
                .is_none_or(|v| v.generation != generation)
        {
            return Err(invalid("stale or missing attachment"));
        }
        Ok(self.writers.entry(seat).or_default())
    }

    pub(super) fn wormhole(&mut self, who: Owner, request: Value) -> Result<Value> {
        let Owner::Remote(principal, _) = &who else {
            return Err(invalid("missing remote identity"));
        };
        let method = request["method"]
            .as_str()
            .ok_or_else(|| invalid("missing method"))?;
        if method == "disconnect" {
            for writer in self.writers.values_mut() {
                writer.disconnect(&who);
            }
            return Ok(json!({}));
        }
        if method == "status" {
            let op = id(&request, "op_id")?;
            return self.writer_status(principal, op, None);
        }
        let seat = id(&request, "seat")?;
        let generation = request["generation"]
            .as_u64()
            .ok_or_else(|| invalid("missing generation"))?;
        let writer = self.writer(seat, generation)?;
        if method == "control" {
            let ready = writer.ready().is_ok() && writer.interrupts.is_empty();
            return Ok(
                json!({"revision": writer.revision, "held":writer.owner.as_ref()==Some(&who),"ready":ready}),
            );
        }
        let view = &self.views[&seat];
        if view.info.exited.is_some()
            || view.adapter.record.kind == "unknown"
            || view.rich_socket.is_some()
            || view.adapter.record.kind == "bboxy450-harness"
        {
            return Err(invalid("control requires a live PTY"));
        }
        let revision = id(&request, "revision")?;
        let writer = self.writers.get_mut(&seat).unwrap();
        writer.check(&who, revision, method == "take")?;
        match method {
            "take" | "release" => {
                writer.rotate((method == "take").then_some(who));
                Ok(json!({"revision":writer.revision}))
            }
            "input" | "resize" => {
                let op = id(&request, "op_id")?;
                #[derive(Serialize)]
                enum Effect {
                    Input(Vec<u8>),
                    Resize(u16, u16),
                }
                let effect = if method == "input" {
                    let bytes: Vec<u8> = serde_json::from_value(request["bytes"].clone())?;
                    if bytes.is_empty() || bytes.len() > 65536 {
                        return Err(invalid("invalid input length"));
                    }
                    Effect::Input(bytes)
                } else {
                    let cols: u16 = serde_json::from_value(request["cols"].clone())?;
                    let rows: u16 = serde_json::from_value(request["rows"].clone())?;
                    check_size(cols as usize, rows as usize)?;
                    Effect::Resize(cols, rows)
                };
                let digest = crate::store::digest(&serde_json::to_vec(&(
                    seat, generation, revision, &effect,
                ))?);
                let key = format!("wormhole/{op}");
                if self.writer_log.get(&key)?.is_some() {
                    return self.writer_status(principal, op, Some(&digest));
                }
                // Reserve before dispatch. A lost reply never turns into a second write.
                let mut entry = json!({"principal":principal,"digest":digest,"seat":seat,"generation":generation,
                    "method":method,"result":{"op_id":op,"status":"unknown"}});
                self.writer_log.put(&key, &serde_json::to_vec(&entry)?)?;
                let result = match effect {
                    Effect::Input(bytes) => self
                        .dispatch_input(seat, op, bytes)
                        .map(|receipt| input_result(&receipt)),
                    Effect::Resize(cols, rows) => self
                        .dispatch_resize(seat, cols, rows)
                        .map(|_| json!({"op_id":op,"status":"applied"})),
                };
                entry["result"] = match result {
                    Ok(value) => value,
                    Err(e) if refused(&e) => {
                        json!({"op_id":op,"status":"refused","error":e.to_string()})
                    }
                    Err(e) => return Err(e),
                };
                self.writer_log.put(&key, &serde_json::to_vec(&entry)?)?;
                Ok(entry["result"].take())
            }
            _ => Err(invalid("unsupported control method")),
        }
    }

    fn writer_status(&mut self, principal: &str, op: Ulid, digest: Option<&str>) -> Result<Value> {
        let key = format!("wormhole/{op}");
        let Some(data) = self.writer_log.get(&key)? else {
            return Ok(json!({"op_id":op,"status":"unknown"}));
        };
        let mut entry: Value = serde_json::from_slice(&data)?;
        if entry["principal"] != principal || digest.is_some_and(|d| entry["digest"] != d) {
            return Err(invalid("operation identity or payload conflict"));
        }
        if entry["method"] == "input"
            && matches!(
                entry["result"]["status"].as_str(),
                Some("Pending" | "unknown")
            )
        {
            let seat = id(&entry, "seat")?;
            let generation = serde_json::from_value(entry["generation"].clone())?;
            if let Ok(Reply::Input { receipt }) = self.request_for_seat(
                seat,
                Action::InputStatus {
                    seat,
                    generation,
                    input_id: op,
                },
            ) && receipt.input_id == op
            {
                entry["result"] = input_result(&receipt);
                self.writer_log.put(&key, &serde_json::to_vec(&entry)?)?;
            } else {
                return Ok(json!({"op_id":op,"status":"unknown"}));
            }
        }
        Ok(entry["result"].take())
    }
}

fn input_result(receipt: &crate::InputReceipt) -> Value {
    json!({"op_id":receipt.input_id,"status":receipt.state,"receipt":receipt})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_and_remote_writers_exclude_stale_attachments_and_aba() {
        let mut w = Writer::default();
        let free = w.revision;
        w.native(false).unwrap();
        assert_eq!(w.revision, free);
        w.native(true).unwrap();
        assert_ne!(w.revision, free);
        let a = Owner::Remote("A".into(), "one".into());
        let b = Owner::Remote("B".into(), "two".into());
        assert!(w.check(&a, free, true).is_err());
        let interrupt = Ulid::new();
        w.start_interrupt(interrupt).unwrap();
        assert!(w.check(&a, w.revision, true).is_err());
        w.finish_interrupt(interrupt);
        w.check(&a, w.revision, true).unwrap();
        w.rotate(Some(a.clone()));
        let first = w.revision;
        assert!(w.native(true).is_err());
        assert!(w.native(false).is_err());
        assert!(w.start_interrupt(Ulid::new()).is_err());
        assert!(w.check(&b, first, false).is_err());
        w.check(&b, first, true).unwrap();
        w.rotate(Some(b.clone()));
        assert!(w.check(&a, first, true).is_err());
        let again = Owner::Remote("A".into(), "three".into());
        w.check(&again, w.revision, true).unwrap();
        w.rotate(Some(again.clone()));
        let current = w.revision;
        assert!(w.check(&again, first, false).is_err());
        assert!(w.check(&a, current, false).is_err());
        w.disconnect(&a);
        w.check(&again, current, false).unwrap();
        w.disconnect(&again);
        assert_ne!(current, w.revision);
        w.native(true).unwrap();
    }

    struct Pending {
        terminal: crate::InputState,
        admitted: Option<Ulid>,
        busy_reads: usize,
    }
    impl Pending {
        fn new(terminal: crate::InputState) -> Self {
            Self {
                terminal,
                admitted: None,
                busy_reads: if terminal == crate::InputState::PtyWritten {
                    1
                } else {
                    6
                },
            }
        }
    }
    impl SupervisorConnection for Pending {
        fn request(&mut self, action: Action) -> Result<Reply> {
            let (input_id, state) = match action {
                Action::Input { input_id, .. } => {
                    assert!(self.admitted.replace(input_id).is_none(), "input replay");
                    (input_id, crate::InputState::Pending)
                }
                Action::InputStatus { input_id, .. } => {
                    assert_eq!(Some(input_id), self.admitted);
                    if self.busy_reads > 0 {
                        self.busy_reads -= 1;
                        return Err(Box::new(crate::Failure {
                            code: crate::FailureCode::Busy,
                            message: "status not sent".into(),
                        }));
                    }
                    (input_id, self.terminal)
                }
                _ => panic!("unexpected request"),
            };
            Ok(Reply::Input {
                receipt: crate::InputReceipt {
                    input_id,
                    state,
                    bytes_written: usize::from(state == crate::InputState::PtyWritten),
                    bytes_total: 1,
                },
            })
        }
        fn receive(&mut self, _: Duration) -> Result<Option<Event>> {
            Ok(None)
        }
    }

    #[test]
    fn busy_retries_only_status_and_fences_one_seat_until_either_terminal_receipt() {
        use crate::InputState::{PartialUnknown, PtyWritten};
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        for state in [PartialUnknown, PtyWritten] {
            let mut w = Writer::default();
            let mut connections =
                Connections::open(vec![Box::new(LocalProvider::new(Pending::new(state)))]).unwrap();
            let a = Owner::Remote("A".into(), "one".into());
            w.send(
                rt.handle(),
                &mut connections,
                &HostId::Local,
                Action::Input {
                    attachment: Attachment {
                        seat: Ulid::new(),
                        generation: 1,
                        writer_lease: Ulid::new(),
                    },
                    input_id: Ulid::new(),
                    bytes: vec![3],
                },
            )
            .unwrap();
            assert!(w.check(&a, w.revision, true).is_err());
            assert!(w.native(true).is_err());
            Writer::default().native(true).unwrap();
            rt.block_on(async {
                tokio::time::timeout(Duration::from_secs(2), async {
                    while w.ready().is_err() {
                        assert!(!w.lost, "transient Busy lost the writer");
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                })
                .await
                .unwrap();
            });
            w.check(&a, w.revision, true).unwrap();
        }
    }

    #[test]
    fn guarded_input_before_dispatch_is_retryable_while_pending_or_lost() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        // The fixture panics if a GuardedInput reaches the supervisor.
        let mut connections = Connections::open(vec![Box::new(LocalProvider::new(Pending::new(
            crate::InputState::PtyWritten,
        )))])
        .unwrap();
        let mut w = Writer::default();
        let (tx, rx) = oneshot::channel();
        w.pending = Some(rx);
        let mut attempt = |writer: &mut Writer| {
            let error = writer
                .send(
                    rt.handle(),
                    &mut connections,
                    &HostId::Local,
                    Action::GuardedInput {
                        attachment: Attachment {
                            seat: Ulid::new(),
                            generation: 1,
                            writer_lease: Ulid::new(),
                        },
                        input_id: Ulid::new(),
                        bytes: vec![13],
                        expected: crate::protocol::InputContext {
                            epoch: 0,
                            last_input_ms: 0,
                            sequence: 0,
                            draft: false,
                            foreground_pid: None,
                            canonical: true,
                            echo: true,
                            settled: true,
                        },
                    },
                )
                .unwrap_err();
            assert!(is_capture_busy(&error));
        };
        attempt(&mut w);
        assert!(!w.lost);
        drop(tx);
        attempt(&mut w);
        assert!(w.lost);
        assert!(w.native(true).is_err());
    }

    #[test]
    fn lost_status_cannot_be_mistaken_for_completion() {
        let mut w = Writer::default();
        let old = w.revision;
        let (tx, rx) = oneshot::channel();
        w.pending = Some(rx);
        drop(tx);
        assert!(w.native(true).is_err());
        assert_ne!(w.revision, old);
        assert!(w.native(false).is_err());
    }
}
