//! 彩色按钮构造（对照 Java FXML 内联样式按钮颜色）。
//!
//! Java 版在 FXML 里给部分按钮写了 `-fx-background-color: <hex>` 内联样式；
//! 本模块把同一组 hex 值收敛为常量，并提供 `colored_button()` 一次性完成
//! 「实心底色 + hover/active 状态色 + 可选加粗」的构造，各视图直接复用。
//!
//! 实现要点（gpui-kit 0.11 `ButtonVariant::Custom` 的渲染规则）：
//! Custom 变体 normal 态背景固定按基色 20% 透明度渲染淡彩底，与 Java 版
//! 实心样式不符；因此构造时外链 `.bg(基色)` 覆盖 normal 态为实心，
//! Custom 变体继续驱动 hover（变亮）/active（变暗）/disabled（15% 淡色）
//! 状态与 loading 行为。
//!
//! 文字色统一用深灰（`#1F2328`）：5 个 Java 底色与白字的实测 WCAG 对比度
//! 仅 1.42~3.12:1，全部低于 3:1；深灰字对比度 5.1~11.1:1，满足 AA 标准。

use gpui_kit::component::Colorize as _;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::{App, ElementId, FontWeight, Hsla, Styled as _};

/// Java `#2196F3`（粘贴数据 / 个人结案金额蓝）
const PASTE_BLUE: Hsla = rgb_to_hsla(0x2196F3);
/// Java `#ec96a2`（测试连接粉红）
const TEST_PINK: Hsla = rgb_to_hsla(0xEC96A2);
/// Java `#83f321`（工时统计黄绿）
const WORK_HOUR_GREEN: Hsla = rgb_to_hsla(0x83F321);
/// Java `#4CAF50`（个人项目金额 / 查询绿）
const AMOUNT_GREEN: Hsla = rgb_to_hsla(0x4CAF50);
/// Java `#aea7a7`（全屏灰）
const FULLSCREEN_GRAY: Hsla = rgb_to_hsla(0xAEA7A7);
/// 深灰文字色（对照白字全部不达标的替代选择）
const DARK_FOREGROUND: Hsla = rgb_to_hsla(0x1F2328);

/// hover 态相对基色的提亮系数（JavaFX 默认 hover 亦为亮度微调）
const HO_LIGHTEN: f32 = 0.12;
/// active 态相对基色的压暗系数
const ACT_DARKEN: f32 = 0.12;

/// 把 RGB hex（0xRRGGBB）转为 `Hsla`。
///
/// `rgb()` 返回 `Rgba` 且非 const fn，本函数手工实现 RGB→HSL 转换
/// 以保证常量上下文可用（`rem_euclid` 非 const，改用条件加法归一）。
const fn rgb_to_hsla(hex: u32) -> Hsla {
    let r = ((hex >> 16) & 0xFF) as f32 / 255.0;
    let g = ((hex >> 8) & 0xFF) as f32 / 255.0;
    let b = (hex & 0xFF) as f32 / 255.0;
    let max = r.max(g.max(b));
    let min = r.min(g.min(b));
    let delta = max - min;
    let l = (max + min) / 2.0;
    let s = if delta == 0.0 {
        0.0
    } else if l < 0.5 {
        delta / (2.0 * l)
    } else {
        delta / (2.0 - 2.0 * l)
    };
    // 色相按最大通道分支计算；red 分支 h 可能为负，加 1 后对 1 取余归一
    let raw_h = if delta == 0.0 {
        0.0
    } else if max == r {
        (g - b) / delta
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    // raw_h 落在 [-1, 6) 区间：负值 +6 归到 [0, 6)，再除 6 得 [0, 1)
    let h = (if raw_h < 0.0 { raw_h + 6.0 } else { raw_h }) / 6.0;
    Hsla { h, s, l, a: 1.0 }
}

/// 预置的 Java 版按钮底色（按视图按钮逐个对应）。
#[derive(Clone, Copy)]
pub enum JavaButtonColor {
    /// 粘贴数据 / 个人结案金额（#2196F3）
    PasteBlue,
    /// 测试连接（#ec96a2）
    TestPink,
    /// 工时统计（#83f321）
    WorkHourGreen,
    /// 个人项目金额 / 查询（#4CAF50）
    AmountGreen,
    /// 全屏（#aea7a7）
    FullscreenGray,
}

impl JavaButtonColor {
    /// 该预置色的基色（normal 态实心底色）。
    const fn base(self) -> Hsla {
        match self {
            Self::PasteBlue => PASTE_BLUE,
            Self::TestPink => TEST_PINK,
            Self::WorkHourGreen => WORK_HOUR_GREEN,
            Self::AmountGreen => AMOUNT_GREEN,
            Self::FullscreenGray => FULLSCREEN_GRAY,
        }
    }

    /// 该预置色的文字色（统一深灰，见模块注释）。
    const fn foreground(self) -> Hsla {
        DARK_FOREGROUND
    }
}

/// 构造一个 Java 版同色按钮：实心底色 + 深灰字 + 状态色，可选拟加粗。
///
/// `bold` 对应 Java FXML 中带 `-fx-font-weight: bold` 的按钮。
/// 返回的 Button 继续链式 `.label()` / `.loading()` / `.disabled()` /
/// `.on_click()`，与项目现有用法一致。
pub fn colored_button(
    id: impl Into<ElementId>,
    color: JavaButtonColor,
    bold: bool,
    cx: &App,
) -> Button {
    let base = color.base();
    let fg = color.foreground();
    // Colorize::lighten/darken 是运行时方法（含 clamp），常量调用不了，
    // 此处在构造时算一次状态色
    let variant = ButtonCustomVariant::new(cx)
        .color(base)
        .foreground(fg)
        .hover(base.lighten(HO_LIGHTEN))
        .active(base.darken(ACT_DARKEN));
    let btn = Button::new(id).custom(variant).bg(base).text_color(fg);
    if bold {
        btn.font_weight(FontWeight::BOLD)
    } else {
        btn
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::rgb;

    /// 常量版 RGB→HSL 必须与库的运行时转换一致（抽 5 个预置色全验）
    #[test]
    fn should_match_runtime_conversion_when_converting_preset_colors() {
        for (hex, expect) in [
            (0x2196F3, rgb(0x2196F3)),
            (0xEC96A2, rgb(0xEC96A2)),
            (0x83F321, rgb(0x83F321)),
            (0x4CAF50, rgb(0x4CAF50)),
            (0xAEA7A7, rgb(0xAEA7A7)),
        ] {
            let expect: Hsla = expect.into();
            assert_eq!(rgb_to_hsla(hex), expect, "hex {hex:#08X}");
        }
    }
}
