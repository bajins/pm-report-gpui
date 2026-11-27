//! 服务层：SQL 常量与占位替换构建（对照 Java `MainService` 的纯逻辑部分）。
//!
//! 数据库连接与查询在 `crate::utils::db`（集成层，依赖真实 PostgreSQL）。

pub mod main_service;
pub mod ut_amount;
