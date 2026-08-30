//! SQL lexer, AST, and recursive-descent parser.

use crate::value::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyword {
    Select,
    From,
    Where,
    Insert,
    Into,
    Values,
    Update,
    Set,
    Delete,
    Create,
    Table,
    Database,
    Schema,
    Drop,
    Use,
    Show,
    Databases,
    Schemas,
    Tables,
    Columns,
    Fields,
    Describe,
    Desc,
    As,
    And,
    Or,
    Not,
    Null,
    True,
    False,
    Primary,
    Key,
    AutoIncrement,
    Unique,
    Default,
    If,
    Exists,
    Like,
    In,
    Is,
    Between,
    Order,
    By,
    Limit,
    Offset,
    Asc,
    Group,
    Having,
    Distinct,
    Begin,
    Commit,
    Rollback,
    Start,
    Transaction,
    Variables,
    Global,
    Session,
    Names,
    Collation,
    Status,
    Engines,
    On,
    Index,
    Engine,
    Charset,
    Character,
    Collate,
    Unsigned,
    Comment,
    Int,
    Integer,
    Tinyint,
    Smallint,
    Bigint,
    Float,
    Double,
    Real,
    Decimal,
    Numeric,
    Varchar,
    Char,
    Text,
    Blob,
    Json,
    Date,
    Datetime,
    Timestamp,
    Bool,
    Boolean,
}

const KEYWORDS: &[(&str, Keyword)] = &[
    ("SELECT", Keyword::Select),
    ("FROM", Keyword::From),
    ("WHERE", Keyword::Where),
    ("INSERT", Keyword::Insert),
    ("INTO", Keyword::Into),
    ("VALUES", Keyword::Values),
    ("UPDATE", Keyword::Update),
    ("SET", Keyword::Set),
    ("DELETE", Keyword::Delete),
    ("CREATE", Keyword::Create),
    ("TABLE", Keyword::Table),
    ("DATABASE", Keyword::Database),
    ("SCHEMA", Keyword::Schema),
    ("DROP", Keyword::Drop),
    ("USE", Keyword::Use),
    ("SHOW", Keyword::Show),
    ("DATABASES", Keyword::Databases),
    ("SCHEMAS", Keyword::Schemas),
    ("TABLES", Keyword::Tables),
    ("COLUMNS", Keyword::Columns),
    ("FIELDS", Keyword::Fields),
    ("DESCRIBE", Keyword::Describe),
    ("DESC", Keyword::Desc),
    ("AS", Keyword::As),
    ("AND", Keyword::And),
    ("OR", Keyword::Or),
    ("NOT", Keyword::Not),
    ("NULL", Keyword::Null),
    ("TRUE", Keyword::True),
    ("FALSE", Keyword::False),
    ("PRIMARY", Keyword::Primary),
    ("KEY", Keyword::Key),
    ("AUTO_INCREMENT", Keyword::AutoIncrement),
    ("UNIQUE", Keyword::Unique),
    ("DEFAULT", Keyword::Default),
    ("IF", Keyword::If),
    ("EXISTS", Keyword::Exists),
    ("LIKE", Keyword::Like),
    ("IN", Keyword::In),
    ("IS", Keyword::Is),
    ("BETWEEN", Keyword::Between),
    ("ORDER", Keyword::Order),
    ("BY", Keyword::By),
    ("LIMIT", Keyword::Limit),
    ("OFFSET", Keyword::Offset),
    ("ASC", Keyword::Asc),
    ("GROUP", Keyword::Group),
    ("HAVING", Keyword::Having),
    ("DISTINCT", Keyword::Distinct),
    ("BEGIN", Keyword::Begin),
    ("COMMIT", Keyword::Commit),
    ("ROLLBACK", Keyword::Rollback),
    ("START", Keyword::Start),
    ("TRANSACTION", Keyword::Transaction),
    ("VARIABLES", Keyword::Variables),
    ("GLOBAL", Keyword::Global),
    ("SESSION", Keyword::Session),
    ("NAMES", Keyword::Names),
    ("COLLATION", Keyword::Collation),
    ("COLLATIONS", Keyword::Collation),
    ("STATUS", Keyword::Status),
    ("ENGINES", Keyword::Engines),
    ("ON", Keyword::On),
    ("INDEX", Keyword::Index),
    ("ENGINE", Keyword::Engine),
    ("CHARSET", Keyword::Charset),
    ("CHARACTER", Keyword::Character),
    ("COLLATE", Keyword::Collate),
    ("UNSIGNED", Keyword::Unsigned),
    ("COMMENT", Keyword::Comment),
    ("INT", Keyword::Int),
    ("INTEGER", Keyword::Integer),
    ("TINYINT", Keyword::Tinyint),
    ("SMALLINT", Keyword::Smallint),
    ("BIGINT", Keyword::Bigint),
    ("FLOAT", Keyword::Float),
    ("DOUBLE", Keyword::Double),
    ("REAL", Keyword::Real),
    ("DECIMAL", Keyword::Decimal),
    ("NUMERIC", Keyword::Numeric),
    ("VARCHAR", Keyword::Varchar),
    ("CHAR", Keyword::Char),
    ("TEXT", Keyword::Text),
    ("BLOB", Keyword::Blob),
    ("JSON", Keyword::Json),
    ("DATE", Keyword::Date),
    ("DATETIME", Keyword::Datetime),
    ("TIMESTAMP", Keyword::Timestamp),
    ("BOOL", Keyword::Bool),
    ("BOOLEAN", Keyword::Boolean),
];

fn lookup_keyword(s: &str) -> Option<Keyword> {
    let up = s.to_ascii_uppercase();
    KEYWORDS.iter().find(|(k, _)| *k == up).map(|(_, v)| *v)
}

pub fn is_type_keyword(k: Keyword) -> bool {
    matches!(
        k,
        Keyword::Int
            | Keyword::Integer
            | Keyword::Tinyint
            | Keyword::Smallint
            | Keyword::Bigint
            | Keyword::Float
            | Keyword::Double
            | Keyword::Real
            | Keyword::Decimal
            | Keyword::Numeric
            | Keyword::Varchar
            | Keyword::Char
            | Keyword::Text
            | Keyword::Blob
            | Keyword::Json
            | Keyword::Date
            | Keyword::Datetime
            | Keyword::Timestamp
            | Keyword::Bool
            | Keyword::Boolean
    )
}

pub fn keyword_name(k: Keyword) -> &'static str {
    KEYWORDS.iter().find(|(_, v)| *v == k).map(|(n, _)| *n).unwrap_or("?")
}

#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    Ident(String),
    Keyword(Keyword),
    String(String),
    NumberInt(i64),
    NumberFloat(f64),
    Variable(String),
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    LParen,
    RParen,
    Comma,
    Dot,
    Semi,
    Concat,
    Eof,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: TokenKind,
    pub pos: usize,
}

struct Lexer<'a> {
    sql: &'a str,
    bytes: &'a [u8],
    i: usize,
}

impl<'a> Lexer<'a> {
    fn new(sql: &'a str) -> Self {
        Self {
            sql,
            bytes: sql.as_bytes(),
            i: 0,
        }
    }

    fn peek(&self, k: usize) -> char {
        self.sql[self.i..].chars().nth(k).unwrap_or('\0')
    }

    fn peek_byte(&self, k: usize) -> u8 {
        self.bytes.get(self.i + k).copied().unwrap_or(0)
    }

    fn skip_space_and_comments(&mut self) {
        loop {
            if self.i >= self.bytes.len() {
                return;
            }
            let ch = self.bytes[self.i];
            if ch.is_ascii_whitespace() {
                self.i += 1;
                continue;
            }
            if ch == b'#'
                || (ch == b'-'
                    && self.peek_byte(1) == b'-'
                    && (self.peek_byte(2).is_ascii_whitespace() || self.peek_byte(2) == 0))
            {
                while self.i < self.bytes.len() && self.bytes[self.i] != b'\n' && self.bytes[self.i] != b'\r'
                {
                    self.i += 1;
                }
                continue;
            }
            if ch == b'/' && self.peek_byte(1) == b'*' {
                if self.peek_byte(2) == b'!' {
                    self.i += 3;
                    while self.i < self.bytes.len() && self.bytes[self.i].is_ascii_digit() {
                        self.i += 1;
                    }
                    continue;
                }
                self.i += 2;
                while self.i < self.bytes.len() && !(self.bytes[self.i] == b'*' && self.peek_byte(1) == b'/') {
                    self.i += 1;
                }
                self.i = (self.i + 2).min(self.bytes.len());
                continue;
            }
            break;
        }
    }

    fn read_ident_body(&mut self) -> String {
        if self.peek_byte(0) == b'`' {
            self.i += 1;
            let start = self.i;
            while self.i < self.bytes.len() && self.bytes[self.i] != b'`' {
                self.i += 1;
            }
            let name = self.sql[start..self.i].to_string();
            if self.i < self.bytes.len() {
                self.i += 1;
            }
            return name;
        }
        let start = self.i;
        while self.i < self.bytes.len() {
            let c = self.bytes[self.i];
            if c.is_ascii_alphanumeric() || c == b'_' {
                self.i += 1;
            } else {
                break;
            }
        }
        self.sql[start..self.i].to_string()
    }

    fn next_token(&mut self) -> Token {
        self.skip_space_and_comments();
        if self.i >= self.bytes.len() {
            return Token {
                kind: TokenKind::Eof,
                pos: self.i,
            };
        }
        if self.bytes[self.i] == b'*' && self.peek_byte(1) == b'/' {
            self.i += 2;
            return self.next_token();
        }
        let pos = self.i;
        let ch = self.peek(0);

        if ch == '`' {
            let name = self.read_ident_body();
            return Token {
                kind: TokenKind::Ident(name),
                pos,
            };
        }

        if ch == '\'' || ch == '"' {
            let quote = ch;
            self.i += ch.len_utf8();
            let mut chars = String::new();
            while self.i < self.bytes.len() {
                let c = self.peek(0);
                if c == '\\' && self.i + 1 < self.bytes.len() {
                    let nxt = self.peek(1);
                    chars.push(match nxt {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        '0' => '\0',
                        'b' => '\u{8}',
                        'Z' => '\u{1a}',
                        other => other,
                    });
                    self.i += 1 + nxt.len_utf8();
                    continue;
                }
                if c == quote {
                    if self.peek(1) == quote {
                        chars.push(quote);
                        self.i += 2 * quote.len_utf8();
                        continue;
                    }
                    self.i += quote.len_utf8();
                    break;
                }
                chars.push(c);
                self.i += c.len_utf8();
            }
            return Token {
                kind: TokenKind::String(chars),
                pos,
            };
        }

        if ch == '@' {
            self.i += 1;
            let mut at_at = false;
            if self.peek(0) == '@' {
                at_at = true;
                self.i += 1;
            }
            let mut name = self.read_ident_body();
            while self.peek(0) == '.' {
                self.i += 1;
                name.push('.');
                name.push_str(&self.read_ident_body());
            }
            let full = if at_at {
                format!("@@{name}")
            } else {
                format!("@{name}")
            };
            return Token {
                kind: TokenKind::Variable(full),
                pos,
            };
        }

        if ch.is_ascii_digit() || (ch == '.' && self.peek(1).is_ascii_digit()) {
            let start = self.i;
            while self.peek(0).is_ascii_digit() {
                self.i += 1;
            }
            if self.peek(0) == '.' && self.peek(1).is_ascii_digit() {
                self.i += 1;
                while self.peek(0).is_ascii_digit() {
                    self.i += 1;
                }
            }
            if self.peek(0) == 'e' || self.peek(0) == 'E' {
                self.i += 1;
                if self.peek(0) == '+' || self.peek(0) == '-' {
                    self.i += 1;
                }
                while self.peek(0).is_ascii_digit() {
                    self.i += 1;
                }
            }
            let raw = &self.sql[start..self.i];
            if raw.contains('.') || raw.contains('e') || raw.contains('E') {
                return Token {
                    kind: TokenKind::NumberFloat(raw.parse().unwrap_or(0.0)),
                    pos,
                };
            }
            return Token {
                kind: TokenKind::NumberInt(raw.parse().unwrap_or(0)),
                pos,
            };
        }

        if ch.is_ascii_alphabetic() || ch == '_' {
            let ident = self.read_ident_body();
            if let Some(kw) = lookup_keyword(&ident) {
                return Token {
                    kind: TokenKind::Keyword(kw),
                    pos,
                };
            }
            return Token {
                kind: TokenKind::Ident(ident),
                pos,
            };
        }

        let two = &self.sql[self.i..self.sql.len().min(self.i + 2)];
        let kind = match two {
            "<=" => {
                self.i += 2;
                TokenKind::Le
            }
            ">=" => {
                self.i += 2;
                TokenKind::Ge
            }
            "<>" | "!=" => {
                self.i += 2;
                TokenKind::Ne
            }
            "||" => {
                self.i += 2;
                TokenKind::Concat
            }
            _ => {
                self.i += ch.len_utf8();
                match ch {
                    '=' => TokenKind::Eq,
                    '<' => TokenKind::Lt,
                    '>' => TokenKind::Gt,
                    '+' => TokenKind::Plus,
                    '-' => TokenKind::Minus,
                    '*' => TokenKind::Star,
                    '/' => TokenKind::Slash,
                    '%' => TokenKind::Percent,
                    '(' => TokenKind::LParen,
                    ')' => TokenKind::RParen,
                    ',' => TokenKind::Comma,
                    '.' => TokenKind::Dot,
                    ';' => TokenKind::Semi,
                    _ => TokenKind::Ident(ch.to_string()),
                }
            }
        };
        Token { kind, pos }
    }

    fn tokenize(mut self) -> Vec<Token> {
        let mut tokens = Vec::new();
        loop {
            let tok = self.next_token();
            let eof = matches!(tok.kind, TokenKind::Eof);
            tokens.push(tok);
            if eof {
                break;
            }
        }
        tokens
    }
}

#[derive(Clone, Debug)]
pub enum Expr {
    Star {
        table: Option<String>,
    },
    Literal(Value),
    ColumnRef {
        name: String,
        table: Option<String>,
    },
    VariableRef(String),
    BinaryOp {
        op: String,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    UnaryOp {
        op: String,
        operand: Box<Expr>,
    },
    FuncCall {
        name: String,
        args: Vec<Expr>,
        star: bool,
    },
    Alias {
        expr: Box<Expr>,
        name: String,
    },
    IsNull {
        expr: Box<Expr>,
        negated: bool,
    },
    InList {
        expr: Box<Expr>,
        values: Vec<Expr>,
        negated: bool,
    },
    Like {
        expr: Box<Expr>,
        pattern: Box<Expr>,
        negated: bool,
    },
    Between {
        expr: Box<Expr>,
        low: Box<Expr>,
        high: Box<Expr>,
        negated: bool,
    },
}

#[derive(Clone, Debug)]
pub struct ColumnDef {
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
pub enum Statement {
    CreateDatabase {
        name: String,
        if_not_exists: bool,
    },
    DropDatabase {
        name: String,
        if_exists: bool,
    },
    Use {
        name: String,
    },
    CreateTable {
        name: String,
        columns: Vec<ColumnDef>,
        if_not_exists: bool,
        database: Option<String>,
    },
    DropTable {
        name: String,
        if_exists: bool,
        database: Option<String>,
    },
    Insert {
        table: String,
        columns: Option<Vec<String>>,
        rows: Vec<Vec<Expr>>,
        database: Option<String>,
    },
    Select {
        columns: Vec<Expr>,
        table: Option<String>,
        database: Option<String>,
        where_clause: Option<Expr>,
        group_by: Vec<Expr>,
        having: Option<Expr>,
        order_by: Vec<(Expr, String)>,
        limit: Option<i64>,
        offset: i64,
        distinct: bool,
    },
    Update {
        table: String,
        assignments: Vec<(String, Expr)>,
        where_clause: Option<Expr>,
        database: Option<String>,
    },
    Delete {
        table: String,
        where_clause: Option<Expr>,
        database: Option<String>,
    },
    Show {
        kind: String,
        table: Option<String>,
        database: Option<String>,
        like: Option<String>,
    },
    Set {
        assignments: Vec<(String, Value)>,
        names: Option<String>,
    },
    Begin,
    Commit,
    Rollback,
}

#[derive(Debug)]
pub struct ParseError {
    pub message: String,
    pub pos: usize,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ParseError {}

struct Parser {
    tokens: Vec<Token>,
    i: usize,
}

impl Parser {
    fn new(sql: &str) -> Self {
        Self {
            tokens: Lexer::new(sql).tokenize(),
            i: 0,
        }
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.i.min(self.tokens.len() - 1)]
    }

    fn check_kw(&self, k: Keyword) -> bool {
        matches!(self.peek().kind, TokenKind::Keyword(kk) if kk == k)
    }

    fn advance(&mut self) -> Token {
        let tok = self.tokens[self.i].clone();
        if !matches!(tok.kind, TokenKind::Eof) {
            self.i += 1;
        }
        tok
    }

    fn match_kw(&mut self, k: Keyword) -> bool {
        if self.check_kw(k) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn match_kind(&mut self, kind: &TokenKind) -> bool {
        if std::mem::discriminant(&self.peek().kind) == std::mem::discriminant(kind)
            && !matches!(kind, TokenKind::Ident(_) | TokenKind::Keyword(_))
        {
            // For unit variants this is enough
            if matches!(
                (&self.peek().kind, kind),
                (TokenKind::Eq, TokenKind::Eq)
                    | (TokenKind::Ne, TokenKind::Ne)
                    | (TokenKind::Lt, TokenKind::Lt)
                    | (TokenKind::Gt, TokenKind::Gt)
                    | (TokenKind::Le, TokenKind::Le)
                    | (TokenKind::Ge, TokenKind::Ge)
                    | (TokenKind::Plus, TokenKind::Plus)
                    | (TokenKind::Minus, TokenKind::Minus)
                    | (TokenKind::Star, TokenKind::Star)
                    | (TokenKind::Slash, TokenKind::Slash)
                    | (TokenKind::Percent, TokenKind::Percent)
                    | (TokenKind::LParen, TokenKind::LParen)
                    | (TokenKind::RParen, TokenKind::RParen)
                    | (TokenKind::Comma, TokenKind::Comma)
                    | (TokenKind::Dot, TokenKind::Dot)
                    | (TokenKind::Semi, TokenKind::Semi)
                    | (TokenKind::Concat, TokenKind::Concat)
                    | (TokenKind::Eof, TokenKind::Eof)
            ) {
                self.advance();
                return true;
            }
        }
        false
    }

    fn expect_kw(&mut self, k: Keyword) -> Result<(), ParseError> {
        if self.match_kw(k) {
            Ok(())
        } else {
            Err(ParseError {
                message: format!("expected {}, got {:?}", keyword_name(k), self.peek().kind),
                pos: self.peek().pos,
            })
        }
    }

    fn expect_kind(&mut self, want: TokenKind) -> Result<Token, ParseError> {
        if self.match_kind(&want) {
            // match_kind already advanced
            Ok(self.tokens[self.i - 1].clone())
        } else {
            Err(ParseError {
                message: format!("expected {want:?}, got {:?}", self.peek().kind),
                pos: self.peek().pos,
            })
        }
    }

    fn skip_semis(&mut self) {
        while self.match_kind(&TokenKind::Semi) {}
    }

    fn ident(&mut self) -> Result<String, ParseError> {
        match &self.peek().kind {
            TokenKind::Ident(s) => {
                let s = s.clone();
                self.advance();
                Ok(s)
            }
            TokenKind::Keyword(k) => {
                let s = keyword_name(*k).to_string();
                // keep original casing from token value when possible
                self.advance();
                Ok(s)
            }
            _ => Err(ParseError {
                message: format!("expected identifier, got {:?}", self.peek().kind),
                pos: self.peek().pos,
            }),
        }
    }

    fn table_name(&mut self) -> Result<(Option<String>, String), ParseError> {
        let first = self.ident()?;
        if self.match_kind(&TokenKind::Dot) {
            let table = self.ident()?;
            Ok((Some(first), table))
        } else {
            Ok((None, first))
        }
    }

    fn int_literal(&mut self) -> Result<i64, ParseError> {
        match self.peek().kind {
            TokenKind::NumberInt(n) => {
                self.advance();
                Ok(n)
            }
            TokenKind::NumberFloat(f) => {
                self.advance();
                Ok(f as i64)
            }
            _ => Err(ParseError {
                message: "expected number".into(),
                pos: self.peek().pos,
            }),
        }
    }

    fn if_not_exists(&mut self) -> Result<bool, ParseError> {
        if self.match_kw(Keyword::If) {
            self.expect_kw(Keyword::Not)?;
            self.expect_kw(Keyword::Exists)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn if_exists(&mut self) -> Result<bool, ParseError> {
        if self.match_kw(Keyword::If) {
            self.expect_kw(Keyword::Exists)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn like_str(&mut self) -> Result<Option<String>, ParseError> {
        if self.match_kw(Keyword::Like) {
            match &self.peek().kind {
                TokenKind::String(s) => {
                    let s = s.clone();
                    self.advance();
                    Ok(Some(s))
                }
                _ => Err(ParseError {
                    message: "expected string after LIKE".into(),
                    pos: self.peek().pos,
                }),
            }
        } else {
            Ok(None)
        }
    }

    fn parse(mut self) -> Result<Statement, ParseError> {
        let stmt = self.statement()?;
        self.skip_semis();
        if !matches!(self.peek().kind, TokenKind::Eof) {
            return Err(ParseError {
                message: format!("unexpected token {:?}", self.peek().kind),
                pos: self.peek().pos,
            });
        }
        Ok(stmt)
    }

    fn statement(&mut self) -> Result<Statement, ParseError> {
        if self.check_kw(Keyword::Select) {
            return self.select();
        }
        if self.check_kw(Keyword::Insert) {
            return self.insert();
        }
        if self.check_kw(Keyword::Update) {
            return self.update();
        }
        if self.check_kw(Keyword::Delete) {
            return self.delete();
        }
        if self.check_kw(Keyword::Create) {
            return self.create();
        }
        if self.check_kw(Keyword::Drop) {
            return self.drop();
        }
        if self.match_kw(Keyword::Use) {
            return Ok(Statement::Use { name: self.ident()? });
        }
        if self.check_kw(Keyword::Show) {
            return self.show();
        }
        if self.match_kw(Keyword::Describe) || self.match_kw(Keyword::Desc) {
            let (db, table) = self.table_name()?;
            return Ok(Statement::Show {
                kind: "COLUMNS".into(),
                table: Some(table),
                database: db,
                like: None,
            });
        }
        if self.check_kw(Keyword::Set) {
            return self.set_cmd();
        }
        if self.match_kw(Keyword::Begin) {
            return Ok(Statement::Begin);
        }
        if self.match_kw(Keyword::Start) {
            self.expect_kw(Keyword::Transaction)?;
            return Ok(Statement::Begin);
        }
        if self.match_kw(Keyword::Commit) {
            return Ok(Statement::Commit);
        }
        if self.match_kw(Keyword::Rollback) {
            return Ok(Statement::Rollback);
        }
        Err(ParseError {
            message: format!("unsupported statement starting with {:?}", self.peek().kind),
            pos: self.peek().pos,
        })
    }

    fn select(&mut self) -> Result<Statement, ParseError> {
        self.expect_kw(Keyword::Select)?;
        let distinct = self.match_kw(Keyword::Distinct);
        let columns = self.select_list()?;
        let mut table = None;
        let mut database = None;
        if self.match_kw(Keyword::From) {
            let (db, t) = self.table_name()?;
            database = db;
            table = Some(t);
        }
        let where_clause = if self.match_kw(Keyword::Where) {
            Some(self.expr()?)
        } else {
            None
        };
        let mut group_by = Vec::new();
        if self.match_kw(Keyword::Group) {
            self.expect_kw(Keyword::By)?;
            group_by = self.expr_list()?;
        }
        let having = if self.match_kw(Keyword::Having) {
            Some(self.expr()?)
        } else {
            None
        };
        let mut order_by = Vec::new();
        if self.match_kw(Keyword::Order) {
            self.expect_kw(Keyword::By)?;
            order_by = self.order_list()?;
        }
        let mut limit = None;
        let mut offset = 0i64;
        if self.match_kw(Keyword::Limit) {
            let a = self.int_literal()?;
            if self.match_kind(&TokenKind::Comma) {
                offset = a;
                limit = Some(self.int_literal()?);
            } else if self.match_kw(Keyword::Offset) {
                limit = Some(a);
                offset = self.int_literal()?;
            } else {
                limit = Some(a);
            }
        } else if self.match_kw(Keyword::Offset) {
            offset = self.int_literal()?;
        }
        Ok(Statement::Select {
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
        })
    }

    fn insert(&mut self) -> Result<Statement, ParseError> {
        self.expect_kw(Keyword::Insert)?;
        self.expect_kw(Keyword::Into)?;
        let (database, table) = self.table_name()?;
        let mut columns = None;
        if self.match_kind(&TokenKind::LParen) {
            let mut cols = vec![self.ident()?];
            while self.match_kind(&TokenKind::Comma) {
                cols.push(self.ident()?);
            }
            self.expect_kind(TokenKind::RParen)?;
            columns = Some(cols);
        }
        self.expect_kw(Keyword::Values)?;
        let mut rows = vec![self.value_tuple()?];
        while self.match_kind(&TokenKind::Comma) {
            rows.push(self.value_tuple()?);
        }
        Ok(Statement::Insert {
            table,
            columns,
            rows,
            database,
        })
    }

    fn value_tuple(&mut self) -> Result<Vec<Expr>, ParseError> {
        self.expect_kind(TokenKind::LParen)?;
        let values = self.expr_list()?;
        self.expect_kind(TokenKind::RParen)?;
        Ok(values)
    }

    fn update(&mut self) -> Result<Statement, ParseError> {
        self.expect_kw(Keyword::Update)?;
        let (database, table) = self.table_name()?;
        self.expect_kw(Keyword::Set)?;
        let mut assignments = Vec::new();
        loop {
            let name = self.ident()?;
            self.expect_kind(TokenKind::Eq)?;
            assignments.push((name, self.expr()?));
            if !self.match_kind(&TokenKind::Comma) {
                break;
            }
        }
        let where_clause = if self.match_kw(Keyword::Where) {
            Some(self.expr()?)
        } else {
            None
        };
        Ok(Statement::Update {
            table,
            assignments,
            where_clause,
            database,
        })
    }

    fn delete(&mut self) -> Result<Statement, ParseError> {
        self.expect_kw(Keyword::Delete)?;
        self.expect_kw(Keyword::From)?;
        let (database, table) = self.table_name()?;
        let where_clause = if self.match_kw(Keyword::Where) {
            Some(self.expr()?)
        } else {
            None
        };
        Ok(Statement::Delete {
            table,
            where_clause,
            database,
        })
    }

    fn create(&mut self) -> Result<Statement, ParseError> {
        self.expect_kw(Keyword::Create)?;
        if self.match_kw(Keyword::Database) || self.match_kw(Keyword::Schema) {
            let if_not = self.if_not_exists()?;
            return Ok(Statement::CreateDatabase {
                name: self.ident()?,
                if_not_exists: if_not,
            });
        }
        self.expect_kw(Keyword::Table)?;
        let if_not = self.if_not_exists()?;
        let (database, table) = self.table_name()?;
        self.expect_kind(TokenKind::LParen)?;
        let mut columns: Vec<ColumnDef> = Vec::new();
        loop {
            if self.match_kw(Keyword::Primary) {
                self.expect_kw(Keyword::Key)?;
                self.expect_kind(TokenKind::LParen)?;
                let mut pk = vec![self.ident()?];
                while self.match_kind(&TokenKind::Comma) {
                    pk.push(self.ident()?);
                }
                self.expect_kind(TokenKind::RParen)?;
                let pk_l: Vec<String> = pk.iter().map(|s| s.to_ascii_lowercase()).collect();
                for col in &mut columns {
                    if pk_l.contains(&col.name.to_ascii_lowercase()) {
                        col.primary_key = true;
                        col.not_null = true;
                    }
                }
            } else {
                columns.push(self.column_def()?);
            }
            if self.match_kind(&TokenKind::Comma) {
                continue;
            }
            break;
        }
        self.expect_kind(TokenKind::RParen)?;
        while !matches!(self.peek().kind, TokenKind::Eof | TokenKind::Semi) {
            self.advance();
        }
        Ok(Statement::CreateTable {
            name: table,
            columns,
            if_not_exists: if_not,
            database,
        })
    }

    fn column_def(&mut self) -> Result<ColumnDef, ParseError> {
        let name = self.ident()?;
        let type_name = self.type_name()?;
        let mut length = None;
        if self.match_kind(&TokenKind::LParen) {
            length = Some(self.int_literal()? as u32);
            if self.match_kind(&TokenKind::Comma) {
                let _ = self.int_literal()?;
            }
            self.expect_kind(TokenKind::RParen)?;
        }
        let mut col = ColumnDef {
            name,
            type_name,
            length,
            primary_key: false,
            auto_increment: false,
            not_null: false,
            unique: false,
            default: None,
        };
        loop {
            if self.match_kw(Keyword::Primary) {
                self.expect_kw(Keyword::Key)?;
                col.primary_key = true;
                col.not_null = true;
            } else if self.match_kw(Keyword::AutoIncrement) {
                col.auto_increment = true;
            } else if self.match_kw(Keyword::Not) {
                self.expect_kw(Keyword::Null)?;
                col.not_null = true;
            } else if self.match_kw(Keyword::Null) {
            } else if self.match_kw(Keyword::Unique) {
                let _ = self.match_kw(Keyword::Key);
                col.unique = true;
            } else if self.match_kw(Keyword::Default) {
                col.default = Some(self.default_value()?);
            } else if self.match_kw(Keyword::Unsigned) {
            } else if self.match_kw(Keyword::Comment) {
                if !matches!(self.peek().kind, TokenKind::String(_)) {
                    return Err(ParseError {
                        message: "expected string after COMMENT".into(),
                        pos: self.peek().pos,
                    });
                }
                self.advance();
            } else {
                break;
            }
        }
        Ok(col)
    }

    fn type_name(&mut self) -> Result<String, ParseError> {
        match &self.peek().kind {
            TokenKind::Keyword(k) if is_type_keyword(*k) => {
                let n = keyword_name(*k).to_string();
                self.advance();
                Ok(n)
            }
            TokenKind::Ident(s) => {
                let n = s.to_ascii_uppercase();
                self.advance();
                Ok(n)
            }
            _ => Err(ParseError {
                message: "expected type name".into(),
                pos: self.peek().pos,
            }),
        }
    }

    fn default_value(&mut self) -> Result<Value, ParseError> {
        match &self.peek().kind.clone() {
            TokenKind::Keyword(Keyword::Null) => {
                self.advance();
                Ok(Value::Null)
            }
            TokenKind::NumberInt(n) => {
                let n = *n;
                self.advance();
                Ok(Value::Int(n))
            }
            TokenKind::NumberFloat(f) => {
                let f = *f;
                self.advance();
                Ok(Value::Float(f))
            }
            TokenKind::String(s) => {
                let s = s.clone();
                self.advance();
                Ok(Value::Str(s))
            }
            TokenKind::Keyword(Keyword::True) => {
                self.advance();
                Ok(Value::Int(1))
            }
            TokenKind::Keyword(Keyword::False) => {
                self.advance();
                Ok(Value::Int(0))
            }
            TokenKind::Ident(s) => {
                let s = s.clone();
                self.advance();
                if self.match_kind(&TokenKind::LParen) {
                    if !self.match_kind(&TokenKind::RParen) {
                        let _ = self.expr_list()?;
                        self.expect_kind(TokenKind::RParen)?;
                    }
                }
                Ok(Value::Str(s))
            }
            TokenKind::Keyword(k) => {
                let s = keyword_name(*k).to_string();
                self.advance();
                if self.match_kind(&TokenKind::LParen) {
                    if !self.match_kind(&TokenKind::RParen) {
                        let _ = self.expr_list()?;
                        self.expect_kind(TokenKind::RParen)?;
                    }
                }
                Ok(Value::Str(s))
            }
            _ => {
                let e = self.expr()?;
                match e {
                    Expr::Literal(v) => Ok(v),
                    _ => Ok(Value::Null),
                }
            }
        }
    }

    fn drop(&mut self) -> Result<Statement, ParseError> {
        self.expect_kw(Keyword::Drop)?;
        if self.match_kw(Keyword::Database) || self.match_kw(Keyword::Schema) {
            let if_exists = self.if_exists()?;
            return Ok(Statement::DropDatabase {
                name: self.ident()?,
                if_exists,
            });
        }
        self.expect_kw(Keyword::Table)?;
        let if_exists = self.if_exists()?;
        let (database, table) = self.table_name()?;
        Ok(Statement::DropTable {
            name: table,
            if_exists,
            database,
        })
    }

    fn show(&mut self) -> Result<Statement, ParseError> {
        self.expect_kw(Keyword::Show)?;
        if self.match_kw(Keyword::Databases) || self.match_kw(Keyword::Schemas) {
            return Ok(Statement::Show {
                kind: "DATABASES".into(),
                table: None,
                database: None,
                like: self.like_str()?,
            });
        }
        if self.match_kw(Keyword::Tables) {
            let mut database = None;
            if self.match_kw(Keyword::From) || self.match_kw(Keyword::In) {
                database = Some(self.ident()?);
            }
            return Ok(Statement::Show {
                kind: "TABLES".into(),
                table: None,
                database,
                like: self.like_str()?,
            });
        }
        if self.match_kw(Keyword::Columns) || self.match_kw(Keyword::Fields) {
            self.expect_kw(Keyword::From)?;
            let (mut db, table) = self.table_name()?;
            if self.match_kw(Keyword::From) || self.match_kw(Keyword::In) {
                db = Some(self.ident()?);
            }
            return Ok(Statement::Show {
                kind: "COLUMNS".into(),
                table: Some(table),
                database: db,
                like: None,
            });
        }
        if self.match_kw(Keyword::Create) {
            self.expect_kw(Keyword::Table)?;
            let (db, table) = self.table_name()?;
            return Ok(Statement::Show {
                kind: "CREATE_TABLE".into(),
                table: Some(table),
                database: db,
                like: None,
            });
        }
        if self.match_kw(Keyword::Variables) {
            return Ok(Statement::Show {
                kind: "VARIABLES".into(),
                table: None,
                database: None,
                like: self.like_str()?,
            });
        }
        if self.match_kw(Keyword::Collation) {
            return Ok(Statement::Show {
                kind: "COLLATION".into(),
                table: None,
                database: None,
                like: None,
            });
        }
        if self.match_kw(Keyword::Status) {
            return Ok(Statement::Show {
                kind: "STATUS".into(),
                table: None,
                database: None,
                like: self.like_str()?,
            });
        }
        if self.match_kw(Keyword::Engines) {
            return Ok(Statement::Show {
                kind: "ENGINES".into(),
                table: None,
                database: None,
                like: None,
            });
        }
        let kind = match &self.peek().kind {
            TokenKind::Keyword(k) => keyword_name(*k).to_string(),
            TokenKind::Ident(s) => s.clone(),
            other => format!("{other:?}"),
        };
        self.advance();
        Ok(Statement::Show {
            kind,
            table: None,
            database: None,
            like: None,
        })
    }

    fn set_cmd(&mut self) -> Result<Statement, ParseError> {
        self.expect_kw(Keyword::Set)?;
        if self.match_kw(Keyword::Names) {
            let charset = match &self.peek().kind {
                TokenKind::String(s) => {
                    let s = s.clone();
                    self.advance();
                    s
                }
                _ => self.ident()?,
            };
            return Ok(Statement::Set {
                assignments: vec![],
                names: Some(charset),
            });
        }
        let mut assignments = Vec::new();
        loop {
            let name = self.set_name()?;
            let _ = self.match_kind(&TokenKind::Eq);
            let value = match &self.peek().kind.clone() {
                TokenKind::Keyword(Keyword::Null) => {
                    self.advance();
                    Value::Null
                }
                TokenKind::NumberInt(n) => {
                    let n = *n;
                    self.advance();
                    Value::Int(n)
                }
                TokenKind::NumberFloat(f) => {
                    let f = *f;
                    self.advance();
                    Value::Float(f)
                }
                TokenKind::String(s) => {
                    let s = s.clone();
                    self.advance();
                    Value::Str(s)
                }
                TokenKind::Keyword(Keyword::True) => {
                    self.advance();
                    Value::Int(1)
                }
                TokenKind::Keyword(Keyword::False) => {
                    self.advance();
                    Value::Int(0)
                }
                TokenKind::Ident(s) => {
                    let s = s.clone();
                    self.advance();
                    Value::Str(s)
                }
                TokenKind::Keyword(k) => {
                    let s = keyword_name(*k).to_string();
                    self.advance();
                    Value::Str(s)
                }
                _ => match self.expr()? {
                    Expr::Literal(v) => v,
                    _ => Value::Null,
                },
            };
            assignments.push((name, value));
            if !self.match_kind(&TokenKind::Comma) {
                break;
            }
        }
        Ok(Statement::Set {
            assignments,
            names: None,
        })
    }

    fn set_name(&mut self) -> Result<String, ParseError> {
        if let TokenKind::Variable(v) = &self.peek().kind {
            let v = v.trim_start_matches('@').to_string();
            self.advance();
            return Ok(v);
        }
        let mut parts = vec![self.ident()?];
        while self.match_kind(&TokenKind::Dot) {
            parts.push(self.ident()?);
        }
        Ok(parts.join("."))
    }

    fn expr(&mut self) -> Result<Expr, ParseError> {
        self.parse_or()
    }

    fn parse_or(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_and()?;
        while self.match_kw(Keyword::Or) {
            let right = self.parse_and()?;
            left = Expr::BinaryOp {
                op: "OR".into(),
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_not()?;
        while self.match_kw(Keyword::And) {
            let right = self.parse_not()?;
            left = Expr::BinaryOp {
                op: "AND".into(),
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_not(&mut self) -> Result<Expr, ParseError> {
        if self.match_kw(Keyword::Not) {
            Ok(Expr::UnaryOp {
                op: "NOT".into(),
                operand: Box::new(self.parse_not()?),
            })
        } else {
            self.parse_cmp()
        }
    }

    fn parse_cmp(&mut self) -> Result<Expr, ParseError> {
        let left = self.parse_concat()?;
        if self.match_kw(Keyword::Is) {
            let negated = self.match_kw(Keyword::Not);
            self.expect_kw(Keyword::Null)?;
            return Ok(Expr::IsNull {
                expr: Box::new(left),
                negated,
            });
        }
        let mut negated = false;
        if self.match_kw(Keyword::Not) {
            negated = true;
        }
        if self.match_kw(Keyword::In) {
            self.expect_kind(TokenKind::LParen)?;
            let values = self.expr_list()?;
            self.expect_kind(TokenKind::RParen)?;
            return Ok(Expr::InList {
                expr: Box::new(left),
                values,
                negated,
            });
        }
        if self.match_kw(Keyword::Like) {
            return Ok(Expr::Like {
                expr: Box::new(left),
                pattern: Box::new(self.parse_concat()?),
                negated,
            });
        }
        if self.match_kw(Keyword::Between) {
            let low = self.parse_concat()?;
            self.expect_kw(Keyword::And)?;
            let high = self.parse_concat()?;
            return Ok(Expr::Between {
                expr: Box::new(left),
                low: Box::new(low),
                high: Box::new(high),
                negated,
            });
        }
        if negated {
            return Err(ParseError {
                message: "NOT without IN/LIKE/BETWEEN".into(),
                pos: self.peek().pos,
            });
        }
        let op = if self.match_kind(&TokenKind::Eq) {
            Some("=")
        } else if self.match_kind(&TokenKind::Ne) {
            Some("!=")
        } else if self.match_kind(&TokenKind::Lt) {
            Some("<")
        } else if self.match_kind(&TokenKind::Gt) {
            Some(">")
        } else if self.match_kind(&TokenKind::Le) {
            Some("<=")
        } else if self.match_kind(&TokenKind::Ge) {
            Some(">=")
        } else {
            None
        };
        if let Some(op) = op {
            return Ok(Expr::BinaryOp {
                op: op.into(),
                left: Box::new(left),
                right: Box::new(self.parse_concat()?),
            });
        }
        Ok(left)
    }

    fn parse_concat(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_add()?;
        while self.match_kind(&TokenKind::Concat) {
            let right = self.parse_add()?;
            left = Expr::BinaryOp {
                op: "||".into(),
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_add(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_mul()?;
        loop {
            if self.match_kind(&TokenKind::Plus) {
                let right = self.parse_mul()?;
                left = Expr::BinaryOp {
                    op: "+".into(),
                    left: Box::new(left),
                    right: Box::new(right),
                };
            } else if self.match_kind(&TokenKind::Minus) {
                let right = self.parse_mul()?;
                left = Expr::BinaryOp {
                    op: "-".into(),
                    left: Box::new(left),
                    right: Box::new(right),
                };
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_mul(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_unary()?;
        loop {
            if self.match_kind(&TokenKind::Star) {
                let right = self.parse_unary()?;
                left = Expr::BinaryOp {
                    op: "*".into(),
                    left: Box::new(left),
                    right: Box::new(right),
                };
            } else if self.match_kind(&TokenKind::Slash) {
                let right = self.parse_unary()?;
                left = Expr::BinaryOp {
                    op: "/".into(),
                    left: Box::new(left),
                    right: Box::new(right),
                };
            } else if self.match_kind(&TokenKind::Percent) {
                let right = self.parse_unary()?;
                left = Expr::BinaryOp {
                    op: "%".into(),
                    left: Box::new(left),
                    right: Box::new(right),
                };
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, ParseError> {
        if self.match_kind(&TokenKind::Minus) {
            return Ok(Expr::UnaryOp {
                op: "-".into(),
                operand: Box::new(self.parse_unary()?),
            });
        }
        if self.match_kind(&TokenKind::Plus) {
            return self.parse_unary();
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        if self.match_kind(&TokenKind::Star) {
            return Ok(Expr::Star { table: None });
        }
        match &self.peek().kind.clone() {
            TokenKind::NumberInt(n) => {
                let n = *n;
                self.advance();
                return Ok(Expr::Literal(Value::Int(n)));
            }
            TokenKind::NumberFloat(f) => {
                let f = *f;
                self.advance();
                return Ok(Expr::Literal(Value::Float(f)));
            }
            TokenKind::String(s) => {
                let s = s.clone();
                self.advance();
                return Ok(Expr::Literal(Value::Str(s)));
            }
            TokenKind::Keyword(Keyword::Null) => {
                self.advance();
                return Ok(Expr::Literal(Value::Null));
            }
            TokenKind::Keyword(Keyword::True) => {
                self.advance();
                return Ok(Expr::Literal(Value::Int(1)));
            }
            TokenKind::Keyword(Keyword::False) => {
                self.advance();
                return Ok(Expr::Literal(Value::Int(0)));
            }
            TokenKind::Variable(v) => {
                let v = v.trim_start_matches('@').to_string();
                self.advance();
                return Ok(Expr::VariableRef(v));
            }
            TokenKind::LParen => {
                self.advance();
                let e = self.expr()?;
                self.expect_kind(TokenKind::RParen)?;
                return Ok(e);
            }
            TokenKind::Ident(_) | TokenKind::Keyword(_) => {
                let name = self.ident()?;
                if self.match_kind(&TokenKind::Dot) {
                    if self.match_kind(&TokenKind::Star) {
                        return Ok(Expr::Star { table: Some(name) });
                    }
                    let col = self.ident()?;
                    return Ok(Expr::ColumnRef {
                        name: col,
                        table: Some(name),
                    });
                }
                if self.match_kind(&TokenKind::LParen) {
                    let mut star = false;
                    let mut args = Vec::new();
                    if self.match_kind(&TokenKind::Star) {
                        star = true;
                    } else if !matches!(self.peek().kind, TokenKind::RParen) {
                        args = self.expr_list()?;
                    }
                    self.expect_kind(TokenKind::RParen)?;
                    return Ok(Expr::FuncCall {
                        name: name.to_ascii_uppercase(),
                        args,
                        star,
                    });
                }
                return Ok(Expr::ColumnRef { name, table: None });
            }
            other => {
                return Err(ParseError {
                    message: format!("unexpected token {other:?}"),
                    pos: self.peek().pos,
                });
            }
        }
    }

    fn select_list(&mut self) -> Result<Vec<Expr>, ParseError> {
        let mut items = vec![self.select_item()?];
        while self.match_kind(&TokenKind::Comma) {
            items.push(self.select_item()?);
        }
        Ok(items)
    }

    fn select_item(&mut self) -> Result<Expr, ParseError> {
        let e = self.expr()?;
        if self.match_kw(Keyword::As) {
            return Ok(Expr::Alias {
                expr: Box::new(e),
                name: self.ident()?,
            });
        }
        if matches!(self.peek().kind, TokenKind::Ident(_)) {
            return Ok(Expr::Alias {
                expr: Box::new(e),
                name: self.ident()?,
            });
        }
        Ok(e)
    }

    fn expr_list(&mut self) -> Result<Vec<Expr>, ParseError> {
        let mut items = vec![self.expr()?];
        while self.match_kind(&TokenKind::Comma) {
            items.push(self.expr()?);
        }
        Ok(items)
    }

    fn order_list(&mut self) -> Result<Vec<(Expr, String)>, ParseError> {
        let mut items = Vec::new();
        loop {
            let e = self.expr()?;
            let direction = if self.match_kw(Keyword::Asc) {
                "ASC"
            } else if self.match_kw(Keyword::Desc) || self.match_kw(Keyword::Describe) {
                "DESC"
            } else {
                "ASC"
            };
            items.push((e, direction.to_string()));
            if !self.match_kind(&TokenKind::Comma) {
                break;
            }
        }
        Ok(items)
    }
}

pub fn parse_sql(sql: &str) -> Result<Statement, ParseError> {
    let sql = sql.trim();
    if sql.is_empty() {
        return Err(ParseError {
            message: "empty query".into(),
            pos: 0,
        });
    }
    Parser::new(sql).parse()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_select_one() {
        let s = parse_sql("SELECT 1").unwrap();
        match s {
            Statement::Select { columns, table, .. } => {
                assert!(table.is_none());
                assert_eq!(columns.len(), 1);
            }
            _ => panic!("not select"),
        }
    }

    #[test]
    fn parse_create_insert() {
        parse_sql("CREATE TABLE t (id INT PRIMARY KEY AUTO_INCREMENT, name VARCHAR(50) NOT NULL)").unwrap();
        parse_sql("INSERT INTO t (name) VALUES ('alice'), ('bob')").unwrap();
        parse_sql("SELECT id, name FROM t WHERE id > 0 ORDER BY name DESC LIMIT 10").unwrap();
    }

    #[test]
    fn parse_show_and_set() {
        parse_sql("SHOW DATABASES").unwrap();
        parse_sql("SET NAMES utf8mb4").unwrap();
        parse_sql("SELECT @@version_comment LIMIT 1").unwrap();
    }

    #[test]
    fn versioned_comment() {
        parse_sql("/*!40101 SET NAMES utf8 */").unwrap();
    }
}
