//! 工具模块：数值对齐（Java `BigDecimal` 逐位 Golden Master）与数据导入解析。
//!
//! - `num`：去尾零、金额计算与双排序比较器，对照 Java `BigDecimal`/`JfxUtils`。
//! - `import`：Excel 文件与粘贴文本解析，对照
//!   `ExcelDiffDbController.loadDataToMemory/getCellVal`。

pub mod db;
pub mod import;
pub mod num;
