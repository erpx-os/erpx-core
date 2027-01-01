//! Owner Postgres adapter for native Finance owner-write commands.
//!
//! This is the only place in the migrated path that holds executable SQL text.
//! It runs an admitted statement and its positional values on the caller-owned
//! serializable connection and writes the receipt/audit/outbox ledger in that
//! same unit. It never opens a transaction, never mints authority and never
//! accepts caller SQL: values are rendered as escaped literals in fixed
//! owner-authored statements.
use crate::adapters::finance_owner_write::{
    MONEY_SNAPSHOT_BATCH_COLUMNS, MONEY_SNAPSHOT_BATCH_KIND, statement_sql,
};
use crate::application::finance_owner_write::{OwnerWriteFuture, OwnerWriteRepository};
use crate::adapters::finance_actor_context::session_required;
use crate::domain::finance_owner_write::{
    ATTACHMENT_VERSION_STEP_PREFIX, OwnerWriteEnvelope, serialization_retryable, unavailable,
    unsupported_kind, validate,
};
use erpx_collaboration_server::public::notification_statement::{
    NotificationStatement, NotificationStatementInput, asset_activate_statement,
    asset_depreciation_insert_statement, asset_depreciation_update_statement,
    asset_disposal_decision_statement, asset_disposal_insert_statement,
    asset_disposal_retire_statement, asset_event_insert_statement, asset_insert_statement,
    asset_retire_statement, asset_update_statement, bank_csv_mapping_insert_statement,
    bank_import_file_insert_statement, bank_match_allocation_insert_statement,
    bank_match_group_decision_statement, bank_match_group_insert_statement,
    bank_match_target_delete_statement, bank_match_target_insert_statement,
    bank_txn_match_statement, bank_txn_unmatch_statement, billing_correction_insert_statement,
    billing_correction_post_statement, billing_correction_reject_statement,
    billing_invoice_paid_statement, billing_refund_obligation_statement,
    books_account_mapping_statement, books_dimension_definition_statement,
    books_dimension_value_statement, books_rule_prepare_statement, calc_run_approve_statement,
    calc_run_insert_statement, finance_accounting_profile_create_statement,
    finance_accounting_profile_decide_statement, finance_accrual_event_created_statement,
    finance_accrual_event_decision_statement, finance_accrual_event_run_statement,
    finance_accrual_journal_insert_statement, finance_accrual_journal_lines_insert_statement,
    finance_accrual_journal_post_statement, finance_accrual_run_insert_statement,
    finance_accrual_run_post_statement, finance_accrual_schedule_decision_statement,
    finance_accrual_schedule_insert_statement, finance_accrual_schedule_post_statement,
    finance_calc_event_decide_statement, finance_calc_event_prepare_statement,
    finance_calc_run_decide_statement, finance_calc_run_prepare_statement,
    finance_collection_decide_statement, finance_collection_delivery_statement,
    finance_collection_prepare_statement, finance_collection_revise_statement,
    finance_collection_supersede_statement, finance_company_tool_set_statement,
    finance_group_entity_statement, finance_intercompany_claim_statement,
    finance_intercompany_claims_clear_statement, finance_intercompany_event_statement,
    finance_intercompany_pair_create_statement, finance_intercompany_pair_decide_statement,
    finance_intercompany_status_statement, finance_intercompany_transaction_statement,
    finance_plan_edition_create_statement, finance_plan_edition_review_statement,
    finance_refund_notification_statement, finance_report_snapshot_statement,
    finance_statement_event_decision_statement, finance_statement_event_prepared_statement,
    finance_statement_package_decision_statement, finance_statement_package_insert_statement,
    finance_tax_identity_decide_statement, finance_tax_identity_supersede_statement,
    finance_tax_identity_upsert_statement, finance_year_closing_decision_statement,
    finance_year_closing_insert_statement, hospitality_tax_doc_decide_statement,
    hospitality_tax_doc_record_statement, instrument_bank_unmatch_statement,
    instrument_edition_activate_statement, instrument_edition_decision_statement,
    instrument_edition_insert_statement, instrument_run_decision_statement,
    instrument_run_insert_statement, instrument_run_reverse_statement,
    refund_instruction_export_statement, refund_instruction_insert_statement,
    refund_instruction_resolve_statement, refund_obligation_approve_statement,
    refund_obligation_bump_statement, refund_obligation_bump2_statement,
    statutory_package_approve_statement, statutory_package_export_statement,
    statutory_package_file_statement, statutory_package_insert_statement,
    statutory_package_supersede_statement, tax_entry_correction_decision_statement,
    tax_entry_decision_statement, tax_entry_insert_statement, tax_package_event_statement,
    thai_doc_change_insert_statement, vat_correction_decision_statement,
    vat_correction_insert_statement, wh_assessment_decision_statement,
    wh_assessment_insert_statement, wh_income_line_insert_statement, wh_package_decision_statement,
    wh_package_insert_statement, wh_payment_withholding_statement,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

/// Adapter bound to one caller-owned connection and resolved Company for the
/// lifetime of a command.
pub struct PgFinanceOwnerWriteRepository<'a> {
    connection: &'a mut PgConnection,
    company: CompanyId,
    envelope: OwnerWriteEnvelope,
    actor_user: String,
    actor_assignment: String,
}

impl<'a> PgFinanceOwnerWriteRepository<'a> {
    pub fn new(connection: &'a mut PgConnection, company: CompanyId) -> Self {
        Self {
            connection,
            company,
            envelope: OwnerWriteEnvelope::default(),
            actor_user: "system".to_owned(),
            actor_assignment: "system".to_owned(),
        }
    }

    pub fn set_actor(&mut self, user_id: &str, assignment_id: &str) -> Result<(), BusinessError> {
        let (user_id, assignment_id) = actor_pair(user_id, assignment_id)?;
        self.actor_user = user_id;
        self.actor_assignment = assignment_id;
        Ok(())
    }
}

fn actor_pair(user_id: &str, assignment_id: &str) -> Result<(String, String), BusinessError> {
    if crate::adapters::finance_actor_context::valid_id(user_id)
        && crate::adapters::finance_actor_context::valid_id(assignment_id)
    {
        Ok((user_id.to_owned(), assignment_id.to_owned()))
    } else {
        Err(session_required())
    }
}

/// Render one positional value as a SQL literal. The statement text itself is
/// owner-authored; only this position is caller data. Single-quote doubling is
/// the standard escape, so a value can never close the literal or add syntax.
fn quote(value: &str) -> Result<String, BusinessError> {
    if value.contains('\0') {
        return Err(unavailable());
    }
    Ok(format!("'{}'", value.replace('\'', "''")))
}

fn literal(value: Value) -> Result<String, BusinessError> {
    Ok(match value {
        Value::Null => "NULL".to_owned(),
        Value::Bool(flag) => if flag { "TRUE" } else { "FALSE" }.to_owned(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => quote(&text)?,
        Value::Array(items) => quote(&Value::Array(items).to_string())?,
        Value::Object(object) => quote(&Value::Object(object).to_string())?,
    })
}

/// Replace the admitted statement's positional placeholders. PostgreSQL then
/// infers each literal's target type from the statement, which is the same
/// coercion the retired D1-style binder relied on for date/numeric columns.
fn interpolate(sql: &str, values: Vec<Value>) -> Result<String, BusinessError> {
    let mut rendered = String::with_capacity(sql.len() + values.len() * 8);
    let mut values = values.into_iter();
    for ch in sql.chars() {
        if ch == '?' {
            rendered.push_str(&literal(values.next().ok_or_else(unavailable)?)?);
        } else {
            rendered.push(ch);
        }
    }
    if values.next().is_some() {
        return Err(unavailable());
    }
    Ok(rendered)
}

/// Allocation count of a `collab_bank_match_group_propose` layout: the
/// 8 retained group binds, one count bind, then 6 binds per allocation
/// (`bank_match_allocation_insert`). Any other shape fails closed.
fn bank_match_propose_count(values: &[Value]) -> Result<usize, BusinessError> {
    if values.len() < 9 {
        return Err(unavailable());
    }
    let count = values[8].as_u64().ok_or_else(unavailable)? as usize;
    if count > 10_000 || values.len() != 9 + count * 6 {
        return Err(unavailable());
    }
    Ok(count)
}

fn bank_import_rows(count: usize, rows_value: Option<&Value>) -> Result<usize, BusinessError> {
    if count < 16 {
        return Err(unavailable());
    }
    let rows = rows_value
        .and_then(Value::as_u64)
        .ok_or_else(unavailable)? as usize;
    if rows > 1000 || count != 16 + rows * 8 {
        return Err(unavailable());
    }
    Ok(rows)
}

/// Parsed `collab_bank_match_group_decide` layout: action, bank count
/// and ids, line count and ids, then the 7 retained decision binds
/// (the group id is the last bind). `reject` carries no ids.
struct BankMatchDecideLayout {
    action: String,
    bank_ids: Vec<Value>,
    line_ids: Vec<Value>,
    decision: Vec<Value>,
}

fn bank_match_decide_layout(values: &[Value]) -> Result<BankMatchDecideLayout, BusinessError> {
    let action = values
        .first()
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?
        .to_owned();
    if !matches!(action.as_str(), "confirm" | "reverse" | "reject") || values.len() < 10 {
        return Err(unavailable());
    }
    let banks = values[1].as_u64().ok_or_else(unavailable)? as usize;
    let lines_at = 2 + banks;
    if banks > 100 || values.len() < lines_at + 8 {
        return Err(unavailable());
    }
    let lines = values[lines_at].as_u64().ok_or_else(unavailable)? as usize;
    let decision_at = lines_at + 1 + lines;
    if lines > 100 || values.len() != decision_at + 7 {
        return Err(unavailable());
    }
    let valid = match action.as_str() {
        "confirm" => banks >= 1 && lines >= 1,
        "reverse" => banks >= 1 && lines == 0,
        _ => banks == 0 && lines == 0,
    };
    if !valid {
        return Err(unavailable());
    }
    Ok(BankMatchDecideLayout {
        action,
        bank_ids: values[2..lines_at].to_vec(),
        line_ids: values[lines_at + 1..decision_at].to_vec(),
        decision: values[decision_at..].to_vec(),
    })
}

/// Collaboration-owned Finance statements executed in-process on the caller's
/// serializable Finance unit. Only the fixed allow-listed kinds are admitted;
/// the SQL and positional values come from the Collaboration owner crate.
/// Compound kinds carry a documented fixed layout and run their statements in
/// order; the receipt ledger is written once after the whole family succeeds.
async fn collaboration_statements(
    connection: &mut PgConnection,
    company: &CompanyId,
    kind: &str,
    key: &str,
    now: i64,
    values: &[Value],
) -> Result<Option<Vec<NotificationStatement>>, BusinessError> {
    if !kind.starts_with("collab_") {
        return Ok(None);
    }
    let statement = |values: &[Value], kind: Option<&str>, table_name: Option<&str>| {
        Ok::<_, BusinessError>(NotificationStatementInput {
            kind: kind.map(str::to_owned),
            table_name: table_name.map(str::to_owned),
            values_json: Some(serde_json::to_string(values).map_err(|_| unavailable())?),
            ..Default::default()
        })
    };
    let count = values.len();
    let mut built = Vec::new();
    match kind {
        "collab_finance_company_tool_set" => built.push(
            finance_company_tool_set_statement(
                connection,
                company,
                &statement(values, None, None)?,
            )
            .await,
        ),
        "collab_finance_accounting_profile_create" => built.push(
            finance_accounting_profile_create_statement(
                connection,
                company,
                &statement(values, None, None)?,
            )
            .await,
        ),
        "collab_finance_accounting_profile_decide" => built.push(
            finance_accounting_profile_decide_statement(
                connection,
                company,
                &statement(values, None, None)?,
            )
            .await,
        ),
        "collab_hospitality_tax_doc_record" => built.push(
            hospitality_tax_doc_record_statement(
                connection,
                company,
                &statement(values, None, None)?,
            )
            .await,
        ),
        "collab_hospitality_tax_doc_decide_verified" => built.push(
            hospitality_tax_doc_decide_statement(
                connection,
                company,
                &statement(values, None, Some("verified_by"))?,
            )
            .await,
        ),
        "collab_hospitality_tax_doc_decide_voided" => built.push(
            hospitality_tax_doc_decide_statement(
                connection,
                company,
                &statement(values, None, Some("voided_by"))?,
            )
            .await,
        ),
        "collab_finance_tax_identity_insert" | "collab_finance_tax_identity_update" => {
            let kind = if kind.ends_with("_insert") {
                "finance_tax_identity_insert"
            } else {
                "finance_tax_identity_update"
            };
            built.push(
                finance_tax_identity_upsert_statement(
                    connection,
                    company,
                    &statement(values, Some(kind), None)?,
                )
                .await,
            )
        }
        "collab_finance_tax_identity_decide" => built.push(
            finance_tax_identity_decide_statement(
                connection,
                company,
                &statement(values, None, None)?,
            )
            .await,
        ),
        "collab_finance_tax_identity_approve" => {
            if count != 12 {
                return Err(unavailable());
            }
            built.push(
                finance_tax_identity_supersede_statement(
                    connection,
                    company,
                    &statement(&values[..2], None, None)?,
                )
                .await,
            );
            built.push(
                finance_tax_identity_decide_statement(
                    connection,
                    company,
                    &statement(&values[2..], None, None)?,
                )
                .await,
            );
        }
        "collab_finance_collection_revise" => {
            if count != 18 {
                return Err(unavailable());
            }
            built.push(
                finance_collection_supersede_statement(
                    connection,
                    company,
                    &statement(&values[..1], None, None)?,
                )
                .await,
            );
            built.push(
                finance_collection_revise_statement(
                    connection,
                    company,
                    &statement(&values[1..], None, None)?,
                )
                .await,
            );
        }
        "collab_finance_collection_decide" => built.push(
            finance_collection_decide_statement(
                connection,
                company,
                &statement(values, None, None)?,
            )
            .await,
        ),
        "collab_finance_collection_deliver" => {
            if count != 13 {
                return Err(unavailable());
            }
            built.push(
                finance_collection_delivery_statement(
                    connection,
                    company,
                    &statement(&values[..5], None, None)?,
                )
                .await,
            );
            built.push(
                finance_collection_decide_statement(
                    connection,
                    company,
                    &statement(&values[5..], None, None)?,
                )
                .await,
            );
        }
        "collab_statement_package" => {
            if count != 27 {
                return Err(unavailable());
            }
            built.push(
                finance_statement_package_insert_statement(
                    connection,
                    company,
                    &statement(&values[..20], None, None)?,
                )
                .await,
            );
            built.push(
                finance_statement_event_prepared_statement(
                    connection,
                    company,
                    &statement(&values[20..], None, None)?,
                )
                .await,
            );
        }
        "collab_statement_package_decision" => {
            if count != 17 {
                return Err(unavailable());
            }
            built.push(
                finance_statement_package_decision_statement(
                    connection,
                    company,
                    &statement(&values[..8], None, None)?,
                )
                .await,
            );
            built.push(
                finance_statement_event_decision_statement(
                    connection,
                    company,
                    &statement(&values[8..], None, None)?,
                )
                .await,
            );
        }
        "collab_year_closing_decision" => {
            if count != 16 {
                return Err(unavailable());
            }
            built.push(
                finance_year_closing_decision_statement(
                    connection,
                    company,
                    &statement(&values[..7], None, None)?,
                )
                .await,
            );
            built.push(
                finance_statement_event_decision_statement(
                    connection,
                    company,
                    &statement(&values[7..], None, None)?,
                )
                .await,
            );
        }
        "collab_year_closing" => {
            if count != 24 {
                return Err(unavailable());
            }
            built.push(
                finance_year_closing_insert_statement(
                    connection,
                    company,
                    &statement(&values[..17], None, None)?,
                )
                .await,
            );
            built.push(
                finance_statement_event_prepared_statement(
                    connection,
                    company,
                    &statement(&values[17..], None, None)?,
                )
                .await,
            );
        }
        "collab_bank_import" => {
            let rows = bank_import_rows(count, values.get(15))?;
            for (kind, start, end, arity) in
                [("finance_stmt_41", 0, 3, 3), ("finance_stmt_42", 3, 15, 12)]
            {
                let sql = statement_sql(kind, arity).ok_or_else(unavailable)?;
                built.push(Ok(NotificationStatement {
                    sql,
                    values: values[start..end].to_vec(),
                }));
            }
            for index in 0..rows {
                let start = 16 + index * 8;
                let sql = statement_sql("finance_stmt_43", 8).ok_or_else(unavailable)?;
                built.push(Ok(NotificationStatement {
                    sql,
                    values: values[start..start + 8].to_vec(),
                }));
            }
        }
        "collab_ai_reserve_retry" => {
            if count != 20 {
                return Err(unavailable());
            }
            for (kind, start, end, arity) in [
                ("ai_stmt_5", 0, 4, 4),
                ("ai_stmt_7", 4, 12, 8),
                ("ai_stmt_1", 12, 20, 8),
            ] {
                let sql = statement_sql(kind, arity).ok_or_else(unavailable)?;
                built.push(Ok(NotificationStatement {
                    sql,
                    values: values[start..end].to_vec(),
                }));
            }
        }
        "collab_ai_reserve_new" => {
            if count != 31 {
                return Err(unavailable());
            }
            for (kind, start, end, arity) in [
                ("ai_stmt_6", 0, 15, 15),
                ("ai_stmt_7", 15, 23, 8),
                ("ai_stmt_1", 23, 31, 8),
            ] {
                let sql = statement_sql(kind, arity).ok_or_else(unavailable)?;
                built.push(Ok(NotificationStatement {
                    sql,
                    values: values[start..end].to_vec(),
                }));
            }
        }
        "collab_ai_policy" => {
            if count != 19 {
                return Err(unavailable());
            }
            for (kind, start, end, arity) in [("ai_stmt_4", 0, 11, 11), ("ai_stmt_1", 11, 19, 8)] {
                let sql = statement_sql(kind, arity).ok_or_else(unavailable)?;
                built.push(Ok(NotificationStatement {
                    sql,
                    values: values[start..end].to_vec(),
                }));
            }
        }
        "collab_ai_dismiss" => {
            if count != 10 {
                return Err(unavailable());
            }
            for (kind, start, end, arity) in [("ai_stmt_13", 0, 2, 2), ("ai_stmt_1", 2, 10, 8)] {
                let sql = statement_sql(kind, arity).ok_or_else(unavailable)?;
                built.push(Ok(NotificationStatement {
                    sql,
                    values: values[start..end].to_vec(),
                }));
            }
        }
        "collab_wh_package_insert" => built.push(
            wh_package_insert_statement(connection, company, &statement(values, None, None)?).await,
        ),
        "collab_wh_package_decision" => built.push(
            wh_package_decision_statement(connection, company, &statement(values, None, None)?)
                .await,
        ),
        "collab_payment_allocate" => {
            if count != 18 {
                return Err(unavailable());
            }
            for (kind, start, end, arity) in [
                ("finance_stmt_38", 0, 9, 9),
                ("finance_stmt_39", 9, 13, 4),
                ("finance_stmt_40", 13, 18, 5),
            ] {
                let sql = statement_sql(kind, arity).ok_or_else(unavailable)?;
                built.push(Ok(NotificationStatement {
                    sql,
                    values: values[start..end].to_vec(),
                }));
            }
        }
        "collab_plan_edition_create" => built.push(
            finance_plan_edition_create_statement(
                connection,
                company,
                &statement(values, None, None)?,
            )
            .await,
        ),
        "collab_plan_edition_review" => built.push(
            finance_plan_edition_review_statement(
                connection,
                company,
                &statement(values, None, None)?,
            )
            .await,
        ),
        "collab_plan_snapshot" => built.push(
            finance_report_snapshot_statement(connection, company, &statement(values, None, None)?)
                .await,
        ),
        "collab_accrual_schedule" => {
            if count != 22 {
                return Err(unavailable());
            }
            built.push(
                finance_accrual_schedule_insert_statement(
                    connection,
                    company,
                    &statement(&values[..14], None, None)?,
                )
                .await,
            );
            built.push(
                finance_accrual_event_created_statement(
                    connection,
                    company,
                    &statement(&values[14..], None, None)?,
                )
                .await,
            );
        }
        "collab_accrual_schedule_decision" => {
            if count != 14 {
                return Err(unavailable());
            }
            built.push(
                finance_accrual_schedule_decision_statement(
                    connection,
                    company,
                    &statement(&values[..5], None, None)?,
                )
                .await,
            );
            built.push(
                finance_accrual_event_decision_statement(
                    connection,
                    company,
                    &statement(&values[5..], None, None)?,
                )
                .await,
            );
        }
        "collab_accrual_run_prepare" => {
            if count != 56 {
                return Err(unavailable());
            }
            built.push(
                finance_accrual_journal_insert_statement(
                    connection,
                    company,
                    &statement(&values[..14], None, None)?,
                )
                .await,
            );
            built.push(
                finance_accrual_journal_lines_insert_statement(
                    connection,
                    company,
                    &statement(&values[14..32], None, None)?,
                )
                .await,
            );
            built.push(
                finance_accrual_run_insert_statement(
                    connection,
                    company,
                    &statement(&values[32..45], None, None)?,
                )
                .await,
            );
            built.push(
                finance_accrual_event_run_statement(
                    connection,
                    company,
                    &statement(&values[45..], None, None)?,
                )
                .await,
            );
        }
        "collab_accrual_run_post" => {
            if count != 23 {
                return Err(unavailable());
            }
            built.push(
                finance_accrual_journal_post_statement(
                    connection,
                    company,
                    &statement(&values[..4], None, None)?,
                )
                .await,
            );
            built.push(
                finance_accrual_run_post_statement(
                    connection,
                    company,
                    &statement(&values[4..7], None, None)?,
                )
                .await,
            );
            built.push(
                finance_accrual_schedule_post_statement(
                    connection,
                    company,
                    &statement(&values[7..12], None, None)?,
                )
                .await,
            );
            built.push(
                finance_accrual_event_run_statement(
                    connection,
                    company,
                    &statement(&values[12..], None, None)?,
                )
                .await,
            );
        }
        "collab_billing_correction_post" => {
            if count != 11 {
                return Err(unavailable());
            }
            built.push(
                billing_invoice_paid_statement(
                    connection,
                    company,
                    &statement(&values[..2], None, None)?,
                )
                .await,
            );
            built.push(
                billing_correction_post_statement(
                    connection,
                    company,
                    &statement(&values[2..], None, None)?,
                )
                .await,
            );
        }
        "collab_billing_correction_post_refund" => {
            if count != 27 {
                return Err(unavailable());
            }
            built.push(
                billing_invoice_paid_statement(
                    connection,
                    company,
                    &statement(&values[..2], None, None)?,
                )
                .await,
            );
            built.push(
                billing_correction_post_statement(
                    connection,
                    company,
                    &statement(&values[2..11], None, None)?,
                )
                .await,
            );
            built.push(
                billing_refund_obligation_statement(
                    connection,
                    company,
                    &statement(&values[11..27], None, None)?,
                )
                .await,
            );
            let actor = values[3].as_str().ok_or_else(unavailable)?;
            let refund = values[11].as_str().ok_or_else(unavailable)?;
            built.push(
                finance_refund_notification_statement(
                    connection,
                    company,
                    refund,
                    key,
                    "Reviewed billing credit requires independent refund beneficiary approval",
                    actor,
                    "approval",
                )
                .await,
            );
        }
        "collab_books_dimension" => {
            if count < 8 {
                return Err(unavailable());
            }
            let rows = values[7].as_u64().ok_or_else(unavailable)? as usize;
            if rows > 1000 || count != 8 + rows * 6 {
                return Err(unavailable());
            }
            built.push(
                books_dimension_definition_statement(
                    connection,
                    company,
                    &statement(&values[..7], None, None)?,
                )
                .await,
            );
            for index in 0..rows {
                let start = 8 + index * 6;
                built.push(
                    books_dimension_value_statement(
                        connection,
                        company,
                        &statement(&values[start..start + 6], None, None)?,
                    )
                    .await,
                );
            }
        }
        "collab_books_rule" => {
            if count < 12 {
                return Err(unavailable());
            }
            let rows = values[11].as_u64().ok_or_else(unavailable)? as usize;
            if rows > 1000 || count != 12 + rows * 3 {
                return Err(unavailable());
            }
            built.push(
                books_rule_prepare_statement(
                    connection,
                    company,
                    &statement(&values[..11], None, None)?,
                )
                .await,
            );
            for index in 0..rows {
                let start = 12 + index * 3;
                built.push(
                    books_account_mapping_statement(
                        connection,
                        company,
                        &statement(&values[start..start + 3], None, None)?,
                    )
                    .await,
                );
            }
        }
        "collab_billing_correction_prepare" => built.push(
            billing_correction_insert_statement(
                connection,
                company,
                &statement(values, None, None)?,
            )
            .await,
        ),
        "collab_billing_correction_reject" => built.push(
            billing_correction_reject_statement(
                connection,
                company,
                &statement(values, None, None)?,
            )
            .await,
        ),
        "collab_calc_run_prepare" => {
            if count != 21 {
                return Err(unavailable());
            }
            built.push(
                finance_calc_run_prepare_statement(
                    connection,
                    company,
                    &statement(&values[..16], None, None)?,
                )
                .await,
            );
            built.push(
                finance_calc_event_prepare_statement(
                    connection,
                    company,
                    &statement(&values[16..], None, None)?,
                )
                .await,
            );
        }
        "collab_calc_run_review" | "collab_calc_run_approve" => {
            if count != 12 {
                return Err(unavailable());
            }
            let column = if kind.ends_with("_review") {
                "reviewed_by"
            } else {
                "approved_by"
            };
            built.push(
                finance_calc_run_decide_statement(
                    connection,
                    company,
                    &statement(&values[..4], None, Some(column))?,
                )
                .await,
            );
            built.push(
                finance_calc_event_decide_statement(
                    connection,
                    company,
                    &statement(&values[4..], None, None)?,
                )
                .await,
            );
        }
        "collab_asset_activate" => {
            if count != 14 {
                return Err(unavailable());
            }
            built.push(
                asset_activate_statement(
                    connection,
                    company,
                    &statement(&values[..5], None, None)?,
                )
                .await,
            );
            built.push(
                asset_event_insert_statement(
                    connection,
                    company,
                    &statement(&values[5..], None, None)?,
                )
                .await,
            );
        }
        "collab_asset_depreciate" => {
            if count != 25 {
                return Err(unavailable());
            }
            built.push(
                asset_depreciation_insert_statement(
                    connection,
                    company,
                    &statement(&values[..12], None, None)?,
                )
                .await,
            );
            built.push(
                asset_depreciation_update_statement(
                    connection,
                    company,
                    &statement(&values[12..16], None, None)?,
                )
                .await,
            );
            built.push(
                asset_event_insert_statement(
                    connection,
                    company,
                    &statement(&values[16..], None, None)?,
                )
                .await,
            );
        }
        "collab_asset_disposal_decide" => {
            if count != 17 {
                return Err(unavailable());
            }
            match values[2].as_str().ok_or_else(unavailable)? {
                "posted" => {
                    built.push(
                        asset_disposal_retire_statement(
                            connection,
                            company,
                            &statement(&values[..2], None, None)?,
                        )
                        .await,
                    );
                }
                "cancelled" => {}
                _ => return Err(unavailable()),
            }
            built.push(
                asset_disposal_decision_statement(
                    connection,
                    company,
                    &statement(&values[2..8], None, None)?,
                )
                .await,
            );
            built.push(
                asset_event_insert_statement(
                    connection,
                    company,
                    &statement(&values[8..], None, None)?,
                )
                .await,
            );
        }
        "collab_asset_create" => {
            if count != 24 {
                return Err(unavailable());
            }
            built.push(
                asset_insert_statement(connection, company, &statement(&values[..15], None, None)?)
                    .await,
            );
            built.push(
                asset_event_insert_statement(
                    connection,
                    company,
                    &statement(&values[15..], None, None)?,
                )
                .await,
            );
        }
        "collab_asset_edit" => {
            if count != 22 {
                return Err(unavailable());
            }
            built.push(
                asset_update_statement(connection, company, &statement(&values[..13], None, None)?)
                    .await,
            );
            built.push(
                asset_event_insert_statement(
                    connection,
                    company,
                    &statement(&values[13..], None, None)?,
                )
                .await,
            );
        }
        "collab_refund_prepare" => {
            if count != 14 {
                return Err(unavailable());
            }
            built.push(
                refund_instruction_insert_statement(
                    connection,
                    company,
                    &statement(&values[..12], None, None)?,
                )
                .await,
            );
            built.push(
                refund_obligation_bump_statement(
                    connection,
                    company,
                    &statement(&values[12..], None, None)?,
                )
                .await,
            );
        }
        "collab_asset_cancel" => {
            if count != 12 {
                return Err(unavailable());
            }
            built.push(
                asset_retire_statement(connection, company, &statement(&values[..3], None, None)?)
                    .await,
            );
            built.push(
                asset_event_insert_statement(
                    connection,
                    company,
                    &statement(&values[3..], None, None)?,
                )
                .await,
            );
        }
        "collab_asset_disposal_prepare" => {
            if count != 24 {
                return Err(unavailable());
            }
            built.push(
                asset_disposal_insert_statement(
                    connection,
                    company,
                    &statement(&values[..15], None, None)?,
                )
                .await,
            );
            built.push(
                asset_event_insert_statement(
                    connection,
                    company,
                    &statement(&values[15..], None, None)?,
                )
                .await,
            );
        }
        "collab_refund_approve" => {
            if count != 7 {
                return Err(unavailable());
            }
            built.push(
                refund_obligation_approve_statement(
                    connection,
                    company,
                    &statement(values, None, None)?,
                )
                .await,
            );
            let actor = values[3].as_str().ok_or_else(unavailable)?;
            let refund = values[6].as_str().ok_or_else(unavailable)?;
            built.push(
                finance_refund_notification_statement(
                    connection,
                    company,
                    refund,
                    key,
                    "Refund approved: prepare and verify bank instructions",
                    actor,
                    "treasury",
                )
                .await,
            );
        }
        "collab_refund_exception" => {
            if count != 7 {
                return Err(unavailable());
            }
            built.push(
                refund_instruction_resolve_statement(
                    connection,
                    company,
                    &statement(&values[..5], None, None)?,
                )
                .await,
            );
            built.push(
                refund_obligation_bump2_statement(
                    connection,
                    company,
                    &statement(&values[5..], None, None)?,
                )
                .await,
            );
            let outcome = values[0].as_str().ok_or_else(unavailable)?;
            let actor = values[2].as_str().ok_or_else(unavailable)?;
            let refund = values[6].as_str().ok_or_else(unavailable)?;
            built.push(
                finance_refund_notification_statement(
                    connection,
                    company,
                    refund,
                    key,
                    "Refund bank exception updated: review source evidence before retrying",
                    actor,
                    if outcome == "unknown" {
                        "review"
                    } else {
                        "treasury"
                    },
                )
                .await,
            );
        }
        "collab_refund_export" => {
            if count < 2 {
                return Err(unavailable());
            }
            let hash = values[0].as_str().ok_or_else(unavailable)?;
            let rows = values[1].as_u64().ok_or_else(unavailable)? as usize;
            if rows > 1000 || count != 2 + rows {
                return Err(unavailable());
            }
            for index in 0..rows {
                let id = values[2 + index].as_str().ok_or_else(unavailable)?;
                built.push(
                    refund_instruction_export_statement(
                        connection,
                        company,
                        &statement(
                            &[
                                Value::String(hash.to_owned()),
                                Value::String(key.to_owned()),
                                Value::from(now),
                                Value::from(now),
                                Value::String(id.to_owned()),
                            ],
                            None,
                            None,
                        )?,
                    )
                    .await,
                );
            }
        }
        "collab_instrument_edition_decision" => built.push(
            instrument_edition_decision_statement(
                connection,
                company,
                &statement(values, None, None)?,
            )
            .await,
        ),
        "collab_instrument_run_decision" => built.push(
            instrument_run_decision_statement(connection, company, &statement(values, None, None)?)
                .await,
        ),
        "collab_instrument_run_reverse" => {
            if count != 6 {
                return Err(unavailable());
            }
            built.push(
                instrument_bank_unmatch_statement(
                    connection,
                    company,
                    &statement(&values[..1], None, None)?,
                )
                .await,
            );
            built.push(
                instrument_run_reverse_statement(
                    connection,
                    company,
                    &statement(&values[1..4], None, None)?,
                )
                .await,
            );
            built.push(
                instrument_edition_activate_statement(
                    connection,
                    company,
                    &statement(&values[4..], None, None)?,
                )
                .await,
            );
        }
        "collab_instrument_edition_insert" => built.push(
            instrument_edition_insert_statement(
                connection,
                company,
                &statement(values, None, None)?,
            )
            .await,
        ),
        "collab_instrument_run_insert" => built.push(
            instrument_run_insert_statement(connection, company, &statement(values, None, None)?)
                .await,
        ),
        "collab_finance_group_entity" => built.push(
            finance_group_entity_statement(connection, company, &statement(values, None, None)?)
                .await,
        ),
        "collab_finance_intercompany_create" => {
            if count != 22 {
                return Err(unavailable());
            }
            built.push(
                finance_intercompany_transaction_statement(
                    connection,
                    company,
                    &statement(&values[..11], None, None)?,
                )
                .await,
            );
            built.push(
                finance_intercompany_event_statement(
                    connection,
                    company,
                    &statement(&values[11..], None, None)?,
                )
                .await,
            );
        }
        "collab_finance_intercompany_decide" => {
            if count != 14 {
                return Err(unavailable());
            }
            built.push(
                finance_intercompany_status_statement(
                    connection,
                    company,
                    &statement(&values[..3], None, None)?,
                )
                .await,
            );
            built.push(
                finance_intercompany_event_statement(
                    connection,
                    company,
                    &statement(&values[3..], None, None)?,
                )
                .await,
            );
        }
        "collab_bank_csv_mapping_insert" => built.push(
            bank_csv_mapping_insert_statement(connection, company, &statement(values, None, None)?)
                .await,
        ),
        "collab_bank_import_file_insert" => built.push(
            bank_import_file_insert_statement(connection, company, &statement(values, None, None)?)
                .await,
        ),
        "collab_bank_match_group_propose" => {
            let allocations = bank_match_propose_count(values)?;
            built.push(
                bank_match_group_insert_statement(
                    connection,
                    company,
                    &statement(&values[..8], None, None)?,
                )
                .await,
            );
            for index in 0..allocations {
                let start = 9 + index * 6;
                built.push(
                    bank_match_allocation_insert_statement(
                        connection,
                        company,
                        &statement(&values[start..start + 6], None, None)?,
                    )
                    .await,
                );
            }
        }
        "collab_bank_match_group_decide" => {
            let layout = bank_match_decide_layout(values)?;
            let group_id = layout.decision.last().cloned().ok_or_else(unavailable)?;
            if layout.action == "confirm" {
                for bank_id in &layout.bank_ids {
                    let pair = vec![group_id.clone(), bank_id.clone()];
                    built.push(
                        bank_txn_match_statement(
                            connection,
                            company,
                            &statement(&pair, None, None)?,
                        )
                        .await,
                    );
                }
                for line_id in &layout.line_ids {
                    let pair = vec![line_id.clone(), group_id.clone()];
                    built.push(
                        bank_match_target_insert_statement(
                            connection,
                            company,
                            &statement(&pair, None, None)?,
                        )
                        .await,
                    );
                }
            } else if layout.action == "reverse" {
                for bank_id in &layout.bank_ids {
                    built.push(
                        bank_txn_unmatch_statement(
                            connection,
                            company,
                            &statement(std::slice::from_ref(bank_id), None, None)?,
                        )
                        .await,
                    );
                }
                built.push(
                    bank_match_target_delete_statement(
                        connection,
                        company,
                        &statement(std::slice::from_ref(&group_id), None, None)?,
                    )
                    .await,
                );
            }
            built.push(
                bank_match_group_decision_statement(
                    connection,
                    company,
                    &statement(&layout.decision, None, None)?,
                )
                .await,
            );
        }
        "collab_thai_doc_change_insert" => built.push(
            thai_doc_change_insert_statement(connection, company, &statement(values, None, None)?)
                .await,
        ),
        "collab_finance_collection_prepare" => built.push(
            finance_collection_prepare_statement(
                connection,
                company,
                &statement(values, None, None)?,
            )
            .await,
        ),
        "collab_intercompany_pair_create" => {
            if count != 24 {
                return Err(unavailable());
            }
            built.push(
                finance_intercompany_pair_create_statement(
                    connection,
                    company,
                    &statement(&values[..18], None, None)?,
                )
                .await,
            );
            for start in [18, 21] {
                built.push(
                    finance_intercompany_claim_statement(
                        connection,
                        company,
                        &statement(&values[start..start + 3], None, None)?,
                    )
                    .await,
                );
            }
        }
        "collab_intercompany_pair_confirm" => built.push(
            finance_intercompany_pair_decide_statement(
                connection,
                company,
                &statement(values, None, None)?,
            )
            .await,
        ),
        "collab_intercompany_pair_void" => {
            if count != 5 {
                return Err(unavailable());
            }
            built.push(
                finance_intercompany_pair_decide_statement(
                    connection,
                    company,
                    &statement(&values[..4], None, None)?,
                )
                .await,
            );
            built.push(
                finance_intercompany_claims_clear_statement(
                    connection,
                    company,
                    &statement(&values[4..], None, None)?,
                )
                .await,
            );
        }
        "collab_vat_correction_prepare" => {
            if count < 10 {
                return Err(unavailable());
            }
            let entries = values[9].as_u64().ok_or_else(unavailable)? as usize;
            if entries > 100 || count != 10 + entries * 26 {
                return Err(unavailable());
            }
            built.push(
                vat_correction_insert_statement(
                    connection,
                    company,
                    &statement(&values[..9], None, None)?,
                )
                .await,
            );
            for ordinal in 0..entries {
                let start = 10 + ordinal * 26;
                built.push(
                    tax_entry_insert_statement(
                        connection,
                        company,
                        &statement(&values[start..start + 26], None, None)?,
                    )
                    .await,
                );
            }
        }
        "collab_vat_correction_decide" => {
            if count != 10 {
                return Err(unavailable());
            }
            built.push(
                tax_entry_correction_decision_statement(
                    connection,
                    company,
                    &statement(&values[..5], None, None)?,
                )
                .await,
            );
            built.push(
                vat_correction_decision_statement(
                    connection,
                    company,
                    &statement(&values[5..], None, None)?,
                )
                .await,
            );
        }
        "collab_tax_package_prepare" => {
            if count != 32 {
                return Err(unavailable());
            }
            built.push(
                calc_run_insert_statement(
                    connection,
                    company,
                    &statement(&values[..10], None, None)?,
                )
                .await,
            );
            built.push(
                statutory_package_insert_statement(
                    connection,
                    company,
                    &statement(&values[10..24], None, None)?,
                )
                .await,
            );
            built.push(
                tax_package_event_statement(
                    connection,
                    company,
                    &statement(&values[24..], None, None)?,
                )
                .await,
            );
        }
        "collab_tax_package_approve" => {
            if count != 9 {
                return Err(unavailable());
            }
            built.push(
                statutory_package_approve_statement(
                    connection,
                    company,
                    &statement(&values[..5], None, None)?,
                )
                .await,
            );
            built.push(
                calc_run_approve_statement(
                    connection,
                    company,
                    &statement(&values[5..], None, None)?,
                )
                .await,
            );
        }
        "collab_tax_package_export" => {
            if count != 12 {
                return Err(unavailable());
            }
            built.push(
                statutory_package_export_statement(
                    connection,
                    company,
                    &statement(&values[..4], None, None)?,
                )
                .await,
            );
            built.push(
                tax_package_event_statement(
                    connection,
                    company,
                    &statement(&values[4..], None, None)?,
                )
                .await,
            );
        }
        "collab_tax_package_file" => {
            if count != 13 {
                return Err(unavailable());
            }
            built.push(
                statutory_package_file_statement(
                    connection,
                    company,
                    &statement(&values[..5], None, None)?,
                )
                .await,
            );
            built.push(
                tax_package_event_statement(
                    connection,
                    company,
                    &statement(&values[5..], None, None)?,
                )
                .await,
            );
        }
        "collab_tax_package_supersede" => {
            if count != 10 {
                return Err(unavailable());
            }
            built.push(
                statutory_package_supersede_statement(
                    connection,
                    company,
                    &statement(&values[..2], None, None)?,
                )
                .await,
            );
            built.push(
                tax_package_event_statement(
                    connection,
                    company,
                    &statement(&values[2..], None, None)?,
                )
                .await,
            );
        }
        "collab_tax_entry_insert" => built.push(
            tax_entry_insert_statement(connection, company, &statement(values, None, None)?).await,
        ),
        "collab_tax_entry_decision" => built.push(
            tax_entry_decision_statement(connection, company, &statement(values, None, None)?)
                .await,
        ),
        "collab_wh_assessment_insert" => {
            if count < 24 {
                return Err(unavailable());
            }
            let lines = values[23].as_u64().ok_or_else(unavailable)? as usize;
            if lines > 1000 || count != 24 + lines * 21 {
                return Err(unavailable());
            }
            built.push(
                wh_assessment_insert_statement(
                    connection,
                    company,
                    &statement(&values[..23], None, None)?,
                )
                .await,
            );
            for ordinal in 0..lines {
                let start = 24 + ordinal * 21;
                built.push(
                    wh_income_line_insert_statement(
                        connection,
                        company,
                        &statement(&values[start..start + 21], None, None)?,
                    )
                    .await,
                );
            }
        }
        "collab_wh_assessment_decision" => built.push(
            wh_assessment_decision_statement(connection, company, &statement(values, None, None)?)
                .await,
        ),
        "collab_wh_assessment_approve" => {
            if count != 10 {
                return Err(unavailable());
            }
            built.push(
                wh_payment_withholding_statement(
                    connection,
                    company,
                    &statement(&values[..4], None, None)?,
                )
                .await,
            );
            built.push(
                wh_assessment_decision_statement(
                    connection,
                    company,
                    &statement(&values[4..], None, None)?,
                )
                .await,
            );
        }
        _ => return Err(unavailable()),
    }
    built
        .into_iter()
        .map(|statement| statement.map_err(|_| unavailable()))
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

fn company_bind_positions(kind: &str) -> &'static [usize] {
    match kind {
        "finance_stmt_1" | "finance_stmt_4" | "finance_stmt_5" | "finance_stmt_6"
        | "finance_stmt_7" | "finance_stmt_8" | "finance_stmt_9" | "finance_stmt_10"
        | "finance_stmt_17" | "finance_stmt_21" | "finance_stmt_24" | "finance_stmt_38"
        | "finance_stmt_42" | "finance_stmt_45" => &[1],
        "finance_stmt_2" | "finance_stmt_12" | "finance_stmt_15" | "finance_stmt_43" => &[2],
        "finance_stmt_35" => &[0],
        "finance_stmt_3" | "finance_stmt_22" | "finance_stmt_23" => &[4],
        "finance_stmt_14" | "finance_stmt_18" => &[3],
        "finance_stmt_41" | "void_contract_invoice" => &[2],
        "group_calc_run_decide" => &[5],
        "money_snapshot_insert" | "money_snapshot_insert2" | "money_snapshot_insert3"
        | "currency_preference_insert" | "currency_scale_insert" => &[0],
        "fx_rate_insert" => &[1],
        "ai_stmt_1" | "ai_stmt_6" => &[1],
        "ai_stmt_4" => &[0],
        "ai_stmt_7" => &[2],
        "ai_stmt_14" => &[1],
        "ai_stmt_15" => &[0],
        "ai_stmt_16" => &[2],
        "commerce_refund_obligation_insert" | "commerce_journal_insert"
        | "commerce_invoice_insert" | "commerce_payment_insert" | "commerce_allocation_insert"
        | "commerce_party_insert" | "pos_journal_insert" | "pos_payment_insert"
        | "pos_party_insert" | "pos_invoice_insert" | "pos_allocation_insert"
        | "pos_refund_payment_insert" | "expense_employee_party" | "expense_payable_invoice"
        | "prepare_policy_edition" | "prepare_policy_run"
        | "prepare_contract" | "prepare_bill" | "prepare_recognition" | "group_calc_run_insert" => {
            &[1]
        }
        "pos_account_insert" | "asset_depreciation_event" | "acquisition_insert"
        | "ownership_interest_insert" => &[2],
        _ => &[],
    }
}

fn company_predicate_kind(kind: &str) -> bool {
    matches!(
        kind,
        "finance_stmt_13"
            | "finance_stmt_16"
            | "finance_stmt_19"
            | "finance_stmt_20"
            | "finance_stmt_25"
            | "finance_stmt_26"
            | "finance_stmt_27"
            | "finance_stmt_28"
            | "finance_stmt_30"
            | "finance_stmt_31"
            | "finance_stmt_33"
            | "finance_stmt_34"
            | "finance_stmt_36"
            | "finance_stmt_39"
            | "finance_stmt_40"
            | "finance_stmt_44"
            | "finance_stmt_47"
            | "finance_stmt_48"
            | "finance_stmt_49"
            | "ai_stmt_2"
            | "ai_stmt_3"
            | "ai_stmt_5"
            | "ai_stmt_8"
            | "ai_stmt_9"
            | "ai_stmt_10"
            | "ai_stmt_11"
            | "ai_stmt_12"
            | "ai_stmt_13"
            | "ai_stmt_18"
            | "ai_stmt_17"
            | "supersede_policy_edition"
            | "decide_policy_edition"
            | "decide_policy_run"
            | "update_asset_carrying"
            | "bump_policy_edition"
            | "reverse_asset_carrying"
            | "reverse_policy_version"
            | "reverse_policy_run"
            | "supersede_contract"
            | "decide_contract"
            | "decide_recognition"
            | "reverse_recognition"
            | "approve_no_charge"
            | "acquisition_supersede"
            | "acquisition_decide"
            | "ownership_interest_retire"
            | "ownership_interest_decide"
            | "commerce_invoice_outstanding"
            | "commerce_invoice_adjust"
            | "commerce_party_update"
            | "pos_payment_party_update"
            | "pos_bank_match"
            | "pos_bank_match_payout"
            | "expense_journal_reversed"
            | "expense_invoice_voided"
            | "expense_reversal_journal"
    )
}

fn parent_values_insert(kind: &str) -> Option<(&'static str, usize)> {
    Some(match kind {
        "finance_stmt_11" => ("finance_revenue_contracts", 1),
        "finance_stmt_37" => ("finance_payments", 1),
        "finance_stmt_46" => ("finance_fx_revaluation_runs", 1),
        "commerce_journal_lines_insert" | "pos_journal_lines_insert" => ("finance_journals", 1),
        _ => return None,
    })
}

fn statement_error(error: sqlx::Error) -> BusinessError {
    match error.as_database_error().and_then(|error| error.code()) {
        Some(code) if code == "40001" || code == "40P01" => serialization_retryable(),
        _ => unavailable(),
    }
}

fn parent_insert_denial(kind: &str, affected: u64) -> Option<BusinessError> {
    if affected == 0
        && (parent_values_insert(kind).is_some() || parent_select_insert(kind).is_some())
    {
        Some(BusinessError::new(
            FailureKind::Conflict,
            "CONFLICT",
            "The record changed, a reference is unavailable, or this value already exists. Refresh and review again.",
        ))
    } else {
        None
    }
}

fn money_snapshot_kind(kind: &str) -> bool {
    matches!(
        kind,
        "money_snapshot_insert"
            | "money_snapshot_insert2"
            | "money_snapshot_insert3"
            | MONEY_SNAPSHOT_BATCH_KIND
    )
}

struct StoredReceipt {
    operation: String,
    actor_id: String,
    request_hash: String,
    record_id: String,
    result_json: Option<String>,
    authority_json: Option<String>,
}

fn expected_receipt_facts(
    envelope: &OwnerWriteEnvelope,
    kind: &str,
    key: &str,
) -> (String, Option<String>, String) {
    (
        envelope
            .operation
            .clone()
            .unwrap_or_else(|| format!("finance.owner.{kind}")),
        envelope.request_hash.clone(),
        envelope.record_id.clone().unwrap_or_else(|| key.to_owned()),
    )
}

fn present_receipt_error(
    stored: &StoredReceipt,
    operation: &str,
    actor_id: &str,
    request_hash: Option<&str>,
    record_id: &str,
    result: Option<&Value>,
    authority: Option<&Value>,
) -> BusinessError {
    let result_matches = match result {
        None => true,
        Some(expected) => {
            let Some(text) = stored.result_json.as_deref() else {
                return unavailable();
            };
            let Ok(stored_result) = serde_json::from_str::<Value>(text) else {
                return unavailable();
            };
            stored_result == *expected
        }
    };
    let authority_matches = match authority {
        None => true,
        Some(expected) => {
            let Some(text) = stored.authority_json.as_deref() else {
                return unavailable();
            };
            let Ok(stored_authority) = serde_json::from_str::<Value>(text) else {
                return unavailable();
            };
            stored_authority == *expected
        }
    };
    let hash_matches = match request_hash {
        None => true,
        Some(expected) => stored.request_hash == expected,
    };
    if stored.operation == operation
        && stored.actor_id == actor_id
        && hash_matches
        && stored.record_id == record_id
        && result_matches
        && authority_matches
    {
        BusinessError::new(
            FailureKind::Conflict,
            "CONFLICT",
            "The record changed, a reference is unavailable, or this value already exists. Refresh and review again.",
        )
    } else {
        BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )
    }
}

async fn read_stored_receipt(
    connection: &mut PgConnection,
    key: &str,
) -> Result<Option<StoredReceipt>, BusinessError> {
    let key_literal = quote(key)?;
    let row = sqlx::query(AssertSqlSafe(format!(
        "SELECT operation,actor_id,request_hash,record_id,result_json::text AS result_json,authority_json::text AS authority_json \
         FROM command_receipts WHERE command_id={key_literal}"
    )))
    .fetch_optional(connection)
    .await
    .map_err(statement_error)?;
    row.map(|row| {
        Ok(StoredReceipt {
            operation: row.try_get("operation").map_err(statement_error)?,
            actor_id: row.try_get("actor_id").map_err(statement_error)?,
            request_hash: row
                .try_get("request_hash")
                .map_err(statement_error)?,
            record_id: row.try_get("record_id").map_err(statement_error)?,
            result_json: row.try_get("result_json").map_err(statement_error)?,
            authority_json: row.try_get("authority_json").map_err(statement_error)?,
        })
    })
    .transpose()
}

fn parent_select_insert(kind: &str) -> Option<(&'static str, &'static [usize])> {
    match kind {
        "finance_stmt_29" | "finance_stmt_32" | "expense_reversal_lines" => {
            Some(("finance_journals", &[1, 2]))
        }
        _ => None,
    }
}

fn holding_scoped_kind(kind: &str) -> bool {
    matches!(
        kind,
        "consolidation_run_update_approve"
            | "consolidation_run_update_publish"
            | "consolidation_run_update_review"
            | "elimination_approve"
            | "elimination_event_decide"
            | "elimination_event_prepare"
            | "elimination_insert"
            | "elimination_post"
            | "group_calc_event_decide"
            | "group_calc_event_prepare"
            | "journal_insert"
            | "journal_lines_credit"
            | "journal_lines_debit"
            | "journal_post"
            | "run_event_decide"
            | "run_event_prepare"
            | "run_insert"
    )
}

fn company_scoped(
    kind: &str,
    sql: String,
    mut values: Vec<Value>,
    company: &CompanyId,
) -> Result<(String, Vec<Value>), BusinessError> {
    let company_value = Value::String(company.as_str().to_owned());
    if kind == MONEY_SNAPSHOT_BATCH_KIND {
        let mut index = 0;
        while index < values.len() {
            values[index] = company_value.clone();
            index += MONEY_SNAPSHOT_BATCH_COLUMNS;
        }
    }
    for position in company_bind_positions(kind) {
        let slot = values.get_mut(*position).ok_or_else(unsupported_kind)?;
        *slot = company_value.clone();
    }
    if let Some((parent, at)) = parent_values_insert(kind) {
        let parent_id = values.get(at).cloned().ok_or_else(unsupported_kind)?;
        let head = sql
            .strip_suffix(')')
            .and_then(|sql| sql.rfind(" VALUES(").map(|at| &sql[..at]))
            .ok_or_else(unsupported_kind)?;
        let mut scoped = String::with_capacity(head.len() + values.len() * 2 + 64);
        scoped.push_str(head);
        scoped.push_str(" SELECT ");
        for index in 0..values.len() {
            if index > 0 {
                scoped.push(',');
            }
            scoped.push('?');
        }
        scoped.push_str(&format!(
            " WHERE EXISTS(SELECT 1 FROM {parent} WHERE id=? AND company_id=?)"
        ));
        values.push(parent_id);
        values.push(company_value);
        return Ok((scoped, values));
    }
    if let Some((parent, positions)) = parent_select_insert(kind) {
        let mut sql = sql;
        for position in positions {
            let parent_id = values.get(*position).cloned().ok_or_else(unsupported_kind)?;
            sql.push_str(&format!(
                " AND EXISTS(SELECT 1 FROM {parent} WHERE id=? AND company_id=?)"
            ));
            values.push(parent_id);
            values.push(company_value.clone());
        }
        return Ok((sql, values));
    }
    let mut sql = sql;
    if kind.starts_with(ATTACHMENT_VERSION_STEP_PREFIX) || company_predicate_kind(kind) {
        match sql.find(" RETURNING") {
            Some(at) => sql.insert_str(at, " AND company_id=?"),
            None => sql.push_str(" AND company_id=?"),
        }
        values.push(company_value);
    }
    let covered = !company_bind_positions(kind).is_empty()
        || company_predicate_kind(kind)
        || parent_values_insert(kind).is_some()
        || kind.starts_with(ATTACHMENT_VERSION_STEP_PREFIX)
        || kind == MONEY_SNAPSHOT_BATCH_KIND
        || kind == "finance_command_receipt"
        || holding_scoped_kind(kind);
    if !covered {
        return Err(unavailable());
    }
    Ok((sql, values))
}

impl OwnerWriteRepository for PgFinanceOwnerWriteRepository<'_> {
    fn connection(&mut self) -> Option<&mut PgConnection> {
        Some(&mut *self.connection)
    }

    fn envelope_mut(&mut self) -> &mut OwnerWriteEnvelope {
        &mut self.envelope
    }

    fn execute<'a>(
        &'a mut self,
        kind: &'a str,
        values: Vec<Value>,
        key: &'a str,
        now: i64,
    ) -> OwnerWriteFuture<'a, u64> {
        Box::pin(async move {
            if !self.connection.is_in_transaction() {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "FINANCE_OWNER_TRANSACTION_REQUIRED",
                    "A serializable Finance unit is required.",
                ));
            }
            validate(kind, &values)?;
            if self.envelope.present() {
                self.envelope.validate()?;
                if let Some(stored) = read_stored_receipt(&mut *self.connection, key).await? {
                    let (operation, request_hash, record_id) =
                        expected_receipt_facts(&self.envelope, kind, key);
                    return Err(present_receipt_error(
                        &stored,
                        &operation,
                        &self.actor_user,
                        request_hash.as_deref(),
                        &record_id,
                        self.envelope.result.as_ref(),
                        self.envelope.authority.as_ref(),
                    ));
                }
            }
            let collaboration = collaboration_statements(
                &mut *self.connection,
                &self.company,
                kind,
                key,
                now,
                &values,
            )
            .await?;
            let statements = match collaboration {
                Some(statements) => statements,
                None => {
                    let sql = statement_sql(kind, values.len()).ok_or_else(|| {
                        BusinessError::new(
                            erpx_platform_shared_server::public::FailureKind::InvalidInput,
                            "FINANCE_OWNER_WRITE_KIND_UNSUPPORTED",
                            "The finance owner write kind is not supported.",
                        )
                    })?;
                    let (sql, values) = company_scoped(kind, sql, values, &self.company)?;
                    vec![NotificationStatement { sql, values }]
                }
            };
            let mut rows = 0u64;
            for statement in statements {
                if statement.sql.matches('?').count() != statement.values.len() {
                    return Err(unavailable());
                }
                let statement = interpolate(&statement.sql, statement.values)?;
                let result = sqlx::query(AssertSqlSafe(statement))
                    .execute(&mut *self.connection)
                    .await
                    .map_err(statement_error)?;
                let affected = result.rows_affected();
                if let Some(error) = parent_insert_denial(kind, affected) {
                    return Err(error);
                }
                rows += affected;
            }

            // Receipt/audit/outbox share the caller's unit with the DML. The
            // owner command key is the transport Idempotency-Key. When the
            // caller supplies a workflow envelope, that key is the business
            // command id and every ledger fact comes from the caller; retained
            // callers keep the generic `finance.owner.{kind}` identity and the
            // `{kind,rows}` result. JSON columns are typed explicitly and every
            // value is escaped, so the ledger executes through the same literal
            // path as the DML and never sends a text bind where jsonb is expected.
            let envelope = self.envelope.clone();
            envelope.validate()?;
            let (operation_text, hash_fact, record_text) =
                expected_receipt_facts(&envelope, kind, key);
            let hash_text = hash_fact.unwrap_or_else(|| format!("{kind}:{key}:{now}"));
            let result_text = envelope
                .result
                .clone()
                .map(|value| value.to_string())
                .unwrap_or_else(|| {
                    serde_json::json!({"ok":true,"kind":kind,"rows":rows}).to_string()
                });
            let authority_text = envelope
                .authority
                .map(|value| value.to_string())
                .unwrap_or_else(|| "{}".to_owned());
            let operation = quote(&operation_text)?;
            let request_hash = quote(&hash_text)?;
            let key_literal = quote(key)?;
            let record_literal = quote(&record_text)?;
            let actor_user = quote(&self.actor_user)?;
            let actor_assignment = quote(&self.actor_assignment)?;
            let attribution = format!("{}::jsonb", quote(&result_text)?);
            let authority = quote(&authority_text)?;
            let receipt_insert = sqlx::query(AssertSqlSafe(format!(
                "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
                 VALUES({key_literal},{operation},{actor_user},{request_hash},{record_literal},{attribution},{now},{authority}) \
                 ON CONFLICT(command_id) DO NOTHING"
            )))
            .execute(&mut *self.connection)
            .await
            .map_err(statement_error)?;
            if (self.envelope.present() || money_snapshot_kind(kind))
                && receipt_insert.rows_affected() == 0
            {
                match read_stored_receipt(&mut *self.connection, key).await? {
                    Some(stored) => {
                        let (operation, request_hash, record_id) =
                            expected_receipt_facts(&self.envelope, kind, key);
                        return Err(present_receipt_error(
                            &stored,
                            &operation,
                            &self.actor_user,
                            request_hash.as_deref(),
                            &record_id,
                            self.envelope.result.as_ref(),
                            self.envelope.authority.as_ref(),
                        ));
                    }
                    None => return Err(unavailable()),
                }
            }

            sqlx::query(AssertSqlSafe(format!(
                "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
                 VALUES(gen_random_uuid()::text,{key_literal},{actor_user},{actor_assignment},{operation},'finance_owner_write',{record_literal},1,{operation},{now},{authority})"
            )))
            .execute(&mut *self.connection)
            .await
            .map_err(statement_error)?;

            sqlx::query(AssertSqlSafe(format!(
                "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
                 VALUES(gen_random_uuid()::text,{key_literal},{operation},'finance_owner_write',{record_literal},1,{attribution},{now})"
            )))
            .execute(&mut *self.connection)
            .await
            .map_err(statement_error)?;

            Ok(rows)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bank_match_propose_layout_counts_allocations() {
        let group: Vec<Value> = (0..8).map(|index| json!(index)).collect();
        assert_eq!(
            bank_match_propose_count(&group).unwrap_err().code,
            "FINANCE_OWNER_WRITE_UNAVAILABLE"
        );
        let mut values = group.clone();
        values.push(json!(0));
        assert_eq!(bank_match_propose_count(&values).unwrap(), 0);
        values[8] = json!(2);
        values.extend((0..12).map(|index| json!(index)));
        assert_eq!(bank_match_propose_count(&values).unwrap(), 2);
        values.pop();
        assert!(bank_match_propose_count(&values).is_err());
    }

    #[test]
    fn bank_import_rows_accepts_zero_rows_and_rejects_bad_shapes() {
        let zero = json!(0);
        assert_eq!(bank_import_rows(16, Some(&zero)).unwrap(), 0);
        let one = json!(1);
        assert_eq!(bank_import_rows(24, Some(&one)).unwrap(), 1);
        assert_eq!(
            bank_import_rows(15, Some(&zero)).unwrap_err().code,
            "FINANCE_OWNER_WRITE_UNAVAILABLE"
        );
        assert!(bank_import_rows(16, Some(&one)).is_err());
        assert!(bank_import_rows(24, Some(&zero)).is_err());
        assert!(bank_import_rows(16, None).is_err());
        let many = json!(1001);
        assert!(bank_import_rows(16 + 1001 * 8, Some(&many)).is_err());
    }

    #[test]
    fn bank_match_decide_layout_splits_each_action() {
        let decision = || {
            vec![
                json!("matched"),
                json!("matched"),
                json!("user-1"),
                json!("matched"),
                json!("user-1"),
                json!(99),
                json!("group-1"),
            ]
        };
        let mut confirm = vec![
            json!("confirm"),
            json!(2),
            json!("b2"),
            json!("b1"),
            json!(1),
            json!("l1"),
        ];
        confirm.extend(decision());
        let layout = bank_match_decide_layout(&confirm).unwrap();
        assert_eq!(layout.action, "confirm");
        assert_eq!(layout.bank_ids, vec![json!("b2"), json!("b1")]);
        assert_eq!(layout.line_ids, vec![json!("l1")]);
        assert_eq!(layout.decision.last(), Some(&json!("group-1")));

        let mut reverse = vec![json!("reverse"), json!(1), json!("b1"), json!(0)];
        reverse.extend(decision());
        let layout = bank_match_decide_layout(&reverse).unwrap();
        assert_eq!(layout.action, "reverse");
        assert!(layout.line_ids.is_empty());

        let mut reject = vec![json!("reject"), json!(0), json!(0)];
        reject.extend(decision());
        assert_eq!(bank_match_decide_layout(&reject).unwrap().action, "reject");

        // Wrong shapes fail closed: reject with ids, confirm without
        // lines, unknown action, truncated decision.
        let mut bad = vec![json!("reject"), json!(1), json!("b1"), json!(0)];
        bad.extend(decision());
        assert!(bank_match_decide_layout(&bad).is_err());
        let mut bad = vec![json!("confirm"), json!(1), json!("b1"), json!(0)];
        bad.extend(decision());
        assert!(bank_match_decide_layout(&bad).is_err());
        let mut bad = vec![json!("bogus"), json!(0), json!(0)];
        bad.extend(decision());
        assert!(bank_match_decide_layout(&bad).is_err());
        assert!(bank_match_decide_layout(&confirm[..confirm.len() - 1]).is_err());
    }

    #[test]
    fn company_scope_binds_actor_company_and_predicates_by_id() {
        let company = CompanyId::new("company-1").unwrap();
        let sql = statement_sql("finance_stmt_13", 4).unwrap();
        let (sql, values) = company_scoped(
            "finance_stmt_13",
            sql,
            vec![json!("user-1"), json!(1), json!(1), json!("journal-foreign")],
            &company,
        )
        .unwrap();
        assert!(sql.ends_with("AND company_id=?"), "{sql}");
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values.last(), Some(&json!("company-1")));

        let sql = statement_sql("ai_stmt_3", 5).unwrap();
        let (sql, values) = company_scoped(
            "ai_stmt_3",
            sql,
            vec![json!("t"), json!(1), json!(1), json!("p-1"), json!(1)],
            &company,
        )
        .unwrap();
        assert!(sql.contains("AND company_id=? RETURNING"), "{sql}");
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values.last(), Some(&json!("company-1")));

        let attachment_kind = format!("{ATTACHMENT_VERSION_STEP_PREFIX}finance_journal");
        let sql = statement_sql(&attachment_kind, 3).unwrap();
        let (sql, values) = company_scoped(
            &attachment_kind,
            sql,
            vec![json!(1), json!("journal-1"), json!(2)],
            &company,
        )
        .unwrap();
        assert!(sql.ends_with("AND company_id=?"), "{sql}");
        assert_eq!(values.last(), Some(&json!("company-1")));
    }

    #[test]
    fn company_scope_overwrites_caller_company_binds() {
        let company = CompanyId::new("company-1").unwrap();
        let sql = statement_sql("finance_stmt_1", 8).unwrap();
        let (sql, values) = company_scoped(
            "finance_stmt_1",
            sql,
            vec![
                json!("chart-1"),
                json!("company-foreign"),
                json!("n"),
                json!("THB"),
                json!("a"),
                json!("u"),
                json!(1),
                json!(1),
            ],
            &company,
        )
        .unwrap();
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values[1], json!("company-1"));

        let mut batch = vec![json!("company-foreign")];
        batch.extend((0..11).map(|_| json!(0)));
        batch.push(json!("company-foreign"));
        batch.extend((0..11).map(|_| json!(0)));
        let sql = statement_sql(MONEY_SNAPSHOT_BATCH_KIND, batch.len()).unwrap();
        let (sql, values) = company_scoped(MONEY_SNAPSHOT_BATCH_KIND, sql, batch, &company).unwrap();
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values[0], json!("company-1"));
        assert_eq!(values[12], json!("company-1"));
    }

    #[test]
    fn company_scope_covers_ai_policy_binds_and_mass_updates() {
        let company = CompanyId::new("company-1").unwrap();
        let (sql, values) = company_scoped(
            "ai_stmt_14",
            statement_sql("ai_stmt_14", 4).unwrap(),
            vec![json!(1), json!("company-foreign"), json!(1), json!(1)],
            &company,
        )
        .unwrap();
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values[1], json!("company-1"));

        let (sql, values) = company_scoped(
            "ai_stmt_15",
            statement_sql("ai_stmt_15", 2).unwrap(),
            vec![json!("company-foreign"), json!(1)],
            &company,
        )
        .unwrap();
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values[0], json!("company-1"));

        let (sql, values) = company_scoped(
            "ai_stmt_16",
            statement_sql("ai_stmt_16", 4).unwrap(),
            vec![json!("err"), json!(1), json!("company-foreign"), json!(1)],
            &company,
        )
        .unwrap();
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values[2], json!("company-1"));

        let (sql, values) = company_scoped(
            "ai_stmt_12",
            statement_sql("ai_stmt_12", 2).unwrap(),
            vec![json!(1), json!(1)],
            &company,
        )
        .unwrap();
        assert!(sql.ends_with("AND company_id=?"), "{sql}");
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values.last(), Some(&json!("company-1")));

        let (sql, values) = company_scoped(
            "ai_stmt_18",
            statement_sql("ai_stmt_18", 0).unwrap(),
            vec![],
            &company,
        )
        .unwrap();
        assert!(sql.ends_with("AND company_id=?"), "{sql}");
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values, vec![json!("company-1")]);
    }

    #[test]
    fn company_scope_requires_parent_ownership_for_child_inserts() {
        let company = CompanyId::new("company-1").unwrap();
        let (sql, values) = company_scoped(
            "finance_stmt_11",
            statement_sql("finance_stmt_11", 9).unwrap(),
            vec![
                json!("obligation-1"),
                json!("contract-foreign"),
                json!("d"),
                json!(1),
                json!("m"),
                json!("s"),
                json!("e"),
                json!("a"),
                json!("b"),
            ],
            &company,
        )
        .unwrap();
        assert!(
            sql.contains(
                "EXISTS(SELECT 1 FROM finance_revenue_contracts WHERE id=? AND company_id=?)"
            ),
            "{sql}"
        );
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values[9], json!("contract-foreign"));
        assert_eq!(values[10], json!("company-1"));

        let (sql, values) = company_scoped(
            "commerce_journal_lines_insert",
            statement_sql("commerce_journal_lines_insert", 8).unwrap(),
            vec![
                json!("line-1"),
                json!("journal-foreign"),
                json!("account-1"),
                json!(1),
                json!(0),
                json!(1),
                json!(0),
                json!(0),
            ],
            &company,
        )
        .unwrap();
        assert!(
            sql.contains("EXISTS(SELECT 1 FROM finance_journals WHERE id=? AND company_id=?)"),
            "{sql}"
        );
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values[8], json!("journal-foreign"));
        assert_eq!(values[9], json!("company-1"));

        let (sql, values) = company_scoped(
            "finance_stmt_29",
            statement_sql("finance_stmt_29", 3).unwrap(),
            vec![json!("line-"), json!("journal-new"), json!("journal-foreign")],
            &company,
        )
        .unwrap();
        assert_eq!(
            sql.matches("EXISTS(SELECT 1 FROM finance_journals WHERE id=? AND company_id=?)")
                .count(),
            2,
            "{sql}"
        );
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values[3], json!("journal-new"));
        assert_eq!(values[4], json!("company-1"));
        assert_eq!(values[5], json!("journal-foreign"));
        assert_eq!(values[6], json!("company-1"));
    }

    #[test]
    fn company_scope_fails_closed_for_uncovered_kind() {
        let company = CompanyId::new("company-1").unwrap();
        let error = company_scoped(
            "future_uncovered_kind",
            "UPDATE finance_invoices SET status=? WHERE id=?".to_owned(),
            vec![json!("posted"), json!("invoice-1")],
            &company,
        )
        .unwrap_err();
        assert_eq!(error.code, "FINANCE_OWNER_WRITE_UNAVAILABLE");
        let (sql, values) = company_scoped(
            "run_insert",
            statement_sql("run_insert", 9).unwrap(),
            vec![json!(1); 9],
            &company,
        )
        .unwrap();
        assert_eq!(sql.matches('?').count(), values.len());
    }

    #[test]
    fn company_scope_missing_slot_is_invalid_input_not_unavailable() {
        let company = CompanyId::new("company-1").unwrap();
        let error = company_scoped(
            "ai_stmt_15",
            statement_sql("ai_stmt_15", 2).unwrap(),
            vec![],
            &company,
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "FINANCE_OWNER_WRITE_KIND_UNSUPPORTED");
    }

    #[test]
    fn parent_insert_zero_rows_is_typed_conflict_denial() {
        for kind in [
            "finance_stmt_11",
            "finance_stmt_37",
            "finance_stmt_46",
            "commerce_journal_lines_insert",
            "pos_journal_lines_insert",
            "finance_stmt_29",
            "finance_stmt_32",
            "expense_reversal_lines",
        ] {
            let error = parent_insert_denial(kind, 0).unwrap();
            assert_eq!(error.kind, FailureKind::Conflict, "{kind}");
            assert_eq!(error.code, "CONFLICT", "{kind}");
            assert!(parent_insert_denial(kind, 1).is_none(), "{kind}");
        }
        assert!(parent_insert_denial("finance_stmt_1", 0).is_none());
        assert!(parent_insert_denial("run_insert", 0).is_none());
    }

    #[test]
    fn money_snapshot_kind_covers_only_snapshot_kinds() {
        for kind in [
            "money_snapshot_insert",
            "money_snapshot_insert2",
            "money_snapshot_insert3",
            MONEY_SNAPSHOT_BATCH_KIND,
        ] {
            assert!(money_snapshot_kind(kind), "{kind}");
        }
        for kind in [
            "currency_preference_insert",
            "currency_scale_insert",
            "fx_rate_insert",
            "finance_command_receipt",
            "finance_stmt_1",
            "",
        ] {
            assert!(!money_snapshot_kind(kind), "{kind}");
        }
    }

    #[test]
    fn present_receipt_error_distinguishes_exact_and_mismatched_receipts() {
        let stored = StoredReceipt {
            operation: "money.preference.set".to_owned(),
            actor_id: "user-1".to_owned(),
            request_hash: "a".repeat(64),
            record_id: "company:user".to_owned(),
            result_json: Some("{ \"currency\" : \"THB\" }".to_owned()),
            authority_json: Some("{\"role\":\"maker\",\"companyId\":\"co\"}".to_owned()),
        };
        let result = json!({"currency": "THB"});
        let authority = json!({"companyId": "co", "role": "maker"});
        let hash = "a".repeat(64);
        let error = present_receipt_error(
            &stored,
            "money.preference.set",
            "user-1",
            Some(&hash),
            "company:user",
            Some(&result),
            Some(&authority),
        );
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "CONFLICT");
        for (hash_ask, result_ask, authority_ask) in [
            (None, None, None),
            (Some(hash.as_str()), None, None),
            (None, Some(&result), None),
            (None, None, Some(&authority)),
            (Some(hash.as_str()), Some(&result), Some(&authority)),
        ] {
            let error = present_receipt_error(
                &stored,
                "money.preference.set",
                "user-1",
                hash_ask,
                "company:user",
                result_ask,
                authority_ask,
            );
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "CONFLICT");
        }
        let stored_other_hash = StoredReceipt {
            operation: "money.preference.set".to_owned(),
            actor_id: "user-1".to_owned(),
            request_hash: "c".repeat(64),
            record_id: "company:user".to_owned(),
            result_json: Some(json!({"currency": "THB"}).to_string()),
            authority_json: Some(json!({"companyId": "co", "role": "maker"}).to_string()),
        };
        let error = present_receipt_error(
            &stored_other_hash,
            "money.preference.set",
            "user-1",
            None,
            "company:user",
            Some(&result),
            Some(&authority),
        );
        assert_eq!(error.code, "CONFLICT");
        let wrong_result = json!({"currency": "USD"});
        let wrong_authority = json!({"companyId": "other", "role": "maker"});
        let wrong_hash = "b".repeat(64);
        for error in [
            present_receipt_error(
                &stored,
                "money.preference.set",
                "user-2",
                Some(&hash),
                "company:user",
                Some(&result),
                Some(&authority),
            ),
            present_receipt_error(
                &stored,
                "money.preference.set",
                "user-1",
                Some(&wrong_hash),
                "company:user",
                Some(&result),
                Some(&authority),
            ),
            present_receipt_error(
                &stored,
                "money.preference.set",
                "user-1",
                Some(&hash),
                "company:other",
                Some(&result),
                Some(&authority),
            ),
            present_receipt_error(
                &stored,
                "money.preference.set",
                "user-1",
                Some(&hash),
                "company:user",
                Some(&wrong_result),
                Some(&authority),
            ),
            present_receipt_error(
                &stored,
                "money.preference.set",
                "user-1",
                Some(&hash),
                "company:user",
                Some(&result),
                Some(&wrong_authority),
            ),
        ] {
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
        }
        let stored_null_result = StoredReceipt {
            operation: "money.preference.set".to_owned(),
            actor_id: "user-1".to_owned(),
            request_hash: "a".repeat(64),
            record_id: "company:user".to_owned(),
            result_json: None,
            authority_json: Some(json!({"companyId": "co", "role": "maker"}).to_string()),
        };
        let error = present_receipt_error(
            &stored_null_result,
            "money.preference.set",
            "user-1",
            Some(&hash),
            "company:user",
            Some(&result),
            Some(&authority),
        );
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "FINANCE_OWNER_WRITE_UNAVAILABLE");
        let error = present_receipt_error(
            &stored_null_result,
            "money.preference.set",
            "user-1",
            Some(&hash),
            "company:user",
            None,
            Some(&authority),
        );
        assert_eq!(error.code, "CONFLICT");
    }

    #[test]
    fn expected_receipt_facts_mirror_writer_defaults() {
        let envelope = OwnerWriteEnvelope::default();
        assert_eq!(
            expected_receipt_facts(&envelope, "finance_stmt_1", "key-1"),
            (
                "finance.owner.finance_stmt_1".to_owned(),
                None,
                "key-1".to_owned(),
            )
        );
        let envelope = OwnerWriteEnvelope {
            request_hash: Some("a".repeat(64)),
            ..OwnerWriteEnvelope::default()
        };
        assert_eq!(
            expected_receipt_facts(&envelope, "finance_stmt_1", "key-1").1,
            Some("a".repeat(64))
        );
    }

    #[test]
    fn actor_pair_rejects_invalid_ids_loudly() {
        assert_eq!(
            actor_pair("user-1", "assignment-1").unwrap(),
            ("user-1".to_owned(), "assignment-1".to_owned())
        );
        for (user_id, assignment_id) in [
            ("", "assignment-1"),
            ("user-1", ""),
            ("bad/user", "assignment-1"),
            ("user-1", "bad assignment"),
        ] {
            let error = actor_pair(user_id, assignment_id).unwrap_err();
            assert_eq!(error.kind, FailureKind::Unauthenticated, "{user_id}/{assignment_id}");
            assert_eq!(error.code, "FINANCE_ACTOR_SESSION_REQUIRED");
        }
    }

    #[derive(Debug)]
    struct DbError(&'static str);

    impl std::fmt::Display for DbError {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str(self.0)
        }
    }

    impl std::error::Error for DbError {}

    impl sqlx::error::DatabaseError for DbError {
        fn message(&self) -> &str {
            self.0
        }

        fn code(&self) -> Option<std::borrow::Cow<'_, str>> {
            Some(self.0.into())
        }

        fn kind(&self) -> sqlx::error::ErrorKind {
            sqlx::error::ErrorKind::Other
        }

        fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
            self
        }

        fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
            self
        }

        fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
            self
        }
    }

    #[test]
    fn statement_error_maps_only_serialization_codes_to_retryable() {
        for code in ["40001", "40P01"] {
            let error = statement_error(sqlx::Error::Database(Box::new(DbError(code))));
            assert_eq!(error.kind, FailureKind::Unavailable, "{code}");
            assert_eq!(error.code, "FINANCE_OWNER_WRITE_SERIALIZATION_RETRYABLE", "{code}");
        }
        let error = statement_error(sqlx::Error::Database(Box::new(DbError("23505"))));
        assert_eq!(error.code, "FINANCE_OWNER_WRITE_UNAVAILABLE");
        let error = statement_error(sqlx::Error::PoolClosed);
        assert_eq!(error.code, "FINANCE_OWNER_WRITE_UNAVAILABLE");
    }
}
