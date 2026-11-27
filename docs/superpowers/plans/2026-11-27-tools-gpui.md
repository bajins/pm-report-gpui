# tools-gpui 实现计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 用 Rust + gpui-kit 0.11 在 `E:\projects\tools-gpui` 完整重写 tools-javafx，功能对等 + 5 项已确认 UI 改进。

**Architecture:** 单 crate 分模块（views/service/model/utils），TableView delegate 承载静态列定义与逐列筛选，tokio 独立 runtime 承载数据库查询经 `cx.update` 回主线程。

**Tech Stack:** Rust (edition 2021)、gpui-kit 0.11（crates.io）、tokio、tokio-postgres、calamine、arboard、rust_decimal、encoding_rs、rfd、serde/serde_json、keyring。

**Spec:** `docs/superpowers/specs/2026-11-27-tools-gpui-design.md`（本计划与其同目录上级，执行者必读）

## Global Constraints

- 所有工作在 `E:\projects\tools-gpui`（已存在 docs/，其余待建），不动 `E:\projects\tools-javafx`。
- SQL 保持「常量 + 占位注释行替换」模式（占位键见 Task 5，逐字从 Java 版拷贝）。
- 模型字段全 `String`；数值列不转类型存储。
- rust_decimal 舍入一律 `round_dp_with_strategy(n, MidpointNearestAway)`（对应 Java HALF_UP），严禁 `round_dp`。
- UI 文案全中文，与 JavaFX 版一致（各窗口标题、按钮文字、状态文案以 spec 功能对等清单为准）。
- 提交遵循 Conventional Commits，禁止 Co-Authored-By。
- 数值行为对齐用例的期望值来自 Java 版（Golden Master，见各任务测试步骤）。
- gpui-kit API 细节以 Task 1 spike 的验证结论为准；本计划中的组件名（Popover/Toast/Dialog）若 spike 发现实际名称不同，以 spike 结论替换并在提交信息注明。

## Review Focus

spec 暗示但无任务测试覆盖、最可能咬人的五类输入（各自已挂到 owning task）：

1. **prj_amount 列含空串/非数字**（Excel 手改脏数据）→ 跳过该行不中断（Task 6 测试）。
2. **calamine 数值单元格产出 `"100.0"` 项目编码**→ SQL IN 匹配 0 行（Task 4 测试）。
3. **`divide` 舍入到 6 位时第 7 位恰为 5**（如 0.0000005）→ HALF_UP 进位而非银行家舍入（Task 6 测试）。
4. **去尾零遇到 `1E+2` 类值**（负 scale）→ 必须输出 `"100"` 非 `"1E+2"`（Task 6 测试）。
5. **CSV 导出遇到 GB2312 外字符**（如 emoji）→ 替换为 `?` 不 panic（Task 8 测试）。

---

### Task 1: Spike 工程——验证 gpui-kit 关键能力

**Files:**
- Create: `Cargo.toml`、`src/main.rs`（spike 版，Task 2 会重构）
- Create: `docs/superpowers/plans/spike-notes.md`（验证结论，后续任务依据）

**Interfaces:**
- Produces: `docs/superpowers/plans/spike-notes.md`，逐条记录 spec「实现前 Spike」6 点的实测结论：可用组件的真实名称/路径、`render_th` 自定义表头交互细节、rfd 调用方式（主线程/async）、主题切换 API、按钮 loading 态实现方式、`cx.open_window` 用法。后续所有 UI 任务的组件选型以此文件为准。

- [ ] **Step 1: 建 spike 工程**

`cargo init --name tools-gpui`，Cargo.toml 加 `gpui-kit = "0.11"`（default features）、tokio、tokio-postgres、calamine、arboard、rust_decimal、encoding_rs、rfd、serde/serde_json、keyring。`cargo build` 通过（gpui Windows 编译需 VS Build Tools，失败则停下报告环境问题）。

- [ ] **Step 2: 写 spike 验证程序**

`main.rs` 单窗口逐项验证 spec Spike 清单 6 点：TableView（自定义 delegate 的 `render_th` 渲染按钮弹 Popover）、Toast、模态 Dialog、`cx.open_window` 第二窗口、rfd 文件对话框、主题切换、按钮 loading。每项一个按键触发。

- [ ] **Step 3: 运行并记录结论**

`cargo run` 逐项手动验证，结论写入 `spike-notes.md`（含每个组件的 use 路径和最小可用代码片段）。任何一点不可行 → 停止，报告用户（可能推翻 spec 组件决策）。

- [ ] **Step 4: Commit**

```bash
git init && git add -A && git commit -m "feat: gpui-kit 能力 spike 验证工程"
```

### Task 2: 项目骨架 + 数据模型 + 列定义

**Files:**
- Create: `src/model/raw_data.rs`、`src/model/project_dev.rs`、`src/model/user_amount.rs`、`src/model/columns.rs`、`src/model/mod.rs`
- Rewrite: `src/main.rs`（空窗口骨架：Application::new + 主窗口 + 空 views mod）

**Interfaces:**
- Produces:
  - `pub struct RawData { pub pm_project_code: String, pub prj_amount: String }`（`#[derive(Clone, Debug)]`）
  - `pub struct ProjectDevData`：22 个 `pub String` 字段，命名与 Java 版字段一致（user_code、user_name、dev_region、dept_code、dept_name、parent_dept_code、parent_dept_name、pm_project_code、project_name、pm_region、lead_user_code、lead_user_name、lead_dev_region、lead_dept_code、lead_dept_name、lead_parent_dept_code、lead_parent_dept_name、lead_dev_region 已列、pm_dev_hours、pm_prj_hours），全部 `Default`
  - `pub struct ProjectDevAmountData { pub dev: ProjectDevData, pub prj_amount: String, pub uj_amount: String }`
  - `pub struct UserAmountData`：user_code、user_name、dev_region、dept_code、dept_name、parent_dept_code、parent_dept_name、lead_prj_qty、asst_prj_qty、total_prj_qty、amount（全 String）
  - `pub struct ColDef { pub name: &'static str, pub width: f32, pub numeric: bool }`（numeric 仅影响排序比较器选择）
  - `columns.rs`：`pub fn raw_data_columns() -> &'static [ColDef]`（项目编码 100、项目金额 120/numeric）、`pub fn project_dev_columns() -> &'static [ColDef]`（22 列，表头文案与宽度逐项照抄 Java 版 `ProjectDevData` 的 `@TableCol`）、`pub fn project_dev_amount_columns()`（22 列 + 项目金额 120/numeric + 个人金额 120/numeric）、`pub fn user_amount_columns()`（照抄 `UserAmountData` 注解）

- [ ] **Step 1: 写列定义断言测试**

`src/model/columns.rs` 底部 `#[cfg(test)]`：断言四个 columns() 的列名序列与 Java 版注解 value 完全一致（如 `project_dev_columns()[0].name == "用户编码"`、长度 22、`project_dev_amount_columns().len() == 24`）。

- [ ] **Step 2: 运行测试验证失败**

Run: `cargo test`
Expected: FAIL（结构未定义）

- [ ] **Step 3: 实现全部模型与列定义**

字段名/表头/宽度从 `E:\projects\tools-javafx\src\main\java\com\bajins\tools\toolsjavafx\model\*.java` 逐项拷贝。

- [ ] **Step 4: `cargo test` PASS**

- [ ] **Step 5: Commit** `feat: 数据模型与静态列定义`

### Task 3: 数值工具（Golden Master 核心）

**Files:**
- Create: `src/utils/num.rs`、`src/utils/mod.rs`

**Interfaces:**
- Produces:
  - `pub fn strip_trailing_zeros(s: &str) -> String`：等价 Java `BigDecimal.stripTrailingZeros().toPlainString()`（输入保证合法十进制串）
  - `pub fn calc_uj_amount(prj_amount: &str, dev_hours: &str, prj_hours: &str) -> Option<String>`：`uj = prj_amount × (dev_hours / prj_hours 保留 6 位 HALF_UP) 保留 2 位 HALF_UP`；prj_amount 解析失败或 prj_hours 为 0/解析失败 → `None`（跳过语义）
  - `pub fn cmp_numeric_blank_first(a: &str, b: &str) -> Ordering`：对应 JfxUtils.NUMERIC_COMPARATOR（blank 最前、非数字回退字符串比较）
  - `pub fn cmp_amount_desc_blank_last(a: &str, b: &str) -> Ordering`：对应 handleUtAmount 排序（降序、blank 最后、非数字回退字符串降序）

- [ ] **Step 1: 写失败测试（期望值先用 Java 验证）**

用本机 Java 跑对照程序产出期望值（jshell 或临时 Java 文件）：
`strip_trailing_zeros`: `("100.00"→"100") ("1.50"→"1.5") ("0.000"→"0") ("123"→"123") ("1E+2"→"100")`
`calc_uj_amount`: `("10000","3","6"→"5000.00") ("10000","1","3"→"3333.33") (dev=1,prj=3,amount=0.0001 → Java 版结果) (""→None) ("abc"→None) (prj_hours="0"→None)`
`cmp_*`: 空串 vs "5"、非数字 "abc" vs "5"、"3" vs "10"（避免字典序陷阱）各方向断言。

- [ ] **Step 2: `cargo test` FAIL**

- [ ] **Step 3: 实现**

`strip_trailing_zeros`：rust_decimal 解析后手写去尾零（处理 `"0.000"→"0"`），再 `to_string()`（rust_decimal 的 to_string 不产科学计数法，但须用测试钉住）。`calc_uj_amount` 用 `Decimal::div` 后 `round_dp_with_strategy(6, MidpointNearestAway)`，乘法后 `round_dp_with_strategy(2, MidpointNearestAway)`。

- [ ] **Step 4: `cargo test` PASS**

- [ ] **Step 5: Commit** `feat: 数值对齐工具（HALF_UP 舍入/去尾零/双排序比较器）`

### Task 4: Excel/粘贴解析（calamine + 文本）

**Files:**
- Create: `src/utils/import.rs`
- Test: `src/utils/import.rs` 内 `#[cfg(test)]`（临时生成 xlsx 用 `rust_xlsxwriter` 作 dev-dependency）

**Interfaces:**
- Produces:
  - `pub fn parse_excel(path: &Path) -> Result<Vec<RawData>, String>`：读第一个 sheet，跳过首行，取前两列；单元格数字 → 整数值去 `.0` 的字符串；文件/格式错误 → `Err(用户可读中文消息)`
  - `pub fn parse_paste(text: &str) -> Vec<RawData>`：按 `\n` 分行、`\t` 分列，空行跳过，缺第二列补空串

- [ ] **Step 1: 写失败测试**

测试用 `rust_xlsxwriter`（dev-dep）生成含数字编码单元格（如数值 100）的临时 xlsx，断言 `parse_excel` 产出 `pm_project_code == "100"`（非 `"100.0"`）；`parse_paste("A\t1\n\nB\t2\nC")` → 3 条，第三条 prj_amount 为 `""`。

- [ ] **Step 2: `cargo test` FAIL**

- [ ] **Step 3: 实现**（数字单元格处理规则：`f64` 若 `fract() == 0` 且绝对值 < 1e15 → 格式化为整数字符串；否则用不产科学计数法的十进制格式化）

- [ ] **Step 4: `cargo test` PASS**

- [ ] **Step 5: Commit** `feat: Excel 导入与粘贴文本解析`

### Task 5: SQL 服务层（占位替换 + 查询）

**Files:**
- Create: `src/service/main_service.rs`、`src/service/mod.rs`、`src/utils/db.rs`
- Test: `src/service/main_service.rs` 内 `#[cfg(test)]`

**Interfaces:**
- Consumes: `src/utils/db.rs`
- Produces:
  - `pub const MAIN_SQL: &str` 与 `QUERY_ARRANGE_USER_SQL: &str`：从 Java 版逐字拷贝（含注释占位行）
  - `pub fn build_query_sql(start_date: &str, end_date: &str, project_codes: &str, arrange_users: &str) -> String`：四个占位键逐字为 `--\tand phl.created_date >= '2025-01-01 00:00:00' AND phl.created_date <= '2025-12-31 23:59:59'`、`--\tand pnp.pm_project_code in ('')`、`and emp.pm_arrange_user in ('PG1605125','PG1508090','PG1706192','PG1505071','PG2006471')`（后两个的替换语义照抄 Java `queryProjectDetail`：project_codes/arrange_users 非空才替换）
  - `db.rs`：`pub struct DbConfig { pub ip, port, db_name, user: String, pub password: String }`；`pub fn connect(cfg: &DbConfig) -> Result<tokio_postgres::Client, String>`；`pub async fn query_rows(client: &Client, sql: &str) -> Result<Vec<ProjectDevData>, String>`（行 → ProjectDevData，工时字段经 `strip_trailing_zeros`，数字列按 PG numeric 直接 `to_string` 后去尾零）
  - `pub fn codes_in_clause(codes: &[String]) -> String`：`('A','B')` 形式（对应 Java StringJoiner）

- [ ] **Step 1: 写失败测试**

断言：全空参 → SQL 与原常量逐字节相等；`start="2025-03-01" end="2025-03-31"` → 替换行含 `>= '2025-03-01 00:00:00'` 且占位注释消失；只有 end → 只含 `<=` 部分（照抄 Java 三分支）；`project_codes="('X')"` → `pm_project_code in ('X')` 且无 `--\t` 前缀；`codes_in_clause(vec![])` → `"()"` 空串语义照抄 Java StringJoiner 空 joiner（注意 Java `setEmptyValue("")` 使空为 `""` 而非 `"()"`——**测试钉死为 `""`**）。

- [ ] **Step 2: `cargo test` FAIL**

- [ ] **Step 3: 实现**（SQL 常量从 Java 文件逐字拷贝，注意 Java text block 的实际行首缩进）

- [ ] **Step 4: `cargo test` PASS**

- [ ] **Step 5: Commit** `feat: SQL 占位替换与数据库查询层`

### Task 6: 结案金额聚合

**Files:**
- Create: `src/service/ut_amount.rs`
- Test: 内嵌 `#[cfg(test)]`

**Interfaces:**
- Consumes: Task 3 `calc_uj_amount`/`cmp_amount_desc_blank_last`
- Produces: `pub fn aggregate(rows: &[ProjectDevAmountData]) -> Vec<UserAmountData>`：照抄 Java `handleUtAmount`——按 user_code 分组（首行带出 user_name/dev_region/dept 等）；`user_code+pm_project_code` 去重计数（user_code == lead_user_code → lead_prj_qty+1 否则 asst_prj_qty+1，total = 两者和）；amount 累加（解析失败的行跳过）；结果按 amount 用 `cmp_amount_desc_blank_last` 降序

- [ ] **Step 1: 写失败测试**

构造 4 行 fixture：同一 user 两项目（一主担一协从）、prj_amount 空行（应跳过金额但不跳项目数计数——**照抄 Java：prj_amount blank 的行 continue，连项目数都不计**，测试钉死此语义）、不同 user。断言项目数、total、amount 累加值（期望值手算 + Java 逻辑对照）、排序顺序。

- [ ] **Step 2: `cargo test` FAIL**

- [ ] **Step 3: 实现**

- [ ] **Step 4: `cargo test` PASS**

- [ ] **Step 5: Commit** `feat: 个人结案金额聚合统计`

### Task 7: TSV 复制 + CSV 导出 + 配置持久化

**Files:**
- Create: `src/utils/export.rs`、`src/utils/config.rs`

**Interfaces:**
- Produces:
  - `pub fn rows_to_tsv(headers: &[&str], rows: &[Vec<String>]) -> String`：制表符分隔、值内 `\t`/`\n`→空格、空值→`""`
  - `pub fn rows_to_csv(headers: &[&str], rows: &[Vec<String>]) -> Result<Vec<u8>, String>`：GB2312 编码，GB2312 外字符替换为 `?` 不报错
  - `config.rs`：`pub struct AppConfig { pub db: DbConfig }`；`pub fn load() -> AppConfig`（`%APPDATA%/tools-gpui/config.json`，不存在/损坏 → Default，密码字段不存文件）；`pub fn save(cfg: &AppConfig)`；密码走 `keyring`（service `tools-gpui`，user `db-password`），失败静默降级内存态

- [ ] **Step 1: 写失败测试**

`rows_to_tsv`: 含 `\t`/`\n` 值转义、空值；`rows_to_csv`: 纯中文串 GB2312 编码后字节断言（如 `"用户编码"` 的 GB2312 字节）、含 emoji → 含 `?` 不 Err；config：临时目录 round-trip（load→改→save→load 相等），密码不出现在 json 文件内容中。

- [ ] **Step 2: `cargo test` FAIL** → **Step 3: 实现** → **Step 4: `cargo test` PASS**

- [ ] **Step 5: Commit** `feat: TSV/CSV 导出与配置持久化`

### Task 8: 主视图（Excel 比对）

**Files:**
- Create: `src/views/excel_diff_db.rs`、`src/views/mod.rs`
- Rewrite: `src/main.rs`（真实入口：加载配置、主窗口渲染 ExcelDiffDb）

**Interfaces:**
- Consumes: Task 2 模型/列、Task 4 import、Task 5 service、Task 7 export、Task 1 spike-notes 组件结论
- Produces: `pub struct ExcelDiffDb`（`Render` 实现）；主窗口内部结构供 Task 9/10 复用（见下）

本任务同时交付**通用表格基建**（后续 3 个窗口复用，实现于 `src/utils/table_helper.rs`）：
- `pub struct TableState<T>`：`rows: Vec<T>`、`search: String`、`col_filters: HashMap<usize, BTreeSet<String>>`、`visible: Vec<usize>`（过滤+排序后行索引）
- `pub fn refresh_visible<T>(state, cols, field_getter: fn(&T, usize) -> &str)`：全局搜索（任一字段子串忽略大小写）∩ 逐列勾选过滤 → 重建 visible
- `pub struct GenericDelegate`：实现 gpui-kit `TableDelegate`，`render_th` 加筛选图标 + Popover 勾选列表（依 spike 结论），`perform_sort` 按 ColDef.numeric 选 Task 3 比较器；默认排序由调用方注入初始 sort 状态

UI 行为照抄 spec 功能对等清单 1/2/4/6/8/9/10 + 改进项 2/3/4/5：三行分组布局、底部状态栏、按钮状态机（7 按钮 enable/disable + 状态色）、粘贴 Dialog、预览子窗口（`cx.open_window`，80% 尺寸）、主表默认按开发工时降序、rfd 文件对话框、运行走异步模式（spec 既定写法，`("".into(), "".into(), codes_in_clause(...), "".into())` 参数语义照抄）、复制/导出走 Task 7。

- [ ] **Step 1: 纯逻辑测试（table_helper）**

`refresh_visible`：3 行数据 + 搜索词命中 1 行 → visible 1 条；列过滤勾选排除值 → 与搜索取交集；全空 → 全部；状态计数文案。

- [ ] **Step 2: `cargo test` FAIL**
- [ ] **Step 3: 实现 table_helper + 主视图**
- [ ] **Step 4: `cargo test` PASS + `cargo run` 手动冒烟**：选文件/粘贴→预览→测连→运行→搜索/列筛选/排序→复制/导出
- [ ] **Step 5: Commit** `feat: 主视图（Excel 比对）与通用表格基建`

### Task 9: 工时统计窗口

**Files:**
- Create: `src/views/work_hour_count.rs`
- Modify: `src/views/excel_diff_db.rs`（「工时统计」按钮 `cx.open_window` 打开本视图）

**Interfaces:**
- Consumes: Task 5 `query_arrange_user`（`db.rs` 加 `pub async fn query_arrange_users(client) -> Result<Vec<(String, String)>, String>`）、Task 8 table_helper、Task 7 export
- Produces: `pub struct WorkHourCount`（Render 实现）

行为照抄 spec 清单 5：打开即异步加载排产人（失败 → 空列表 + Toast 错误）；Popover 多选；日期预设按钮组（本月/上月/今年/去年，默认本月，起止为两个 `YYYY-MM-DD` 文本输入 + 合法性校验）；运行异步查询填充 ProjectDevData 表；复制/导出。排产人不选 → arrange_users 传空（SQL 保留默认 5 人，Task 5 已钉死）。

- [ ] **Step 1: 日期预设纯函数测试**

`src/views/work_hour_count.rs` 内 `#[cfg(test)]`：`preset_range(Preset::ThisMonth, date)` 等四个分支对固定日期（如 2026-11-27）的起止断言；非法日期串校验函数断言。

- [ ] **Step 2: FAIL** → **Step 3: 实现** → **Step 4: PASS + 手动冒烟（需真实库，无库则验证窗口打开与错误降级）** → **Step 5: Commit** `feat: 工时统计窗口`

### Task 10: 全屏查看 + 结案金额窗口 + 收尾

**Files:**
- Create: `src/views/fullscreen_view.rs`、`src/views/ut_amount_view.rs`
- Modify: `src/views/excel_diff_db.rs`（两按钮接线）
- Create: `README.md`

**Interfaces:**
- Consumes: Task 6 `aggregate`、Task 8 table_helper 与 `ExcelDiffDb` 的共享数据 Entity（主表数据 `Entity<Vec<ProjectDevAmountData>>` 传入 fullscreen）、Task 7 export

- [ ] **Step 1: 实现 fullscreen_view**（共享 Entity 联动 + 搜索 + 复制/导出 + 最大化窗口）

- [ ] **Step 2: 实现 ut_amount_view**（调用 aggregate + 二次搜索 + 复制/导出 + 新窗口）

- [ ] **Step 3: 手动冒烟全流程**（主视图 → 运行 → 全屏联动 → 结案金额窗口数值与 Java 版对照抽查）

- [ ] **Step 4: README**（构建/运行说明、与 Java 版差异清单：空金额跳过修复、连接持久化等改进项）

- [ ] **Step 5: 全量 `cargo test` + `cargo clippy` 通过 → Commit** `feat: 全屏查看与结案金额窗口，功能对等完成`
