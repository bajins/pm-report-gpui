//! Excel 与数据库比对主视图（对照 Java `ExcelDiffDbController` + `excel-diff-db.fxml`）。
//!
//! 布局：三行分组（数据来源 / 数据库配置 / 操作按钮）+ 主表格 + 底部整行状态栏。
//! 按钮状态机照抄 Java `loadDataToMemory`/`handleTestConn`/`handleRun` 的
//! enable/disable 转移；运行走异步模式（tokio 独立 Runtime 查询 → 主线程更新）。
//! UI 改进项（用户已确认）：按钮用主题变体、运行中 loading 态、主表默认按
//! 开发工时降序、dbType 固定 PostgreSQL。

use std::path::PathBuf;
use std::sync::mpsc;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::input::{Textarea, TextareaState as KitTextareaState};
use gpui_kit::component::label::Label;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::separator::Separator;
use gpui_kit::component::table::{DataTable, TableState as KitTableState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Bounds, ClipboardItem, Context, Entity, IntoElement, ParentElement as _,
    Pixels, Render, SharedString, Styled as _, Window, WindowBounds, WindowOptions, div,
    open_window, px, size,
};

use crate::log_info;
use crate::model::columns;
use crate::model::{ProjectDevAmountData, RawData};
use crate::service::main_service::{build_query_sql, codes_in_clause};
use crate::service::ut_amount::aggregate;
use crate::utils::config::{load, save};
use crate::utils::db::{DbConfig, connect, query_rows};
use crate::utils::export::{rows_to_csv, rows_to_tsv};
use crate::utils::import::{parse_excel, parse_paste};
use crate::utils::log::elapsed_text;
use crate::utils::num::calc_uj_amount;
use crate::utils::table_fill::fill_table;
use crate::utils::table_helper::{GenericDelegate, TableState, apply_sort, refresh_visible};
use crate::views::button_colors::{JavaButtonColor, colored_button};

/// 数据来源状态标签的语义色（对照 Java lblSourceStatus 红/橙/绿）
#[derive(Clone, Copy, PartialEq)]
enum SourceStatus {
    /// 未加载数据（红）
    Empty,
    /// 正在解析（橙）
    Parsing,
    /// 已加载 N 条（绿）
    Loaded,
    /// 加载失败（红）
    Failed,
}

/// 主视图状态与事件处理（对照 Java ExcelDiffDbController）。
pub struct ExcelDiffDb {
    /// 数据来源文件名显示（对照 filePathField，粘贴时显示「粘贴的数据」）
    file_path: String,
    /// 文件路径输入框（对照 Java filePathField：只读展示，弹性占满行内剩余宽度）
    file_path_input: Entity<InputState>,
    /// 粘贴弹窗文本框状态（视图持久持有，保证 Dialog 重绘时实体存活）
    paste_input: Option<Entity<KitTextareaState>>,
    /// 暂存导入的原始数据（不直接显示在主界面）
    cached_data: Vec<RawData>,
    /// 数据来源状态
    source_status: SourceStatus,
    /// 数据来源状态文案
    source_text: String,

    // 数据库配置输入框状态实体（对照 dbIpField/dbPortField/dbNameField/dbUserField/dbPasswordField）
    ip_input: Entity<InputState>,
    port_input: Entity<InputState>,
    db_name_input: Entity<InputState>,
    user_input: Entity<InputState>,
    password_input: Entity<InputState>,
    /// 配置错误/成功提示（对照 ToastUtils，此处简化为内联提示行 + Toast）

    /// 测试连接进行中（按钮 loading）
    testing: bool,
    /// 运行进行中（按钮 loading + 禁用）
    running: bool,

    /// 主表数据（过滤/排序状态共享给 delegate）
    table_data: Entity<TableState<ProjectDevAmountData>>,
    /// 通用表格 delegate 实体（gpui-kit 表格状态）
    table: Entity<KitTableState<GenericDelegate<ProjectDevAmountData>>>,
    /// 主表搜索框状态
    search_input: Entity<InputState>,
    /// 底部状态栏文案（对照 statusLabel）
    status_text: String,

    /// 「个人项目金额」运行成功标记（决定复制/导出/全屏可用）
    result_ready: bool,
}

/// 开发工时列索引（PROJECT_DEV_AMOUNT_COLUMNS 第 17 列），默认排序依据。
/// 公开给全屏窗口复用（M5：消除魔数 17）。
pub(crate) const DEV_HOURS_COL: usize = 17;

/// 列表子窗口的默认尺寸与位置：与主窗口同一规则（屏幕可视区宽高各 80%，
/// 相对可视区居中），不随主窗口当前大小变化。
///
/// - `cx`：应用上下文（读取主显示器可视区域）
fn default_window_bounds(cx: &App) -> Bounds<Pixels> {
    let visible = cx
        .primary_display()
        .map(|d| d.visible_bounds())
        .unwrap_or_default();
    Bounds::centered_at(
        visible.center(),
        size(visible.size.width * 0.8, visible.size.height * 0.8),
    )
}

impl ExcelDiffDb {
    /// 构建视图：初始化输入框（回填持久化配置）与表格（默认按开发工时降序）。
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 回填持久化配置（json + keyring 密码）
        let cfg = load();
        let mk_input =
            |text: &str, placeholder: &str, window: &mut Window, cx: &mut Context<Self>| {
                cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(placeholder)
                        .default_value(text.to_string())
                })
            };
        let ip_input = mk_input(&cfg.db.ip, "127.0.0.1", window, cx);
        // 端口输入限制为纯数字（F5）：validate 在每次输入时拦截非法字符
        let port_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("5432")
                .default_value(cfg.db.port)
                .validate(|text, _| !text.is_empty() && text.chars().all(|c| c.is_ascii_digit()))
        });
        let db_name_input = mk_input(&cfg.db.db_name, "sys_db", window, cx);
        let user_input = mk_input(&cfg.db.user, "", window, cx);
        let password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("密码")
                .masked(true)
                .default_value(cfg.db.password)
        });

        // 主表数据状态：先空，运行后填充
        let table_data = cx.new(|_| TableState::<ProjectDevAmountData>::default());
        // delegate：默认按开发工时降序（用户确认的改进项）
        let delegate = GenericDelegate::<ProjectDevAmountData> {
            cols: columns::project_dev_amount_columns(),
            state: table_data.clone(),
            sort: Some((DEV_HOURS_COL, true)),
            width_overrides: None,
            filled_for: None,
            header_min_widths: Vec::new(),
            stretched_for_measured: None,
            field_getter: project_dev_amount_field,
        };
        let table = cx.new(|cx| KitTableState::new(delegate, window, cx));

        // 搜索框：变化即过滤（对照 Java setupSearch）
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("输入关键词过滤..."));

        // 文件路径输入框（对照 Java filePathField：只读展示 + 弹性占满行内剩余宽度）
        let file_path_input = cx.new(|cx| InputState::new(window, cx).placeholder("未选择文件"));

        // 直接以字面量作为构造函数返回值（避免 let this 中转）
        Self {
            file_path: "未选择文件".into(),
            file_path_input,
            paste_input: None,
            cached_data: vec![],
            source_status: SourceStatus::Empty,
            source_text: "未加载数据".into(),
            ip_input,
            port_input,
            db_name_input,
            user_input,
            password_input,
            testing: false,
            running: false,
            table_data,
            table,
            search_input,
            status_text: "就绪".into(),
            result_ready: false,
        }
    }
    /// 订阅搜索框变化（构造后由渲染前一次性挂接；对照 Java filteredData 监听）。
    ///
    /// 过滤后重放当前排序（delegate 持有的 sort 状态），并整视图重绘驱动
    /// 表格与状态栏联动。
    pub fn watch_search(&mut self, cx: &mut Context<Self>) {
        let table_data = self.table_data.clone();
        let cols = columns::project_dev_amount_columns();
        let table = self.table.clone();
        cx.subscribe(
            &self.search_input,
            move |_this, input, ev: &gpui_kit::component::input::InputEvent, cx| {
                if matches!(ev, gpui_kit::component::input::InputEvent::Change) {
                    let text = input.read(cx).value().to_string();
                    // 取 delegate 当前排序，保证过滤后不丢排序（发现 2）
                    let sort = table.read(cx).delegate().sort;
                    table_data.update(cx, |state, _| {
                        state.search = text;
                        refresh_visible(state, cols, project_dev_amount_field);
                        apply_sort(state, cols, project_dev_amount_field, sort);
                    });
                    cx.notify();
                }
            },
        )
        .detach();
    }

    /// 底部状态栏文案：搜索词非空（或存在列过滤）时显示「过滤后 N 条」，
    /// 否则显示最近一次运行状态（对照 Java statusLabel 双语义）。
    fn status_line(&self, cx: &Context<Self>) -> String {
        let state = self.table_data.read(cx);
        if !state.search.trim().is_empty() || !state.col_filters.is_empty() {
            format!("过滤后 {} 条", state.visible.len())
        } else {
            self.status_text.clone()
        }
    }

    // ===== 按钮状态机（对照 Java loadDataToMemory / handleRun）=====

    /// 数据加载后预览可用；复制/导出/全屏需有结果才可用。
    ///
    /// 工时统计/个人项目金额/个人结案金额不再门控（点击时运行守卫 + Toast）。
    fn btn_enabled(&self, cx: &Context<Self>) -> Buttons {
        let has_data = !self.cached_data.is_empty();
        let has_result = !self.table_data.read(cx).visible.is_empty() || self.result_ready;
        button_states(has_data, has_result)
    }

    // ===== 事件处理 =====

    /// 选择 Excel 文件（rfd 在后台线程弹原生对话框，结果经 channel 回主线程）。
    fn select_file(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let (tx, rx) = mpsc::channel::<Option<String>>();
        std::thread::spawn(move || {
            // spec 决策：一期仅保证 xlsx，不列出 .xls（选择后必然解析失败）
            let picked = rfd::FileDialog::new()
                .add_filter("Excel", &["xlsx"])
                .pick_file();
            let _ = tx.send(picked.map(|f| f.to_string_lossy().into_owned()));
        });
        let this = cx.weak_entity();
        cx.spawn(async move |_, cx| {
            // 轮询等待后台线程的文件选择结果
            let picked = loop {
                match rx.try_recv() {
                    Ok(v) => break v,
                    Err(mpsc::TryRecvError::Empty) => {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(100))
                            .await;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => break None,
                }
            };
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(path) = picked {
                    this.file_path = PathBuf::from(&path)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.clone());
                    this.sync_file_path_input(window, cx);
                    this.load_data(Some(path), None, window, cx);
                }
            });
        })
        .detach();
    }

    /// 把 `file_path` 同步进路径输入框（单一写入口，防止显示与状态脱节）。
    fn sync_file_path_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.file_path_input
            .update(cx, |s, cx| s.set_value(self.file_path.clone(), window, cx));
    }

    /// 粘贴数据 Dialog（对照 Java handlePasteData：TextArea + OK/取消）。
    ///
    /// 用 `AlertDialog` 而非普通 `Dialog`：普通 Dialog 的 `button_props` 只注册
    /// 回调不渲染按钮，AlertDialog 才会自动生成「确定/取消」footer 按钮。
    /// 文本框实体存入视图字段持久持有：Dialog 的 content builder 会在弹窗层
    /// 每次重绘时重新调用，局部实体在方法返回后即被释放，届时 upgrade 失败。
    fn paste_data(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 弹窗尺寸对照 Java：pane.setPrefSize(父窗口宽高 × 0.8)
        let parent = window.bounds();
        let dlg_w = parent.size.width * 0.8;
        let dlg_h = parent.size.height * 0.8;
        // 每次打开重建文本框，避免残留上次粘贴内容（对照 Java「自动清空旧数据」）；
        // 高度 = 弹窗高 − 标题/提示/footer 占位（经验值 140px），确保文本框占满弹窗主体
        self.paste_input = Some(cx.new(|cx| {
            KitTextareaState::new(window, cx)
                .placeholder("在此处 Ctrl+V 粘贴...")
                .rows(8)
        }));
        let weak_text = self.paste_input.as_ref().unwrap().downgrade();
        let weak_view = cx.weak_entity();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak_text.clone();
            // on_ok 内改用强引用更新主视图（thiz 仅保留给早期闭包，见 on_ok 注释）
            let _ = weak_view.clone();
            alert
                .title("粘贴 Excel 数据")
                // 对照 Java setHeaderText 提示行
                .description("请将 Excel 中的数据复制并粘贴到下方 (自动清空旧数据)")
                .confirm()
                .ok_text("确定")
                .cancel_text("取消")
                // 文本框高度需在编译期定长：改用内容填充法，弹窗高度由文本框撑起。
                // 先设定弹窗宽度（80%），再让文本框以固定行距撑出 ≈80% 高度
                .width(dlg_w)
                .on_ok({
                    let weak_text = weak_text.clone();
                    // 强引用主视图：on_ok 在窗口更新栈内执行，WeakEntity::update_in
                    // 走 with_window 会因窗口已被 take 出 map 而静默失败（预览按钮
                    // 不启用的根因）；强引用 + update 直接走实体更新无此限制
                    let view = weak_view.upgrade();
                    move |_, window, cx| {
                        // 确定：读出文本；空文本提示且不关闭弹窗，非空才走加载数据流程
                        let text = weak_text
                            .upgrade()
                            .map(|t| t.read(cx).value().to_string())
                            .unwrap_or_default();
                        if text.trim().is_empty() {
                            window.push_notification(
                                Notification::warning("粘贴内容为空，请先 Ctrl+V 粘贴数据"),
                                cx,
                            );
                            // 返回 false 阻止弹窗关闭，留在粘贴界面
                            return false;
                        }
                        if let Some(view) = view.clone() {
                            view.update(cx, |this, cx| {
                                this.load_data(None, Some(text), window, cx);
                            });
                        }
                        true
                    }
                })
                .content(move |content, _, cx| {
                    // builder 每次重绘都可能调用：实体已被视图持有，此处仅降级不 panic。
                    // 文本框高度 = 弹窗目标高 − 标题/提示/footer 占位（对照 Java 80% 内容区）。
                    // 等宽字体：粘贴数据含 \t 时列对齐显示（对照 Java TextArea 等宽对齐效果）
                    let mono = cx.theme().mono_font_family.clone();
                    let child = weak.upgrade().map(|t| {
                        div()
                            .p_4()
                            .size_full()
                            .font_family(mono)
                            .child(Textarea::new(&t).h((dlg_h - px(140.)).max(px(160.))))
                    });
                    let child = child.unwrap_or_else(|| div().p_4().child("文本框不可用"));
                    content.child(child)
                })
        });
    }

    /// 加载数据到内存（不渲染主表格；对照 Java loadDataToMemory）。
    fn load_data(
        &mut self,
        file: Option<String>,
        paste_text: Option<String>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 粘贴空文本提前返回（对照 Java isBlank 判空）：必须在清空状态之前，
        // 否则已加载数据被清掉且状态卡在「正在解析」（F1）
        if let Some(text) = &paste_text
            && text.trim().is_empty()
        {
            return;
        }
        // 清空状态 + 禁用按钮（对照 Java 状态机）
        self.cached_data.clear();
        self.table_data.update(cx, |state, _| {
            state.rows.clear();
            state.search.clear();
            refresh_visible(
                state,
                columns::project_dev_amount_columns(),
                project_dev_amount_field,
            );
        });
        self.result_ready = false;
        self.source_status = SourceStatus::Parsing;
        self.source_text = "正在解析...".into();

        let result = if let Some(path) = file {
            parse_excel(std::path::Path::new(&path))
        } else if let Some(text) = paste_text {
            // 空文本已在方法顶部拦截，此处必有非空内容
            // 对照 Java：粘贴来源的路径展示「粘贴的数据」
            self.file_path = "粘贴的数据".into();
            self.sync_file_path_input(_window, cx);
            Ok(parse_paste(&text))
        } else {
            Ok(vec![])
        };

        match result {
            Ok(list) => {
                self.source_status = SourceStatus::Loaded;
                self.source_text = format!("已加载 {} 条数据", list.len());
                log_info!("数据加载完成：来源 {}，{} 条", self.file_path, list.len());
                self.cached_data = list;
                // 清空主搜索框（对照 Java txtMainSearch.clear()）
                self.search_input
                    .update(cx, |s, cx| s.set_value("", _window, cx));
            }
            Err(msg) => {
                self.source_status = SourceStatus::Failed;
                self.source_text = "加载失败".into();
                log_info!("数据加载失败：{msg}");
                _window.push_notification(Notification::error(&msg), cx);
            }
        }
        cx.notify();
    }

    /// 预览数据子窗口（默认尺寸与主窗口一致 + 过滤搜索）。
    fn preview_data(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.cached_data.is_empty() {
            return;
        }
        let rows = self.cached_data.clone();

        let _ = open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(default_window_bounds(cx))),
                titlebar: Some(gpui_kit::TitlebarOptions {
                    title: Some(SharedString::from("数据预览")),
                    ..Default::default()
                }),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| super::preview_view::RawPreviewView::new(rows, window, cx)),
        );
    }

    /// 测试数据库连接（异步；对照 Java handleTestConn）。
    fn test_conn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cfg = self.read_db_config(cx);
        // 简单校验（对照 StrUtil.hasBlank）
        if cfg.ip.trim().is_empty() || cfg.port.trim().is_empty() || cfg.db_name.trim().is_empty() {
            window.push_notification(
                Notification::error("配置错误").title("请完善数据库连接信息"),
                cx,
            );
            return;
        }
        self.testing = true;
        let this = cx.weak_entity();
        cx.spawn(async move |_, cx| {
            // tokio 独立 Runtime 驱动连接（spec 既定异步模式）
            // Runtime 创建失败同样走统一错误提示路径
            let started = std::time::Instant::now();
            let result = match tokio::runtime::Runtime::new() {
                Ok(rt) => rt.block_on(async { connect(&cfg).await.map(|_| ()) }),
                Err(e) => Err(format!("创建运行时失败: {e}")),
            };
            let elapsed = elapsed_text(started.elapsed());
            let _ = this.update_in(cx, |this, window, cx| {
                this.testing = false;
                match result {
                    Ok(()) => {
                        log_info!("数据库连接测试成功（{elapsed}）");
                        window.push_notification(Notification::success("数据库连接测试成功"), cx);
                        // 持久化配置（json 不含密码；密码单独入 keyring）。
                        // 连接成功不再翻按钮启用位：三查询按钮常开（用户确认的流程改造）
                        save(&crate::utils::config::AppConfig {
                            db: this.read_db_config(cx),
                        });
                    }
                    Err(msg) => {
                        log_info!("数据库连接测试失败（{elapsed}）：{msg}");
                        window.push_notification(
                            Notification::error(&msg).title("数据库连接测试失败"),
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 从输入框读取当前数据库配置（回填到 AppConfig）。
    fn read_db_config(&self, cx: &Context<Self>) -> DbConfig {
        DbConfig {
            ip: self.ip_input.read(cx).value().to_string(),
            port: self.port_input.read(cx).value().to_string(),
            db_name: self.db_name_input.read(cx).value().to_string(),
            user: self.user_input.read(cx).value().to_string(),
            password: self.password_input.read(cx).value().to_string(),
        }
    }

    /// 运行比对查询（异步；对照 Java handleRun 的 Task<Void> 后台流程）。
    fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cached_data.is_empty() {
            window.push_notification(
                Notification::error("无数据，请先导入/粘贴").title("提示"),
                cx,
            );
            return;
        }
        self.running = true;
        self.status_text = "正在连接数据库查询...".into();

        // 参数语义照抄 Java：日期/排产人空串，项目编码走 codes_in_clause
        let codes: Vec<String> = self
            .cached_data
            .iter()
            .map(|r| r.pm_project_code.clone())
            .collect();
        let amount_map: std::collections::HashMap<String, String> = self
            .cached_data
            .iter()
            .map(|r| (r.pm_project_code.clone(), r.prj_amount.clone()))
            .collect();
        let sql = build_query_sql("", "", &codes_in_clause(&codes), "");
        let cfg = self.read_db_config(cx);

        let this = cx.weak_entity();
        cx.spawn(async move |_, cx| {
            // tokio 独立 Runtime：连接 + 查询 + 金额计算全在后台线程
            let started = std::time::Instant::now();
            let result = match tokio::runtime::Runtime::new() {
                Ok(rt) => rt.block_on(async {
                    // 连接失败 → Err 字符串；查询同理（统一中文错误消息）
                    match connect(&cfg).await {
                        Ok(client) => query_rows(&client, &sql).await,
                        Err(msg) => Err(msg),
                    }
                }),
                Err(e) => Err(format!("创建运行时失败: {e}")),
            }
            .map(|rows| {
                let total = rows.len();
                let list: Vec<ProjectDevAmountData> = rows
                    .into_iter()
                    .map(|dev| {
                        // 个人金额 = 项目金额 × 工时占比（无项目金额时留空，对照 Java prjAmount == null）
                        let prj_amount = amount_map
                            .get(&dev.pm_project_code)
                            .cloned()
                            .unwrap_or_default();
                        let uj_amount = if prj_amount.is_empty() {
                            String::new()
                        } else {
                            calc_uj_amount(&prj_amount, &dev.pm_dev_hours, &dev.pm_prj_hours)
                                .unwrap_or_default()
                        };
                        ProjectDevAmountData {
                            dev,
                            prj_amount,
                            uj_amount,
                        }
                    })
                    .collect();
                (list, total)
            });

            let _ = this.update_in(cx, |this, window, cx| {
                this.running = false;
                match result {
                    Ok((list, total)) => {
                        log_info!(
                            "比对查询完成：{} 行，耗时 {}",
                            total,
                            elapsed_text(started.elapsed())
                        );
                        if total == 0 {
                            this.status_text = "查询到 0 条数据".into();
                        } else {
                            this.status_text = format!("执行完成: {} 条", list.len());
                        }
                        // 填入表格状态并重建可见索引（保持默认开发工时降序由 delegate 排序）
                        let cols = columns::project_dev_amount_columns();
                        this.table_data.update(cx, |state, _| {
                            state.rows = list;
                            refresh_visible(state, cols, project_dev_amount_field);
                        });
                        // 恢复默认排序（开发工时降序）
                        this.table.update(cx, |kit, cx| {
                            let delegate = kit.delegate_mut();
                            delegate.sort = Some((DEV_HOURS_COL, true));
                            delegate.refresh(cx);
                        });
                        this.result_ready = true;
                    }
                    Err(msg) => {
                        this.status_text = "运行出错".into();
                        log_info!("比对查询失败：{msg}");
                        window.push_notification(Notification::error(&msg).title("运行失败"), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 打开工时统计窗口（对照 Java btnWorkHourCount → loadSceneMaxWindow）。
    ///
    /// 常开（用户确认的流程改造）：数据库配置随窗口传入，连接失败由窗口内
    /// Toast 反馈（排产人加载失败不阻塞），不再前置要求测试连接成功。
    fn open_work_hour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cfg = self.read_db_config(cx);
        // 打开失败不再吞错（挂账修复）：Toast 反馈错误
        if let Err(e) = open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(default_window_bounds(cx))),
                titlebar: Some(gpui_kit::TitlebarOptions {
                    title: Some(SharedString::from("工时统计")),
                    ..Default::default()
                }),
                ..Default::default()
            },
            cx,
            |window, cx| {
                // 构建后挂接搜索订阅（与主视图同模式）
                cx.new(|cx| {
                    let mut view = super::work_hour_count::WorkHourCount::new(cfg, window, cx);
                    view.watch_search(cx);
                    view
                })
            },
        ) {
            window.push_notification(
                Notification::error(format!("打开工时统计窗口失败: {e:?}")).title("错误"),
                cx,
            );
        }
    }

    /// 复制结果 TSV 到剪贴板（对照 Java JfxUtils.copyTableContent）。
    fn copy_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cols = columns::project_dev_amount_columns();
        let headers: Vec<&str> = cols.iter().map(|c| c.name).collect();
        let getter = project_dev_amount_field as fn(&ProjectDevAmountData, usize) -> &str;
        let rows: Vec<Vec<String>> = {
            let state = self.table_data.read(cx);
            state
                .visible
                .iter()
                .map(|&ix| {
                    (0..cols.len())
                        .map(|c| getter(&state.rows[ix], c).to_string())
                        .collect()
                })
                .collect()
        };
        let tsv = rows_to_tsv(&headers, &rows);
        cx.write_to_clipboard(ClipboardItem::new_string(tsv));
        log_info!("复制完成：{} 行", rows.len());
        window.push_notification(Notification::success("已复制到剪贴板"), cx);
    }

    /// 导出结果为 GB2312 CSV（对照 Java JfxUtils.exportTableContent）。
    fn export_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cols = columns::project_dev_amount_columns();
        let headers: Vec<&str> = cols.iter().map(|c| c.name).collect();
        let getter = project_dev_amount_field as fn(&ProjectDevAmountData, usize) -> &str;
        let rows: Vec<Vec<String>> = {
            let state = self.table_data.read(cx);
            state
                .visible
                .iter()
                .map(|&ix| {
                    (0..cols.len())
                        .map(|c| getter(&state.rows[ix], c).to_string())
                        .collect()
                })
                .collect()
        };
        let bytes = match rows_to_csv(&headers, &rows) {
            Ok(b) => b,
            Err(msg) => {
                window.push_notification(Notification::error(&msg), cx);
                return;
            }
        };
        // 行数先取出：rows 随 bytes 移进异步闭包，导出完成日志需要行数
        let row_count = rows.len();
        // rfd 保存对话框在后台线程，路径回传后写文件
        let (tx, rx) = mpsc::channel::<Option<String>>();
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .set_file_name("导出结果.csv")
                .save_file();
            let _ = tx.send(picked.map(|f| f.to_string_lossy().into_owned()));
        });
        let this = cx.weak_entity();
        cx.spawn(async move |_, cx| {
            let picked = loop {
                match rx.try_recv() {
                    Ok(v) => break v,
                    Err(mpsc::TryRecvError::Empty) => {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(100))
                            .await;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => break None,
                }
            };
            let _ = this.update_in(cx, move |_, window, cx| {
                if let Some(path) = picked {
                    match std::fs::write(&path, &bytes) {
                        Ok(()) => {
                            log_info!("导出完成：{path}（{row_count} 行）");
                            window.push_notification(
                                Notification::success(format!("已导出到 {path}")),
                                cx,
                            );
                        }
                        Err(e) => {
                            log_info!("导出失败（写入文件）：{e}");
                            window.push_notification(
                                Notification::error(format!("写入文件失败: {e}")).title("导出失败"),
                                cx,
                            );
                        }
                    }
                }
            });
        })
        .detach();
    }

    /// 打开全屏查看窗口（对照 Java btnFullscreen → loadSceneMaxWindow：共享数据 + 最大化）。
    ///
    /// 与主表共享同一数据实体：主视图后续运行/清空时窗口自动同步。
    fn open_fullscreen(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.table_data.read(cx).rows.is_empty() {
            return;
        }
        let shared = self.table_data.clone();
        let _ = open_window(
            WindowOptions {
                // 最大化窗口（对照 Java Stage.setMaximized(true)）
                window_bounds: Some(WindowBounds::Maximized(gpui_kit::Bounds {
                    origin: Default::default(),
                    size: size(px(1200.), px(800.)),
                })),
                titlebar: Some(gpui_kit::TitlebarOptions {
                    // 标题不带条数：条数统一在底部状态栏右侧显示
                    title: Some(SharedString::from("全屏数据查看")),
                    ..Default::default()
                }),
                ..Default::default()
            },
            cx,
            |window, cx| {
                cx.new(|cx| super::fullscreen_view::FullscreenView::new(shared, window, cx))
            },
        );
    }

    /// 个人结案金额子窗口（对照 Java handleUtAmount：聚合 + 金额降序）。
    fn ut_amount(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.table_data.read(cx).rows.clone();
        if rows.is_empty() {
            window.push_notification(Notification::warning("当前没有数据，请先运行比对"), cx);
            return;
        }
        let finished = aggregate(&rows);
        if finished.is_empty() {
            window.push_notification(Notification::info("没有找到符合条件的数据"), cx);
            return;
        }
        let _ = open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(default_window_bounds(cx))),
                titlebar: Some(gpui_kit::TitlebarOptions {
                    title: Some(SharedString::from("结案项目列表")),
                    ..Default::default()
                }),
                ..Default::default()
            },
            cx,
            |window, cx| {
                cx.new(|cx| super::ut_amount_view::UtAmountView::new(finished, window, cx))
            },
        );
    }
}

/// `ProjectDevAmountData` 的字段取值：0-18 列透传 `dev`，19/20 为项目/个人金额。
fn project_dev_amount_field(row: &ProjectDevAmountData, col_ix: usize) -> &str {
    match col_ix {
        19 => &row.prj_amount,
        20 => &row.uj_amount,
        _ => project_dev_field(&row.dev, col_ix),
    }
}

/// `ProjectDevData` 19 字段顺序取值（与 PROJECT_DEV_COLUMNS 一一对应）。
fn project_dev_field(row: &crate::model::ProjectDevData, col_ix: usize) -> &str {
    match col_ix {
        0 => &row.user_code,
        1 => &row.user_name,
        2 => &row.dev_region,
        3 => &row.dept_code,
        4 => &row.dept_name,
        5 => &row.parent_dept_code,
        6 => &row.parent_dept_name,
        7 => &row.pm_project_code,
        8 => &row.project_name,
        9 => &row.pm_region,
        10 => &row.lead_user_code,
        11 => &row.lead_user_name,
        12 => &row.lead_dev_region,
        13 => &row.lead_dept_code,
        14 => &row.lead_dept_name,
        15 => &row.lead_parent_dept_code,
        16 => &row.lead_parent_dept_name,
        17 => &row.pm_dev_hours,
        _ => &row.pm_prj_hours,
    }
}

/// 按钮启用状态集合（对照 Java 各 handle 方法里的 setDisable 转移）。
///
/// 工时统计/个人项目金额/个人结案金额始终可点（运行时守卫 + Toast 反馈），
/// 复制/导出/全屏需等待「个人项目金额」执行成功后启用。
#[derive(Clone, Copy, PartialEq, Debug)]
struct Buttons {
    preview: bool,
    copy: bool,
    export: bool,
    fullscreen: bool,
}

/// 按钮状态机纯函数：输入数据/结果就绪语义，输出各按钮启用位。
///
/// - `has_data`：已加载数据（选 Excel 或粘贴解析成功）
/// - `has_result`：「个人项目金额」执行成功（主表已填充或标记就绪）
fn button_states(has_data: bool, has_result: bool) -> Buttons {
    Buttons {
        preview: has_data,
        copy: has_result,
        export: has_result,
        fullscreen: has_result,
    }
}

impl Render for ExcelDiffDb {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let btn = self.btn_enabled(cx);
        let source_color = match self.source_status {
            SourceStatus::Empty | SourceStatus::Failed => cx.theme().danger,
            SourceStatus::Parsing => cx.theme().warning,
            SourceStatus::Loaded => cx.theme().success,
        };

        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            // ===== 顶部：紧凑分组（无标题行，行尾仅主题切换）=====
            .child(
                v_flex()
                    .p_3()
                    .gap_2()
                    // 第一行：数据库配置输入 + 测试连接 + 主题切换（行尾唯一的非左侧元素）
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(db_field("IP:", &self.ip_input, px(150.)))
                            .child(db_field("端口:", &self.port_input, px(60.)))
                            .child(db_field("库名:", &self.db_name_input, px(150.)))
                            .child(db_field("用户:", &self.user_input, px(150.)))
                            .child(db_field("密码:", &self.password_input, px(150.)))
                            // 测试连接紧随密码框右侧（用户指定）
                            // 粉红实心底（对照 Java #ec96a2 + 加粗）
                            .child(
                                colored_button(
                                    "btn-test-conn",
                                    JavaButtonColor::TestPink,
                                    true,
                                    cx,
                                )
                                .label("测试")
                                .loading(self.testing)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.test_conn(window, cx)),
                                ),
                            )
                            // 垫片：主题按钮推到行尾
                            .child(div().flex_1())
                            // 深色模式切换入口（F3）：读当前全局主题模式，点击取反
                            .child(
                                Button::new("btn-theme")
                                    .label(
                                        if gpui_kit::component::theme::Theme::global(cx)
                                            .mode
                                            .is_dark()
                                        {
                                            "☀ 浅色"
                                        } else {
                                            "🌙 深色"
                                        },
                                    )
                                    .secondary()
                                    .on_click(cx.listener(|_, _, window, cx| {
                                        let dark = gpui_kit::component::theme::Theme::global(cx)
                                            .mode
                                            .is_dark();
                                        gpui_kit::component::theme::Theme::change(
                                            if dark {
                                                gpui_kit::component::theme::ThemeMode::Light
                                            } else {
                                                gpui_kit::component::theme::ThemeMode::Dark
                                            },
                                            Some(window),
                                            cx,
                                        );
                                        cx.notify();
                                    })),
                            ),
                    )
                    // 第二行：数据来源（左）+ 操作按钮组（左）
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            // 路径输入框（对照 Java filePathField：只读，定宽约半行）
                            .child(
                                div().w(px(380.)).child(
                                    Input::new(&self.file_path_input).small().readonly(true),
                                ),
                            )
                            .child(
                                Button::new("btn-select-file")
                                    .label("选择 Excel")
                                    .secondary()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.select_file(window, cx)
                                    })),
                            )
                            .child(
                                // 蓝色实心底（对照 Java 粘贴数据 #2196F3）
                                colored_button("btn-paste", JavaButtonColor::PasteBlue, false, cx)
                                    .label("粘贴数据")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.paste_data(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("btn-preview")
                                    .label("预览")
                                    .secondary()
                                    .disabled(!btn.preview)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.preview_data(window, cx)
                                    })),
                            )
                            .child(
                                Label::new(SharedString::from(self.source_text.clone()))
                                    .text_color(source_color),
                            ),
                    )
                    // 第三行：搜索（左）+ 操作组（右，竖线分割显示）：
                    // [工时统计] [个人项目金额] [个人结案金额] | [复制 导出 全屏]
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            // ---- 搜索 ----
                            .child(Label::new("🔍 搜索结果:"))
                            .child(
                                div()
                                    .w(px(200.))
                                    .child(Input::new(&self.search_input).small().cleanable(true)),
                            )
                            // 垫片：把操作组推到右端
                            .child(div().flex_1())
                            // ---- 查询组：工时统计 / 个人项目金额 / 个人结案金额 ----
                            // 三按钮常开（用户确认的流程改造）：点击时守卫校验 + Toast 反馈，
                            // 不再依赖测试连接的异步完成状态
                            .child(
                                // 黄绿实心底（对照 Java 工时统计 #83f321 + 加粗）
                                colored_button(
                                    "btn-work-hour",
                                    JavaButtonColor::WorkHourGreen,
                                    true,
                                    cx,
                                )
                                .label("工时统计")
                                .on_click(cx.listener(
                                    |this, _, window, cx| this.open_work_hour(window, cx),
                                )),
                            )
                            .child(
                                // 绿色实心底（对照 Java 个人项目金额 #4CAF50 + 加粗）
                                colored_button("btn-run", JavaButtonColor::AmountGreen, true, cx)
                                    .label("个人项目金额")
                                    .loading(self.running)
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.run(window, cx)),
                                    ),
                            )
                            .child(
                                // 蓝色实心底（对照 Java 个人结案金额 #2196F3）
                                colored_button(
                                    "btn-ut-amount",
                                    JavaButtonColor::PasteBlue,
                                    false,
                                    cx,
                                )
                                .label("个人结案金额")
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.ut_amount(window, cx)),
                                ),
                            )
                            // 分割线：查询组 | 结果操作组（复制/导出/全屏）
                            .child(Separator::vertical().h(px(20.)))
                            .child(
                                Button::new("btn-copy")
                                    .label("复制")
                                    .secondary()
                                    .disabled(!btn.copy)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.copy_result(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("btn-export")
                                    .label("导出")
                                    .secondary()
                                    .disabled(!btn.export)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.export_result(window, cx)
                                    })),
                            )
                            .child(
                                // 灰色实心底（对照 Java 全屏 #aea7a7 + 加粗）
                                colored_button(
                                    "btn-fullscreen",
                                    JavaButtonColor::FullscreenGray,
                                    true,
                                    cx,
                                )
                                .label("全屏")
                                .disabled(!btn.fullscreen)
                                .on_click(cx.listener(
                                    |this, _, window, cx| this.open_fullscreen(window, cx),
                                )),
                            ),
                    ),
            )
            // ===== 中部：主表格（列宽铺满窗口）=====
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(fill_table(&self.table, DataTable::new(&self.table))),
            )
            // ===== 底部：整行状态栏（左状态 / 右条数，对照 Java statusLabel + lblRowCount）=====
            .child(
                h_flex()
                    .px_3()
                    .py_1()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        // 左：状态文案（运行/查询状态流转，不含条数）
                        Label::new(SharedString::from(self.status_line(cx)))
                            .text_color(cx.theme().muted_foreground),
                    )
                    // 垫片：条数推到右端
                    .child(div().flex_1())
                    .child(
                        // 右：可见条数（过滤后实时刷新，对照 Java lblRowCount）
                        Label::new(SharedString::from(format!(
                            "{} 条",
                            self.table_data.read(cx).visible.len()
                        )))
                        .text_color(cx.theme().muted_foreground),
                    ),
            )
            .into_element()
    }
}

/// 数据库配置输入项：标签 + 输入框（统一宽度）。
fn db_field(label: &'static str, input: &Entity<InputState>, width: Pixels) -> impl IntoElement {
    h_flex()
        .gap_1()
        .items_center()
        .child(Label::new(label))
        .child(div().w(width).child(Input::new(input).small()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 全空初始态：只有预览随数据解锁，其余全禁用。
    /// 工时统计/个人项目金额/个人结案金额已无启用位（常开，由点击守卫反馈）。
    #[test]
    fn should_disable_all_but_preview_when_no_data_and_no_result() {
        let b = button_states(false, false);
        assert_eq!(
            b,
            Buttons {
                preview: false,
                copy: false,
                export: false,
                fullscreen: false
            }
        );
    }

    /// 仅加载数据（未运行）：预览亮，复制/导出/全屏仍禁用——
    /// 证明「复制结果等需等待个人项目金额执行完」。
    #[test]
    fn should_enable_only_preview_when_data_loaded_without_result() {
        let b = button_states(true, false);
        assert!(b.preview);
        assert!(!b.copy);
        assert!(!b.export);
        assert!(!b.fullscreen);
    }

    /// 个人项目金额执行成功后：复制/导出/全屏全亮。
    #[test]
    fn should_enable_copy_export_fullscreen_when_run_finished() {
        let b = button_states(false, true);
        assert!(b.copy);
        assert!(b.export);
        assert!(b.fullscreen);
        // 数据被清掉但结果仍在（run 后清源）：预览随数据关闭
        assert!(!b.preview);
    }
}
