mod common;

use common::{read_handshake, spawn_server, unused_port};

#[test]
fn tcp_handshake_protocol_version() {
    let port = unused_port();
    let _engine = spawn_server(port);
    let payload = read_handshake(port).unwrap_or_else(|e| panic!("handshake failed: {e}"));
    assert_eq!(payload[0], 0x0A, "protocol version 10");
    assert!(
        payload.windows(b"tiny_sql".len()).any(|w| w == b"tiny_sql"),
        "server version should mention tiny_sql"
    );
}
