//! TCP server speaking the MySQL client/server protocol.

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::thread;

use crate::engine::{default_variables, Engine, QueryResult, SqlError};
use crate::protocol::{
    build_err, build_handshake, build_ok, mysql_type_for, parse_handshake_response, send_resultset,
    ColumnDef, PacketIO, COM_CHANGE_USER, COM_FIELD_LIST, COM_INIT_DB, COM_PING, COM_QUERY, COM_QUIT,
    COM_RESET_CONNECTION, COM_SET_OPTION, COM_STATISTICS, SERVER_STATUS_AUTOCOMMIT, SERVER_VERSION,
};
use crate::value::Value;

static CONNECTION_IDS: AtomicU32 = AtomicU32::new(1);

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

struct Session {
    engine: Arc<Engine>,
    connection_id: u32,
    user: String,
    database: String,
    variables: std::collections::BTreeMap<String, Value>,
    last_insert_id: i64,
    status: u16,
}

impl Session {
    fn new(engine: Arc<Engine>, connection_id: u32, user: String, database: Option<String>) -> Self {
        let db = database.unwrap_or_else(|| engine.default_db.clone());
        let port = engine.port;
        Self {
            engine,
            connection_id,
            user,
            database: db,
            variables: default_variables(port),
            last_insert_id: 0,
            status: SERVER_STATUS_AUTOCOMMIT,
        }
    }

    fn reset(&mut self) {
        self.database = self.engine.default_db.clone();
        self.variables = default_variables(self.engine.port);
        self.last_insert_id = 0;
        self.status = SERVER_STATUS_AUTOCOMMIT;
    }

    fn run(&mut self, query: &str) -> Result<QueryResult, SqlError> {
        if log_enabled() {
            eprintln!(
                "[{}] {}",
                self.connection_id,
                query.replace('\n', " ").chars().take(500).collect::<String>()
            );
        }
        let out = self.engine.execute(
            query,
            Some(&self.database),
            &mut self.variables,
            self.connection_id,
            &self.user,
            self.last_insert_id,
        )?;
        if let Some(db) = out.session_db {
            self.database = db;
        }
        self.last_insert_id = out.last_insert_id;
        Ok(out.result)
    }
}

fn log_enabled() -> bool {
    std::env::var("TINY_SQL_VERBOSE").ok().as_deref() == Some("1")
}

fn result_to_columns(result: &QueryResult) -> Vec<ColumnDef> {
    result
        .columns
        .iter()
        .map(|c| {
            let (type_code, col_len, flags, decimals, charset) =
                mysql_type_for(&c.type_name, c.length);
            ColumnDef::simple(&c.name, type_code, charset, col_len, flags, decimals)
        })
        .collect()
}

fn random_scramble() -> [u8; 20] {
    let mut buf = [0u8; 20];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut buf);
    } else {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(1);
        for (i, b) in buf.iter_mut().enumerate() {
            *b = ((t >> ((i % 8) * 8)) as u8).wrapping_add(i as u8);
        }
    }
    buf
}

fn handle_client(stream: TcpStream, engine: Arc<Engine>, verbose: bool) {
    let addr = stream.peer_addr().ok();
    let mut io = PacketIO::new(stream);
    let conn_id = CONNECTION_IDS.fetch_add(1, Ordering::Relaxed);
    let scramble = random_scramble();
    if let Err(e) = serve_conn(&mut io, engine, conn_id, scramble, verbose, addr) {
        if verbose {
            eprintln!("connection {addr:?} ended: {e}");
        }
    }
}

fn serve_conn<S: Read + Write>(
    io: &mut PacketIO<S>,
    engine: Arc<Engine>,
    conn_id: u32,
    scramble: [u8; 20],
    verbose: bool,
    addr: Option<std::net::SocketAddr>,
) -> io::Result<()> {
    io.seq = 0;
    io.write_packet(&build_handshake(conn_id, &scramble))?;
    let payload = io.read_packet()?;
    if payload.is_empty() {
        return Ok(());
    }
    let hs = parse_handshake_response(&payload).map_err(|e| {
        io::Error::new(io::ErrorKind::InvalidData, e.0)
    })?;
    let mut session = Session::new(
        engine.clone(),
        conn_id,
        if hs.username.is_empty() {
            "root".into()
        } else {
            hs.username
        },
        hs.database.clone(),
    );
    if let Some(db) = hs.database {
        if !engine.has_database(&db) {
            io.write_packet(&build_err(1049, &format!("Unknown database '{db}'"), "42000"))?;
            return Ok(());
        }
        session.database = db.to_ascii_lowercase();
    }
    io.write_packet(&build_ok(0, 0, session.status, ""))?;
    if verbose {
        eprintln!(
            "connected {addr:?} as {} id={conn_id} db={}",
            session.user, session.database
        );
    }
    command_loop(io, &mut session)
}

fn command_loop<S: Read + Write>(io: &mut PacketIO<S>, session: &mut Session) -> io::Result<()> {
    loop {
        let payload = match io.read_packet() {
            Ok(p) => p,
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e),
        };
        if payload.is_empty() {
            return Ok(());
        }
        let cmd = payload[0];
        let data = &payload[1..];
        match cmd {
            COM_QUIT => return Ok(()),
            COM_PING => io.write_packet(&build_ok(0, 0, session.status, ""))?,
            COM_RESET_CONNECTION | COM_CHANGE_USER => {
                session.reset();
                io.write_packet(&build_ok(0, 0, session.status, ""))?;
            }
            COM_SET_OPTION => io.write_packet(&build_ok(0, 0, session.status, ""))?,
            COM_INIT_DB => {
                let db = String::from_utf8_lossy(data.split(|b| *b == 0).next().unwrap_or(data))
                    .into_owned();
                if session.engine.has_database(&db) {
                    session.database = db.to_ascii_lowercase();
                    io.write_packet(&build_ok(0, 0, session.status, "Database changed"))?;
                } else {
                    io.write_packet(&build_err(
                        1049,
                        &format!("Unknown database '{db}'"),
                        "42000",
                    ))?;
                }
            }
            COM_QUERY => {
                let query = String::from_utf8_lossy(data).into_owned();
                handle_query(io, session, &query)?;
            }
            COM_FIELD_LIST => handle_field_list(io, session, data)?,
            COM_STATISTICS => {
                let stats = b"Uptime: 1  Threads: 1  Questions: 1  Slow queries: 0  Opens: 1  Flush tables: 1  Open tables: 1  Queries per second avg: 0.000";
                io.write_packet(stats)?;
            }
            other => {
                io.write_packet(&build_err(1047, &format!("Unknown command {other}"), "08S01"))?;
            }
        }
    }
}

fn handle_query<S: Read + Write>(io: &mut PacketIO<S>, session: &mut Session, query: &str) -> io::Result<()> {
    let query = query.trim();
    if query.is_empty() {
        return io.write_packet(&build_ok(0, 0, session.status, ""));
    }
    match session.run(query) {
        Ok(result) if result.is_resultset => {
            let cols = result_to_columns(&result);
            send_resultset(io, &cols, &result.rows, session.status)
        }
        Ok(result) => io.write_packet(&build_ok(
            result.affected_rows,
            result.last_insert_id as u64,
            session.status,
            &result.message,
        )),
        Err(e) => io.write_packet(&build_err(e.code, &e.message, &e.sqlstate)),
    }
}

fn handle_field_list<S: Read + Write>(io: &mut PacketIO<S>, session: &mut Session, data: &[u8]) -> io::Result<()> {
    let table = String::from_utf8_lossy(data.split(|b| *b == 0).next().unwrap_or(data)).into_owned();
    match session.engine.table_meta(&session.database, &table) {
        Ok((schema, tname, columns)) => {
            let cols: Vec<ColumnDef> = columns
                .into_iter()
                .map(|c| {
                    let (type_code, col_len, mut flags, decimals, charset) =
                        mysql_type_for(&c.type_name, c.length);
                    if c.not_null {
                        flags |= 1;
                    }
                    if c.primary_key {
                        flags |= 2;
                    }
                    if c.auto_increment {
                        flags |= 512;
                    }
                    ColumnDef {
                        name: c.name.clone(),
                        type_code,
                        table: tname.clone(),
                        schema: schema.clone(),
                        org_name: c.name,
                        org_table: tname.clone(),
                        charset,
                        length: col_len,
                        flags,
                        decimals,
                    }
                })
                .collect();
            send_resultset(io, &cols, &[], session.status)
        }
        Err(e) => io.write_packet(&build_err(e.code, &e.message, &e.sqlstate)),
    }
}

pub fn serve_forever(host: &str, port: u16, engine: Arc<Engine>, verbose: bool) -> io::Result<()> {
    let listener = TcpListener::bind((host, port))?;
    listener.set_nonblocking(false)?;
    eprintln!(
        "tiny_sql {VERSION} listening on {host}:{port}  (mysql -h {host} -P {port} -u root)"
    );
    eprintln!(
        "server version {SERVER_VERSION}  default database 'tiny'  data={}",
        engine
            .data_dir_display()
    );
    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let _ = stream.set_nodelay(true);
                let engine = engine.clone();
                thread::spawn(move || handle_client(stream, engine, verbose));
            }
            Err(e) => {
                if verbose {
                    eprintln!("accept error: {e}");
                }
            }
        }
    }
    Ok(())
}
