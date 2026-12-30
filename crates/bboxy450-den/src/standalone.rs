// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::path::Path;

fn create(path: &Path, content: &str) -> io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap())?;
    match std::fs::File::create_new(path) {
        Ok(mut f) => f.write_all(content.as_bytes()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && path.is_file() => Ok(()),
        Err(e) => Err(e),
    }
}

pub fn init(global: bool) -> io::Result<()> {
    let root = Path::new(".bboxy");
    if root.is_symlink() {
        return Err(io::Error::other(
            "run init directly in a trusted project without a linked .bboxy",
        ));
    }
    create(&root.join("Moon.den"), include_str!("../Moon.den"))?;
    let exe = std::env::current_exe()?;
    let config = json!({"mcpServers":{"den":{"command":exe,"args":["mcp"]}}});
    create(&root.join("den.mcp.json"), &format!("{config:#}\n"))?;
    println!("Try bboxy450-den check .bboxy/Moon.den. Import .bboxy/den.mcp.json in your harness.");
    if global {
        let home = std::env::home_dir().ok_or_else(|| io::Error::other("no home directory"))?;
        let skill = home.join(".agents/skills/den/SKILL.md");
        create(&skill, include_str!("../SKILL.md"))?;
        println!("Den skill at {}", skill.display());
    }
    Ok(())
}

fn answer(req: &Value) -> Result<Value, (i32, &'static str)> {
    let params = &req["params"];
    match req["method"].as_str() {
        Some("initialize") => Ok(json!({
            "protocolVersion":"2025-06-18", "capabilities":{"tools":{}},
            "instructions":"For interactive reports on any subject, run bboxy450-den distill for the recipe and rendering instructions.",
            "serverInfo":{"name":"bboxy450-den","version":env!("CARGO_PKG_VERSION")}
        })),
        Some("ping") => Ok(json!({})),
        Some("tools/list") => Ok(json!({"tools":(["den_check","den_render"].map(|name| json!({
            "name":name, "description":if name=="den_check" {"Check inline Den source"} else {"Render inline Den as Markdown"},
            "inputSchema":{"type":"object","properties":{"source":{"type":"string"}},"required":["source"],"additionalProperties":false}
        })))})),
        Some("tools/call") => {
            let source = params["arguments"]["source"]
                .as_str()
                .ok_or((-32602, "expected source"))?;
            let (text, failed) = match params["name"].as_str() {
                Some("den_check") => {
                    let result = bboxy450_den::check(source);
                    (result.to_json(), !result.is_sound())
                }
                Some("den_render") => match bboxy450_den::render::render(source) {
                    Ok(doc) => (doc.markdown, false),
                    Err(report) => (report.to_json(), true),
                },
                _ => return Err((-32602, "unknown tool")),
            };
            Ok(json!({"content":[{"type":"text","text":text}],"isError":failed}))
        }
        _ => Err((-32601, "unknown method")),
    }
}

pub fn serve() -> io::Result<()> {
    for line in io::stdin().lock().lines() {
        let req = serde_json::from_str::<Value>(&line?);
        let (id, result) = match req {
            Ok(req) if req.get("id").is_none() && req["method"].is_string() => continue,
            Ok(req) if req["jsonrpc"] == "2.0" && req["method"].is_string() => {
                (req["id"].clone(), answer(&req))
            }
            Ok(_) => (Value::Null, Err((-32600, "invalid request"))),
            Err(_) => (Value::Null, Err((-32700, "parse error"))),
        };
        let reply = match result {
            Ok(value) => json!({"jsonrpc":"2.0","id":id,"result":value}),
            Err((code, message)) => {
                json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
            }
        };
        writeln!(io::stdout(), "{reply}")?;
    }
    Ok(())
}
