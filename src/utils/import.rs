//! Excel 导入与粘贴文本解析，对照 Java `ExcelDiffDbController.loadDataToMemory/getCellVal`。
//!
//! - `parse_excel`：读第一个 sheet，跳过首行表头，取前两列；文件/格式错误返回中文 `Err`。
//! - `parse_paste`：按 `\n` 分行、`\t` 分列，空行跳过，缺第二列补空串。
//!
//! 数字单元格陷阱：calamine 数值返回 `f64`，纯数字编码（如 100）直接格式化会得到
//! `"100.0"`，导致后续 SQL IN 匹配 0 行——`format_number_cell` 专门处理。

use std::path::Path;

use crate::model::RawData;
use calamine::{Data, Range, Reader, Xlsx, open_workbook};

/// 解析 Excel 文件第一个 sheet：跳过首行表头，取前两列生成 `RawData` 列表。
///
/// - `path`：xlsx 文件路径
/// - 返回 `Err(中文用户可读消息)` 当文件不存在或格式无法解析
pub fn parse_excel(path: &Path) -> Result<Vec<RawData>, String> {
    // 先检查存在性，区分"文件不存在"与"格式错误"两种提示
    if !path.is_file() {
        return Err(format!("文件不存在或不可读：{}", path.display()));
    }
    let mut workbook: Xlsx<_> =
        open_workbook(path).map_err(|e| format!("无法解析 Excel 文件：{e}"))?;
    // 取第一个 sheet 的可见单元格区域
    let range: Range<Data> = workbook
        .worksheet_range_at(0)
        .ok_or_else(|| "Excel 文件中没有工作表".to_string())?
        .map_err(|e| format!("读取工作表失败：{e}"))?;
    // 跳过首行表头，逐行取前两列
    Ok(range
        .rows()
        .skip(1)
        .map(|row| RawData {
            pm_project_code: cell_to_string(row.first()),
            prj_amount: cell_to_string(row.get(1)),
        })
        .collect())
}

/// 解析粘贴文本：`\n` 分行、`\t` 分列，空行跳过，缺列补空串。
///
/// 行尾统一去掉 `\r`（Windows 剪贴板为 `\r\n`，残留会污染末列值）。
///
/// - `text`：剪贴板/对话框粘贴的原始文本
pub fn parse_paste(text: &str) -> Vec<RawData> {
    text.split('\n')
        // 去行尾 \r + 空行跳过（对应 Java StrUtil.isBlank）
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut cols = line.split('\t');
            // 列值不 trim：与 Java CollUtil.get 原样取值语义一致
            RawData {
                pm_project_code: cols.next().unwrap_or_default().to_string(),
                prj_amount: cols.next().unwrap_or_default().to_string(),
            }
        })
        .collect()
}

/// 单元格转字符串，对应 Java `getCellVal`（null → ""）。
///
/// - `cell`：`Option<&Data>`，None（空单元格）返回空串
fn cell_to_string(cell: Option<&Data>) -> String {
    match cell {
        None | Some(Data::Empty) => String::new(),
        Some(Data::Float(f)) => format_number_cell(*f),
        Some(Data::Int(i)) => i.to_string(),
        Some(Data::String(s)) => s.clone(),
        // 其余类型（布尔/日期/错误）按其 Display 输出兜底
        Some(other) => other.to_string(),
    }
}

/// 数字单元格格式化：整数去 `.0`，小数避免科学计数法。
///
/// - `f`：单元格数值
/// - `fract() == 0` 且 `|f| < 1e15` → 整数字符串（防止 "100.0" 破坏 SQL IN 匹配）
/// - 其余（小数或超大整数）→ 用十进制展开，绝不产科学计数法
fn format_number_cell(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 1e15 {
        // 安全整数范围内直接截断取整
        return format!("{}", f as i64);
    }
    // 小数：手动展开为十进制，去尾零（避免 "{}" 在极值时输出科学计数法）
    let mut s = format!("{f:.10}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// 用 rust_xlsxwriter 生成临时 xlsx：含表头 + 数字编码单元格 + 文本 + 小数金额
    fn write_temp_xlsx(dir: &std::path::Path) -> PathBuf {
        let path = dir.join("test.xlsx");
        let mut wb = rust_xlsxwriter::Workbook::new();
        let sheet = wb.add_worksheet();
        sheet.write_string(0, 0, "项目编码").unwrap();
        sheet.write_string(0, 1, "项目金额").unwrap();
        // 关键陷阱用例：数字编码 100 不能变成 "100.0"
        sheet.write_number(1, 0, 100.0).unwrap();
        sheet.write_number(1, 1, 1234.56).unwrap();
        sheet.write_string(2, 0, "PRJ-001").unwrap();
        sheet.write_number(2, 1, 10000.0).unwrap();
        wb.save(&path).unwrap();
        path
    }

    #[test]
    fn should_parse_integer_code_without_dot_zero_when_numeric_cell() {
        let dir = std::env::temp_dir().join("pm_report_gpui_import_test_1");
        std::fs::create_dir_all(&dir).unwrap();
        let path = write_temp_xlsx(&dir);
        let data = parse_excel(&path).expect("解析应成功");
        assert_eq!(data.len(), 2);
        // 陷阱钉死：纯数字编码必须是 "100" 而非 "100.0"
        assert_eq!(data[0].pm_project_code, "100");
        assert_eq!(data[0].prj_amount, "1234.56");
        assert_eq!(data[1].pm_project_code, "PRJ-001");
        assert_eq!(data[1].prj_amount, "10000");
    }

    #[test]
    fn should_return_err_when_file_not_found() {
        let result = parse_excel(Path::new("Z:/不存在/无此文件.xlsx"));
        assert!(result.is_err());
        let msg = result.unwrap_err();
        assert!(msg.contains("文件不存在"), "错误消息应为中文可读：{msg}");
    }

    #[test]
    fn should_return_err_when_not_xlsx_format() {
        let dir = std::env::temp_dir().join("pm_report_gpui_import_test_2");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bad.xlsx");
        std::fs::write(&path, b"this is not excel").unwrap();
        let result = parse_excel(&path);
        assert!(result.is_err());
        let msg = result.unwrap_err();
        assert!(
            msg.contains("无法解析") || msg.contains("读取工作表"),
            "错误消息应为中文可读：{msg}"
        );
    }

    #[test]
    fn should_skip_blank_lines_and_fill_missing_col_when_paste() {
        let data = parse_paste("A\t1\n\nB\t2\nC");
        assert_eq!(data.len(), 3);
        assert_eq!(data[0].pm_project_code, "A");
        assert_eq!(data[0].prj_amount, "1");
        assert_eq!(data[1].pm_project_code, "B");
        assert_eq!(data[2].prj_amount, "");
    }

    #[test]
    fn should_keep_decimal_places_when_amount_has_fraction() {
        let data = parse_paste("A\t12.50");
        assert_eq!(data[0].prj_amount, "12.50");
    }

    #[test]
    fn should_strip_trailing_cr_when_paste_crlf_lines() {
        // Windows 剪贴板行尾是 \r\n：split('\n') 后行尾残留 \r，
        // 不去掉会污染末列值（金额变 "1\r"，下游数值解析全部失败）
        let data = parse_paste("A\t1\r\nB\t2\r\n");
        assert_eq!(data.len(), 2);
        assert_eq!(data[0].pm_project_code, "A");
        assert_eq!(data[0].prj_amount, "1");
        assert_eq!(data[1].pm_project_code, "B");
        assert_eq!(data[1].prj_amount, "2");
    }

    #[test]
    fn should_return_empty_when_paste_all_blank() {
        assert!(parse_paste("\n \n\t\n").is_empty());
    }

    #[test]
    fn should_format_large_integer_without_scientific_when_huge_number() {
        // 超过 1e15 的整数不截断为 i64，需保持十进制展开无科学计数法
        let s = format_number_cell(1234567890123456.0);
        assert!(
            !s.contains('e') && !s.contains('E'),
            "不应出现科学计数法：{s}"
        );
        assert!(s.starts_with("1234567890123456"), "十进制展开错误：{s}");
    }

    #[test]
    fn should_format_decimal_without_trailing_zeros() {
        assert_eq!(format_number_cell(12.5), "12.5");
        assert_eq!(format_number_cell(0.1), "0.1");
        assert_eq!(format_number_cell(-3.0), "-3");
    }
}
