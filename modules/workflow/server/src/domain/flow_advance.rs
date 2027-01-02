//! Rust-owned SQL for advancing a Flow event after a workflow command.
//!
//! The TypeScript adapter plans the per-kind statement through the wave3
//! wire ([`FLOW_ADVANCE_KIND`]) and executes it on the caller transaction so
//! command, guards, receipt and after-effects stay in one serializable unit.
//! The state and recipient CASE expressions below are the Rust successors for
//! the adapter assembly; tests pin their bytes against independent digests.
#[cfg(test)]
pub const KINDS: &[&str] = &[
    "expense",
    "leave",
    "staff_task",
    "request",
    "stock_count",
    "transfer",
    "order",
    "invoice",
    "journal",
    "payroll",
    "record",
];

/// Wave3 wire kind for the flow-advance effect, planned at system scope.
/// Binds: kind, command key, company id, record id.
pub const FLOW_ADVANCE_KIND: &str = "wf_flow_flowaftereffects";

/// Exact per-kind UPDATE statement. Binds: kind, command key, company id, record id.
pub fn flow_advance_sql(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "expense" => {
            r#"UPDATE flow_events e SET next_step_key=(CASE WHEN d.workflow_stage='department_approval' AND EXISTS(SELECT 1 FROM approval_steps s JOIN approval_instances i ON i.id=s.instance_id WHERE i.record_type='expense' AND i.record_id=d.id AND i.company_id=d.company_id AND i.id=(SELECT id FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id AND record_type='expense' ORDER BY insertion_order DESC LIMIT 1) AND s.ordinal=(SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id AND record_type='expense' ORDER BY insertion_order DESC LIMIT 1) AND jsonb_exists(s.route_snapshot_json::jsonb,'departmentPolicyVersion')) THEN 'department_approval_' || ((SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id AND record_type='expense' ORDER BY insertion_order DESC LIMIT 1))::text WHEN d.workflow_version=2 THEN d.workflow_stage ELSE CASE d.status WHEN 'in_review' THEN 'department_approval' WHEN 'approved' THEN 'gl_posting' WHEN 'posted' THEN 'payment' WHEN 'rejected' THEN 'draft' ELSE d.status END END),next_user_id=(r.steps_json::jsonb -> (CASE WHEN d.workflow_stage='department_approval' AND EXISTS(SELECT 1 FROM approval_steps s JOIN approval_instances i ON i.id=s.instance_id WHERE i.record_type='expense' AND i.record_id=d.id AND i.company_id=d.company_id AND i.id=(SELECT id FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id AND record_type='expense' ORDER BY insertion_order DESC LIMIT 1) AND s.ordinal=(SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id AND record_type='expense' ORDER BY insertion_order DESC LIMIT 1) AND jsonb_exists(s.route_snapshot_json::jsonb,'departmentPolicyVersion')) THEN 'department_approval_' || ((SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id AND record_type='expense' ORDER BY insertion_order DESC LIMIT 1))::text WHEN d.workflow_version=2 THEN d.workflow_stage ELSE CASE d.status WHEN 'in_review' THEN 'department_approval' WHEN 'approved' THEN 'gl_posting' WHEN 'posted' THEN 'payment' WHEN 'rejected' THEN 'draft' ELSE d.status END END) ->> 'primaryUserId') FROM finance_expenses d JOIN flow_routes r ON r.company_id=d.company_id AND r.kind=? AND r.record_id=d.id WHERE e.command_id=? AND d.company_id=? AND d.id=? AND e.next_step_key IS NULL"#
        }
        "invoice" => {
            r#"UPDATE flow_events e SET next_step_key=(CASE WHEN d.status='partially_paid' THEN 'posted' ELSE d.status END),next_user_id=(r.steps_json::jsonb -> (CASE WHEN d.status='partially_paid' THEN 'posted' ELSE d.status END) ->> 'primaryUserId') FROM finance_invoices d JOIN flow_routes r ON r.company_id=d.company_id AND r.kind=? AND r.record_id=d.id WHERE e.command_id=? AND d.company_id=? AND d.id=? AND e.next_step_key IS NULL"#
        }
        "journal" => {
            r#"UPDATE flow_events e SET next_step_key=(d.status),next_user_id=(r.steps_json::jsonb -> (d.status) ->> 'primaryUserId') FROM finance_journals d JOIN flow_routes r ON r.company_id=d.company_id AND r.kind=? AND r.record_id=d.id WHERE e.command_id=? AND d.company_id=? AND d.id=? AND e.next_step_key IS NULL"#
        }
        "leave" => {
            r#"UPDATE flow_events e SET next_step_key=(CASE WHEN d.state='pending_approval' THEN 'approval_' || ((SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY insertion_order DESC LIMIT 1))::text ELSE d.state END),next_user_id=(r.steps_json::jsonb -> (CASE WHEN d.state='pending_approval' THEN 'approval_' || ((SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY insertion_order DESC LIMIT 1))::text ELSE d.state END) ->> 'primaryUserId') FROM leave_requests d JOIN flow_routes r ON r.company_id=d.company_id AND r.kind=? AND r.record_id=d.id WHERE e.command_id=? AND d.company_id=? AND d.id=? AND e.next_step_key IS NULL"#
        }
        "order" => {
            r#"UPDATE flow_events e SET next_step_key=(CASE WHEN d.state='partially_fulfilled' THEN 'confirmed' WHEN d.state='fulfilled' AND EXISTS(SELECT 1 FROM (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=f.journal_id WHERE f.order_id=d.id AND j.status IN ('draft','in_review')) THEN 'stock_gl' WHEN d.state='fulfilled' AND EXISTS(SELECT 1 FROM (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f WHERE f.order_id=d.id AND f.invoice_id IS NULL) THEN 'invoicing' ELSE d.state END),next_user_id=(r.steps_json::jsonb -> (CASE WHEN d.state='partially_fulfilled' THEN 'confirmed' WHEN d.state='fulfilled' AND EXISTS(SELECT 1 FROM (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=f.journal_id WHERE f.order_id=d.id AND j.status IN ('draft','in_review')) THEN 'stock_gl' WHEN d.state='fulfilled' AND EXISTS(SELECT 1 FROM (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f WHERE f.order_id=d.id AND f.invoice_id IS NULL) THEN 'invoicing' ELSE d.state END) ->> 'primaryUserId') FROM commerce_orders d JOIN flow_routes r ON r.company_id=d.company_id AND r.kind=? AND r.record_id=d.id WHERE e.command_id=? AND d.company_id=? AND d.id=? AND e.next_step_key IS NULL"#
        }
        "payroll" => {
            r#"UPDATE flow_events e SET next_step_key=(CASE WHEN d.status='posted' THEN COALESCE((SELECT CASE status WHEN 'draft' THEN 'payment_draft' WHEN 'approved' THEN 'payment_approved' WHEN 'exported' THEN 'payment_exported' WHEN 'partially_settled' THEN 'payment_partially_settled' WHEN 'settled' THEN 'payment_settled' ELSE 'posted' END FROM (SELECT "id","company_id","source_type","source_id","currency","status","format_code","file_key","file_checksum","total_minor","version","created_by","approved_by","exported_at","created_at","updated_at","bank_account_id","retry_requested_by" FROM hr_payment_batches) hr_payment_batches WHERE company_id=d.company_id AND source_type='payroll' AND source_id=d.id AND status<>'cancelled' ORDER BY created_at DESC,id DESC LIMIT 1),'posted') ELSE d.status END),next_user_id=(r.steps_json::jsonb -> (CASE WHEN d.status='posted' THEN COALESCE((SELECT CASE status WHEN 'draft' THEN 'payment_draft' WHEN 'approved' THEN 'payment_approved' WHEN 'exported' THEN 'payment_exported' WHEN 'partially_settled' THEN 'payment_partially_settled' WHEN 'settled' THEN 'payment_settled' ELSE 'posted' END FROM (SELECT "id","company_id","source_type","source_id","currency","status","format_code","file_key","file_checksum","total_minor","version","created_by","approved_by","exported_at","created_at","updated_at","bank_account_id","retry_requested_by" FROM hr_payment_batches) hr_payment_batches WHERE company_id=d.company_id AND source_type='payroll' AND source_id=d.id AND status<>'cancelled' ORDER BY created_at DESC,id DESC LIMIT 1),'posted') ELSE d.status END) ->> 'primaryUserId') FROM hr_payroll_runs d JOIN flow_routes r ON r.company_id=d.company_id AND r.kind=? AND r.record_id=d.id WHERE e.command_id=? AND d.company_id=? AND d.id=? AND e.next_step_key IS NULL"#
        }
        "record" => {
            r#"UPDATE flow_events e SET next_step_key=(d.status),next_user_id=(r.steps_json::jsonb -> (d.status) ->> 'primaryUserId') FROM workspace_records d JOIN flow_routes r ON r.company_id=d.company_id AND r.kind=? AND r.record_id=d.id WHERE e.command_id=? AND d.company_id=? AND d.id=? AND e.next_step_key IS NULL"#
        }
        "request" => {
            r#"UPDATE flow_events e SET next_step_key=(CASE WHEN d.state IN ('resolved','fulfilled') THEN 'confirm' WHEN d.state='returned' THEN 'draft' WHEN d.state='awaiting_approval' AND d.approval_json::jsonb #>> '{route,steps,0,snapshot,departmentPolicyVersion}' IS NOT NULL THEN 'purchase_' || COALESCE((d.approval_json::jsonb ->> 'currentStep')::int,0)::text WHEN d.state='awaiting_approval' AND d.approval_json::jsonb #>> '{route,steps,0,snapshot,spendingPolicy}' IS NOT NULL THEN 'purchase_' || (d.approval_json::jsonb #> '{route,steps}' -> COALESCE((d.approval_json::jsonb ->> 'currentStep')::int,0) ->> 'stage') ELSE d.state END),next_user_id=(CASE WHEN d.state='in_progress' THEN d.assignee_user_id ELSE r.steps_json::jsonb -> (CASE WHEN d.state IN ('resolved','fulfilled') THEN 'confirm' WHEN d.state='returned' THEN 'draft' WHEN d.state='awaiting_approval' AND d.approval_json::jsonb #>> '{route,steps,0,snapshot,departmentPolicyVersion}' IS NOT NULL THEN 'purchase_' || COALESCE((d.approval_json::jsonb ->> 'currentStep')::int,0)::text WHEN d.state='awaiting_approval' AND d.approval_json::jsonb #>> '{route,steps,0,snapshot,spendingPolicy}' IS NOT NULL THEN 'purchase_' || (d.approval_json::jsonb #> '{route,steps}' -> COALESCE((d.approval_json::jsonb ->> 'currentStep')::int,0) ->> 'stage') ELSE d.state END) ->> 'primaryUserId' END) FROM employee_requests d JOIN flow_routes r ON r.company_id=d.company_id AND r.kind=? AND r.record_id=d.id WHERE e.command_id=? AND d.company_id=? AND d.id=? AND e.next_step_key IS NULL"#
        }
        "staff_task" => {
            r#"UPDATE flow_events e SET next_step_key=(CASE WHEN d.state IN ('ready','in_progress','rework') THEN 'work' WHEN d.state='start_approval' THEN 'start_' || ((SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY insertion_order DESC LIMIT 1))::text WHEN d.state='completion_approval' THEN 'completion_' || ((SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY insertion_order DESC LIMIT 1))::text ELSE d.state END),next_user_id=(r.steps_json::jsonb -> (CASE WHEN d.state IN ('ready','in_progress','rework') THEN 'work' WHEN d.state='start_approval' THEN 'start_' || ((SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY insertion_order DESC LIMIT 1))::text WHEN d.state='completion_approval' THEN 'completion_' || ((SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY insertion_order DESC LIMIT 1))::text ELSE d.state END) ->> 'primaryUserId') FROM staff_tasks d JOIN flow_routes r ON r.company_id=d.company_id AND r.kind=? AND r.record_id=d.id WHERE e.command_id=? AND d.company_id=? AND d.id=? AND e.next_step_key IS NULL"#
        }
        "stock_count" => {
            r#"UPDATE flow_events e SET next_step_key=(d.status),next_user_id=(r.steps_json::jsonb -> (d.status) ->> 'primaryUserId') FROM inventory_counts d JOIN flow_routes r ON r.company_id=d.company_id AND r.kind=? AND r.record_id=d.id WHERE e.command_id=? AND d.company_id=? AND d.id=? AND e.next_step_key IS NULL"#
        }
        "transfer" => {
            r#"UPDATE flow_events e SET next_step_key=(d.status),next_user_id=(r.steps_json::jsonb -> (d.status) ->> 'primaryUserId') FROM inventory_transfers d JOIN flow_routes r ON r.company_id=d.company_id AND r.kind=? AND r.record_id=d.id WHERE e.command_id=? AND d.company_id=? AND d.id=? AND e.next_step_key IS NULL"#
        }
        _ => return None,
    })
}

/// Exact per-kind state CASE expression used inside the advance UPDATE and
/// the recipient lookup. `commerce_from`, `finance_join` and `payroll_from`
/// are the owning packages' projection bytes, substituted exactly as the
/// TypeScript adapter splices them; the finance join applies to the order
/// kind only. Fragment bytes come from the read-fragment contract.
#[cfg(test)]
pub fn flow_state_sql(
    kind: &str,
    commerce_from: &str,
    finance_join: &str,
    payroll_from: &str,
) -> Option<String> {
    let index = super::read_fragments::fragment("approvalIndex")?;
    Some(match kind {
        "expense" => {
            let index = "(SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id AND record_type='expense' ORDER BY insertion_order DESC LIMIT 1)";
            let policy = super::read_fragments::fragment("expensePolicyExists")?
                .replace("{index}", index)
                .replace(
                    "i.company_id=d.company_id",
                    "i.company_id=d.company_id AND i.id=(SELECT id FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id AND record_type='expense' ORDER BY insertion_order DESC LIMIT 1)",
                );
            format!("CASE WHEN d.workflow_stage='department_approval' AND {policy} THEN 'department_approval_' || ({index})::text WHEN d.workflow_version=2 THEN d.workflow_stage ELSE CASE d.status WHEN 'in_review' THEN 'department_approval' WHEN 'approved' THEN 'gl_posting' WHEN 'posted' THEN 'payment' WHEN 'rejected' THEN 'draft' ELSE d.status END END")
        }
        "leave" => {
            format!("CASE WHEN d.state='pending_approval' THEN 'approval_' || ({index})::text ELSE d.state END")
        }
        "staff_task" => {
            format!("CASE WHEN d.state IN ('ready','in_progress','rework') THEN 'work' WHEN d.state='start_approval' THEN 'start_' || ({index})::text WHEN d.state='completion_approval' THEN 'completion_' || ({index})::text ELSE d.state END")
        }
        "request" => {
            "CASE WHEN d.state IN ('resolved','fulfilled') THEN 'confirm' WHEN d.state='returned' THEN 'draft' WHEN d.state='awaiting_approval' AND d.approval_json::jsonb #>> '{route,steps,0,snapshot,departmentPolicyVersion}' IS NOT NULL THEN 'purchase_' || COALESCE((d.approval_json::jsonb ->> 'currentStep')::int,0)::text WHEN d.state='awaiting_approval' AND d.approval_json::jsonb #>> '{route,steps,0,snapshot,spendingPolicy}' IS NOT NULL THEN 'purchase_' || (d.approval_json::jsonb #> '{route,steps}' -> COALESCE((d.approval_json::jsonb ->> 'currentStep')::int,0) ->> 'stage') ELSE d.state END".to_string()
        }
        "invoice" => {
            "CASE WHEN d.status='partially_paid' THEN 'posted' ELSE d.status END".to_string()
        }
        "order" => {
            let fulfilled = super::read_fragments::fragment("orderFulfilledExists")?
                .replace("{from}", commerce_from);
            format!("CASE WHEN d.state='partially_fulfilled' THEN 'confirmed' {fulfilled}{finance_join} ON j.id=f.journal_id WHERE f.order_id=d.id AND j.status IN ('draft','in_review')) THEN 'stock_gl' {fulfilled}WHERE f.order_id=d.id AND f.invoice_id IS NULL) THEN 'invoicing' ELSE d.state END")
        }
        "payroll" => {
            let batch = super::read_fragments::fragment("payrollPaymentBatch")?
                .replace("{from}", payroll_from);
            format!("CASE WHEN d.status='posted' THEN COALESCE({batch}WHERE company_id=d.company_id AND source_type='payroll' AND source_id=d.id AND status<>'cancelled' ORDER BY created_at DESC,id DESC LIMIT 1),'posted') ELSE d.status END")
        }
        "stock_count" | "transfer" | "journal" | "record" => "d.status".to_string(),
        _ => return None,
    })
}

/// Exact per-kind recipient expression over `flow_routes.steps_json`.
/// Mirrors the adapter assembly byte for byte: the request kind reads the
/// assignee while in progress and falls back to the state-keyed step;
/// every other kind reads the state-keyed step directly.
#[cfg(test)]
pub fn flow_recipient_sql(
    kind: &str,
    commerce_from: &str,
    finance_join: &str,
    payroll_from: &str,
) -> Option<String> {
    let finance_join = if kind == "order" { finance_join } else { "" };
    let state = flow_state_sql(kind, commerce_from, finance_join, payroll_from)?;
    Some(if kind == "request" {
        format!(
            "CASE WHEN d.state='in_progress' THEN d.assignee_user_id ELSE r.steps_json::jsonb -> ({state}) ->> 'primaryUserId' END"
        )
    } else {
        format!("r.steps_json::jsonb -> ({state}) ->> 'primaryUserId'")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn kinds_are_closed() {
        assert_eq!(KINDS.len(), 11);
        assert_eq!(FLOW_ADVANCE_KIND, "wf_flow_flowaftereffects");
        assert_eq!(flow_advance_sql("unknown"), None);
    }

    #[test]
    fn expense_policy_is_pinned_to_latest_expense_instance() {
        let sql = flow_advance_sql("expense").expect("expense");
        let pin = "i.id=(SELECT id FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id AND record_type='expense' ORDER BY insertion_order DESC LIMIT 1)";
        assert_eq!(sql.matches(pin).count(), 2);
        let scalar = "(SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id AND record_type='expense' ORDER BY insertion_order DESC LIMIT 1)";
        assert_eq!(sql.matches(scalar).count(), 4);
        assert_eq!(
            sql.matches("(SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY")
                .count(),
            0
        );
        let state = flow_state_sql("expense", "", "", "").expect("expense");
        assert_eq!(state.matches(pin).count(), 1);
        assert_eq!(state.matches(scalar).count(), 2);
    }

    #[test]
    fn advance_stamps_only_an_unadvanced_predecessor_event() {
        for kind in KINDS {
            let sql = flow_advance_sql(kind).expect(kind);
            assert_eq!(sql.matches("AND e.next_step_key IS NULL").count(), 1, "{kind}");
            assert!(sql.ends_with("AND e.next_step_key IS NULL"), "{kind}");
            assert_eq!(sql.matches('?').count(), 4, "{kind}");
        }
    }

    fn digest(value: &str) -> (String, usize, usize) {
        (
            format!("{:x}", Sha256::digest(value.as_bytes())),
            value.len(),
            value.matches('?').count(),
        )
    }

    /// Byte oracles for the owned literals, captured from the retired
    /// contract values; they keep the statements pinned without any JSON.
    #[test]
    fn update_digests_match_contract_bytes() {
        let expected: [(&str, (&str, usize, usize)); 11] = [
            (
                "expense",
                (
                    "d873b56d31188940362b761f533f3e08168e6c6f592eabc5df3ca313842f1409",
                    2381,
                    4,
                ),
            ),
            (
                "leave",
                (
                    "f56f4afc1b127b5e231c9d7ab4562dc1d0bb5cdaed59ec0c30b3457fab32e2a0",
                    713,
                    4,
                ),
            ),
            (
                "staff_task",
                (
                    "a52f662b17f4dfc92b71ecd9c99b4c1d37a41e9a1f1d6a62060b899add3f46d6",
                    1218,
                    4,
                ),
            ),
            (
                "request",
                (
                    "9b25c09c601bfb54325a338c95ceefa585fa548aafada7b982053f48dd0dfe84",
                    1521,
                    4,
                ),
            ),
            (
                "stock_count",
                (
                    "afd671b4e9c9a190e69aa7d9f0d2858d2e3c6bb049ce38a07418f9a7600891ca",
                    303,
                    4,
                ),
            ),
            (
                "transfer",
                (
                    "136d50d3923a97b52d2c1cab8e4920e3825195458e7c89af169b3cc2c9ab6c7b",
                    306,
                    4,
                ),
            ),
            (
                "order",
                (
                    "5a2ae2b57d998a2cd6251e44a54e964da5f0ebbe7875aca694b849b9d7cc5c26",
                    2184,
                    4,
                ),
            ),
            (
                "invoice",
                (
                    "a9316d06795cb39eb5d32826dbe4d0d00d144c0f5ac21a556e72f62b1cf9ae36",
                    421,
                    4,
                ),
            ),
            (
                "journal",
                (
                    "7ef06054cff92ac1210c7fa501b093ef418470ee71e4f730b4b8f14f8e5c3f4d",
                    303,
                    4,
                ),
            ),
            (
                "payroll",
                (
                    "325d972f16b642104d3d0cee32ed302e47d8b539e57c11c35a73f2f2b7775c94",
                    1786,
                    4,
                ),
            ),
            (
                "record",
                (
                    "0946af67d7c4f920f15401f9dfc7d69c629ec42a8d77973e740ffbfa60c84482",
                    304,
                    4,
                ),
            ),
        ];
        for (kind, want) in expected {
            assert_eq!(
                digest(flow_advance_sql(kind).expect(kind)),
                (want.0.to_string(), want.1, want.2),
                "{kind}"
            );
        }
    }

    /// Recipient successor digests under short synthetic projection inputs.
    /// Kinds without cross-owner inputs match the genuine adapter oracles;
    /// the order and payroll rows pin the splice positions only.
    #[test]
    fn recipient_successors_match_synthetic_digests() {
        let expected: [(&str, (&str, usize, usize)); 11] = [
            (
                "expense",
                (
                    "8ba5180635085f8786bb5d95368e90846d7014a00fb7916338f5c582fb242698",
                    1092,
                    0,
                ),
            ),
            (
                "leave",
                (
                    "edca0d938af1c559a5bdc6fd0c9b20b894ca67b92cb34274790cdd629b1917c8",
                    259,
                    0,
                ),
            ),
            (
                "staff_task",
                (
                    "b00580a7715ce1e0741a90d1aca3a3feebae966d8e911fc2d1899979240b0df8",
                    513,
                    0,
                ),
            ),
            (
                "request",
                (
                    "944ab314879f927729699e068e56b981bac0189f2c723aa4cb04f8e1ce15330c",
                    694,
                    0,
                ),
            ),
            (
                "stock_count",
                (
                    "453c34880a2e063a72820f47258b5bb9ea799cb4a9e628593d42950fd1408a7d",
                    53,
                    0,
                ),
            ),
            (
                "transfer",
                (
                    "453c34880a2e063a72820f47258b5bb9ea799cb4a9e628593d42950fd1408a7d",
                    53,
                    0,
                ),
            ),
            (
                "order",
                (
                    "9348bca1ac59b4c4623441fa7bb3f9fa3984986d7be6e4f3dba0de2744dc6f50",
                    453,
                    0,
                ),
            ),
            (
                "invoice",
                (
                    "69b49f3d8bcf2ca477af9e7740fcb12898831a4aaf0edf220beb6a2a228053be",
                    112,
                    0,
                ),
            ),
            (
                "journal",
                (
                    "453c34880a2e063a72820f47258b5bb9ea799cb4a9e628593d42950fd1408a7d",
                    53,
                    0,
                ),
            ),
            (
                "payroll",
                (
                    "e66d774982f49a4714bd520a568a4c4fa9c00145abde1a02eabc86c78504060e",
                    546,
                    0,
                ),
            ),
            (
                "record",
                (
                    "453c34880a2e063a72820f47258b5bb9ea799cb4a9e628593d42950fd1408a7d",
                    53,
                    0,
                ),
            ),
        ];
        for (kind, want) in expected {
            let got = flow_recipient_sql(
                kind,
                "FROM commerce_fulfillments f",
                "JOIN finance_journals j",
                "FROM hr_payment_batches hr_payment_batches",
            )
            .expect(kind);
            assert_eq!(digest(&got), (want.0.to_string(), want.1, want.2), "{kind}");
            assert!(
                flow_state_sql(
                    kind,
                    "FROM commerce_fulfillments f",
                    "JOIN finance_journals j",
                    "FROM hr_payment_batches hr_payment_batches",
                )
                .is_some()
            );
        }
        assert_eq!(
            flow_recipient_sql("unknown", "FROM x f", "JOIN y j", "FROM z z"),
            None
        );
        assert_eq!(
            flow_state_sql("unknown", "FROM x f", "JOIN y j", "FROM z z"),
            None
        );
    }
}
