//! 第二窗口视图：原始数据预览与个人结案金额列表（对照 Java handlePreviewData /
//! handleUtAmount 内的临时 Stage）。两者共用通用表格基建，仅列定义与数据不同。

use gpui_kit::AppContext as _;
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::table::{DataTable, TableState as KitTableState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    Context, Entity, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window,
    div,
};

use crate::model::RawData;
use crate::model::columns;
use crate::utils::table_fill::fill_table;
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
        // with_rows 构造即重建可见索引（只装 rows 表格恒为空表）
        let data = cx.new(|_| TableState::with_rows(rows, columns::raw_data_columns(), raw_field));
        let delegate = GenericDelegate::<RawData> {
            cols: columns::raw_data_columns(),
            state: data.clone(),
            sort: None,
            width_overrides: None,
            filled_for: None,
            header_min_widths: Vec::new(),
            stretched_for_measured: None,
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

        Self {
            data,
            table,
            search,
        }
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
                        div()
                            .w(gpui_kit::px(200.))
                            .child(Input::new(&self.search).small()),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p_2()
                    .child(fill_table(&self.table, DataTable::new(&self.table))),
            )
            // 底部状态栏：左状态 / 右条数（对照 Java lblPreviewStatus + lblPreviewCount）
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
