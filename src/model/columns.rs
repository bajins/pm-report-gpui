//! 静态列定义：表头文案、宽度与排序方式，逐项照抄 Java 版 `@TableCol` 注解。

/// 单列定义：`name` 表头文案、`width` 列宽、`numeric` 是否按数值排序
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColDef {
    pub name: &'static str,
    pub width: f32,
    pub numeric: bool,
}

impl ColDef {
    /// 便捷构造：`ColDef::new("表头", 100.0, false)`
    pub const fn new(name: &'static str, width: f32, numeric: bool) -> Self {
        Self {
            name,
            width,
            numeric,
        }
    }
}

/// `RawData` 列（Java `RawData` 注解：均宽 200）
static RAW_DATA_COLUMNS: [ColDef; 2] = [
    ColDef::new("项目编码", 200., false),
    ColDef::new("项目金额", 200., true),
];

/// `ProjectDevData` 列（用户/部门/项目/主担人/工时五段，19 列）
static PROJECT_DEV_COLUMNS: [ColDef; 19] = [
    ColDef::new("用户编码", 100., false),
    ColDef::new("用户名称", 100., false),
    ColDef::new("用户区域", 80., false),
    ColDef::new("部门编码", 100., false),
    ColDef::new("部门名称", 100., false),
    ColDef::new("上级部门编码", 100., false),
    ColDef::new("上级部门名称", 100., false),
    ColDef::new("项目编码", 100., false),
    ColDef::new("项目名称", 100., false),
    ColDef::new("项目区域", 100., false),
    ColDef::new("主担用户编码", 100., false),
    ColDef::new("主担用户名称", 100., false),
    ColDef::new("主担区域", 100., false),
    ColDef::new("主担部门编码", 100., false),
    ColDef::new("主担部门名称", 100., false),
    ColDef::new("主担上级部门编码", 100., false),
    ColDef::new("主担上级部门名称", 100., false),
    ColDef::new("开发工时", 120., true),
    ColDef::new("项目总工时", 120., true),
];

/// `ProjectDevAmountData` 列：19 基础列 + 项目金额 + 个人金额 = 21 列
static PROJECT_DEV_AMOUNT_COLUMNS: [ColDef; 21] = [
    ColDef::new("用户编码", 100., false),
    ColDef::new("用户名称", 100., false),
    ColDef::new("用户区域", 80., false),
    ColDef::new("部门编码", 100., false),
    ColDef::new("部门名称", 100., false),
    ColDef::new("上级部门编码", 100., false),
    ColDef::new("上级部门名称", 100., false),
    ColDef::new("项目编码", 100., false),
    ColDef::new("项目名称", 100., false),
    ColDef::new("项目区域", 100., false),
    ColDef::new("主担用户编码", 100., false),
    ColDef::new("主担用户名称", 100., false),
    ColDef::new("主担区域", 100., false),
    ColDef::new("主担部门编码", 100., false),
    ColDef::new("主担部门名称", 100., false),
    ColDef::new("主担上级部门编码", 100., false),
    ColDef::new("主担上级部门名称", 100., false),
    ColDef::new("开发工时", 120., true),
    ColDef::new("项目总工时", 120., true),
    ColDef::new("项目金额", 120., true),
    ColDef::new("个人金额", 120., true),
];

/// `UserAmountData` 列（11 列）
static USER_AMOUNT_COLUMNS: [ColDef; 11] = [
    ColDef::new("用户编码", 100., false),
    ColDef::new("用户名称", 100., false),
    ColDef::new("用户区域", 80., false),
    ColDef::new("部门编码", 100., false),
    ColDef::new("部门名称", 100., false),
    ColDef::new("上级部门编码", 100., false),
    ColDef::new("上级部门名称", 100., false),
    ColDef::new("总项目数", 80., false),
    ColDef::new("主担项目数", 80., false),
    ColDef::new("协从项目数", 80., false),
    ColDef::new("金额", 200., true),
];

/// `RawData` 列定义
pub fn raw_data_columns() -> &'static [ColDef] {
    &RAW_DATA_COLUMNS
}

/// `ProjectDevData` 列定义
pub fn project_dev_columns() -> &'static [ColDef] {
    &PROJECT_DEV_COLUMNS
}

/// `ProjectDevAmountData` 列定义
pub fn project_dev_amount_columns() -> &'static [ColDef] {
    &PROJECT_DEV_AMOUNT_COLUMNS
}

/// `UserAmountData` 列定义
pub fn user_amount_columns() -> &'static [ColDef] {
    &USER_AMOUNT_COLUMNS
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 断言列序列：名称、宽度、numeric 与预期元组列表逐项一致
    fn assert_cols(cols: &[ColDef], expected: &[(&'static str, f32, bool)]) {
        assert_eq!(cols.len(), expected.len(), "列数不一致");
        for (i, (c, (name, width, numeric))) in cols.iter().zip(expected).enumerate() {
            assert_eq!(&c.name, name, "第 {i} 列名称不一致");
            assert_eq!(c.width, *width, "第 {i} 列宽度不一致");
            assert_eq!(c.numeric, *numeric, "第 {i} 列 numeric 不一致");
        }
    }

    #[test]
    fn should_match_java_tablecol_when_raw_data_columns() {
        assert_cols(
            raw_data_columns(),
            &[("项目编码", 200., false), ("项目金额", 200., true)],
        );
    }

    #[test]
    fn should_match_java_tablecol_when_project_dev_columns() {
        assert_cols(
            project_dev_columns(),
            &[
                ("用户编码", 100., false),
                ("用户名称", 100., false),
                ("用户区域", 80., false),
                ("部门编码", 100., false),
                ("部门名称", 100., false),
                ("上级部门编码", 100., false),
                ("上级部门名称", 100., false),
                ("项目编码", 100., false),
                ("项目名称", 100., false),
                ("项目区域", 100., false),
                ("主担用户编码", 100., false),
                ("主担用户名称", 100., false),
                ("主担区域", 100., false),
                ("主担部门编码", 100., false),
                ("主担部门名称", 100., false),
                ("主担上级部门编码", 100., false),
                ("主担上级部门名称", 100., false),
                ("开发工时", 120., true),
                ("项目总工时", 120., true),
            ],
        );
        assert_eq!(project_dev_columns().len(), 19);
    }

    #[test]
    fn should_match_java_tablecol_when_project_dev_amount_columns() {
        let cols = project_dev_amount_columns();
        assert_eq!(cols.len(), 21);
        // 19 列 + 项目金额 + 个人金额，末三列校验
        assert_eq!(cols[18].name, "项目总工时");
        assert_eq!(
            cols[19],
            ColDef {
                name: "项目金额",
                width: 120.,
                numeric: true
            }
        );
        assert_eq!(
            cols[20],
            ColDef {
                name: "个人金额",
                width: 120.,
                numeric: true
            }
        );
    }

    #[test]
    fn should_match_java_tablecol_when_user_amount_columns() {
        assert_cols(
            user_amount_columns(),
            &[
                ("用户编码", 100., false),
                ("用户名称", 100., false),
                ("用户区域", 80., false),
                ("部门编码", 100., false),
                ("部门名称", 100., false),
                ("上级部门编码", 100., false),
                ("上级部门名称", 100., false),
                ("总项目数", 80., false),
                ("主担项目数", 80., false),
                ("协从项目数", 80., false),
                ("金额", 200., true),
            ],
        );
    }
}
