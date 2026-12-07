//! 表格列宽铺满（对照 Java `CONSTRAINED_RESIZE_POLICY_ALL_COLUMNS`）。
//!
//! 字段少的窗口（如预览 2 列）不应在右侧留大片空白：固定列宽之和小于
//! 表格实际宽度时，把富余宽度按列宽比例摊给各列；字段多的窗口（如主表
//! 21 列）固定宽之和已超过表格宽度，保持原宽度不压缩，溢出走横向滚动。
//!
//! 列宽基数取「Java 固定宽」与「表头完整显示下限」的较大者：长表头
//! （如「主担上级部门编码」）的列不会因固定宽不够而出现省略号。
//!
//! 时序：`fill_table` 用 `div().on_children_prepainted` 包裹 `DataTable`，
//! 子元素 prepaint 完成即拿到表格 bounds → 计算摊宽 → 更新 delegate →
//! `cx.notify()` 触发下一帧生效。首帧表头尚未测量，测量完成后
//! `header_min_widths` 变化会触发再摊一次，之后进入稳定状态。
//!
//! 用户仍可手动拖拽列宽（gpui-kit resize 直接改 `col_groups`，优先于
//! 本覆盖表——但本函数只在宽度显著变化时重算，拖拽后的宽度不会再被
//! 覆盖，除非窗口宽度变化触发重算）。

use gpui_kit::component::table::TableState as KitTableState;
use gpui_kit::{
    App, Entity, IntoElement, ParentElement as _, Pixels, Styled as _, Window, div, px,
};

use crate::model::columns::ColDef;
use crate::utils::table_helper::GenericDelegate;

/// 列的默认渲染宽：Java `@TableCol` 宽度 + 表头图标补偿（与
/// `GenericDelegate::column` 固定宽分支同式，勿单独改动）。
fn default_width(col: &ColDef) -> f32 {
    col.width + 40.
}

/// 富余才摊开：基数列宽之和小于 `available` 时按比例摊掉富余宽度。
///
/// - `available`：表格内容区总宽（像素）
/// - `cols`：列定义（`width` 为 Java `@TableCol` 宽度值）
/// - `header_min_widths`：各列表头完整显示下限（未测量的列传 `None` 或
///   长度不足，下标越界视为无下限）
///
/// 语义：每列基数 = max(默认宽 `width + 40`, 表头下限)；基数之和 ≥
/// `available`（字段多，溢出滚动）→ 原样返回基数；基数之和 < `available`
/// （字段少，有富余）→ 每列加摊 `富余 × 本列权重/总权重`，末列吸收取整
/// 余数使总和恰等于 `available`。空列/零宽退化场景原样返回基数。
pub fn stretch_widths(
    available: Pixels,
    cols: &[ColDef],
    header_min_widths: &[Pixels],
) -> Vec<Pixels> {
    let avail = f32::from(available);
    let bases: Vec<f32> = cols
        .iter()
        .enumerate()
        .map(|(ix, c)| {
            let min = header_min_widths.get(ix).map_or(0., |p| f32::from(*p));
            default_width(c).max(min)
        })
        .collect();
    let sum: f32 = bases.iter().sum();
    // 无富余（字段多或退化）→ 不压缩、不放大，保持基数
    if cols.is_empty() || avail <= 0. || sum >= avail {
        return bases.into_iter().map(px).collect();
    }
    // 富余按 Java 宽度比例摊给各列（分母用权重和而非列数：窄列少摊宽列多摊）
    let total_weight: f32 = cols.iter().map(|c| c.width).sum();
    let surplus = avail - sum;
    let mut widths: Vec<f32> = if total_weight > 0. {
        cols.iter()
            .zip(&bases)
            .map(|(c, b)| b + surplus * c.width / total_weight)
            .collect()
    } else {
        // 权重全零（理论退化）：均摊富余
        let each = surplus / cols.len() as f32;
        bases.iter().map(|b| b + each).collect()
    };
    // 末列吸收浮点取整余数，保证总和恰等于 available
    let stretched: f32 = widths.iter().sum();
    if avail > stretched {
        let last = widths.len() - 1;
        widths[last] += avail - stretched;
    }
    widths.into_iter().map(px).collect()
}

/// 渲染包裹层：表格首次 paint 后按实测宽度铺满列宽。
///
/// - `table`：gpui-kit 表格实体（delegate 需为 `GenericDelegate<T>`）
/// - `inner`：当前帧的表格元素（`DataTable::new(&table)`）
///
/// 满足以下任一条件才重算并刷新（`refresh` 会重读 delegate 的
/// `column()` 覆盖列宽），避免每帧 notify 造成无限重绘：
/// - 首次计算（尚无 `filled_for`）
/// - 表格宽度显著变化（超过 `TOLERANCE`）
/// - 表头测量完成（`header_min_widths` 条目数变化：首帧渲染时测量写入）
///
/// 用户拖拽列宽后若窗口不变且表头已测量，则不再覆盖。
pub fn fill_table<D: 'static>(
    table: &Entity<KitTableState<GenericDelegate<D>>>,
    inner: impl IntoElement + 'static,
) -> impl IntoElement + 'static {
    let table_outer = table.clone();
    // 宽度显著变化阈值：小于一个设备像素的抖动不重算（防 notify 循环）
    const TOLERANCE: f32 = 1.0;
    div()
        .size_full()
        .on_children_prepainted(move |bounds, _window: &mut Window, cx: &mut App| {
            // 子元素（表格）prepaint 完成即有 bounds；首 child bounds 宽即表格宽
            let Some(first) = bounds.first() else { return };
            let available = first.size.width;
            let (cols, header_min_widths, prev_available, prev_measured) = {
                let delegate = table_outer.read(cx).delegate();
                (
                    delegate.cols,
                    delegate.header_min_widths.clone(),
                    delegate.filled_for,
                    delegate.stretched_for_measured,
                )
            };
            // 表头测量数：已测量的列数（首帧渲染表头时从 0 变为列数）
            let measured = header_min_widths.iter().filter(|w| **w > px(0.)).count();
            // 仅在「首次」或「表格宽度显著变化」或「表头测量完成」时重算；
            // 字段多的表格基数溢出滚动，总宽恒大于实测宽，不能拿覆盖表总和做判据
            let width_changed = prev_available
                .is_none_or(|prev| (f32::from(prev) - f32::from(available)).abs() > TOLERANCE);
            let needs_update = width_changed || prev_measured != Some(measured);
            if needs_update {
                let stretched = stretch_widths(available, cols, &header_min_widths);
                table_outer.update(cx, |kit, cx| {
                    let delegate = kit.delegate_mut();
                    delegate.width_overrides = Some(stretched);
                    delegate.stretched_for_measured = Some(measured);
                    delegate.filled_for = Some(available);
                    // refresh 重读 delegate.column() 更新 col_groups 列宽
                    kit.refresh(cx);
                });
            }
        })
        .child(inner)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cols() -> Vec<ColDef> {
        vec![ColDef::new("A", 100., false), ColDef::new("B", 200., true)]
    }

    /// 未测量表头：下限表为空
    fn no_min() -> Vec<Pixels> {
        vec![]
    }

    /// 富余摊开：默认 140+240=380 < 800，富余 420 按 100:200 摊成
    /// 140+140=280 与 240+280=520（末列吸收余数，总和恰等于 800）
    #[test]
    fn should_distribute_surplus_by_weight_when_sparse() {
        let w = stretch_widths(px(800.), &cols(), &no_min());
        assert_eq!(w.len(), 2);
        let a = f32::from(w[0]);
        let b = f32::from(w[1]);
        assert!((a - 280.).abs() < 1.0, "a={a}");
        assert!((b - 520.).abs() < 1.0, "b={b}");
        assert!((a + b - 800.).abs() < 0.01);
    }

    /// 字段多不压缩：默认 380 ≥ 可用 300 → 保持原宽（溢出走滚动条）
    #[test]
    fn should_keep_default_widths_when_dense() {
        let w = stretch_widths(px(300.), &cols(), &no_min());
        assert_eq!(f32::from(w[0]), 140.);
        assert_eq!(f32::from(w[1]), 240.);
    }

    /// 退化：零宽/空列定义原样返回默认宽
    #[test]
    fn should_fallback_default_when_degenerate() {
        let w = stretch_widths(px(0.), &cols(), &no_min());
        assert_eq!(f32::from(w[0]), 140.);
        assert_eq!(f32::from(w[1]), 240.);
        let empty: Vec<ColDef> = vec![];
        assert!(stretch_widths(px(800.), &empty, &no_min()).is_empty());
    }

    /// 恰好铺满边界：默认和 == 可用宽 → 保持默认宽（无富余可摊）
    #[test]
    fn should_keep_default_when_exactly_full() {
        let w = stretch_widths(px(380.), &cols(), &no_min());
        assert_eq!(f32::from(w[0]), 140.);
        assert_eq!(f32::from(w[1]), 240.);
    }

    /// 表头下限抬高基数：A 下限 200 > 默认 140 → 取 200；
    /// 字段多（基数和 440 ≥ 可用 300）时不压缩，长表头列保持完整宽度
    #[test]
    fn should_raise_base_to_header_min_width() {
        let mins = vec![px(200.), px(0.)];
        let w = stretch_widths(px(300.), &cols(), &mins);
        assert_eq!(f32::from(w[0]), 200.);
        assert_eq!(f32::from(w[1]), 240.);
    }

    /// 表头下限参与富余摊开：基数 200+240=440 < 800，富余 360 按 100:200
    /// 摊成 200+120=320 与 240+240=480（总和恰等于 800）
    #[test]
    fn should_stretch_from_raised_base_when_sparse() {
        let mins = vec![px(200.), px(0.)];
        let w = stretch_widths(px(800.), &cols(), &mins);
        let a = f32::from(w[0]);
        let b = f32::from(w[1]);
        assert!((a - 320.).abs() < 1.0, "a={a}");
        assert!((b - 480.).abs() < 1.0, "b={b}");
        assert!((a + b - 800.).abs() < 0.01);
    }

    /// 下限表长度不足（部分列未测量）：越界列视为无下限，不 panic
    #[test]
    fn should_treat_short_min_table_as_no_min() {
        let mins = vec![px(150.)];
        let w = stretch_widths(px(800.), &cols(), &mins);
        let a = f32::from(w[0]);
        let b = f32::from(w[1]);
        // 基数 150+240=390，富余 410 → A +136.67，B +273.33
        assert!((a - 286.667).abs() < 1.0, "a={a}");
        assert!((b - 513.333).abs() < 1.0, "b={b}");
    }
}
