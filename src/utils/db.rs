//! 数据库访问层：tokio-postgres 连接与查询，对照 Java `JdbcUtil`/`MainService` 的查询路径。
//!
//! 连接与查询依赖真实 PostgreSQL 实例，无法离线单测（标注：集成层，未覆盖单测）；
//! 仅 `DbConfig` 的连接串构造为纯逻辑，随实现直接给定。

use crate::model::ProjectDevData;
use crate::service::main_service::QUERY_ARRANGE_USER_SQL;
use crate::utils::num::strip_trailing_zeros;
use tokio_postgres::Client;
use tokio_postgres::NoTls;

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
/// - 两个工时字段（PG numeric）经 `strip_trailing_zeros` 对齐 Java
///   `stripTrailingZeros().toPlainString()` 语义；数字列直接 `to_string` 后去尾零
/// - 无法单测：依赖真实数据库，标注为集成层
pub async fn query_rows(client: &Client, sql: &str) -> Result<Vec<ProjectDevData>, String> {
    let rows = client
        .query(sql, &[])
        .await
        .map_err(|e| format!("查询执行失败: {e}"))?;
    Ok(rows
        .iter()
        .map(|row| {
            // 列序与 MAIN_SQL 最终 select 一一对应（user_code … pm_prj_hours 共 19 列）
            ProjectDevData {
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
                // 工时字段：numeric → to_string 后去尾零（Java stripTrailingZeros().toPlainString()）
                pm_dev_hours: strip_trailing_zeros(&numeric_to_string(row, "pm_dev_hours")),
                pm_prj_hours: strip_trailing_zeros(&numeric_to_string(row, "pm_prj_hours")),
            }
        })
        .collect())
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

/// 取 numeric 列并转字符串：NULL 或类型不符时回退空串（Java 版 getStr 对 null 得 null，前端按空白处理）。
///
/// - `row`：查询结果行
/// - `column`：列名
fn numeric_to_string(row: &tokio_postgres::Row, column: &str) -> String {
    // tokio-postgres 默认 feature 不含 rust_decimal 支持：numeric 以字符串取出再去尾零，
    // 与 Java 版 getStr 拿字符串后 stripTrailingZeros 的路径一致
    match row.try_get::<_, String>(column) {
        Ok(v) => v.to_string(),
        Err(_) => String::new(),
    }
}
