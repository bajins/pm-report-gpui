//! 个人结案金额聚合，对照 Java `ExcelDiffDbController.handleUtAmount` 的纯逻辑部分。
//!
//! 语义钉死（照抄 Java）：
//! - `prj_amount` 为 blank 的行直接 `continue`——**连项目数计数与分组都不参与**；
//! - 按 `user_code` 分组，首行带出 user_name/dev_region/dept 等展示字段；
//! - `user_code + pm_project_code` 去重计数：`user_code == lead_user_code` 记主担，
//!   否则记协从，`total = lead + asst`；
//! - 金额按 `uj_amount` 累加（解析失败的行跳过金额累加）；
//! - 结果按 amount 用 `cmp_amount_desc_blank_last` 降序。

use std::collections::{HashMap, HashSet};

use rust_decimal::Decimal;

use crate::model::{ProjectDevAmountData, UserAmountData};
use crate::utils::num::cmp_amount_desc_blank_last;

/// 空白判断，等价 Java `StrUtil.isBlank`（空白字符视同空串）
fn is_blank(s: &str) -> bool {
    s.trim().is_empty()
}

/// 个人结案金额聚合：按用户分组统计项目数（主担/协从）与金额，按金额降序返回。
///
/// - `rows`：开发明细 + 金额行（`prj_amount` 为 blank 的行整体跳过，不计数不累加）
pub fn aggregate(rows: &[ProjectDevAmountData]) -> Vec<UserAmountData> {
    // user_code -> 汇总行（金额字段用 Decimal 累加，避免逐行字符串互转）
    let mut sum_map: HashMap<&str, UserAmountData> = HashMap::new();
    // 金额累加器与 sum_map 同步（HashMap 无序，需并行索引）
    let mut amounts: HashMap<&str, Decimal> = HashMap::new();
    // user_code + pm_project_code 去重集合
    let mut prj_qty_set: HashSet<String> = HashSet::new();

    for row in rows {
        // prj_amount 为 blank：整体跳过（连项目数计数都不参与，照抄 Java continue）
        if is_blank(&row.prj_amount) {
            continue;
        }
        let user_code = row.dev.user_code.as_str();
        // 首次出现的用户：以该行带出展示字段并初始化计数
        sum_map.entry(user_code).or_insert_with(|| UserAmountData {
            user_code: row.dev.user_code.clone(),
            user_name: row.dev.user_name.clone(),
            dev_region: row.dev.dev_region.clone(),
            dept_code: row.dev.dept_code.clone(),
            dept_name: row.dev.dept_name.clone(),
            parent_dept_code: row.dev.parent_dept_code.clone(),
            parent_dept_name: row.dev.parent_dept_name.clone(),
            total_prj_qty: "0".to_string(),
            lead_prj_qty: "0".to_string(),
            asst_prj_qty: "0".to_string(),
            amount: "0".to_string(),
        });
        amounts.entry(user_code).or_insert(Decimal::ZERO);

        // 同一用户同一项目只计一次
        let key = format!("{}{}", row.dev.user_code, row.dev.pm_project_code);
        if prj_qty_set.contains(&key) {
            continue;
        }
        let sum = sum_map.get_mut(user_code).expect("分组行已在上方初始化");
        if row.dev.user_code == row.dev.lead_user_code {
            // 主担项目
            sum.lead_prj_qty =
                (sum.lead_prj_qty.parse::<u32>().expect("计数恒为合法整数") + 1).to_string();
        } else {
            // 协从项目
            sum.asst_prj_qty =
                (sum.asst_prj_qty.parse::<u32>().expect("计数恒为合法整数") + 1).to_string();
        }
        prj_qty_set.insert(key);
        // total = 主担 + 协从
        sum.total_prj_qty = (sum.lead_prj_qty.parse::<u32>().expect("计数恒为合法整数")
            + sum.asst_prj_qty.parse::<u32>().expect("计数恒为合法整数"))
        .to_string();

        // 金额累加：解析失败的行跳过（计数已生效）
        if let Ok(uj) = row.uj_amount.trim().parse::<Decimal>() {
            let acc = amounts.get_mut(user_code).expect("金额累加器已同步初始化");
            *acc += uj;
            sum.amount = acc.to_string();
        }
    }

    let mut out: Vec<UserAmountData> = sum_map.into_values().collect();
    // 金额降序（blank 最后），与 Java 排序比较器一致
    out.sort_by(|a, b| cmp_amount_desc_blank_last(&a.amount, &b.amount));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProjectDevData;

    /// 构造一行明细：仅填聚合相关字段，其余留空
    fn row(
        user_code: &str,
        pm_project_code: &str,
        lead_user_code: &str,
        prj_amount: &str,
        uj_amount: &str,
    ) -> ProjectDevAmountData {
        ProjectDevAmountData {
            dev: ProjectDevData {
                user_code: user_code.to_string(),
                user_name: format!("用户{user_code}"),
                pm_project_code: pm_project_code.to_string(),
                lead_user_code: lead_user_code.to_string(),
                ..Default::default()
            },
            prj_amount: prj_amount.to_string(),
            uj_amount: uj_amount.to_string(),
        }
    }

    #[test]
    fn should_skip_row_entirely_when_prj_amount_blank() {
        // prj_amount 为 blank 的行整体 continue：不建组、不计数、不累加（照抄 Java）
        let rows = vec![
            row("U1", "P1", "U1", "", "999"),
            row("U1", "P2", "U1", "100", "50"),
        ];
        let out = aggregate(&rows);
        // blank 行未参与任何统计：P2 仍是首个（也是唯一）项目
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].user_code, "U1");
        assert_eq!(out[0].lead_prj_qty, "1");
        assert_eq!(out[0].asst_prj_qty, "0");
        assert_eq!(out[0].total_prj_qty, "1");
        assert_eq!(out[0].amount, "50");
    }

    #[test]
    fn should_count_lead_and_asst_separately_when_same_user_two_projects() {
        // 同一用户两个项目：一主担一协从，金额累加
        let rows = vec![
            row("U1", "P1", "U1", "100", "3333.33"),
            row("U1", "P2", "U9", "200", "1666.67"),
        ];
        let out = aggregate(&rows);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].lead_prj_qty, "1");
        assert_eq!(out[0].asst_prj_qty, "1");
        assert_eq!(out[0].total_prj_qty, "2");
        assert_eq!(out[0].amount, "5000.00");
    }

    #[test]
    fn should_dedupe_when_same_user_and_project_repeated() {
        // user_code + pm_project_code 重复：项目数只计一次，金额不重复累加
        let rows = vec![
            row("U1", "P1", "U1", "100", "100"),
            row("U1", "P1", "U1", "100", "100"),
        ];
        let out = aggregate(&rows);
        assert_eq!(out[0].total_prj_qty, "1");
        assert_eq!(out[0].amount, "100");
    }

    #[test]
    fn should_carry_first_row_fields_and_count_per_user() {
        // 不同用户分别分组，首行带出 user_name
        let rows = vec![
            row("U1", "P1", "U1", "100", "10"),
            row("U2", "P1", "U1", "100", "20"),
        ];
        let out = aggregate(&rows);
        assert_eq!(out.len(), 2);
        for u in &out {
            assert_eq!(u.user_name, format!("用户{}", u.user_code));
        }
        // U2 非主担：协从 1
        let u2 = out.iter().find(|u| u.user_code == "U2").unwrap();
        assert_eq!(u2.asst_prj_qty, "1");
        assert_eq!(u2.lead_prj_qty, "0");
        assert_eq!(u2.total_prj_qty, "1");
    }

    #[test]
    fn should_sort_desc_by_amount_when_multiple_users() {
        // 降序：U1(5000) > U2(20) > U3(blank 未参与) — U3 无分组
        let rows = vec![
            row("U2", "P1", "U1", "100", "20"),
            row("U1", "P1", "U1", "100", "5000"),
            row("U1", "P2", "U9", "100", "5000"),
        ];
        let out = aggregate(&rows);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].user_code, "U1");
        assert_eq!(out[0].amount, "10000");
        assert_eq!(out[1].user_code, "U2");
        assert_eq!(out[1].amount, "20");
    }

    #[test]
    fn should_skip_amount_only_when_uj_amount_unparsable() {
        // uj_amount 解析失败：跳过金额累加，项目数仍计数
        let rows = vec![
            row("U1", "P1", "U1", "100", "abc"),
            row("U1", "P2", "U1", "100", "30"),
        ];
        let out = aggregate(&rows);
        assert_eq!(out[0].total_prj_qty, "2");
        assert_eq!(out[0].amount, "30");
    }

    #[test]
    fn should_return_empty_when_all_prj_amount_blank() {
        // 全部 prj_amount 为 blank：无任何分组（Java sumOnlyMap.isEmpty 分支）
        let rows = vec![
            row("U1", "P1", "U1", "", "1"),
            row("U2", "P1", "U1", "  ", "2"),
        ];
        assert!(aggregate(&rows).is_empty());
    }
}
