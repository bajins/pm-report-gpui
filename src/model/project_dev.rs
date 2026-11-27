//! 工时明细数据模型，对应 Java 版 `ProjectDevData`（22 字段全 String）。

/// 项目开发明细行：用户、部门、项目及主担人信息 + 两个工时列
#[derive(Clone, Debug, Default)]
pub struct ProjectDevData {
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
    /// 项目编码
    pub pm_project_code: String,
    /// 项目名称
    pub project_name: String,
    /// 项目区域
    pub pm_region: String,
    /// 主担用户编码
    pub lead_user_code: String,
    /// 主担用户名称
    pub lead_user_name: String,
    /// 主担区域
    pub lead_dev_region: String,
    /// 主担部门编码
    pub lead_dept_code: String,
    /// 主担部门名称
    pub lead_dept_name: String,
    /// 主担上级部门编码
    pub lead_parent_dept_code: String,
    /// 主担上级部门名称
    pub lead_parent_dept_name: String,
    /// 开发工时
    pub pm_dev_hours: String,
    /// 项目总工时
    pub pm_prj_hours: String,
}

/// 开发明细 + 金额两列，对应 Java 版 `ProjectDevAmountData`（组合替代继承）
#[derive(Clone, Debug, Default)]
pub struct ProjectDevAmountData {
    /// 明细基础字段（Java 版继承自 `ProjectDevData`）
    pub dev: ProjectDevData,
    /// 项目金额
    pub prj_amount: String,
    /// 个人金额
    pub uj_amount: String,
}
