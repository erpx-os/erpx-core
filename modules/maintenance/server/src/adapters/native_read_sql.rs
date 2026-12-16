//! Owner-owned SQL registry for the Maintenance read, guard, write and lock plans.
//!
//! The mounted `maintenance/command-plan` route resolves one closed kind to the
//! exact fixed statement. The TypeScript caller executes the returned statement
//! on its own open unit, so no SQL is composed in TypeScript and no statement is
//! executed by this route. A guard is a fixed boolean condition for the Workflow
//! assertion writer; a write is an owner effect; a lock is a caller-unit lock.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanClass {
    Read,
    Guard,
    Write,
    Lock,
}

impl PlanClass {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Guard => "guard",
            Self::Write => "write",
            Self::Lock => "lock",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlanStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub class: PlanClass,
}

/// Attachment target provider image (work + optional physical asset).
pub const MAINTENANCE_RD_ATTACHMENT_IMAGE: &str = "maintenance_rd_attachment_image";

/// Maintenance workspace items with owner eligibility and reviewer image.
pub const MAINTENANCE_RD_WORK_ITEMS: &str = "maintenance_rd_work_items";

/// Assets eligible for new maintenance work.
pub const MAINTENANCE_RD_WORK_ASSETS: &str = "maintenance_rd_work_assets";

/// Part consumptions for one work order.
pub const MAINTENANCE_RD_WORK_CONSUMPTIONS: &str = "maintenance_rd_work_consumptions";

/// Work event history ordered by version.
pub const MAINTENANCE_RD_WORK_HISTORY: &str = "maintenance_rd_work_history";

/// Bounded downtime evidence with optional text, cursor and record filters.
pub const MAINTENANCE_RD_WORK_DOWNTIME: &str = "maintenance_rd_work_downtime";

/// Package settlement facts for work, plans and ambiguous occurrences.
pub const MAINTENANCE_RD_PACKAGE_FACTS: &str = "maintenance_rd_package_facts";

/// Attachment owner version condition for one Work row.
pub const MAINTENANCE_GD_ATTACHMENT_WORK: &str = "maintenance_gd_attachment_work";

/// Atomic attachment version step for one Work row.
pub const MAINTENANCE_WR_ATTACHMENT_WORK_VERSION: &str = "maintenance_wr_attachment_work_version";

/// Package settlement source lock.
pub const MAINTENANCE_LK_PACKAGE_SOURCES: &str = "maintenance_lk_package_sources";

/// Asset settlement reference lock; descriptor-switched for the Assets
/// caller via `nativeMaintenanceLockEffect` (batch consumers route through
/// an effects runner — platform batch requires real Statement instances).
pub const MAINTENANCE_LK_SETTLEMENT_REFS: &str = "maintenance_lk_settlement_refs";

/// Finance lineage source lock; descriptor-switched for the Finance callers
/// via `nativeMaintenanceLockEffect` (same batch routing condition).
pub const MAINTENANCE_LK_FINANCE_SOURCES: &str = "maintenance_lk_finance_sources";

/// Finance journal lineage sources: exact part consumptions whose Work,
/// physical Asset and original journal establish ownership, with both
/// journal-line balance witnesses. Zero binds; the retired TypeScript
/// composition is byte-identical (sha256
/// 2cedd9f3f0a17c66a377638267556278a60c0c79c695f3dd7dde751097d539cc).
pub const MAINTENANCE_RD_FINANCE_JOURNAL_SOURCES: &str =
    "maintenance_rd_finance_journal_sources";

/// Purchase source lock; descriptor-switched for the Assets caller via
/// `nativeMaintenanceLockEffect` (same batch routing condition).
pub const MAINTENANCE_LK_PURCHASE_SOURCES: &str = "maintenance_lk_purchase_sources";

/// Calendar maintenance facts (true source predicates).
pub const MAINTENANCE_RD_CALENDAR_FACTS_TRUE: &str = "maintenance_rd_calendar_facts_true";

/// Calendar maintenance facts (false source predicates).
pub const MAINTENANCE_RD_CALENDAR_FACTS_FALSE: &str = "maintenance_rd_calendar_facts_false";

/// Calendar maintenance facts (shadow source predicates).
pub const MAINTENANCE_RD_CALENDAR_FACTS_SHADOW: &str = "maintenance_rd_calendar_facts_shadow";

/// Calendar maintenance facts (enforced source predicates).
pub const MAINTENANCE_RD_CALENDAR_FACTS_ENFORCED: &str = "maintenance_rd_calendar_facts_enforced";

/// Executive metric projection (maintenance_rd_exec_metric_open_work_orders_open_branch).
pub const MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_OPEN_BRANCH: &str = "maintenance_rd_exec_metric_open_work_orders_open_branch";

/// Executive metric projection (maintenance_rd_exec_metric_open_work_orders_open_department).
pub const MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_OPEN_DEPARTMENT: &str = "maintenance_rd_exec_metric_open_work_orders_open_department";

/// Executive metric projection (maintenance_rd_exec_metric_open_work_orders_open_default).
pub const MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_OPEN_DEFAULT: &str = "maintenance_rd_exec_metric_open_work_orders_open_default";

/// Executive metric projection (maintenance_rd_exec_metric_open_work_orders_enforced_branch).
pub const MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_ENFORCED_BRANCH: &str = "maintenance_rd_exec_metric_open_work_orders_enforced_branch";

/// Executive metric projection (maintenance_rd_exec_metric_open_work_orders_enforced_department).
pub const MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_ENFORCED_DEPARTMENT: &str = "maintenance_rd_exec_metric_open_work_orders_enforced_department";

/// Executive metric projection (maintenance_rd_exec_metric_open_work_orders_enforced_default).
pub const MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_ENFORCED_DEFAULT: &str = "maintenance_rd_exec_metric_open_work_orders_enforced_default";

/// Executive metric projection (maintenance_rd_exec_metric_blocked_maintenance_open_branch).
pub const MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_OPEN_BRANCH: &str = "maintenance_rd_exec_metric_blocked_maintenance_open_branch";

/// Executive metric projection (maintenance_rd_exec_metric_blocked_maintenance_open_department).
pub const MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_OPEN_DEPARTMENT: &str = "maintenance_rd_exec_metric_blocked_maintenance_open_department";

/// Executive metric projection (maintenance_rd_exec_metric_blocked_maintenance_open_default).
pub const MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_OPEN_DEFAULT: &str = "maintenance_rd_exec_metric_blocked_maintenance_open_default";

/// Executive metric projection (maintenance_rd_exec_metric_blocked_maintenance_enforced_branch).
pub const MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_ENFORCED_BRANCH: &str = "maintenance_rd_exec_metric_blocked_maintenance_enforced_branch";

/// Executive metric projection (maintenance_rd_exec_metric_blocked_maintenance_enforced_department).
pub const MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_ENFORCED_DEPARTMENT: &str = "maintenance_rd_exec_metric_blocked_maintenance_enforced_department";

/// Executive metric projection (maintenance_rd_exec_metric_blocked_maintenance_enforced_default).
pub const MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_ENFORCED_DEFAULT: &str = "maintenance_rd_exec_metric_blocked_maintenance_enforced_default";

/// Executive metric projection (maintenance_rd_exec_metric_asset_downtime_open_asset).
pub const MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_ASSET: &str = "maintenance_rd_exec_metric_asset_downtime_open_asset";

/// Executive metric projection (maintenance_rd_exec_metric_asset_downtime_open_branch).
pub const MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_BRANCH: &str = "maintenance_rd_exec_metric_asset_downtime_open_branch";

/// Executive metric projection (maintenance_rd_exec_metric_asset_downtime_open_department).
pub const MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_DEPARTMENT: &str = "maintenance_rd_exec_metric_asset_downtime_open_department";

/// Executive metric projection (maintenance_rd_exec_metric_asset_downtime_open_default).
pub const MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_DEFAULT: &str = "maintenance_rd_exec_metric_asset_downtime_open_default";

/// Executive metric projection (maintenance_rd_exec_metric_asset_downtime_enforced_asset).
pub const MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_ASSET: &str = "maintenance_rd_exec_metric_asset_downtime_enforced_asset";

/// Executive metric projection (maintenance_rd_exec_metric_asset_downtime_enforced_branch).
pub const MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_BRANCH: &str = "maintenance_rd_exec_metric_asset_downtime_enforced_branch";

/// Executive metric projection (maintenance_rd_exec_metric_asset_downtime_enforced_department).
pub const MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_DEPARTMENT: &str = "maintenance_rd_exec_metric_asset_downtime_enforced_department";

/// Executive metric projection (maintenance_rd_exec_metric_asset_downtime_enforced_default).
pub const MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_DEFAULT: &str = "maintenance_rd_exec_metric_asset_downtime_enforced_default";

pub const STATEMENTS: &[PlanStatement] = &[
    PlanStatement {
        kind: MAINTENANCE_RD_ATTACHMENT_IMAGE,
        sql: r#"SELECT jsonb_build_object('work',to_jsonb(work),'asset',to_jsonb(asset))::text image
 FROM maintenance_work_orders work LEFT JOIN (SELECT "id","company_id","branch_id","department_id","code","name","category","currency","cost_minor","condition","lifecycle_status","placement","custodian_id","acquired_date","warranty_end","retirement_reason","version","created_by","created_at","updated_at","finance_asset_id","finance_asset_version" FROM operational_assets) asset ON asset.id=work.asset_id AND asset.company_id=work.company_id
 WHERE work.id=? AND work.company_id=?"#,
        bind_count: 2,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_WORK_ITEMS,
        sql: r#"SELECT w.*,a.code asset_code,a.name asset_name,CASE WHEN EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) x JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.user_id=x.user_id AND p.company_id=x.company_id JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE x.company_id=w.company_id AND x.user_id=w.owner_id AND iam_assignment_active(x.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(x.user_id,x.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(x.role,x.company_id,'records.write') AND (x.scope_kind='holding' OR (x.scope_kind='branch' AND x.scope_node_id=w.branch_id) OR (x.scope_kind='department' AND x.scope_node_id=w.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END owner_eligible,CASE WHEN EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) x JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.user_id=x.user_id AND p.company_id=x.company_id JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE x.company_id=w.company_id AND x.user_id=? AND iam_assignment_active(x.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(x.user_id,x.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(x.role,x.company_id,'records.review') AND (x.scope_kind='holding' OR (x.scope_kind='branch' AND x.scope_node_id=w.branch_id) OR (x.scope_kind='department' AND x.scope_node_id=w.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END can_review,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=w.company_id AND user_id=w.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM maintenance_work_orders w JOIN (SELECT "id","company_id","branch_id","department_id","code","name","category","currency","cost_minor","condition","lifecycle_status","placement","custodian_id","acquired_date","warranty_end","retirement_reason","version","created_by","created_at","updated_at","finance_asset_id","finance_asset_version" FROM operational_assets) a ON a.id=w.asset_id WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) ORDER BY w.updated_at DESC,w.id"#,
        bind_count: 6,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_WORK_ASSETS,
        sql: r#"SELECT a.id,a.code,a.name,a.version,a.condition,a.lifecycle_status FROM (SELECT "id","company_id","branch_id","department_id","code","name","category","currency","cost_minor","condition","lifecycle_status","placement","custodian_id","acquired_date","warranty_end","retirement_reason","version","created_by","created_at","updated_at","finance_asset_id","finance_asset_version" FROM operational_assets) a WHERE a.company_id=? AND (?::text IS NULL OR a.branch_id=?) AND (?::text IS NULL OR a.department_id=?) AND a.lifecycle_status IN ('in_service','registered','maintenance') AND NOT EXISTS(SELECT 1 FROM maintenance_work_orders w WHERE w.asset_id=a.id AND w.status NOT IN ('completed','cancelled')) ORDER BY a.code"#,
        bind_count: 5,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_WORK_CONSUMPTIONS,
        sql: r#"SELECT p.*,j.status journal_status,product.name product_name FROM (SELECT "id","company_id","branch_id","department_id","source_kind","source_id","source_version","warehouse_id","product_id","quantity_milli","value_minor","currency","movement_date","journal_id","reason","created_by","created_at" FROM operational_inventory_consumptions) p JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=p.journal_id JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) product ON product.id=p.product_id WHERE p.source_kind='maintenance' AND p.source_id=? ORDER BY p.created_at,p.id"#,
        bind_count: 1,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_WORK_HISTORY,
        sql: r#"SELECT * FROM maintenance_work_events WHERE work_order_id=? ORDER BY version"#,
        bind_count: 1,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_WORK_DOWNTIME,
        sql: r#"SELECT w.id,w.version::text version,w.status,w.title,a.code asset_code,a.name asset_name,w.downtime_started_at::text downtime_started_at,w.downtime_ended_at::text downtime_ended_at FROM maintenance_work_orders w JOIN (SELECT "id","company_id","branch_id","department_id","code","name","category","currency","cost_minor","condition","lifecycle_status","placement","custodian_id","acquired_date","warranty_end","retirement_reason","version","created_by","created_at","updated_at","finance_asset_id","finance_asset_version" FROM operational_assets) a ON a.id=w.asset_id AND a.company_id=w.company_id WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status IN ('completed','cancelled') AND w.downtime_started_at IS NOT NULL AND w.downtime_ended_at IS NOT NULL AND w.downtime_ended_at>w.downtime_started_at AND w.downtime_started_at<? AND w.downtime_ended_at>? AND position(lower(?) in lower(concat_ws(' ',w.title,a.code,a.name)))>0 AND (w.downtime_ended_at,w.id)<(?::bigint,?) AND w.id=? ORDER BY w.downtime_ended_at DESC,w.id DESC LIMIT ?"#,
        bind_count: 12,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_PACKAGE_FACTS,
        sql: r#"WITH scope AS(SELECT ?::text company_id,?::text package_id),work AS MATERIALIZED(SELECT work.* FROM (SELECT work.*,COALESCE(asset.source_valid AND asset.branch_id=work.branch_id AND asset.department_id IS NOT DISTINCT FROM work.department_id,false) source_valid FROM maintenance_work_orders work LEFT JOIN (SELECT asset.*,COALESCE(EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,kind,status FROM organization_nodes) branch WHERE branch.id=asset.branch_id AND branch.company_id=asset.company_id AND branch.kind IN ('branch','headquarters')) AND (asset.department_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,kind,status FROM organization_nodes) department WHERE department.id=asset.department_id AND department.company_id=asset.company_id AND department.branch_id=asset.branch_id AND department.kind='department')),false) source_valid FROM operational_assets asset) asset ON asset.id=work.asset_id AND asset.company_id=work.company_id) work,scope WHERE work.company_id=scope.company_id AND (scope.package_id='assets' OR scope.package_id='assets-preventive' AND EXISTS(SELECT 1 FROM maintenance_preventive_occurrences occurrence WHERE occurrence.work_order_id=work.id) OR scope.package_id='assets-parts-costs' AND EXISTS(SELECT 1 FROM (SELECT * FROM operational_inventory_consumptions WHERE source_kind='maintenance') part WHERE part.source_id=work.id))),plans AS MATERIALIZED(SELECT plan.* FROM (SELECT plan.*,COALESCE(asset.source_valid AND asset.branch_id=plan.branch_id AND asset.department_id IS NOT DISTINCT FROM plan.department_id,false) source_valid FROM maintenance_preventive_plans plan LEFT JOIN (SELECT asset.*,COALESCE(EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,kind,status FROM organization_nodes) branch WHERE branch.id=asset.branch_id AND branch.company_id=asset.company_id AND branch.kind IN ('branch','headquarters')) AND (asset.department_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,kind,status FROM organization_nodes) department WHERE department.id=asset.department_id AND department.company_id=asset.company_id AND department.branch_id=asset.branch_id AND department.kind='department')),false) source_valid FROM operational_assets asset) asset ON asset.id=plan.asset_id AND asset.company_id=plan.company_id) plan,scope WHERE plan.company_id=scope.company_id AND scope.package_id<>'assets-parts-costs')
 SELECT 'work' kind,work.id,work.version,work.status state,NOT work.source_valid OR work.status NOT IN ('completed','cancelled') OR work.downtime_started_at IS NOT NULL AND work.downtime_ended_at IS NULL pending FROM work
 UNION ALL SELECT 'preventive-plan',plan.id,plan.version,plan.status,NOT plan.source_valid OR plan.status<>'cancelled' FROM plans plan
 UNION ALL SELECT 'occurrence',occurrence.id,occurrence.plan_version,'ambiguous-source',true FROM maintenance_preventive_occurrences occurrence JOIN plans plan ON plan.id=occurrence.plan_id LEFT JOIN (SELECT work.* FROM (SELECT work.*,COALESCE(asset.source_valid AND asset.branch_id=work.branch_id AND asset.department_id IS NOT DISTINCT FROM work.department_id,false) source_valid FROM maintenance_work_orders work LEFT JOIN (SELECT asset.*,COALESCE(EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,kind,status FROM organization_nodes) branch WHERE branch.id=asset.branch_id AND branch.company_id=asset.company_id AND branch.kind IN ('branch','headquarters')) AND (asset.department_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,kind,status FROM organization_nodes) department WHERE department.id=asset.department_id AND department.company_id=asset.company_id AND department.branch_id=asset.branch_id AND department.kind='department')),false) source_valid FROM operational_assets asset) asset ON asset.id=work.asset_id AND asset.company_id=work.company_id) work,scope WHERE work.company_id=scope.company_id AND (scope.package_id='assets' OR scope.package_id='assets-preventive' AND EXISTS(SELECT 1 FROM maintenance_preventive_occurrences occurrence WHERE occurrence.work_order_id=work.id) OR scope.package_id='assets-parts-costs' AND EXISTS(SELECT 1 FROM (SELECT * FROM operational_inventory_consumptions WHERE source_kind='maintenance') part WHERE part.source_id=work.id))) generated ON generated.id=occurrence.work_order_id AND generated.company_id=plan.company_id WHERE generated.id IS NULL OR generated.asset_id<>plan.asset_id OR occurrence.plan_version>plan.version OR NOT generated.source_valid OR occurrence.source_asset_version>(SELECT version FROM (SELECT asset.*,COALESCE(EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,kind,status FROM organization_nodes) branch WHERE branch.id=asset.branch_id AND branch.company_id=asset.company_id AND branch.kind IN ('branch','headquarters')) AND (asset.department_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,kind,status FROM organization_nodes) department WHERE department.id=asset.department_id AND department.company_id=asset.company_id AND department.branch_id=asset.branch_id AND department.kind='department')),false) source_valid FROM operational_assets asset) actual WHERE actual.id=plan.asset_id AND actual.company_id=plan.company_id)
 ORDER BY kind,id"#,
        bind_count: 2,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_GD_ATTACHMENT_WORK,
        sql: r#"EXISTS(SELECT 1 FROM maintenance_work_orders WHERE id=? AND company_id=? AND version=?)"#,
        bind_count: 3,
        class: PlanClass::Guard,
    },
    PlanStatement {
        kind: MAINTENANCE_WR_ATTACHMENT_WORK_VERSION,
        sql: r#"UPDATE maintenance_work_orders SET version=version+1,updated_at=? WHERE id=? AND version=?"#,
        bind_count: 3,
        class: PlanClass::Write,
    },
    PlanStatement {
        kind: MAINTENANCE_LK_PACKAGE_SOURCES,
        sql: r#"LOCK TABLE maintenance_work_orders,maintenance_work_events,maintenance_preventive_plans,maintenance_preventive_events,maintenance_preventive_occurrences IN SHARE MODE"#,
        bind_count: 0,
        class: PlanClass::Lock,
    },
    PlanStatement {
        kind: MAINTENANCE_LK_SETTLEMENT_REFS,
        sql: r#"LOCK TABLE maintenance_work_orders,maintenance_preventive_plans IN SHARE MODE"#,
        bind_count: 0,
        class: PlanClass::Lock,
    },
    PlanStatement {
        kind: MAINTENANCE_LK_FINANCE_SOURCES,
        sql: r#"LOCK TABLE operational_inventory_consumptions,maintenance_work_orders,operational_assets IN SHARE MODE"#,
        bind_count: 0,
        class: PlanClass::Lock,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_FINANCE_JOURNAL_SOURCES,
        sql: r#"SELECT consumption.company_id,consumption.journal_id id
 FROM operational_inventory_consumptions consumption
 JOIN maintenance_work_orders work ON work.id=consumption.source_id AND work.company_id=consumption.company_id AND work.branch_id=consumption.branch_id AND work.department_id IS NOT DISTINCT FROM consumption.department_id
 JOIN operational_assets asset ON asset.id=work.asset_id AND asset.company_id=work.company_id AND asset.branch_id=work.branch_id AND asset.department_id IS NOT DISTINCT FROM work.department_id
 JOIN finance_journals journal ON journal.id=consumption.journal_id AND journal.company_id=consumption.company_id AND journal.source_type='maintenance_parts' AND journal.source_id=consumption.id AND journal.currency=consumption.currency
 WHERE consumption.source_kind='maintenance' AND consumption.source_version<=work.version AND consumption.quantity_milli>0 AND consumption.value_minor>0
 AND (SELECT sum(debit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)=consumption.value_minor AND (SELECT sum(credit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)=consumption.value_minor"#,
        bind_count: 0,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_LK_PURCHASE_SOURCES,
        sql: r#"LOCK TABLE maintenance_work_orders,maintenance_preventive_plans,maintenance_preventive_occurrences IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
        class: PlanClass::Lock,
    },    PlanStatement {
        kind: MAINTENANCE_RD_CALENDAR_FACTS_TRUE,
        sql: r#"WITH scheduled AS (
  SELECT p.id,'maintenance_plan' source_kind,p.company_id,p.branch_id,p.department_id,p.title,p.status,p.version,p.next_due_at due_at,p.owner_id,p.created_by
  FROM maintenance_preventive_plans p WHERE p.status='active'
  UNION ALL SELECT w.id,'maintenance_work',w.company_id,w.branch_id,w.department_id,w.title,w.status,w.version,w.scheduled_at,w.owner_id,w.created_by
  FROM maintenance_work_orders w WHERE w.status NOT IN ('completed','cancelled') AND w.scheduled_at IS NOT NULL)
  SELECT s.*,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=s.company_id AND user_id=s.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name
  FROM scheduled s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR s.department_id=?) AND coalesce(s.department_id,s.branch_id) IN (SELECT jsonb_array_elements_text(?::jsonb))
  AND s.due_at>=? AND s.due_at<? AND (?='team' OR s.owner_id=? OR s.created_by=?)
  AND (?::text IS NULL OR s.owner_id IN (SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=s.company_id))
  AND (?='' OR s.title ILIKE '%'||?||'%') AND ((s.source_kind='maintenance_work' AND TRUE) OR (s.source_kind='maintenance_plan' AND TRUE)) ORDER BY s.due_at,s.id LIMIT ?"#,
        bind_count: 16,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_CALENDAR_FACTS_FALSE,
        sql: r#"WITH scheduled AS (
  SELECT p.id,'maintenance_plan' source_kind,p.company_id,p.branch_id,p.department_id,p.title,p.status,p.version,p.next_due_at due_at,p.owner_id,p.created_by
  FROM maintenance_preventive_plans p WHERE p.status='active'
  UNION ALL SELECT w.id,'maintenance_work',w.company_id,w.branch_id,w.department_id,w.title,w.status,w.version,w.scheduled_at,w.owner_id,w.created_by
  FROM maintenance_work_orders w WHERE w.status NOT IN ('completed','cancelled') AND w.scheduled_at IS NOT NULL)
  SELECT s.*,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=s.company_id AND user_id=s.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name
  FROM scheduled s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR s.department_id=?) AND coalesce(s.department_id,s.branch_id) IN (SELECT jsonb_array_elements_text(?::jsonb))
  AND s.due_at>=? AND s.due_at<? AND (?='team' OR s.owner_id=? OR s.created_by=?)
  AND (?::text IS NULL OR s.owner_id IN (SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=s.company_id))
  AND (?='' OR s.title ILIKE '%'||?||'%') AND ((s.source_kind='maintenance_work' AND FALSE) OR (s.source_kind='maintenance_plan' AND FALSE)) ORDER BY s.due_at,s.id LIMIT ?"#,
        bind_count: 16,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_CALENDAR_FACTS_SHADOW,
        sql: r#"WITH scheduled AS (
  SELECT p.id,'maintenance_plan' source_kind,p.company_id,p.branch_id,p.department_id,p.title,p.status,p.version,p.next_due_at due_at,p.owner_id,p.created_by
  FROM maintenance_preventive_plans p WHERE p.status='active'
  UNION ALL SELECT w.id,'maintenance_work',w.company_id,w.branch_id,w.department_id,w.title,w.status,w.version,w.scheduled_at,w.owner_id,w.created_by
  FROM maintenance_work_orders w WHERE w.status NOT IN ('completed','cancelled') AND w.scheduled_at IS NOT NULL)
  SELECT s.*,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=s.company_id AND user_id=s.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name
  FROM scheduled s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR s.department_id=?) AND coalesce(s.department_id,s.branch_id) IN (SELECT jsonb_array_elements_text(?::jsonb))
  AND s.due_at>=? AND s.due_at<? AND (?='team' OR s.owner_id=? OR s.created_by=?)
  AND (?::text IS NULL OR s.owner_id IN (SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=s.company_id))
  AND (?='' OR s.title ILIKE '%'||?||'%') AND ((s.source_kind='maintenance_work' AND s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR s.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=s.department_id)) AND TRUE) OR (s.source_kind='maintenance_plan' AND s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR s.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=s.department_id)) AND TRUE)) ORDER BY s.due_at,s.id LIMIT ?"#,
        bind_count: 32,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_CALENDAR_FACTS_ENFORCED,
        sql: r#"WITH scheduled AS (
  SELECT p.id,'maintenance_plan' source_kind,p.company_id,p.branch_id,p.department_id,p.title,p.status,p.version,p.next_due_at due_at,p.owner_id,p.created_by
  FROM maintenance_preventive_plans p WHERE p.status='active'
  UNION ALL SELECT w.id,'maintenance_work',w.company_id,w.branch_id,w.department_id,w.title,w.status,w.version,w.scheduled_at,w.owner_id,w.created_by
  FROM maintenance_work_orders w WHERE w.status NOT IN ('completed','cancelled') AND w.scheduled_at IS NOT NULL)
  SELECT s.*,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=s.company_id AND user_id=s.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name
  FROM scheduled s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR s.department_id=?) AND coalesce(s.department_id,s.branch_id) IN (SELECT jsonb_array_elements_text(?::jsonb))
  AND s.due_at>=? AND s.due_at<? AND (?='team' OR s.owner_id=? OR s.created_by=?)
  AND (?::text IS NULL OR s.owner_id IN (SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=s.company_id))
  AND (?='' OR s.title ILIKE '%'||?||'%') AND ((s.source_kind='maintenance_work' AND s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR s.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=s.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=s.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=s.company_id AND retained_at<=asset_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1))))) OR (s.source_kind='maintenance_plan' AND s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR s.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=s.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=s.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=s.company_id AND retained_at<=asset_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets-preventive' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=s.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=s.company_id AND retained_at<=asset_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='assets' AND parent.package_version IN (1))))))) ORDER BY s.due_at,s.id LIMIT ?"#,
        bind_count: 32,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_OPEN_BRANCH,
        sql: r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=w.branch_id AND n.company_id=w.company_id),'Company-wide') label,count(*)::text value FROM (SELECT * FROM maintenance_work_orders) w WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status NOT IN ('completed','cancelled') GROUP BY 1 ORDER BY 1"#,
        bind_count: 5,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_OPEN_DEPARTMENT,
        sql: r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=w.department_id AND n.company_id=w.company_id),'Unassigned') label,count(*)::text value FROM (SELECT * FROM maintenance_work_orders) w WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status NOT IN ('completed','cancelled') GROUP BY 1 ORDER BY 1"#,
        bind_count: 5,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_OPEN_DEFAULT,
        sql: r#"SELECT w.status label,count(*)::text value FROM (SELECT * FROM maintenance_work_orders) w WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status NOT IN ('completed','cancelled') GROUP BY 1 ORDER BY 1"#,
        bind_count: 5,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_ENFORCED_BRANCH,
        sql: r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=w.branch_id AND n.company_id=w.company_id),'Company-wide') label,count(*)::text value FROM (WITH asset_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT asset_metric_owned.* FROM maintenance_work_orders asset_metric_owned CROSS JOIN asset_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))) w WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status NOT IN ('completed','cancelled') GROUP BY 1 ORDER BY 1"#,
        bind_count: 8,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_ENFORCED_DEPARTMENT,
        sql: r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=w.department_id AND n.company_id=w.company_id),'Unassigned') label,count(*)::text value FROM (WITH asset_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT asset_metric_owned.* FROM maintenance_work_orders asset_metric_owned CROSS JOIN asset_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))) w WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status NOT IN ('completed','cancelled') GROUP BY 1 ORDER BY 1"#,
        bind_count: 8,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_ENFORCED_DEFAULT,
        sql: r#"SELECT w.status label,count(*)::text value FROM (WITH asset_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT asset_metric_owned.* FROM maintenance_work_orders asset_metric_owned CROSS JOIN asset_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))) w WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status NOT IN ('completed','cancelled') GROUP BY 1 ORDER BY 1"#,
        bind_count: 8,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_OPEN_BRANCH,
        sql: r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=w.branch_id AND n.company_id=w.company_id),'Company-wide') label,count(*)::text value FROM (SELECT * FROM maintenance_work_orders) w WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status='blocked' GROUP BY 1 ORDER BY 1"#,
        bind_count: 5,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_OPEN_DEPARTMENT,
        sql: r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=w.department_id AND n.company_id=w.company_id),'Unassigned') label,count(*)::text value FROM (SELECT * FROM maintenance_work_orders) w WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status='blocked' GROUP BY 1 ORDER BY 1"#,
        bind_count: 5,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_OPEN_DEFAULT,
        sql: r#"SELECT 'Blocked' label,count(*)::text value FROM (SELECT * FROM maintenance_work_orders) w WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status='blocked' GROUP BY 1 ORDER BY 1"#,
        bind_count: 5,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_ENFORCED_BRANCH,
        sql: r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=w.branch_id AND n.company_id=w.company_id),'Company-wide') label,count(*)::text value FROM (WITH asset_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT asset_metric_owned.* FROM maintenance_work_orders asset_metric_owned CROSS JOIN asset_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))) w WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status='blocked' GROUP BY 1 ORDER BY 1"#,
        bind_count: 8,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_ENFORCED_DEPARTMENT,
        sql: r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=w.department_id AND n.company_id=w.company_id),'Unassigned') label,count(*)::text value FROM (WITH asset_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT asset_metric_owned.* FROM maintenance_work_orders asset_metric_owned CROSS JOIN asset_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))) w WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status='blocked' GROUP BY 1 ORDER BY 1"#,
        bind_count: 8,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_ENFORCED_DEFAULT,
        sql: r#"SELECT 'Blocked' label,count(*)::text value FROM (WITH asset_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT asset_metric_owned.* FROM maintenance_work_orders asset_metric_owned CROSS JOIN asset_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))) w WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status='blocked' GROUP BY 1 ORDER BY 1"#,
        bind_count: 8,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_ASSET,
        sql: r#"WITH raw_intervals AS (
        SELECT w.asset_id,w.branch_id,w.department_id,a.code asset_code,a.name asset_name,b.display_name branch_name,d.display_name department_name,
          greatest(w.downtime_started_at,?::bigint) start_at,least(w.downtime_ended_at,?::bigint) end_at,w.id work_order_id
        FROM (SELECT * FROM maintenance_work_orders) w JOIN (SELECT "id","company_id","branch_id","department_id","code","name","category","currency","cost_minor","condition","lifecycle_status","placement","custodian_id","acquired_date","warranty_end","retirement_reason","version","created_by","created_at","updated_at","finance_asset_id","finance_asset_version" FROM operational_assets) a ON a.id=w.asset_id AND a.company_id=w.company_id
        LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) b ON b.id=w.branch_id AND b.company_id=w.company_id
        LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) d ON d.id=w.department_id AND d.company_id=w.company_id
        WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status IN ('completed','cancelled')
          AND w.downtime_started_at IS NOT NULL AND w.downtime_ended_at IS NOT NULL
          AND w.downtime_ended_at>w.downtime_started_at AND w.downtime_started_at<? AND w.downtime_ended_at>?
      ), ordered AS (
        SELECT *,max(end_at) OVER(PARTITION BY asset_id ORDER BY start_at,end_at,work_order_id ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING) prior_end FROM raw_intervals
      ), marked AS (
        SELECT *,sum(CASE WHEN prior_end IS NULL OR start_at>prior_end THEN 1 ELSE 0 END) OVER(PARTITION BY asset_id ORDER BY start_at,end_at,work_order_id ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) interval_group FROM ordered
      ), merged AS (
        SELECT asset_id,min(asset_code) asset_code,min(asset_name) asset_name,min(branch_name) branch_name,min(department_name) department_name,
          interval_group,min(start_at) start_at,max(end_at) end_at
        FROM marked GROUP BY asset_id,interval_group
      ), monthly_segments AS (
        SELECT m.*,to_char(month_start,'YYYY-MM') month_label,
          greatest(m.start_at,floor(extract(epoch FROM month_start AT TIME ZONE 'UTC')*1000)::bigint) segment_start,
          least(m.end_at,floor(extract(epoch FROM (month_start+interval '1 month') AT TIME ZONE 'UTC')*1000)::bigint) segment_end
        FROM merged m CROSS JOIN LATERAL generate_series(
          date_trunc('month',to_timestamp(m.start_at/1000.0) AT TIME ZONE 'UTC'),
          date_trunc('month',to_timestamp((m.end_at-1)/1000.0) AT TIME ZONE 'UTC'),interval '1 month'
        ) AS months(month_start)
      )
SELECT s.asset_code || ' · ' || s.asset_name label,sum(segment_end-segment_start)::text value FROM monthly_segments s WHERE segment_end>segment_start GROUP BY 1 ORDER BY 1"#,
        bind_count: 9,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_BRANCH,
        sql: r#"WITH raw_intervals AS (
        SELECT w.asset_id,w.branch_id,w.department_id,a.code asset_code,a.name asset_name,b.display_name branch_name,d.display_name department_name,
          greatest(w.downtime_started_at,?::bigint) start_at,least(w.downtime_ended_at,?::bigint) end_at,w.id work_order_id
        FROM (SELECT * FROM maintenance_work_orders) w JOIN (SELECT "id","company_id","branch_id","department_id","code","name","category","currency","cost_minor","condition","lifecycle_status","placement","custodian_id","acquired_date","warranty_end","retirement_reason","version","created_by","created_at","updated_at","finance_asset_id","finance_asset_version" FROM operational_assets) a ON a.id=w.asset_id AND a.company_id=w.company_id
        LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) b ON b.id=w.branch_id AND b.company_id=w.company_id
        LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) d ON d.id=w.department_id AND d.company_id=w.company_id
        WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status IN ('completed','cancelled')
          AND w.downtime_started_at IS NOT NULL AND w.downtime_ended_at IS NOT NULL
          AND w.downtime_ended_at>w.downtime_started_at AND w.downtime_started_at<? AND w.downtime_ended_at>?
      ), ordered AS (
        SELECT *,max(end_at) OVER(PARTITION BY asset_id ORDER BY start_at,end_at,work_order_id ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING) prior_end FROM raw_intervals
      ), marked AS (
        SELECT *,sum(CASE WHEN prior_end IS NULL OR start_at>prior_end THEN 1 ELSE 0 END) OVER(PARTITION BY asset_id ORDER BY start_at,end_at,work_order_id ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) interval_group FROM ordered
      ), merged AS (
        SELECT asset_id,min(asset_code) asset_code,min(asset_name) asset_name,min(branch_name) branch_name,min(department_name) department_name,
          interval_group,min(start_at) start_at,max(end_at) end_at
        FROM marked GROUP BY asset_id,interval_group
      ), monthly_segments AS (
        SELECT m.*,to_char(month_start,'YYYY-MM') month_label,
          greatest(m.start_at,floor(extract(epoch FROM month_start AT TIME ZONE 'UTC')*1000)::bigint) segment_start,
          least(m.end_at,floor(extract(epoch FROM (month_start+interval '1 month') AT TIME ZONE 'UTC')*1000)::bigint) segment_end
        FROM merged m CROSS JOIN LATERAL generate_series(
          date_trunc('month',to_timestamp(m.start_at/1000.0) AT TIME ZONE 'UTC'),
          date_trunc('month',to_timestamp((m.end_at-1)/1000.0) AT TIME ZONE 'UTC'),interval '1 month'
        ) AS months(month_start)
      )
SELECT COALESCE(s.branch_name,'Company-wide') label,sum(segment_end-segment_start)::text value FROM monthly_segments s WHERE segment_end>segment_start GROUP BY 1 ORDER BY 1"#,
        bind_count: 9,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_DEPARTMENT,
        sql: r#"WITH raw_intervals AS (
        SELECT w.asset_id,w.branch_id,w.department_id,a.code asset_code,a.name asset_name,b.display_name branch_name,d.display_name department_name,
          greatest(w.downtime_started_at,?::bigint) start_at,least(w.downtime_ended_at,?::bigint) end_at,w.id work_order_id
        FROM (SELECT * FROM maintenance_work_orders) w JOIN (SELECT "id","company_id","branch_id","department_id","code","name","category","currency","cost_minor","condition","lifecycle_status","placement","custodian_id","acquired_date","warranty_end","retirement_reason","version","created_by","created_at","updated_at","finance_asset_id","finance_asset_version" FROM operational_assets) a ON a.id=w.asset_id AND a.company_id=w.company_id
        LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) b ON b.id=w.branch_id AND b.company_id=w.company_id
        LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) d ON d.id=w.department_id AND d.company_id=w.company_id
        WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status IN ('completed','cancelled')
          AND w.downtime_started_at IS NOT NULL AND w.downtime_ended_at IS NOT NULL
          AND w.downtime_ended_at>w.downtime_started_at AND w.downtime_started_at<? AND w.downtime_ended_at>?
      ), ordered AS (
        SELECT *,max(end_at) OVER(PARTITION BY asset_id ORDER BY start_at,end_at,work_order_id ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING) prior_end FROM raw_intervals
      ), marked AS (
        SELECT *,sum(CASE WHEN prior_end IS NULL OR start_at>prior_end THEN 1 ELSE 0 END) OVER(PARTITION BY asset_id ORDER BY start_at,end_at,work_order_id ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) interval_group FROM ordered
      ), merged AS (
        SELECT asset_id,min(asset_code) asset_code,min(asset_name) asset_name,min(branch_name) branch_name,min(department_name) department_name,
          interval_group,min(start_at) start_at,max(end_at) end_at
        FROM marked GROUP BY asset_id,interval_group
      ), monthly_segments AS (
        SELECT m.*,to_char(month_start,'YYYY-MM') month_label,
          greatest(m.start_at,floor(extract(epoch FROM month_start AT TIME ZONE 'UTC')*1000)::bigint) segment_start,
          least(m.end_at,floor(extract(epoch FROM (month_start+interval '1 month') AT TIME ZONE 'UTC')*1000)::bigint) segment_end
        FROM merged m CROSS JOIN LATERAL generate_series(
          date_trunc('month',to_timestamp(m.start_at/1000.0) AT TIME ZONE 'UTC'),
          date_trunc('month',to_timestamp((m.end_at-1)/1000.0) AT TIME ZONE 'UTC'),interval '1 month'
        ) AS months(month_start)
      )
SELECT COALESCE(s.department_name,'Unassigned') label,sum(segment_end-segment_start)::text value FROM monthly_segments s WHERE segment_end>segment_start GROUP BY 1 ORDER BY 1"#,
        bind_count: 9,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_DEFAULT,
        sql: r#"WITH raw_intervals AS (
        SELECT w.asset_id,w.branch_id,w.department_id,a.code asset_code,a.name asset_name,b.display_name branch_name,d.display_name department_name,
          greatest(w.downtime_started_at,?::bigint) start_at,least(w.downtime_ended_at,?::bigint) end_at,w.id work_order_id
        FROM (SELECT * FROM maintenance_work_orders) w JOIN (SELECT "id","company_id","branch_id","department_id","code","name","category","currency","cost_minor","condition","lifecycle_status","placement","custodian_id","acquired_date","warranty_end","retirement_reason","version","created_by","created_at","updated_at","finance_asset_id","finance_asset_version" FROM operational_assets) a ON a.id=w.asset_id AND a.company_id=w.company_id
        LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) b ON b.id=w.branch_id AND b.company_id=w.company_id
        LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) d ON d.id=w.department_id AND d.company_id=w.company_id
        WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status IN ('completed','cancelled')
          AND w.downtime_started_at IS NOT NULL AND w.downtime_ended_at IS NOT NULL
          AND w.downtime_ended_at>w.downtime_started_at AND w.downtime_started_at<? AND w.downtime_ended_at>?
      ), ordered AS (
        SELECT *,max(end_at) OVER(PARTITION BY asset_id ORDER BY start_at,end_at,work_order_id ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING) prior_end FROM raw_intervals
      ), marked AS (
        SELECT *,sum(CASE WHEN prior_end IS NULL OR start_at>prior_end THEN 1 ELSE 0 END) OVER(PARTITION BY asset_id ORDER BY start_at,end_at,work_order_id ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) interval_group FROM ordered
      ), merged AS (
        SELECT asset_id,min(asset_code) asset_code,min(asset_name) asset_name,min(branch_name) branch_name,min(department_name) department_name,
          interval_group,min(start_at) start_at,max(end_at) end_at
        FROM marked GROUP BY asset_id,interval_group
      ), monthly_segments AS (
        SELECT m.*,to_char(month_start,'YYYY-MM') month_label,
          greatest(m.start_at,floor(extract(epoch FROM month_start AT TIME ZONE 'UTC')*1000)::bigint) segment_start,
          least(m.end_at,floor(extract(epoch FROM (month_start+interval '1 month') AT TIME ZONE 'UTC')*1000)::bigint) segment_end
        FROM merged m CROSS JOIN LATERAL generate_series(
          date_trunc('month',to_timestamp(m.start_at/1000.0) AT TIME ZONE 'UTC'),
          date_trunc('month',to_timestamp((m.end_at-1)/1000.0) AT TIME ZONE 'UTC'),interval '1 month'
        ) AS months(month_start)
      )
SELECT s.month_label label,sum(segment_end-segment_start)::text value FROM monthly_segments s WHERE segment_end>segment_start GROUP BY 1 ORDER BY 1"#,
        bind_count: 9,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_ASSET,
        sql: r#"WITH raw_intervals AS (
        SELECT w.asset_id,w.branch_id,w.department_id,a.code asset_code,a.name asset_name,b.display_name branch_name,d.display_name department_name,
          greatest(w.downtime_started_at,?::bigint) start_at,least(w.downtime_ended_at,?::bigint) end_at,w.id work_order_id
        FROM (WITH asset_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT asset_metric_owned.* FROM maintenance_work_orders asset_metric_owned CROSS JOIN asset_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))) w JOIN (SELECT "id","company_id","branch_id","department_id","code","name","category","currency","cost_minor","condition","lifecycle_status","placement","custodian_id","acquired_date","warranty_end","retirement_reason","version","created_by","created_at","updated_at","finance_asset_id","finance_asset_version" FROM operational_assets) a ON a.id=w.asset_id AND a.company_id=w.company_id
        LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) b ON b.id=w.branch_id AND b.company_id=w.company_id
        LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) d ON d.id=w.department_id AND d.company_id=w.company_id
        WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status IN ('completed','cancelled')
          AND w.downtime_started_at IS NOT NULL AND w.downtime_ended_at IS NOT NULL
          AND w.downtime_ended_at>w.downtime_started_at AND w.downtime_started_at<? AND w.downtime_ended_at>?
      ), ordered AS (
        SELECT *,max(end_at) OVER(PARTITION BY asset_id ORDER BY start_at,end_at,work_order_id ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING) prior_end FROM raw_intervals
      ), marked AS (
        SELECT *,sum(CASE WHEN prior_end IS NULL OR start_at>prior_end THEN 1 ELSE 0 END) OVER(PARTITION BY asset_id ORDER BY start_at,end_at,work_order_id ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) interval_group FROM ordered
      ), merged AS (
        SELECT asset_id,min(asset_code) asset_code,min(asset_name) asset_name,min(branch_name) branch_name,min(department_name) department_name,
          interval_group,min(start_at) start_at,max(end_at) end_at
        FROM marked GROUP BY asset_id,interval_group
      ), monthly_segments AS (
        SELECT m.*,to_char(month_start,'YYYY-MM') month_label,
          greatest(m.start_at,floor(extract(epoch FROM month_start AT TIME ZONE 'UTC')*1000)::bigint) segment_start,
          least(m.end_at,floor(extract(epoch FROM (month_start+interval '1 month') AT TIME ZONE 'UTC')*1000)::bigint) segment_end
        FROM merged m CROSS JOIN LATERAL generate_series(
          date_trunc('month',to_timestamp(m.start_at/1000.0) AT TIME ZONE 'UTC'),
          date_trunc('month',to_timestamp((m.end_at-1)/1000.0) AT TIME ZONE 'UTC'),interval '1 month'
        ) AS months(month_start)
      )
SELECT s.asset_code || ' · ' || s.asset_name label,sum(segment_end-segment_start)::text value FROM monthly_segments s WHERE segment_end>segment_start GROUP BY 1 ORDER BY 1"#,
        bind_count: 12,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_BRANCH,
        sql: r#"WITH raw_intervals AS (
        SELECT w.asset_id,w.branch_id,w.department_id,a.code asset_code,a.name asset_name,b.display_name branch_name,d.display_name department_name,
          greatest(w.downtime_started_at,?::bigint) start_at,least(w.downtime_ended_at,?::bigint) end_at,w.id work_order_id
        FROM (WITH asset_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT asset_metric_owned.* FROM maintenance_work_orders asset_metric_owned CROSS JOIN asset_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))) w JOIN (SELECT "id","company_id","branch_id","department_id","code","name","category","currency","cost_minor","condition","lifecycle_status","placement","custodian_id","acquired_date","warranty_end","retirement_reason","version","created_by","created_at","updated_at","finance_asset_id","finance_asset_version" FROM operational_assets) a ON a.id=w.asset_id AND a.company_id=w.company_id
        LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) b ON b.id=w.branch_id AND b.company_id=w.company_id
        LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) d ON d.id=w.department_id AND d.company_id=w.company_id
        WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status IN ('completed','cancelled')
          AND w.downtime_started_at IS NOT NULL AND w.downtime_ended_at IS NOT NULL
          AND w.downtime_ended_at>w.downtime_started_at AND w.downtime_started_at<? AND w.downtime_ended_at>?
      ), ordered AS (
        SELECT *,max(end_at) OVER(PARTITION BY asset_id ORDER BY start_at,end_at,work_order_id ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING) prior_end FROM raw_intervals
      ), marked AS (
        SELECT *,sum(CASE WHEN prior_end IS NULL OR start_at>prior_end THEN 1 ELSE 0 END) OVER(PARTITION BY asset_id ORDER BY start_at,end_at,work_order_id ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) interval_group FROM ordered
      ), merged AS (
        SELECT asset_id,min(asset_code) asset_code,min(asset_name) asset_name,min(branch_name) branch_name,min(department_name) department_name,
          interval_group,min(start_at) start_at,max(end_at) end_at
        FROM marked GROUP BY asset_id,interval_group
      ), monthly_segments AS (
        SELECT m.*,to_char(month_start,'YYYY-MM') month_label,
          greatest(m.start_at,floor(extract(epoch FROM month_start AT TIME ZONE 'UTC')*1000)::bigint) segment_start,
          least(m.end_at,floor(extract(epoch FROM (month_start+interval '1 month') AT TIME ZONE 'UTC')*1000)::bigint) segment_end
        FROM merged m CROSS JOIN LATERAL generate_series(
          date_trunc('month',to_timestamp(m.start_at/1000.0) AT TIME ZONE 'UTC'),
          date_trunc('month',to_timestamp((m.end_at-1)/1000.0) AT TIME ZONE 'UTC'),interval '1 month'
        ) AS months(month_start)
      )
SELECT COALESCE(s.branch_name,'Company-wide') label,sum(segment_end-segment_start)::text value FROM monthly_segments s WHERE segment_end>segment_start GROUP BY 1 ORDER BY 1"#,
        bind_count: 12,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_DEPARTMENT,
        sql: r#"WITH raw_intervals AS (
        SELECT w.asset_id,w.branch_id,w.department_id,a.code asset_code,a.name asset_name,b.display_name branch_name,d.display_name department_name,
          greatest(w.downtime_started_at,?::bigint) start_at,least(w.downtime_ended_at,?::bigint) end_at,w.id work_order_id
        FROM (WITH asset_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT asset_metric_owned.* FROM maintenance_work_orders asset_metric_owned CROSS JOIN asset_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))) w JOIN (SELECT "id","company_id","branch_id","department_id","code","name","category","currency","cost_minor","condition","lifecycle_status","placement","custodian_id","acquired_date","warranty_end","retirement_reason","version","created_by","created_at","updated_at","finance_asset_id","finance_asset_version" FROM operational_assets) a ON a.id=w.asset_id AND a.company_id=w.company_id
        LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) b ON b.id=w.branch_id AND b.company_id=w.company_id
        LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) d ON d.id=w.department_id AND d.company_id=w.company_id
        WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status IN ('completed','cancelled')
          AND w.downtime_started_at IS NOT NULL AND w.downtime_ended_at IS NOT NULL
          AND w.downtime_ended_at>w.downtime_started_at AND w.downtime_started_at<? AND w.downtime_ended_at>?
      ), ordered AS (
        SELECT *,max(end_at) OVER(PARTITION BY asset_id ORDER BY start_at,end_at,work_order_id ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING) prior_end FROM raw_intervals
      ), marked AS (
        SELECT *,sum(CASE WHEN prior_end IS NULL OR start_at>prior_end THEN 1 ELSE 0 END) OVER(PARTITION BY asset_id ORDER BY start_at,end_at,work_order_id ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) interval_group FROM ordered
      ), merged AS (
        SELECT asset_id,min(asset_code) asset_code,min(asset_name) asset_name,min(branch_name) branch_name,min(department_name) department_name,
          interval_group,min(start_at) start_at,max(end_at) end_at
        FROM marked GROUP BY asset_id,interval_group
      ), monthly_segments AS (
        SELECT m.*,to_char(month_start,'YYYY-MM') month_label,
          greatest(m.start_at,floor(extract(epoch FROM month_start AT TIME ZONE 'UTC')*1000)::bigint) segment_start,
          least(m.end_at,floor(extract(epoch FROM (month_start+interval '1 month') AT TIME ZONE 'UTC')*1000)::bigint) segment_end
        FROM merged m CROSS JOIN LATERAL generate_series(
          date_trunc('month',to_timestamp(m.start_at/1000.0) AT TIME ZONE 'UTC'),
          date_trunc('month',to_timestamp((m.end_at-1)/1000.0) AT TIME ZONE 'UTC'),interval '1 month'
        ) AS months(month_start)
      )
SELECT COALESCE(s.department_name,'Unassigned') label,sum(segment_end-segment_start)::text value FROM monthly_segments s WHERE segment_end>segment_start GROUP BY 1 ORDER BY 1"#,
        bind_count: 12,
        class: PlanClass::Read,
    },
    PlanStatement {
        kind: MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_DEFAULT,
        sql: r#"WITH raw_intervals AS (
        SELECT w.asset_id,w.branch_id,w.department_id,a.code asset_code,a.name asset_name,b.display_name branch_name,d.display_name department_name,
          greatest(w.downtime_started_at,?::bigint) start_at,least(w.downtime_ended_at,?::bigint) end_at,w.id work_order_id
        FROM (WITH asset_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT asset_metric_owned.* FROM maintenance_work_orders asset_metric_owned CROSS JOIN asset_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))) w JOIN (SELECT "id","company_id","branch_id","department_id","code","name","category","currency","cost_minor","condition","lifecycle_status","placement","custodian_id","acquired_date","warranty_end","retirement_reason","version","created_by","created_at","updated_at","finance_asset_id","finance_asset_version" FROM operational_assets) a ON a.id=w.asset_id AND a.company_id=w.company_id
        LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) b ON b.id=w.branch_id AND b.company_id=w.company_id
        LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) d ON d.id=w.department_id AND d.company_id=w.company_id
        WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND (?::text IS NULL OR w.department_id=?) AND w.status IN ('completed','cancelled')
          AND w.downtime_started_at IS NOT NULL AND w.downtime_ended_at IS NOT NULL
          AND w.downtime_ended_at>w.downtime_started_at AND w.downtime_started_at<? AND w.downtime_ended_at>?
      ), ordered AS (
        SELECT *,max(end_at) OVER(PARTITION BY asset_id ORDER BY start_at,end_at,work_order_id ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING) prior_end FROM raw_intervals
      ), marked AS (
        SELECT *,sum(CASE WHEN prior_end IS NULL OR start_at>prior_end THEN 1 ELSE 0 END) OVER(PARTITION BY asset_id ORDER BY start_at,end_at,work_order_id ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) interval_group FROM ordered
      ), merged AS (
        SELECT asset_id,min(asset_code) asset_code,min(asset_name) asset_name,min(branch_name) branch_name,min(department_name) department_name,
          interval_group,min(start_at) start_at,max(end_at) end_at
        FROM marked GROUP BY asset_id,interval_group
      ), monthly_segments AS (
        SELECT m.*,to_char(month_start,'YYYY-MM') month_label,
          greatest(m.start_at,floor(extract(epoch FROM month_start AT TIME ZONE 'UTC')*1000)::bigint) segment_start,
          least(m.end_at,floor(extract(epoch FROM (month_start+interval '1 month') AT TIME ZONE 'UTC')*1000)::bigint) segment_end
        FROM merged m CROSS JOIN LATERAL generate_series(
          date_trunc('month',to_timestamp(m.start_at/1000.0) AT TIME ZONE 'UTC'),
          date_trunc('month',to_timestamp((m.end_at-1)/1000.0) AT TIME ZONE 'UTC'),interval '1 month'
        ) AS months(month_start)
      )
SELECT s.month_label label,sum(segment_end-segment_start)::text value FROM monthly_segments s WHERE segment_end>segment_start GROUP BY 1 ORDER BY 1"#,
        bind_count: 12,
        class: PlanClass::Read,
    },
];

pub fn plan_statement(kind: &str) -> Option<&'static PlanStatement> {
    STATEMENTS.iter().find(|statement| statement.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_kinds_are_unique_and_bounded() {
        assert_eq!(STATEMENTS.len(), 38);
        for (index, statement) in STATEMENTS.iter().enumerate() {
            assert!(statement.kind.starts_with("maintenance_"));
            assert!(STATEMENTS[index + 1..]
                .iter()
                .all(|other| other.kind != statement.kind));
            assert_eq!(statement.sql.matches('?').count(), statement.bind_count);
            assert!(!statement.sql.contains("INSERT"));
            assert!(!statement.sql.contains("DELETE"));
            match statement.class {
                PlanClass::Read => {
                    assert!(
                        statement.sql.starts_with("SELECT ") || statement.sql.starts_with("WITH ")
                    )
                }
                PlanClass::Guard => assert!(statement.sql.starts_with("EXISTS(SELECT 1 FROM ")),
                PlanClass::Write => assert!(statement
                    .sql
                    .starts_with("UPDATE maintenance_work_orders SET ")),
                PlanClass::Lock => assert!(statement.sql.starts_with("LOCK TABLE ")),
            }
            assert_eq!(
                plan_statement(statement.kind).map(|found| found.kind),
                Some(statement.kind)
            );
        }
        assert!(plan_statement("maintenance_rd_missing").is_none());
        assert!(plan_statement("SELECT * FROM maintenance_work_orders").is_none());
    }

    #[test]
    fn statement_bytes_are_pinned_to_the_retired_typescript_compositions() {
        for (kind, length) in [
            (MAINTENANCE_RD_ATTACHMENT_IMAGE, 566usize),
            (MAINTENANCE_RD_WORK_ITEMS, 4147usize),
            (MAINTENANCE_RD_WORK_ASSETS, 713usize),
            (MAINTENANCE_RD_WORK_CONSUMPTIONS, 901usize),
            (MAINTENANCE_RD_WORK_HISTORY, 76usize),
            (MAINTENANCE_RD_WORK_DOWNTIME, 1095usize),
            (MAINTENANCE_RD_PACKAGE_FACTS, 5200usize),
            (MAINTENANCE_GD_ATTACHMENT_WORK, 87usize),
            (MAINTENANCE_WR_ATTACHMENT_WORK_VERSION, 90usize),
            (MAINTENANCE_LK_PACKAGE_SOURCES, 166usize),
            (MAINTENANCE_LK_SETTLEMENT_REFS, 77usize),
            (MAINTENANCE_LK_FINANCE_SOURCES, 102usize),
            (MAINTENANCE_RD_FINANCE_JOURNAL_SOURCES, 1133usize),
            (MAINTENANCE_LK_PURCHASE_SOURCES, 126usize),
            (MAINTENANCE_RD_CALENDAR_FACTS_TRUE, 1653usize),
            (MAINTENANCE_RD_CALENDAR_FACTS_FALSE, 1655usize),
            (MAINTENANCE_RD_CALENDAR_FACTS_SHADOW, 2919usize),
            (MAINTENANCE_RD_CALENDAR_FACTS_ENFORCED, 4816usize),
            (MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_OPEN_BRANCH, 494usize),
            (MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_OPEN_DEPARTMENT, 496usize),
            (MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_OPEN_DEFAULT, 260usize),
            (MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_ENFORCED_BRANCH, 1824usize),
            (MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_ENFORCED_DEPARTMENT, 1826usize),
            (MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_ENFORCED_DEFAULT, 1590usize),
            (MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_OPEN_BRANCH, 471usize),
            (MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_OPEN_DEPARTMENT, 473usize),
            (MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_OPEN_DEFAULT, 238usize),
            (MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_ENFORCED_BRANCH, 1801usize),
            (MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_ENFORCED_DEPARTMENT, 1803usize),
            (MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_ENFORCED_DEFAULT, 1568usize),
            (MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_ASSET, 3029usize),
            (MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_BRANCH, 3029usize),
            (MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_DEPARTMENT, 3031usize),
            (MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_DEFAULT, 3004usize),
            (MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_ASSET, 4359usize),
            (MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_BRANCH, 4359usize),
            (MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_DEPARTMENT, 4361usize),
            (MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_DEFAULT, 4334usize),
        ] {
            let statement = plan_statement(kind).unwrap();
            assert_eq!(statement.sql.len(), length, "{kind}");
        }
        assert_eq!(
            plan_statement(MAINTENANCE_GD_ATTACHMENT_WORK).unwrap().sql,
            "EXISTS(SELECT 1 FROM maintenance_work_orders WHERE id=? AND company_id=? AND version=?)"
        );
        assert_eq!(
            plan_statement(MAINTENANCE_WR_ATTACHMENT_WORK_VERSION).unwrap().sql,
            "UPDATE maintenance_work_orders SET version=version+1,updated_at=? WHERE id=? AND version=?"
        );
        assert_eq!(
            plan_statement(MAINTENANCE_LK_PACKAGE_SOURCES).unwrap().sql,
            "LOCK TABLE maintenance_work_orders,maintenance_work_events,maintenance_preventive_plans,maintenance_preventive_events,maintenance_preventive_occurrences IN SHARE MODE"
        );
        assert_eq!(
            plan_statement(MAINTENANCE_LK_SETTLEMENT_REFS).unwrap().sql,
            "LOCK TABLE maintenance_work_orders,maintenance_preventive_plans IN SHARE MODE"
        );
        assert_eq!(
            plan_statement(MAINTENANCE_LK_FINANCE_SOURCES).unwrap().sql,
            "LOCK TABLE operational_inventory_consumptions,maintenance_work_orders,operational_assets IN SHARE MODE"
        );
        // Byte-identical to the retired TypeScript journal composition
        // (sha256 2cedd9f3f0a17c66a377638267556278a60c0c79c695f3dd7dde751097d539cc).
        assert_eq!(
            plan_statement(MAINTENANCE_RD_FINANCE_JOURNAL_SOURCES).unwrap().sql,
            "SELECT consumption.company_id,consumption.journal_id id\n FROM operational_inventory_consumptions consumption\n JOIN maintenance_work_orders work ON work.id=consumption.source_id AND work.company_id=consumption.company_id AND work.branch_id=consumption.branch_id AND work.department_id IS NOT DISTINCT FROM consumption.department_id\n JOIN operational_assets asset ON asset.id=work.asset_id AND asset.company_id=work.company_id AND asset.branch_id=work.branch_id AND asset.department_id IS NOT DISTINCT FROM work.department_id\n JOIN finance_journals journal ON journal.id=consumption.journal_id AND journal.company_id=consumption.company_id AND journal.source_type='maintenance_parts' AND journal.source_id=consumption.id AND journal.currency=consumption.currency\n WHERE consumption.source_kind='maintenance' AND consumption.source_version<=work.version AND consumption.quantity_milli>0 AND consumption.value_minor>0\n AND (SELECT sum(debit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)=consumption.value_minor AND (SELECT sum(credit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)=consumption.value_minor"
        );
        assert_eq!(
            plan_statement(MAINTENANCE_RD_FINANCE_JOURNAL_SOURCES).unwrap().bind_count,
            0
        );
        assert_eq!(
            plan_statement(MAINTENANCE_RD_FINANCE_JOURNAL_SOURCES).unwrap().class,
            PlanClass::Read
        );
        assert_eq!(
            plan_statement(MAINTENANCE_LK_PURCHASE_SOURCES).unwrap().sql,
            "LOCK TABLE maintenance_work_orders,maintenance_preventive_plans,maintenance_preventive_occurrences IN SHARE ROW EXCLUSIVE MODE"
        );
    }
}
