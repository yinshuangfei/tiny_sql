//! End-to-end: start the `tiny-sql` server process, connect with the official
//! `mysql` client, and run SQL.

mod common;

use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use common::unused_port;

struct Server {
    child: Child,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn server_bin() -> PathBuf {
    if let Some(p) = std::env::var_os("CARGO_BIN_EXE_tiny_sql") {
        return PathBuf::from(p);
    }
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.push("target");
    p.push(if cfg!(debug_assertions) { "debug" } else { "release" });
    p.push("tiny-sql");
    p
}

fn mysql_bin() -> &'static str {
    if Command::new("mysql").arg("--version").output().is_ok() {
        "mysql"
    } else {
        panic!("e2e 需要官方 mysql 客户端（例如 /usr/bin/mysql）");
    }
}

fn start_server() -> Server {
    let bin = server_bin();
    assert!(
        bin.exists(),
        "tiny-sql 二进制不存在: {}（请用 cargo test --test e2e 运行）",
        bin.display()
    );

    let mut last_err = String::new();
    for _ in 0..8 {
        let port = unused_port();
        match spawn_on(port) {
            Ok(server) => return server,
            Err(e) => last_err = e,
        }
    }
    panic!("无法启动 tiny-sql 服务器: {last_err}");
}

fn spawn_on(port: u16) -> Result<Server, String> {
    let mut child = Command::new(server_bin())
        .args([
            "--host",
            "127.0.0.1",
            "--port",
            &port.to_string(),
            "--memory",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("spawn {}: {e}", server_bin().display()))?;

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Err(format!("服务器提前退出: {status} (port {port})"));
        }
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return Ok(Server { child, port });
        }
        thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(format!("等待 {port} 端口超时"))
}

/// 用官方 mysql 客户端执行 SQL，成功则返回 stdout，失败则 panic。
fn mysql_exec(port: u16, sql: &str) -> String {
    mysql_exec_db(port, None, sql)
}

fn mysql_exec_db(port: u16, database: Option<&str>, sql: &str) -> String {
    let port_s = port.to_string();
    let mut cmd = Command::new(mysql_bin());
    cmd.args([
        "-h",
        "127.0.0.1",
        "-P",
        &port_s,
        "-u",
        "root",
        "--protocol=TCP",
        "--skip-password",
        "-N",
    ]);
    if let Some(db) = database {
        cmd.args(["-D", db]);
    }
    let out = cmd
        .args(["-e", sql])
        .output()
        .unwrap_or_else(|e| panic!("无法执行 mysql 客户端: {e}"));

    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "mysql 执行失败\nSQL: {sql}\nstatus: {}\nstdout:\n{stdout}\nstderr:\n{stderr}",
        out.status
    );
    stdout
}

#[test]
fn start_server_mysql_client_runs_sql() {
    let server = start_server();
    let port = server.port;

    let out = mysql_exec(port, "SELECT 1");
    assert!(out.contains('1'), "SELECT 1 输出异常: {out:?}");

    let out = mysql_exec(port, "SELECT @@version_comment");
    assert!(
        out.to_lowercase().contains("tiny_sql") || !out.trim().is_empty(),
        "@@version_comment 输出异常: {out:?}"
    );

    mysql_exec(port, "CREATE DATABASE IF NOT EXISTS e2e_db");
    let db = Some("e2e_db");
    mysql_exec_db(
        port,
        db,
        "CREATE TABLE t (
            id INT PRIMARY KEY AUTO_INCREMENT,
            name VARCHAR(50) NOT NULL
        )",
    );
    mysql_exec_db(port, db, "INSERT INTO t (name) VALUES ('alice'), ('bob')");

    let out = mysql_exec_db(port, db, "SELECT name FROM t ORDER BY id");
    assert!(out.contains("alice"), "缺少 alice: {out:?}");
    assert!(out.contains("bob"), "缺少 bob: {out:?}");

    mysql_exec_db(port, db, "UPDATE t SET name = 'carol' WHERE name = 'bob'");
    let out = mysql_exec_db(port, db, "SELECT name FROM t WHERE id = 2");
    assert!(out.contains("carol"), "UPDATE 未生效: {out:?}");

    mysql_exec_db(port, db, "DELETE FROM t WHERE name = 'alice'");
    let out = mysql_exec_db(port, db, "SELECT COUNT(*) FROM t");
    assert!(
        out.split_whitespace().any(|s| s == "1"),
        "DELETE 后行数不对: {out:?}"
    );

    let out = mysql_exec_db(port, db, "SHOW TABLES");
    assert!(out.contains('t'), "SHOW TABLES 缺少 t: {out:?}");

    let out = mysql_exec_db(port, db, "DESCRIBE t");
    assert!(out.contains("id"), "DESCRIBE 缺少 id: {out:?}");
    assert!(out.contains("name"), "DESCRIBE 缺少 name: {out:?}");

    let out = mysql_exec(port, "SHOW DATABASES");
    assert!(out.contains("tiny"), "SHOW DATABASES 缺少 tiny: {out:?}");
    assert!(out.contains("e2e_db"), "SHOW DATABASES 缺少 e2e_db: {out:?}");

    mysql_exec_db(port, db, "DROP TABLE t");
}
