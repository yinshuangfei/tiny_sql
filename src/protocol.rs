//! MySQL wire protocol (protocol 41).

use std::io::{self, Read, Write};

use crate::value::Value;

pub const CLIENT_LONG_PASSWORD: u32 = 0x0000_0001;
pub const CLIENT_FOUND_ROWS: u32 = 0x0000_0002;
pub const CLIENT_LONG_FLAG: u32 = 0x0000_0004;
pub const CLIENT_CONNECT_WITH_DB: u32 = 0x0000_0008;
pub const CLIENT_PROTOCOL_41: u32 = 0x0000_0200;
pub const CLIENT_TRANSACTIONS: u32 = 0x0000_2000;
pub const CLIENT_SECURE_CONNECTION: u32 = 0x0000_8000;
pub const CLIENT_MULTI_RESULTS: u32 = 0x0002_0000;
pub const CLIENT_PS_MULTI_RESULTS: u32 = 0x0004_0000;
pub const CLIENT_PLUGIN_AUTH: u32 = 0x0008_0000;
pub const CLIENT_CONNECT_ATTRS: u32 = 0x0010_0000;
pub const CLIENT_PLUGIN_AUTH_LENENC_CLIENT_DATA: u32 = 0x0020_0000;
pub const CLIENT_ZSTD_COMPRESSION_ALGORITHM: u32 = 0x0400_0000;

pub const SERVER_CAPABILITIES: u32 = CLIENT_LONG_PASSWORD
    | CLIENT_FOUND_ROWS
    | CLIENT_LONG_FLAG
    | CLIENT_CONNECT_WITH_DB
    | CLIENT_PROTOCOL_41
    | CLIENT_TRANSACTIONS
    | CLIENT_SECURE_CONNECTION
    | CLIENT_MULTI_RESULTS
    | CLIENT_PS_MULTI_RESULTS
    | CLIENT_PLUGIN_AUTH
    | CLIENT_PLUGIN_AUTH_LENENC_CLIENT_DATA;

pub const SERVER_STATUS_AUTOCOMMIT: u16 = 0x0002;
pub const SERVER_STATUS_LAST_ROW_SENT: u16 = 0x0080;

pub const COM_QUIT: u8 = 0x01;
pub const COM_INIT_DB: u8 = 0x02;
pub const COM_QUERY: u8 = 0x03;
// > SHOW COLUMNS FROM t;
pub const COM_FIELD_LIST: u8 = 0x04;
// > SHOW STATUS;
pub const COM_STATISTICS: u8 = 0x09;
pub const COM_PING: u8 = 0x0E;
pub const COM_CHANGE_USER: u8 = 0x11;
pub const COM_SET_OPTION: u8 = 0x1B;
pub const COM_RESET_CONNECTION: u8 = 0x1F;

pub const MYSQL_TYPE_TINY: u8 = 0x01;
pub const MYSQL_TYPE_SHORT: u8 = 0x02;
pub const MYSQL_TYPE_LONG: u8 = 0x03;
pub const MYSQL_TYPE_FLOAT: u8 = 0x04;
pub const MYSQL_TYPE_DOUBLE: u8 = 0x05;
pub const MYSQL_TYPE_LONGLONG: u8 = 0x08;
pub const MYSQL_TYPE_DATE: u8 = 0x0A;
pub const MYSQL_TYPE_DATETIME: u8 = 0x0C;
pub const MYSQL_TYPE_TIMESTAMP: u8 = 0x07;
pub const MYSQL_TYPE_JSON: u8 = 0xF5;
pub const MYSQL_TYPE_NEWDECIMAL: u8 = 0xF6;
pub const MYSQL_TYPE_BLOB: u8 = 0xFC;
pub const MYSQL_TYPE_VAR_STRING: u8 = 0xFD;
pub const MYSQL_TYPE_STRING: u8 = 0xFE;

pub const NOT_NULL_FLAG: u16 = 1;
pub const PRI_KEY_FLAG: u16 = 2;
pub const BLOB_FLAG: u16 = 16;
pub const BINARY_FLAG: u16 = 128;
pub const AUTO_INCREMENT_FLAG: u16 = 512;
pub const TIMESTAMP_FLAG: u16 = 1024;
pub const NUM_FLAG: u16 = 32768;

pub const CHARSET_UTF8MB4: u16 = 45;
pub const CHARSET_BINARY: u16 = 63;

pub const AUTH_PLUGIN: &str = "mysql_native_password";
pub const SERVER_VERSION: &str = "8.0.36-tiny_sql";
pub const MAX_PACKET_SIZE: usize = 0xFF_FFFF;

#[derive(Debug)]
pub struct ProtocolError(pub String);

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for ProtocolError {}

pub fn write_lenenc_int(value: u64) -> Vec<u8> {
    if value < 251 {
        vec![value as u8]
    } else if value < (1 << 16) {
        let mut b = vec![0xFC];
        b.extend_from_slice(&(value as u16).to_le_bytes());
        b
    } else if value < (1 << 24) {
        let mut b = vec![0xFD];
        b.extend_from_slice(&(value as u32).to_le_bytes()[..3]);
        b
    } else {
        let mut b = vec![0xFE];
        b.extend_from_slice(&value.to_le_bytes());
        b
    }
}

pub fn write_lenenc_str(data: &[u8]) -> Vec<u8> {
    let mut b = write_lenenc_int(data.len() as u64);
    b.extend_from_slice(data);
    b
}

pub fn write_null_str(data: &[u8]) -> Vec<u8> {
    let mut b = data.to_vec();
    b.push(0);
    b
}

struct ByteReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> ByteReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }
    fn read(&mut self, n: usize) -> Result<&'a [u8], ProtocolError> {
        if self.pos + n > self.data.len() {
            return Err(ProtocolError("truncated packet".into()));
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn read_u8(&mut self) -> Result<u8, ProtocolError> {
        Ok(self.read(1)?[0])
    }
    fn read_u16(&mut self) -> Result<u16, ProtocolError> {
        Ok(u16::from_le_bytes(self.read(2)?.try_into().unwrap()))
    }
    fn read_u32(&mut self) -> Result<u32, ProtocolError> {
        Ok(u32::from_le_bytes(self.read(4)?.try_into().unwrap()))
    }
    fn read_null_str(&mut self) -> &'a [u8] {
        if let Some(rel) = self.data[self.pos..].iter().position(|&b| b == 0) {
            let s = &self.data[self.pos..self.pos + rel];
            self.pos += rel + 1;
            s
        } else {
            let s = &self.data[self.pos..];
            self.pos = self.data.len();
            s
        }
    }
    fn read_lenenc_int(&mut self) -> Result<Option<u64>, ProtocolError> {
        if self.remaining() == 0 {
            return Err(ProtocolError("truncated length-encoded int".into()));
        }
        let first = self.read_u8()?;
        Ok(match first {
            0xFB => None,
            0xFC => Some(self.read_u16()? as u64),
            0xFD => {
                let b = self.read(3)?;
                Some(u32::from_le_bytes([b[0], b[1], b[2], 0]) as u64)
            }
            0xFE => {
                let b = self.read(8)?;
                Some(u64::from_le_bytes(b.try_into().unwrap()))
            }
            n => Some(n as u64),
        })
    }
    fn read_lenenc_str(&mut self) -> Result<Option<&'a [u8]>, ProtocolError> {
        match self.read_lenenc_int()? {
            None => Ok(None),
            Some(n) => Ok(Some(self.read(n as usize)?)),
        }
    }
}

fn recvall<R: Read>(r: &mut R, n: usize) -> io::Result<Vec<u8>> {
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf)?;
    Ok(buf)
}

pub struct PacketIO<S> {
    pub stream: S,
    pub seq: u8,
}

impl<S: Read + Write> PacketIO<S> {
    pub fn new(stream: S) -> Self {
        Self { stream, seq: 0 }
    }

    pub fn read_packet(&mut self) -> io::Result<Vec<u8>> {
        let header = recvall(&mut self.stream, 4)?;
        let mut length = u32::from_le_bytes([header[0], header[1], header[2], 0]) as usize;
        self.seq = header[3];
        let mut payload = if length == 0 {
            Vec::new()
        } else {
            recvall(&mut self.stream, length)?
        };
        while length == MAX_PACKET_SIZE {
            let header = recvall(&mut self.stream, 4)?;
            length = u32::from_le_bytes([header[0], header[1], header[2], 0]) as usize;
            self.seq = header[3];
            if length > 0 {
                payload.extend(recvall(&mut self.stream, length)?);
            }
        }
        self.seq = self.seq.wrapping_add(1);
        Ok(payload)
    }

    pub fn write_packet(&mut self, payload: &[u8]) -> io::Result<()> {
        let mut offset = 0;
        loop {
            let end = (offset + MAX_PACKET_SIZE).min(payload.len());
            let chunk = &payload[offset..end];
            let mut header = (chunk.len() as u32).to_le_bytes().to_vec();
            header.truncate(3);
            header.push(self.seq);
            self.stream.write_all(&header)?;
            self.stream.write_all(chunk)?;
            self.seq = self.seq.wrapping_add(1);
            offset = end;
            if chunk.len() < MAX_PACKET_SIZE {
                break;
            }
            if offset >= payload.len() {
                let header = [0, 0, 0, self.seq];
                self.stream.write_all(&header)?;
                self.seq = self.seq.wrapping_add(1);
                break;
            }
        }
        Ok(())
    }
}

pub fn build_handshake(connection_id: u32, scramble: &[u8; 20]) -> Vec<u8> {
    let caps = SERVER_CAPABILITIES;
    let mut buf = Vec::new();
    buf.push(0x0A);
    buf.extend(write_null_str(SERVER_VERSION.as_bytes()));
    buf.extend_from_slice(&connection_id.to_le_bytes());
    buf.extend_from_slice(&scramble[..8]);
    buf.push(0x00);
    buf.extend_from_slice(&(caps as u16).to_le_bytes());
    buf.push(CHARSET_UTF8MB4 as u8);
    buf.extend_from_slice(&SERVER_STATUS_AUTOCOMMIT.to_le_bytes());
    buf.extend_from_slice(&((caps >> 16) as u16).to_le_bytes());
    buf.push(21);
    buf.extend_from_slice(&[0u8; 10]);
    buf.extend_from_slice(&scramble[8..]);
    buf.push(0x00);
    buf.extend(write_null_str(AUTH_PLUGIN.as_bytes()));
    buf
}

#[derive(Debug, Default)]
pub struct HandshakeResponse {
    pub capabilities: u32,
    pub username: String,
    pub database: Option<String>,
}

pub fn parse_handshake_response(payload: &[u8]) -> Result<HandshakeResponse, ProtocolError> {
    let mut r = ByteReader::new(payload);
    if r.remaining() < 32 {
        return Err(ProtocolError("handshake response too short".into()));
    }
    let caps = r.read_u32()?;
    let _max_packet = r.read_u32()?;
    let _charset = r.read_u8()?;
    r.read(23)?;
    let username = String::from_utf8_lossy(r.read_null_str()).into_owned();

    if caps & CLIENT_PLUGIN_AUTH_LENENC_CLIENT_DATA != 0 {
        let _ = r.read_lenenc_str()?;
    } else if caps & CLIENT_SECURE_CONNECTION != 0 {
        let n = r.read_u8()? as usize;
        if n > 0 {
            let _ = r.read(n)?;
        }
    } else {
        let _ = r.read_null_str();
    }

    let mut database = None;
    if caps & CLIENT_CONNECT_WITH_DB != 0 && r.remaining() > 0 {
        let db = String::from_utf8_lossy(r.read_null_str()).into_owned();
        if !db.is_empty() {
            database = Some(db);
        }
    }
    if caps & CLIENT_PLUGIN_AUTH != 0 && r.remaining() > 0 {
        let _ = r.read_null_str();
    }
    if caps & CLIENT_CONNECT_ATTRS != 0 && r.remaining() > 0 {
        let n = r.read_lenenc_int()?.unwrap_or(0) as usize;
        let end = r.pos + n;
        while r.pos < end {
            if r.read_lenenc_str()?.is_none() {
                break;
            }
            if r.read_lenenc_str()?.is_none() {
                break;
            }
        }
    }
    if caps & CLIENT_ZSTD_COMPRESSION_ALGORITHM != 0 && r.remaining() > 0 {
        let _ = r.read_u8()?;
    }
    Ok(HandshakeResponse {
        capabilities: caps,
        username,
        database,
    })
}

pub fn build_ok(affected_rows: u64, last_insert_id: u64, status_flags: u16, info: &str) -> Vec<u8> {
    let mut buf = vec![0x00];
    buf.extend(write_lenenc_int(affected_rows));
    buf.extend(write_lenenc_int(last_insert_id));
    buf.extend_from_slice(&status_flags.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    if !info.is_empty() {
        buf.extend(info.as_bytes());
    }
    buf
}

pub fn build_err(code: u16, message: &str, sqlstate: &str) -> Vec<u8> {
    let state = format!("{sqlstate:5.5}");
    let mut buf = vec![0xFF];
    buf.extend_from_slice(&code.to_le_bytes());
    buf.push(b'#');
    buf.extend(state.as_bytes());
    buf.extend(message.as_bytes());
    buf
}

pub fn build_eof(status_flags: u16) -> Vec<u8> {
    let mut buf = vec![0xFE];
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&status_flags.to_le_bytes());
    buf
}

#[derive(Clone, Debug)]
pub struct ColumnDef {
    pub name: String,
    pub type_code: u8,
    pub table: String,
    pub schema: String,
    pub org_name: String,
    pub org_table: String,
    pub charset: u16,
    pub length: u32,
    pub flags: u16,
    pub decimals: u8,
}

impl ColumnDef {
    pub fn simple(name: &str, type_code: u8, charset: u16, length: u32, flags: u16, decimals: u8) -> Self {
        Self {
            name: name.to_string(),
            type_code,
            table: String::new(),
            schema: String::new(),
            org_name: name.to_string(),
            org_table: String::new(),
            charset,
            length,
            flags,
            decimals,
        }
    }
}

pub fn build_column_def(col: &ColumnDef) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend(write_lenenc_str(b"def"));
    buf.extend(write_lenenc_str(col.schema.as_bytes()));
    buf.extend(write_lenenc_str(col.table.as_bytes()));
    let org_table = if col.org_table.is_empty() {
        &col.table
    } else {
        &col.org_table
    };
    buf.extend(write_lenenc_str(org_table.as_bytes()));
    buf.extend(write_lenenc_str(col.name.as_bytes()));
    let org_name = if col.org_name.is_empty() {
        &col.name
    } else {
        &col.org_name
    };
    buf.extend(write_lenenc_str(org_name.as_bytes()));
    buf.extend(write_lenenc_int(0x0C));
    buf.extend_from_slice(&col.charset.to_le_bytes());
    buf.extend_from_slice(&col.length.to_le_bytes());
    buf.push(col.type_code);
    buf.extend_from_slice(&col.flags.to_le_bytes());
    buf.push(col.decimals);
    buf.extend_from_slice(&[0x00, 0x00]);
    buf
}

pub fn build_text_row(values: &[Value]) -> Vec<u8> {
    let mut buf = Vec::new();
    for v in values {
        match v.as_display_bytes() {
            None => buf.push(0xFB),
            Some(data) => buf.extend(write_lenenc_str(&data)),
        }
    }
    buf
}

/// (type_code, length, flags, decimals, charset)
pub fn mysql_type_for(sql_type: &str, length: Option<u32>) -> (u8, u32, u16, u8, u16) {
    let key = sql_type.to_ascii_uppercase();
    let (type_code, default_len, flags, decimals, charset) = match key.as_str() {
        "INT" | "INTEGER" => (MYSQL_TYPE_LONG, 11, NUM_FLAG, 0, CHARSET_BINARY),
        "TINYINT" => (MYSQL_TYPE_TINY, 4, NUM_FLAG, 0, CHARSET_BINARY),
        "SMALLINT" => (MYSQL_TYPE_SHORT, 6, NUM_FLAG, 0, CHARSET_BINARY),
        "BIGINT" => (MYSQL_TYPE_LONGLONG, 20, NUM_FLAG, 0, CHARSET_BINARY),
        "FLOAT" => (MYSQL_TYPE_FLOAT, 12, NUM_FLAG, 31, CHARSET_BINARY),
        "DOUBLE" | "REAL" => (MYSQL_TYPE_DOUBLE, 22, NUM_FLAG, 31, CHARSET_BINARY),
        "DECIMAL" | "NUMERIC" => (MYSQL_TYPE_NEWDECIMAL, 10, NUM_FLAG, 0, CHARSET_BINARY),
        "VARCHAR" => (MYSQL_TYPE_VAR_STRING, 255, 0, 0, CHARSET_UTF8MB4),
        "CHAR" => (MYSQL_TYPE_STRING, 1, 0, 0, CHARSET_UTF8MB4),
        "TEXT" => (MYSQL_TYPE_BLOB, 65535, BLOB_FLAG, 0, CHARSET_UTF8MB4),
        "BLOB" => (MYSQL_TYPE_BLOB, 65535, BLOB_FLAG | BINARY_FLAG, 0, CHARSET_BINARY),
        "JSON" => (MYSQL_TYPE_JSON, u32::MAX, BLOB_FLAG, 0, CHARSET_UTF8MB4),
        "DATE" => (MYSQL_TYPE_DATE, 10, BINARY_FLAG, 0, CHARSET_BINARY),
        "DATETIME" => (MYSQL_TYPE_DATETIME, 19, BINARY_FLAG, 0, CHARSET_BINARY),
        "TIMESTAMP" => (
            MYSQL_TYPE_TIMESTAMP,
            19,
            BINARY_FLAG | TIMESTAMP_FLAG,
            0,
            CHARSET_BINARY,
        ),
        "BOOL" | "BOOLEAN" => (MYSQL_TYPE_TINY, 1, NUM_FLAG, 0, CHARSET_BINARY),
        _ => (MYSQL_TYPE_VAR_STRING, 255, 0, 0, CHARSET_UTF8MB4),
    };
    let mut col_len = length.unwrap_or(default_len);
    if matches!(key.as_str(), "VARCHAR" | "CHAR") {
        if let Some(l) = length {
            col_len = l.saturating_mul(4);
        }
    }
    (type_code, col_len, flags, decimals, charset)
}

pub fn send_resultset<S: Read + Write>(
    io: &mut PacketIO<S>,
    columns: &[ColumnDef],
    rows: &[Vec<Value>],
    status_flags: u16,
) -> io::Result<()> {
    io.write_packet(&write_lenenc_int(columns.len() as u64))?;
    for col in columns {
        io.write_packet(&build_column_def(col))?;
    }
    io.write_packet(&build_eof(status_flags))?;
    for row in rows {
        io.write_packet(&build_text_row(row))?;
    }
    io.write_packet(&build_eof(status_flags | SERVER_STATUS_LAST_ROW_SENT))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handshake_not_empty() {
        let pkt = build_handshake(1, &[7u8; 20]);
        assert_eq!(pkt[0], 0x0A);
        assert!(pkt.windows(AUTH_PLUGIN.len()).any(|w| w == AUTH_PLUGIN.as_bytes()));
    }

    #[test]
    fn ok_err_eof() {
        assert_eq!(build_ok(0, 0, SERVER_STATUS_AUTOCOMMIT, "")[0], 0x00);
        assert_eq!(build_err(1064, "x", "42000")[0], 0xFF);
        assert_eq!(build_eof(SERVER_STATUS_AUTOCOMMIT)[0], 0xFE);
    }
}
