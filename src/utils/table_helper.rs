//! 通用表格基建：过滤/排序状态 + gpui-kit `TableDelegate` 通用实现。
//!
//! 供主视图（Excel 比对）、预览、结案金额等窗口复用：
//! - [`TableState`]（本模块自有状态，非 gpui-kit 同名类型）：持有数据行、搜索词、
//!   逐列勾选过滤与过滤+排序后的可见行索引。
//! - [`refresh_visible`]：纯函数，全局搜索（任一字段子串、忽略大小写）∩ 逐列勾选
//!   过滤 → 重建 `visible`，对照 Java `JfxTableFilterUtils.setupSearch` 语义。
//! - [`GenericDelegate`]：实现 gpui-kit `TableDelegate`，表头加筛选图标 + Popover
//!   勾选列表，`perform_sort` 按列定义 `numeric` 选数值/字符串比较器。
//!
//! 设计要点：数据行 `T` 与列定义解耦，字段取值由调用方注入 `field_getter`
//! （`fn(&T, usize) -> &str`），使同一套逻辑服务 4 组模型。

use std::collections::{BTreeSet, HashMap};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::table::{Column, ColumnSort, TableDelegate};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, Context, Entity, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div,
    px,
};

use crate::model::columns::ColDef;
use crate::utils::num::cmp_numeric_blank_first;

/// 表格通用状态：数据、搜索、列过滤与可见行索引。
///
/// 泛型参数 `T` 为数据行类型（如 `ProjectDevAmountData`）。
#[derive(Default)]
pub struct TableState<T> {
    /// 全量数据行（不过滤、不排序的原始顺序）
    pub rows: Vec<T>,
    /// 全局搜索词（任一字段子串匹配，忽略大小写；空串不过滤）
    pub search: String,
    /// 逐列勾选过滤：列索引 → 勾选值集合（集合非空时该列只保留命中值）
    pub col_filters: HashMap<usize, BTreeSet<String>>,
    /// 过滤（搜索 ∩ 列过滤）后的可见行索引（指向 `rows` 的下标）
    pub visible: Vec<usize>,
}

impl<T> TableState<T> {
    /// 用初始数据行构造状态并重建可见索引。
    ///
    /// 供带初始数据的窗口构造时使用：只装 `rows` 不刷新会让 `rows_count`
    /// （读 `visible`）恒为 0，表格渲染空——本构造器杜绝该遗漏。
    ///
    /// - `rows`：初始数据行（原始顺序）
    /// - `cols`：列定义（提供列数量上限）
    /// - `field_getter`：`fn(&T, usize) -> &str`，按列索引取行内字段值
    pub fn with_rows(rows: Vec<T>, cols: &[ColDef], field_getter: fn(&T, usize) -> &str) -> Self {
        // 不用 ..Default::default()：避免给 T 强加 Default 约束
        let mut state = Self {
            rows,
            search: String::new(),
            col_filters: HashMap::new(),
            visible: Vec::new(),
        };
        refresh_visible(&mut state, cols, field_getter);
        state
    }
}

/// 重建可见行索引：全局搜索 ∩ 逐列勾选过滤。
///
/// - `state`：表格状态（`rows`/`search`/`col_filters` 为输入，`visible` 为输出）
/// - `cols`：列定义（提供列数量上限）
/// - `field_getter`：`fn(&T, usize) -> &str`，按列索引取行内字段值
///
/// 语义：搜索词非空时行内任一字段包含该词（忽略大小写）才保留；
/// 某列勾选集合非空时该列值必须命中集合；两个条件取交集；全空时全部可见。
pub fn refresh_visible<T>(
    state: &mut TableState<T>,
    cols: &[ColDef],
    field_getter: fn(&T, usize) -> &str,
) {
    let keyword = state.search.trim().to_lowercase();
    // 无任何过滤条件时短路：全部行可见（含空表 → 空索引）
    if keyword.is_empty() && state.col_filters.is_empty() {
        state.visible = (0..state.rows.len()).collect();
        return;
    }
    state.visible = state
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            // 全局搜索：行内任一字段包含关键词（忽略大小写）
            if !keyword.is_empty() {
                let hit =
                    (0..cols.len()).any(|c| field_getter(row, c).to_lowercase().contains(&keyword));
                if !hit {
                    return false;
                }
            }
            // 逐列勾选：列值必须命中勾选集合（值原样比较，不做大小写归一）
            state
                .col_filters
                .iter()
                .all(|(c, set)| set.is_empty() || set.contains(field_getter(row, *c)))
        })
        .map(|(i, _)| i)
        .collect();
}

/// 对 `visible` 应用给定排序（纯函数，供 delegate.refresh 与勾选回调共用）。
///
/// - `state`：表格状态（就地排序 `visible`）
/// - `cols`：列定义（决定数值/字符串比较器）
/// - `field_getter`：字段取值函数
/// - `sort`：`Some((列索引, 是否降序))`；`None` 保持过滤后的原始顺序
pub fn apply_sort<T>(
    state: &mut TableState<T>,
    cols: &[ColDef],
    field_getter: fn(&T, usize) -> &str,
    sort: Option<(usize, bool)>,
) {
    let Some((col_ix, desc)) = sort else { return };
    let numeric = cols.get(col_ix).is_some_and(|c| c.numeric);
    state.visible.sort_by(|a, b| {
        let (va, vb) = (
            field_getter(&state.rows[*a], col_ix),
            field_getter(&state.rows[*b], col_ix),
        );
        let ord = if numeric {
            cmp_numeric_blank_first(va, vb)
        } else {
            va.cmp(vb)
        };
        if desc { ord.reverse() } else { ord }
    });
}

/// 通用表格 delegate：渲染数据单元格、表头筛选 Popover 与点击排序。
///
/// 持有共享状态实体（`Entity<TableState<T>>`）以便排序/过滤后驱动表格重绘。
pub struct GenericDelegate<T> {
    /// 列定义（表头文案、宽度、排序方式）
    pub cols: &'static [ColDef],
    /// 表格状态实体（数据/搜索/列过滤/可见索引）
    pub state: Entity<TableState<T>>,
    /// 当前排序列索引与方向（`true` 为降序）；由调用方注入初始值实现默认排序
    pub sort: Option<(usize, bool)>,
    /// 字段取值函数：`(行引用, 列索引) -> &str`
    pub field_getter: fn(&T, usize) -> &str,
}

impl<T: 'static> GenericDelegate<T> {
    /// 重建可见索引并应用当前排序（数据/过滤/排序变化后统一入口）。
    ///
    /// 排序比较器由列定义 `numeric` 决定：数值列用空白最前的数值比较器，
    /// 文本列用普通字符串比较；降序取 `reverse`。`sort` 为 `None` 时保持
    /// 过滤后的原始顺序。
    ///
    /// - `cx`：gpui-kit 表格实体的上下文（借用其 `App` 更新共享状态）
    pub fn refresh(&self, cx: &mut Context<gpui_kit::component::table::TableState<Self>>) {
        let cols = self.cols;
        let getter = self.field_getter;
        let sort = self.sort;
        self.state.update(cx, |state, _| {
            refresh_visible(state, cols, getter);
            apply_sort(state, cols, getter, sort);
        });
    }

    /// 表头筛选按钮 + Popover：内容为该列去重值的勾选列表。
    ///
    /// 勾选变化即更新 `col_filters[col_ix]` 并重建可见索引；点「全选」清空该列过滤。
    fn render_filter_popover(&self, col_ix: usize, cx: &App) -> impl IntoElement + use<T> {
        let getter = self.field_getter;
        // 该列去重值（BTreeSet 收集保持显示稳定有序）
        let values: Vec<String> = {
            let s: &TableState<T> = self.state.read(cx);
            let mut set: BTreeSet<String> = BTreeSet::new();
            for row in &s.rows {
                set.insert(getter(row, col_ix).to_string());
            }
            set.into_iter().collect()
        };

        let state_weak = self.state.downgrade();
        let getter = self.field_getter;
        let cols = self.cols;
        let sort = self.sort;

        Popover::new(("col-filter", col_ix))
            .arrow(true)
            .trigger(
                Button::new(("col-filter-btn", col_ix))
                    .icon(Icon::new(IconName::Search))
                    .ghost()
                    .xsmall(),
            )
            .content(move |_, _, cx| {
                let state_weak = state_weak.clone();
                let getter = getter;
                let cols = cols;
                let col_ix = col_ix;
                // 逐值渲染勾选项；点击即增删该列勾选集合并刷新可见索引
                let items: Vec<_> = values
                    .iter()
                    .enumerate()
                    .map(|(vi, value)| {
                        let state_weak = state_weak.clone();
                        // 内容闭包上下文可读共享状态：勾选态取自该列勾选集合
                        let checked = state_weak
                            .upgrade()
                            .map(|s| {
                                s.read_with(cx, move |s: &TableState<T>, _| {
                                    s.col_filters
                                        .get(&col_ix)
                                        .is_some_and(|set| set.contains(value))
                                })
                            })
                            .unwrap_or(false);
                        let value = value.clone();
                        Checkbox::new(("col-filter-item", vi))
                            .label(value.clone())
                            .checked(checked)
                            .on_click({
                                move |on, _, cx| {
                                    // on 为点击后的目标勾选态
                                    if let Some(entity) = state_weak.upgrade() {
                                        entity.update(cx, |s: &mut TableState<T>, cx| {
                                            let set = s.col_filters.entry(col_ix).or_default();
                                            if *on {
                                                set.insert(value.clone());
                                            } else {
                                                set.remove(&value);
                                            }
                                            // 集合清空等同无过滤，移除键保持短路路径
                                            if set.is_empty() {
                                                s.col_filters.remove(&col_ix);
                                            }
                                            // 过滤后重放当前排序（发现 2），并通知本实体
                                            // 使渲染了表格的视图重绘（发现 1）
                                            refresh_visible(s, cols, getter);
                                            apply_sort(s, cols, getter, sort);
                                            cx.notify();
                                        });
                                    }
                                }
                            })
                            .into_any_element()
                    })
                    .collect();
                // 空数据/未加载时显示占位提示，避免弹出空白面板
                if values.is_empty() {
                    return v_flex()
                        .p_2()
                        .w(px(180.))
                        .child(
                            h_flex()
                                .py_1()
                                .text_color(cx.theme().muted_foreground)
                                .child("暂无可筛选的数据"),
                        )
                        .into_any_element();
                }
                // 值多时带滚动条（max_h 300px）
                v_flex()
                    .p_2()
                    .w(px(180.))
                    .max_h(px(300.))
                    .overflow_y_scrollbar()
                    .children(items)
                    .into_any_element()
            })
    }
}

impl<T: 'static> TableDelegate for GenericDelegate<T> {
    fn columns_count(&self, _: &App) -> usize {
        self.cols.len()
    }

    fn rows_count(&self, cx: &App) -> usize {
        // 可见行数（过滤后），非全量行数
        self.state.read(cx).visible.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        let col = &self.cols[col_ix];
        Column::new(col.name, col.name)
            // Java 宽度值是纯文字宽；gpui-kit 表头右侧还渲染排序图标（~14px）+
            // 本实现再加筛选按钮（~26px），不补偿则文字与图标互相遮蔽
            .width(px(col.width + 40.))
            // 点击表头排序（gpui-kit 自带排序图标），所有列可排
            .sortable()
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _window: &mut Window,
        cx: &mut Context<gpui_kit::component::table::TableState<Self>>,
    ) {
        // Default → 未激活，清空排序；Ascending/Descending 记录方向后重排
        self.sort = match sort {
            ColumnSort::Default => None,
            ColumnSort::Ascending => Some((col_ix, false)),
            ColumnSort::Descending => Some((col_ix, true)),
        };
        self.refresh(cx);
    }

    fn render_th(
        &mut self,
        col_ix: usize,
        _window: &mut Window,
        _cx: &mut Context<gpui_kit::component::table::TableState<Self>>,
    ) -> impl IntoElement {
        let name = self.cols[col_ix].name;
        // 表头文案 + 筛选图标（Popover 内为该列所有出现过的值的勾选列表）。
        // 文案 truncate：极窄列（拖小后）文字溢出会遮住筛选按钮
        h_flex()
            .gap_1()
            .min_w_0()
            .child(div().min_w_0().truncate().child(name))
            .child(self.render_filter_popover(col_ix, _cx))
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<gpui_kit::component::table::TableState<Self>>,
    ) -> impl IntoElement {
        let getter = self.field_getter;
        // row_ix 是可见行序号，映射回全量行下标
        let text: SharedString = self
            .state
            .read_with(cx, move |s: &TableState<T>, _| {
                getter(&s.rows[s.visible[row_ix]], col_ix).to_string()
            })
            .into();
        div().child(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试行：两列（编码、名称）
    #[derive(Clone, Debug, Default)]
    struct Row {
        code: String,
        name: String,
    }

    fn getter(row: &Row, col_ix: usize) -> &str {
        match col_ix {
            0 => &row.code,
            _ => &row.name,
        }
    }

    const COLS: [ColDef; 2] = [
        ColDef::new("编码", 100., false),
        ColDef::new("名称", 100., false),
    ];

    fn rows() -> Vec<Row> {
        vec![
            Row {
                code: "A".into(),
                name: "苹果".into(),
            },
            Row {
                code: "B".into(),
                name: "香蕉".into(),
            },
            Row {
                code: "C".into(),
                name: "苹果汁".into(),
            },
        ]
    }

    #[test]
    fn should_show_single_row_when_search_hits_one() {
        let mut state = TableState {
            rows: rows(),
            search: "香蕉".into(),
            ..Default::default()
        };
        refresh_visible(&mut state, &COLS, getter);
        assert_eq!(state.visible, vec![1]);
    }

    #[test]
    fn should_match_any_column_ignore_case_when_search() {
        // 大小写归一：小写关键词命中大写编码
        let mut state = TableState {
            rows: rows(),
            search: "b".into(),
            ..Default::default()
        };
        refresh_visible(&mut state, &COLS, getter);
        assert_eq!(state.visible, vec![1]);
    }

    #[test]
    fn should_intersect_when_search_and_col_filter() {
        // 搜索「苹果」命中 0/2 行；列过滤排除「苹果汁」→ 只剩 0
        let mut state = TableState {
            rows: rows(),
            search: "苹果".into(),
            col_filters: HashMap::from([(1, BTreeSet::from(["苹果".to_string()]))]),
            visible: vec![],
        };
        refresh_visible(&mut state, &COLS, getter);
        assert_eq!(state.visible, vec![0]);
    }

    #[test]
    fn should_exclude_unchecked_values_when_col_filter() {
        // 仅列过滤：勾选集合排除 A → 剩 1/2
        let mut state = TableState {
            rows: rows(),
            search: String::new(),
            col_filters: HashMap::from([(0, BTreeSet::from(["B".to_string(), "C".to_string()]))]),
            visible: vec![],
        };
        refresh_visible(&mut state, &COLS, getter);
        assert_eq!(state.visible, vec![1, 2]);
    }

    #[test]
    fn should_show_all_when_no_filter() {
        // 全空（搜索空 + 无列过滤）→ 全部可见
        let mut state = TableState {
            rows: rows(),
            ..Default::default()
        };
        refresh_visible(&mut state, &COLS, getter);
        assert_eq!(state.visible, vec![0, 1, 2]);
        // 空表 → 空索引
        let mut empty: TableState<Row> = TableState::default();
        refresh_visible(&mut empty, &COLS, getter);
        assert!(empty.visible.is_empty());
    }

    #[test]
    fn should_report_status_text_with_visible_count() {
        // 状态计数文案：过滤后 N 条（对照 Java statusLabel「过滤后 N 条」）
        let mut state = TableState {
            rows: rows(),
            search: "苹果".into(),
            ..Default::default()
        };
        refresh_visible(&mut state, &COLS, getter);
        let text = format!("过滤后 {} 条", state.visible.len());
        assert_eq!(text, "过滤后 2 条");
    }

    #[test]
    fn should_build_visible_indices_when_with_rows() {
        // 空表陷阱回归测试（预览窗口空表根因）：构造即重建可见索引，
        // 只装 rows 不刷新会让表格行数（读 visible）恒为 0
        let state = TableState::with_rows(rows(), &COLS, getter);
        assert_eq!(state.rows.len(), 3);
        assert_eq!(state.visible, vec![0, 1, 2]);
    }

    #[test]
    fn should_build_empty_visible_when_with_rows_empty() {
        // 空数据构造：rows 空则 visible 空（不 panic、不多不少）
        let state: TableState<Row> = TableState::with_rows(vec![], &COLS, getter);
        assert!(state.rows.is_empty());
        assert!(state.visible.is_empty());
    }
}
