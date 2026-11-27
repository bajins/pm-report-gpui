//! 第二窗口视图：原始数据预览与个人结案金额列表（对照 Java handlePreviewData /
//! handleUtAmount 内的临时 Stage）。两者共用通用表格基建，仅列定义与数据不同。

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::table::{DataTable, TableState as KitTableState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::AppContext as _;
use gpui_kit::component::input::InputEvent;
use gpui_kit::{Context, Entity, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div};

use crate::model::columns;
use crate::model::{RawData, UserAmountData};
use crate::utils::table_helper::{GenericDelegate, TableState, refresh_visible};

/// 原始数据预览窗口：搜索框 + RawData 两列表格。
pub struct RawPreviewView {
    /// 表格数据状态（过滤/排序）
    data: Entity<TableState<RawData>>,
    /// 通用表格（gpui-kit 状态）
    table: Entity<KitTableState<GenericDelegate<RawData>>>,
    /// 过滤搜索框
    search: Entity<InputState>,
}

/// `RawData` 字段取值：0=项目编码，1=项目金额。
fn raw_field(row: &RawData, col_ix: usize) -> &str {
    if col_ix == 0 {
        &row.pm_project_code
    } else {
        &row.prj_amount
    }
}

impl RawPreviewView {
    /// 构建预览视图：装填数据 + 订阅搜索框过滤。
    pub fn new(rows: Vec<RawData>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let data = cx.new(|_| TableState {
            rows,
            ..Default::default()
        });
        let delegate = GenericDelegate::<RawData> {
            cols: columns::raw_data_columns(),
            state: data.clone(),
            sort: None,
            field_getter: raw_field,
        };
        let table = cx.new(|cx| KitTableState::new(delegate, window, cx));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("输入关键词..."));

        // 搜索框变化即过滤（对照 Java setupSearch）
        let table_data = data.clone();
        let cols = columns::raw_data_columns();
        cx.subscribe(&search, move |_this, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let text = input.read(cx).value().to_string();
                table_data.update(cx, |state, _| {
                    state.search = text;
                    refresh_visible(state, cols, raw_field);
                });
                cx.notify();
            }
        })
        .detach();

        Self { data, table, search }
    }
}

impl Render for RawPreviewView {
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
                        div().w(gpui_kit::px(200.)).child(Input::new(&self.search).small()),
                    )
                    .child(
                        Label::new(SharedString::from(format!(
                            "过滤后 {} 条",
                            self.data.read(cx).visible.len()
                        )))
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

/// 个人结案金额窗口：搜索框 + UserAmountData 11 列表格（金额列默认降序已由聚合层排好）。
pub struct UserAmountView {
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

impl UserAmountView {
    /// 构建结案金额视图：聚合结果装填 + 搜索过滤订阅。
    pub fn new(rows: Vec<UserAmountData>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let data = cx.new(|_| TableState {
            rows,
            ..Default::default()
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

        Self { data, table, search }
    }
}

impl Render for UserAmountView {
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
                        div().w(gpui_kit::px(200.)).child(Input::new(&self.search).small()),
                    )
                    .child(
                        Label::new(SharedString::from(format!(
                            "过滤后 {} 条",
                            self.data.read(cx).visible.len()
                        )))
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
