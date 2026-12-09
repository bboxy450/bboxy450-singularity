// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! All three admitted doors produce usable, generation-bound Codex MCP wiring.
use super::*;
use bbt_mux::mcp::Door;
use bbt_proto::{SpawnSpec, SwarmId, Where, seat_state::Placement};

// keeps: spec harness-adapters, CodexMcpReadiness
#[test]
fn codex_launch_doors_share_required_catalog_identity_resume_and_replay() {
    let f = Fixture::new();
    f.prepare_operator();
    let alias = f._temp.path().join("work alias");
    std::os::unix::fs::symlink(&f.config.repository, &alias).unwrap();
    let cwd = f.config.repository.canonicalize().unwrap();
    let baseline = f.registry().list().unwrap().len();
    let mut launches = 0;
    for resume in [
        None,
        Some("3dac58c8-f6a4-4fe6-9863-8c72a5216d5e".to_owned()),
    ] {
        for door in ["ui", "ctl", "mcp", "mcp-ctl"] {
            let op = Ulid::new();
            let tab = Ulid::new();
            let seat = if matches!(door, "mcp" | "mcp-ctl") {
                let args = json!({"swarm_id":f.own.swarm,"approved_profile":"codex",
                    "cwd":alias,"role":"executor","name":"Unified launch","tab_id":tab,"resume":resume});
                let (tool, args) = if door == "mcp-ctl" {
                    ("ctl", json!({"command":"seat_spawn","arguments":args}))
                } else {
                    ("seat_spawn", args)
                };
                let first = f.mutate(f.oracle.id, op, tool, args.clone());
                assert_eq!(f.mutate(f.oracle.id, op, tool, args), first);
                serde_json::from_value(data(first)["seat_id"].clone()).unwrap()
            } else {
                let spec = SpawnSpec {
                    swarm: SwarmId::from_u128(f.own.swarm.0),
                    harness_kind: "codex".into(),
                    name: Some("Unified launch".into()),
                    role: Some("executor".into()),
                    cwd: alias.to_string_lossy().into_owned(),
                    location: Where::Local,
                    resume: resume.clone(),
                    placement: Some(Placement::NewTab {
                        tab: bbt_proto::TabId::from_u128(tab.0),
                    }),
                    via: None,
                    command: None,
                    args: vec![],
                    env: vec![],
                };
                let door = if door == "ui" { Door::Gui } else { Door::Ctl };
                let first = f
                    .runtime
                    .block_on(f.client().gui_spawn(op, spec.clone(), door))
                    .unwrap();
                assert_eq!(
                    f.runtime
                        .block_on(f.client().gui_spawn(op, spec, door))
                        .unwrap(),
                    first
                );
                Ulid::from(first.0.0)
            };
            launches += 1;
            assert_eq!(f.registry().list().unwrap().len(), baseline + launches);
            let record = f.registry().get(seat).unwrap();
            assert_eq!(record.role.name, "executor");
            assert_eq!(record.harness_session_id, resume);
            let spec = f.record_link.as_ref().unwrap().launch_spec(seat);
            assert_eq!(spec.cwd, cwd, "{door}: directory must resolve on the owner");
            assert_eq!(spec.env["BBOXY_SEAT_ID"], seat.to_string());
            assert_eq!(spec.env["BBOXY_GENERATION"], "1");
            let admission = PathBuf::from(&spec.env["BBOXY_CAPABILITY_FILE"]);
            let overlay = admission.parent().unwrap();
            let launch: bboxy450_harness_wake_up::launch::CodexLaunch =
                serde_json::from_slice(&std::fs::read(overlay.join("codex-launch.json")).unwrap())
                    .unwrap();
            assert_eq!(launch.cwd, cwd);
            assert_eq!(launch.resume, resume);
            let server = &launch.config["mcp_servers"]["bboxy"];
            assert_eq!(server["command"], json!(overlay.join("bboxy-seat")));
            assert_eq!(server["args"], json!(["mcp"]));
            assert_eq!(server["enabled"], true);
            assert_eq!(
                server["required"], true,
                "{door}: optional startup can lose the catalog"
            );
            assert_eq!(server["default_tools_approval_mode"], "approve");
            assert!(
                launch.config["developer_instructions"]
                    .as_str()
                    .unwrap()
                    .contains("skill_list")
            );
            assert!(launch.config["hooks"].get("SessionStart").is_some());
            assert!(spec.companion.is_some(), "{door}: missing seat proxy");
            let mut bridge = Bridge::new(BridgeConfig {
                socket: spec.env["BBOXY_SOCK"].clone().into(),
                seat,
                generation: 1,
                capability: bboxy450_harness_wake_up::capability::read(&admission).unwrap(),
            });
            initialize(&mut bridge);
            let catalog = rpc(&mut bridge, 1, "tools/list", json!({}));
            let names: Vec<_> = catalog["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tool| tool["name"].as_str().unwrap())
                .collect();
            for required in [
                "orient",
                "skill_list",
                "skill_read",
                "task_report",
                "message_send",
            ] {
                assert!(names.contains(&required), "{door}: missing {required}");
            }
            let oriented = rpc(
                &mut bridge,
                2,
                "tools/call",
                json!({"name":"orient","arguments":{}}),
            );
            assert_eq!(oriented["result"]["isError"], false, "{oriented}");
            assert_eq!(
                oriented["result"]["structuredContent"]["actor"]["seat_id"],
                json!(seat)
            );
        }
    }
}

#[test]
fn spawn_default_seat_uses_the_resolved_role() {
    isolated_seat_fixture("spawn-default-seat");
}

#[test]
fn spawn_default_split_uses_the_resolved_role() {
    isolated_seat_fixture("spawn-default-split");
}

#[test]
fn spawn_default_sudo_accepts_role_defaults_and_overrides() {
    isolated_seat_fixture("spawn-default-sudo");
}

pub(super) fn spawn_default_fixture(mode: &str) {
    let profiles =
        PathBuf::from(std::env::var_os("HOME").unwrap()).join(".bboxy450-harness/profiles");
    std::fs::create_dir_all(&profiles).unwrap();
    for profile in ["codex", "claude", "fixture"] {
        std::fs::write(
            profiles.join(format!("{profile}.md")),
            "---\nname: Fixture\n---\n",
        )
        .unwrap();
    }
    let f = Fixture::new();
    let caller = f.oracle.id;
    let mut args = json!({"swarm_id":f.own.swarm,"cwd":f._temp.path()});
    let tool = match mode {
        "spawn-default-seat" => "seat_spawn",
        "spawn-default-split" => {
            args["seat_id"] = json!(f.peer.id);
            args["expected_process_generation"] = json!("1");
            args["side"] = json!("right");
            "seat_split"
        }
        "spawn-default-sudo" => {
            f.prepare_operator();
            f.registry()
                .update(caller, |record| {
                    record.role.name = "sudo".into();
                    Ok(())
                })
                .unwrap();
            "sudo_spawn"
        }
        _ => unreachable!(),
    };

    let launch = |arguments: &Value, role: &str, profile: &str| {
        let result = data(f.mutate(caller, Ulid::new(), tool, arguments.clone()));
        assert_eq!(result["status"], "applied");
        let seat = serde_json::from_value(result["seat_id"].clone()).unwrap();
        let record = f.registry().get(seat).unwrap();
        assert_eq!(record.harness_kind, "bboxy450-harness");
        assert_eq!(record.role.name, role);
        if tool == "seat_split" {
            assert!(
                matches!(record.launch_placement, Some(Placement::Split { target, .. })
                if target.0.0 == f.peer.id.0)
            );
        }
        let spec = f.record_link.as_ref().unwrap().launch_spec(seat);
        let selection = format!("BBOXY450_HARNESS_PROFILE={profile}");
        assert!(
            spec.args.windows(3).any(|argv| {
                argv[0] == "/usr/bin/env" && argv[1] == selection && argv[2] == "bboxy450-harness"
            }),
            "{tool}: expected {selection} on the harness invocation"
        );
    };

    launch(&args, "solo", "claude");
    args["role"] = json!("oracle");
    launch(&args, "oracle", "claude");
    if tool == "seat_spawn" {
        for (role, profile) in [
            ("qa", "codex"),
            ("researcher", "codex"),
            ("architect", "claude"),
            ("creativity", "claude"),
            ("solo", "claude"),
        ] {
            args["role"] = json!(role);
            launch(&args, role, profile);
        }
        args["role"] = json!("oracle");
    }
    if tool == "sudo_spawn" {
        args["role"] = json!("sudo");
        launch(&args, "sudo", "claude");
        args["role"] = json!("oracle");
    }

    let baseline = f.registry().list().unwrap().len();
    std::fs::remove_file(profiles.join("claude.md")).unwrap();
    refused(
        f.mutate(caller, Ulid::new(), tool, args.clone()),
        "no such bboxy450-harness profile: claude",
    );
    args["harness_profile"] = json!("unknown-profile");
    refused(
        f.mutate(caller, Ulid::new(), tool, args.clone()),
        "no such bboxy450-harness profile: unknown-profile",
    );
    assert_eq!(f.registry().list().unwrap().len(), baseline);
    args["approved_profile"] = json!("bboxy450-harness");
    args["harness_profile"] = json!("fixture");
    launch(&args, "oracle", "fixture");
}
