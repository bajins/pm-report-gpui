//! 数据库访问层：tokio-postgres 连接与查询，对照 Java `JdbcUtil`/`MainService` 的查询路径。
//!
//! 连接与查询依赖真实 PostgreSQL 实例，无法离线单测（标注：集成层，未覆盖单测）；
//! 仅工时列的「numeric 取值 → 去尾零文本」转换以列类型 + binary 协议字节离线覆盖。

use crate::model::ProjectDevData;
use crate::service::main_service::QUERY_ARRANGE_USER_SQL;
use crate::utils::num::strip_trailing_zeros;
use rust_decimal::Decimal;
use tokio_postgres::{Client, NoTls};

/// 数据库连接配置：用户输入动态构建（对应 Java 版界面输入的 IP/端口/库名/账号/密码）
#[derive(Clone, Debug, Default)]
pub struct DbConfig {
    /// 主机 IP
    pub ip: String,
    /// 端口
    pub port: String,
    /// 库名
    pub db_name: String,
    /// 账号
    pub user: String,
    /// 密码
    pub password: String,
}

/// 建立 PostgreSQL 连接（异步，需运行时驱动；错误统一转用户可读字符串）。
///
/// - `cfg`：连接配置
/// - 返回已就绪的 `Client`；连接失败返回含原因的错误消息
pub async fn connect(cfg: &DbConfig) -> Result<Client, String> {
    let conn_str = format!(
        "host={} port={} dbname={} user={} password={}",
        cfg.ip, cfg.port, cfg.db_name, cfg.user, cfg.password
    );
    let (client, connection) = tokio_postgres::connect(&conn_str, NoTls)
        .await
        .map_err(|e| format!("数据库连接失败: {e}"))?;
    // 连接驱动任务需独立 spawn 持续收发，否则后续查询会挂起
    tokio::spawn(async move {
        if let Err(e) = connection.await {
            eprintln!("数据库连接中断: {e}");
        }
    });
    Ok(client)
}

/// 执行主查询并映射为 `ProjectDevData` 行（19 字段，对照 Java 版 `entity.getStr` 取值）。
///
/// - `client`：已建立的数据库客户端
/// - `sql`：由 `build_query_sql` 构建的完整 SQL（常量 + 占位替换，无参数绑定）
/// - 两个工时字段（PG numeric）按 `Decimal` 取值，再经 `strip_trailing_zeros`
///   对齐 Java `stripTrailingZeros().toPlainString()` 语义
/// - `query_rows` 本体无法单测：依赖真实数据库，标注为集成层；工时列转换见 `numeric_text`
pub async fn query_rows(client: &Client, sql: &str) -> Result<Vec<ProjectDevData>, String> {
    let rows = client
        .query(sql, &[])
        .await
        .map_err(|e| format!("查询执行失败: {e}"))?;
    rows.iter()
        .map(|row| {
            // 列序与 MAIN_SQL 最终 select 一一对应（user_code … pm_prj_hours 共 19 列）
            Ok(ProjectDevData {
                user_code: row.try_get("user_code").unwrap_or_default(),
                user_name: row.try_get("user_name").unwrap_or_default(),
                dev_region: row.try_get("dev_region").unwrap_or_default(),
                dept_code: row.try_get("dept_code").unwrap_or_default(),
                dept_name: row.try_get("dept_name").unwrap_or_default(),
                parent_dept_code: row.try_get("parent_dept_code").unwrap_or_default(),
                parent_dept_name: row.try_get("parent_dept_name").unwrap_or_default(),
                pm_project_code: row.try_get("pm_project_code").unwrap_or_default(),
                project_name: row.try_get("project_name").unwrap_or_default(),
                pm_region: row.try_get("pm_region").unwrap_or_default(),
                lead_user_code: row.try_get("lead_user_code").unwrap_or_default(),
                lead_user_name: row.try_get("lead_user_name").unwrap_or_default(),
                lead_dev_region: row.try_get("lead_dev_region").unwrap_or_default(),
                lead_dept_code: row.try_get("lead_dept_code").unwrap_or_default(),
                lead_dept_name: row.try_get("lead_dept_name").unwrap_or_default(),
                lead_parent_dept_code: row.try_get("lead_parent_dept_code").unwrap_or_default(),
                lead_parent_dept_name: row.try_get("lead_parent_dept_name").unwrap_or_default(),
                // 工时字段：numeric 按 Decimal 取值再去尾零（Java stripTrailingZeros().toPlainString()）；
                // SQL NULL 显示空白；类型不符/不可解码属系统异常，整次查询报错
                pm_dev_hours: numeric_text("pm_dev_hours", row.try_get("pm_dev_hours"))?,
                pm_prj_hours: numeric_text("pm_prj_hours", row.try_get("pm_prj_hours"))?,
            })
        })
        .collect()
}

/// 查询排产人列表（对照 Java `queryArrangeUser`，SQL 用 `QUERY_ARRANGE_USER_SQL` 常量）。
///
/// - `client`：已建立的数据库客户端
/// - 返回 `(user_code, user_name)` 列表；查询失败转用户可读错误消息
/// - 无法单测：依赖真实数据库，标注为集成层
pub async fn query_arrange_users(client: &Client) -> Result<Vec<(String, String)>, String> {
    let rows = client
        .query(QUERY_ARRANGE_USER_SQL, &[])
        .await
        .map_err(|e| format!("查询排产人失败: {e}"))?;
    Ok(rows
        .iter()
        .map(|row| {
            (
                row.try_get::<_, String>(0).unwrap_or_default(),
                row.try_get::<_, String>(1).unwrap_or_default(),
            )
        })
        .collect())
}

/// 工时列取值结果转文本：去除小数尾零（`"100.00"` → `"100"`）。
///
/// 工时列来自 `sum(...)`，PG 类型为 numeric，必须按 `Decimal` 取值：`String`
/// 只接受 text/varchar 等字符类型，对 numeric 列取值必然类型不符。
///
/// - `column`：列名（错误消息定位用）
/// - `value`：取值结果；`Ok(None)` 表示 SQL NULL（业务上允许为空，显示空白，
///   对照 Java 版 getStr 对 null 得 null、前端按空白处理）；`Err` 表示类型不符
///   或数值超出 `Decimal` 范围（NaN 等），属系统异常，整次查询报错而非静默空白。
///   错误类型泛型化为 `Display`（而非 `Error`：后者要求 `Sized`，`Box<dyn Error>`
///   不满足），使 `row.try_get` 的 `tokio_postgres::Error`（线上）与
///   `Decimal::from_sql` 的 `Box<dyn Error>`（测试离线解码）无需互相转换即可共用此函数
fn numeric_text<E: std::fmt::Display>(
    column: &str,
    value: Result<Option<Decimal>, E>,
) -> Result<String, String> {
    value
        .map(|v| {
            // SQL NULL → 空白；有值 → 去尾零
            v.map_or_else(String::new, |v| strip_trailing_zeros(&v.to_string()))
        })
        .map_err(|e| format!("工时列 {column} 取值失败: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_postgres::types::{FromSql, Type};

    /// 按 PG numeric 的 binary 协议编码一个十进制数，供离线解码测试使用。
    ///
    /// 线上格式：`组数 u16 | 首组权值 i16 | 符号 u16 | 标度 u16 | 各组 i16`，
    /// 每组为 base-10000 的 4 位十进制，小数部分须占满整数组（不足 4 位右补零）。
    ///
    /// - `text`：十进制数值文本，如 `"12.50"`
    fn numeric_bytes(text: &str) -> Vec<u8> {
        // 小数位右补零到 4 的倍数，使数位按小数点对齐 base-10000 分组
        let (int_part, frac_part) = text.split_once('.').unwrap_or((text, ""));
        let scale = frac_part.len() as u16;
        let mut frac = frac_part.to_string();
        while frac.len() % 4 != 0 {
            frac.push('0');
        }
        let digits = format!("{int_part}{frac}");
        // 首组权值 = 整数部分的组数 - 1（全为小数时为负）
        let weight = (int_part.len() as i16 + 3) / 4 - 1;
        let groups: Vec<u16> = digits
            .as_bytes()
            .rchunks(4)
            .map(|c| {
                std::str::from_utf8(c)
                    .expect("数位应为 ASCII")
                    .parse()
                    .expect("数位应为纯数字")
            })
            .collect();
        let mut out = Vec::new();
        out.extend_from_slice(&(groups.len() as u16).to_be_bytes());
        out.extend_from_slice(&weight.to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes()); // 符号位：正数
        out.extend_from_slice(&scale.to_be_bytes());
        for g in groups.into_iter().rev() {
            out.extend_from_slice(&(g as i16).to_be_bytes());
        }
        out
    }

    /// 工时列有值：去尾零后显示
    #[test]
    fn should_keep_hours_when_row_has_numeric_hours() {
        // 回归：主表/工时统计「开发工时」「项目总工时」为空
        let dev = Decimal::from_sql(&Type::NUMERIC, &numeric_bytes("12.50")).map(Some);
        let prj = Decimal::from_sql(&Type::NUMERIC, &numeric_bytes("100.00")).map(Some);
        assert_eq!(numeric_text("pm_dev_hours", dev).unwrap(), "12.5");
        assert_eq!(numeric_text("pm_prj_hours", prj).unwrap(), "100");
    }

    /// 工时列为 SQL NULL：业务上允许为空，显示空白
    #[test]
    fn should_return_blank_when_hours_null() {
        let null: Result<Option<Decimal>, Box<dyn std::error::Error + Sync + Send>> = Ok(None);
        assert_eq!(numeric_text("pm_dev_hours", null).unwrap(), "");
    }

    /// 编码器自检：产出字节经真实 numeric 解码须还原原值（保证回归用例的输入可信）
    #[test]
    fn should_round_trip_when_numeric_bytes_decoded() {
        for text in [
            "100.00",
            "12.50",
            "0.5",
            "12345.6789",
            "0.0001",
            "12345678",
            "7",
        ] {
            let decoded = Decimal::from_sql(&Type::NUMERIC, &numeric_bytes(text))
                .unwrap_or_else(|e| panic!("{text} 解码失败: {e}"));
            assert_eq!(decoded.to_string(), text, "编码器对 {text} 不是逆运算");
        }
    }

    /// 工时列是 NaN 等 Decimal 无法表示的值：系统异常，整次查询报错而非静默空白
    #[test]
    fn should_fail_query_when_numeric_value_unreadable() {
        let nan = [0u8, 0, 0, 0, 0xC0, 0, 0, 0];
        let value = Decimal::from_sql(&Type::NUMERIC, &nan).map(Some);
        assert!(value.is_err());
        assert!(numeric_text("pm_dev_hours", value).is_err());
    }

    /// 根因钉死：`String` 不接受 numeric 列，按 String 取工时必然类型不符而得到空值
    #[test]
    fn should_reject_string_for_numeric() {
        assert!(!<String as FromSql>::accepts(&Type::NUMERIC));
        assert!(<Option<Decimal> as FromSql>::accepts(&Type::NUMERIC));
    }
}
