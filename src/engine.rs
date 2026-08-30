//! In-memory catalog, expression evaluation, and SQL execution.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::json::Json;
use crate::protocol::SERVER_VERSION;
use crate::sql::{parse_sql, ColumnDef as AstColumn, Expr, ParseError, Statement};
use crate::value::{as_intish, cmp_values, like_match, to_number, truthy, Value};

const AGG_FUNCS: &[&str] = &["COUNT", "SUM", "AVG", "MIN", "MAX"];

#[derive(Debug)]
pub struct SqlError {
    pub message: String,
    pub code: u16,
    pub sqlstate: String,
}

impl SqlError {
    pub fn new(message: impl Into<String>, code: u16, sqlstate: &str) -> Self {
        Self {
            message: message.into(),
            code,
            sqlstate: sqlstate.to_string(),
        }
    }
}

impl std::fmt::Display for SqlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for SqlError {}

#[derive(Clone, Debug)]
pub struct Column {
    pub name: String,
    pub type_name: String,
    pub length: Option<u32>,
    pub primary_key: bool,
    pub auto_increment: bool,
    pub not_null: bool,
    pub unique: bool,
    pub default: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct Table {
    pub name: String,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Value>>,
    pub auto_inc: i64,
}

impl Table {
    pub fn col_index(&self, name: &str) -> Result<usize, SqlError> {
        let lname = name.to_ascii_lowercase();
        self.columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(&lname))
            .ok_or_else(|| {
                SqlError::new(
                    format!("Unknown column '{name}' in '{}'", self.name),
                    1054,
                    "42S22",
                )
            })
    }

    pub fn row_map(&self, row: &[Value]) -> HashMap<String, Value> {
        self.columns
            .iter()
            .enumerate()
            .map(|(i, c)| (c.name.clone(), row.get(i).cloned().unwrap_or(Value::Null)))
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct Database {
    pub name: String,
    pub tables: HashMap<String, Table>,
}

impl Database {
    pub fn get_table(&self, name: &str) -> Result<&Table, SqlError> {
        self.tables
            .get(&name.to_ascii_lowercase())
            .ok_or_else(|| {
                SqlError::new(
                    format!("Table '{}.{}' doesn't exist", self.name, name),
                    1146,
                    "42S02",
                )
            })
    }

    pub fn get_table_mut(&mut self, name: &str) -> Result<&mut Table, SqlError> {
        let key = name.to_ascii_lowercase();
        let dbn = self.name.clone();
        self.tables.get_mut(&key).ok_or_else(|| {
            SqlError::new(format!("Table '{dbn}.{name}' doesn't exist"), 1146, "42S02")
        })
    }
}

pub fn default_variables(port: u16) -> BTreeMap<String, Value> {
    let mut m = BTreeMap::new();
    let put = |m: &mut BTreeMap<String, Value>, k: &str, v: Value| {
        m.insert(k.to_string(), v);
    };
    put(&mut m, "version", Value::Str(SERVER_VERSION.into()));
    put(
        &mut m,
        "version_comment",
        Value::Str("tiny_sql (MySQL-compatible)".into()),
    );
    put(&mut m, "version_compile_os", Value::Str("Linux".into()));
    put(&mut m, "version_compile_machine", Value::Str("x86_64".into()));
    for k in [
        "character_set_client",
        "character_set_connection",
        "character_set_results",
        "character_set_server",
        "character_set_database",
        "character_set_system",
    ] {
        put(&mut m, k, Value::Str("utf8mb4".into()));
    }
    for k in ["collation_connection", "collation_server", "collation_database"] {
        put(&mut m, k, Value::Str("utf8mb4_general_ci".into()));
    }
    put(&mut m, "auto_increment_increment", Value::Int(1));
    put(&mut m, "auto_increment_offset", Value::Int(1));
    put(&mut m, "license", Value::Str("MIT".into()));
    put(&mut m, "hostname", Value::Str("localhost".into()));
    put(&mut m, "port", Value::Int(port as i64));
    put(&mut m, "max_allowed_packet", Value::Int(67108864));
    put(&mut m, "net_buffer_length", Value::Int(16384));
    put(
        &mut m,
        "sql_mode",
        Value::Str("STRICT_TRANS_TABLES,NO_ENGINE_SUBSTITUTION".into()),
    );
    put(&mut m, "lower_case_table_names", Value::Int(1));
    put(&mut m, "transaction_isolation", Value::Str("REPEATABLE-READ".into()));
    put(&mut m, "tx_isolation", Value::Str("REPEATABLE-READ".into()));
    put(&mut m, "init_connect", Value::Str(String::new()));
    put(&mut m, "interactive_timeout", Value::Int(28800));
    put(&mut m, "wait_timeout", Value::Int(28800));
    put(&mut m, "net_write_timeout", Value::Int(60));
    put(&mut m, "net_read_timeout", Value::Int(30));
    put(&mut m, "system_time_zone", Value::Str("UTC".into()));
    put(&mut m, "time_zone", Value::Str("SYSTEM".into()));
    put(&mut m, "autocommit", Value::Int(1));
    put(&mut m, "sql_auto_is_null", Value::Int(0));
    put(&mut m, "query_cache_size", Value::Int(0));
    put(&mut m, "query_cache_type", Value::Str("OFF".into()));
    put(&mut m, "have_ssl", Value::Str("NO".into()));
    put(&mut m, "have_openssl", Value::Str("NO".into()));
    put(&mut m, "default_storage_engine", Value::Str("MEMORY".into()));
    put(&mut m, "storage_engine", Value::Str("MEMORY".into()));
    put(&mut m, "foreign_key_checks", Value::Int(1));
    put(&mut m, "unique_checks", Value::Int(1));
    m
}

#[derive(Clone)]
pub struct EvalContext {
    pub row: HashMap<String, Value>,
    pub variables: BTreeMap<String, Value>,
    pub database: Option<String>,
    pub last_insert_id: i64,
    pub connection_id: u32,
    pub user: String,
}

impl EvalContext {
    fn lookup(&self, name: &str, table: Option<&str>) -> Result<Value, SqlError> {
        if let Some(t) = table {
            let key = format!("{t}.{name}");
            if let Some(v) = self.row.get(&key) {
                return Ok(v.clone());
            }
        }
        let lname = name.to_ascii_lowercase();
        for (k, v) in &self.row {
            if k.eq_ignore_ascii_case(&lname) || k.to_ascii_lowercase().ends_with(&format!(".{lname}")) {
                return Ok(v.clone());
            }
        }
        Err(SqlError::new(format!("Unknown column '{name}'"), 1054, "42S22"))
    }
}

fn lookup_variable(name: &str, variables: &BTreeMap<String, Value>) -> Value {
    let mut raw = name.trim_start_matches('@').to_ascii_lowercase();
    for prefix in ["session.", "global.", "local."] {
        if let Some(rest) = raw.strip_prefix(prefix) {
            raw = rest.to_string();
            break;
        }
    }
    variables.get(&raw).cloned().unwrap_or(Value::Null)
}

fn is_agg_name(name: &str) -> bool {
    AGG_FUNCS.iter().any(|n| n.eq_ignore_ascii_case(name))
}

pub fn unwrap_expr(expr: &Expr) -> &Expr {
    match expr {
        Expr::Alias { expr, .. } => unwrap_expr(expr),
        other => other,
    }
}

pub fn expr_name(expr: &Expr) -> String {
    match expr {
        Expr::Alias { name, .. } => name.clone(),
        Expr::ColumnRef { name, .. } => name.clone(),
        Expr::Star { .. } => "*".into(),
        Expr::VariableRef(n) => format!("@@{n}"),
        Expr::FuncCall { name, args, star } => {
            if *star {
                format!("{name}(*)")
            } else {
                let inner: Vec<String> = args.iter().map(expr_name).collect();
                format!("{name}({})", inner.join(", "))
            }
        }
        Expr::Literal(Value::Null) => "NULL".into(),
        Expr::Literal(v) => v.to_string(),
        Expr::BinaryOp { op, left, right } => format!("{}{}{}", expr_name(left), op, expr_name(right)),
        _ => "expr".into(),
    }
}

pub fn contains_agg(expr: &Expr) -> bool {
    match expr {
        Expr::FuncCall { name, args, .. } => is_agg_name(name) || args.iter().any(contains_agg),
        Expr::Alias { expr, .. } => contains_agg(expr),
        Expr::BinaryOp { left, right, .. } => contains_agg(left) || contains_agg(right),
        Expr::UnaryOp { operand, .. } => contains_agg(operand),
        Expr::IsNull { expr, .. } | Expr::Like { expr, .. } => contains_agg(expr),
        Expr::InList { expr, values, .. } => contains_agg(expr) || values.iter().any(contains_agg),
        Expr::Between { expr, low, high, .. } => {
            contains_agg(expr) || contains_agg(low) || contains_agg(high)
        }
        _ => false,
    }
}

fn now_parts() -> (u64, u64, u64, u64, u64, u64) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    // crude UTC breakdown
    let days = secs / 86400;
    let rem = secs % 86400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    // civil from days since epoch
    let z = days as i64 + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y as u64, m, d, hour, min, sec)
}

fn now_datetime() -> String {
    let (y, m, d, h, mi, s) = now_parts();
    format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}:{s:02}")
}

fn now_date() -> String {
    let (y, m, d, _, _, _) = now_parts();
    format!("{y:04}-{m:02}-{d:02}")
}

fn now_time() -> String {
    let (_, _, _, h, mi, s) = now_parts();
    format!("{h:02}:{mi:02}:{s:02}")
}

pub fn eval_expr(expr: &Expr, ctx: &EvalContext) -> Result<Value, SqlError> {
    match expr {
        Expr::Literal(v) => Ok(v.clone()),
        Expr::ColumnRef { name, table } => ctx.lookup(name, table.as_deref()),
        Expr::VariableRef(n) => Ok(lookup_variable(n, &ctx.variables)),
        Expr::Alias { expr, .. } => eval_expr(expr, ctx),
        Expr::Star { .. } => Err(SqlError::new("'*' is not valid in this context", 1064, "42000")),
        Expr::UnaryOp { op, operand } => {
            let v = eval_expr(operand, ctx)?;
            match op.as_str() {
                "-" => match to_number(&v) {
                    None => Ok(Value::Null),
                    Some(n) if n == (n as i64) as f64 => Ok(Value::Int(-(n as i64))),
                    Some(n) => Ok(Value::Float(-n)),
                },
                "NOT" => Ok(Value::Int(if truthy(&v) { 0 } else { 1 })),
                _ => Ok(v),
            }
        }
        Expr::BinaryOp { op, left, right } => eval_binary(op, left, right, ctx),
        Expr::IsNull { expr, negated } => {
            let v = eval_expr(expr, ctx)?;
            let is_n = matches!(v, Value::Null);
            let ok = if *negated { !is_n } else { is_n };
            Ok(Value::Int(if ok { 1 } else { 0 }))
        }
        Expr::InList { expr, values, negated } => {
            let v = eval_expr(expr, ctx)?;
            if matches!(v, Value::Null) {
                return Ok(Value::Null);
            }
            let mut found = false;
            let mut saw_null = false;
            for item in values {
                let iv = eval_expr(item, ctx)?;
                if matches!(iv, Value::Null) {
                    saw_null = true;
                    continue;
                }
                if cmp_values(&v, &iv) == Some(0) {
                    found = true;
                    break;
                }
            }
            if found {
                Ok(Value::Int(if *negated { 0 } else { 1 }))
            } else if saw_null {
                Ok(Value::Null)
            } else {
                Ok(Value::Int(if *negated { 1 } else { 0 }))
            }
        }
        Expr::Like { expr, pattern, negated } => {
            let v = eval_expr(expr, ctx)?;
            let p = eval_expr(pattern, ctx)?;
            if matches!(v, Value::Null) || matches!(p, Value::Null) {
                return Ok(Value::Null);
            }
            let ok = like_match(&v.to_string(), &p.to_string());
            let res = if *negated { !ok } else { ok };
            Ok(Value::Int(if res { 1 } else { 0 }))
        }
        Expr::Between {
            expr,
            low,
            high,
            negated,
        } => {
            let v = eval_expr(expr, ctx)?;
            let lo = eval_expr(low, ctx)?;
            let hi = eval_expr(high, ctx)?;
            if matches!(v, Value::Null) || matches!(lo, Value::Null) || matches!(hi, Value::Null) {
                return Ok(Value::Null);
            }
            let c1 = cmp_values(&v, &lo);
            let c2 = cmp_values(&v, &hi);
            if c1.is_none() || c2.is_none() {
                return Ok(Value::Null);
            }
            let ok = c1.unwrap() >= 0 && c2.unwrap() <= 0;
            let res = if *negated { !ok } else { ok };
            Ok(Value::Int(if res { 1 } else { 0 }))
        }
        Expr::FuncCall { .. } => eval_func(expr, ctx),
    }
}

fn eval_binary(op: &str, left: &Expr, right: &Expr, ctx: &EvalContext) -> Result<Value, SqlError> {
    if op == "AND" {
        let l = eval_expr(left, ctx)?;
        if !truthy(&l) {
            return Ok(if matches!(l, Value::Null) {
                Value::Null
            } else {
                Value::Int(0)
            });
        }
        let r = eval_expr(right, ctx)?;
        if matches!(r, Value::Null) {
            return Ok(Value::Null);
        }
        return Ok(Value::Int(if truthy(&r) { 1 } else { 0 }));
    }
    if op == "OR" {
        let l = eval_expr(left, ctx)?;
        if truthy(&l) {
            return Ok(Value::Int(1));
        }
        let r = eval_expr(right, ctx)?;
        if matches!(r, Value::Null) && matches!(l, Value::Null) {
            return Ok(Value::Null);
        }
        return Ok(Value::Int(if truthy(&r) { 1 } else { 0 }));
    }
    let lv = eval_expr(left, ctx)?;
    let rv = eval_expr(right, ctx)?;
    match op {
        "=" | "!=" | "<" | ">" | "<=" | ">=" => {
            let c = match cmp_values(&lv, &rv) {
                None => return Ok(Value::Null),
                Some(c) => c,
            };
            let ok = match op {
                "=" => c == 0,
                "!=" => c != 0,
                "<" => c < 0,
                ">" => c > 0,
                "<=" => c <= 0,
                ">=" => c >= 0,
                _ => false,
            };
            Ok(Value::Int(if ok { 1 } else { 0 }))
        }
        "+" | "-" | "*" | "/" | "%" | "||" => {
            if matches!(lv, Value::Null) || matches!(rv, Value::Null) {
                return Ok(Value::Null);
            }
            if op == "||" {
                return Ok(Value::Str(format!("{lv}{rv}")));
            }
            let ln = match to_number(&lv) {
                None => return Ok(Value::Null),
                Some(n) => n,
            };
            let rn = match to_number(&rv) {
                None => return Ok(Value::Null),
                Some(n) => n,
            };
            let val = match op {
                "+" => ln + rn,
                "-" => ln - rn,
                "*" => ln * rn,
                "/" => {
                    if rn == 0.0 {
                        return Ok(Value::Null);
                    }
                    ln / rn
                }
                "%" => {
                    if rn == 0.0 {
                        return Ok(Value::Null);
                    }
                    ln % rn
                }
                _ => return Err(SqlError::new(format!("unknown operator {op}"), 1064, "42000")),
            };
            if op != "/" && val == (val as i64) as f64 {
                Ok(Value::Int(val as i64))
            } else {
                Ok(Value::Float(val))
            }
        }
        _ => Err(SqlError::new(format!("unknown operator {op}"), 1064, "42000")),
    }
}

fn eval_func(expr: &Expr, ctx: &EvalContext) -> Result<Value, SqlError> {
    let Expr::FuncCall { name, args, star } = expr else {
        return Err(SqlError::new("not a function", 1064, "42000"));
    };
    let name = name.to_ascii_uppercase();
    match name.as_str() {
        "DATABASE" | "SCHEMA" => Ok(ctx
            .database
            .as_ref()
            .map(|s| Value::Str(s.clone()))
            .unwrap_or(Value::Null)),
        "VERSION" => Ok(ctx
            .variables
            .get("version")
            .cloned()
            .unwrap_or(Value::Str(SERVER_VERSION.into()))),
        "USER" | "CURRENT_USER" | "SESSION_USER" | "SYSTEM_USER" => {
            Ok(Value::Str(format!("{}@localhost", ctx.user)))
        }
        "CONNECTION_ID" => Ok(Value::Int(ctx.connection_id as i64)),
        "LAST_INSERT_ID" => Ok(Value::Int(ctx.last_insert_id)),
        "NOW" | "CURRENT_TIMESTAMP" | "LOCALTIME" | "LOCALTIMESTAMP" => {
            Ok(Value::Str(now_datetime()))
        }
        "CURDATE" => Ok(Value::Str(now_date())),
        "CURTIME" => Ok(Value::Str(now_time())),
        _ => {
            let argv: Result<Vec<Value>, _> = args.iter().map(|a| eval_expr(a, ctx)).collect();
            let argv = argv?;
            match name.as_str() {
                "CONCAT" => {
                    if argv.iter().any(|a| matches!(a, Value::Null)) {
                        Ok(Value::Null)
                    } else {
                        Ok(Value::Str(
                            argv.iter().map(|a| a.to_string()).collect::<String>(),
                        ))
                    }
                }
                "IFNULL" => {
                    if argv.len() < 2 {
                        return Err(SqlError::new("IFNULL requires 2 arguments", 1582, "42000"));
                    }
                    Ok(if matches!(argv[0], Value::Null) {
                        argv[1].clone()
                    } else {
                        argv[0].clone()
                    })
                }
                "COALESCE" => Ok(argv
                    .into_iter()
                    .find(|a| !matches!(a, Value::Null))
                    .unwrap_or(Value::Null)),
                "UPPER" | "UCASE" => Ok(match argv.first() {
                    Some(Value::Null) | None => Value::Null,
                    Some(v) => Value::Str(v.to_string().to_uppercase()),
                }),
                "LOWER" | "LCASE" => Ok(match argv.first() {
                    Some(Value::Null) | None => Value::Null,
                    Some(v) => Value::Str(v.to_string().to_lowercase()),
                }),
                "LENGTH" => Ok(match argv.first() {
                    Some(Value::Null) | None => Value::Null,
                    Some(v) => Value::Int(v.to_string().len() as i64),
                }),
                "CHAR_LENGTH" | "CHARACTER_LENGTH" => Ok(match argv.first() {
                    Some(Value::Null) | None => Value::Null,
                    Some(v) => Value::Int(v.to_string().chars().count() as i64),
                }),
                "ABS" => Ok(match argv.first().and_then(to_number) {
                    None => Value::Null,
                    Some(n) if n == (n as i64) as f64 => Value::Int(n.abs() as i64),
                    Some(n) => Value::Float(n.abs()),
                }),
                "ROUND" => {
                    let n = argv.first().and_then(to_number);
                    let d = argv.get(1).and_then(as_intish).unwrap_or(0) as i32;
                    match n {
                        None => Ok(Value::Null),
                        Some(n) => {
                            let f = 10f64.powi(d);
                            Ok(Value::Float((n * f).round() / f))
                        }
                    }
                }
                "IF" => {
                    if argv.len() < 3 {
                        return Err(SqlError::new("IF requires 3 arguments", 1582, "42000"));
                    }
                    Ok(if truthy(&argv[0]) {
                        argv[1].clone()
                    } else {
                        argv[2].clone()
                    })
                }
                "COUNT" => {
                    if *star {
                        Ok(Value::Int(1))
                    } else if argv.is_empty() || matches!(argv[0], Value::Null) {
                        Ok(Value::Int(0))
                    } else {
                        Ok(Value::Int(1))
                    }
                }
                "SUM" | "AVG" | "MIN" | "MAX" => Ok(argv.first().cloned().unwrap_or(Value::Null)),
                _ => Err(SqlError::new(
                    format!("FUNCTION {name} does not exist"),
                    1305,
                    "42000",
                )),
            }
        }
    }
}

fn cast_value(value: &Value, type_name: &str) -> Value {
    if matches!(value, Value::Null) {
        return Value::Null;
    }
    let t = type_name.to_ascii_uppercase();
    match t.as_str() {
        "INT" | "INTEGER" | "TINYINT" | "SMALLINT" | "BIGINT" => {
            Value::Int(as_intish(value).unwrap_or(0))
        }
        "FLOAT" | "DOUBLE" | "REAL" | "DECIMAL" | "NUMERIC" => {
            Value::Float(to_number(value).unwrap_or(0.0))
        }
        "BOOL" | "BOOLEAN" => Value::Int(if truthy(value) { 1 } else { 0 }),
        _ => Value::Str(value.to_string()),
    }
}

#[derive(Clone, Debug)]
pub struct ResultColumn {
    pub name: String,
    pub type_name: String,
    pub length: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct QueryResult {
    pub columns: Vec<ResultColumn>,
    pub rows: Vec<Vec<Value>>,
    pub affected_rows: u64,
    pub last_insert_id: i64,
    pub message: String,
    pub is_resultset: bool,
}

pub struct ExecOutcome {
    pub result: QueryResult,
    pub session_db: Option<String>,
    pub last_insert_id: i64,
}

struct Inner {
    databases: HashMap<String, Database>,
}

pub struct Engine {
    inner: Mutex<Inner>,
    data_dir: Option<PathBuf>,
    pub port: u16,
    pub default_db: String,
}

impl Engine {
    pub fn data_dir_display(&self) -> String {
        match &self.data_dir {
            Some(p) => p.display().to_string(),
            None => "(memory)".into(),
        }
    }

    pub fn new(data_dir: Option<PathBuf>, port: u16) -> Self {
        let mut databases = HashMap::new();
        if let Some(dir) = &data_dir {
            let _ = fs::create_dir_all(dir);
            if let Ok(text) = fs::read_to_string(dir.join("catalog.json")) {
                if let Ok(raw) = crate::json::parse(&text) {
                    databases = load_catalog(&raw);
                }
            }
        }
        let engine = Self {
            inner: Mutex::new(Inner { databases }),
            data_dir,
            port,
            default_db: "tiny".into(),
        };
        {
            let mut g = engine.inner.lock().unwrap();
            if !g.databases.contains_key("tiny") {
                g.databases.insert(
                    "tiny".into(),
                    Database {
                        name: "tiny".into(),
                        tables: HashMap::new(),
                    },
                );
                drop(g);
                engine.save();
            }
        }
        engine
    }

    fn save(&self) {
        let Some(dir) = &self.data_dir else {
            return;
        };
        let g = self.inner.lock().unwrap();
        let mut dbs = std::collections::BTreeMap::new();
        for (k, db) in &g.databases {
            dbs.insert(k.clone(), dump_database(db));
        }
        let mut root = std::collections::BTreeMap::new();
        root.insert("databases".to_string(), Json::Object(dbs));
        let payload = Json::Object(root);
        let tmp = dir.join("catalog.json.tmp");
        if let Ok(mut f) = fs::File::create(&tmp) {
            let _ = f.write_all(payload.to_string().as_bytes());
            let _ = fs::rename(tmp, dir.join("catalog.json"));
        }
    }

    pub fn has_database(&self, name: &str) -> bool {
        self.inner
            .lock()
            .unwrap()
            .databases
            .contains_key(&name.to_ascii_lowercase())
    }

    pub fn table_meta(&self, session_db: &str, table: &str) -> Result<(String, String, Vec<Column>), SqlError> {
        let g = self.inner.lock().unwrap();
        let db = get_db_locked(&g, None, Some(session_db))?;
        let t = db.get_table(table)?;
        Ok((db.name.clone(), t.name.clone(), t.columns.clone()))
    }

    pub fn execute(
        &self,
        query: &str,
        session_db: Option<&str>,
        variables: &mut BTreeMap<String, Value>,
        connection_id: u32,
        user: &str,
        last_insert_id: i64,
    ) -> Result<ExecOutcome, SqlError> {
        let stmt = parse_sql(query).map_err(|e: ParseError| {
            SqlError::new(
                format!("You have an error in your SQL syntax: {}", e.message),
                1064,
                "42000",
            )
        })?;
        let mut g = self.inner.lock().unwrap();
        let out = exec_stmt(
            &mut g,
            &stmt,
            session_db,
            variables,
            connection_id,
            user,
            last_insert_id,
        )?;
        drop(g);
        // persist on mutations
        match &stmt {
            Statement::CreateDatabase { .. }
            | Statement::DropDatabase { .. }
            | Statement::CreateTable { .. }
            | Statement::DropTable { .. }
            | Statement::Insert { .. }
            | Statement::Update { .. }
            | Statement::Delete { .. } => self.save(),
            _ => {}
        }
        Ok(out)
    }
}

fn get_db_locked<'a>(
    inner: &'a Inner,
    name: Option<&str>,
    session_db: Option<&str>,
) -> Result<&'a Database, SqlError> {
    let dbn = name
        .or(session_db)
        .unwrap_or("tiny")
        .to_ascii_lowercase();
    inner
        .databases
        .get(&dbn)
        .ok_or_else(|| SqlError::new(format!("Unknown database '{dbn}'"), 1049, "42000"))
}

fn get_db_locked_mut<'a>(
    inner: &'a mut Inner,
    name: Option<&str>,
    session_db: Option<&str>,
) -> Result<&'a mut Database, SqlError> {
    let dbn = name
        .or(session_db)
        .unwrap_or("tiny")
        .to_ascii_lowercase();
    inner
        .databases
        .get_mut(&dbn)
        .ok_or_else(|| SqlError::new(format!("Unknown database '{dbn}'"), 1049, "42000"))
}

fn exec_stmt(
    inner: &mut Inner,
    stmt: &Statement,
    session_db: Option<&str>,
    variables: &mut BTreeMap<String, Value>,
    connection_id: u32,
    user: &str,
    last_insert_id: i64,
) -> Result<ExecOutcome, SqlError> {
    let session_owned = session_db.map(|s| s.to_string());
    match stmt {
        Statement::Begin | Statement::Commit | Statement::Rollback => Ok(ok_out(session_owned, last_insert_id)),
        Statement::Set { assignments, names } => {
            if let Some(cs) = names {
                variables.insert("character_set_client".into(), Value::Str(cs.clone()));
                variables.insert("character_set_connection".into(), Value::Str(cs.clone()));
                variables.insert("character_set_results".into(), Value::Str(cs.clone()));
            }
            for (name, value) in assignments {
                let mut key = name.trim_start_matches('@').to_ascii_lowercase();
                for prefix in ["session.", "global.", "local."] {
                    if let Some(rest) = key.strip_prefix(prefix) {
                        key = rest.to_string();
                        break;
                    }
                }
                variables.insert(key, value.clone());
            }
            Ok(ok_out(session_owned, last_insert_id))
        }
        Statement::Use { name } => {
            let key = name.to_ascii_lowercase();
            if !inner.databases.contains_key(&key) {
                return Err(SqlError::new(
                    format!("Unknown database '{name}'"),
                    1049,
                    "42000",
                ));
            }
            Ok(ExecOutcome {
                result: QueryResult {
                    message: "Database changed".into(),
                    ..Default::default()
                },
                session_db: Some(key),
                last_insert_id,
            })
        }
        Statement::CreateDatabase { name, if_not_exists } => {
            let key = name.to_ascii_lowercase();
            if inner.databases.contains_key(&key) {
                if *if_not_exists {
                    return Ok(ok_out(session_owned, last_insert_id));
                }
                return Err(SqlError::new(
                    format!("Can't create database '{name}'; database exists"),
                    1007,
                    "HY000",
                ));
            }
            inner.databases.insert(
                key,
                Database {
                    name: name.clone(),
                    tables: HashMap::new(),
                },
            );
            Ok(ExecOutcome {
                result: QueryResult {
                    affected_rows: 1,
                    ..Default::default()
                },
                session_db: session_owned,
                last_insert_id,
            })
        }
        Statement::DropDatabase { name, if_exists } => {
            let key = name.to_ascii_lowercase();
            if !inner.databases.contains_key(&key) {
                if *if_exists {
                    return Ok(ok_out(session_owned, last_insert_id));
                }
                return Err(SqlError::new(
                    format!("Can't drop database '{name}'; database doesn't exist"),
                    1008,
                    "HY000",
                ));
            }
            if key == "tiny" {
                return Err(SqlError::new(
                    "Can't drop default database 'tiny'",
                    1008,
                    "HY000",
                ));
            }
            inner.databases.remove(&key);
            let new_db = if session_owned.as_deref() == Some(key.as_str()) {
                None
            } else {
                session_owned
            };
            Ok(ExecOutcome {
                result: QueryResult {
                    affected_rows: 1,
                    ..Default::default()
                },
                session_db: new_db,
                last_insert_id,
            })
        }
        Statement::CreateTable {
            name,
            columns,
            if_not_exists,
            database,
        } => {
            create_table(inner, name, columns, *if_not_exists, database.as_deref(), session_db)?;
            Ok(ok_out(session_owned, last_insert_id))
        }
        Statement::DropTable {
            name,
            if_exists,
            database,
        } => {
            let db = get_db_locked_mut(inner, database.as_deref(), session_db)?;
            let key = name.to_ascii_lowercase();
            if !db.tables.contains_key(&key) {
                if *if_exists {
                    return Ok(ok_out(session_owned, last_insert_id));
                }
                return Err(SqlError::new(format!("Unknown table '{name}'"), 1051, "42S02"));
            }
            db.tables.remove(&key);
            Ok(ok_out(session_owned, last_insert_id))
        }
        Statement::Insert { .. } => insert_stmt(inner, stmt, session_db, last_insert_id),
        Statement::Update { .. } => {
            update_stmt(inner, stmt, session_db, variables, connection_id, user, last_insert_id)
        }
        Statement::Delete { .. } => {
            delete_stmt(inner, stmt, session_db, variables, connection_id, user, last_insert_id)
        }
        Statement::Show { .. } => {
            let result = show_stmt(inner, stmt, session_db, variables)?;
            Ok(ExecOutcome {
                result,
                session_db: session_owned,
                last_insert_id,
            })
        }
        Statement::Select { .. } => {
            let result = select_stmt(inner, stmt, session_db, variables, connection_id, user, last_insert_id)?;
            Ok(ExecOutcome {
                result,
                session_db: session_owned,
                last_insert_id,
            })
        }
    }
}

fn ok_out(session_db: Option<String>, last_insert_id: i64) -> ExecOutcome {
    ExecOutcome {
        result: QueryResult::default(),
        session_db,
        last_insert_id,
    }
}

fn create_table(
    inner: &mut Inner,
    name: &str,
    columns: &[AstColumn],
    if_not_exists: bool,
    database: Option<&str>,
    session_db: Option<&str>,
) -> Result<(), SqlError> {
    let db = get_db_locked_mut(inner, database, session_db)?;
    let key = name.to_ascii_lowercase();
    if db.tables.contains_key(&key) {
        if if_not_exists {
            return Ok(());
        }
        return Err(SqlError::new(
            format!("Table '{name}' already exists"),
            1050,
            "42S01",
        ));
    }
    if columns.is_empty() {
        return Err(SqlError::new("A table must have at least 1 column", 1113, "42000"));
    }
    let cols: Vec<Column> = columns
        .iter()
        .map(|c| Column {
            name: c.name.clone(),
            type_name: c.type_name.to_ascii_uppercase(),
            length: c.length,
            primary_key: c.primary_key,
            auto_increment: c.auto_increment,
            not_null: c.not_null || c.primary_key,
            unique: c.unique,
            default: c.default.clone(),
        })
        .collect();
    db.tables.insert(
        key,
        Table {
            name: name.to_string(),
            columns: cols,
            rows: Vec::new(),
            auto_inc: 1,
        },
    );
    Ok(())
}

fn row_ctx(
    table: &Table,
    row: &[Value],
    session_db: Option<&str>,
    variables: &BTreeMap<String, Value>,
    connection_id: u32,
    user: &str,
    last_insert_id: i64,
) -> EvalContext {
    EvalContext {
        row: table.row_map(row),
        variables: variables.clone(),
        database: session_db.map(|s| s.to_string()),
        last_insert_id,
        connection_id,
        user: user.to_string(),
    }
}

fn check_keys(table: &Table, row: &[Value], skip_idx: Option<usize>) -> Result<(), SqlError> {
    let pk_idx: Vec<usize> = table
        .columns
        .iter()
        .enumerate()
        .filter(|(_, c)| c.primary_key)
        .map(|(i, _)| i)
        .collect();
    for (ri, existing) in table.rows.iter().enumerate() {
        if Some(ri) == skip_idx {
            continue;
        }
        if !pk_idx.is_empty() && pk_idx.iter().all(|&i| row[i] == existing[i]) {
            return Err(SqlError::new("Duplicate entry for key 'PRIMARY'", 1062, "23000"));
        }
        for (i, col) in table.columns.iter().enumerate() {
            if (col.unique || col.primary_key)
                && !col.primary_key
                && !matches!(row[i], Value::Null)
                && row[i] == existing[i]
            {
                return Err(SqlError::new(
                    format!("Duplicate entry '{}' for key '{}'", row[i], col.name),
                    1062,
                    "23000",
                ));
            }
        }
    }
    Ok(())
}

fn insert_stmt(
    inner: &mut Inner,
    stmt: &Statement,
    session_db: Option<&str>,
    last_insert_id: i64,
) -> Result<ExecOutcome, SqlError> {
    let Statement::Insert {
        table,
        columns,
        rows,
        database,
    } = stmt
    else {
        unreachable!()
    };
    let db = get_db_locked_mut(inner, database.as_deref(), session_db)?;
    let t = db.get_table_mut(table)?;
    let targets: Vec<usize> = if let Some(cols) = columns {
        cols.iter().map(|n| t.col_index(n)).collect::<Result<_, _>>()?
    } else {
        (0..t.columns.len()).collect()
    };
    let mut inserted = 0u64;
    let mut new_id = last_insert_id;
    let ctx = EvalContext {
        row: HashMap::new(),
        variables: BTreeMap::new(),
        database: session_db.map(|s| s.to_string()),
        last_insert_id,
        connection_id: 0,
        user: "root".into(),
    };
    for value_exprs in rows {
        if value_exprs.len() != targets.len() {
            return Err(SqlError::new(
                format!("Column count doesn't match value count at row {}", inserted + 1),
                1136,
                "21S01",
            ));
        }
        let mut row = vec![Value::Null; t.columns.len()];
        for (i, expr) in targets.iter().zip(value_exprs.iter()) {
            row[*i] = eval_expr(expr, &ctx)?;
        }
        for i in 0..t.columns.len() {
            if matches!(row[i], Value::Null) {
                let col = &t.columns[i];
                if col.auto_increment {
                    row[i] = Value::Int(t.auto_inc);
                    t.auto_inc += 1;
                    new_id = as_intish(&row[i]).unwrap_or(new_id);
                } else if let Some(d) = &col.default {
                    row[i] = d.clone();
                } else if col.not_null && !col.primary_key {
                    return Err(SqlError::new(
                        format!("Field '{}' doesn't have a default value", col.name),
                        1364,
                        "HY000",
                    ));
                }
            }
            let ty = t.columns[i].type_name.clone();
            row[i] = cast_value(&row[i], &ty);
        }
        check_keys(t, &row, None)?;
        t.rows.push(row);
        inserted += 1;
    }
    Ok(ExecOutcome {
        result: QueryResult {
            affected_rows: inserted,
            last_insert_id: new_id,
            ..Default::default()
        },
        session_db: session_db.map(|s| s.to_string()),
        last_insert_id: new_id,
    })
}

fn update_stmt(
    inner: &mut Inner,
    stmt: &Statement,
    session_db: Option<&str>,
    variables: &BTreeMap<String, Value>,
    connection_id: u32,
    user: &str,
    last_insert_id: i64,
) -> Result<ExecOutcome, SqlError> {
    let Statement::Update {
        table,
        assignments,
        where_clause,
        database,
    } = stmt
    else {
        unreachable!()
    };
    let db = get_db_locked_mut(inner, database.as_deref(), session_db)?;
    let t = db.get_table_mut(table)?;
    let mut n = 0u64;
    for ri in 0..t.rows.len() {
        let ctx = row_ctx(&t, &t.rows[ri], session_db, variables, connection_id, user, last_insert_id);
        if let Some(w) = where_clause {
            if !truthy(&eval_expr(w, &ctx)?) {
                continue;
            }
        }
        let mut new_row = t.rows[ri].clone();
        for (name, expr) in assignments {
            let idx = t.col_index(name)?;
            let v = eval_expr(expr, &ctx)?;
            new_row[idx] = cast_value(&v, &t.columns[idx].type_name);
        }
        check_keys(t, &new_row, Some(ri))?;
        t.rows[ri] = new_row;
        n += 1;
    }
    Ok(ExecOutcome {
        result: QueryResult {
            affected_rows: n,
            ..Default::default()
        },
        session_db: session_db.map(|s| s.to_string()),
        last_insert_id,
    })
}

fn delete_stmt(
    inner: &mut Inner,
    stmt: &Statement,
    session_db: Option<&str>,
    variables: &BTreeMap<String, Value>,
    connection_id: u32,
    user: &str,
    last_insert_id: i64,
) -> Result<ExecOutcome, SqlError> {
    let Statement::Delete {
        table,
        where_clause,
        database,
    } = stmt
    else {
        unreachable!()
    };
    let db = get_db_locked_mut(inner, database.as_deref(), session_db)?;
    let t = db.get_table_mut(table)?;
    let mut kept = Vec::new();
    let mut n = 0u64;
    for row in t.rows.iter() {
        let ctx = row_ctx(t, row, session_db, variables, connection_id, user, last_insert_id);
        let del = match where_clause {
            None => true,
            Some(w) => truthy(&eval_expr(w, &ctx)?),
        };
        if del {
            n += 1;
        } else {
            kept.push(row.clone());
        }
    }
    t.rows = kept;
    Ok(ExecOutcome {
        result: QueryResult {
            affected_rows: n,
            ..Default::default()
        },
        session_db: session_db.map(|s| s.to_string()),
        last_insert_id,
    })
}

fn select_stmt(
    inner: &Inner,
    stmt: &Statement,
    session_db: Option<&str>,
    variables: &BTreeMap<String, Value>,
    connection_id: u32,
    user: &str,
    last_insert_id: i64,
) -> Result<QueryResult, SqlError> {
    let Statement::Select {
        columns,
        table,
        database,
        where_clause,
        group_by,
        having,
        order_by,
        limit,
        offset,
        distinct,
    } = stmt
    else {
        unreachable!()
    };
    let ctx0 = EvalContext {
        row: HashMap::new(),
        variables: variables.clone(),
        database: session_db.map(|s| s.to_string()),
        last_insert_id,
        connection_id,
        user: user.to_string(),
    };
    if table.is_none() {
        return select_dual(columns, where_clause.as_ref(), *limit, &ctx0);
    }
    let db = get_db_locked(inner, database.as_deref(), session_db)?;
    let t = db.get_table(table.as_ref().unwrap())?;
    let mut source: Vec<(Vec<Value>, EvalContext)> = Vec::new();
    for row in &t.rows {
        let ctx = row_ctx(t, row, session_db, variables, connection_id, user, last_insert_id);
        if let Some(w) = where_clause {
            if !truthy(&eval_expr(w, &ctx)?) {
                continue;
            }
        }
        source.push((row.clone(), ctx));
    }
    let (out_cols, project) = prepare_projection(columns, t)?;
    let has_agg = columns.iter().any(contains_agg) || !group_by.is_empty();
    let mut result_rows: Vec<Vec<Value>> = Vec::new();
    if has_agg {
        let groups = group_rows(&source, group_by)?;
        for members in groups {
            if members.is_empty() && !group_by.is_empty() {
                continue;
            }
            let agg_row = aggregate_group(&members, columns, t)?;
            if let Some(h) = having {
                if members.is_empty() {
                    continue;
                }
                let mut having_row = members[0].1.row.clone();
                for (col, val) in out_cols.iter().zip(agg_row.iter()) {
                    having_row.insert(col.name.clone(), val.clone());
                }
                let hctx = EvalContext {
                    row: having_row,
                    variables: variables.clone(),
                    database: session_db.map(|s| s.to_string()),
                    last_insert_id,
                    connection_id,
                    user: user.to_string(),
                };
                if !truthy(&eval_expr(h, &hctx)?) {
                    continue;
                }
            }
            result_rows.push(agg_row);
        }
    } else {
        for (_, ctx) in &source {
            let mut row = Vec::new();
            for e in &project {
                row.push(eval_expr(unwrap_expr(e), ctx)?);
            }
            result_rows.push(row);
        }
    }
    if *distinct {
        let mut seen = HashSet::new();
        result_rows.retain(|r| seen.insert(r.clone()));
    }
    if !order_by.is_empty() {
        sort_rows(&mut result_rows, &out_cols, order_by);
    }
    let off = *offset as usize;
    if off > 0 {
        if off >= result_rows.len() {
            result_rows.clear();
        } else {
            result_rows = result_rows.split_off(off);
        }
    }
    if let Some(lim) = limit {
        result_rows.truncate(*lim as usize);
    }
    Ok(QueryResult {
        columns: out_cols,
        rows: result_rows,
        is_resultset: true,
        ..Default::default()
    })
}

fn select_dual(
    columns: &[Expr],
    where_clause: Option<&Expr>,
    limit: Option<i64>,
    ctx: &EvalContext,
) -> Result<QueryResult, SqlError> {
    let mut out_cols = Vec::new();
    let mut values = Vec::new();
    for e in columns {
        if matches!(unwrap_expr(e), Expr::Star { .. }) {
            return Err(SqlError::new("No tables used", 1096, "HY000"));
        }
        out_cols.push(ResultColumn {
            name: expr_name(e),
            type_name: "VARCHAR".into(),
            length: None,
        });
        values.push(eval_expr(unwrap_expr(e), ctx)?);
    }
    let mut rows = vec![values];
    if let Some(w) = where_clause {
        if !truthy(&eval_expr(w, ctx)?) {
            rows.clear();
        }
    }
    if limit == Some(0) {
        rows.clear();
    }
    Ok(QueryResult {
        columns: out_cols,
        rows,
        is_resultset: true,
        ..Default::default()
    })
}

fn prepare_projection(columns: &[Expr], table: &Table) -> Result<(Vec<ResultColumn>, Vec<Expr>), SqlError> {
    let mut out_cols = Vec::new();
    let mut project = Vec::new();
    for e in columns {
        let star = match e {
            Expr::Star { .. } => Some(e),
            Expr::Alias { expr, .. } if matches!(expr.as_ref(), Expr::Star { .. }) => Some(expr.as_ref()),
            _ => None,
        };
        if let Some(Expr::Star { table: tname }) = star {
            for col in &table.columns {
                if let Some(tn) = tname {
                    if !tn.eq_ignore_ascii_case(&table.name) {
                        continue;
                    }
                }
                out_cols.push(ResultColumn {
                    name: col.name.clone(),
                    type_name: col.type_name.clone(),
                    length: col.length,
                });
                project.push(Expr::ColumnRef {
                    name: col.name.clone(),
                    table: None,
                });
            }
        } else {
            let mut type_name = "VARCHAR".to_string();
            let mut length = None;
            if let Expr::ColumnRef { name, .. } = unwrap_expr(e) {
                if let Ok(idx) = table.col_index(name) {
                    type_name = table.columns[idx].type_name.clone();
                    length = table.columns[idx].length;
                }
            }
            out_cols.push(ResultColumn {
                name: expr_name(e),
                type_name,
                length,
            });
            project.push(e.clone());
        }
    }
    Ok((out_cols, project))
}

fn group_rows(
    source: &[(Vec<Value>, EvalContext)],
    group_by: &[Expr],
) -> Result<Vec<Vec<(Vec<Value>, EvalContext)>>, SqlError> {
    if group_by.is_empty() {
        return Ok(vec![source.to_vec()]);
    }
    let mut buckets: HashMap<Vec<Value>, Vec<(Vec<Value>, EvalContext)>> = HashMap::new();
    let mut order: Vec<Vec<Value>> = Vec::new();
    for item in source {
        let mut key = Vec::new();
        for g in group_by {
            key.push(eval_expr(g, &item.1)?);
        }
        if !buckets.contains_key(&key) {
            order.push(key.clone());
            buckets.insert(key.clone(), Vec::new());
        }
        buckets.get_mut(&key).unwrap().push(item.clone());
    }
    Ok(order.into_iter().map(|k| buckets.remove(&k).unwrap()).collect())
}

fn aggregate_group(
    members: &[(Vec<Value>, EvalContext)],
    select_list: &[Expr],
    table: &Table,
) -> Result<Vec<Value>, SqlError> {
    let mut out = Vec::new();
    for e in select_list {
        let is_star = matches!(e, Expr::Star { .. })
            || matches!(e, Expr::Alias { expr, .. } if matches!(expr.as_ref(), Expr::Star { .. }));
        if is_star {
            if members.is_empty() {
                out.extend(std::iter::repeat(Value::Null).take(table.columns.len()));
            } else {
                out.extend(members[0].0.clone());
            }
            continue;
        }
        out.push(eval_agg(unwrap_expr(e), members)?);
    }
    Ok(out)
}

fn eval_agg(expr: &Expr, members: &[(Vec<Value>, EvalContext)]) -> Result<Value, SqlError> {
    if let Expr::FuncCall { name, args, star } = expr {
        if is_agg_name(name) {
            let uname = name.to_ascii_uppercase();
            if uname == "COUNT" {
                if *star || args.is_empty() {
                    return Ok(Value::Int(members.len() as i64));
                }
                let mut n = 0i64;
                for (_, ctx) in members {
                    let v = eval_expr(&args[0], ctx)?;
                    if !matches!(v, Value::Null) {
                        n += 1;
                    }
                }
                return Ok(Value::Int(n));
            }
            let mut values = Vec::new();
            for (_, ctx) in members {
                if let Some(a) = args.first() {
                    let v = eval_expr(a, ctx)?;
                    if !matches!(v, Value::Null) {
                        values.push(v);
                    }
                }
            }
            if values.is_empty() {
                return Ok(Value::Null);
            }
            return match uname.as_str() {
                "SUM" => {
                    let s: f64 = values.iter().filter_map(to_number).sum();
                    if s == (s as i64) as f64 {
                        Ok(Value::Int(s as i64))
                    } else {
                        Ok(Value::Float(s))
                    }
                }
                "AVG" => {
                    let s: f64 = values.iter().filter_map(to_number).sum();
                    Ok(Value::Float(s / values.len() as f64))
                }
                "MIN" => {
                    let mut best = values[0].clone();
                    for v in values.iter().skip(1) {
                        if cmp_values(v, &best) == Some(-1) {
                            best = v.clone();
                        }
                    }
                    Ok(best)
                }
                "MAX" => {
                    let mut best = values[0].clone();
                    for v in values.iter().skip(1) {
                        if cmp_values(v, &best) == Some(1) {
                            best = v.clone();
                        }
                    }
                    Ok(best)
                }
                _ => Ok(Value::Null),
            };
        }
    }
    if members.is_empty() {
        return Ok(Value::Null);
    }
    let rewritten = rewrite_agg(expr, members)?;
    eval_expr(&rewritten, &members[0].1)
}

fn rewrite_agg(expr: &Expr, members: &[(Vec<Value>, EvalContext)]) -> Result<Expr, SqlError> {
    match expr {
        Expr::FuncCall { name, .. } if is_agg_name(name) => {
            Ok(Expr::Literal(eval_agg(expr, members)?))
        }
        Expr::BinaryOp { op, left, right } => Ok(Expr::BinaryOp {
            op: op.clone(),
            left: Box::new(rewrite_agg(left, members)?),
            right: Box::new(rewrite_agg(right, members)?),
        }),
        Expr::UnaryOp { op, operand } => Ok(Expr::UnaryOp {
            op: op.clone(),
            operand: Box::new(rewrite_agg(operand, members)?),
        }),
        Expr::Alias { expr, name } => Ok(Expr::Alias {
            expr: Box::new(rewrite_agg(expr, members)?),
            name: name.clone(),
        }),
        other => Ok(other.clone()),
    }
}

fn sort_rows(rows: &mut [Vec<Value>], out_cols: &[ResultColumn], order_by: &[(Expr, String)]) {
    let names: Vec<String> = out_cols.iter().map(|c| c.name.to_ascii_lowercase()).collect();
    rows.sort_by(|a, b| {
        for (expr, dir) in order_by {
            let va = order_val(a, expr, &names);
            let vb = order_val(b, expr, &names);
            let na = matches!(va, Value::Null) as i32;
            let nb = matches!(vb, Value::Null) as i32;
            if na != nb {
                return na.cmp(&nb);
            }
            let c = cmp_values(&va, &vb).unwrap_or(0);
            if c != 0 {
                return if dir == "DESC" {
                    c.cmp(&0).reverse()
                } else {
                    c.cmp(&0)
                };
            }
        }
        std::cmp::Ordering::Equal
    });
}

fn order_val(row: &[Value], expr: &Expr, names: &[String]) -> Value {
    match unwrap_expr(expr) {
        Expr::Literal(Value::Int(n)) => {
            let idx = (*n as isize) - 1;
            if idx >= 0 && (idx as usize) < row.len() {
                row[idx as usize].clone()
            } else {
                Value::Null
            }
        }
        Expr::ColumnRef { name, .. } => names
            .iter()
            .position(|n| n == &name.to_ascii_lowercase())
            .map(|i| row[i].clone())
            .unwrap_or(Value::Null),
        other => {
            let en = expr_name(other).to_ascii_lowercase();
            names
                .iter()
                .position(|n| n == &en)
                .map(|i| row[i].clone())
                .unwrap_or(Value::Null)
        }
    }
}

fn show_stmt(
    inner: &Inner,
    stmt: &Statement,
    session_db: Option<&str>,
    variables: &BTreeMap<String, Value>,
) -> Result<QueryResult, SqlError> {
    let Statement::Show {
        kind,
        table,
        database,
        like,
    } = stmt
    else {
        unreachable!()
    };
    match kind.as_str() {
        "DATABASES" => {
            let mut names: Vec<String> = inner.databases.values().map(|d| d.name.clone()).collect();
            names.sort();
            names.dedup();
            if let Some(p) = like {
                names.retain(|n| like_match(n, p));
            }
            Ok(rs(
                vec![col("Database", "VARCHAR", Some(64))],
                names.into_iter().map(|n| vec![Value::Str(n)]).collect(),
            ))
        }
        "TABLES" => {
            let db = get_db_locked(inner, database.as_deref(), session_db)?;
            let mut names: Vec<String> = db.tables.values().map(|t| t.name.clone()).collect();
            names.sort();
            if let Some(p) = like {
                names.retain(|n| like_match(n, p));
            }
            let cname = format!("Tables_in_{}", db.name);
            Ok(rs(
                vec![col(&cname, "VARCHAR", Some(64))],
                names.into_iter().map(|n| vec![Value::Str(n)]).collect(),
            ))
        }
        "COLUMNS" => {
            let db = get_db_locked(inner, database.as_deref(), session_db)?;
            let t = db.get_table(table.as_deref().unwrap_or(""))?;
            let mut rows = Vec::new();
            for c in &t.columns {
                let mut typ = c.type_name.to_ascii_lowercase();
                if let Some(len) = c.length {
                    if matches!(c.type_name.to_ascii_uppercase().as_str(), "VARCHAR" | "CHAR") {
                        typ = format!("{typ}({len})");
                    }
                }
                let extra = if c.auto_increment { "auto_increment" } else { "" };
                let key = if c.primary_key {
                    "PRI"
                } else if c.unique {
                    "UNI"
                } else {
                    ""
                };
                rows.push(vec![
                    Value::Str(c.name.clone()),
                    Value::Str(typ),
                    Value::Str(if c.not_null { "NO" } else { "YES" }.into()),
                    Value::Str(key.into()),
                    c.default.clone().unwrap_or(Value::Null),
                    Value::Str(extra.into()),
                ]);
            }
            Ok(rs(
                vec![
                    col("Field", "VARCHAR", Some(64)),
                    col("Type", "VARCHAR", Some(64)),
                    col("Null", "VARCHAR", Some(3)),
                    col("Key", "VARCHAR", Some(3)),
                    col("Default", "VARCHAR", Some(64)),
                    col("Extra", "VARCHAR", Some(64)),
                ],
                rows,
            ))
        }
        "CREATE_TABLE" => {
            let db = get_db_locked(inner, database.as_deref(), session_db)?;
            let t = db.get_table(table.as_deref().unwrap_or(""))?;
            Ok(rs(
                vec![
                    col("Table", "VARCHAR", Some(64)),
                    col("Create Table", "VARCHAR", Some(2048)),
                ],
                vec![vec![
                    Value::Str(t.name.clone()),
                    Value::Str(render_create_table(t)),
                ]],
            ))
        }
        "VARIABLES" => {
            let mut rows = Vec::new();
            for (k, v) in variables {
                if let Some(p) = like {
                    if !like_match(k, p) {
                        continue;
                    }
                }
                rows.push(vec![
                    Value::Str(k.clone()),
                    if matches!(v, Value::Null) {
                        Value::Str(String::new())
                    } else {
                        Value::Str(v.to_string())
                    },
                ]);
            }
            Ok(rs(
                vec![
                    col("Variable_name", "VARCHAR", Some(64)),
                    col("Value", "VARCHAR", Some(1024)),
                ],
                rows,
            ))
        }
        "COLLATION" => Ok(rs(
            vec![
                col("Collation", "VARCHAR", Some(64)),
                col("Charset", "VARCHAR", Some(32)),
                col("Id", "INT", None),
                col("Default", "VARCHAR", Some(3)),
                col("Compiled", "VARCHAR", Some(3)),
                col("Sortlen", "INT", None),
            ],
            vec![vec![
                Value::Str("utf8mb4_general_ci".into()),
                Value::Str("utf8mb4".into()),
                Value::Int(45),
                Value::Str("Yes".into()),
                Value::Str("Yes".into()),
                Value::Int(1),
            ]],
        )),
        "STATUS" => Ok(rs(
            vec![
                col("Variable_name", "VARCHAR", Some(64)),
                col("Value", "VARCHAR", Some(1024)),
            ],
            vec![
                vec![Value::Str("Uptime".into()), Value::Str("1".into())],
                vec![Value::Str("Questions".into()), Value::Str("1".into())],
                vec![Value::Str("Threads_connected".into()), Value::Str("1".into())],
            ],
        )),
        "ENGINES" => Ok(rs(
            vec![
                col("Engine", "VARCHAR", Some(64)),
                col("Support", "VARCHAR", Some(8)),
                col("Comment", "VARCHAR", Some(160)),
                col("Transactions", "VARCHAR", Some(3)),
                col("XA", "VARCHAR", Some(3)),
                col("Savepoints", "VARCHAR", Some(3)),
            ],
            vec![vec![
                Value::Str("MEMORY".into()),
                Value::Str("DEFAULT".into()),
                Value::Str("tiny_sql in-memory engine".into()),
                Value::Str("NO".into()),
                Value::Str("NO".into()),
                Value::Str("NO".into()),
            ]],
        )),
        _ => Ok(rs(vec![col("Value", "VARCHAR", Some(64))], vec![])),
    }
}

fn col(name: &str, ty: &str, length: Option<u32>) -> ResultColumn {
    ResultColumn {
        name: name.into(),
        type_name: ty.into(),
        length,
    }
}

fn rs(columns: Vec<ResultColumn>, rows: Vec<Vec<Value>>) -> QueryResult {
    QueryResult {
        columns,
        rows,
        is_resultset: true,
        ..Default::default()
    }
}

fn render_create_table(table: &Table) -> String {
    let mut parts = Vec::new();
    let mut pks = Vec::new();
    for c in &table.columns {
        let mut ty = c.type_name.to_ascii_lowercase();
        if let Some(len) = c.length {
            if matches!(c.type_name.to_ascii_uppercase().as_str(), "VARCHAR" | "CHAR") {
                ty = format!("{ty}({len})");
            }
        }
        let mut bits = vec![format!("`{}`", c.name), ty];
        if c.not_null {
            bits.push("NOT NULL".into());
        }
        if c.auto_increment {
            bits.push("AUTO_INCREMENT".into());
        }
        if let Some(d) = &c.default {
            bits.push(format!("DEFAULT {d}"));
        }
        if c.unique && !c.primary_key {
            bits.push("UNIQUE".into());
        }
        if c.primary_key {
            pks.push(c.name.clone());
        }
        parts.push(format!("  {}", bits.join(" ")));
    }
    if !pks.is_empty() {
        let pk = pks.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ");
        parts.push(format!("  PRIMARY KEY ({pk})"));
    }
    format!(
        "CREATE TABLE `{}` (\n{}\n) ENGINE=MEMORY DEFAULT CHARSET=utf8mb4",
        table.name,
        parts.join(",\n")
    )
}

fn dump_database(db: &Database) -> Json {
    let mut tables = std::collections::BTreeMap::new();
    for (k, t) in &db.tables {
        tables.insert(k.clone(), dump_table(t));
    }
    let mut m = std::collections::BTreeMap::new();
    m.insert("name".into(), Json::String(db.name.clone()));
    m.insert("tables".into(), Json::Object(tables));
    Json::Object(m)
}

fn dump_table(t: &Table) -> Json {
    let cols: Vec<Json> = t
        .columns
        .iter()
        .map(|c| {
            let mut m = std::collections::BTreeMap::new();
            m.insert("name".into(), Json::String(c.name.clone()));
            m.insert("type_name".into(), Json::String(c.type_name.clone()));
            m.insert(
                "length".into(),
                match c.length {
                    Some(n) => Json::Int(n as i64),
                    None => Json::Null,
                },
            );
            m.insert("primary_key".into(), Json::Bool(c.primary_key));
            m.insert("auto_increment".into(), Json::Bool(c.auto_increment));
            m.insert("not_null".into(), Json::Bool(c.not_null));
            m.insert("unique".into(), Json::Bool(c.unique));
            m.insert(
                "default".into(),
                c.default.as_ref().map(|v| v.to_json()).unwrap_or(Json::Null),
            );
            Json::Object(m)
        })
        .collect();
    let rows: Vec<Json> = t
        .rows
        .iter()
        .map(|r| Json::Array(r.iter().map(|v| v.to_json()).collect()))
        .collect();
    let mut m = std::collections::BTreeMap::new();
    m.insert("name".into(), Json::String(t.name.clone()));
    m.insert("columns".into(), Json::Array(cols));
    m.insert("rows".into(), Json::Array(rows));
    m.insert("auto_inc".into(), Json::Int(t.auto_inc));
    Json::Object(m)
}

fn load_catalog(raw: &Json) -> HashMap<String, Database> {
    let mut out = HashMap::new();
    let Some(dbs) = raw.get("databases").and_then(|v| v.as_object()) else {
        return out;
    };
    for (name, dbd) in dbs {
        let db_name = dbd.get("name").and_then(|v| v.as_str()).unwrap_or(name);
        let mut tables = HashMap::new();
        if let Some(ts) = dbd.get("tables").and_then(|v| v.as_object()) {
            for (tk, tv) in ts {
                if let Some(t) = load_table(tv) {
                    tables.insert(tk.to_ascii_lowercase(), t);
                }
            }
        }
        out.insert(
            name.to_ascii_lowercase(),
            Database {
                name: db_name.to_string(),
                tables,
            },
        );
    }
    out
}

fn load_table(v: &Json) -> Option<Table> {
    let name = v.get("name")?.as_str()?.to_string();
    let mut columns = Vec::new();
    if let Some(cs) = v.get("columns").and_then(|x| x.as_array()) {
        for c in cs {
            columns.push(Column {
                name: c.get("name")?.as_str()?.to_string(),
                type_name: c.get("type_name")?.as_str()?.to_string(),
                length: c.get("length").and_then(|x| x.as_u64()).map(|x| x as u32),
                primary_key: c.get("primary_key").and_then(|x| x.as_bool()).unwrap_or(false),
                auto_increment: c.get("auto_increment").and_then(|x| x.as_bool()).unwrap_or(false),
                not_null: c.get("not_null").and_then(|x| x.as_bool()).unwrap_or(false),
                unique: c.get("unique").and_then(|x| x.as_bool()).unwrap_or(false),
                default: c.get("default").map(Value::from_json),
            });
        }
    }
    let mut rows = Vec::new();
    if let Some(rs) = v.get("rows").and_then(|x| x.as_array()) {
        for r in rs {
            if let Some(arr) = r.as_array() {
                rows.push(arr.iter().map(Value::from_json).collect());
            }
        }
    }
    let auto_inc = v.get("auto_inc").and_then(|x| x.as_i64()).unwrap_or(1);
    Some(Table {
        name,
        columns,
        rows,
        auto_inc,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(engine: &Engine, sql: &str) -> QueryResult {
        let mut vars = default_variables(3307);
        engine
            .execute(sql, Some("tiny"), &mut vars, 1, "root", 0)
            .unwrap()
            .result
    }

    #[test]
    fn create_insert_select() {
        let engine = Engine::new(None, 3307);
        run(&engine, "CREATE TABLE t (id INT PRIMARY KEY AUTO_INCREMENT, name VARCHAR(50))");
        run(&engine, "INSERT INTO t (name) VALUES ('alice'), ('bob')");
        let r = run(&engine, "SELECT id, name FROM t ORDER BY id");
        assert_eq!(r.rows.len(), 2);
        assert_eq!(r.rows[0][1], Value::Str("alice".into()));
        let r = run(&engine, "SELECT COUNT(*) FROM t");
        assert_eq!(r.rows[0][0], Value::Int(2));
    }

    #[test]
    fn select_literal_and_var() {
        let engine = Engine::new(None, 3307);
        let r = run(&engine, "SELECT 1+1");
        assert_eq!(r.rows[0][0], Value::Int(2));
        let r = run(&engine, "SELECT @@version_comment LIMIT 1");
        assert!(matches!(r.rows[0][0], Value::Str(_)));
    }

    #[test]
    fn where_update_delete() {
        let engine = Engine::new(None, 3307);
        run(&engine, "CREATE TABLE t (id INT, n INT)");
        run(&engine, "INSERT INTO t VALUES (1, 10), (2, 20)");
        run(&engine, "UPDATE t SET n = n + 1 WHERE id = 1");
        let r = run(&engine, "SELECT n FROM t WHERE id = 1");
        assert_eq!(r.rows[0][0], Value::Int(11));
        run(&engine, "DELETE FROM t WHERE id = 2");
        let r = run(&engine, "SELECT COUNT(*) FROM t");
        assert_eq!(r.rows[0][0], Value::Int(1));
    }
}
