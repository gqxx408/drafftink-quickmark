# QuickMark · 线上阅卷系统

校内局域网线上阅卷系统，**教师机 + 内网服务端 + PostgreSQL** 架构。设计依据见 [`线上阅卷系统技术文档.md`](./线上阅卷系统技术文档.md)。

> 当前进度：**M3 阅卷**（M0 底座 + M1 模板 + M2 配准 + 选择题识别/复核 + 主观题键盘流）。
> M0 验收：客户端经 Tauri command 调用内网 API 取回模板数据。
> M1 验收：拖拽定义一套 20 题客观 + 2 题主观模板并保存。
> M2 验收：一批 50 张歪斜扫描图，零逐区块框选，切图正确率 ≥ 98%。
> M3 验收：单场考试完整批完，键盘流可用。

## 目录结构

```
.
├── server/                 # Rust 服务端（Axum + SQLx）
│   ├── migrations/         # 建表 + M0 种子数据
│   └── src/                # config / error / api / template(校验)
├── client/                 # Tauri 2 + Vue 3 客户端
│   ├── src/                # Vue 3 前端（components/TemplateEditor.vue）
│   └── src-tauri/          # Rust 壳 + commands
├── .sqlx/                  # SQLx 离线元数据（CI 无数据库编译用）
├── data/                   # 基准图 / 扫描图（不入库）
├── docker-compose.yml      # PostgreSQL 16（仅本机监听）
└── .env.example
```

## 模板与版本（M1）

- 模板定义存 `templates.definition`（JSONB），坐标用 0~1 相对值（§4.1.1）。
- **版本不可变**：更新/派生一律 INSERT 新行，旧版本原样保留，历史考试可复现（§4.1.3）。
- 保存前校验（§4.1.2，前后端同规则）：区块越界、主观题题号重复、客观题区域容纳选项数、客观题题号区间重叠等。
- 编辑器交互：拖拽画区块；点选后方向键 ±0.001 微调（Shift 为 ±0.01），Delete 删除；右侧改类型/题号/满分/选项。

## 批量配准（M2）

纯 Rust 实现（文档 §12 备选）：灰度 → 高斯去噪 → Otsu 二值化 → 四角凸包定位 →
单应矩阵透视拉正 → 按模板相对坐标切区块。**零系统依赖**，CI 无需 OpenCV。

- `POST /api/align`：`{ template_id, image_paths, corner_prior?, exam_id?, output_dir? }`
  - 长任务走 `spawn_blocking`，内部 rayon 并行；单次上限 200 张。
  - 配准失败标记 `fallback`，返回归一化四角供前端拖动校正；校正参数可作为同批次 `corner_prior` 先验（§4.2.4）。
  - 传 `exam_id` 时结果落 `answer_sheets` / `sheet_blocks`（含配准矩阵与 bbox）。
- 验收测试：`cargo test --release -p quickmark-server --test align_accuracy`，50 张合成歪斜图验证切块命中率 ≥ 98%。

## 阅卷（M3）

**客观题仅选择题**（用户约定）：`objective` 区块按 questions × options 网格计算填涂度；
单填自动判分，空填/多填/两框接近进存疑复核队列（§4.3）。
识别用相对判据（最高格需明显压过次高格），抵抗配准残差导致的填涂度漂移。

- `POST /api/exams` / `POST /api/exams/{id}/answers`：建考试、写标准答案
- `POST /api/exams/{id}/recognize`：选择题识别入库 `objective_answers`
- `GET /api/exams/{id}/uncertain` / `POST /api/review/objective`：存疑复核队列与批量确认
- `GET /api/exams/{id}/marking/next` / `POST /api/marking/subjective`：主观题预取下一张 + 给分批注（§4.4）
- `POST /api/exams/{id}/finalize`：按 sheet 汇总总分（相关子查询，避免两张明细表笛卡尔积重复计分）

客户端工作台：数字键给分、Enter 提交并下一份、J/K 翻页、Esc 撤销；复核页只展示存疑项。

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
curl http://127.0.0.1:8080/api/templates                 # 每个名字的最新版本
curl http://127.0.0.1:8080/api/templates/1/versions     # 版本历史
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
