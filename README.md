# tiny_sql

一个小型、兼容 MySQL 线路协议的 SQL 服务器。官方 `mysql` 客户端可以直接连上。

构建和运行一律走顶层 `Makefile`。

## 运行

需要 `cargo` / `rustc`。

```bash
make run
```

默认监听 `127.0.0.1:3307`，把目录写到 `./data/catalog.json`。其它目标：

```bash
make build              # 只编译
make memory             # 仅内存，不写盘
make verbose            # 打印连接与 SQL
make test               # 运行全部测试
make mysql              # 连上已启动的服务器
make clean
make run PORT=3308      # 换端口
```

任意用户名 / 密码均可登录（玩具服务器，不做真实鉴权）。默认数据库为 `tiny`。

## 测试

运行全部测试（单元 + 集成 + 端到端）：

```bash
make test
```

分开跑：

```bash
make test-unit          # src/ 内 parser / engine / protocol
make test-integration   # TCP 握手，不需要 mysql 客户端
make test-e2e           # 启动 tiny-sql 进程，再用 mysql 客户端连接并执行 SQL
```

`make test-e2e` 会编译并拉起真正的 `tiny-sql` 服务器进程，然后调用官方 `mysql` 客户端（需本机有 `/usr/bin/mysql`）执行 `SELECT` / `CREATE TABLE` / `INSERT` / `UPDATE` / `DELETE` / `SHOW` 等语句。

## 用 mysql 客户端连接

另开终端：

```bash
make mysql
# 或
mysql -h 127.0.0.1 -P 3307 -u root --skip-password
```

示例：

```sql
CREATE TABLE t (
  id INT PRIMARY KEY AUTO_INCREMENT,
  name VARCHAR(50) NOT NULL
);
INSERT INTO t (name) VALUES ('alice'), ('bob');
SELECT * FROM t WHERE id > 0 ORDER BY name;
SHOW DATABASES;
SHOW TABLES;
DESCRIBE t;
```

客户端连上时会发送 `SET NAMES` 和 `SELECT @@version_comment`，服务器已支持。

## 支持的 SQL

- `CREATE` / `DROP DATABASE`、`USE`
- `CREATE` / `DROP TABLE`（`PRIMARY KEY`、`AUTO_INCREMENT`、`NOT NULL`、`UNIQUE`、`DEFAULT`）
- `INSERT`、`SELECT`（`WHERE`、`ORDER BY`、`LIMIT`、`GROUP BY`、聚合、`DISTINCT`、`@@变量`、常用函数）
- `UPDATE`、`DELETE`
- `SHOW DATABASES` / `TABLES` / `COLUMNS` / `VARIABLES` / `CREATE TABLE` / `COLLATION` / `STATUS` / `ENGINES`
- `DESCRIBE`、`SET`、`BEGIN` / `COMMIT` / `ROLLBACK`（事务为空操作）

类型：`INT` / `BIGINT` / `VARCHAR` / `TEXT` / `FLOAT` / `DOUBLE` / `DATE` / `DATETIME` / `BOOL` 等。

协议：MySQL protocol 41，`mysql_native_password` 握手，经典 EOF 结果集。不宣告 SSL / QUERY_ATTRIBUTES / ZSTD。
