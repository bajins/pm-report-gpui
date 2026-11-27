//! 数据模型层：JavaFX 版 model 包的 Rust 对应物，字段全 String，列定义静态化。
//! 视图/服务层尚未引用各导出项属预期（后续任务接入），故暂时允许未使用导入。

pub mod columns;
pub mod project_dev;
pub mod raw_data;
pub mod user_amount;

// 统一导出模型类型与列定义，供后续视图/服务任务引用
#[allow(unused_imports)]
pub use columns::{
    project_dev_amount_columns, project_dev_columns, raw_data_columns, user_amount_columns, ColDef,
};
#[allow(unused_imports)]
pub use project_dev::{ProjectDevAmountData, ProjectDevData};
#[allow(unused_imports)]
pub use raw_data::RawData;
#[allow(unused_imports)]
pub use user_amount::UserAmountData;
