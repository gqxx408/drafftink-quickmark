# QuickMark · 线上阅卷系统

校内局域网线上阅卷系统，**教师机 + 内网服务端 + PostgreSQL** 架构。设计依据见 [`线上阅卷系统技术文档.md`](./线上阅卷系统技术文档.md)。

> 当前进度：**M0 底座**（Docker/PG + SQLx offline + Axum 骨架 + Tauri 2 / Vue 3 invoke）。
> 验收标准：客户端经 Tauri command 调用内网 API，取回一条模板数据。

## 目录结构

```
.
├── server/                 # Rust 服务端（Axum + SQLx）
│   ├── migrations/         # 建表 + M0 种子数据
│   └── src/                # config / error / api
├── client/                 # Tauri 2 + Vue 3 客户端
│   ├── src/                # Vue 3 前端
│   └── src-tauri/          # Rust 壳 + commands
├── .sqlx/                  # SQLx 离线元数据（CI 无数据库编译用）
├── data/                   # 基准图 / 扫描图（不入库）
├── docker-compose.yml      # PostgreSQL 16（仅本机监听）
└── .env.example
```

## 本地启动

```bash
# 1. 启动 PostgreSQL（仅监听 127.0.0.1）
cp .env.example .env
docker compose up -d

# 2. 启动服务端（启动时自动执行 migrations；migrations 幂等）
cargo run --release -p quickmark-server

# 3. 另开终端：启动客户端（需已 npm install）
cd client
npm install
npm run tauri dev
```

单机最小形态下服务端 + PG + 客户端都在一台教师机，服务端只监听 `127.0.0.1`。

## 验证接口

```bash
curl http://127.0.0.1:8080/api/health
curl http://127.0.0.1:8080/api/templates
```

响应遵循统一信封 `{ "code": 0, "data": ..., "message": "" }`（§6.2）。

## SQLx 离线元数据

`query_as!` 在编译期校验 SQL。改动 SQL 后需更新 `.sqlx/`：

```bash
cp .env.example .env                 # 提供 DATABASE_URL，且库已建好
cargo sqlx prepare --workspace
```

CI 使用 `SQLX_OFFLINE=true`，无需数据库即可编译。

## 约定

- 编译验证一律 `--release`。
- `server` 不依赖 Tauri；客户端只通过内网 HTTP API 访问服务端。
- 成绩主数据只在 PG；客户端不落地成绩主库（§1.4 C2）。
