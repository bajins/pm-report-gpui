//! 用户汇总数据模型，对应 Java 版 `UserAmountData`（11 字段全 String）。

/// 用户项目数与金额汇总行
#[derive(Clone, Debug, Default)]
pub struct UserAmountData {
    /// 用户编码
    pub user_code: String,
    /// 用户名称
    pub user_name: String,
    /// 用户区域
    pub dev_region: String,
    /// 部门编码
    pub dept_code: String,
    /// 部门名称
    pub dept_name: String,
    /// 上级部门编码
    pub parent_dept_code: String,
    /// 上级部门名称
    pub parent_dept_name: String,
    /// 总项目数
    pub total_prj_qty: String,
    /// 主担项目数
    pub lead_prj_qty: String,
    /// 协从项目数
    pub asst_prj_qty: String,
    /// 金额
    pub amount: String,
}
