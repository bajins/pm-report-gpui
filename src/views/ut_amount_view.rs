//! 个人结案金额窗口（对照 Java `handleUtAmount` 内的临时 Stage +
//! `UserAmountData` 表格）。
//!
//! 数据由主视图调用 `aggregate` 聚合后传入（金额降序已排好）；
//! 本窗口提供二次搜索过滤 + 复制（TSV）/导出（GB2312 CSV）。

use std::sync::mpsc;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::table::{DataTable, TableState as KitTableState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AppContext as _, ClipboardItem, Context, Entity, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div, px,
};

use crate::model::UserAmountData;
use crate::model::columns;
use crate::utils::export::{rows_to_csv, rows_to_tsv};
use crate::utils::table_helper::{GenericDelegate, TableState, refresh_visible};

/// 个人结案金额视图：聚合结果 + 二次过滤 + 复制/导出。
pub struct UtAmountView {
    /// 表格数据状态（过滤/排序）
    data: Entity<TableState<UserAmountData>>,
    /// 通用表格（gpui-kit 状态）
    table: Entity<KitTableState<GenericDelegate<UserAmountData>>>,
    /// 二次过滤搜索框
    search: Entity<InputState>,
}

/// `UserAmountData` 字段取值：与 USER_AMOUNT_COLUMNS 顺序一致。
fn user_amount_field(row: &UserAmountData, col_ix: usize) -> &str {
    match col_ix {
        0 => &row.user_code,
        1 => &row.user_name,
        2 => &row.dev_region,
        3 => &row.dept_code,
        4 => &row.dept_name,
        5 => &row.parent_dept_code,
        6 => &row.parent_dept_name,
        7 => &row.total_prj_qty,
        8 => &row.lead_prj_qty,
        9 => &row.asst_prj_qty,
        _ => &row.amount,
    }
}

impl UtAmountView {
    /// 构建结案金额视图：聚合结果装填 + 搜索过滤订阅。
    ///
    /// - `rows`：主视图 `aggregate` 的聚合结果（已按金额降序）
    pub fn new(rows: Vec<UserAmountData>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let data = cx.new(|_| {
            TableState::with_rows(rows, columns::user_amount_columns(), user_amount_field)
        });
        let delegate = GenericDelegate::<UserAmountData> {
            cols: columns::user_amount_columns(),
            state: data.clone(),
            sort: None,
            field_getter: user_amount_field,
        };
        let table = cx.new(|cx| KitTableState::new(delegate, window, cx));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("在此列表中搜索..."));

        let table_data = data.clone();
        let cols = columns::user_amount_columns();
        cx.subscribe(&search, move |_this, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let text = input.read(cx).value().to_string();
                table_data.update(cx, |state, _| {
                    state.search = text;
                    refresh_visible(state, cols, user_amount_field);
                });
                cx.notify();
            }
        })
        .detach();

        Self {
            data,
            table,
            search,
        }
    }

    /// 状态栏文案（M6 双语义）：有过滤词时「过滤后 N 条」，否则「共 N 条」。
    fn status_line(&self, cx: &Context<Self>) -> String {
        let state = self.data.read(cx);
        if !state.search.trim().is_empty() || !state.col_filters.is_empty() {
            format!("过滤后 {} 条", state.visible.len())
        } else {
            format!("共 {} 条", state.visible.len())
        }
    }

    /// 汇出当前可见行为字符串矩阵（列序与 USER_AMOUNT_COLUMNS 一致）。
    fn visible_rows(&self, cx: &Context<Self>) -> Vec<Vec<String>> {
        let cols = columns::user_amount_columns();
        let state = self.data.read(cx);
        state
            .visible
            .iter()
            .map(|&ix| {
                (0..cols.len())
                    .map(|c| user_amount_field(&state.rows[ix], c).to_string())
                    .collect()
            })
            .collect()
    }

    /// 复制可见结果 TSV 到剪贴板（对照 Java handleCopy）。
    fn copy_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let headers: Vec<&str> = columns::user_amount_columns()
            .iter()
            .map(|c| c.name)
            .collect();
        let tsv = rows_to_tsv(&headers, &self.visible_rows(cx));
        cx.write_to_clipboard(ClipboardItem::new_string(tsv));
        window.push_notification(Notification::success("已复制到剪贴板"), cx);
    }

    /// 导出可见结果为 GB2312 CSV（对照 Java handleExport）。
    fn export_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let headers: Vec<&str> = columns::user_amount_columns()
            .iter()
            .map(|c| c.name)
            .collect();
        let bytes = match rows_to_csv(&headers, &self.visible_rows(cx)) {
            Ok(b) => b,
            Err(msg) => {
                window.push_notification(Notification::error(&msg), cx);
                return;
            }
        };
        // rfd 保存对话框在后台线程，路径回传后写文件（与主视图同模式）
        let (tx, rx) = mpsc::channel::<Option<String>>();
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .set_file_name("个人结案金额.csv")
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
                            window.push_notification(
                                Notification::success(format!("已导出到 {path}")),
                                cx,
                            );
                        }
                        Err(e) => {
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

impl Render for UtAmountView {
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
                    .child(Label::new("🔍 二次过滤:"))
                    .child(
                        div()
                            .w(px(200.))
                            .child(Input::new(&self.search).small().cleanable(true)),
                    )
                    .child(
                        Button::new("btn-copy")
                            .label("复制结果")
                            .secondary()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.copy_result(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("btn-export")
                            .label("导出列表")
                            .secondary()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.export_result(window, cx)),
                            ),
                    )
                    .child(
                        Label::new(SharedString::from(self.status_line(cx)))
                            .text_color(cx.theme().muted_foreground),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p_2()
                    .child(DataTable::new(&self.table)),
            )
    }
}
