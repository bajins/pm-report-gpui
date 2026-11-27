//! 数值工具模块：与 Java `BigDecimal` 逐位对齐（Golden Master）。
//!
//! 对照语义来源：
//! - 去尾零：`BigDecimal.stripTrailingZeros().toPlainString()`
//! - 金额计算：`ExcelDiffDbController.handleRun` 中
//!   `whp = devHours.divide(prjHours, 6, HALF_UP)`、
//!   `ujAmount = prjAmount.multiply(whp).setScale(2, HALF_UP).toPlainString()`
//! - 双排序比较器：`JfxUtils.NUMERIC_COMPARATOR` 与 `handleUtAmount` 排序

pub mod num;
