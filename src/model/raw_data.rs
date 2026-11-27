//! 原始数据模型，对应 Java 版 `RawData`（项目编码 + 项目金额）。

/// 查询原始行：项目编码与项目金额
#[derive(Clone, Debug, Default)]
pub struct RawData {
    /// 项目编码
    pub pm_project_code: String,
    /// 项目金额
    pub prj_amount: String,
}
