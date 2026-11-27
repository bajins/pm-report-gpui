# tools-gpui 设计文档

用 Rust + GPUI 完整重写 tools-javafx（Java 25 + JavaFX 21 桌面工具集），功能对等，UI 全中文，目标平台 Windows 11（GPUI 走 DirectX 12）。

## 意图与目标

- **为什么**：作者希望以 Rust + GPUI 技术栈重写现有 JavaFX 工具集，获得单 exe 分发、更小体积、更快启动。
- **目标**：三个功能模块完整对等迁移——Excel 与数据库比对（主视图）、工时统计、全屏数据查看。
- **非目标**：不做多语言切换（保持全中文硬编码）、不做 JDeploy 文件关联、不做 JPMS/反射注解驱动的对应复刻（Rust 用宏/静态定义达到同等效果）。
- **反目标**：砍功能、改变现有业务计算规则（金额占比、排序规则等必须逐位一致）。

## UI/UX 改进项（用户已确认，全部纳入一期，不改业务逻辑）

1. **连接信息持久化**：数据库配置（类型/IP/端口/库名/用户/密码）保存到 `%APPDATA%/tools-gpui/config.json`（`confy` 或手写 serde_json），下次启动自动回填；密码不落明文，用 `keyring` crate 存 Windows 凭据管理器（失败则回退内存态不持久化）。
2. **按钮主题化**：全部按钮改用 gpui-kit 主题变体（primary/secondary/danger），删除现有 FXML 中的散装内联配色（蓝/绿/粉/荧光黄绿/灰）；运行中按钮显示 loading 状态替代仅文字变化。
3. **布局重排**：保持「数据来源 / 数据库配置 / 操作」三行分组结构；第三行拆分——复制/导出/搜索归数据操作组，全屏/结案金额归视图组；状态栏移至窗口底部整行（不再挤在按钮行尾部）。
4. **表格默认排序**：主结果表默认按「开发工时」降序（对应现有 `@TableCol.defaultSort` 属性从未启用的能力）。
5. **深色模式**：直接采用 gpui-kit 内置主题切换能力，白送。

## 约束

- 数据库实际只支持 PostgreSQL（现有 SQL 是 PG CTE + 正则 + 类型转换语法）；界面上保留 dbType 下拉但仅 PostgreSQL 可用（其余灰显或隐藏——**决策：下拉只保留 PostgreSQL 一项，简化实现**）。
- SQL 保持「常量 + 占位注释行替换」模式，不改为参数化拼接。
- UI 文案与现有 JavaFX 版本保持一致。

## 方案（已确认）

**方案 A：gpui-kit 单 crate 分模块**。`gpui-kit = "0.11"`（crates.io，Longbridge 出品，一周前仍在发版）一条依赖提供 GPUI + 75+ 组件；TableView 自带虚拟滚动、可调列宽、排序、单元格选择。否决 workspace 多 crate（4K 行规模过度设计）与裸 GPUI 自造组件（重复造轮子）。

## 模块映射

| JavaFX 现有 | Rust 对应 |
|---|---|
| `ToolsjavafxApplication` / `Launcher` | `main.rs`：gpui `Application::new().run()`，创建主窗口 |
| `ExcelDiffDbController` | `views/excel_diff_db.rs` |
| `WorkHourCountController` | `views/work_hour_count.rs` |
| `FullscreenViewController` | `views/fullscreen_view.rs` |
| `MainService`（SQL 常量 + 占位替换） | `service/main_service.rs`（同模式，`str::replace` 占位行） |
| `JdbcUtil`（连接缓存） | `utils/db.rs`：tokio-postgres 连接，`HashMap` 按 key 缓存 |
| `@TableCol` 注解驱动建列 | `model/` 中每表静态 `Column` 定义 + 派生宏或手写 `columns()` 函数（**决策：手写静态数组，字段仅 22 个，宏收益低**） |
| `JfxTableFilterUtils` 顶部搜索 + ControlsFX TableFilter 表头逐列勾选筛选 | 顶部全局搜索（所有字段子串、忽略大小写、任一命中即显示）+ 逐列筛选：自定义 `render_th` 在表头加筛选图标，点击弹 Popover 内列该列去重值 + 勾选过滤（**用户已确认对等实现**，4 个表格通用） |
| `ToastUtils` | gpui-kit `Toast` / `Notification` |
| `ViewNavigator.loadSceneMaxWindow` | gpui `cx.open_window` 新窗口 |
| POI Excel 读写 | `calamine`（读 xlsx/xls）+ `rust_xlsxwriter`（写） |
| Hutool CSV（GB2312 导出） | 手写 CSV 序列化，`encoding_rs` 编码 GB2312 |
| ControlsFX CheckComboBox（排产人多选） | gpui-kit `Popover` + 多选勾选列表（**决策：Popover + 多选列表，组件语义最接近**） |
| DateRangePicker + 预设（本月/上月/今年/去年） | gpui-kit `DatePicker` 若无范围选择，则两个 `DatePicker` + 预设按钮组（**决策：预设按钮组 + 两个日期输入，日期输入用文本框 `YYYY-MM-DD` + 校验，一期不引日历面板**） |
| `JfxUtils.copyTableContent`（TSV 复制） | 遍历行 + `arboard` 写剪贴板 |
| `JfxUtils.exportTableContent`（CSV GB2312） | 同上 CSV 实现 |
| 端口输入限制 / 聚焦全选 | 文本输入组件 `on_input` 过滤非数字；全选为可选优化 |

## 数据模型

现有模型字段全为 `String`（`StringProperty`），Rust 版保留为 `String` 字段（数值列如工时/金额也存字符串，保持与现有排序、`stripTrailingZeros`、`toPlainString` 行为逐位一致）。金额计算用 `rust_decimal` 对应 Java `BigDecimal`。

- `RawData { pm_project_code, prj_amount }`
- `ProjectDevData`：22 个 String 字段（user_code…pm_prj_hours）
- `ProjectDevAmountData`：`ProjectDevData` + `prj_amount` + `uj_amount`（组合而非继承）
- `UserAmountData`：user_code…amount + 主担/协从/总项目数

### 数值行为对齐要点（Golden Master 测试首批用例）

- **除法/乘法舍入**：Java `divide(x, 6, HALF_UP)` 与 `setScale(2, HALF_UP)` → rust_decimal 须用 `round_dp_with_strategy(n, MidpointNearestAway)`（默认的 `MidpointNearestEven` 是银行家舍入，与 HALF_UP 逐位不一致，严禁直接用 `round_dp`）。
- **`stripTrailingZeros().toPlainString()`**：rust_decimal 无直接等价物（`normalize()` 大数时可能产科学计数法），手写「去尾零 + to_plain」函数。
- **calamine 数值单元格 → String**：Java 版 `setCellType(STRING)` 强转；calamine 返回 f64，须对整数值 f64 去掉 `.0`，避免项目编码/金额字符串与 SQL IN 匹配出错。
- **两处空值排序语义相反，照抄不统一**：列排序比较器（JfxUtils.NUMERIC_COMPARATOR）空值排最前；结案金额窗口排序空值排最后且非数字回退字符串降序。各写各的比较器。
- **prj_amount 为空/非数字**（**用户已确认**）：跳过该行计算（uj_amount 留空），不中断整次运行；结案金额统计窗口按现有逻辑自然跳过空金额行。

## 功能对等清单（审查补充）

以下为审查确认必须对等实现的功能点：

1. **粘贴数据入口**：模态弹窗 TextArea，按 `\t` 分列、按行解析为 RawData，自动清空旧数据；确认后主界面文件名显示「粘贴的数据」。
2. **数据预览子窗口**（btnPreview）：非模态独立窗口，标题「数据预览 (共 N 条)」，内含自己的搜索框 + RawData 表格 + 列宽自适应，尺寸为父窗口 80% 并相对居中。
3. **个人结案金额窗口**（btnUtAmount）：按 user_code 分组，主担/协从项目数按 `userCode+projectCode` 去重计数（主担判定 = user_code == lead_user_code），金额累加；按 amount 降序（空值最后、非数字回退字符串降序）；新窗口带二次搜索 + 复制/导出。
4. **主界面按钮状态机**：初始时预览/运行/复制/导出/结案金额/全屏/工时统计均禁用；数据加载后启用预览+运行；测连成功后启用工时统计；运行成功后启用复制/导出/结案金额/全屏/工时统计。状态栏颜色：解析中橙、成功绿、失败红。
5. **工时统计窗口**：打开时异步加载排产人列表（失败时空列表 + 错误提示，不阻塞窗口）；日期预设默认选中「本月」（本月/上月/今年/去年）；排产人不选时 SQL 保留硬编码默认 5 人列表（既有业务语义，照搬）。
6. **Excel 比对的运行参数**：`startDate=""`、`arrangeUsers=null`（即不限日期、用默认排产人）——照搬。
7. **全屏查看窗口**：与主表共享同一数据 `Entity`，数据更新联动。
8. **导出/复制范围语义**：只含可见列、按过滤+排序后的当前视图数据；TSV 复制（含表头，值内 `\t`/`\n` 替换为空格）、CSV 导出 GB2312 编码（GB2312 外字符替换处理与 Hutool 行为对齐验证）。
9. **端口输入限制**：端口框只允许数字；数据库输入框聚焦全选（可选项，一期可不做聚焦全选）。
10. **全局搜索**：所有字段子串匹配、忽略大小写、任一命中即显示；空搜索显示全部；状态栏显示「过滤后 N 条」。

## 目录结构

```
tools-gpui/
├── Cargo.toml
├── docs/superpowers/specs/
└── src/
    ├── main.rs
    ├── views/        # excel_diff_db.rs, work_hour_count.rs, fullscreen_view.rs
    ├── service/      # main_service.rs（SQL 常量 + 占位替换）
    ├── model/        # raw_data.rs, project_dev.rs, user_amount.rs, columns.rs
    └── utils/        # db.rs, table_helper.rs, toast.rs, clipboard.rs, csv.rs, config.rs
```

依赖：`gpui-kit`（default features + windows）、`tokio`（独立 `Runtime`）、`tokio-postgres`、`calamine`、`arboard`、`rust_decimal`、`encoding_rs`、`rfd`（原生文件对话框，Windows 上须主线程或 async API 调用并与 GPUI 事件循环共存，spike 中验证）、`serde`/`serde_json`（配置持久化）、`keyring`（密码存 Windows 凭据管理器）。~~rust_xlsxwriter~~（删除：项目只读 Excel 不写，导出走 CSV）。

## 异步模式（既定写法）

GPUI Entity 不可在后台线程可变借用。统一模式：

```rust
cx.spawn(async move |cx| {
    let rows = tokio::task::spawn_blocking(move || service.query(...)).await;
    // 经 cx.update 回主线程更新 Entity、启用/禁用按钮、写状态栏
    cx.update(|cx| entity.update(cx, |state, cx| { ... }))?;
})
```

tokio 以独立 `Runtime::new()` 运行（GPUI 自带单线程 foreground executor + background executor，不混用）。工时统计的排产人列表加载同样异步（Java 版 FX 线程同步查库属既有缺陷，不照搬）。

## 实现前 Spike（0.5 天，验证五个关键点）

以下每一点都可能推翻组件级决策，须先建 spike 工程验证：

1. TableView delegate 自定义 `render_th`（逐列筛选的前提——已确认 delegate 有此方法，验证渲染 Popover 触发的交互细节）
2. Popover 定位与非模态行为
3. Toast / Notification 自动消失时机
4. Dialog 模态（粘贴数据弹窗）
5. `cx.open_window` 非模态子窗口 + rfd 与事件循环共存
6. gpui-kit 主题切换（深色模式）+ 按钮 loading 态（改进项 2/5 的前提）

## 测试规范

service 层纯函数单测：SQL 占位替换、金额计算（含舍入方向）、去尾零函数、calamine 单元格转字符串、TSV/CSV 序列化、两处排序比较器。「数值行为对齐要点」全部列为 Golden Master 首批用例（用 Java 版跑出期望值做对照）。UI 层一期只做冒烟（窗口能开、按钮在）。

## 遗留给实现者

- gpui-kit 0.11 各组件的精确 API（以本地 `cargo doc` / docs.rs 为准，以 spike 验证结果为准，不采信未核实的搜索结果）。
- 主题配色（决策：直接用 gpui-kit 默认主题，不做定制）。
- Excel 读取 `.xls` 老格式由 calamine 支持情况决定（决策：一期只保证 `.xlsx`，`.xls` 文件对话框不列出）。
