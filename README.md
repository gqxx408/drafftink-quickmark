# QuickMark · 线上阅卷系统

校内局域网线上阅卷系统，**教师机 + 内网服务端 + PostgreSQL** 架构。设计依据见 [`线上阅卷系统技术文档.md`](./线上阅卷系统技术文档.md)。

> 当前进度：**UI 按「快阅 · 无框」原型重写**（M0~M5 全部功能保留，视觉与交互换代）。
> M0 验收：客户端经 Tauri command 调用内网 API 取回模板数据。
> M1 验收：拖拽定义一套 20 题客观 + 2 题主观模板并保存。
> M2 验收：一批 50 张歪斜扫描图，零逐区块框选，切图正确率 ≥ 98%。
> M3 验收：单场考试完整批完，键盘流可用。
> M4 验收：导出单文件 HTML，离线输入学号+查询码可查分与错题。
> M5 验收：达成第 8 节量化指标（见下）。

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
  - 四角检测：去孤立噪点 → 优先边缘带深色像素 → 凸包求四边形 → 几何合理性校验（面积占比/页面覆盖/四象限/边长），抗阴影与中央文字干扰。
  - 配准失败标记 `fallback`；客户端在扫描图上**拖动 4 个角点**校正（同时支持微调），校正参数作为整批 `corner_prior` 先验（§4.2.4）。
  - 传 `exam_id` 时结果落 `answer_sheets` / `sheet_blocks`（含配准矩阵与 bbox），并自动推进 `draft→scanning`。
  - `POST /api/align/async` + `GET /api/tasks/{id}`：后台任务与实时进度（tasks 表），客户端显示进度条。
- 验收测试：`cargo test --release -p quickmark-server --test align_accuracy`，50 张合成歪斜图验证切块命中率 ≥ 98%。

## 阅卷（M3）

**客观题仅选择题**（用户约定）：`objective` 区块按 questions × options 网格计算填涂度；
单填自动判分，空填/多填/两框接近进存疑复核队列（§4.3）。
识别用相对判据（最高格需明显压过次高格），抵抗配准残差导致的填涂度漂移。

- `POST /api/exams` / `GET|POST /api/exams/{id}/answers`：建考试、读取/批量写标准答案（客户端「标准答案」页逐题录入或 CSV 批量导入，题号,答案,满分）
- `POST /api/exams/{id}/bind/auto`：按扫描图文件名中的学号自动绑定名册（不覆盖手动绑定，不做序号猜测）；名册支持原生 CSV 文件导入
- `POST /api/exams/{id}/recognize`：选择题识别入库 `objective_answers`
- `GET /api/exams/{id}/uncertain` / `POST /api/review/objective`：存疑复核队列与批量确认；存疑项自动裁出该题选项行 PNG（`review_image_path`）供复核页直观判读
- `GET /api/exams/{id}/marking/next` / `POST /api/marking/subjective`：主观题预取下一张 + 给分批注（§4.4）
- `POST /api/exams/{id}/finalize`：按 sheet 汇总总分（相关子查询，避免两张明细表笛卡尔积重复计分）
- **回看/改分/打回**：`GET /api/exams/{id}/marking/progress`（全部主观题给分状态，支持按学号/姓名/题号筛选）、`GET /api/exams/{id}/marking/slice?sheet_id=&question_no=`（定位切片改分）、`DELETE /api/marking/subjective?sheet_id=&question_no=`（打回重批）
- **考试状态流转**：`POST /api/exams/{id}/status` 校验 `draft→scanning→marking→published` 不回退；align/recognize/给分/publish 自动推进

客户端工作台：数字键给分、Enter 提交并下一份、J/K 翻页、Esc 撤销；复核页只展示存疑项。

## 统计与发布（M4）

- `POST /api/students` 导入名册（每行 `学号,姓名,班级`）；`POST /api/exams/{id}/bind` 批量把答题卡绑定学号。统计/查询包只含已绑定学生。
- `GET /api/exams/{id}/statistics`：PG 窗口函数 `RANK()/PERCENT_RANK()` 算排名与百分位，预聚合缓存到 `exam_statistics`（avg / distribution / questions），整页一次返回。
- `POST /api/exams/{id}/publish`：`{ query_code }` → 每生 JSON（总分/排名/错题/批注）用 **PBKDF2-HMAC-SHA256(120000) + AES-256-GCM** 加密（每生独立 12B nonce），tera 渲染为单文件 HTML（内联 CSS/JS、零网络请求）；sha256 写 `query_packages`。
- P3 交换包接口（契约在 `drafftink-contracts::exchange`）：
  - `POST /api/exchange/packages`：收 `HomeworkPackage`（含题目引用、名册、作答），按 `package_id` 幂等建考试/答案/名册/作答并复用统计口径，替代人工 xlsx 导名册。
  - `GET /api/exchange/packages/{package_id}/result` / `POST .../finalize`：返回契约 `ExchangeResultPackage`（逐生逐题得分 + 逐题正确率/区分度），并发 `grade.updated` 到本地 `event_outbox`。
  - `GET /api/exchange/outbox` / `POST /api/exchange/outbox/ack`：供 gateway 薄 relay 拉取并确认回流事件。
  - `GET /api/exchange/packages/{package_id}/item-stats`：输出仅含 examgen `itemId` 引用题的质量分回写明细。
  - 客户端「交换包互联」页：粘贴 HomeworkPackage JSON 收包阅卷、查看逐题统计与回传包、复制回传包 JSON、`finalize` 发出 `grade.updated`、查看/确认 outbox；宿主进程设 `QUICKMARK_TOKEN`（`aud=quickmark` 的 id token）后由 Rust 壳注入 Bearer，前端不接触令牌。
- 学生双击 HTML，输入学号 + 查询码，浏览器 `crypto.subtle` 解密；页面先以 SHA-256 校验内联密文完整性。**密钥 = 学号 + 查询码**，查询码须与文件分开告知。
- 安全边界：单文件含全班加密数据，仅防随手翻看/误传泄露，不抗专业破解（§4.6.3）。

## 界面（快阅 · 无框工作台）

参考 `UI/` 原型重写：`style.css` 设计系统（青绿 accent / 纸张质感 / 键盘 kbd 样式）、`index.html` SVG 图标精灵；
`App.vue` 为 shell（顶栏品牌+考试 chip+进度环+主题/帮助，侧栏工作区导航，底部快捷键状态条）。
阅卷工作台 `MarkingWorkbench.vue` 采用键盘打分核心：数字缓冲（连按 1、2=12 分）、Shift+1~4 得分点、
常用分档、快捷批注、Esc 撤销、? 帮助浮层、完成庆祝；左栏作答切片纸张、右栏评分面板。
所有交互接真实后端（服务端的 `marking_next` 额外返回学生信息与进度计数供页眉/进度环使用）。

## 打磨与验收（M5）

- **双主题**：暗色（默认，夜间阅卷）/ 亮色，各视图 header 一键切换，`localStorage` 持久化；全部颜色走语义 CSS 变量（`style.css`）。
- **双屏**（§4.4）：统计面板「推送到副屏」打开 stats 窗口，主屏经 Tauri event 推送统计快照，副屏只读、零轮询。
- **虚拟滚动**：自实现 `VirtualList.vue`（无依赖），学生排名表仅渲染视口内行，支撑 §5.3 单场 ≤2000 人。
- **试用反馈**：应用内记录问题/建议到本机，可导出 JSON；不联网上传。

### §8 量化指标验收

| 指标 | 目标 | 实测/状态 |
|---|---|---|
| 单张配准 + 切区块 | < 200ms | ✅ 约 116ms（`perf_bench`，2480×3508 合成图） |
| 批量 50 张 | < 10s | ✅ 约 1.1s（rayon 并行） |
| 统计报表生成 | 秒级 | ✅ PG 聚合 + 预聚合缓存 |
| 离线查询包打开 | 秒开零网络 | ✅ 单文件 HTML ~8KB，Web Crypto 本地解密 |
| 客户端冷启动 | < 1s | ⏳ 人工确认（Tauri 原生窗口） |
| 翻页/打分 60fps | 键盘无可感延迟 | ⏳ 人工确认（键盘流无重渲染瓶颈） |

> 性能基准：`cargo test --release -p quickmark-server --test perf_bench -- --nocapture`。
> 冷启动与 60fps 属 UI 体感指标，需在真机试用时确认。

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

### 登录与鉴权（第 5 步）

默认 `QUICKMARK_AUTH_MODE=local`，教师机独立运行，不依赖 `drafftink-id`：

- 未设置 `QUICKMARK_LOCAL_PASSWORD` 时，服务端启动随机生成 12 位口令并打印到控制台；也可设固定口令。
- 客户端启动显示登录页，口令登录由 Rust 壳换取 HS256 token（`AccessClaims` 契约同形状），持久化到本机会话文件，前端不接触令牌内容。
- `POST /api/auth/login` 免鉴权；其余业务路由需 `Authorization: Bearer <token>`；`GET /api/auth/me` 返回当前身份与模式；连续 5 次错误口令锁定 60 秒。
- 切到统一身份：`QUICKMARK_AUTH_MODE=id` + `ID_BASE_URL`，登录代理到 `drafftink-id` 的 `/api/id/token`，验签走 JWKS 公钥（RS256）。两种模式客户端登录界面一致。
- 兼容既有自动化：客户端仍支持 `QUICKMARK_TOKEN` 环境变量覆盖会话令牌。

## 验证接口

```bash
curl http://127.0.0.1:8080/api/health
TOKEN=$(curl -sS -X POST -H 'Content-Type: application/json' \
  -d '{"password":"<本机口令>"}' http://127.0.0.1:8080/api/auth/login \
  | python3 -c "import json,sys; print(json.load(sys.stdin)['data']['accessToken'])")
curl -H "Authorization: Bearer $TOKEN" http://127.0.0.1:8080/api/templates
curl -H "Authorization: Bearer $TOKEN" http://127.0.0.1:8080/api/auth/me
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
