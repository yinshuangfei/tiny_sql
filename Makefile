BIN := target/release/tiny-sql

HOST ?= 127.0.0.1
PORT ?= 3307
DATA ?= data

# rustup 若未配置默认工具链，优先用系统 cargo / rustc
export PATH := /usr/bin:$(PATH)
CARGO ?= cargo

.DEFAULT_GOAL := help

.PHONY: help build debug run memory verbose test test-unit test-integration test-e2e mysql clean

help:
	@echo "tiny_sql — MySQL 兼容 SQL 服务器"
	@echo
	@echo "  make build             编译 release 二进制"
	@echo "  make run               启动服务器 ($(HOST):$(PORT)，数据目录 $(DATA))"
	@echo "  make memory            启动服务器（仅内存，不写盘）"
	@echo "  make verbose           启动服务器并打印连接与 SQL"
	@echo "  make test              运行全部测试（unit + integration + e2e）"
	@echo "  make test-unit         单元测试（src/ 内 parser / engine / protocol）"
	@echo "  make test-integration  集成测试（TCP 握手，不需要 mysql 客户端）"
	@echo "  make test-e2e          端到端：启动 tiny-sql 进程，mysql 客户端连上执行 SQL"
	@echo "  make mysql             用 mysql 客户端连上已启动的服务器"
	@echo "  make clean             清理编译产物和数据目录"
	@echo
	@echo "变量: HOST=$(HOST) PORT=$(PORT) DATA=$(DATA)"
	@echo "示例: make run PORT=3308"

build:
	$(CARGO) build --release

debug:
	$(CARGO) build

run: build
	$(BIN) --host $(HOST) --port $(PORT) --data $(DATA)

memory: build
	$(BIN) --host $(HOST) --port $(PORT) --memory

verbose: build
	$(BIN) --host $(HOST) --port $(PORT) --data $(DATA) -v

test: test-unit test-integration test-e2e

test-unit:
	$(CARGO) test --lib

test-integration:
	$(CARGO) test --test integration -- --test-threads=1

test-e2e:
	$(CARGO) build
	$(CARGO) test --test e2e -- --test-threads=1 --nocapture

mysql:
	mysql -h $(HOST) -P $(PORT) -u root --protocol=TCP --skip-password

clean:
	$(CARGO) clean
	rm -rf $(DATA)
