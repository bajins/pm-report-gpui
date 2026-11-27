//! TSV 复制与 CSV 导出序列化，对照 Java `JfxUtils.copyTableContent/exportTableContent`。
//!
//! - `rows_to_tsv`：制表符分隔、行尾 `\n`；值内 `\t`/`\n` 替换为空格防破坏格式；
//!   空值（Java null → ""）原样输出空串。
//! - `rows_to_csv`：表头+内容统一转 GB2312 字节；GB2312 外字符（emoji 等）按
//!   Hutool/encoding_rs 默认行为替换为 `?`，不报错。含 `,`/引号/换行的值按 CSV
//!   标准引号包裹、内部 `"` 翻倍转义。

/// 将表头与数据行序列化为 TSV 文本（复制到剪贴板用）。
///
/// - `headers`：表头文本数组
/// - `rows`：每行的单元格字符串（空值传空串，与 Java null→"" 一致）
pub fn rows_to_tsv(headers: &[&str], rows: &[Vec<String>]) -> String {
    let clean = |v: &str| v.replace('\t', " ").replace('\n', " ");
    let mut sb = String::new();
    for row in [headers.iter().map(|h| h.to_string()).collect::<Vec<_>>()]
        .iter()
        .chain(rows.iter())
    {
        for (i, cell) in row.iter().enumerate() {
            sb.push_str(&clean(cell));
            // 行内以制表符分隔，行尾换行（对照 Java 版 i == size-1 ? "\n" : "\t"）
            sb.push(if i + 1 == row.len() { '\n' } else { '\t' });
        }
    }
    sb
}

/// 将表头与数据行序列化为 GB2312 编码的 CSV 字节（导出文件用）。
///
/// - `headers`：表头文本数组
/// - `rows`：每行的单元格字符串
/// - 返回 GB2312 字节流；无法编码的字符静默替换为 `?`（与 Hutool GB2312 行为一致），
///   仅在编码器内部错误（理论上不会发生）时返回中文 `Err`
pub fn rows_to_csv(headers: &[&str], rows: &[Vec<String>]) -> Result<Vec<u8>, String> {
    let escape = |v: &str| {
        // 含分隔符/引号/换行的值需引号包裹，内部引号翻倍（CSV RFC 4180）
        if v.contains(',') || v.contains('"') || v.contains('\n') || v.contains('\r') {
            format!("\"{}\"", v.replace('"', "\"\""))
        } else {
            v.to_string()
        }
    };
    let mut text = String::new();
    for row in [headers.iter().map(|h| h.to_string()).collect::<Vec<_>>()]
        .iter()
        .chain(rows.iter())
    {
        // Hutool CsvWriter 默认行尾为 \r\n
        let line = row.iter().map(|c| escape(c)).collect::<Vec<_>>().join(",");
        text.push_str(&line);
        text.push_str("\r\n");
    }
    // GB2312 是 GBK 的子集，encoding_rs 以 GBK 家族（GBK）暴露；但 WHATWG 规范对
    // unmappable 字符输出数字实体 `&#NNN;`，而 Java GB2312 编码器（Hutool 同源）是
    // 替换为 '?'。逐字符编码精确判定：仅当该字符自身无法编码（单字编码结果含实体
    // 前缀 `&#`）才替换为 '?'——值中字面 `&#123;` 文本因每个字符都合法可编码，
    // 不会走替换分支，从而避免误伤
    let mut out = Vec::with_capacity(text.len() * 2);
    for ch in text.chars() {
        let s = ch.to_string();
        let (b, _, _) = encoding_rs::GBK.encode(s.as_str());
        let b = b.as_ref();
        // ASCII '&' 编码为单字节 '&'，与 '#' 组成实体前缀只可能出现在 unmappable 时
        if b.len() >= 2 && b[0] == b'&' && b[1] == b'#' {
            out.push(b'?');
        } else {
            out.extend_from_slice(b);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // ===== rows_to_tsv =====

    #[test]
    fn should_join_headers_and_rows_with_tabs_and_newlines() {
        let rows = vec![vec!["a".into(), "b".into()], vec!["c".into(), "d".into()]];
        assert_eq!(rows_to_tsv(&["h1", "h2"], &rows), "h1\th2\na\tb\nc\td\n");
    }

    #[test]
    fn should_replace_tab_and_newline_inside_values_with_space() {
        // Java：val.replace("\t"," ").replace("\n"," ") 防破坏 TSV 格式
        let rows = vec![vec!["x\ty\nz".into(), "ok".into()]];
        assert_eq!(rows_to_tsv(&["h"], &rows), "h\nx y z\tok\n");
    }

    #[test]
    fn should_output_empty_string_for_blank_value() {
        // Java null → ""；空值原样输出空串，不输出 "null"
        let rows = vec![vec![String::new(), "v".into()]];
        assert_eq!(rows_to_tsv(&["h1", "h2"], &rows), "h1\th2\n\tv\n");
    }

    // ===== rows_to_csv =====

    #[test]
    fn should_encode_chinese_to_gb2312_bytes() {
        // "用户编码" 的 GB2312 字节（iconv 校验）：d3c3 bba7 b1e0 c2eb
        let rows = vec![vec!["用户编码".into()]];
        let bytes = rows_to_csv(&["表头"], &rows).unwrap();
        // "表头"=b1ed cdb7，"用户编码"=d3c3 bba7 b1e0 c2eb（iconv 校验），每行 \r\n 结尾
        let expected: Vec<u8> = b"\xb1\xed\xcd\xb7"
            .iter()
            .copied()
            .chain(b"\r\n".iter().copied())
            .chain(b"\xd3\xc3\xbb\xa7\xb1\xe0\xc2\xeb".iter().copied())
            .chain(b"\r\n".iter().copied())
            .collect();
        assert_eq!(bytes, expected);
    }

    #[test]
    fn should_replace_emoji_with_question_mark_not_error() {
        // emoji 不在 GB2312 范围：替换为 ?，不 Err 不 panic
        let rows = vec![vec!["😀文本".into()]];
        let bytes = rows_to_csv(&["h"], &rows).unwrap();
        // 解码回文本断言：emoji 被替换为 '?'，中文原样保留，不 Err 不 panic
        let (text, _, _) = encoding_rs::GBK.decode(&bytes);
        assert_eq!(text, "h\r\n?文本\r\n");
    }

    #[test]
    fn should_keep_literal_entity_text_untouched() {
        // 值中字面 "&#123;" 每个字符均可编码，不得被当作 unmappable 实体误替换
        let rows = vec![vec!["&#123;".into()]];
        let bytes = rows_to_csv(&["h"], &rows).unwrap();
        let (text, _, _) = encoding_rs::GBK.decode(&bytes);
        assert_eq!(text, "h\r\n&#123;\r\n");
    }

    #[test]
    fn should_quote_values_containing_comma_or_quote() {
        let rows = vec![vec!["a,b".into(), "say \"hi\"".into()]];
        let bytes = rows_to_csv(&["h"], &rows).unwrap();
        let (text, _, _) = encoding_rs::GBK.decode(&bytes);
        assert_eq!(text, "h\r\n\"a,b\",\"say \"\"hi\"\"\"\r\n");
    }
}
