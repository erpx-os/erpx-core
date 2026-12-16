//! Finance-owned direct target facts only. Actual Inventory and FieldService
//! ownership, personal reviewer policy and purchases remain mandatory outside.
use super::*;
use erpx_platform_shared_server::public::RecordId;
use num_bigint::BigInt;

const SOURCE_TYPE: &str = "field_service_parts";
const STABLE_REMOVED_FIELDS: [&str; 7] = [
    "status",
    "version",
    "updated_at",
    "posted_by",
    "posted_at",
    "reversed_by",
    "reversed_at",
];

pub struct FieldServicePartsJournalFacts {
    pub holding_id: HoldingId,
    pub company_id: CompanyId,
    pub journal_id: String,
    pub consumption_id: String,
    pub creator_user_id: String,
    pub currency: String,
    pub debit_total: String,
    pub credit_total: String,
}
pub struct CurrentFieldServicePartsJournalTarget {
    actor: FinanceActor,
    command: JournalReviewCommand,
    witness: JournalTransactionWitness,
    facts: FieldServicePartsJournalFacts,
    stable: Value,
}
impl CurrentFieldServicePartsJournalTarget {
    pub fn facts(&self) -> &FieldServicePartsJournalFacts {
        &self.facts
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), WorkflowError> {
        if current_transaction_witness(c).await.map_err(to_workflow)? != self.witness {
            return Err(changed_source());
        }
        let fresh = capture(c, &self.actor, &self.command)
            .await?
            .ok_or_else(changed_source)?;
        if fresh.stable != self.stable
            || fresh.facts.debit_total != self.facts.debit_total
            || fresh.facts.credit_total != self.facts.credit_total
        {
            return Err(changed_source());
        }
        Ok(())
    }
}
pub async fn inspect_field_service_parts_journal_target(
    c: &mut PgConnection,
    actor: &FinanceActor,
    command: &JournalReviewCommand,
) -> Result<Option<CurrentFieldServicePartsJournalTarget>, WorkflowError> {
    capture(c, actor, command).await
}
async fn capture(
    c: &mut PgConnection,
    actor: &FinanceActor,
    command: &JournalReviewCommand,
) -> Result<Option<CurrentFieldServicePartsJournalTarget>, WorkflowError> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("JOURNAL_OWNER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("JOURNAL_SERIALIZABLE_TRANSACTION_REQUIRED").into());
    }
    let kind:Option<Option<String>>=sqlx::query_scalar("SELECT CASE WHEN octet_length(source_type)<=32 THEN source_type END FROM finance_journals WHERE id=$1 AND company_id=$2 FOR SHARE")
        .bind(command.journal_id.as_str()).bind(actor.company_id.as_str()).fetch_optional(&mut*c).await?;
    if !classify_capture_kind(kind)? {
        return Ok(None);
    }
    let Some(source) = image::load(c, actor, command, false)
        .await
        .map_err(to_workflow)?
    else {
        return Ok(None);
    };
    if source.journal.source_type != SOURCE_TYPE {
        return Ok(None);
    }
    if source.before.chain.len() != 1
        || !image::configuration(&source.before, "secondaryOwners")
            .map_err(to_workflow)?
            .is_empty()
    {
        return Err(unsupported());
    }
    let secondary: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_book_postings WHERE secondary_journal_id=$1)",
    )
    .bind(&source.journal.id)
    .fetch_one(&mut *c)
    .await?;
    if secondary {
        return Err(unsupported());
    }
    let mut stable = source
        .before
        .journals
        .iter()
        .find(|h| h["id"] == source.journal.id)
        .ok_or_else(unsupported)?
        .clone();
    if stable["company_id"] != actor.company_id.as_str()
        || stable["is_opening"] != 0
        || source.before.chain[0]["cycle"] != false
    {
        return Err(unsupported());
    }
    let consumption = source
        .journal
        .source_id
        .as_deref()
        .ok_or_else(unsupported)?;
    let (debit, credit) = journal_line_totals(&source.before.lines, &source.journal.id)?;
    require_balanced(&debit, &credit)?;
    // Original Field Service ownership additionally requires the immutable
    // operational stock_cost in the same currency/amount. This does not choose
    // a current FX quote or inherit the issuer's operational permissions.
    let original_cost:Option<bool>=sqlx::query_scalar("SELECT true FROM money_transaction_snapshots m WHERE m.company_id=$1 AND m.source_type='operational_inventory_consumption' AND m.source_id=$2 AND m.amount_kind='stock_cost' AND m.currency=$3 AND m.amount_units=$4::numeric FOR SHARE OF m")
        .bind(actor.company_id.as_str()).bind(consumption).bind(&source.journal.currency).bind(debit.to_string()).fetch_optional(&mut*c).await?;
    if original_cost != Some(true) {
        return Err(unsupported());
    }
    prune_stable(&mut stable)?;
    let facts = FieldServicePartsJournalFacts {
        holding_id: actor.holding_id.clone(),
        company_id: actor.company_id.clone(),
        journal_id: source.journal.id.clone(),
        consumption_id: consumption.to_owned(),
        creator_user_id: source.journal.created_by.clone(),
        currency: source.journal.currency,
        debit_total: debit.to_string(),
        credit_total: credit.to_string(),
    };
    Ok(Some(CurrentFieldServicePartsJournalTarget {
        actor: source.actor,
        command: source.command,
        witness: source.witness,
        facts,
        stable,
    }))
}
fn unsupported() -> WorkflowError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FINANCE_JOURNAL_SOURCE_UNSUPPORTED",
        "The actual direct FieldService parts source is unavailable.",
    )
    .into()
}
fn changed_source() -> WorkflowError {
    BusinessError::new(
        FailureKind::Conflict,
        "FINANCE_JOURNAL_SOURCE_CHANGED",
        "The retained Finance parts target changed.",
    )
    .into()
}

fn classify_capture_kind(kind: Option<Option<String>>) -> Result<bool, WorkflowError> {
    match kind {
        None => Ok(false),
        Some(None) => Err(unsupported()),
        Some(Some(kind)) => Ok(kind == SOURCE_TYPE),
    }
}
fn classify_journal_label(label: Option<Option<String>>) -> Result<bool, WorkflowError> {
    match label {
        None => Err(BusinessError::new(
            FailureKind::NotFound,
            "JOURNAL_NOT_FOUND",
            "Journal not found in this company.",
        )
        .into()),
        Some(None) => Err(unsupported()),
        Some(Some(label)) => Ok(label == SOURCE_TYPE),
    }
}
fn prune_stable(stable: &mut Value) -> Result<(), WorkflowError> {
    for field in STABLE_REMOVED_FIELDS {
        stable
            .as_object_mut()
            .ok_or_else(unsupported)?
            .remove(field);
    }
    Ok(())
}
fn journal_line_totals(
    lines: &[Value],
    journal_id: &str,
) -> Result<(BigInt, BigInt), WorkflowError> {
    let mut debit = BigInt::from(0);
    let mut credit = BigInt::from(0);
    for line in lines.iter().filter(|line| line["journal_id"] == journal_id) {
        debit += image::integer(line, "debit_minor").map_err(to_workflow)?;
        credit += image::integer(line, "credit_minor").map_err(to_workflow)?;
    }
    Ok((debit, credit))
}
fn require_balanced(debit: &BigInt, credit: &BigInt) -> Result<(), WorkflowError> {
    if debit != credit {
        return Err(unsupported());
    }
    Ok(())
}

/// Server-persisted routing hint only. A positive Field result still requires
/// its immutable Inventory/Field/Workflow lineage on this same native unit.
pub async fn field_service_parts_journal_label(
    c: &mut PgConnection,
    actor: &FinanceActor,
    id: &RecordId,
) -> Result<bool, WorkflowError> {
    current_transaction_witness(c).await.map_err(to_workflow)?;
    let label:Option<Option<String>>=sqlx::query_scalar("SELECT CASE WHEN octet_length(source_type)<=64 THEN source_type END FROM finance_journals WHERE company_id=$1 AND id=$2 FOR SHARE")
        .bind(actor.company_id.as_str()).bind(id.as_str()).fetch_optional(c).await?;
    classify_journal_label(label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, CommandKey, UserId};
    use serde_json::json;

    fn assert_business(error: WorkflowError, kind: FailureKind, code: &str, message: &str) {
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.kind, kind);
        assert_eq!(error.code, code);
        assert_eq!(error.message, message);
    }
    fn assert_unsupported(error: WorkflowError) {
        assert_business(
            error,
            FailureKind::Forbidden,
            "FINANCE_JOURNAL_SOURCE_UNSUPPORTED",
            "The actual direct FieldService parts source is unavailable.",
        );
    }
    fn assert_changed(error: WorkflowError) {
        assert_business(
            error,
            FailureKind::Conflict,
            "FINANCE_JOURNAL_SOURCE_CHANGED",
            "The retained Finance parts target changed.",
        );
    }

    #[test]
    fn field_service_parts_unsupported_pins_forbidden_code() {
        assert_unsupported(unsupported());
    }

    #[test]
    fn field_service_parts_changed_source_pins_conflict_code() {
        assert_changed(changed_source());
    }

    #[test]
    fn field_service_parts_classify_capture_kind_routes_exact_source_type_only() {
        // Absent journal row: not a Field parts target, caller returns None.
        assert_eq!(classify_capture_kind(None).unwrap(), false);
        // NULL or SQL-bounded-away source_type is unsupported, never skipped.
        assert_unsupported(classify_capture_kind(Some(None)).unwrap_err());
        assert_eq!(
            classify_capture_kind(Some(Some(SOURCE_TYPE.into()))).unwrap(),
            true
        );
        for other in [
            "manual",
            "maintenance_parts",
            "",
            "Field_Service_Parts",
            "field_service_parts ",
        ] {
            assert_eq!(
                classify_capture_kind(Some(Some(other.into()))).unwrap(),
                false,
                "{other:?}"
            );
        }
    }

    #[test]
    fn field_service_parts_classify_journal_label_pins_not_found_and_exact_match() {
        assert_business(
            classify_journal_label(None).unwrap_err(),
            FailureKind::NotFound,
            "JOURNAL_NOT_FOUND",
            "Journal not found in this company.",
        );
        assert_unsupported(classify_journal_label(Some(None)).unwrap_err());
        assert_eq!(
            classify_journal_label(Some(Some("field_service_parts".into()))).unwrap(),
            true
        );
        for other in [
            "manual",
            "",
            "FIELD_SERVICE_PARTS",
            "field_service_parts\u{0}",
        ] {
            assert_eq!(
                classify_journal_label(Some(Some(other.into()))).unwrap(),
                false,
                "{other:?}"
            );
        }
    }

    #[test]
    fn field_service_parts_prune_stable_removes_only_lifecycle_fields() {
        let mut stable = json!({
            "id": "journal-1", "company_id": "company", "is_opening": 0,
            "source_type": "field_service_parts", "source_id": "operational-part-cmd-1",
            "currency": "THB", "chart_id": "chart-1",
            "status": "posted", "version": 3, "updated_at": 111,
            "posted_by": "user-2", "posted_at": 222, "reversed_by": "user-3", "reversed_at": 333
        });
        prune_stable(&mut stable).unwrap();
        assert_eq!(
            stable,
            json!({
                "id": "journal-1", "company_id": "company", "is_opening": 0,
                "source_type": "field_service_parts", "source_id": "operational-part-cmd-1",
                "currency": "THB", "chart_id": "chart-1"
            })
        );
        // Absent lifecycle fields are a no-op; the retained row is exact.
        let mut absent = json!({"id": "journal-1"});
        prune_stable(&mut absent).unwrap();
        assert_eq!(absent, json!({"id": "journal-1"}));
        let mut empty = json!({});
        prune_stable(&mut empty).unwrap();
        assert_eq!(empty, json!({}));
        for non_object in [json!([]), json!("journal-1"), Value::Null, json!(3)] {
            let mut value = non_object;
            assert_unsupported(prune_stable(&mut value).unwrap_err());
        }
    }

    #[test]
    fn field_service_parts_journal_line_totals_sum_only_matching_journal() {
        let lines = vec![
            json!({"journal_id": "journal-1", "debit_minor": 100, "credit_minor": 0}),
            json!({"journal_id": "journal-1", "debit_minor": 0, "credit_minor": 100}),
            json!({"journal_id": "journal-2", "debit_minor": 999, "credit_minor": 999}),
        ];
        assert_eq!(
            journal_line_totals(&lines, "journal-1").unwrap(),
            (BigInt::from(100), BigInt::from(100))
        );
        assert_eq!(
            journal_line_totals(&[], "journal-1").unwrap(),
            (BigInt::from(0), BigInt::from(0))
        );
        // Lines without the journal id never match, however malformed amounts are.
        let unmatched = vec![
            json!({"debit_minor": "bad"}),
            json!({"journal_id": 3, "debit_minor": 5, "credit_minor": 5}),
        ];
        assert_eq!(
            journal_line_totals(&unmatched, "journal-1").unwrap(),
            (BigInt::from(0), BigInt::from(0))
        );
        // Stored amounts are summed verbatim, including negatives and past i64.
        let negative =
            vec![json!({"journal_id": "journal-1", "debit_minor": -5, "credit_minor": -5})];
        assert_eq!(
            journal_line_totals(&negative, "journal-1").unwrap(),
            (BigInt::from(-5), BigInt::from(-5))
        );
        let large = vec![
            json!({"journal_id": "journal-1", "debit_minor": i64::MAX, "credit_minor": 0}),
            json!({"journal_id": "journal-1", "debit_minor": 1, "credit_minor": 0}),
        ];
        assert_eq!(
            journal_line_totals(&large, "journal-1")
                .unwrap()
                .0
                .to_string(),
            "9223372036854775808"
        );
    }

    #[test]
    fn field_service_parts_journal_line_totals_reject_malformed_matching_lines() {
        fn assert_review_changed(error: WorkflowError) {
            assert_business(
                error,
                FailureKind::Conflict,
                "JOURNAL_REVIEW_SOURCE_CHANGED",
                "The protected Finance journal could not be reviewed.",
            );
        }
        for line in [
            json!({"journal_id": "journal-1", "credit_minor": 0}),
            json!({"journal_id": "journal-1", "debit_minor": 5}),
            json!({"journal_id": "journal-1", "debit_minor": "5", "credit_minor": 0}),
            json!({"journal_id": "journal-1", "debit_minor": 1.5, "credit_minor": 0}),
            json!({"journal_id": "journal-1", "debit_minor": null, "credit_minor": 0}),
        ] {
            assert_review_changed(journal_line_totals(&[line], "journal-1").unwrap_err());
        }
    }

    #[test]
    fn field_service_parts_require_balanced_pins_equal_totals_only() {
        assert!(require_balanced(&BigInt::from(0), &BigInt::from(0)).is_ok());
        assert!(require_balanced(&BigInt::from(100), &BigInt::from(100)).is_ok());
        assert!(require_balanced(&BigInt::from(-5), &BigInt::from(-5)).is_ok());
        assert_unsupported(require_balanced(&BigInt::from(100), &BigInt::from(99)).unwrap_err());
        assert_unsupported(require_balanced(&BigInt::from(0), &BigInt::from(1)).unwrap_err());
    }

    #[test]
    fn field_service_parts_facts_accessor_exposes_captured_fields_verbatim() {
        let target = CurrentFieldServicePartsJournalTarget {
            actor: FinanceActor {
                user_id: UserId::new("user-1").unwrap(),
                holding_id: HoldingId::new("holding-1").unwrap(),
                company_id: CompanyId::new("company").unwrap(),
                assignment_id: AssignmentId::new("assignment-1").unwrap(),
            },
            command: JournalReviewCommand {
                key: CommandKey::new("field-service-parts-key-1").unwrap(),
                journal_id: RecordId::new("journal-1").unwrap(),
                input: JournalReviewInput::Post {
                    expected_version: 1,
                },
            },
            witness: JournalTransactionWitness("witness-1".into()),
            facts: FieldServicePartsJournalFacts {
                holding_id: HoldingId::new("holding-1").unwrap(),
                company_id: CompanyId::new("company").unwrap(),
                journal_id: "journal-1".into(),
                consumption_id: "operational-part-cmd-1".into(),
                creator_user_id: "user-1".into(),
                currency: "THB".into(),
                debit_total: "100".into(),
                credit_total: "100".into(),
            },
            stable: json!({"id": "journal-1"}),
        };
        let facts = target.facts();
        assert_eq!(facts.holding_id, HoldingId::new("holding-1").unwrap());
        assert_eq!(facts.company_id, CompanyId::new("company").unwrap());
        assert_eq!(facts.journal_id, "journal-1");
        assert_eq!(facts.consumption_id, "operational-part-cmd-1");
        assert_eq!(facts.creator_user_id, "user-1");
        assert_eq!(facts.currency, "THB");
        assert_eq!(facts.debit_total, "100");
        assert_eq!(facts.credit_total, "100");
    }
}
