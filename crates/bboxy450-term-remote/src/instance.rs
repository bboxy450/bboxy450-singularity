// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
// License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
//! Seatless client. Only the running instance owns seats and authorizes effects.
use bboxy450_seat_keys::wormhole as auth;
use bboxy450_term_remote::client::Transport;
use serde_json::{Value, json};
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const LIMIT: usize = 65536;
const WAIT: Duration = Duration::from_secs(5);
const IDLE: Duration = Duration::from_secs(15);

unsafe extern "C" {
    fn getppid() -> i32;
    fn geteuid() -> u32;
}

// Linux and macOS expose the credentials captured when the peer connected.
fn owner(s: &UnixStream, uid: u32) -> bool {
    use std::os::fd::AsRawFd;
    #[cfg(target_os = "linux")]
    {
        unsafe extern "C" {
            fn getsockopt(
                fd: i32,
                level: i32,
                opt: i32,
                value: *mut [u32; 3],
                len: *mut u32,
            ) -> i32;
        }
        let mut cred = [0; 3]; // struct ucred { pid, uid, gid }
        let size = std::mem::size_of_val(&cred) as u32;
        let mut len = size;
        // SAFETY: writable ucred and socklen_t, valid for the call.
        let rc = unsafe { getsockopt(s.as_raw_fd(), 1, 17, &mut cred, &mut len) }; // SOL_SOCKET, SO_PEERCRED
        rc == 0 && len == size && cred[1] == uid
    }
    #[cfg(not(target_os = "linux"))]
    {
        unsafe extern "C" {
            fn getpeereid(fd: i32, user: *mut u32, group: *mut u32) -> i32;
        }
        let (mut user, mut group) = (0, 0);
        // SAFETY: both uid_t and gid_t outputs are valid for the call.
        let rc = unsafe { getpeereid(s.as_raw_fd(), &mut user, &mut group) };
        rc == 0 && user == uid
    }
}

fn invalid() -> io::Error {
    io::Error::from(io::ErrorKind::InvalidData)
}

fn line(input: impl BufRead) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input.take(LIMIT as u64).read_until(b'\n', &mut bytes)?;
    if bytes.last() != Some(&b'\n') {
        return Err(invalid());
    }
    Ok(bytes)
}

fn object(bytes: &[u8]) -> io::Result<Value> {
    let v: Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    if !v.is_object() {
        return Err(invalid());
    }
    Ok(v)
}

fn encode(v: &Value) -> io::Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(v)?;
    bytes.push(b'\n');
    if bytes.len() > LIMIT {
        return Err(invalid());
    }
    Ok(bytes)
}

// One frame in flight. Recompute the timeout even for a trickling sender.
struct Timed<'a>(&'a UnixStream, Instant);
impl Read for Timed<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.0
            .set_read_timeout(Some(self.1.saturating_duration_since(Instant::now())))?;
        self.0.read(b)
    }
}
fn receive(s: &UnixStream, end: Instant) -> io::Result<Value> {
    object(&line(BufReader::new(Timed(s, end)))?)
}

fn bridge(run: &Path) -> io::Result<()> {
    let mut s = UnixStream::connect(run.join("wormhole/instance.sock"))?;
    s.set_write_timeout(Some(WAIT))?;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    while !input.fill_buf()?.is_empty() {
        let bytes = line(&mut input)?;
        object(&bytes)?;
        s.write_all(&bytes)?;
        let reply = line(BufReader::new(Timed(&s, Instant::now() + WAIT)))?;
        object(&reply)?;
        output.write_all(&reply)?;
        output.flush()?;
    }
    Ok(())
}

fn field<'a>(v: &'a Value, key: &str) -> io::Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(invalid)
}

fn safe(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && !s.starts_with('.')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn carrier(config: &Value) -> io::Result<Command> {
    let program = field(config, "program")?;
    let state = field(config, "run_dir")?.to_owned();
    if !Path::new(program).is_absolute() || program.contains('\0') || state.contains('\0') {
        return Err(invalid());
    }
    let mode = field(config, "mode")?;
    if mode == "local" {
        let mut c = Command::new(program);
        c.args(["instance-bridge", "--run-dir", &state]);
        return Ok(c);
    }
    let host = field(config, "host")?.to_owned();
    if host.starts_with('-')
        || host.contains(char::is_whitespace)
        || host.contains(char::is_control)
    {
        return Err(invalid());
    }
    let transport = match mode {
        "ssh" => Transport::Ssh { host, state },
        "fly" => Transport::Fly { app: host, state },
        _ => return Err(invalid()),
    };
    let mut cmd = transport.instance_bridge(program);
    if mode == "fly" && config.get("machine").is_some() {
        let machine = field(config, "machine")?;
        if !safe(machine) || machine.starts_with('-') {
            return Err(invalid());
        }
        cmd.args(["--machine", machine]);
    }
    Ok(cmd)
}

/// Pair offline. Publish machine.json last so discovery only sees a pinned host.
fn pair(run: &Path, id: &str, pin: &str, source: &Path) -> io::Result<()> {
    if !safe(id) {
        return Err(invalid());
    }
    let dir = run.join("wormhole/machines").join(id);
    let key = serde_json::from_value(json!(pin)).map_err(|_| invalid())?;
    // Reuse the seat-key verifier's public-key validity check without storing a root.
    bboxy450_seat_keys::RootSet::new(key).map_err(|_| invalid())?;
    auth::hello(&dir).map_err(|_| invalid())?;
    let seed = fs::symlink_metadata(dir.join("seed"))?;
    if !seed.is_file() || seed.len() != 32 || seed.mode() & 0o077 != 0 {
        return Err(invalid());
    }
    let config = object(&fs::read(source)?)?;
    carrier(&config)?;
    if let Some(mirrors) = config.get("mirrors") {
        for item in mirrors.as_array().ok_or_else(invalid)? {
            let swarm = item.as_str().ok_or_else(invalid)?;
            let ulid = bboxy450_seat_keys::Ulid::from_string(swarm).map_err(|_| invalid())?;
            if ulid.to_string() != swarm {
                return Err(invalid());
            }
        }
    }

    let create = |path: &Path, data: &[u8]| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(data).inspect_err(|_| {
            let _ = fs::remove_file(path);
        })
    };
    let path = dir.join("pin");
    create(&path, pin.as_bytes())?;
    create(&dir.join("machine.json"), config.to_string().as_bytes()).inspect_err(|_| {
        let _ = fs::remove_file(path);
    })
}

struct Link {
    child: Child,
    socket: UnixStream,
    server: Value,
    node: String,
}
impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.socket.shutdown(std::net::Shutdown::Both);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Link {
    fn exchange(&mut self, bytes: &[u8], end: Instant) -> io::Result<Value> {
        self.socket
            .set_write_timeout(Some(end.saturating_duration_since(Instant::now())))?;
        self.socket.write_all(bytes)?;
        receive(&self.socket, end)
    }

    fn connect(dir: &Path, config: &Value) -> io::Result<Self> {
        let end = Instant::now() + WAIT;
        let client = auth::hello(dir).map_err(|_| invalid())?;
        let (socket, peer) = UnixStream::pair()?;
        let child = carrier(config)?
            .stdin(OwnedFd::from(peer.try_clone()?))
            .stdout(OwnedFd::from(peer))
            .stderr(Stdio::null())
            .spawn()?;
        let mut link = Self {
            child,
            socket,
            server: Value::Null,
            node: String::new(),
        };
        let welcome = link.exchange(
            &encode(&json!({"type":"hello","version":1,"client":client}))?,
            end,
        )?;
        let methods = welcome["methods"].as_array().ok_or_else(invalid)?;
        if welcome["type"] != "welcome"
            || welcome["version"] != 1
            || !["instance/1", "gui/3"]
                .iter()
                .all(|m| methods.iter().any(|v| v == *m))
        {
            return Err(invalid());
        }
        field(&welcome, "epoch")?;
        let proof = auth::prove(dir, &client, &welcome["server"]).map_err(|_| invalid())?;
        let ready = link.exchange(&encode(&json!({"type":"proof","proof":proof}))?, end)?;
        field(&ready, "attachment")?;
        let pin = fs::read_to_string(dir.join("pin"))?;
        if ready["type"] != "ready" || field(&ready, "node")? != pin.trim() {
            return Err(invalid());
        }
        link.server = welcome["server"].clone();
        link.node = pin.trim().to_owned();
        Ok(link)
    }
}

fn authorize(request: &mut Value, cap: &str, phone: bool, config: &Value) -> io::Result<()> {
    if request
        .as_object_mut()
        .and_then(|o| o.remove("local_cap"))
        .as_ref()
        .and_then(Value::as_str)
        != Some(cap)
    {
        return Err(invalid());
    }
    let method = field(request, "method")?;
    if phone {
        let swarm = field(request, "swarm")?;
        field(request, "slot")?;
        field(request, "slot_epoch")?;
        if !matches!(
            method,
            "summary" | "questions" | "follow" | "answer" | "answer_status"
        ) || !config["mirrors"]
            .as_array()
            .is_some_and(|a| a.iter().any(|v| v == swarm))
        {
            return Err(invalid());
        }
    } else if !matches!(
        method,
        "summary"
            | "questions"
            | "follow"
            | "answer"
            | "answer_status"
            | "ping"
            | "control"
            | "status"
            | "take"
            | "release"
            | "input"
            | "resize"
            | "disconnect"
    ) {
        return Err(invalid());
    }
    Ok(())
}

fn envelope(dir: &Path, link: &Link, request: Value, phone: bool) -> io::Result<Vec<u8>> {
    if (request["method"] != "summary" || request.get("node").is_some())
        && request["node"] != link.node
    {
        return Err(invalid());
    }
    let mut msg = json!({"request":request});
    if phone {
        msg["forward"] = auth::forward(dir, field(&request, "swarm")?, &link.server, &request)
            .map_err(|_| invalid())?;
    }
    encode(&msg)
}

fn listen(path: &Path) -> io::Result<UnixListener> {
    if let Ok(m) = fs::symlink_metadata(path) {
        use std::os::unix::fs::FileTypeExt;
        if !m.file_type().is_socket() {
            return Err(invalid());
        }
        fs::remove_file(path)?;
    }
    let l = UnixListener::bind(path)?;
    fs::set_permissions(path, Permissions::from_mode(0o600))?;
    l.set_nonblocking(true)?;
    Ok(l)
}

fn client(run: &Path, id: &str) -> io::Result<()> {
    if !safe(id) {
        return Err(invalid());
    }
    // SAFETY: POSIX process identity queries take no arguments.
    let (parent, uid) = unsafe { (getppid(), geteuid()) };
    if parent <= 1 {
        return Err(invalid());
    }
    let base = run.join("wormhole");
    let dir = base.join("machines").join(id);
    let config_path = dir.join("machine.json");
    object(&fs::read(&config_path)?)?;
    for folder in ["hosts", "phones"] {
        let path = base.join(folder);
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&path)?;
        let m = fs::symlink_metadata(path)?;
        if !m.is_dir() || m.uid() != uid || m.mode() & 0o077 != 0 {
            return Err(invalid());
        }
    }
    let cap_path = base.join(format!("hosts/{id}.cap"));
    if let Ok(m) = fs::symlink_metadata(&cap_path)
        && (!m.is_file() || m.uid() != uid || m.nlink() != 1)
    {
        return Err(invalid());
    }
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(&cap_path)?;
    file.try_lock()?;
    file.set_permissions(Permissions::from_mode(0o600))?;
    let mut random = [0u8; 32];
    File::open("/dev/urandom")?.read_exact(&mut random)?;
    let cap =
        std::fmt::from_fn(|f| random.iter().try_for_each(|b| write!(f, "{b:02x}"))).to_string();
    file.set_len(0)?;
    file.write_all(cap.as_bytes())?;
    let hosts = base.join(format!("hosts/{id}.sock"));
    let phones = base.join(format!("phones/{id}.sock"));
    let listeners = [(listen(&hosts)?, false), (listen(&phones)?, true)];
    let result = serve(parent, uid, &dir, &cap, listeners);
    for p in [hosts, phones, cap_path] {
        let _ = fs::remove_file(p);
    }
    result
}

fn serve(
    parent: i32,
    uid: u32,
    dir: &Path,
    cap: &str,
    listeners: [(UnixListener, bool); 2],
) -> io::Result<()> {
    let config_path = dir.join("machine.json");
    let mut link = None;
    let mut next = Instant::now();
    // SAFETY: getppid takes no arguments.
    while unsafe { getppid() } == parent {
        if Instant::now() >= next {
            link = match link {
                None => object(&fs::read(&config_path)?)
                    .and_then(|cfg| Link::connect(dir, &cfg))
                    .ok(),
                Some(mut l) => {
                    let ping = encode(&json!({"request":{"method":"ping","node":l.node}}))?;
                    l.exchange(&ping, Instant::now() + WAIT)
                        .ok()
                        .filter(|v| v["node"] == l.node && v["epoch"].is_string())
                        .map(|_| l)
                }
            };
            next = Instant::now()
                + if link.is_some() {
                    IDLE
                } else {
                    Duration::from_secs(1)
                };
        }
        let mut busy = false;
        for (listener, phone) in &listeners {
            let (mut local, _) = match listener.accept() {
                Ok(x) => x,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(e),
            };
            busy = true;
            if !owner(&local, uid) {
                continue;
            }
            let mut stop = false;
            let reply = (|| -> io::Result<Value> {
                let mut req = receive(&local, Instant::now() + Duration::from_secs(1))?;
                let config = if *phone {
                    object(&fs::read(&config_path)?)?
                } else {
                    Value::Null
                };
                authorize(&mut req, cap, *phone, &config)?;
                if req["method"] == "disconnect" {
                    stop = true;
                    return Ok(json!({"disconnected":true}));
                }
                let Some(l) = link.as_mut() else {
                    return Ok(json!({"error":"unavailable"}));
                };
                if req["method"] == "ping" && req.get("node").is_none() {
                    req["node"] = json!(l.node);
                }
                let bytes = envelope(dir, l, req, *phone)?;
                match l.exchange(&bytes, Instant::now() + WAIT) {
                    Ok(v) => {
                        next = Instant::now() + IDLE;
                        Ok(v)
                    }
                    Err(_) => {
                        link = None;
                        next = Instant::now();
                        Ok(json!({"error":"outcome_unknown"}))
                    }
                }
            })()
            .unwrap_or_else(|_| json!({"error":"refused"}));
            // An abandoned caller cannot terminate the shared link or the other listener.
            if local.set_write_timeout(Some(Duration::from_secs(1))).is_ok()
                && let Ok(bytes) = encode(&reply)
            {
                let _ = local.write_all(&bytes);
            }
            if stop {
                return Ok(());
            }
        }
        if !busy {
            std::thread::sleep(Duration::from_millis(20))
        }
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<(), String> {
    match args {
        [cmd, run, id, pin, source] if cmd == "pair" => {
            pair(Path::new(run), id, pin, Path::new(source))
        }
        [cmd, flag, dir] if cmd == "instance-bridge" && flag == "--run-dir" => {
            bridge(Path::new(dir))
        }
        [cmd, flag, dir, opt, id]
            if cmd == "instance-client" && flag == "--run-dir" && opt == "--machine" =>
        {
            client(Path::new(dir), id)
        }
        [cmd, root, role, name, scopes, swarm, out] if cmd == "provision" => {
            let key = auth::provision(
                Path::new(root),
                role,
                name,
                scopes,
                (swarm != "-").then_some(swarm.as_str()),
                Path::new(out),
            )?;
            println!("{key}");
            return Ok(());
        }
        [cmd, root, key, dir] if cmd == "revoke" => {
            return auth::revoke(Path::new(root), key, Path::new(dir));
        }
        _ => return Err("invalid arguments".into()),
    }
    .map_err(|e| e.kind().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_json_lines_include_newline() {
        let v = json!({"x":"x".repeat(LIMIT-9)});
        let bytes = encode(&v).unwrap();
        assert_eq!(bytes.len(), LIMIT);
        assert_eq!(object(&line(bytes.as_slice()).unwrap()).unwrap(), v);
        assert!(line(&bytes[..LIMIT - 1]).is_err());
        assert!(line([b'a'; LIMIT + 1].as_slice()).is_err());
        assert!(encode(&json!({"x":"x".repeat(LIMIT-8)})).is_err());
        assert!(object(b"[]\n").is_err());
        assert!(object(b"{\"x\":\"\xff\"}\n").is_err());
    }

    #[test]
    fn phone_requires_cap_slot_exact_consent_and_closed_methods() {
        let cfg = json!({"mirrors":["a"]});
        let req =
            json!({"method":"summary","swarm":"a","slot":"s","slot_epoch":"e","local_cap":"token"});
        for key in ["slot", "slot_epoch", "local_cap", "swarm"] {
            let mut r = req.clone();
            r.as_object_mut().unwrap().remove(key);
            assert!(authorize(&mut r, "token", true, &cfg).is_err());
        }
        assert!(authorize(&mut req.clone(), "wrong", false, &cfg).is_err());
        assert!(authorize(&mut req.clone(), "token", true, &json!({"mirrors":["ab"]})).is_err());
        for m in [
            "input",
            "resize",
            "status",
            "take",
            "release",
            "disconnect",
            "spawn",
            "install",
            "unknown",
        ] {
            let mut r = req.clone();
            r["method"] = json!(m);
            assert!(authorize(&mut r, "token", true, &cfg).is_err());
        }
        for m in ["summary", "questions", "follow", "answer", "answer_status"] {
            let mut r = req.clone();
            r["method"] = json!(m);
            authorize(&mut r, "token", true, &cfg).unwrap();
            assert!(r.get("local_cap").is_none());
        }
    }

    #[test]
    fn pairing_is_offline_and_never_replaces_a_pin() {
        let run = std::env::temp_dir().join(format!("wh-pair-{}", std::process::id()));
        fs::create_dir(&run).unwrap();
        let root = run.join("root");
        let machines = run.join("wormhole/machines");
        let desk = machines.join("desk");
        let node = machines.join("node");
        let pin = auth::provision(&root, "node", "host", "view", None, &node).unwrap();
        let client = auth::provision(&root, "client", "desk", "view", None, &desk).unwrap();
        let source = run.join("config");
        let mut config =
            json!({"mode":"local","run_dir":"/offline","program":"/does/not/exist","mirrors":[]});
        fs::write(&source, config.to_string()).unwrap();
        assert!(pair(&run, "node", &pin, &source).is_err());
        assert!(pair(&run, "desk", &"0".repeat(64), &source).is_err());
        config["mirrors"] = json!(["*"]);
        fs::write(&source, config.to_string()).unwrap();
        assert!(pair(&run, "desk", &pin, &source).is_err());
        assert!(!desk.join("pin").exists());
        config["mirrors"] = json!(["01ARZ3NDEKTSV4RRFFQ69G5FAV"]);
        fs::write(&source, config.to_string()).unwrap();
        pair(&run, "desk", &pin, &source).unwrap();
        assert!(pair(&run, "desk", &client, &source).is_err());
        assert_eq!(fs::read_to_string(desk.join("pin")).unwrap(), pin);
        assert_eq!(
            object(&fs::read(desk.join("machine.json")).unwrap()).unwrap(),
            config
        );
        fs::remove_dir_all(run).unwrap();
    }

    #[test]
    fn only_explicit_carriers_and_safe_names() {
        for id in ["", ".", "..", "a/b", ".hidden", "a b", "../x"] {
            assert!(!safe(id))
        }
        assert!(safe("local-1.test_2"));
        let mut cfg = json!({"mode":"fly","host":"app","machine":"m","program":"/bin/remote","run_dir":"/run/a b"});
        let c = carrier(&cfg).unwrap();
        let args: Vec<_> = c.get_args().collect();
        assert!(args.windows(2).any(|a| a == ["--machine", "m"]));
        assert!(
            args.iter()
                .any(|a| a.to_string_lossy().contains("instance-bridge"))
        );
        cfg["mode"] = json!("ssh");
        cfg["host"] = json!("-oProxyCommand=bad");
        assert!(carrier(&cfg).is_err());
        cfg["mode"] = json!("local");
        cfg["program"] = json!("relative");
        assert!(carrier(&cfg).is_err());
    }
}
