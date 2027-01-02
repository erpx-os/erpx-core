//! Native-owned Marketing selection-head contract.
//!
//! The shared selection head was the last `SELECT ` literal in the
//! Marketing owner (`adapters/select-head-sql.ts`, r46). Its exact bytes
//! now live in this owner's JSON contract, bound into Rust with
//! `include_str!` and imported by the TypeScript adapter. Callers supply
//! only their closed-variant head and tail fragments; binds, ORDER and
//! lock tails stay at the call sites. The render is a single-pass split
//! around the two tokens, so fragment bytes are never rescanned and every
//! admitted pair emits its original statement byte for byte.
//!
//! Fam3 appends the fixed fragment segments formerly authored inline in
//! seven TypeScript modules (CRM candidate source head, module-membership
//! predicate variants, quoted projection frame, record-scope tuple,
//! purchase-rows variant spec, and the two fixed owner projections) beside
//! `selectHead` in the same contract. TypeScript modules read segments
//! under their existing exported names, so every render stays byte-identical.
//!
//! Fam4 appends the record-purchases scope segments formerly authored
//! inline in `record-purchases.ts`: the EXISTS scope-where template
//! (frame, id, company, visible, history, authority and membership
//! tokens, newline before the authority arm preserved), the per-surface
//! id/company/type descriptors and the relevant source-type list. The
//! TypeScript adapter fills the template tokens under its existing
//! exported names, so every render and bind order stays byte-identical.
//!
//! Fam5 appends the builder-frame segments formerly authored inline in
//! the six head-builder delegates: the point-existence tail, the
//! purchase-union FROM tail and separator, the fixed source-id table
//! list, the materialized clock body frame and now_ms suffix, the
//! clocked report frame prefix and tail, and the EXISTS guard wrapper.
//! The six TypeScript modules fill the contract segments under their
//! existing exported names; `record-purchases.ts` caller strings stay
//! byte-identical.
//!
//! Fam6 appends the native-plan tail frames formerly authored inline in
//! `campaigns.ts`, `marketing.ts`, and `attachment-purchases.ts`: the
//! campaign-exists guard frame, the candidate-point lock tail, and the
//! jsonb source-witness frame. The three TypeScript modules fill the
//! contract segments under their existing exported names and call
//! shapes, so every render and bind list stays byte-identical.
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Native-owned Marketing selection-head contract.
pub const MARKETING_SELECT_HEAD_JSON: &str = include_str!("marketing-select-head.json");

#[derive(Clone, Debug, Deserialize)]
pub struct MarketingSelectHead {
    #[serde(rename = "selectHead")]
    pub select_head: String,
    #[serde(rename = "crmCandidateSourceHead")]
    pub crm_candidate_source_head: String,
    #[serde(rename = "moduleMembershipMember")]
    pub module_membership_member: String,
    #[serde(rename = "moduleMembershipExistsHead")]
    pub module_membership_exists_head: String,
    #[serde(rename = "moduleMembershipAllowedHead")]
    pub module_membership_allowed_head: String,
    #[serde(rename = "moduleMembershipAllowedTail")]
    pub module_membership_allowed_tail: String,
    #[serde(rename = "moduleMembershipAliasPrefix")]
    pub module_membership_alias_prefix: String,
    #[serde(rename = "moduleMembershipAliasFrom")]
    pub module_membership_alias_from: String,
    #[serde(rename = "quotedColumn")]
    pub quoted_column: String,
    #[serde(rename = "columnSeparator")]
    pub column_separator: String,
    #[serde(rename = "projectionFrom")]
    pub projection_from: String,
    #[serde(rename = "recordScopeTuple")]
    pub record_scope_tuple: String,
    #[serde(rename = "recordScopeAuthority")]
    pub record_scope_authority: String,
    #[serde(rename = "purchaseRows")]
    pub purchase_rows: BTreeMap<String, PurchaseRowsSpec>,
    #[serde(rename = "purchaseRowsHead")]
    pub purchase_rows_head: String,
    #[serde(rename = "purchaseRowsFrom")]
    pub purchase_rows_from: String,
    #[serde(rename = "hospitalityCampaignColumns")]
    pub hospitality_campaign_columns: Vec<String>,
    #[serde(rename = "hospitalityCampaignTable")]
    pub hospitality_campaign_table: String,
    #[serde(rename = "lastAuditCampaignCostColumns")]
    pub last_audit_campaign_cost_columns: Vec<String>,
    #[serde(rename = "lastAuditCampaignCostTable")]
    pub last_audit_campaign_cost_table: String,
    #[serde(rename = "recordScopeWhere")]
    pub record_scope_where: String,
    #[serde(rename = "recordScopeSurfaces")]
    pub record_scope_surfaces: BTreeMap<String, RecordScopeSurfaceSpec>,
    #[serde(rename = "relevantSourceTypes")]
    pub relevant_source_types: Vec<String>,
    #[serde(rename = "pointExistsTail")]
    pub point_exists_tail: String,
    #[serde(rename = "purchaseUnionFrom")]
    pub purchase_union_from: String,
    #[serde(rename = "purchaseUnionSeparator")]
    pub purchase_union_separator: String,
    #[serde(rename = "sourceIdTables")]
    pub source_id_tables: Vec<String>,
    #[serde(rename = "clockBodyFrame")]
    pub clock_body_frame: String,
    #[serde(rename = "clockNowMsSuffix")]
    pub clock_now_ms_suffix: String,
    #[serde(rename = "clockedReportFramePrefix")]
    pub clocked_report_frame_prefix: String,
    #[serde(rename = "clockedReportFrameTail")]
    pub clocked_report_frame_tail: String,
    #[serde(rename = "sourceRowGuardFrame")]
    pub source_row_guard_frame: String,
    #[serde(rename = "campaignExistsFrame")]
    pub campaign_exists_frame: String,
    #[serde(rename = "candidatePointLockTail")]
    pub candidate_point_lock_tail: String,
    #[serde(rename = "nativePlanJsonbWitnessFrame")]
    pub native_plan_jsonb_witness_frame: String,
}

/// One closed purchase-rows variant spec held in the shared contract.
#[derive(Clone, Debug, Deserialize)]
pub struct PurchaseRowsSpec {
    pub scope: String,
    pub witness: String,
    pub source: String,
}

/// One closed record-scope surface descriptor held in the shared contract.
#[derive(Clone, Debug, Deserialize)]
pub struct RecordScopeSurfaceSpec {
    pub id: String,
    pub company: String,
    #[serde(rename = "type")]
    pub source_type: String,
}

static HEAD: OnceLock<MarketingSelectHead> = OnceLock::new();

pub fn marketing_select_head() -> &'static MarketingSelectHead {
    HEAD.get_or_init(|| {
        serde_json::from_str(MARKETING_SELECT_HEAD_JSON)
            .expect("marketing select-head SQL contract must be valid JSON")
    })
}

fn fill(template: &str, head: &str, tail: &str) -> String {
    let mut parts = template.split("{head}");
    let before = parts.next().unwrap_or_default();
    let after_head = parts
        .next()
        .expect("marketing select-head contract lost {head}");
    assert!(
        parts.next().is_none(),
        "marketing select-head contract duplicates {head}"
    );
    let mut tail_parts = after_head.split("{tail}");
    let middle = tail_parts.next().unwrap_or_default();
    let after = tail_parts
        .next()
        .expect("marketing select-head contract lost {tail}");
    assert!(
        tail_parts.next().is_none(),
        "marketing select-head contract duplicates {tail}"
    );
    format!("{before}{head}{middle}{tail}{after}")
}

/// Render the shared selection head for one closed-variant head/tail pair.
/// An empty tail renders the head alone, exactly as the retired template
/// literal did.
pub fn render_marketing_select_head(head: &str, tail: &str) -> String {
    fill(&marketing_select_head().select_head, head, tail)
}

/// Segment accessor for one closed purchase-rows variant (`asset`,
/// `candidate`, `campaign`, or `campaign-cost`).
pub fn marketing_purchase_rows(variant: &str) -> Option<&'static PurchaseRowsSpec> {
    marketing_select_head().purchase_rows.get(variant)
}

/// Segment accessor for one closed record-scope surface (`records`,
/// `staff`, or `inbox`).
pub fn marketing_record_scope_surface(surface: &str) -> Option<&'static RecordScopeSurfaceSpec> {
    marketing_select_head().record_scope_surfaces.get(surface)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_is_byte_exact_and_read_only() {
        assert_eq!(MARKETING_SELECT_HEAD_JSON.len(), 4517);
        assert_eq!(marketing_select_head().select_head, "SELECT {head}{tail}");
        let template = &marketing_select_head().select_head;
        for write in [
            "INSERT INTO",
            "DELETE FROM",
            "UPDATE ",
            "FOR UPDATE",
            "FOR SHARE",
            "LOCK TABLE",
            "pg_advisory",
        ] {
            assert!(!template.contains(write), "{write}");
        }
        assert_eq!(template.matches('?').count(), 0);
    }

    /// Byte oracles migrated from the retired TypeScript template literal
    /// in `adapters/select-head-sql.ts`. Renders must keep the exact
    /// pre-move bytes, including the empty-head and empty-tail edges.
    #[test]
    fn renders_the_retired_head_byte_for_byte() {
        assert_eq!(render_marketing_select_head("t", ""), "SELECT t");
        assert_eq!(
            render_marketing_select_head("t", " FROM s WHERE id=?"),
            "SELECT t FROM s WHERE id=?"
        );
        assert_eq!(render_marketing_select_head("", ""), "SELECT ");
        assert_eq!(
            render_marketing_select_head("", " FROM s"),
            "SELECT  FROM s"
        );
        assert_eq!(
            render_marketing_select_head("1", " FROM t WHERE id=?"),
            "SELECT 1 FROM t WHERE id=?"
        );
        assert_eq!(
            render_marketing_select_head("a,b", " FROM t"),
            "SELECT a,b FROM t"
        );
    }

    /// Fragment bytes are substituted once and never rescanned: a token
    /// spelled inside a fragment stays literal, matching the retired
    /// template literal for every input.
    #[test]
    fn fragments_are_never_rescanned() {
        assert_eq!(
            render_marketing_select_head("{tail}", "X"),
            "SELECT {tail}X"
        );
        assert_eq!(
            render_marketing_select_head("a{head}b", "{head}"),
            "SELECT a{head}b{head}"
        );
        assert_eq!(
            render_marketing_select_head("{head}{tail}", ""),
            "SELECT {head}{tail}"
        );
    }

    #[test]
    fn renders_leave_no_placeholder_tokens() {
        for sql in [
            render_marketing_select_head("t", ""),
            render_marketing_select_head("t", " FROM s WHERE id=?"),
            render_marketing_select_head("1", " FROM t WHERE id=?"),
        ] {
            assert!(!sql.contains('{'), "{sql}");
            assert!(!sql.contains('}'), "{sql}");
            assert!(sql.starts_with("SELECT "));
        }
    }

    /// Fam3 segments: every fixed fragment formerly authored inline in the
    /// seven TypeScript modules is pinned byte for byte in the contract.
    #[test]
    fn fam3_segments_are_byte_exact() {
        let c = marketing_select_head();
        assert_eq!(
            c.crm_candidate_source_head,
            "candidate.* FROM marketing_lead_candidates candidate\n JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version\n JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'\n JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'\n WHERE length(trim(candidate.consent_evidence))>=3"
        );
        assert_eq!(
            c.module_membership_member,
            "(jsonb_array_length({prefix}modules_json::jsonb)=0 OR {prefix}modules_json::jsonb @> jsonb_build_array('marketing'::text))"
        );
        assert_eq!(
            c.module_membership_exists_head,
            "1 FROM assignments{from} WHERE {prefix}id=? AND {member}"
        );
        assert_eq!(c.module_membership_allowed_head, "{member} allowed ");
        assert_eq!(
            c.module_membership_allowed_tail,
            "FROM assignments WHERE id=?"
        );
        assert_eq!(c.module_membership_alias_prefix, "{alias}.");
        assert_eq!(c.module_membership_alias_from, " {alias}");
        assert_eq!(c.quoted_column, "\"{column}\"");
        assert_eq!(c.column_separator, ",");
        assert_eq!(c.projection_from, " FROM {table}");
        assert_eq!(
            c.record_scope_tuple,
            "{source}.company_id,COALESCE({source}.branch_id,?::text) branch_id,COALESCE({source}.department_id,?::text) department_id"
        );
        assert_eq!(c.record_scope_authority, "({scope}) {authority}");
        assert_eq!(
            c.purchase_rows_head,
            "{id}.id,{id}.company_id,{scope},{witness} witness"
        );
        assert_eq!(c.purchase_rows_from, " FROM {source}");
        let asset = marketing_purchase_rows("asset").expect("asset spec");
        assert_eq!(asset.scope, "NULL::text branch_id,NULL::text department_id");
        assert_eq!(
            asset.witness,
            "(to_jsonb(asset)-'status'-'reviewed_by'-'version'-'updated_at')"
        );
        assert_eq!(asset.source, "marketing_assets asset");
        let candidate = marketing_purchase_rows("candidate").expect("candidate spec");
        assert_eq!(
            candidate.scope,
            "candidate.branch_id,candidate.department_id"
        );
        assert_eq!(
            candidate.witness,
            "(to_jsonb(candidate)-'status'-'crm_lead_id'-'reviewed_by'-'version'-'updated_at')"
        );
        assert_eq!(candidate.source, "({candidateSources}) candidate");
        let campaign = marketing_purchase_rows("campaign").expect("campaign spec");
        assert_eq!(
            campaign.scope,
            "NULL::text branch_id,NULL::text department_id"
        );
        assert_eq!(campaign.witness, "to_jsonb(campaign)");
        assert_eq!(campaign.source, "marketing_campaigns campaign");
        let cost = marketing_purchase_rows("campaign-cost").expect("cost spec");
        assert_eq!(cost.scope, "NULL::text branch_id,NULL::text department_id");
        assert_eq!(cost.witness, "to_jsonb(cost)");
        assert_eq!(
            cost.source,
            "marketing_campaign_costs cost JOIN marketing_campaigns campaign ON campaign.id=cost.campaign_id AND campaign.company_id=cost.company_id"
        );
        assert!(marketing_purchase_rows("unknown").is_none());
        assert_eq!(
            c.hospitality_campaign_columns.join(","),
            "id,company_id,code,name,created_by,created_at,version"
        );
        assert_eq!(c.hospitality_campaign_table, "marketing_campaigns");
        assert_eq!(
            c.last_audit_campaign_cost_columns.join(","),
            "id,company_id,campaign_id,journal_line_id,evidence,reviewed_by,created_at"
        );
        assert_eq!(c.last_audit_campaign_cost_table, "marketing_campaign_costs");
    }

    /// Fam4 segments: the record-purchases scope-where template, the
    /// per-surface descriptors and the relevant source-type list.
    #[test]
    fn fam4_segments_are_byte_exact() {
        let c = marketing_select_head();
        assert_eq!(
            c.record_scope_where,
            "EXISTS({frame}marketing_source.id={id} AND marketing_source.company_id={company} AND {visible} AND (marketing_source.branch_id IS NULL OR ?::text IS NULL OR marketing_source.branch_id=?) AND (marketing_source.department_id IS NULL OR ?::text IS NULL OR marketing_source.department_id=?) AND {history}\n AND {authority} AND EXISTS({member}))"
        );
        let records = marketing_record_scope_surface("records").expect("records spec");
        assert_eq!(records.id, "workspace_records.id");
        assert_eq!(records.company, "workspace_records.company_id");
        assert_eq!(records.source_type, "e.source_type");
        let staff = marketing_record_scope_surface("staff").expect("staff spec");
        assert_eq!(staff.id, "staff_notifications.record_id");
        assert_eq!(staff.company, "staff_notifications.company_id");
        assert_eq!(staff.source_type, "staff_notifications.record_type");
        let inbox = marketing_record_scope_surface("inbox").expect("inbox spec");
        assert_eq!(inbox.id, "e.source_id");
        assert_eq!(inbox.company, "e.company_id");
        assert_eq!(inbox.source_type, "e.source_type");
        assert!(marketing_record_scope_surface("unknown").is_none());
        assert_eq!(
            c.relevant_source_types.join(","),
            "marketing_asset,marketing_candidate,marketing_campaign,marketing_campaign_cost"
        );
    }

    /// Fam5 segments: the builder-frame bytes formerly authored inline
    /// in the six head-builder delegate modules.
    #[test]
    fn fam5_segments_are_byte_exact() {
        let c = marketing_select_head();
        assert_eq!(c.point_exists_tail, " FROM{gap}{source} WHERE {where}");
        assert_eq!(c.purchase_union_from, " FROM {from}");
        assert_eq!(c.purchase_union_separator, " UNION ALL ");
        assert_eq!(
            c.source_id_tables.join(","),
            "marketing_assets,marketing_lead_candidates,marketing_campaigns,marketing_campaign_costs"
        );
        assert_eq!(c.clock_body_frame, "{gap}({body})");
        assert_eq!(c.clock_now_ms_suffix, " now_ms");
        assert_eq!(
            c.clocked_report_frame_prefix,
            "WITH {clock} AS MATERIALIZED{body} "
        );
        assert_eq!(
            c.clocked_report_frame_tail,
            " FROM ({source}) {alias} CROSS JOIN {clock} WHERE "
        );
        assert_eq!(c.source_row_guard_frame, "EXISTS({guard})");
    }

    /// Fam6 segments: the native-plan tail frames formerly authored
    /// inline in `campaigns.ts`, `marketing.ts`, and
    /// `attachment-purchases.ts`.
    #[test]
    fn fam6_segments_are_byte_exact() {
        let c = marketing_select_head();
        assert_eq!(c.campaign_exists_frame, "EXISTS({plan})");
        assert_eq!(c.candidate_point_lock_tail, "FOR UPDATE");
        assert_eq!(
            c.native_plan_jsonb_witness_frame,
            "({plan})::jsonb=?::jsonb"
        );
    }
}
