//! 数值对齐工具：与 Java `BigDecimal` 逐位一致的舍入、去尾零与比较语义。
//!
//! - 舍入统一用 `round_dp_with_strategy(n, MidpointAwayFromZero)`（对应 Java `HALF_UP`）。
//! - `calc_uj_amount` 沿用 Java 版跳过语义：`prj_amount` 解析失败或
//!   `prj_hours` 为 0/解析失败时返回 `None`。
//! - 期望值全部由本机 Java 25 对照程序验证（记录见任务报告）。

use rust_decimal::prelude::*;
use std::cmp::Ordering;
use std::ops::{Div, Mul};

/// 等价 Java `BigDecimal.stripTrailingZeros().toPlainString()`。
///
/// - `s`：十进制字符串（可含科学计数法，如 `1E+2`）；空串/非法串降级返回原串，
///   不再依赖「输入保证合法」的跨模块契约（db.rs 的 numeric_to_string 失败回退空串）
/// - 返回去除小数尾零后的纯小数字符串（`"0.000"` → `"0"`）
pub fn strip_trailing_zeros(s: &str) -> String {
    // 空串直接透传（Java 语义 null→空白，此处对应空串原样返回）
    if s.trim().is_empty() {
        return s.to_string();
    }
    // 非法十进制串同样透传，消除 panic 路径（发生在 tokio block_on 内无法被上层捕获）
    let Ok(d) = s.parse::<Decimal>() else {
        return s.to_string();
    };
    // Java BigDecimal 的 toPlainString 永不产科学计数法，rust_decimal 的
    // serialize 亦然，但去尾零需手动处理 "0.000" → "0" 的特殊路径。
    if d.is_zero() {
        return "0".to_string();
    }
    let mut out = d.to_string();
    // 仅当含小数点时才可能需要去尾零
    if out.contains('.') {
        while out.ends_with('0') {
            out.pop();
        }
        // 去掉因尾零清空而裸露的小数点（如 "100." → "100"）
        if out.ends_with('.') {
            out.pop();
        }
    }
    out
}

/// 个人结案金额：`uj = prj_amount × (dev_hours / prj_hours 保留 6 位 HALF_UP) 保留 2 位 HALF_UP`。
///
/// - `prj_amount`：项目总金额字符串
/// - `dev_hours`：该人在该项目的工时
/// - `prj_hours`：该项目总工时
/// - 返回 `None` 当 `prj_amount` 解析失败，或 `prj_hours` 为 0/解析失败（跳过语义）
pub fn calc_uj_amount(prj_amount: &str, dev_hours: &str, prj_hours: &str) -> Option<String> {
    let amount: Decimal = prj_amount.trim().parse().ok()?;
    let prj: Decimal = prj_hours.trim().parse().ok()?;
    if prj.is_zero() {
        return None;
    }
    let dev: Decimal = dev_hours.trim().parse().ok()?;
    // 工时占比：除法后立即舍入到 6 位（与 Java divide(scale, HALF_UP) 一致）
    let whp = dev
        .div(prj)
        .round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero);
    // 金额 = 总金额 × 占比，再舍入到 2 位
    let uj = amount
        .mul(whp)
        .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    Some(uj.to_string())
}

/// 数值升序比较器，对应 `JfxUtils.NUMERIC_COMPARATOR`。
///
/// - `a`/`b`：待比较字符串（先 trim）
/// - blank（null/空白）排最前；双方均 blank 相等；
///   双方可解析为数字时按数值比较；否则回退字符串比较
pub fn cmp_numeric_blank_first(a: &str, b: &str) -> Ordering {
    let (ab, bb) = (a.trim(), b.trim());
    if ab.is_empty() && bb.is_empty() {
        return Ordering::Equal;
    }
    // blank 最前
    if ab.is_empty() {
        return Ordering::Less;
    }
    if bb.is_empty() {
        return Ordering::Greater;
    }
    match (ab.parse::<Decimal>(), bb.parse::<Decimal>()) {
        // 双方均为数字时按数值比较（精度最准）
        (Ok(x), Ok(y)) => x.cmp(&y),
        // 任一方解析失败则回退默认字符串比较（与 Java 语义一致）
        _ => ab.cmp(bb),
    }
}

/// 金额降序比较器，对应 `ExcelDiffDbController.handleUtAmount` 排序。
///
/// - `a`/`b`：待比较字符串（先 trim）
/// - blank（null/空白）排最后；双方均 blank 相等；
///   双方可解析为数字时按数值降序；否则回退字符串降序
pub fn cmp_amount_desc_blank_last(a: &str, b: &str) -> Ordering {
    cmp_numeric_blank_first(a, b).reverse()
}

#[cfg(test)]
mod tests {
    use super::*;

    // ===== strip_trailing_zeros：期望值经 Java 25 对照程序验证 =====

    #[test]
    fn should_strip_plain_decimals_when_trailing_zeros_exist() {
        assert_eq!(strip_trailing_zeros("100.00"), "100");
        assert_eq!(strip_trailing_zeros("1.50"), "1.5");
        assert_eq!(strip_trailing_zeros("123"), "123");
    }

    #[test]
    fn should_return_zero_when_input_is_all_zeros() {
        // Java: new BigDecimal("0.000").stripTrailingZeros().toPlainString() == "0"
        assert_eq!(strip_trailing_zeros("0.000"), "0");
    }

    #[test]
    fn should_return_input_as_is_when_blank_or_invalid() {
        // F4：db 层 NULL/类型不符回退空串，此处降级透传而非 panic
        assert_eq!(strip_trailing_zeros(""), "");
        assert_eq!(strip_trailing_zeros("   "), "   ");
        assert_eq!(strip_trailing_zeros("abc"), "abc");
    }

    #[test]
    fn should_expand_scientific_notation_when_input_is_exponent_form() {
        // Java: "1E+2" -> "100"（toPlainString 不产科学计数法）
        assert_eq!(strip_trailing_zeros("1E+2"), "100");
    }

    // ===== calc_uj_amount：期望值经 Java 25 对照程序验证 =====

    #[test]
    fn should_calc_exact_ratio_when_division_is_even() {
        // Java: 10000 * (3/6 -> 0.500000) = 5000.00
        assert_eq!(calc_uj_amount("10000", "3", "6"), Some("5000.00".into()));
    }

    #[test]
    fn should_round_half_up_at_two_dp_when_division_repeats() {
        // Java: 10000 * (1/3 -> 0.333333) = 3333.33
        assert_eq!(calc_uj_amount("10000", "1", "3"), Some("3333.33".into()));
    }

    #[test]
    fn should_return_zero_amount_when_amount_is_tiny() {
        // Java: 0.0001 * 0.333333 -> 0.00
        assert_eq!(calc_uj_amount("0.0001", "1", "3"), Some("0.00".into()));
    }

    #[test]
    fn should_return_none_when_amount_blank_or_invalid() {
        assert_eq!(calc_uj_amount("", "1", "3"), None);
        assert_eq!(calc_uj_amount("abc", "1", "3"), None);
    }

    #[test]
    fn should_return_none_when_prj_hours_zero_or_invalid() {
        assert_eq!(calc_uj_amount("10000", "1", "0"), None);
        assert_eq!(calc_uj_amount("10000", "1", "abc"), None);
    }

    // ===== cmp_numeric_blank_first：对应 NUMERIC_COMPARATOR =====

    #[test]
    fn should_order_blank_first_in_ascending_comparator() {
        assert_eq!(cmp_numeric_blank_first("", "5"), Ordering::Less);
        assert_eq!(cmp_numeric_blank_first("5", ""), Ordering::Greater);
        assert_eq!(cmp_numeric_blank_first("", ""), Ordering::Equal);
    }

    #[test]
    fn should_fall_back_to_string_compare_when_not_numeric() {
        // Java: "abc".compareTo("5") == 44 > 0
        assert_eq!(cmp_numeric_blank_first("abc", "5"), Ordering::Greater);
        assert_eq!(cmp_numeric_blank_first("5", "abc"), Ordering::Less);
    }

    #[test]
    fn should_compare_by_value_not_lexicographic_when_both_numeric() {
        // 字典序陷阱："3" vs "10" 必须按数值 3 < 10
        assert_eq!(cmp_numeric_blank_first("3", "10"), Ordering::Less);
        assert_eq!(cmp_numeric_blank_first("10", "3"), Ordering::Greater);
    }

    // ===== cmp_amount_desc_blank_last：对应 handleUtAmount 排序 =====

    #[test]
    fn should_order_blank_last_in_descending_comparator() {
        assert_eq!(cmp_amount_desc_blank_last("", "5"), Ordering::Greater);
        assert_eq!(cmp_amount_desc_blank_last("5", ""), Ordering::Less);
        assert_eq!(cmp_amount_desc_blank_last("", ""), Ordering::Equal);
    }

    #[test]
    fn should_fall_back_to_desc_string_compare_when_not_numeric() {
        // Java: v2.compareTo(v1)，"5" vs "abc" -> 降序为 abc 在前
        assert_eq!(cmp_amount_desc_blank_last("abc", "5"), Ordering::Less);
        assert_eq!(cmp_amount_desc_blank_last("5", "abc"), Ordering::Greater);
    }

    #[test]
    fn should_compare_desc_by_value_when_both_numeric() {
        assert_eq!(cmp_amount_desc_blank_last("3", "10"), Ordering::Greater);
        assert_eq!(cmp_amount_desc_blank_last("10", "3"), Ordering::Less);
    }
}
