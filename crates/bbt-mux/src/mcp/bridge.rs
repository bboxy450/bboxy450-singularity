// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Bounded newline JSON-RPC on stdio, forwarding to the private seat endpoint.
mod python;

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use ulid::Ulid;

use super::Call;
use crate::seat_socket::{Action, Request};

pub const MAX_FRAME: usize = 1024 * 1024;
/// Supported MCP wire revisions, newest first, shared by seat and plugin peers.
pub const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Intentionally not Debug: the admission capability is process-tree authority.
pub struct Config {
    pub socket: PathBuf,
    pub seat: Ulid,
    pub generation: u64,
    pub capability: [u8; 32],
}
/// The seat attribution in `vars`: only the names git-kb reads for ATC session
/// activity export ([`bbt_plugin::policy::ATTRIBUTION_ENV`]), validated and
/// bounded; non-UTF-8 values are dropped.
pub fn attribution(
    vars: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
) -> BTreeMap<String, String> {
    let vars: Vec<(String, String)> = vars
        .into_iter()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .collect();
    bbt_plugin::policy::attribution_env(vars.iter().map(|(k, v)| (k.as_str(), v.as_str())))
}
/// What `bboxy450-singularity mcp --help` prints, and where a refused admission points.
pub const OUTSIDE_HELP: &str = "\
bboxy450-singularity mcp: the stdio MCP bridge Singularity starts for each of its own seats.
It admits only a process Singularity launched (BBOXY_SOCK, BBOXY_SEAT_ID, BBOXY_GENERATION
and a capability file); anything else is refused. There is nothing to configure here.

An outside MCP client (Codex, Claude, a voice assistant) uses the remote door instead:
  1. bboxy450-singularity ctl remote status [--port 7450]
       read-only: is the door listening, its URL, the token file, the next step
  2. bboxy450-singularity ctl remote serve [--port 7450] [--scopes view,answer,tell] [--name NAME]
       the operator runs it in a terminal; it prints the URL and the token file, then
       serves until killed. A seat cannot open it: ctl is the operator's door.
  3. point the client at http://127.0.0.1:7450/mcp (streamable HTTP) with the header
       Authorization: Bearer <contents of the token file>
Tools: orient, status, inbox, answer, tell; --scopes limits which of them may act.
For a public URL, put a tunnel in front of the loopback port.";

/// Answers the first JSON-RPC request on `input` with `error`, when it has an id.
fn refuse_first_request(input: &mut impl BufRead, output: &mut impl Write, error: &io::Error) {
    let Ok(Some(frame)) = read_frame(input) else {
        return;
    };
    let Some(id) = serde_json::from_slice::<Value>(&frame)
        .ok()
        .and_then(|request| request.get("id").cloned())
    else {
        return;
    };
    // No protocol hint: tools/list is not reachable from here; the message names the way in.
    let reply = json!({"jsonrpc":"2.0","id":id,"error":{"code":-32001,"message":error.to_string()}});
    let _ = Bridge::write_frame(output, &reply);
}

/// The refusal an outside process gets from the seat bridge: it names the way in.
const REFUSED: &str = "missing or invalid BBOXY MCP admission environment: this bridge serves \
only seats Singularity starts. An outside MCP client: run `bboxy450-singularity mcp --help`";

impl Config {
    pub fn from_env() -> io::Result<Self> {
        let bad = || io::Error::other(REFUSED);
        let socket = std::env::var_os("BBOXY_SOCK")
            .filter(|s| !s.is_empty())
            .ok_or_else(bad)?;
        let seat = std::env::var("BBOXY_SEAT_ID")
            .map_err(|_| bad())?
            .parse::<Ulid>()
            .map_err(|_| bad())?;
        let generation = std::env::var("BBOXY_GENERATION")
            .map_err(|_| bad())?
            .parse::<u64>()
            .map_err(|_| bad())?;
        if seat == Ulid::nil() || generation == 0 {
            return Err(bad());
        }
        let capability = bboxy450_harness_wake_up::capability::from_env()?;
        Ok(Self {
            socket: socket.into(),
            seat,
            generation,
            capability,
        })
    }
}

/// Read a bounded frame before allocating its payload. A partial final frame is
/// rejected; JSON-RPC batches and Content-Length framing are not stdio MCP.
pub fn read_frame(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    loop {
        let part = reader.fill_buf()?;
        if part.is_empty() {
            return if bytes.is_empty() {
                Ok(None)
            } else {
                Err(io::Error::other("truncated MCP frame"))
            };
        }
        let n = part
            .iter()
            .position(|b| *b == b'\n')
            .map_or(part.len(), |n| n + 1);
        if bytes.len() + n > MAX_FRAME {
            return Err(io::Error::other("MCP frame exceeds 1 MiB"));
        }
        let done = part[n - 1] == b'\n';
        bytes.extend_from_slice(&part[..n]);
        reader.consume(n);
        if done {
            bytes.pop();
            return Ok(Some(bytes));
        }
    }
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message,
        "data":{"hints":super::hints::protocol(code, message)}}})
}

/// The bridge does no role or tool dispatch. Its sole authority is the socket's
/// admitted seat/generation; every request is checked again by logic.
pub struct Bridge {
    config: Config,
    initialized: bool,
    catalogue: Option<Value>,
    /// The harness's ATC session attribution, sent beside every call.
    attribution: BTreeMap<String, String>,
    python_socket: Option<PathBuf>,
}
/// Only fixed phase names and OS categories cross the diagnostic boundary;
/// paths, request bytes and the admission capability never do.
struct TransportFailure {
    phase: &'static str,
    kind: io::ErrorKind,
    os: Option<i32>,
    elapsed_ms: u128,
}
impl TransportFailure {
    fn at(phase: &'static str, started: Instant, error: io::Error) -> Self {
        Self {
            phase,
            kind: error.kind(),
            os: error.raw_os_error(),
            elapsed_ms: started.elapsed().as_millis(),
        }
    }
    fn diagnostic(&self) -> Value {
        json!({"phase":self.phase,"kind":format!("{:?}",self.kind),
            "os":self.os,"elapsed_ms":self.elapsed_ms})
    }
}
fn diagnostic_failure(
    seat: Ulid,
    request: &Value,
    response: &Value,
) -> bbt_rt::error_journal::Failure {
    let tool = if request["method"] == "tools/call" {
        request["params"]["name"].as_str().unwrap_or("invalid_tool")
    } else {
        request["method"].as_str().unwrap_or("invalid_request")
    };
    let data = &response["result"]["structuredContent"];
    let op = data["op_id"]
        .as_str()
        .or_else(|| response["error"]["data"]["op_id"].as_str())
        .and_then(|id| id.parse::<Ulid>().ok())
        .filter(|op| *op != Ulid::nil());
    // Whitespace keeps the validated ULID separate from the tool name during
    // token redaction. No request arguments are copied into this observation.
    let operation = op.map_or_else(|| tool.to_owned(), |op| format!("{tool} {op}"));
    let reason = response["error"]["message"]
        .as_str()
        .or(data["error"]["message"].as_str())
        .or(response["result"]["reason"].as_str())
        .unwrap_or("tool returned an error or refusal");
    let reason = data["error"]["code"]
        .as_str()
        .map_or_else(|| reason.to_owned(), |code| format!("{code}: {reason}"));
    bbt_rt::error_journal::Failure::new("mcp", &operation, reason).seat(seat)
}
impl Bridge {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            initialized: false,
            catalogue: None,
            attribution: BTreeMap::new(),
            python_socket: std::env::var_os("BBOXY_PYTHON_SOCKET").map(PathBuf::from),
        }
    }
    /// Lend `attribution` (from [`attribution`]) to the plugin calls made
    /// for this bridge's calls.
    pub fn with_attribution(mut self, attribution: BTreeMap<String, String>) -> Self {
        self.attribution = attribution;
        self
    }
    fn forward(&self, action: Action) -> Result<Value, TransportFailure> {
        let started = Instant::now();
        let failure = |phase, error| TransportFailure::at(phase, started, error);
        let mut stream =
            UnixStream::connect(&self.config.socket).map_err(|e| failure("connect", e))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .map_err(|e| failure("configure_read", e))?;
        stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .map_err(|e| failure("configure_write", e))?;
        let request = Request {
            version: 1,
            seat: self.config.seat,
            generation: self.config.generation,
            capability: self.config.capability,
            action,
        };
        let mut bytes = serde_json::to_vec(&request)
            .map_err(|e| failure("encode_request", io::Error::other(e)))?;
        if bytes.len() + 1 > MAX_FRAME {
            return Err(failure(
                "request_bound",
                io::Error::other("seat request exceeds bound"),
            ));
        }
        bytes.push(b'\n');
        stream
            .write_all(&bytes)
            .map_err(|e| failure("write_request", e))?;
        let raw = read_frame(&mut BufReader::new(stream))
            .map_err(|e| failure("read_response", e))?
            .ok_or_else(|| {
                failure(
                    "response_eof",
                    io::Error::other("seat response unavailable"),
                )
            })?;
        let value: Value = serde_json::from_slice(&raw)
            .map_err(|_| failure("decode_response", io::Error::other("invalid seat response")))?;
        if value["kind"] == "Rejected" {
            return Err(failure(
                "seat_rejected",
                io::Error::other("seat control request rejected"),
            ));
        }
        Ok(value)
    }

    pub fn handle(&mut self, bytes: &[u8]) -> Option<Value> {
        let reply = self.handle_inner(bytes);
        if let Some(response) = &reply
            // Unsupported optional methods are capability probes, not failed
            // tool operations. Preserve their JSON-RPC response without noise.
            && response["error"]["code"] != -32601
            && (response.get("error").is_some()
                || response["result"]["isError"] == true
                || response["result"]["kind"] == "Refused"
                || response["result"]["kind"] == "Rejected")
        {
            let request = serde_json::from_slice::<Value>(bytes).unwrap_or(Value::Null);
            bbt_rt::error_journal::report(diagnostic_failure(self.config.seat, &request, response));
        }
        reply
    }
    fn handle_inner(&mut self, bytes: &[u8]) -> Option<Value> {
        let value: Value = match serde_json::from_slice(bytes) {
            Ok(v) => v,
            Err(_) => return Some(rpc_error(Value::Null, -32700, "Parse error")),
        };
        if !value.is_object() || value["jsonrpc"] != "2.0" || !value["method"].is_string() {
            return Some(rpc_error(Value::Null, -32600, "Invalid Request"));
        }
        let method = value["method"].as_str().unwrap();
        let id = value.get("id").cloned()?;
        if !(id.is_string() || id.is_i64() || id.is_u64())
            || id.as_str().is_some_and(|s| s.len() > 128)
        {
            return Some(rpc_error(Value::Null, -32600, "Invalid request ID"));
        }
        let params = value.get("params").cloned().unwrap_or_else(|| json!({}));
        if !params.is_object() {
            return Some(rpc_error(id, -32602, "Params must be an object"));
        }
        let result = match method {
            "initialize" => {
                if self.initialized {
                    return Some(rpc_error(id, -32600, "Already initialized"));
                }
                let Some(version) = params["protocolVersion"].as_str() else {
                    return Some(rpc_error(id, -32602, "protocolVersion required"));
                };
                if !params["capabilities"].is_object() || !params["clientInfo"].is_object() {
                    return Some(rpc_error(
                        id,
                        -32602,
                        "Client capabilities and info required",
                    ));
                }
                self.initialized = true;
                Ok(
                    json!({"protocolVersion":if VERSIONS.contains(&version){version}else{VERSIONS[0]},
                    "capabilities":{"tools":{"listChanged":true},"resources":{"listChanged":false,"subscribe":false},
                        // SEP-2640: skills/list, skills/get and resources/directory/read below.
                        "extensions":{"io.modelcontextprotocol/skills":{"directoryRead":true}}},
                    "serverInfo":{"name":"bboxy450","version":env!("CARGO_PKG_VERSION")},
                    // Decision #260: a curious agent finding the binary in PATH is the common case.
                    "instructions":"These tools are your interface to bboxy450-singularity. Call orient first and use your role-filtered tools. Tool responses include a hints graph: concrete useful next MCP requests; errors show corrective calls. Hints never execute actions or grant authority. After orient, call knowledge_orient before knowledge work: it loads the selected provider skill, document types and writing/task workflow. Use skill_list and skill_read for additional plugin guidance, or MCP resources. Knowledge writes are drafts, not artifacts. Commit explicit selected documents with knowledge_commit for a substantial checkpoint, sharing preparation, or final accepted/done work; do not commit every edit. For Git-synced Den, pull before writing. knowledge_commit pulls and pushes signed selections. Resolve conflicts in .bboxy without force-pushing. Reading guidance grants no authority. For anything that takes more than one or two tool calls, write one program with python_execute: every tool here is a function inside it (`bboxy.task_list(status=\"open\")`, no await needed), with loops, filtering, `sh(...)` and file edits, and only its final expression comes back. Oracle orchestration uses seat_spawn, seat_split, seat_focus or the MCP ctl tool. The shell command `bboxy450-singularity ctl` is the operator's door and refuses seats."}),
                )
            }
            "ping" => Ok(json!({})),
            "tools/list"
            | "tools/call"
            | "resources/list"
            | "resources/read"
            | "skills/list"
            | "skills/get"
            | "resources/directory/read"
                if !self.initialized =>
            {
                return Some(rpc_error(id, -32002, "Initialize first"));
            }
            "tools/list" => {
                if params.get("cursor").is_some() {
                    return Some(rpc_error(id, -32602, "No catalogue cursor is available"));
                }
                self.forward(Action::Catalogue).map(|mut value| {
                    if self.catalogue.is_none() {
                        self.catalogue = Some(value.clone());
                    }
                    if let Ok(extra) = self.python_catalogue()
                        && let Some(tools) = value["tools"].as_array_mut()
                    {
                        for mut tool in extra {
                            if !tools.iter().any(|current| current["name"] == tool["name"]) {
                                // The runtime's tools take `intent` like every other.
                                tool["inputSchema"]["properties"]["intent"] =
                                    super::intent_schema();
                                tools.push(tool);
                            }
                        }
                    }
                    value
                })
            }
            "skills/list" | "skills/get" | "resources/directory/read" => {
                let uri = params["uri"]
                    .as_str()
                    .filter(|uri| !uri.is_empty() && uri.len() <= super::skills::MAX_URI_BYTES);
                if params.get("cursor").is_some() || (method != "skills/list" && uri.is_none()) {
                    return Some(rpc_error(
                        id,
                        -32602,
                        "A bounded URI and no cursor are required",
                    ));
                }
                // One admitted listing answers all three: the seat's own skill_list.
                match self.forward(Action::Call {
                    call: Call {
                        op_id: Ulid::new(),
                        tool: "skill_list".into(),
                        args: json!({}),
                    },
                    attribution: self.attribution.clone(),
                }) {
                    Ok(reply) if reply["isError"] == true => {
                        let mut error = rpc_error(
                            id,
                            -32002,
                            "Skills are unavailable for the current seat and workspace",
                        );
                        error["error"]["data"] = reply["structuredContent"].clone();
                        return Some(error);
                    }
                    Ok(reply) => {
                        match super::skills::extension(
                            method,
                            uri,
                            &reply["structuredContent"]["skills"],
                        ) {
                            Some(result) => Ok(result),
                            None => {
                                return Some(rpc_error(
                                    id,
                                    -32602,
                                    "No such skill or directory for this seat",
                                ));
                            }
                        }
                    }
                    Err(error) => Err(error),
                }
            }
            "resources/list" | "resources/read" => {
                if params.get("cursor").is_some() {
                    return Some(rpc_error(id, -32602, "No resource cursor is available"));
                }
                let (tool, args) = if method == "resources/read" {
                    let Some(uri) = params["uri"]
                        .as_str()
                        .filter(|uri| !uri.is_empty() && uri.len() <= super::skills::MAX_URI_BYTES)
                    else {
                        return Some(rpc_error(id, -32602, "A bounded resource URI is required"));
                    };
                    let tool = if super::artifacts::resource_uri(uri) {
                        "artifact_resource_read"
                    } else {
                        "skill_read"
                    };
                    (tool, json!({"uri":uri}))
                } else {
                    ("skill_list", json!({}))
                };
                // Use the very same admitted, root-scoped read as legacy tools.
                // No paths, provider processes or independent resource authority.
                match self.forward(Action::Call {
                    call: Call {
                        op_id: Ulid::new(),
                        tool: tool.into(),
                        args,
                    },
                    attribution: self.attribution.clone(),
                }) {
                    Ok(reply) if reply["isError"] == true => {
                        let mut error = rpc_error(
                            id,
                            -32002,
                            "Resource is unavailable for the current seat and workspace",
                        );
                        error["error"]["data"] = reply["structuredContent"].clone();
                        return Some(error);
                    }
                    Ok(reply) => {
                        let data = &reply["structuredContent"];
                        if method == "resources/list" {
                            let resources = data["skills"].as_array().into_iter().flatten().map(|skill| json!({
                                "uri":skill["uri"],"name":skill["name"],"description":skill["description"],"mimeType":"text/markdown",
                                "_meta":{"bboxy450/skill":skill}
                            })).collect::<Vec<_>>();
                            Ok(json!({"resources":resources}))
                        } else if tool == "artifact_resource_read" {
                            Ok(json!({"contents":data["contents"]}))
                        } else if let Some(file) = data.get("file") {
                            let mut content =
                                json!({"uri":file["uri"],"mimeType":file["mimeType"]});
                            if file["content"].is_string() {
                                content["text"] = file["content"].clone();
                            } else {
                                content["blob"] = file["blob"].clone();
                            }
                            Ok(json!({"contents":[content]}))
                        } else {
                            let skill = &data["skill"];
                            Ok(
                                json!({"contents":[{"uri":skill["uri"],"mimeType":"text/markdown","text":skill["content"]}]}),
                            )
                        }
                    }
                    Err(error) => Err(error),
                }
            }
            "tools/call" => {
                let Some(tool) = params["name"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 64)
                else {
                    return Some(rpc_error(id, -32602, "Invalid tool name"));
                };
                let mut args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if !args.is_object() {
                    return Some(rpc_error(id, -32602, "Invalid or oversized arguments"));
                }
                let meta_id = match params.get("_meta").and_then(|m| m.get("bboxy450/op_id")) {
                    Some(value) => match value
                        .as_str()
                        .and_then(|s| s.parse::<Ulid>().ok())
                        .filter(|id| *id != Ulid::nil())
                    {
                        Some(id) => Some(id),
                        None => return Some(rpc_error(id, -32602, "Invalid bboxy450/op_id")),
                    },
                    None => None,
                };
                // The model can set tool arguments; native clients need not
                // expose custom request metadata to support an explicit retry.
                let argument_id = match args.as_object_mut().unwrap().remove("op_id") {
                    Some(value) => match value
                        .as_str()
                        .and_then(|s| s.parse::<Ulid>().ok())
                        .filter(|id| *id != Ulid::nil())
                    {
                        Some(id) => Some(id),
                        None => return Some(rpc_error(id, -32602, "Invalid op_id argument")),
                    },
                    None => None,
                };
                let op_id = match (argument_id, meta_id) {
                    (Some(a), Some(b)) if a != b => {
                        return Some(rpc_error(id, -32602, "op_id argument/_meta mismatch"));
                    }
                    (Some(value), _) | (_, Some(value)) => value,
                    (None, None) => Ulid::new(),
                };
                // Why the caller is making this call: recorded, never an argument.
                let intent = super::take_intent(&mut args);
                // The operation ID is retry metadata, not a tool argument and
                // must not make an otherwise bounded retry exceed MAX_ARGS.
                if !serde_json::to_vec(&args)
                    .is_ok_and(|b| b.len() <= super::artifacts::argument_limit(tool))
                {
                    return Some(rpc_error(id, -32602, "Invalid or oversized arguments"));
                }
                let call = Call {
                    op_id,
                    tool: tool.into(),
                    args,
                };
                if call.validate().is_err() {
                    return Some(rpc_error(id, -32602, "Invalid control call"));
                }
                if let Some(intent) = intent {
                    // Observation only: a failure to record never fails the call.
                    let _ = self.forward(Action::Intent {
                        op_id,
                        tool: tool.into(),
                        intent,
                    });
                }
                let attribution = self.attribution.clone();
                let expected = value["params"]["_meta"]
                    .get("bboxy450/python_context")
                    .cloned();
                if expected.as_ref().is_some_and(|v| {
                    !v.is_object() || serde_json::to_vec(v).map_or(true, |b| b.len() > 64 * 1024)
                }) {
                    return Some(rpc_error(
                        id,
                        -32602,
                        "Invalid Python execution context guard",
                    ));
                }
                if python::handles(tool) && self.python_socket.is_some() {
                    let result = self.python_call(&call, expected.as_ref()).map(|result| {
                        // A failed surfacing query never hides an admitted runtime result.
                        self.forward(Action::SurfaceHints {
                            call: call.clone(),
                            result: result.clone(),
                        })
                        .unwrap_or(result)
                    });
                    return Some(match result {
                        Ok(result) => {
                            json!({"jsonrpc":"2.0","id":id,"result":super::hints::attach(&call,result)})
                        }
                        Err(error) => {
                            let mut failure = super::error(
                                call.op_id,
                                "python_runtime_unavailable",
                                "Python runtime transport failed; inspect the original execution before retrying source",
                            );
                            failure["structuredContent"]["transport"] = error.diagnostic();
                            failure["content"][0]["text"] =
                                json!(failure["structuredContent"].to_string());
                            let failure = self
                                .forward(Action::SurfaceHints {
                                    call: call.clone(),
                                    result: failure.clone(),
                                })
                                .unwrap_or(failure);
                            json!({"jsonrpc":"2.0","id":id,"result":super::hints::attach(&call,failure)})
                        }
                    });
                }
                let action = match expected {
                    Some(expected) => Action::GuardedCall {
                        call: call.clone(),
                        attribution,
                        expected,
                    },
                    None => Action::Call {
                        call: call.clone(),
                        attribution,
                    },
                };
                match self.forward(action) {
                    Ok(mut result) => {
                        if call.tool == "python_execution_context" && result["isError"] != true {
                            // Logic may be newer than this long-lived bridge.
                            // A runtime must know this transport preserves its
                            // guarded metadata, not just that logic has a tool.
                            result["_meta"]["bboxy450/guard_transport_version"] = json!(1);
                        }
                        let result = if call.tool == "orient" && self.python_socket.is_some() {
                            self.python_orient(result)
                        } else {
                            result
                        };
                        Ok(super::hints::attach(&call, result))
                    }
                    Err(error) => {
                        let mut response = rpc_error(
                            id,
                            -32001,
                            "Seat control transport unavailable; retain this operation ID before retry",
                        );
                        response["error"]["data"] = json!({"op_id":op_id,"status":"unknown",
                            "transport":error.diagnostic(),"hints":super::hints::recovery(op_id)});
                        return Some(response);
                    }
                }
            }
            _ => return Some(rpc_error(id, -32601, "Method not found")),
        };
        Some(match result {
            Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
            Err(error) => {
                let mut response = rpc_error(
                    id,
                    -32001,
                    "Seat control transport unavailable; query the original operation before retry",
                );
                response["error"]["data"]["transport"] = error.diagnostic();
                response
            }
        })
    }

    /// Observe the current admitted catalogue, retaining the last successful
    /// snapshot across transport failures. Epochs distinguish role A → B → A.
    pub fn catalogue_notification(&mut self) -> Option<Value> {
        if !self.initialized {
            return None;
        }
        let current = self.forward(Action::Catalogue).ok()?;
        // Initial discovery also announces availability; initialization itself
        // must not mount a knowledge root or wait on a native dependency.
        let changed = self.catalogue.as_ref().is_none_or(|old| old != &current);
        self.catalogue = Some(current);
        changed.then(|| json!({"jsonrpc":"2.0","method":"notifications/tools/list_changed"}))
    }

    fn write_frame(writer: &mut impl Write, response: &Value) -> io::Result<()> {
        let mut bytes = serde_json::to_vec(response).map_err(io::Error::other)?;
        if bytes.len() + 1 > MAX_FRAME {
            return Err(io::Error::other("MCP response exceeds bound"));
        }
        bytes.push(b'\n');
        writer.write_all(&bytes)?;
        writer.flush()
    }

    pub fn run(&mut self, reader: &mut impl BufRead, writer: &mut impl Write) -> io::Result<()> {
        while let Some(bytes) = read_frame(reader)? {
            if let Some(notification) = self.catalogue_notification() {
                Self::write_frame(writer, &notification)?;
            }
            if let Some(response) = self.handle(&bytes) {
                Self::write_frame(writer, &response)?;
            }
        }
        Ok(())
    }

    /// Separate stdin framing from catalogue observation so an idle harness
    /// receives role/plugin changes without first sending another request.
    /// A one-frame queue bounds read-ahead; no tool calls are retried here.
    ///
    /// A Python runtime call waits up to 25 s for its run, and the run's
    /// nested `bboxy.*` calls come back through this same stdio stream. Served
    /// in turn, each nested call waited for the outer reply: every such run
    /// took the full window and returned `running`. Python calls therefore go
    /// to one worker, in order, while this loop keeps serving every other
    /// request. Replies share the writer; JSON-RPC matches them by id.
    pub fn run_frames<W: Write + Send>(
        &mut self,
        frames: &std::sync::mpsc::Receiver<io::Result<Vec<u8>>>,
        writer: &mut W,
    ) -> io::Result<()> {
        let writer = std::sync::Mutex::new(writer);
        let write = |frame: &Value| -> io::Result<()> {
            let mut writer = writer.lock().unwrap_or_else(|e| e.into_inner());
            Self::write_frame(&mut **writer, frame)
        };
        std::thread::scope(|scope| {
            let mut python: Option<std::sync::mpsc::Sender<Vec<u8>>> = None;
            let period = Duration::from_secs(1);
            let mut next = Instant::now() + period;
            loop {
                match frames.recv_timeout(next.saturating_duration_since(Instant::now())) {
                    Ok(bytes) => {
                        let bytes = bytes?;
                        if self.python_frame(&bytes) {
                            let sender = python.get_or_insert_with(|| {
                                let (sender, queue) = std::sync::mpsc::channel::<Vec<u8>>();
                                let mut worker = self.python_worker();
                                let write = &write;
                                scope.spawn(move || {
                                    for bytes in queue {
                                        if let Some(response) = worker.handle(&bytes) {
                                            // A closed stdout ends the main loop too.
                                            if write(&response).is_err() {
                                                return;
                                            }
                                        }
                                    }
                                });
                                sender
                            });
                            if sender.send(bytes).is_err() {
                                return Err(io::Error::other("Python worker stopped"));
                            }
                        } else if let Some(response) = self.handle(&bytes) {
                            write(&response)?;
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => (),
                }
                if Instant::now() >= next {
                    if let Some(notification) = self.catalogue_notification() {
                        write(&notification)?;
                    }
                    next = Instant::now() + period;
                }
            }
        })
    }
    /// A `tools/call` the Python runtime serves, once this bridge is initialized.
    fn python_frame(&self, bytes: &[u8]) -> bool {
        self.initialized
            && self.python_socket.is_some()
            && serde_json::from_slice::<Value>(bytes).is_ok_and(|value| {
                value["method"] == "tools/call"
                    && value["params"]["name"]
                        .as_str()
                        .is_some_and(python::handles)
            })
    }
    /// The same seat's bridge for the Python worker: one authority, its own
    /// connections, no catalogue (notifications stay on the main loop).
    fn python_worker(&self) -> Self {
        Self {
            config: Config {
                socket: self.config.socket.clone(),
                seat: self.config.seat,
                generation: self.config.generation,
                capability: self.config.capability,
            },
            initialized: true,
            catalogue: None,
            attribution: self.attribution.clone(),
            python_socket: self.python_socket.clone(),
        }
    }
}

pub fn run_cli() -> io::Result<()> {
    bbt_rt::qos::initiated_thread();
    let config = match Config::from_env() {
        Ok(config) => config,
        Err(error) => {
            // An outside MCP client sees protocol output, not stderr: answer its first
            // request with the refusal and the way in, then exit.
            use std::io::IsTerminal;
            if !io::stdin().is_terminal() {
                refuse_first_request(&mut io::stdin().lock(), &mut io::stdout(), &error);
            }
            return Err(error);
        }
    };
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        loop {
            let frame = match read_frame(&mut input) {
                Ok(Some(frame)) => Ok(frame),
                Ok(None) => break,
                Err(error) => Err(error),
            };
            let failed = frame.is_err();
            if sender.send(frame).is_err() || failed {
                break;
            }
        }
    });
    Bridge::new(config)
        .with_attribution(attribution(std::env::vars_os()))
        .run_frames(&receiver, &mut io::stdout())
}

#[cfg(test)]
mod diagnostic_tests {
    use super::*;
    #[test]
    fn diagnostic_producer_preserves_original_operation_and_class_without_arguments() {
        let op = Ulid::new();
        let request = json!({"method":"tools/call","params":{"name":"knowledge_fetch","arguments":{"locator":"raw-secret-sentinel"}}});
        let response = json!({"result":super::super::error(op,"number_conflict","knowledge lookup refused: number_conflict")});
        let failure = diagnostic_failure(Ulid::from(7_u128), &request, &response);
        assert_eq!(failure.operation, format!("knowledge_fetch {op}"));
        assert!(failure.message.starts_with("number_conflict:"));
        assert!(!failure.message.contains("raw-secret-sentinel"));
        assert_eq!(
            bbt_rt::error_journal::scrub(&failure.operation, 128),
            failure.operation
        );
        assert_eq!(failure.seat, Some(Ulid::from(7_u128).to_string()));
    }
}

#[cfg(test)]
mod attribution_tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    // keeps: seat attribution — the bridge captures only the allowlisted ATC
    // session names, drops malformed or oversized values and never a secret,
    // and sends them beside the call only when present.
    #[test]
    fn bridge_captures_only_valid_allowlisted_attribution() {
        let os = |k: &str, v: &str| (OsString::from(k), OsString::from(v));
        let captured = attribution([
            os("ATC_SESSION_ID", "xses-1"),
            os("SESSION_ACTIVITY_PROVIDER", "claude"),
            os(
                "SESSION_ACTIVITY_SINK_ARGS_JSON",
                r#"["activity","record","--json"]"#,
            ),
            os("SESSION_ACTIVITY_SINK_COMMAND", "/opt/atc dir/atc"),
            os("ATC_TOKEN", "secret-token"),
            os("ATC_REGISTRY_PATH", "/private/registry.db"),
            os("BBOXY_CAPABILITY", "secret-capability"),
            os("SESSION_ACTIVITY_RESOURCE_KIND", "external\nINJECTED=1"),
            os(
                "SESSION_ACTIVITY_CONTEXT_FILE",
                &"x".repeat(bbt_plugin::policy::ATTRIBUTION_VALUE_BYTES + 1),
            ),
            os("GITKB_AGENT_ID", "{not json"),
            (
                OsString::from("SESSION_ACTIVITY_RESOURCE_ID"),
                OsString::from_vec(vec![0xff, 0xfe]),
            ),
        ]);
        assert_eq!(
            captured,
            BTreeMap::from(
                [
                    ("ATC_SESSION_ID", "xses-1"),
                    ("GITKB_AGENT_ID", "{not json"),
                    ("SESSION_ACTIVITY_PROVIDER", "claude"),
                    (
                        "SESSION_ACTIVITY_SINK_ARGS_JSON",
                        r#"["activity","record","--json"]"#
                    ),
                    ("SESSION_ACTIVITY_SINK_COMMAND", "/opt/atc dir/atc"),
                ]
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
            )
        );
        assert!(
            attribution([os("SESSION_ACTIVITY_SINK_ARGS_JSON", r#"{"a":1}"#)]).is_empty(),
            "sink arguments must be a JSON string array"
        );
        let call = || Call {
            op_id: Ulid::from(7_u128),
            tool: "knowledge_write".into(),
            args: json!({}),
        };
        let wire = serde_json::to_value(Action::Call {
            call: call(),
            attribution: captured.clone(),
        })
        .unwrap();
        assert_eq!(wire["attribution"]["ATC_SESSION_ID"], "xses-1");
        assert!(!wire.to_string().contains("secret"));
        let plain = serde_json::to_value(Action::Call {
            call: call(),
            attribution: BTreeMap::new(),
        })
        .unwrap();
        assert!(plain.get("attribution").is_none(), "{plain}");
        let Action::Call { attribution, .. } = serde_json::from_value(wire).unwrap() else {
            panic!("call round trip");
        };
        assert_eq!(attribution, captured);
    }
}

#[cfg(test)]
mod python_concurrency_tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::sync::mpsc;
    // State: one held Python runtime call and one ordinary request sent after it.
    // Safety: the ordinary request is answered while the Python call waits, so a
    // script's nested `bboxy.*` call never waits for its own outer reply.
    // Control: the former serial loop answered `ping` only after Python replied.
    #[test]
    fn a_waiting_python_call_does_not_hold_the_other_requests() {
        let temp = tempfile::tempdir().unwrap();
        let (mux_path, python_path) = (temp.path().join("mux"), temp.path().join("python"));
        let mux = UnixListener::bind(&mux_path).unwrap();
        std::thread::spawn(move || {
            for stream in mux.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                if read_frame(&mut reader).ok().flatten().is_some() {
                    let _ = (&stream).write_all(
                        b"{\"structuredContent\":{\"context\":{\"guard_version\":1}}}\n",
                    );
                }
            }
        });
        let python = UnixListener::bind(&python_path).unwrap();
        let (release, held) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            let (stream, _) = python.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            read_frame(&mut reader).unwrap();
            let _ = held.recv_timeout(Duration::from_secs(5));
            let _ = (&stream).write_all(
                b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"structuredContent\":{\"status\":\"completed\"}}}\n",
            );
        });
        let mut bridge = Bridge::new(Config {
            socket: mux_path,
            seat: Ulid::new(),
            generation: 1,
            capability: [0; 32],
        });
        bridge.python_socket = Some(python_path);
        let (frames, receiver) = mpsc::sync_channel(4);
        let (output, mut writer) = UnixStream::pair().unwrap();
        output
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let running = std::thread::spawn(move || bridge.run_frames(&receiver, &mut writer));
        let send = |id: u64, method: &str, params: Value| {
            frames
                .send(Ok(serde_json::to_vec(
                    &json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
                )
                .unwrap()))
                .unwrap();
        };
        send(
            0,
            "initialize",
            json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"t","version":"1"}}),
        );
        send(
            1,
            "tools/call",
            json!({"name":"python_execute","arguments":{"source":"emit(1)"}}),
        );
        send(2, "ping", json!({}));
        let mut reader = BufReader::new(output);
        let mut order = vec![];
        while order.len() < 3 {
            let frame = read_frame(&mut reader).unwrap().expect("bridge reply");
            let reply: Value = serde_json::from_slice(&frame).unwrap();
            if reply["id"].is_u64() {
                let id = reply["id"].as_u64().unwrap();
                order.push(id);
                if id == 2 {
                    release.send(()).unwrap();
                }
            }
        }
        assert_eq!(order, [0, 2, 1], "ping waited for the Python call");
        drop(frames);
        running.join().unwrap().unwrap();
    }
}

#[cfg(test)]
mod outside_client_tests {
    use super::*;

    #[test]
    fn admission_refusal_points_outside_clients_to_mcp_help() {
        assert!(REFUSED.starts_with("missing or invalid BBOXY MCP admission environment"));
        assert!(REFUSED.contains("bboxy450-singularity mcp --help"));
        for step in [
            "ctl remote status",
            "ctl remote serve",
            "Authorization: Bearer",
            "/mcp",
        ] {
            assert!(OUTSIDE_HELP.contains(step), "{step}");
        }
        let initialize = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
        let mut input = std::io::Cursor::new([&initialize[..], b"\n"].concat());
        let mut output = Vec::new();
        refuse_first_request(&mut input, &mut output, &io::Error::other(REFUSED));
        let reply: Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(reply["id"], 1);
        assert!(reply["error"]["message"].as_str().unwrap().contains("mcp --help"));
    }
}
