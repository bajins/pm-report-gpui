//! 工具模块：数值对齐（Java `BigDecimal` 逐位 Golden Master）与数据导入解析。
//!
//! - `num`：去尾零、金额计算与双排序比较器，对照 Java `BigDecimal`/`JfxUtils`。
//! - `import`：Excel 文件与粘贴文本解析，对照
//!   `ExcelDiffDbController.loadDataToMemory/getCellVal`。
//! - `export`：TSV 复制与 GB2312 CSV 导出序列化，对照
//!   `JfxUtils.copyTableContent/exportTableContent`。
//! - `config`：AppData 配置持久化 + keyring 密码托管。
//! - `log`：结果日志宏（带本地时间戳的 stderr 单行输出）。

pub mod config;
pub mod db;
pub mod export;
pub mod import;
pub mod log;
pub mod num;
pub mod table_fill;
pub mod table_helper;
