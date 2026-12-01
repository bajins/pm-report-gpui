//! SQL 服务层：查询 SQL 常量与「占位注释行替换」，逐字节对照 Java 版 `MainService`。
//!
//! SQL 保持「常量 + 占位注释行替换」模式（对应 Java 版 `queryProjectDetail`），
//! 严禁改成参数化拼接；占位键中的 `\t` 在 Rust 字符串字面量与 SQL 常量中
//! 均为真实制表符，与 Java text block 处理转义后的实际字节一致。

/// 主查询：人员投入项目工时明细（CTE 全文，对照 Java `MAIN_SQL`）
pub const MAIN_SQL: &str = r#"-- 查询所有人员的投入项目工时，考虑实际情况，可能开发一部分然后会把需求转给其他人，使用pm_hours_log查实际投入
with top as (
    select phl.pm_task_code, phl.user_code, pnp.pm_project_code, phl.pm_calculate_hours
    from pm_hours_log phl
    join pm_emp emp on phl.user_code=emp.user_code and emp.pm_ps_type=1 --and emp.pm_arrange_user='PG2006471'
    --		and phl.created_date >= DATE_TRUNC('year', CURRENT_DATE) AND phl.created_date < DATE_TRUNC('year', CURRENT_DATE) + INTERVAL '1 year'
    --	and phl.created_date >= '2025-01-01 00:00:00' AND phl.created_date <= '2025-12-31 23:59:59'
        and emp.pm_arrange_user in ('PG1605125','PG1508090','PG1706192','PG1505071','PG2006471')
    join pm_dev pd on pd.pm_develop_code=phl.pm_task_code
    join pm_needs_propose pnp on pnp.pm_needs_code=pd.pm_needs_code and pnp.pm_project_code not in ('PGKF2017','D00902')
    where 1=1
--	and pnp.pm_project_code in ('')
),
ph as (
    select top.pm_project_code, sum(top.pm_calculate_hours) pm_prj_hours
    from top
    group by top.pm_project_code
),
uh as (
    select top.user_code, top.pm_project_code, sum(top.pm_calculate_hours) pm_dev_hours
    from top
    group by top.user_code, top.pm_project_code
),
uph as (
    select uh.user_code, iu.user_name, uh.pm_project_code, uh.pm_dev_hours, ph.pm_prj_hours, pp.pm_region, pr.pm_region_name, pp.pm_project_name
    , iu.dept_code, dp.dept_name, dp.parent_dept_code, pdp.dept_name parent_dept_name
    from uh
    join ims_user iu on iu.user_code=uh.user_code
    join ph on ph.pm_project_code=uh.pm_project_code
    join pm_project pp on pp.pm_project_code=uh.pm_project_code
    left join pm_emp pe on pe.user_code=uh.user_code
    left join pm_region pr on pr.pm_region_code=pe.pm_region_code
    join ims_dept dp on dp.dept_code=iu.dept_code
    left join ims_dept pdp on pdp.dept_code=dp.parent_dept_code
),
ld as (
    select
        tpp.pm_project_code,
        tpp.user_code,
        tpp.pm_region_code,
        peu.user_name,
        pr.pm_region_name
        , peu.dept_code, dp.dept_name, dp.parent_dept_code, pdp.dept_name parent_dept_name
    from (
        select
            ppe.pm_project_code,
            ppe.pm_transfer_in_date,
            ppe.created_date,
            pe.user_code,
            pe.pm_region_code,
            ROW_NUMBER() OVER (PARTITION BY ppe.pm_project_code ORDER BY ppe.pm_transfer_in_date DESC, ppe.created_date DESC) as rn
        from pm_prj_emp ppe
        join top on ppe.pm_project_code=top.pm_project_code and ppe.pm_is_lead_developer='y'
        -- 考虑不同的部门
        join pm_emp pe on pe.user_code=ppe.user_code --and pe.pm_region_code<>'05'
            and pe.pm_arrange_user in ('PG1605125','PG1508090','PG1706192','PG1505071','PG2006471')
    ) tpp
    join ims_user peu on tpp.rn=1 and peu.user_code=tpp.user_code
    join pm_region pr on pr.pm_region_code=tpp.pm_region_code
    join ims_dept dp on dp.dept_code=peu.dept_code
    left join ims_dept pdp on pdp.dept_code=dp.parent_dept_code
),
res as (
    select uph.user_code, uph.user_name, uph.pm_region_name as dev_region, uph.pm_project_code,
        uph.dept_code, uph.dept_name, uph.parent_dept_code, uph.parent_dept_name,
        CASE
            WHEN uph.pm_project_name ~ '^[a-zA-Z]+$' THEN
                -- 全是英文
                uph.pm_project_name
            WHEN uph.pm_project_name ~ '^[a-zA-Z]' THEN
                -- 以英文开头
                LEFT(uph.pm_project_name, 8)
            ELSE
                -- 包含中文或其他字符
                LEFT(NULLIF(TRIM(uph.pm_project_name),''), 6)
        END project_name,
        case uph.pm_region
            when 1 then '华南'
            when 2 then '华东'
            when 3 then '西南'
            when 4 then '华北'
            when 5 then '华中'
            else uph.pm_region::numeric::TEXT
        end pm_region,
        ld.user_code as lead_user_code,
        ld.user_name as lead_user_name,
        ld.pm_region_name as lead_dev_region,
        ld.dept_code  as lead_dept_code, ld.dept_name as lead_dept_name,
        ld.parent_dept_code as lead_parent_dept_code, ld.parent_dept_name as lead_parent_dept_name,
        uph.pm_dev_hours,
        uph.pm_prj_hours
    from uph
    left join ld on ld.pm_project_code=uph.pm_project_code
)
select res.user_code, res.user_name, res.dev_region,
    res.dept_code, res.dept_name, res.parent_dept_code, res.parent_dept_name,
    res.pm_project_code, res.project_name,
    res.pm_region, res.lead_user_code, res.lead_user_name,
    case when res.lead_dev_region is null then res.pm_region else res.lead_dev_region end lead_dev_region,
    res.lead_dept_code, res.lead_dept_name, res.lead_parent_dept_code, res.lead_parent_dept_name,
    res.pm_dev_hours, res.pm_prj_hours
from res
"#;

/// 排产人查询 SQL（对照 Java `QUERY_ARRANGE_USER_SQL`）
pub const QUERY_ARRANGE_USER_SQL: &str = r#"SELECT iu.user_code, iu.user_name
FROM ims_user iu
WHERE iu.dept_code IN ('32023', '52', '1538', '1530', '58', '12523', '32022', '12521', '12021', '12522', '22521', '20521', '23021', '23022', '25021')
AND iu.is_valid = 'y'
AND EXISTS ( SELECT 1 FROM pm_emp pe WHERE pe.pm_arrange_user = iu.user_code AND pe.pm_ps_type = 1 AND pe.is_valid = 'y' )
"#;

/// 日期占位键：双日期完整注释行（含真实制表符，与常量中的字节一致）
const DATE_REPLACE_KEY: &str = "--\tand phl.created_date >= '2025-01-01 00:00:00' AND phl.created_date <= '2025-12-31 23:59:59'";
/// 项目编码占位键（含真实制表符）
const PROJECT_CODES_REPLACE_KEY: &str = "--\tand pnp.pm_project_code in ('')";
/// 排产人占位键（实际在 SQL 中仅出现 1 处，`replace` 语义为出现处全部替换）
const ARRANGE_USERS_REPLACE_KEY: &str =
    "and emp.pm_arrange_user in ('PG1605125','PG1508090','PG1706192','PG1505071','PG2006471')";

/// 空白判断，等价 Java `StrUtil.isBlank`（空白字符视同空串）
fn is_blank(s: &str) -> bool {
    s.trim().is_empty()
}

/// 构建主查询 SQL：按非空条件替换占位注释行，语义照抄 Java `queryProjectDetail`。
///
/// - `start_date`：开始日期（如 `2025-03-01`），非空则拼入 `>= '<日期> 00:00:00'`
/// - `end_date`：结束日期（如 `2025-03-31`），非空则拼入 `<= '<日期> 23:59:59'`
/// - `project_codes`：非空时为 `('X','Y')` 形式的 IN 子句值，替换项目编码占位行
/// - `arrange_users`：非空时为 `('P1','P2')` 形式的 IN 子句值，替换排产人占位行
pub fn build_query_sql(
    start_date: &str,
    end_date: &str,
    project_codes: &str,
    arrange_users: &str,
) -> String {
    let mut sql = MAIN_SQL.to_string();
    // 日期三分支：双非空取区间；仅开始取下界；仅结束取上界；全空保留占位注释行
    let (start_blank, end_blank) = (is_blank(start_date), is_blank(end_date));
    if !start_blank && !end_blank {
        sql = sql.replace(
            DATE_REPLACE_KEY,
            &format!(" and phl.created_date >= '{start_date} 00:00:00' AND phl.created_date <= '{end_date} 23:59:59'"),
        );
    } else if !start_blank {
        sql = sql.replace(
            DATE_REPLACE_KEY,
            &format!(" and phl.created_date >= '{start_date} 00:00:00'"),
        );
    } else if !end_blank {
        sql = sql.replace(
            DATE_REPLACE_KEY,
            &format!(" and phl.created_date <= '{end_date} 23:59:59'"),
        );
    }
    // 项目编码：非空才替换占位注释行
    if !is_blank(project_codes) {
        sql = sql.replace(
            PROJECT_CODES_REPLACE_KEY,
            &format!(" and pnp.pm_project_code in {project_codes}"),
        );
    }
    // 排产人：非空才替换（占位键出现处全部替换）
    if !is_blank(arrange_users) {
        sql = sql.replace(
            ARRANGE_USERS_REPLACE_KEY,
            &format!(" and emp.pm_arrange_user in {arrange_users}"),
        );
    }
    sql
}

/// 拼接 IN 子句值：`('A','B')` 形式，对照 Java `StringJoiner` + `setEmptyValue("")`。
///
/// - `codes`：编码列表；空列表返回 `""`（Java StringJoiner 空值语义）
pub fn codes_in_clause(codes: &[String]) -> String {
    if codes.is_empty() {
        return String::new();
    }
    let joined = codes
        .iter()
        .map(|c| format!("'{c}'"))
        .collect::<Vec<_>>()
        .join(",");
    format!("({joined})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_return_unchanged_sql_when_all_params_blank() {
        // 全空参：SQL 与原常量逐字节相等
        assert_eq!(build_query_sql("", "", "", ""), MAIN_SQL);
        // 纯空白串与空串同义（StrUtil.isBlank 语义）
        assert_eq!(build_query_sql("  ", "\t", "  ", " "), MAIN_SQL);
    }

    #[test]
    fn should_replace_date_range_when_both_dates_present() {
        let sql = build_query_sql("2025-03-01", "2025-03-31", "", "");
        assert!(sql.contains(" and phl.created_date >= '2025-03-01 00:00:00' AND phl.created_date <= '2025-03-31 23:59:59'"));
        // 占位注释行已消失
        assert!(!sql.contains(DATE_REPLACE_KEY));
    }

    #[test]
    fn should_replace_start_only_when_end_blank() {
        let sql = build_query_sql("2025-03-01", "", "", "");
        assert!(sql.contains(" and phl.created_date >= '2025-03-01 00:00:00'"));
        // 仅开始日期：不含上界
        assert!(!sql.contains("<= '2025-03-31 23:59:59'"));
        assert!(!sql.contains(DATE_REPLACE_KEY));
    }

    #[test]
    fn should_replace_end_only_when_start_blank() {
        let sql = build_query_sql("", "2025-03-31", "", "");
        assert!(sql.contains(" and phl.created_date <= '2025-03-31 23:59:59'"));
        // 仅结束日期：不含下界
        assert!(!sql.contains(">= '2025-03-01 00:00:00'"));
        assert!(!sql.contains(DATE_REPLACE_KEY));
    }

    #[test]
    fn should_replace_project_codes_when_present() {
        let sql = build_query_sql("", "", "('X')", "");
        assert!(sql.contains(" and pnp.pm_project_code in ('X')"));
        // 占位注释行（含 --\t 前缀）已消失
        assert!(!sql.contains(PROJECT_CODES_REPLACE_KEY));
    }

    #[test]
    fn should_replace_arrange_users_when_present() {
        let sql = build_query_sql("", "", "", "('P1','P2')");
        assert!(sql.contains(" and emp.pm_arrange_user in ('P1','P2')"));
        // 占位行（出现处全部替换）已被替换
        assert!(!sql.contains(ARRANGE_USERS_REPLACE_KEY));
    }

    #[test]
    fn should_return_empty_string_when_codes_empty() {
        // Java StringJoiner.setEmptyValue("")：空列表返回空串而非 "()"
        assert_eq!(codes_in_clause(&[]), "");
    }

    #[test]
    fn should_join_codes_when_non_empty() {
        let codes = vec!["A".to_string(), "B".to_string()];
        assert_eq!(codes_in_clause(&codes), "('A','B')");
        let single = vec!["X".to_string()];
        assert_eq!(codes_in_clause(&single), "('X')");
    }
}
