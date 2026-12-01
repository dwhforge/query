//! Process-level smoke for the Tokio Host transport (unchanged wire protocol):
//! readiness line, TCP + Unix listeners, concurrent connections, framing edge cases.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct Host {
    child: Child,
    ready: String,
    _home: TempDir,
}

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("dwh-transport-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Host {
    fn start(tag: &str, tcp: bool) -> Self {
        let home = TempDir::new(tag);
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_dwh-host"));
        cmd.env("HOME", &home.0)
            .env("USERPROFILE", &home.0)
            .env("XDG_RUNTIME_DIR", &home.0)
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        if tcp {
            cmd.env("DWH_HOST_TCP", "1");
        } else {
            cmd.env_remove("DWH_HOST_TCP");
        }
        let mut child = cmd.spawn().unwrap();
        let mut ready = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        Self { child, ready: ready.trim().to_string(), _home: home }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

trait Wire: Read + Write {}
impl<T: Read + Write> Wire for T {}

fn send(s: &mut dyn Wire, id: Option<u64>, cmd: &str, args: Value) {
    let body = serde_json::to_vec(&json!({"id": id, "cmd": cmd, "args": args})).unwrap();
    send_raw_frame(s, &body);
}

fn send_raw_frame(s: &mut dyn Wire, body: &[u8]) {
    s.write_all(&(body.len() as u32).to_le_bytes()).unwrap();
    s.write_all(body).unwrap();
    s.flush().unwrap();
}

fn recv(s: &mut dyn Wire) -> Value {
    let mut len = [0u8; 4];
    s.read_exact(&mut len).unwrap();
    let mut body = vec![0u8; u32::from_le_bytes(len) as usize];
    s.read_exact(&mut body).unwrap();
    serde_json::from_slice(&body).unwrap()
}

fn tcp(host: &Host) -> std::net::TcpStream {
    let port = host
        .ready
        .strip_prefix("DWH_HOST_READY tcp ")
        .unwrap_or_else(|| panic!("not tcp ready: {}", host.ready));
    let s = std::net::TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    s
}

#[test]
fn tcp_smoke_cancel_settings_and_unknown_command() {
    let host = Host::start("tcp", true);
    let mut s = tcp(&host);
    // Pipeline several requests; replies may arrive in any order, correlate by id.
    send(&mut s, Some(1), "cancel_running_query", json!({}));
    send(&mut s, Some(2), "get_app_settings", json!({}));
    send(&mut s, Some(3), "no_such_command", json!({}));
    let mut by_id = std::collections::HashMap::new();
    for _ in 0..3 {
        let r = recv(&mut s);
        by_id.insert(r["id"].as_u64().unwrap(), r);
    }
    assert_eq!(by_id[&1]["ok"], true);
    assert_eq!(by_id[&1]["result"], true);
    assert_eq!(by_id[&2]["ok"], true, "{}", by_id[&2]);
    assert_eq!(by_id[&3]["ok"], false);
    assert_eq!(by_id[&3]["error"], "unknown command 'no_such_command'");
}

#[test]
fn second_connection_is_served_while_first_is_open() {
    let host = Host::start("multi", true);
    let mut a = tcp(&host);
    send(&mut a, Some(1), "cancel_running_query", json!({}));
    assert_eq!(recv(&mut a)["ok"], true);
    // Previously connections were serialized: `b` would hang until `a` closed.
    let mut b = tcp(&host);
    send(&mut b, Some(1), "cancel_running_query", json!({}));
    assert_eq!(recv(&mut b)["ok"], true);
    send(&mut a, Some(2), "cancel_running_query", json!({}));
    assert_eq!(recv(&mut a)["id"], 2);
}

#[test]
fn invalid_json_and_missing_id_follow_wire_contract() {
    let host = Host::start("badjson", true);
    let mut s = tcp(&host);
    send_raw_frame(&mut s, b"{nope");
    let r = recv(&mut s);
    assert_eq!(r["ok"], false);
    assert!(r.get("id").is_none());
    send(&mut s, None, "cancel_running_query", json!({}));
    let r = recv(&mut s);
    assert_eq!(r["ok"], true);
    assert!(r["id"].is_null());
}

#[test]
fn oversize_frame_drops_connection() {
    let host = Host::start("big", true);
    let mut s = tcp(&host);
    s.write_all(&(64u32 * 1024 * 1024 + 1).to_le_bytes()).unwrap();
    let mut buf = [0u8; 1];
    match s.read(&mut buf) {
        Ok(0) | Err(_) => {}
        Ok(n) => panic!("expected close, read {n} bytes"),
    }
}

#[cfg(unix)]
#[test]
fn unix_listener_default_is_0600_and_answers() {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixStream;
    let host = Host::start("unix", false);
    let path = host
        .ready
        .strip_prefix("DWH_HOST_READY unix ")
        .unwrap_or_else(|| panic!("not unix ready: {}", host.ready));
    let mode = std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let mut s = UnixStream::connect(Path::new(path)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    send(&mut s, Some(9), "cancel_running_query", json!({}));
    let r = recv(&mut s);
    assert_eq!(r["id"], 9);
    assert_eq!(r["result"], true);
}

#[cfg(unix)]
#[test]
fn sigterm_removes_socket_file() {
    let mut host = Host::start("sigterm", false);
    let path = host.ready.strip_prefix("DWH_HOST_READY unix ").unwrap().to_string();
    assert!(Path::new(&path).exists());
    let pid = host.child.id();
    let status = Command::new("kill").args(["-TERM", &pid.to_string()]).status().unwrap();
    assert!(status.success());
    let exit = host.child.wait().unwrap();
    assert!(exit.success(), "graceful exit: {exit:?}");
    assert!(!Path::new(&path).exists(), "SockGuard removes the socket");
}

fn empty_project(name: &str) -> Value {
    json!({
        "format_version": 6,
        "id": name,
        "name": name,
        "project_uid": format!("{name}-uid"),
        "workspace": { "queries": [], "focus_query_id": "", "key_maps": [] }
    })
}

#[test]
fn concurrent_saves_same_project_serialize_without_corruption() {
    let host = Host::start("save-race", true);
    let dir = host._home.0.join("projects");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("shared.json");
    let path_s = path.to_string_lossy().to_string();
    std::fs::write(&path, serde_json::to_string_pretty(&empty_project("v0")).unwrap()).unwrap();

    let mut a = tcp(&host);
    let mut b = tcp(&host);
    // Two connections save different ids to the same path concurrently.
    send(
        &mut a,
        Some(1),
        "save_project",
        json!({ "path": path_s, "project": empty_project("from-a") }),
    );
    send(
        &mut b,
        Some(2),
        "save_project",
        json!({ "path": path_s, "project": empty_project("from-b") }),
    );
    let mut ok = 0;
    for s in [&mut a, &mut b] {
        let r = recv(s);
        assert_eq!(r["ok"], true, "{r}");
        ok += 1;
    }
    assert_eq!(ok, 2);
    let body: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let id = body["id"].as_str().unwrap();
    assert!(id == "from-a" || id == "from-b", "final id={id}");
    // File must be valid JSON (no interleaved corruption).
    assert_eq!(body["format_version"], 6);
}

#[test]
fn independent_project_saves_proceed_on_two_connections() {
    let host = Host::start("save-indep", true);
    let dir = host._home.0.join("projects");
    std::fs::create_dir_all(&dir).unwrap();
    let pa = dir.join("a.json");
    let pb = dir.join("b.json");
    let mut a = tcp(&host);
    let mut b = tcp(&host);
    send(
        &mut a,
        Some(1),
        "save_project",
        json!({ "path": pa.to_string_lossy(), "project": empty_project("a") }),
    );
    send(
        &mut b,
        Some(2),
        "save_project",
        json!({ "path": pb.to_string_lossy(), "project": empty_project("b") }),
    );
    assert_eq!(recv(&mut a)["ok"], true);
    assert_eq!(recv(&mut b)["ok"], true);
    assert_eq!(
        serde_json::from_str::<Value>(&std::fs::read_to_string(&pa).unwrap()).unwrap()["id"],
        "a"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&std::fs::read_to_string(&pb).unwrap()).unwrap()["id"],
        "b"
    );
}

#[test]
fn concurrent_settings_writes_serialize() {
    let host = Host::start("settings-race", true);
    let mut a = tcp(&host);
    let mut b = tcp(&host);
    // Fetch defaults, then race two panel-width writes.
    send(&mut a, Some(1), "get_app_settings", json!({}));
    let s = recv(&mut a);
    assert_eq!(s["ok"], true);
    let mut settings = s["result"].clone();
    settings["explorer_width_px"] = json!(111);
    let mut settings2 = s["result"].clone();
    settings2["explorer_width_px"] = json!(222);
    send(&mut a, Some(2), "set_app_settings", json!({ "settings": settings }));
    send(&mut b, Some(3), "set_app_settings", json!({ "settings": settings2 }));
    assert_eq!(recv(&mut a)["ok"], true);
    assert_eq!(recv(&mut b)["ok"], true);
    send(&mut a, Some(4), "get_app_settings", json!({}));
    let final_s = recv(&mut a);
    let w = final_s["result"]["explorer_width_px"].as_u64().unwrap();
    assert!(w == 111 || w == 222, "width={w}");
}

#[test]
fn empty_postgres_connection_is_typed_validation() {
    let host = Host::start("pg-empty", true);
    let mut s = tcp(&host);
    send(
        &mut s,
        Some(1),
        "test_postgres_connection",
        json!({ "connectionString": "  " }),
    );
    let r = recv(&mut s);
    assert_eq!(r["ok"], false, "{r}");
    assert_eq!(r["error_detail"]["kind"], "validation", "{r}");
}
