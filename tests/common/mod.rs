#![allow(dead_code)]

use std::io::Read;
use std::net::TcpStream;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use tiny_sql::engine::Engine;
use tiny_sql::server::serve_forever;

pub fn unused_port() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

pub fn connect_ready(port: u16) -> TcpStream {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut last = None;
    while Instant::now() < deadline {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(s) => return s,
            Err(e) => last = Some(e),
        }
        thread::sleep(Duration::from_millis(30));
    }
    panic!("server did not start on port {port}: {last:?}");
}

pub fn spawn_server(port: u16) -> Arc<Engine> {
    let engine = Arc::new(Engine::new(None, port));
    thread::spawn({
        let engine = engine.clone();
        move || {
            let _ = serve_forever("127.0.0.1", port, engine, false);
        }
    });
    engine
}

pub fn read_handshake(port: u16) -> Result<Vec<u8>, std::io::Error> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut last = None;
    while Instant::now() < deadline {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(mut s) => {
                let mut header = [0u8; 4];
                match s.read_exact(&mut header) {
                    Ok(()) => {
                        let len = u32::from_le_bytes([header[0], header[1], header[2], 0]) as usize;
                        let mut payload = vec![0u8; len];
                        if s.read_exact(&mut payload).is_ok() {
                            return Ok(payload);
                        }
                    }
                    Err(e) => last = Some(e),
                }
            }
            Err(e) => last = Some(e),
        }
        thread::sleep(Duration::from_millis(30));
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("handshake timed out")))
}
