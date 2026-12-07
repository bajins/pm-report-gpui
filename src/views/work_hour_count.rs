//! 工时统计窗口（对照 Java `WorkHourCountController` + `work-hour-count.fxml`）。
//!
//! 布局：Range 日期选择（日历点选起止，弹窗内嵌「本月/上月/今年/去年」预设）
//! + 排产人 Popover 多选 + 运行/复制/导出 + 主表格（`ProjectDevData` 19 列）
//! + 底部状态栏。
//!
//! 打开窗口即异步加载排产人（失败 → 空列表 + Toast，不阻塞）；排产人不选 →
//! arrange_users 传空（SQL 保留默认 5 人）。

use std::collections::BTreeSet;
use std::sync::mpsc;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::date_picker::{DatePicker, DatePickerState, DateRangePreset};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::separator::Separator;
use gpui_kit::component::table::{DataTable, TableState as KitTableState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AppContext as _, ClipboardItem, Context, Entity, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div, px,
};

use crate::log_info;
use crate::model::ProjectDevData;
use crate::model::columns;
use crate::service::main_service::{build_query_sql, codes_in_clause};
use crate::utils::db::{DbConfig, connect, query_arrange_users, query_rows};
use crate::utils::export::{rows_to_csv, rows_to_tsv};
use crate::utils::log::elapsed_text;
use crate::utils::table_fill::fill_table;
use crate::utils::table_helper::{GenericDelegate, TableState, apply_sort, refresh_visible};
use crate::views::button_colors::{JavaButtonColor, colored_button};

// ===== 日期预设纯函数（TDD 先行） =====

/// 日期预设种类（对照 Java `setDateRangePreset` 的四个 Preset）
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Preset {
    /// 本月
    ThisMonth,
    /// 上月
    LastMonth,
    /// 今年
    ThisYear,
    /// 去年
    LastYear,
}

/// 简单日期（年/月/日），无外部日期库依赖
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SimpleDate {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

/// 闰年判断
fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// 某年某月天数
fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
    }
}

/// 解析 `YYYY-MM-DD`：格式、位数与日历合法性全过才返回 `Some`。
///
/// - `s`：日期字符串（允许首尾空白）
pub fn parse_ymd(s: &str) -> Option<SimpleDate> {
    let s = s.trim();
    // 按固定格式拆三段：段数非 3 即格式不符
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    // 年 4 位、月/日 2 位（位数即格式约束，非纯数字也过不了 parse）
    if parts[0].len() != 4 || parts[1].len() != 2 || parts[2].len() != 2 {
        return None;
    }
    let y: i32 = parts[0].parse().ok()?;
    let m: u32 = parts[1].parse().ok()?;
    let d: u32 = parts[2].parse().ok()?;
    // 日历合法性：月 1-12，日 1-当月天数
    if !(1..=12).contains(&m) || d < 1 || d > days_in_month(y, m) {
        return None;
    }
    Some(SimpleDate { y, m, d })
}

/// 格式化为 `YYYY-MM-DD`（补零）
fn fmt_ymd(d: SimpleDate) -> String {
    format!("{:04}-{:02}-{:02}", d.y, d.m, d.d)
}

/// 日期预设区间：返回 (起, 止) 的 `YYYY-MM-DD` 字符串。
///
/// 语义对照 Java：本月 = 当月首日至末日；上月 = 当月减一的首末；今年/去年同理。
///
/// - `preset`：预设种类
/// - `today`：基准日期（如用户输入的当前日期）
pub fn preset_range(preset: Preset, today: SimpleDate) -> (String, String) {
    // 目标年/月：先平移到预设对应的基准（今日不必落在该区间内，区间按整月/整年取）
    let (y, m) = match preset {
        Preset::ThisMonth => (today.y, today.m),
        // Java TemporalAdjusters.firstDayOfMonth().minusMonths(1)：年可能回退
        Preset::LastMonth => {
            if today.m == 1 {
                (today.y - 1, 12)
            } else {
                (today.y, today.m - 1)
            }
        }
        Preset::ThisYear => (today.y, today.m),
        Preset::LastYear => (today.y - 1, today.m),
    };
    match preset {
        // 年预设：整年起止，与所在月无关
        Preset::ThisYear | Preset::LastYear => (
            fmt_ymd(SimpleDate { y, m: 1, d: 1 }),
            fmt_ymd(SimpleDate { y, m: 12, d: 31 }),
        ),
        // 月预设：当月首日/末日（Java firstDayOfMonth/lastDayOfMonth 语义）
        _ => (
            fmt_ymd(SimpleDate { y, m, d: 1 }),
            fmt_ymd(SimpleDate {
                y,
                m,
                d: days_in_month(y, m),
            }),
        ),
    }
}

/// 当日日期（UTC，与显示用途足够）：排产默认预设与运行校验的默认值来源。
fn today_utc() -> SimpleDate {
    // 无 chrono 依赖：用 std SystemTime 累计天数换算（1970-01-01 起）
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86400;
    civil_from_days(days as i64)
}

/// 累计天数 → 公历日期（Howard Hinnant 算法，纯整数换算无外部库）。
fn civil_from_days(z: i64) -> SimpleDate {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    let y = if m <= 2 { y + 1 } else { y } as i32;
    SimpleDate { y, m, d }
}

// ===== SimpleDate ↔ jiff::civil::Date 互转（DatePicker 接入层）=====

/// `SimpleDate` → jiff 日历日期（DatePicker `set_date` 入参类型）。
///
/// - `date`：内部简单日期（预设区间产出）；非法输入（日历不存在）返回 `None`
fn to_jiff_date(date: Option<SimpleDate>) -> Option<jiff::civil::Date> {
    // jiff::civil::Date::new 非法参数（如 2 月 30 日）返回 Err；
    // 年份 i32→i16 需 try_into（年份恒在 0-9999 范围，转换失败即非法）
    date.and_then(|SimpleDate { y, m, d }| {
        jiff::civil::Date::new(y.try_into().ok()?, m as i8, d as i8).ok()
    })
}

/// jiff 起止日历日期 → SQL 查询用 `YYYY-MM-DD` 串元组。
///
/// - `start`/`end`：DatePicker `date().start()/end()`；任一为 `None`
///   （区间未选完整）返回两个空串，由调用方拦截
fn jiff_range_to_sql_dates(
    start: Option<jiff::civil::Date>,
    end: Option<jiff::civil::Date>,
) -> (String, String) {
    // Display 输出即 YYYY-MM-DD，与 SQL 入参格式一致
    match (start, end) {
        (Some(s), Some(e)) => (s.to_string(), e.to_string()),
        _ => (String::new(), String::new()),
    }
}

/// 工时统计视图（对照 Java WorkHourCountController）。
pub struct WorkHourCount {
    /// 数据库配置（由主视图测试连接成功后传入，本窗口不再重复输入）
    db_config: DbConfig,
    /// 起止日期区间选择（Range 日历；弹窗内嵌预设，选定即完整闭合）
    date_picker: Entity<DatePickerState>,
    /// 日历弹窗侧栏预设条目（本月/上月/今年/去年；presets 为渲染器属性，
    /// 由此字段持有、render 时传入）
    presets: Vec<DateRangePreset>,
    /// 排产人选项：`code-name` 展示串（对照 Java workerCombo 的 items）
    arrange_users: Vec<String>,
    /// 已勾选的排产人展示串集合（空集 → arrange_users 传空，SQL 保留默认 5 人）
    selected_users: BTreeSet<String>,
    /// 排产人加载中（Popover 触发按钮 loading）
    loading_users: bool,
    /// 运行查询中（按钮 loading + 禁用）
    running: bool,
    /// 主表数据（过滤/排序）
    table_data: Entity<TableState<ProjectDevData>>,
    /// 通用表格（gpui-kit 状态）
    table: Entity<KitTableState<GenericDelegate<ProjectDevData>>>,
    /// 主表搜索框
    search_input: Entity<InputState>,
    /// 是否已有查询结果（决定复制/导出可用）
    has_result: bool,
    /// 底部状态栏文案（对照 statusLabel）
    status_text: String,
}

impl WorkHourCount {
    /// 构建视图：Range 日期选择默认「本月」区间、空表格，并异步加载排产人（失败不阻塞）。
    ///
    /// - `db_config`：主视图已验证的数据库配置
    pub fn new(db_config: DbConfig, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 默认本月（对照 Java datePicker.setValue(thisMonth)）
        let (start, end) = preset_range(Preset::ThisMonth, today_utc());
        let date_picker = cx.new(|cx| {
            let mut state = DatePickerState::range(window, cx)
                .date_format("%Y-%m-%d")
                .first_day_of_week(jiff::civil::Weekday::Monday);
            // 初始值 = 本月区间（set_date 完整设值并同步日历）
            if let (Some(js), Some(je)) = (
                to_jiff_date(parse_ymd(&start)),
                to_jiff_date(parse_ymd(&end)),
            ) {
                state.set_date((js, je), window, cx);
            }
            state
        });
        // 预设条目：preset_range 产 (起,止)，转 jiff 完整区间（渲染时内嵌弹窗侧栏）
        let presets: Vec<DateRangePreset> = PRESET_ITEMS
            .iter()
            .filter_map(|(preset, label)| {
                let (s, e) = preset_range(*preset, today_utc());
                let (js, je) = (to_jiff_date(parse_ymd(&s)), to_jiff_date(parse_ymd(&e)));
                Some(DateRangePreset::range(*label, js?, je?))
            })
            .collect();

        let table_data = cx.new(|_| TableState::<ProjectDevData>::default());
        // delegate 默认按开发工时降序（沿用主视图用户确认的改进项）
        let delegate = GenericDelegate::<ProjectDevData> {
            cols: columns::project_dev_columns(),
            state: table_data.clone(),
            sort: Some((DEV_HOURS_COL, true)),
            width_overrides: None,
            filled_for: None,
            header_min_widths: Vec::new(),
            stretched_for_measured: None,
            field_getter: project_dev_field,
        };
        let table = cx.new(|cx| KitTableState::new(delegate, window, cx));
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("输入关键词过滤..."));

        let mut this = Self {
            db_config,
            date_picker,
            presets,
            arrange_users: vec![],
            selected_users: BTreeSet::new(),
            loading_users: false,
            running: false,
            table_data,
            table,
            search_input,
            has_result: false,
            status_text: "就绪".into(),
        };
        // 打开即异步加载排产人（对照 Java initialize() 的 queryArrangeUser；
        // Java 弹异常对话框，此处按 brief 改进为 Toast + 空列表不阻塞）
        this.load_arrange_users(cx);
        this
    }

    /// 订阅搜索框变化过滤（构造后由渲染前一次性挂接，对照 Java setupSearch）。
    pub fn watch_search(&mut self, cx: &mut Context<Self>) {
        let table_data = self.table_data.clone();
        let cols = columns::project_dev_columns();
        let table = self.table.clone();
        cx.subscribe(
            &self.search_input,
            move |_this, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let text = input.read(cx).value().to_string();
                    // 过滤后重放当前排序，避免过滤丢排序
                    let sort = table.read(cx).delegate().sort;
                    table_data.update(cx, |state, _| {
                        state.search = text;
                        refresh_visible(state, cols, project_dev_field);
                        apply_sort(state, cols, project_dev_field, sort);
                    });
                    cx.notify();
                }
            },
        )
        .detach();
    }

    /// 异步加载排产人（打开窗口即调用；失败 → 空列表 + Toast，不阻塞）。
    fn load_arrange_users(&mut self, cx: &mut Context<Self>) {
        let cfg = self.db_config.clone();
        self.loading_users = true;
        cx.notify();
        let this = cx.weak_entity();
        cx.spawn(async move |_, cx| {
            // tokio 独立 Runtime：连接 + 查询排产人
            let started = std::time::Instant::now();
            let result = match tokio::runtime::Runtime::new() {
                Ok(rt) => rt.block_on(async {
                    match connect(&cfg).await {
                        Ok(client) => query_arrange_users(&client).await,
                        Err(msg) => Err(msg),
                    }
                }),
                Err(e) => Err(format!("创建运行时失败: {e}")),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.loading_users = false;
                match result {
                    Ok(users) => {
                        log_info!(
                            "排产人加载完成：{} 人，耗时 {}",
                            users.len(),
                            elapsed_text(started.elapsed())
                        );
                        // 展示串：`code-name`（对照 Java user_code + "-" + user_name）
                        this.arrange_users =
                            users.into_iter().map(|(c, n)| format!("{c}-{n}")).collect();
                    }
                    Err(msg) => {
                        log_info!("排产人加载失败：{msg}");
                        // 失败：空列表 + Toast（不阻塞窗口，不弹模态框）
                        this.arrange_users.clear();
                        window.push_notification(
                            Notification::error(&msg).title("查询排产人失败"),
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 读取起止日期区间（从 Range 日历读值；未选完整 → None + Toast）。
    fn read_date_range(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(String, String)> {
        let picker = self.date_picker.read(cx);
        let (start, end) = jiff_range_to_sql_dates(picker.date().start(), picker.date().end());
        if start.is_empty() || end.is_empty() {
            window.push_notification(
                Notification::error("请在日历中选择起止日期区间").title("日期范围无效"),
                cx,
            );
            return None;
        }
        Some((start, end))
    }

    /// 运行查询（异步；对照 Java handleRun）。
    fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 日期校验（对照 Java selectedRange 判空）
        let Some((start, end)) = self.read_date_range(window, cx) else {
            return;
        };
        self.running = true;
        self.status_text = "正在连接数据库查询...".into();

        // 排产人不选 → 传空（SQL 保留默认 5 人；项目编码同 Java 传 null）
        let arrange = if self.selected_users.is_empty() {
            String::new()
        } else {
            // 勾选项为 `code-name` 展示串，取 `-` 前编码（对照 Java split("-")[0]）
            let codes: Vec<String> = self
                .selected_users
                .iter()
                .filter_map(|s| s.split('-').next().map(|c| c.to_string()))
                .collect();
            codes_in_clause(&codes)
        };
        let sql = build_query_sql(&start, &end, "", &arrange);
        let cfg = self.db_config.clone();

        let this = cx.weak_entity();
        cx.spawn(async move |_, cx| {
            let started = std::time::Instant::now();
            let result = match tokio::runtime::Runtime::new() {
                Ok(rt) => rt.block_on(async {
                    match connect(&cfg).await {
                        Ok(client) => query_rows(&client, &sql).await,
                        Err(msg) => Err(msg),
                    }
                }),
                Err(e) => Err(format!("创建运行时失败: {e}")),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.running = false;
                match result {
                    Ok(rows) => {
                        log_info!(
                            "工时统计查询完成：{} 行，耗时 {}",
                            rows.len(),
                            elapsed_text(started.elapsed())
                        );
                        this.status_text = format!("查询完成，共 {} 条数据", rows.len());
                        this.has_result = !rows.is_empty();
                        // 填表并保持默认开发工时降序
                        let cols = columns::project_dev_columns();
                        this.table_data.update(cx, |state, _| {
                            state.rows = rows;
                            refresh_visible(state, cols, project_dev_field);
                        });
                        this.table.update(cx, |kit, cx| {
                            let delegate = kit.delegate_mut();
                            delegate.sort = Some((DEV_HOURS_COL, true));
                            delegate.refresh(cx);
                        });
                    }
                    Err(msg) => {
                        // 失败：禁用复制/导出 + Toast（对照 Java 状态机）
                        log_info!("工时统计查询失败：{msg}");
                        this.status_text = "查询失败".into();
                        this.has_result = false;
                        window.push_notification(
                            Notification::error(&msg).title("查询项目详情失败"),
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 复制结果 TSV 到剪贴板（对照 Java handleCopy）。
    fn copy_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let headers: Vec<&str> = columns::project_dev_columns()
            .iter()
            .map(|c| c.name)
            .collect();
        let rows = visible_rows_string(self, cx);
        let tsv = rows_to_tsv(&headers, &rows);
        cx.write_to_clipboard(ClipboardItem::new_string(tsv));
        log_info!("工时统计复制完成：{} 行", rows.len());
        window.push_notification(Notification::success("已复制到剪贴板"), cx);
    }

    /// 导出结果为 GB2312 CSV（对照 Java handleExport）。
    fn export_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let headers: Vec<&str> = columns::project_dev_columns()
            .iter()
            .map(|c| c.name)
            .collect();
        let rows = visible_rows_string(self, cx);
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
                .set_file_name("工时统计.csv")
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
                            log_info!("工时统计导出完成：{path}（{row_count} 行）");
                            window.push_notification(
                                Notification::success(format!("已导出到 {path}")),
                                cx,
                            );
                        }
                        Err(e) => {
                            log_info!("工时统计导出失败（写入文件）：{e}");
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

    /// 排产人多选 Popover：勾选项列表（对照 Java CheckComboBox）。
    fn render_users_popover(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let selected = self.selected_users.clone();
        let values = self.arrange_users.clone();
        // 触发按钮文案：勾选数 / 总数（或加载中）
        let trigger_label = if self.loading_users {
            "排产人(加载中...)".to_string()
        } else {
            format!("排产人({}/{})", selected.len(), values.len())
        };
        let this = cx.weak_entity();
        Popover::new("arrange-users")
            .arrow(true)
            .trigger(Button::new("btn-users").label(trigger_label).secondary())
            .content(move |_, _, _cx| {
                let this = this.clone();
                let selected = selected.clone();
                let items: Vec<_> = values
                    .iter()
                    .enumerate()
                    .map(|(vi, value)| {
                        let this = this.clone();
                        let value = value.clone();
                        let checked = selected.contains(&value);
                        Checkbox::new(("user-item", vi))
                            .label(value.clone())
                            .checked(checked)
                            .on_click(move |on, _, cx| {
                                // on 为点击后的目标勾选态
                                let _ = this.update(cx, |this: &mut Self, cx| {
                                    if *on {
                                        this.selected_users.insert(value.clone());
                                    } else {
                                        this.selected_users.remove(&value);
                                    }
                                    cx.notify();
                                });
                            })
                            .into_any_element()
                    })
                    .collect();
                v_flex()
                    .p_2()
                    .w(px(220.))
                    .max_h(px(300.))
                    .overflow_y_scrollbar()
                    .children(items)
                    .into_any_element()
            })
    }

    /// 底部状态栏文案：有过滤词时「过滤后 N 条」，否则显示运行状态。
    fn status_line(&self, cx: &Context<Self>) -> String {
        let state = self.table_data.read(cx);
        if !state.search.trim().is_empty() || !state.col_filters.is_empty() {
            format!("过滤后 {} 条", state.visible.len())
        } else {
            self.status_text.clone()
        }
    }
}

/// 辅助：导出可见行为字符串矩阵（列序与 PROJECT_DEV_COLUMNS 一致）。
fn visible_rows_string(this: &WorkHourCount, cx: &Context<WorkHourCount>) -> Vec<Vec<String>> {
    let cols = columns::project_dev_columns();
    let state = this.table_data.read(cx);
    state
        .visible
        .iter()
        .map(|&ix| {
            (0..cols.len())
                .map(|c| project_dev_field(&state.rows[ix], c).to_string())
                .collect()
        })
        .collect()
}

/// 开发工时列索引（第 18 列，0 基），默认排序依据
const DEV_HOURS_COL: usize = 17;

/// `ProjectDevData` 19 字段顺序取值（与 PROJECT_DEV_COLUMNS 一一对应）。
fn project_dev_field(row: &ProjectDevData, col_ix: usize) -> &str {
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

impl Render for WorkHourCount {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_result = self.has_result;
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            // ===== 顶部：日期区间 + 排产人 + 操作 =====
            .child(
                v_flex()
                    .p_3()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            // 起止日期区间：Range 日历点选（弹窗内嵌预设侧栏）
                            .child(
                                div().w(px(220.)).child(
                                    DatePicker::new(&self.date_picker)
                                        .small()
                                        .cleanable(true)
                                        .presets(self.presets.clone())
                                        .placeholder("选择起止日期区间"),
                                ),
                            )
                            // 排产人多选 Popover
                            .child(self.render_users_popover(cx))
                            // 运行：绿色实心底（对照 Java 查询 #4CAF50 + 加粗）
                            .child(
                                colored_button("btn-run", JavaButtonColor::AmountGreen, true, cx)
                                    .label("查询")
                                    .loading(self.running)
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.run(window, cx)),
                                    ),
                            )
                            // 垫片 + 分割：复制/导出推到右端
                            .child(div().flex_1())
                            .child(Separator::vertical().h(px(20.)))
                            .child(
                                Button::new("btn-copy")
                                    .label("复制")
                                    .secondary()
                                    .disabled(!has_result)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.copy_result(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("btn-export")
                                    .label("导出")
                                    .secondary()
                                    .disabled(!has_result)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.export_result(window, cx)
                                    })),
                            ),
                    ) // 搜索行
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Label::new("🔍 搜索结果:"))
                            .child(
                                div()
                                    .w(px(200.))
                                    .child(Input::new(&self.search_input).small().cleanable(true)),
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
            // ===== 底部：状态栏（左状态 / 右条数，对照 Java statusLabel + countLabel）=====
            .child(
                h_flex()
                    .px_3()
                    .py_1()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        Label::new(SharedString::from(self.status_line(cx)))
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(div().flex_1())
                    .child(
                        // 右：可见条数（过滤后实时刷新，对照 Java countLabel）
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

/// 日期预设条目：弹窗侧栏按钮（标签, 预设种类）。
///
/// 独立按钮组时代的遗留结构（选中态高亮）已随 Range 日历下线，
/// 预设按钮内嵌进 DatePicker 弹窗侧栏，点选即完整设值并关弹窗。
const PRESET_ITEMS: [(Preset, &str); 4] = [
    (Preset::ThisMonth, "本月"),
    (Preset::LastMonth, "上月"),
    (Preset::ThisYear, "今年"),
    (Preset::LastYear, "去年"),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// 固定基准日期 2026-11-27（非月末/年初，避免边界巧合）
    const T: SimpleDate = SimpleDate {
        y: 2026,
        m: 11,
        d: 27,
    };

    #[test]
    fn should_return_month_first_and_last_when_this_month() {
        let (s, e) = preset_range(Preset::ThisMonth, T);
        assert_eq!(s, "2026-11-01");
        assert_eq!(e, "2026-11-30");
    }

    #[test]
    fn should_return_previous_month_when_last_month() {
        let (s, e) = preset_range(Preset::LastMonth, T);
        assert_eq!(s, "2026-10-01");
        assert_eq!(e, "2026-10-31");
    }

    #[test]
    fn should_return_year_bounds_when_this_year() {
        let (s, e) = preset_range(Preset::ThisYear, T);
        assert_eq!(s, "2026-01-01");
        assert_eq!(e, "2026-12-31");
    }

    #[test]
    fn should_return_year_bounds_when_last_year() {
        let (s, e) = preset_range(Preset::LastYear, T);
        assert_eq!(s, "2025-01-01");
        assert_eq!(e, "2025-12-31");
    }

    #[test]
    fn should_clamp_day_when_last_month_of_short_month() {
        // 3 月末基准减一月：Java minusMonths 钳制到 2 月末
        let base = SimpleDate {
            y: 2026,
            m: 3,
            d: 31,
        };
        let (s, e) = preset_range(Preset::LastMonth, base);
        assert_eq!(s, "2026-02-01");
        assert_eq!(e, "2026-02-28");
    }

    #[test]
    fn should_handle_year_rollover_when_last_month_in_january() {
        let base = SimpleDate {
            y: 2026,
            m: 1,
            d: 15,
        };
        let (s, e) = preset_range(Preset::LastMonth, base);
        assert_eq!(s, "2025-12-01");
        assert_eq!(e, "2025-12-31");
    }

    // ===== 日期串合法性校验 =====

    #[test]
    fn should_parse_valid_iso_date() {
        assert_eq!(
            parse_ymd("2026-11-27"),
            Some(SimpleDate {
                y: 2026,
                m: 11,
                d: 27
            })
        );
        // 首尾空白容忍
        assert_eq!(
            parse_ymd(" 2026-11-27 "),
            Some(SimpleDate {
                y: 2026,
                m: 11,
                d: 27
            })
        );
        // 闰年 2 月 29 合法
        assert_eq!(
            parse_ymd("2024-02-29"),
            Some(SimpleDate {
                y: 2024,
                m: 2,
                d: 29
            })
        );
    }

    // ===== civil_from_days 累计天数换算锚点（1970-01-01 / 2024-02-29）=====

    /// days 值与公历日期的互验锚点（Howard Hinnant 算法回归防护）
    #[test]
    fn should_return_epoch_when_days_zero() {
        assert_eq!(
            civil_from_days(0),
            SimpleDate {
                y: 1970,
                m: 1,
                d: 1
            }
        );
    }

    /// 闰日锚点：2024-02-29 = 自纪元起第 19782 天
    #[test]
    fn should_return_leap_day_when_days_19782() {
        assert_eq!(
            civil_from_days(19782),
            SimpleDate {
                y: 2024,
                m: 2,
                d: 29
            }
        );
    }

    #[test]
    fn should_reject_invalid_date_string() {
        // 平年 2 月 29
        assert_eq!(parse_ymd("2026-02-29"), None);
        // 日超月天数
        assert_eq!(parse_ymd("2026-11-31"), None);
        // 月越界
        assert_eq!(parse_ymd("2026-13-01"), None);
        assert_eq!(parse_ymd("2026-00-10"), None);
        // 格式错误
        assert_eq!(parse_ymd("2026/11/27"), None);
        assert_eq!(parse_ymd("2026-11"), None);
        assert_eq!(parse_ymd("26-11-27"), None);
        assert_eq!(parse_ymd("abcd-ef-gh"), None);
        assert_eq!(parse_ymd(""), None);
    }

    // ===== SimpleDate ↔ jiff::civil::Date 互转（DatePicker 接入层）=====

    #[test]
    fn should_convert_simple_date_to_jiff_when_valid() {
        // 预设区间 → jiff 日历日期：DatePicker set_date 的输入类型
        let (s, e) = preset_range(Preset::ThisMonth, T);
        let js = to_jiff_date(parse_ymd(&s));
        let je = to_jiff_date(parse_ymd(&e));
        assert_eq!(js.map(|d| d.to_string()), Some("2026-11-01".into()));
        assert_eq!(je.map(|d| d.to_string()), Some("2026-11-30".into()));
        // 非法输入（理论不可能）返回 None 而非 panic
        assert_eq!(to_jiff_date(parse_ymd("2026-02-30")), None);
    }

    #[test]
    fn should_convert_jiff_date_to_sql_string_when_sql_dates() {
        // jiff 日历日期 → SQL 用 YYYY-MM-DD 串：run 的查询入参
        let js = to_jiff_date(parse_ymd("2026-11-01")).unwrap();
        let je = to_jiff_date(parse_ymd("2026-11-30")).unwrap();
        let (ss, se) = jiff_range_to_sql_dates(Some(js), Some(je));
        assert_eq!(ss, "2026-11-01");
        assert_eq!(se, "2026-11-30");
        // 未选完整（起止任一 None）→ 空串，由调用方拦截
        let (ss, se) = jiff_range_to_sql_dates(None, Some(je));
        assert_eq!((ss.as_str(), se.as_str()), ("", ""));
    }
}
