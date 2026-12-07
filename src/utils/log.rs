//! 统一结果日志：带本地时间戳的单行 stderr 输出。
//!
//! 供各视图的关键操作（连接测试/查询/导入/复制/导出）记录结果时间线，
//! 从终端启动时可见（GUI 子系统下 AttachConsole 已挂接父控制台）；
//! 双击启动无控制台时写入静默失败，不影响功能（已实测退出码 0）。
//!
//! 与散落的 `eprintln!` 兜底日志共用本模块的格式，保证日志风格统一。

/// 当前本地时刻的 `[HH:MM:SS.mmm]` 前缀。
///
/// 时间取系统本地时区（jiff `ZonedDateTime::now()`），毫秒三级精度
/// 足以区分连续操作；不输出日期（日志会话均在当天，时间线用途足够）。
pub fn timestamp_prefix() -> String {
    let now = jiff::ZonedDateTime::now();
    format!("[{}]", now.strftime("%H:%M:%S%.3f"))
}

/// 耗时格式化：整毫秒直接显示（`1280ms`），亚毫秒保留 1 位小数（`0.4ms`）。
///
/// 排障时间线只需可读的数量级，不做 `1.28s` 之类的单位换算——
/// 同屏日志单位一致才便于心算差值。
///
/// - `elapsed`：`Instant::now()` 起算的耗时
pub fn elapsed_text(elapsed: std::time::Duration) -> String {
    let ms = elapsed.as_secs_f64() * 1000.;
    if ms >= 1. {
        format!("{}ms", ms.round() as u64)
    } else {
        format!("{ms:.1}ms")
    }
}

/// 记录一条结果日志：`[HH:MM:SS.mmm] <消息>`。
///
/// - `msg`：消息内容（`format!` 风格的格式串与实参）
///
/// 输出走 stderr：与既有失败兜底日志同一通道，且不污染 stdout。
#[macro_export]
macro_rules! log_info {
    ($($arg:tt)*) => {
        eprintln!("{} {}", $crate::utils::log::timestamp_prefix(), format!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 前缀必须是完整的方括号时间戳格式：[HH:MM:SS.mmm]
    #[test]
    fn should_format_timestamp_prefix_in_hms_millis() {
        let ts = timestamp_prefix();
        // 检验结构：[ + 2位:2位:2位.3位 + ]
        let pattern = regex_lite(ts.as_str());
        assert!(pattern, "实际输出: {ts}");
    }

    /// 正则校验辅助（避免引入 regex 依赖，手工逐段断言）
    fn regex_lite(s: &str) -> bool {
        let inner = s.strip_prefix('[').and_then(|r| r.strip_suffix(']'));
        let Some(inner) = inner else { return false };
        let bytes = inner.as_bytes();
        if bytes.len() != 12 {
            return false;
        }
        // HH:MM:SS.mmm —— 冒号与小数点落位固定，其余为数字
        for (i, b) in bytes.iter().enumerate() {
            let expect_digit = matches!(i, 0..=1 | 3..=4 | 6..=7 | 9..=11);
            if expect_digit && !b.is_ascii_digit() {
                return false;
            }
            if !expect_digit && !matches!(b, b':' | b'.') {
                return false;
            }
        }
        true
    }

    /// 小时/分/秒落在合法范围（0-23/0-59/0-59），排除「格式对但值非法」的退化实现
    #[test]
    fn should_keep_fields_in_valid_range() {
        let ts = timestamp_prefix();
        let inner = ts.trim_start_matches('[').trim_end_matches(']');
        let h: u32 = inner[0..2].parse().unwrap();
        let m: u32 = inner[3..5].parse().unwrap();
        let s: u32 = inner[6..8].parse().unwrap();
        assert!(h < 24 && m < 60 && s < 60, "实际输出: {ts}");
    }

    /// 整毫秒：直接显示整数（1.28s → 1280ms）
    #[test]
    fn should_show_integer_ms_when_elapsed_over_one_ms() {
        assert_eq!(
            elapsed_text(std::time::Duration::from_millis(1280)),
            "1280ms"
        );
    }

    /// 亚毫秒：保留 1 位小数（快操作不至于显示 0ms）
    #[test]
    fn should_show_one_decimal_when_sub_millisecond() {
        assert_eq!(elapsed_text(std::time::Duration::from_micros(420)), "0.4ms");
    }

    /// 整毫秒边界：恰好 1ms 走整数分支
    #[test]
    fn should_show_integer_at_one_ms_boundary() {
        assert_eq!(elapsed_text(std::time::Duration::from_millis(1)), "1ms");
    }
}
