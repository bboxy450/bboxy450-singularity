// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Live connections to every enabled, checked plugin of one knowledge root.
//!
//! A connection belongs to one (candidate, sha256, activation generation).
//! Every call rereads that authority before dispatch and again before its
//! result is returned; a changed authority closes the connection, so no
//! result is delivered from a connection whose generation is no longer
//! current. Disable, re-trust and re-check all advance the generation.
//! Modelled by `PluginConnection` in verification/contracts.toml.
//!
//! Hooks (`hooks.rs`) use a second connection per plugin, so a slow seat
//! call never delays a hook and a hook never takes a call's slot.
use super::*;
#[path = "hooks.rs"]
mod hooks;
#[path = "host_api.rs"]
mod host_api;
use super::measure::Trace;
use crate::knowledge::data_source as d;
use crate::plugins::client::Shared;
use bbt_plugin::policy::RoleClass;
pub use hooks::{HOOK_QUEUE, HookEvent, HookOutcome, Verdict};
pub use host_api::{MessageSender, RecordReader};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Instant;
use tokio::{runtime::Handle, sync::Semaphore};

/// Parallel requests on one connection whose descriptor declares
/// `concurrent: true`. Other connections admit one request at a time.
pub const MAX_CONCURRENT_CALLS: usize = 4;

fn error(code: &str, message: impl Into<String>) -> d::CommandError {
    d::CommandError::new(code, message)
}
fn refused(reason: Refusal) -> d::CommandError {
    error(&reason.code, reason.message)
}
fn validate(schema: &Value, value: &Value, code: &str) -> d::Result<()> {
    jsonschema::validator_for(schema)
        .map_err(|reason| error("invalid_json_schema", reason.to_string()))?
        .validate(value)
        .map_err(|reason| error(code, reason.to_string()))
}

/// Request fields only the host supplies. A seat call that sets one is
/// refused, and a contract method whose request requires one stays with the
/// host (data_source write, the signed task_system transitions, repo_graph
/// describe).
pub const HOST_OWNED: &[&str] = &[
    "root",
    "signed_record",
    "author",
    "signer",
    "device",
    "account",
];
/// Contract methods that only read; every other seat tool is an effect.
const READS: &[&str] = &[
    "resolve",
    "fetch",
    "search",
    "list",
    "links",
    "graph",
    "status",
    "describe",
    "changes_since",
];

/// The role class a seat needs for a contract method, or `None` when the
/// method is never a seat tool: host-only contracts (event_sink),
/// data_source write/commit (the host owns signing) and any method whose
/// request requires a [`HOST_OWNED`] field.
pub fn seat_role(contract: Contract, method: &str) -> Option<RoleClass> {
    let role = contract.role(method).ok()?;
    if role == RoleClass::HostOnly
        || contract == Contract::DataSource && matches!(method, "write" | "commit")
    {
        return None;
    }
    let request = contract.method_schema(method, false)?;
    let body = request["$ref"]
        .as_str()
        .and_then(|reference| reference.strip_prefix("#/$defs/"))
        .map_or(&request, |name| &request["$defs"][name]);
    let host_field = body["required"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|field| field.as_str().is_some_and(|f| HOST_OWNED.contains(&f)));
    (!host_field).then_some(role)
}

#[derive(Debug, Clone)]
enum Target {
    Method(Contract, String),
    Declared(String),
}

/// One plugin-provided seat tool (rules in `mcp/plugin_tools.rs`).
#[derive(Debug, Clone)]
pub struct SeatTool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub output_schema: Value,
    /// Oracle-class seats only.
    pub oracle: bool,
    /// A journaled read; otherwise an effect admitted once per op_id.
    pub read: bool,
    /// The plugin's object in Python (`plugins.<object>`): its provider name.
    pub object: String,
    /// The method on that object.
    pub method: String,
    candidate: String,
    target: Target,
}

fn seat_tools(entry: &Entry, record: &TrustRecord) -> Vec<SeatTool> {
    let (Some(name), Some(shape)) = (&entry.candidate.name, &record.shape) else {
        return Vec::new();
    };
    let candidate = &entry.candidate.id;
    let mut tools = Vec::new();
    for system in &shape.systems {
        let Ok(contract) = Contract::named(&system.contract) else {
            continue;
        };
        for command in &system.commands {
            let (Some(role), Ok(seat)) = (
                seat_role(contract, &command.name),
                name.tool(contract, &command.name),
            ) else {
                continue;
            };
            // Which identifiers a data_source method accepts (review 5004 finding 4).
            let identifiers = if contract == Contract::DataSource {
                " resolve takes a locator: a slug, a path ending .md, #N, the id (bboxy ULID) or the external_id (the provider's native ID); the other methods take the ref resolve returns. In every result id is the bboxy ULID, external_id the native ID and slug the path without .md."
            } else {
                ""
            };
            tools.push(SeatTool {
                name: seat,
                description: format!(
                    "{} {} from the {} plugin.{identifiers}",
                    contract.name(),
                    command.name,
                    name.provider
                ),
                input_schema: command.args.clone(),
                output_schema: command.result.clone(),
                oracle: role == RoleClass::Oracle,
                read: READS.contains(&command.name.as_str()),
                object: name.provider.to_string(),
                method: format!("{}_{}", contract.name(), command.name),
                candidate: candidate.clone(),
                target: Target::Method(contract, command.name.clone()),
            });
        }
    }
    for tool in &shape.tools {
        let Ok(seat) = tool.seat_name(name) else {
            continue;
        };
        tools.push(SeatTool {
            name: seat,
            description: tool.description.clone(),
            input_schema: tool.input_schema.clone(),
            output_schema: tool.output_schema.clone(),
            oracle: tool.role == RoleClass::Oracle,
            read: false,
            object: name.provider.to_string(),
            method: tool.name.clone(),
            candidate: candidate.clone(),
            target: Target::Declared(tool.name.clone()),
        });
    }
    tools
}

/// The authority a connection was opened under.
#[derive(Clone, PartialEq)]
struct Authority {
    activation: Activation,
    record: TrustRecord,
}

/// A wrap result retains the authority that produced it until the launch owner
/// checks its captured root and this activation immediately before spawning.
pub struct TransportPlan {
    pub argv: Vec<String>,
    candidate: String,
    authority: Authority,
}

/// Each plugin has up to one connection per lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Lane {
    /// Seat tools and contract calls; a busy connection refuses.
    Calls,
    /// Hook deliveries; one at a time, each waiting within its own budget.
    Hooks,
}

// Validators belong to one connection generation. Never cache a verdict, a
// grant or a payload. Contention and a full cache take the ordinary compile path.
#[derive(Default)]
struct Validators(StdMutex<Vec<(Value, Arc<jsonschema::Validator>)>>);

impl Validators {
    const LIMIT: usize = 16;

    fn get(&self, schema: &Value) -> d::Result<Arc<jsonschema::Validator>> {
        if let Ok(entries) = self.0.try_lock()
            && let Some((_, compiled)) = entries.iter().find(|(key, _)| key == schema)
        {
            return Ok(compiled.clone());
        }
        let compiled = Arc::new(jsonschema::validator_for(schema)
            .map_err(|reason| error("invalid_json_schema", reason.to_string()))?);
        if let Ok(mut entries) = self.0.try_lock()
            && entries.len() < Self::LIMIT
            && !entries.iter().any(|(key, _)| key == schema)
        {
            entries.push((schema.clone(), compiled.clone()));
        }
        Ok(compiled)
    }

    fn validate(&self, schema: &Value, value: &Value, code: &str) -> d::Result<()> {
        self.get(schema)?.validate(value).map_err(|reason| error(code, reason.to_string()))
    }
}

struct Connection {
    validators: Validators,
    candidate: String,
    lane: Lane,
    authority: Authority,
    copy: PathBuf,
    directory: PathBuf,
    slots: Arc<Semaphore>,
    shared: tokio::sync::Mutex<Option<Arc<Shared>>>,
}

impl Connection {
    fn shape(&self) -> &bbt_plugin::shape::Shape {
        self.authority
            .record
            .shape
            .as_ref()
            .expect("an enabled plugin has a cached shape")
    }
    /// Spawn and initialize on first use; later callers reuse the live process.
    async fn open(&self, host: &Arc<Inner>, deadline: Instant) -> d::Result<Arc<Shared>> {
        let mut slot = tokio::time::timeout_at(deadline.into(), self.shared.lock())
            .await
            .map_err(|_| error("deadline_exceeded", "plugin connection is still starting"))?;
        if let Some(shared) = slot.as_ref().filter(|shared| shared.alive()) {
            return Ok(shared.clone());
        }
        if let Some(stale) = slot.take() {
            stale.shutdown().await;
        }
        let limit = host
            .config
            .timeout
            .min(deadline.saturating_duration_since(Instant::now()));
        if limit.is_zero() {
            return Err(error(
                "deadline_exceeded",
                "Operation deadline exhausted before initialization",
            ));
        }
        let mut client = Client::spawn_with_home(
            self.copy.clone(),
            &self.directory,
            false,
            limit,
            host.registry.private_home.as_deref(),
            None,
        )
        .map_err(refused)?;
        client.configure_deadlines(limit);
        let shape = self.shape();
        if let Err(reason) = client
            .initialize_shared(shape, &host.root, "bboxy450-term", shape.concurrent)
            .await
        {
            client.shutdown().await;
            return Err(refused(reason));
        }
        client.configure_deadlines(host.config.timeout);
        let handler = host_api::handler(
            Arc::downgrade(host),
            self.candidate.clone(),
            self.authority.clone(),
        );
        let shared = Arc::new(client.into_shared(Some(handler)));
        *slot = Some(shared.clone());
        Ok(shared)
    }
    async fn close(&self) {
        if let Some(shared) = self.shared.lock().await.take() {
            shared.shutdown().await;
        }
    }
}

#[derive(Default)]
struct Held {
    connections: BTreeMap<(String, Lane), Arc<Connection>>,
    closed: bool,
}

struct Inner {
    registry: Registry,
    root: PathBuf,
    handle: Handle,
    config: ProviderConfig,
    state: StdMutex<Held>,
    /// Seat tools of the enabled, checked plugins, as of the last refresh.
    tools: StdMutex<Arc<Vec<SeatTool>>>,
    /// Hook subscriptions, delivery queue and outcomes.
    hooks: hooks::Hooks,
    /// The root's records, read for the host API.
    records: StdMutex<Option<RecordReader>>,
    /// Posts host-signed plugin messages, for the host API.
    messages: StdMutex<Option<MessageSender>>,
}

/// One per knowledge root, owned by its workspace. Cloning shares it.
#[derive(Clone)]
pub struct PluginHost(Arc<Inner>);

impl PluginHost {
    /// `handle` must be a multi-threaded runtime; calls block on it from IO threads.
    pub fn new(
        registry: Registry,
        root: &Path,
        handle: Handle,
        config: ProviderConfig,
    ) -> Result<Self, Refusal> {
        let root = root
            .canonicalize()
            .map_err(|e| failure("knowledge_root_unavailable", e))?;
        if !root.is_dir() || root.to_str().is_none() {
            return Err(failure(
                "invalid_knowledge_root",
                "root must be a UTF-8 directory",
            ));
        }
        if config.timeout.is_zero() {
            return Err(failure(
                "invalid_provider_config",
                "host deadline must be positive",
            ));
        }
        let (hooks, queue) = hooks::Hooks::new();
        let host = Self(Arc::new(Inner {
            registry,
            root,
            handle,
            config,
            state: StdMutex::default(),
            tools: StdMutex::default(),
            hooks,
            records: StdMutex::default(),
            messages: StdMutex::default(),
        }));
        host.start_hook_worker(queue);
        host.reconcile();
        Ok(host)
    }

    /// The seat tools as of the workspace mount or the last plugin control
    /// mutation. A call rechecks the plugin's current authority.
    pub fn seat_tools(&self) -> Arc<Vec<SeatTool>> {
        self.0
            .tools
            .lock()
            .map(|tools| tools.clone())
            .unwrap_or_default()
    }

    /// Call one seat tool from [`PluginHost::seat_tools`].
    pub fn call_seat_tool(
        &self,
        tool: &SeatTool,
        args: Value,
        deadline: Instant,
    ) -> d::Result<Value> {
        if let Some(field) = HOST_OWNED.iter().find(|field| args.get(**field).is_some()) {
            return Err(error(
                "host_field_in_arguments",
                format!("{field} belongs to the host, never to a seat"),
            ));
        }
        let name = match &tool.target {
            Target::Method(contract, method) => {
                return self.call(&tool.candidate, *contract, method, args, deadline);
            }
            Target::Declared(name) => name,
        };
        bbt_rt::assert_not_ui_thread();
        let connection = self.connection(&tool.candidate, Lane::Calls)?;
        let declared = connection
            .shape()
            .tools
            .iter()
            .find(|declared| {
                &declared.name == name && (declared.role == RoleClass::Oracle) == tool.oracle
            })
            .cloned()
            .ok_or_else(|| {
                error(
                    "unknown_tool",
                    "the trusted descriptor no longer declares this tool",
                )
            })?;
        self.dispatch(
            &tool.candidate,
            &connection,
            &declared.wire_name(),
            None,
            args,
            &[(&declared.input_schema, "invalid_request")],
            &[(&declared.output_schema, "invalid_provider_result")],
            declared.timeout_ms,
            deadline,
        )
    }

    /// Current authority of an enabled plugin whose check matches its pin.
    fn checked_authority(&self, candidate: &str) -> d::Result<Authority> {
        let registry = &self.0.registry;
        let entry = registry.entry(candidate).map_err(refused)?;
        let (activation, record) = registry.authority(&entry).map_err(refused)?;
        if entry.state() != State::Enabled {
            return Err(error("plugin_disabled", "explicit enable is required"));
        }
        if !entry
            .conformance
            .as_ref()
            .is_some_and(|result| result.ok && result.sha256 == activation.sha256)
        {
            return Err(error(
                "provider_unchecked",
                "run ctl plugin check before calling this plugin",
            ));
        }
        Ok(Authority {
            activation: activation.clone(),
            record: record.clone(),
        })
    }

    // A live connection predicts which copy to hash while discovery checks the
    // source. Only the fresh record can authorize a call. Never cache a digest.
    fn authorize(&self, candidate: &str, hint: Option<&Authority>) -> d::Result<(Authority, PathBuf)> {
        let verify = |a: &Authority| self.0.registry.verify_copy(&a.record).map_err(refused);
        std::thread::scope(|scope| {
            let pending = hint.and_then(|old| {
                std::thread::Builder::new().spawn_scoped(scope, move || verify(old)).ok()
            });
            let fresh = self.checked_authority(candidate);
            let checked = pending.map(|job| job.join());
            let current = fresh?;
            let path = match checked {
                Some(Ok(result)) if hint == Some(&current) => result?,
                Some(Err(_)) => return Err(error("host_unavailable", "plugin verification failed")),
                _ => verify(&current)?,
            };
            Ok((current, path))
        })
    }

    /// The live connection on `lane` for the current authority, replacing a stale one.
    fn connection(&self, candidate: &str, lane: Lane) -> d::Result<Arc<Connection>> {
        let key = (candidate.to_owned(), lane);
        let live = self.0.state.lock().ok().and_then(|s| s.connections.get(&key).cloned());
        let (authority, copy) = self.authorize(candidate, live.as_ref().map(|c| &c.authority))?;
        let mut state = self
            .0
            .state
            .lock()
            .map_err(|_| error("host_unavailable", "plugin host state"))?;
        if state.closed {
            return Err(error(
                "provider_closed",
                "this root's plugin host is closed",
            ));
        }
        if let Some(current) = state.connections.get(&key)
            && current.authority == authority
        {
            return Ok(current.clone());
        }
        if let Some(old) = state.connections.remove(&key) {
            self.retire(old);
        }
        let parent = Path::new(&authority.record.data_dir).join("roots");
        private_dir(&parent).map_err(refused)?;
        let directory = parent.join(format!(
            "{:x}",
            Sha256::digest(self.0.root.as_os_str().as_encoded_bytes())
        ));
        private_dir(&directory).map_err(refused)?;
        let shape = authority
            .record
            .shape
            .as_ref()
            .ok_or_else(|| error("shape_not_cached", "inspect the plugin first"))?;
        let slots = if shape.concurrent && lane == Lane::Calls {
            MAX_CONCURRENT_CALLS
        } else {
            1
        };
        let connection = Arc::new(Connection {
            validators: Validators::default(),
            candidate: candidate.to_owned(),
            lane,
            authority,
            copy,
            directory,
            slots: Arc::new(Semaphore::new(slots)),
            shared: tokio::sync::Mutex::new(None),
        });
        state.connections.insert(key, connection.clone());
        Ok(connection)
    }

    fn retire(&self, connection: Arc<Connection>) {
        drop(self.0.handle.spawn(async move { connection.close().await }));
    }

    /// Remove `connection` if it is still the one held for `candidate`.
    fn drop_connection(&self, candidate: &str, connection: &Arc<Connection>) {
        let key = (candidate.to_owned(), connection.lane);
        let removed = self.0.state.lock().ok().and_then(|mut state| {
            state
                .connections
                .get(&key)
                .is_some_and(|held| Arc::ptr_eq(held, connection))
                .then(|| state.connections.remove(&key))
                .flatten()
        });
        if let Some(removed) = removed {
            self.retire(removed);
        }
    }

    /// Call one contract method. Arguments and results are checked against the
    /// contract schema and the plugin's declared command schema; the budget is
    /// the declared `timeout_ms`, cut to `deadline`.
    pub fn call(
        &self,
        candidate: &str,
        contract: Contract,
        method: &str,
        args: Value,
        deadline: Instant,
    ) -> d::Result<Value> {
        bbt_rt::assert_not_ui_thread();
        let wire = contract.wire_name(method).map_err(refused)?;
        let connection = self.connection(candidate, Lane::Calls)?;
        let command = connection
            .shape()
            .systems
            .iter()
            .find(|system| system.contract == contract.name())
            .and_then(|system| system.commands.iter().find(|c| c.name == method))
            .cloned()
            .ok_or_else(|| {
                error(
                    "unknown_method",
                    "method is absent from the trusted contract",
                )
            })?;
        let request = contract
            .method_schema(method, false)
            .ok_or_else(|| error("unknown_method", method))?;
        let result = contract
            .method_schema(method, true)
            .ok_or_else(|| error("unknown_method", method))?;
        self.dispatch(
            candidate,
            &connection,
            &wire,
            None,
            args,
            &[
                (&request, "invalid_request"),
                (&command.args, "argument_schema_mismatch"),
            ],
            &[
                (&result, "invalid_provider_result"),
                (&command.result, "result_schema_mismatch"),
            ],
            command.timeout_ms,
            deadline,
        )
    }

    /// Dispatch one call and record its host-side measurement: the whole call
    /// and its phases, and how it ended (accepted, refused by the plugin, or
    /// failed by the host with a named code).
    #[allow(clippy::too_many_arguments)] // The plugin call carries authority and a separate delivery context.
    fn dispatch(
        &self,
        candidate: &str,
        connection: &Arc<Connection>,
        wire: &str,
        hook: Option<&str>,
        args: Value,
        requests: &[(&Value, &str)],
        results: &[(&Value, &str)],
        timeout_ms: u64,
        deadline: Instant,
    ) -> d::Result<Value> {
        let mut trace = Trace::start(wire, hook.map(str::to_owned));
        let mut refused_by_plugin = false;
        let result = self.dispatch_inner(
            candidate,
            connection,
            wire,
            args,
            requests,
            results,
            timeout_ms,
            deadline,
            &mut trace,
            &mut refused_by_plugin,
        );
        let (outcome, code) = super::measure::outcome(&result, refused_by_plugin);
        trace.finish(self.0.registry.measurements(), candidate, outcome, code);
        result
    }

    #[allow(clippy::too_many_arguments)] // The plugin call carries authority and a separate delivery context.
    fn dispatch_inner(
        &self,
        candidate: &str,
        connection: &Arc<Connection>,
        wire: &str,
        args: Value,
        requests: &[(&Value, &str)],
        results: &[(&Value, &str)],
        timeout_ms: u64,
        deadline: Instant,
        trace: &mut Trace,
        plugin_refused: &mut bool,
    ) -> d::Result<Value> {
        if serde_json::to_vec(&args)
            .map_err(|e| error("invalid_request", e.to_string()))?
            .len()
            > d::MAX_PAGE_BYTES
        {
            return Err(error(
                "request_too_large",
                "plugin request exceeds the portable page limit",
            ));
        }
        for (schema, code) in requests {
            connection.validators.validate(schema, &args, code)?;
        }
        trace.mark("validate");
        let slots = connection.slots.clone();
        let _permit = match connection.lane {
            Lane::Calls => slots.try_acquire_owned().map_err(|_| {
                let mut reason = error(
                    "provider_busy",
                    "this plugin connection is serving its request limit",
                );
                reason.retry_after_ms = Some(100);
                reason
            })?,
            // A hook waits for the previous hook, never beyond its own budget.
            Lane::Hooks => self
                .0
                .handle
                .block_on(async {
                    tokio::time::timeout_at(deadline.into(), slots.acquire_owned()).await
                })
                .map_err(|_| error("deadline_exceeded", "an earlier hook held the hook lane"))?
                .map_err(|_| error("provider_closed", "the hook lane is closed"))?,
        };
        trace.mark("admit");
        // Read on this thread: the calling seat's scope, if any.
        let params = crate::plugins::attribution::tools_call(
            wire,
            args,
            &crate::plugins::attribution::current(),
        );
        // A transport failure closes the connection; a plugin refusal does not.
        let outcome: Result<Value, (d::CommandError, bool)> = self.0.handle.block_on(async {
            let shared = connection
                .open(&self.0, deadline)
                .await
                .map_err(|e| (e, true))?;
            trace.mark("connect");
            let budget = Duration::from_millis(timeout_ms)
                .min(deadline.saturating_duration_since(Instant::now()));
            if budget.is_zero() {
                return Err((
                    error(
                        "deadline_exceeded",
                        "Operation deadline exhausted before plugin dispatch",
                    ),
                    false,
                ));
            }
            let outer = shared
                .request("tools/call", params, budget)
                .await
                .map_err(|reason| (refused(reason), true))?;
            trace.mark("plugin");
            // Only a shape that declares trace was asked for spans.
            if connection.shape().trace {
                trace.plugin_spans(&outer);
            }
            let value = outer.get("structuredContent").cloned().ok_or_else(|| {
                (
                    error(
                        "invalid_provider_result",
                        "tool result has no structuredContent",
                    ),
                    true,
                )
            })?;
            if outer["isError"] == true {
                *plugin_refused = true;
                return Err((
                    serde_json::from_value::<d::CommandError>(value)
                        .map_err(|e| error("invalid_provider_result", e.to_string()))
                        .unwrap_or_else(|e| e),
                    false,
                ));
            }
            if serde_json::to_vec(&value).map_or(true, |bytes| bytes.len() > d::MAX_PAGE_BYTES) {
                return Err((
                    error(
                        "response_too_large",
                        "plugin result exceeds the portable page limit",
                    ),
                    true,
                ));
            }
            for (schema, code) in results {
                connection.validators.validate(schema, &value, code).map_err(|e| (e, true))?;
            }
            trace.mark("result");
            Ok(value)
        });
        // Recheck after the call: a result from a superseded generation is refused.
        let current = self
            .authorize(candidate, Some(&connection.authority))
            .map(|(authority, _)| authority == connection.authority);
        trace.mark("recheck");
        if !matches!(current, Ok(true)) {
            *plugin_refused = false;
        }
        match (outcome, current) {
            (Ok(value), Ok(true)) => Ok(value),
            (Err((reason, false)), Ok(true)) => Err(reason),
            (Err((reason, true)), Ok(true)) => {
                self.drop_connection(candidate, connection);
                Err(reason)
            }
            (_, Ok(false)) => {
                self.drop_connection(candidate, connection);
                Err(error(
                    "provider_changed",
                    "plugin authority changed during the call; retry against the current plugin",
                ))
            }
            (_, Err(reason)) => {
                self.drop_connection(candidate, connection);
                Err(reason)
            }
        }
    }

    /// Host-only transport resolution on an IO worker; field names/defaults
    /// come from the trusted shape, never from a plugin's returned argv.
    pub fn wrap_transport(
        &self,
        provider: &str,
        fields: &std::collections::BTreeMap<String, String>,
        command: Vec<String>,
        deadline: Instant,
    ) -> d::Result<TransportPlan> {
        let entries = self
            .0
            .registry
            .refresh()
            .map_err(|e| error(&e.code, e.message))?;
        let matching: Vec<_> = entries
            .iter()
            .filter(|e| {
                e.candidate
                    .name
                    .as_ref()
                    .is_some_and(|n| n.system == Contract::Transport && n.provider == provider)
            })
            .collect();
        let entry = match matching.as_slice() {
            [entry] if entry.state() == bbt_plugin::registry::State::Enabled => *entry,
            _ => {
                return Err(error(
                    "transport_unavailable",
                    "transport must be uniquely discovered, trusted, checked and enabled",
                ));
            }
        };
        let candidate = entry.candidate.id.clone();
        let (authority, _) = self.authorize(&candidate, None)?;
        let shape = authority.record.shape.as_ref().expect("authorized shape");
        let fields = bbt_plugin::transport::resolve_fields(&shape.spawn_fields, fields)
            .map_err(|e| error(&e.code, e.message))?;
        let result = self.call(
            &candidate,
            Contract::Transport,
            "wrap",
            json!({"fields":fields,"command":command}),
            deadline,
        )?;
        if self.authorize(&candidate, None)?.0 != authority {
            return Err(error(
                "transport_changed",
                "transport authority changed during wrap",
            ));
        }
        let result: bbt_plugin::transport::WrapResult = serde_json::from_value(result)
            .map_err(|e| error("invalid_provider_result", e.to_string()))?;
        Ok(TransportPlan {
            argv: result.argv,
            candidate,
            authority,
        })
    }

    /// No IO on the launch owner: plugin control reconciliation removes a
    /// superseded connection before acknowledging the disable/re-pin.
    pub fn transport_plan_current(&self, plan: &TransportPlan) -> d::Result<()> {
        let state = self.0.state.try_lock().map_err(|_| {
            error(
                "transport_unavailable",
                "host connection state busy or unavailable before launch",
            )
        })?;
        if state
            .connections
            .get(&(plan.candidate.clone(), Lane::Calls))
            .is_some_and(|c| c.authority == plan.authority)
        {
            Ok(())
        } else {
            Err(error(
                "transport_changed",
                "activation changed before launch",
            ))
        }
    }

    /// Close every connection whose authority is no longer current and
    /// refresh the seat tools. Run after any plugin control mutation;
    /// blocking registry IO, never the UI thread.
    pub fn reconcile(&self) {
        bbt_rt::assert_not_ui_thread();
        let held: Vec<_> = self
            .0
            .state
            .lock()
            .map(|state| {
                state
                    .connections
                    .iter()
                    .map(|((candidate, _), connection)| (candidate.clone(), connection.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let registry = &self.0.registry;
        let mut tools = Vec::new();
        let mut subscriptions = Vec::new();
        // Both lanes and the tool catalogue use one checked snapshot per root.
        // Dispatch still checks authority before and after every call.
        let entries = registry.refresh().unwrap_or_default();
        let mut current = BTreeMap::new();
        for entry in &entries {
            if !enabled_and_checked(entry) {
                continue;
            }
            let Ok((activation, record)) = registry.authority(entry) else {
                continue;
            };
            if registry.verify_copy(record).is_err() {
                continue;
            }
            current.insert(entry.candidate.id.as_str(), (activation, record));
            tools.extend(seat_tools(entry, record));
            subscriptions.extend(hooks::subscriptions(
                &entry.candidate.id,
                activation.generation,
                record,
            ));
        }
        for (candidate, connection) in held {
            if !current.get(candidate.as_str()).is_some_and(|&(activation, record)| {
                activation == &connection.authority.activation && record == &connection.authority.record
            }) {
                self.drop_connection(&candidate, &connection);
            }
        }
        if let Ok(mut held) = self.0.tools.lock() {
            *held = Arc::new(tools);
        }
        self.set_subscriptions(subscriptions);
    }

    /// Held call connections as (candidate, activation generation), for tests and status.
    pub fn connected(&self) -> Vec<(String, u64)> {
        self.held(Lane::Calls)
    }

    /// Held hook connections as (candidate, activation generation).
    pub fn hook_connections(&self) -> Vec<(String, u64)> {
        self.held(Lane::Hooks)
    }

    fn held(&self, lane: Lane) -> Vec<(String, u64)> {
        self.0
            .state
            .lock()
            .map(|state| {
                state
                    .connections
                    .iter()
                    .filter(|((_, held_lane), _)| *held_lane == lane)
                    .map(|((candidate, _), held)| {
                        (candidate.clone(), held.authority.activation.generation)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Root reset: close every connection in background; later calls reopen.
    pub(crate) fn retire_all(&self) {
        let connections = self
            .0
            .state
            .lock()
            .map(|mut state| std::mem::take(&mut state.connections))
            .unwrap_or_default();
        for (_, connection) in connections {
            self.retire(connection);
        }
    }

    /// Workspace drop: refuse new calls and reap every process. Blocking IO;
    /// never call it from an async task or the UI thread.
    pub fn close(&self) {
        self.stop_hooks();
        if let Ok(mut records) = self.0.records.lock() {
            records.take();
        }
        let connections = self
            .0
            .state
            .lock()
            .map(|mut state| {
                state.closed = true;
                std::mem::take(&mut state.connections)
            })
            .unwrap_or_default();
        if connections.is_empty() {
            return;
        }
        bbt_rt::assert_not_ui_thread();
        self.0.handle.block_on(async {
            for (_, connection) in connections {
                connection.close().await;
            }
        });
    }
}

#[cfg(test)]
mod transport_owner_tests {
    use super::*;

    #[test]
    fn validators_reuse_compilation_but_never_a_verdict() {
        let cache = Validators::default();
        let schema = json!({"type":"object","required":["x"],"properties":{"x":{"type":"integer"}}});
        let valid = json!({"x":3});
        let compiled = cache.get(&schema).unwrap();
        assert!(Arc::ptr_eq(&compiled, &cache.get(&schema).unwrap()));
        let start = Instant::now();
        for _ in 0..500 {
            validate(&schema, &valid, "invalid_request").unwrap();
        }
        let cold = start.elapsed();
        let start = Instant::now();
        for _ in 0..500 {
            cache.validate(&schema, &valid, "invalid_request").unwrap();
        }
        eprintln!("500 schema checks: compile each {cold:?}, warm {:?}", start.elapsed());
        assert_eq!(
            cache.validate(&schema, &json!({"x":false}), "invalid_provider_result").unwrap_err().code,
            "invalid_provider_result"
        );
        assert!(cache.get(&json!({"type":42})).is_err());
        for i in 0..32 {
            cache.validate(&json!({"const":i}), &json!(i), "invalid_request").unwrap();
        }
        assert_eq!(cache.0.lock().unwrap().len(), Validators::LIMIT);
        assert!(cache.validate(&json!({"const":31}), &json!(0), "invalid_request").is_err());
    }

    #[test]
    fn a_busy_connection_snapshot_never_blocks_the_launch_owner() {
        let temp = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let registry = Registry::new(
            SqliteStore::open(&temp.path().join("account")).unwrap(),
            DiscoveryRoots::new(temp.path(), temp.path()),
        )
        .unwrap();
        let host = PluginHost::new(
            registry,
            temp.path(),
            runtime.handle().clone(),
            ProviderConfig::default(),
        )
        .unwrap();
        // The contention branch does not inspect a plan's authority. This
        // private record is data only; no plugin is installed or executed.
        let source = temp.path().join("candidate").to_string_lossy().into_owned();
        let name = serde_json::json!({"system":"transport","provider":"private"});
        let authority = Authority {
            activation: serde_json::from_value(serde_json::json!({
                "candidate":"private", "source":source, "scope":"repository",
                "name":name.clone(), "sha256":"a".repeat(64), "generation":1,
                "desired_enabled":true, "needs_retrust":false, "inspection":null
            }))
            .unwrap(),
            record: serde_json::from_value(serde_json::json!({
                "sha256":"a".repeat(64), "source":source, "copy":source,
                "data_dir":source, "name":name, "scope":"repository",
                "approved_tier":"transport"
            }))
            .unwrap(),
        };
        let plan = TransportPlan {
            argv: vec!["/bin/true".into()],
            candidate: "private".into(),
            authority,
        };
        let held = host.0.state.lock().unwrap();
        let worker = host.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let _ = tx.send(worker.transport_plan_current(&plan));
        });
        let observed = rx.recv_timeout(std::time::Duration::from_secs(5));
        drop(held); // Also releases a deliberately blocking implementation before assertion.
        thread.join().unwrap();
        host.close();
        runtime.shutdown_timeout(std::time::Duration::from_secs(3));
        assert_eq!(
            observed
                .expect("launch owner waited for the connection mutex")
                .unwrap_err()
                .code,
            "transport_unavailable"
        );
    }
}
