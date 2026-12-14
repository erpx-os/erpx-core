//! Native-owned Workflow read-fragment contract (owner tail).
//!
//! The remaining Workflow TypeScript statement tokens were fixed assertion,
//! shared-renderer and cross-owner projection fragments, not standalone caller
//! reads. Their exact bytes live in this owner's consts and builders below;
//! the TypeScript consumers keep the same exported consts and builders with
//! identical bytes. Every statement still prepares, binds and executes in
//! its original caller unit.
//!
//! Trusted substitutions (never SQL statements):
//! - `{table}` / `{tail}`: closed table choice and caller-owned predicate for
//!   the shared table-exists guard.
//! - `{expr}`: closed `erpx_json_each` expression.
//! - `{kind}`, `{alias}`, `{user}`, `{active}`: closed approval identity inputs.
//! - `{index}`: the fixed approval-index subquery below.
//! - `{role}`: `participantRoleCheck`, or empty when no assignment is active.
//!
//! Cross-owner projection contracts stay substituted by their owning package;
//! no owner projection is copied into this contract:
//! - `{union}` (local renderer): `ast.approver_user_id user_id UNION SELECT
//!   value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))`.
//! - `participantRoleCheck.{from}`: server-identity_access
//!   `approval_participant_projection_assignments_aa_from` (`FROM (SELECT ... FROM
//!   assignments) aa`).
//! - `orderFulfilledExists.{from}`: server-commerce
//!   `flow_routing_commerce_fulfillments_f_from` (`FROM (SELECT ... FROM
//!   commerce_fulfillments) f`); the finance journal join remains a separate
//!   server-finance projection appended by the caller.
//! - `payrollPaymentBatch.{from}`: server-people_payroll
//!   `flow_routing_hr_payment_batches_from` (`FROM (SELECT ... FROM
//!   hr_payment_batches) hr_payment_batches`).
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Closed read fragments, byte-identical to the retired JSON contract.
pub const SELECT_HEAD: &str = "SELECT ";
pub const APPROVAL_INSTANCES: &str = r#"SELECT "id","company_id","branch_id","department_id","record_type","record_id","phase","cycle","requester_user_id","assignee_user_id","state","current_step","blocked_reason","version","created_at","updated_at","insertion_order" FROM approval_instances"#;
pub const APPROVAL_STEPS: &str = r#"SELECT "id","instance_id","ordinal","approver_user_id","authority","state","approver_pool_json","required_role","stage","route_snapshot_json" FROM approval_steps"#;
pub const AUDIT_EVENTS: &str = r#"SELECT "id","command_id","actor_id","assignment_id","action","record_type","record_id","record_version","purpose","created_at","authority_json" FROM audit_events"#;
pub const APPROVAL_DECISIONS: &str = r#"SELECT "id","instance_id","step_id","action","actor_user_id","previous_approver_user_id","approver_user_id","reason","reviewed_version","command_id","created_at","authority_json","insertion_order" FROM approval_decisions"#;
pub const APPROVAL_INSTANCE_STATE_PREFIX: &str =
    "EXISTS(SELECT 1 FROM approval_instances WHERE id=? AND version=? AND state='";
pub const PENDING_INSTANCE_AND_STEP: &str = "EXISTS(SELECT 1 FROM approval_instances WHERE id=? AND version=? AND state='pending' AND current_step=?) AND EXISTS(SELECT 1 FROM approval_steps WHERE id=? AND ";
pub const NO_APPROVAL_STEP_EXISTS: &str = "NOT EXISTS(SELECT 1 FROM approval_steps";
pub const FLOW_DEFAULTS_MAX_REVISION: &str = "SELECT COALESCE(MAX(revision),0)";
pub const APPROVAL_INDEX: &str = "(SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY insertion_order DESC LIMIT 1)";
pub const FINANCE_SOURCE_REVISION: &str = "(SELECT count(*) FROM command_receipts WHERE authority_json::jsonb->>'companyId'=? AND (operation LIKE 'finance.%' OR operation LIKE 'commerce.%' OR operation LIKE 'expense.%' OR operation LIKE 'pms.%' OR operation LIKE 'people.payroll.%') AND operation NOT LIKE 'finance.ai.%' AND operation NOT LIKE 'expense.ai.%')";
pub const PAYROLL_CANCELLATION_FLOW_ROUTES_FROM: &str = r#"FROM (SELECT "company_id","kind","record_id","version","defaults_revision","steps_json","created_at" FROM flow_routes) f"#;
pub const PEOPLE_LIFECYCLE_COMMAND_RECEIPTS_FROM: &str = r#"FROM (SELECT "command_id","operation","actor_id","request_hash","record_id","result_json","created_at","authority_json" FROM command_receipts) command_receipts"#;

/// Placeholder templates for the builder fragments, byte-identical to the
/// retired JSON contract values.
pub const TABLE_EXISTS_GUARD: &str = "EXISTS(SELECT 1 FROM {table} WHERE {tail}";
pub const JSON_EACH: &str = "SELECT value FROM erpx_json_each({expr})";
pub const PARTICIPANT: &str = "EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='{kind}' AND ai.record_id={alias}.id AND ai.company_id={alias}.company_id AND EXISTS(SELECT 1 FROM ({union}) participant WHERE iam_same_person(participant.user_id,{user},ai.company_id)){role})";
pub const PARTICIPANT_ROLE_CHECK: &str = " AND (ast.state IN ('approved','rejected') OR ast.stage='department_approval' AND jsonb_exists(ast.route_snapshot_json::jsonb,'departmentPolicyVersion') OR ast.stage='hr_approval' AND ast.route_snapshot_json::jsonb->>'appointedPersonId' IS NOT NULL OR EXISTS(SELECT 1 {from} WHERE aa.id={active} AND iam_role_allows(aa.role,aa.company_id,'workflow.'||COALESCE(ast.required_role,CASE WHEN ast.authority IN ('named','department') THEN 'people_manager' ELSE ast.authority END)) AND aa.company_id=ai.company_id AND (aa.scope_kind='holding' OR aa.scope_kind='branch' AND aa.scope_node_id=ai.branch_id OR aa.scope_kind='department' AND aa.scope_node_id=ai.department_id)))";
pub const ORDER_FULFILLED_EXISTS: &str = "WHEN d.state='fulfilled' AND EXISTS(SELECT 1 {from} ";
pub const EXPENSE_POLICY_EXISTS: &str = "EXISTS(SELECT 1 FROM approval_steps s JOIN approval_instances i ON i.id=s.instance_id WHERE i.record_type='expense' AND i.record_id=d.id AND i.company_id=d.company_id AND s.ordinal={index} AND jsonb_exists(s.route_snapshot_json::jsonb,'departmentPolicyVersion'))";
pub const PAYROLL_PAYMENT_BATCH: &str = "(SELECT CASE status WHEN 'draft' THEN 'payment_draft' WHEN 'approved' THEN 'payment_approved' WHEN 'exported' THEN 'payment_exported' WHEN 'partially_settled' THEN 'payment_partially_settled' WHEN 'settled' THEN 'payment_settled' ELSE 'posted' END {from} ";

/// Render the shared table-exists guard for a closed table and caller tail.
pub fn table_exists_guard(table: &str, tail: &str) -> String {
    TABLE_EXISTS_GUARD
        .replace("{table}", table)
        .replace("{tail}", tail)
}

/// Render the closed `erpx_json_each` expansion for a caller expression.
pub fn json_each(expr: &str) -> String {
    JSON_EACH.replace("{expr}", expr)
}

/// Render the participant EXISTS span; `role` is the role-check span or empty.
pub fn participant(kind: &str, alias: &str, user: &str, union: &str, role: &str) -> String {
    PARTICIPANT
        .replace("{kind}", kind)
        .replace("{alias}", alias)
        .replace("{user}", user)
        .replace("{union}", union)
        .replace("{role}", role)
}

/// Render the participant role-check span for a cross-owner `from` span.
pub fn participant_role_check(from: &str, active: &str) -> String {
    PARTICIPANT_ROLE_CHECK
        .replace("{from}", from)
        .replace("{active}", active)
}

/// Render the order-fulfilled EXISTS head for a cross-owner `from` span.
pub fn order_fulfilled_exists(from: &str) -> String {
    ORDER_FULFILLED_EXISTS.replace("{from}", from)
}

/// Render the expense-policy EXISTS span for the fixed approval-index span.
pub fn expense_policy_exists(index: &str) -> String {
    EXPENSE_POLICY_EXISTS.replace("{index}", index)
}

/// Render the payroll payment-batch subquery head for a cross-owner `from`.
pub fn payroll_payment_batch(from: &str) -> String {
    PAYROLL_PAYMENT_BATCH.replace("{from}", from)
}

/// Every fixed Workflow read fragment, keyed exactly as the retired JSON
/// contract import read it. Closed keys serve their const; placeholder keys
/// serve their template so existing lookup callers substitute as before.
pub fn fragments() -> &'static BTreeMap<String, String> {
    static FRAGMENTS: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    FRAGMENTS.get_or_init(|| {
        [
            ("selectHead", SELECT_HEAD),
            ("tableExistsGuard", TABLE_EXISTS_GUARD),
            ("jsonEach", JSON_EACH),
            ("approvalInstances", APPROVAL_INSTANCES),
            ("approvalSteps", APPROVAL_STEPS),
            ("auditEvents", AUDIT_EVENTS),
            ("approvalDecisions", APPROVAL_DECISIONS),
            (
                "approvalInstanceStatePrefix",
                APPROVAL_INSTANCE_STATE_PREFIX,
            ),
            ("pendingInstanceAndStep", PENDING_INSTANCE_AND_STEP),
            ("noApprovalStepExists", NO_APPROVAL_STEP_EXISTS),
            ("participant", PARTICIPANT),
            ("participantRoleCheck", PARTICIPANT_ROLE_CHECK),
            ("orderFulfilledExists", ORDER_FULFILLED_EXISTS),
            ("flowDefaultsMaxRevision", FLOW_DEFAULTS_MAX_REVISION),
            ("approvalIndex", APPROVAL_INDEX),
            ("expensePolicyExists", EXPENSE_POLICY_EXISTS),
            ("payrollPaymentBatch", PAYROLL_PAYMENT_BATCH),
            ("financeSourceRevision", FINANCE_SOURCE_REVISION),
            (
                "payrollCancellationFlowRoutesFrom",
                PAYROLL_CANCELLATION_FLOW_ROUTES_FROM,
            ),
            (
                "peopleLifecycleCommandReceiptsFrom",
                PEOPLE_LIFECYCLE_COMMAND_RECEIPTS_FROM,
            ),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
    })
}

/// One fixed fragment, or `None` for an unknown key.
pub fn fragment(key: &str) -> Option<&'static str> {
    fragments().get(key).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn digest(value: &str) -> String {
        format!("{:x}", Sha256::digest(value.as_bytes()))
    }

    /// Byte oracles captured from the retired TypeScript literals before the
    /// read-fragment contract moved them into this owner file.
    #[test]
    fn contract_is_byte_exact_to_the_retired_typescript_tokens() {
        let expected = [
            (
                "selectHead",
                "976e3c585c9435e5846708abb0cdf6cb9cb4ce733ddfe7924fd29b6e43141ddb",
                7,
                0,
            ),
            (
                "tableExistsGuard",
                "4e35fec929aa42bf7155c9a03e7e0632614841ba3a09b22cf40a620ba405b95e",
                41,
                0,
            ),
            (
                "jsonEach",
                "a0dac20155c06addc155ecf0cc352a67c453256ce94c82d4a19c931bd8ad8b3d",
                40,
                0,
            ),
            (
                "approvalInstances",
                "0ead25b9add24af95a1dbed3c02b4765ee85c4948b1e86d9c981ccce8170fbfe",
                251,
                0,
            ),
            (
                "approvalSteps",
                "8ef0cce32ed76153265573b847df84d734e1d1cae633c5e129899479d8ed5cd0",
                161,
                0,
            ),
            (
                "auditEvents",
                "b2cb1c386524f7cc7b2a821639165f1e3b1174b4aee3b1abf4044668b74e34bd",
                161,
                0,
            ),
            (
                "approvalDecisions",
                "2ea420e0cfd5d4ee44a434b794bcda4eec8e536734d586c07a81e074d03c4081",
                220,
                0,
            ),
            (
                "approvalInstanceStatePrefix",
                "bd81d7afd58ef3e0724e31ae6b80aa63fb509332eb2e84b8a870a263737fa425",
                76,
                2,
            ),
            (
                "pendingInstanceAndStep",
                "4ec2791843403261db2a55cb5b152f4ae22e6ffdd933bedf16178c24296a9903",
                160,
                4,
            ),
            (
                "noApprovalStepExists",
                "229084d5029d20e74ab83d16ef5384883a2356b225c2abe78d4d6b648551baae",
                39,
                0,
            ),
            (
                "participant",
                "76fac731a6bf439305e45d18131fbcfb30a3d752a98d33f1902dc3ad9eb183b6",
                305,
                0,
            ),
            (
                "participantRoleCheck",
                "1eca9519dfe30f53e183c5b38fef98fc3f291f9d720a2f5963b531bbc87b0c57",
                666,
                0,
            ),
            (
                "orderFulfilledExists",
                "8c2615e1a97bfa79530badbfde9dbb483a7dcc34611516d6538087703af5467c",
                52,
                0,
            ),
            (
                "flowDefaultsMaxRevision",
                "347395e653aa35d75b24906ef1a31338a0e8fdaa5c3eead29ada02a3cbd16d1f",
                32,
                0,
            ),
            (
                "approvalIndex",
                "3d7d9d3456bd774c813c84322b5168984518d187c20c19f7e8e17dbe604de721",
                132,
                0,
            ),
            (
                "expensePolicyExists",
                "d17b321b24d006fa0cbd8c6ef036e2af42b33a5621bc683f8ac28861a7d39519",
                262,
                0,
            ),
            (
                "payrollPaymentBatch",
                "2a8aebed131f5f41f738fd2bb9990739fc7186d7a432b33baf7918cdc5e6c4ff",
                255,
                0,
            ),
            (
                "financeSourceRevision",
                "42dd5c64614ccc6ffee4486464e43775ecac48015e4bba59124eccba2faeaadc",
                316,
                1,
            ),
            (
                "payrollCancellationFlowRoutesFrom",
                "2dd40b31ce9f7af5581a9ab7f6c56804c0ec11e2b01d43673da13c9bc416d2b9",
                120,
                0,
            ),
            (
                "peopleLifecycleCommandReceiptsFrom",
                "997135dc314cc6b9702482d0a85f240c573e6906612a2bc4619f2e3e3e2a776b",
                159,
                0,
            ),
        ];
        assert_eq!(fragments().len(), expected.len());
        for (key, hash, len, binds) in expected {
            let sql = fragment(key).unwrap_or_else(|| panic!("missing fragment {key}"));
            assert_eq!(sql.len(), len, "{key} length");
            assert_eq!(digest(sql), hash, "{key} digest");
            assert_eq!(sql.matches('?').count(), binds, "{key} binds");
        }
        assert!(fragment("unknown").is_none());
    }

    /// Fragments stay read-only and only expose the documented trusted tokens.
    #[test]
    fn contract_is_read_only_and_placeholder_exact() {
        const ALLOWED: &[&str] = &[
            "{table}", "{tail}", "{expr}", "{kind}", "{alias}", "{union}", "{user}", "{role}",
            "{from}", "{active}", "{index}",
        ];
        for (key, sql) in fragments() {
            let upper = sql.to_ascii_uppercase();
            for forbidden in [
                "INSERT INTO",
                "DELETE FROM",
                "UPDATE ",
                "RETURNING",
                "FOR UPDATE",
                "FOR SHARE",
                "LOCK TABLE",
                "PG_ADVISORY",
                ";",
            ] {
                assert!(!upper.contains(forbidden), "{key} contains {forbidden}");
            }
            let mut rest = sql.as_str();
            while let Some(start) = rest.find('{') {
                let end = rest[start..]
                    .find('}')
                    .map(|offset| start + offset)
                    .unwrap_or_else(|| panic!("{key} has an unclosed placeholder"));
                let token = &rest[start..=end];
                assert!(
                    ALLOWED.contains(&token),
                    "{key} has unexpected token {token}"
                );
                rest = &rest[end + 1..];
            }
        }
        assert_eq!(fragment("selectHead"), Some("SELECT "));
        assert_eq!(
            fragment("tableExistsGuard"),
            Some("EXISTS(SELECT 1 FROM {table} WHERE {tail}")
        );
        assert_eq!(
            fragment("jsonEach"),
            Some("SELECT value FROM erpx_json_each({expr})")
        );
    }

    /// Cross-owner projections are substituted by their owning package; the
    /// contract records only the placeholder and never a copied projection.
    #[test]
    fn cross_owner_projection_contracts_are_not_copied() {
        for key in [
            "participantRoleCheck",
            "orderFulfilledExists",
            "payrollPaymentBatch",
        ] {
            assert!(
                fragment(key).expect(key).contains("{from}"),
                "{key} must keep its cross-owner {{from}} contract"
            );
        }
        for copied in [
            r#"FROM (SELECT "id","user_id","role""#,
            r#"FROM (SELECT "id","order_id""#,
            r#"FROM (SELECT "id","company_id","source_type""#,
            r#"FROM (SELECT "id","company_id","actor_id""#,
        ] {
            assert!(
                !fragments().values().any(|value| value.contains(copied)),
                "contract copied a cross-owner projection: {copied}"
            );
        }
        assert!(
            fragment("participant")
                .expect("participant")
                .contains("{union}")
        );
        assert!(
            fragment("participant")
                .expect("participant")
                .contains("{role}")
        );
        assert!(
            fragment("expensePolicyExists")
                .expect("expense")
                .contains("{index}")
        );
    }

    /// Builders render their templates byte-identically for the same inputs
    /// the retired split-and-join chains supplied, in brace order.
    #[test]
    fn builders_render_the_templates() {
        assert_eq!(table_exists_guard("{table}", "{tail}"), TABLE_EXISTS_GUARD);
        assert_eq!(json_each("{expr}"), JSON_EACH);
        assert_eq!(
            participant("{kind}", "{alias}", "{user}", "{union}", "{role}"),
            PARTICIPANT
        );
        assert_eq!(
            participant_role_check("{from}", "{active}"),
            PARTICIPANT_ROLE_CHECK
        );
        assert_eq!(order_fulfilled_exists("{from}"), ORDER_FULFILLED_EXISTS);
        assert_eq!(expense_policy_exists("{index}"), EXPENSE_POLICY_EXISTS);
        assert_eq!(payroll_payment_batch("{from}"), PAYROLL_PAYMENT_BATCH);
        assert_eq!(
            table_exists_guard("flow_routes", "company_id=? AND version=?)"),
            "EXISTS(SELECT 1 FROM flow_routes WHERE company_id=? AND version=?)"
        );
        // Real caller inputs render in brace order (kind, alias, user, union, role).
        assert_eq!(
            participant(
                "leave",
                "d",
                "?",
                "ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))",
                "",
            ),
            "EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='leave' AND ai.record_id=d.id AND ai.company_id=d.company_id AND EXISTS(SELECT 1 FROM (ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,?,ai.company_id)))"
        );
        assert_eq!(
            expense_policy_exists(APPROVAL_INDEX),
            EXPENSE_POLICY_EXISTS.replace("{index}", APPROVAL_INDEX)
        );
        assert!(
            payroll_payment_batch("FROM hr_payment_batches")
                .ends_with("END FROM hr_payment_batches ")
        );
    }
}
