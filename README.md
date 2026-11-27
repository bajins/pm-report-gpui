# tools-gpui

JavaFX 桌面工具集（tools-javafx）的 Rust + [GPUI](https://github.com/longbridge/gpui) 重写版。功能对等，UI 全中文，目标平台 Windows 11（GPUI 走 DirectX 12）。

## 功能清单

1. **Excel 与数据库比对（主视图）**
   - 数据来源二选一：选择 Excel（xlsx/xls）或粘贴文本数据（Tab 分列）
   - 数据预览子窗口（80% 尺寸 + 搜索过滤）
   - PostgreSQL 连接测试（成功后配置持久化）+ 异步比对查询
   - 主表 21 列，全局搜索 + 表头逐列勾选筛选 + 点击排序，默认按开发工时降序
   - 复制（TSV 含表头）/ 导出（GB2312 CSV，Excel 直开不乱码）
2. **工时统计**：日期预设（本月/上月/今年/去年）+ 起止日期输入（YYYY-MM-DD 校验）、排产人多选（Popover 勾选列表，打开即异步加载）、查询 + 复制/导出
3. **全屏数据查看**：最大化窗口，与主表共享同一数据实体，主视图重新运行/清空后自动同步；自带搜索 + 复制/导出
4. **个人结案金额**：按用户分组聚合（主担/协从项目数按 `userCode+projectCode` 去重计数、金额累加），按金额降序；新窗口带二次搜索 + 复制/导出

## 构建与运行

前提：Windows 10/11 + [Rust 工具链](https://rustup.rs/)（MSVC target）+ **Visual Studio Build Tools**（C++ 桌面开发负载，链接 DX12 依赖必需）。

```bash
cargo run          # 开发运行
cargo build        # 调试构建
cargo build --release  # 发布构建（target/release/tools-gpui.exe，单文件分发）
cargo test         # 全量单测（service/纯函数层）
cargo clippy --all-targets  # 静态检查
```

配置文件：`%APPDATA%/tools-gpui/config.json`（不含密码）；密码存 Windows 凭据管理器（keyring，失败静默降级为内存态）。

## 与 Java 版的差异（改进项）

以下改动不触碰业务计算规则（金额占比、排序规则等逐位一致）：

| 改进项 | 说明 |
|---|---|
| 空金额跳过修复 | Java 版比对查询中项目金额为空时可能中断/异常，Rust 版空金额行跳过个人金额计算（uj_amount 留空），不中断整次运行 |
| 连接信息持久化 | 数据库配置保存至 `%APPDATA%` JSON + 密码入 Windows 凭据管理器，下次启动自动回填（Java 版无持久化） |
| 主题化 UI + 深色模式 | 按钮统一主题变体（primary/secondary），运行中按钮 loading 态；gpui-kit 内置深色模式切换 |
| 布局重排 | 状态栏移至窗口底部整行；操作按钮按数据操作/视图组拆分 |
| 主表默认排序 | 主结果表默认按开发工时降序（Java 版注解定义了但从未启用） |
| 异步查询 | 工时统计排产人加载改异步（Java 版 FX 线程同步查库属缺陷，不照搬） |
| 单 exe 分发 | 无需 JRE，产物体积与启动速度显著优于 Java 版 |

## 架构速览

```
src/
├── main.rs            # 入口：打开主窗口
├── views/             # excel_diff_db / work_hour_count / fullscreen_view / ut_amount_view / preview_view
├── service/           # main_service（SQL 常量+占位替换）/ ut_amount（结案聚合）
├── model/             # 数据模型 + 静态列定义
└── utils/             # db / table_helper（通用过滤排序 delegate）/ export / import / config / num
```

- 通用表格基建：`TableState` + `GenericDelegate` 服务 4 张表（全局搜索 ∩ 逐列勾选过滤 + 排序）
- 异步模式：tokio 独立 `Runtime` 后台查库，结果回 GPUI 主线程更新 Entity
- UI 层一期不做自动化测试（GPUI 无成熟测试基建），核心逻辑全在 service/utils 纯函数层并覆盖单测
