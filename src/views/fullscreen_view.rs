//! 全屏查看窗口（对照 Java `FullscreenViewController`）。
//!
//! 与主视图共享同一份主表数据 `Entity<TableState<ProjectDevAmountData>>`：
//! 主视图重新运行/清空数据时，本窗口通过 `cx.observe` 同步行数据并重建
//! 可见索引（数据更新联动，对照 Java 共享同一 ObservableList）。
//! 过滤/排序为本窗口私有（对照 Java 各窗口独立 FilteredList/排序状态）。
//!
//! 自带搜索框 + 复制（TSV）/导出（GB2312 CSV）+ 最大化窗口。

use std::sync::mpsc;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::separator::Separator;
use gpui_kit::component::table::{DataTable, TableState as KitTableState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AppContext as _, ClipboardItem, Context, Entity, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div, px,
};

use crate::log_info;
use crate::model::ProjectDevAmountData;
use crate::model::columns;
use crate::utils::export::{rows_to_csv, rows_to_tsv};
use crate::utils::table_fill::fill_table;
use crate::utils::table_helper::{GenericDelegate, TableState, apply_sort, refresh_visible};

/// 全屏查看视图：共享数据联动 + 私有过滤排序 + 复制/导出。
pub struct FullscreenView {
    /// 本窗口私有表格状态（过滤/排序独立于主视图）
    data: Entity<TableState<ProjectDevAmountData>>,
    /// 通用表格（gpui-kit 状态）
    table: Entity<KitTableState<GenericDelegate<ProjectDevAmountData>>>,
    /// 本窗口搜索框
    search: Entity<InputState>,
}

impl FullscreenView {
    /// 构建全屏视图：拷贝共享数据为初始行并挂接共享实体联动。
    ///
    /// - `shared`：主视图的主表数据实体（主视图运行/清空后自动同步）
    pub fn new(
        shared: Entity<TableState<ProjectDevAmountData>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // 私有状态初始行取共享实体当前快照；with_rows 构造即重建可见索引
        let initial_rows = shared.read(cx).rows.clone();
        let data = cx.new(|_| {
            TableState::with_rows(initial_rows, columns::project_dev_amount_columns(), field)
        });
        // 与主视图一致：默认按开发工时降序（复用主视图列索引常量，M5）
        let delegate = GenericDelegate::<ProjectDevAmountData> {
            cols: columns::project_dev_amount_columns(),
            state: data.clone(),
            sort: Some((super::excel_diff_db::DEV_HOURS_COL, true)),
            width_overrides: None,
            filled_for: None,
            header_min_widths: Vec::new(),
            stretched_for_measured: None,
            field_getter: field,
        };
        let table = cx.new(|cx| KitTableState::new(delegate, window, cx));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("输入关键词过滤..."));

        // 数据联动：共享实体任何更新（主视图运行/清空）→ 同步行数据并重放排序
        {
            let data = data.clone();
            cx.observe(&shared, move |this, shared, cx| {
                let rows = shared.read(cx).rows.clone();
                data.update(cx, |state, _| state.rows = rows);
                this.table
                    .update(cx, |kit, cx| kit.delegate_mut().refresh(cx));
                cx.notify();
            })
            .detach();
        }

        let this = Self {
            data,
            table,
            search,
        };

        // 搜索框变化即过滤（对照 Java setupSearch；过滤后重放当前排序）
        let data = this.data.clone();
        let cols = columns::project_dev_amount_columns();
        let table = this.table.clone();
        cx.subscribe(&this.search, move |_this, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let text = input.read(cx).value().to_string();
                // 取 delegate 当前排序，保证过滤后不丢排序
                let sort = table.read(cx).delegate().sort;
                data.update(cx, |state, _| {
                    state.search = text;
                    refresh_visible(state, cols, field);
                    apply_sort(state, cols, field, sort);
                });
                cx.notify();
            }
        })
        .detach();

        this
    }

    /// 汇出当前可见行为字符串矩阵（列序与列定义一致）。
    fn visible_rows(&self, cx: &Context<Self>) -> Vec<Vec<String>> {
        let cols = columns::project_dev_amount_columns();
        let state = self.data.read(cx);
        state
            .visible
            .iter()
            .map(|&ix| {
                (0..cols.len())
                    .map(|c| field(&state.rows[ix], c).to_string())
                    .collect()
            })
            .collect()
    }

    /// 复制可见结果 TSV 到剪贴板（对照 Java JfxUtils.copyTableContent）。
    fn copy_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let headers: Vec<&str> = columns::project_dev_amount_columns()
            .iter()
            .map(|c| c.name)
            .collect();
        let rows = self.visible_rows(cx);
        let tsv = rows_to_tsv(&headers, &rows);
        cx.write_to_clipboard(ClipboardItem::new_string(tsv));
        log_info!("全屏查看复制完成：{} 行", rows.len());
        window.push_notification(Notification::success("已复制到剪贴板"), cx);
    }

    /// 导出可见结果为 GB2312 CSV（对照 Java JfxUtils.exportTableContent）。
    fn export_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let headers: Vec<&str> = columns::project_dev_amount_columns()
            .iter()
            .map(|c| c.name)
            .collect();
        let rows = self.visible_rows(cx);
        let bytes = match rows_to_csv(&headers, &rows) {
            Ok(b) => b,
            Err(msg) => {
                window.push_notification(Notification::error(&msg), cx);
                return;
            }
        };
        // 行数先取出：rows 数据已被 CSV 序列化消耗，导出完成日志需要行数
        let row_count = rows.len();
        // rfd 保存对话框在后台线程，路径回传后写文件（与主视图同模式）
        let (tx, rx) = mpsc::channel::<Option<String>>();
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .set_file_name("全屏查看.csv")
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
                            log_info!("全屏查看导出完成：{path}（{row_count} 行）");
                            window.push_notification(
                                Notification::success(format!("已导出到 {path}")),
                                cx,
                            );
                        }
                        Err(e) => {
                            log_info!("全屏查看导出失败（写入文件）：{e}");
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
}

/// `ProjectDevAmountData` 的字段取值：0-18 列透传 `dev`，19/20 为项目/个人金额
/// （与主视图 `project_dev_amount_field` 一致，此处窗口独立维护一份）。
fn field(row: &ProjectDevAmountData, col_ix: usize) -> &str {
    match col_ix {
        19 => &row.prj_amount,
        20 => &row.uj_amount,
        _ => dev_field(&row.dev, col_ix),
    }
}

/// `ProjectDevData` 19 字段顺序取值（与 PROJECT_DEV_COLUMNS 一一对应）。
fn dev_field(row: &crate::model::ProjectDevData, col_ix: usize) -> &str {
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

impl Render for FullscreenView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                h_flex()
                    .p_2()
                    .gap_2()
                    .items_center()
                    .child(Label::new("🔍 过滤:"))
                    .child(
                        div()
                            .w(px(200.))
                            .child(Input::new(&self.search).small().cleanable(true)),
                    )
                    // 垫片：把结果操作组推到右端
                    .child(div().flex_1())
                    .child(Separator::vertical().h(px(20.)))
                    .child(
                        Button::new("btn-copy").label("复制").secondary().on_click(
                            cx.listener(|this, _, window, cx| this.copy_result(window, cx)),
                        ),
                    )
                    .child(
                        Button::new("btn-export")
                            .label("导出")
                            .secondary()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.export_result(window, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p_2()
                    .child(fill_table(&self.table, DataTable::new(&self.table))),
            )
            // 底部状态栏：左状态 / 右条数（对照 Java statusLabel + countLabel）
            .child(
                h_flex()
                    .px_3()
                    .py_1()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(Label::new("就绪").text_color(cx.theme().muted_foreground))
                    .child(div().flex_1())
                    .child(
                        Label::new(SharedString::from(format!(
                            "{} 条",
                            self.data.read(cx).visible.len()
                        )))
                        .text_color(cx.theme().muted_foreground),
                    ),
            )
    }
}
