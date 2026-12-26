//! Postgres front-finance executors: the money reads, the idempotent
//! `money.preference.set` commit and the front tax-document view on a
//! caller-owned connection. Statement shapes and receipt handling
//! mirror the composition holdings-money units exactly; session,
//! permission and Company-scope proof stay with the caller.
use super::company_money_read::{
    company_currency_scales, company_display_preference, company_fx_rates, company_money_settings,
    lock_company_money_write_sources, money_command_receipt, money_currency_views,
};
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::hospitality_tax_documents_postgres::{PgTaxDocumentPorts, TaxDocumentEnabledPort};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::application::front_finance::{
    FrontMoneyFuture, FrontMoneyReads, FrontMoneyStore, front_tax_document,
};
use crate::application::hospitality_tax_documents::TaxDocumentActor;
use crate::domain::company_money::{
    MONEY_PREFERENCE_OPERATION, PreferenceInput, PreferenceResult, money_preference_fingerprint,
    money_preference_record_id,
};
use crate::domain::front_finance::{FrontMoneyActor, idempotency_conflict, replay_matches};
use crate::domain::hospitality_tax_documents::TaxDocumentView;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::commands::{CommandActor, CommandField};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_MONEY_UNAVAILABLE",
        "The Finance money service is unavailable.",
    )
}

fn to_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Receipt authority envelope for the preference commit, byte-shaped
/// like the holdings-money receipt (role, assignment, iam, session
/// facts, company, branch/department presence).
fn money_receipt_authority(actor: &CommandActor) -> Result<Value, BusinessError> {
    let iam = match &actor.iam {
        CommandField::Value(value) => {
            serde_json::from_str(value.as_str()).map_err(|_| unavailable())?
        }
        _ => Value::Null,
    };
    let mut authority = serde_json::Map::new();
    authority.insert("role".to_owned(), serde_json::json!(actor.role));
    authority.insert(
        "assignmentId".to_owned(),
        serde_json::json!(actor.assignment_id.as_str()),
    );
    authority.insert("iam".to_owned(), iam);
    if let CommandField::Value(work) = &actor.authority {
        authority.insert("sessionId".to_owned(), serde_json::json!(work.session_id));
        authority.insert("revision".to_owned(), serde_json::json!(work.revision));
        authority.insert(
            "assignmentVersion".to_owned(),
            serde_json::json!(work.assignment_version),
        );
    }
    authority.insert(
        "companyId".to_owned(),
        serde_json::json!(actor.company_id.as_str()),
    );
    match &actor.branch_id {
        CommandField::Value(branch) => {
            authority.insert("branchId".to_owned(), serde_json::json!(branch));
        }
        CommandField::Null => {
            authority.insert("branchId".to_owned(), Value::Null);
        }
        CommandField::Omitted => {}
    }
    match &actor.department_id {
        CommandField::Value(department) => {
            authority.insert("departmentId".to_owned(), serde_json::json!(department));
        }
        CommandField::Null => {
            authority.insert("departmentId".to_owned(), Value::Null);
        }
        CommandField::Omitted => {}
    }
    Ok(Value::Object(authority))
}

/// Money store over one caller-owned (serializable) connection.
pub struct PgFrontMoneyStore<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgFrontMoneyStore<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }
}

impl FrontMoneyStore for PgFrontMoneyStore<'_> {
    fn reads<'a>(
        &'a mut self,
        actor: &'a FrontMoneyActor,
    ) -> FrontMoneyFuture<'a, FrontMoneyReads> {
        Box::pin(async move {
            let c = &mut *self.connection;
            let settings = company_money_settings(c, &actor.company_id)
                .await
                .map_err(to_business)?;
            let preference = company_display_preference(c, &actor.company_id, &actor.user_id)
                .await
                .map_err(to_business)?;
            let scales = company_currency_scales(c, &actor.company_id)
                .await
                .map_err(to_business)?;
            let rates = company_fx_rates(c, &actor.company_id)
                .await
                .map_err(to_business)?;
            Ok(FrontMoneyReads {
                settings,
                preference,
                scales,
                rates,
                currencies: money_currency_views()?,
            })
        })
    }

    fn commit_preference<'a>(
        &'a mut self,
        command_actor: &'a CommandActor,
        currency: &'a str,
        key: &'a str,
        now: i64,
    ) -> FrontMoneyFuture<'a, PreferenceResult> {
        Box::pin(async move {
            let c = &mut *self.connection;
            lock_company_money_write_sources(c)
                .await
                .map_err(to_business)?;
            let company = command_actor.company_id.as_str().to_owned();
            let user_id = command_actor.user_id.as_str().to_owned();
            let input = PreferenceInput {
                currency: currency.to_owned(),
            };
            let record_id = money_preference_record_id(&company, &user_id);
            let fingerprint = money_preference_fingerprint(command_actor, &input)?;
            if let Some(receipt) = money_command_receipt(c, key).await.map_err(to_business)? {
                if replay_matches(
                    &receipt.request_hash,
                    &fingerprint,
                    &receipt.operation,
                    MONEY_PREFERENCE_OPERATION,
                    &receipt.record_id,
                    &record_id,
                ) {
                    return serde_json::from_value(receipt.result).map_err(|_| unavailable());
                }
                return Err(idempotency_conflict());
            }
            let result = PreferenceResult {
                currency: currency.to_owned(),
            };
            let values = vec![
                serde_json::json!(company),
                serde_json::json!(user_id),
                serde_json::json!(currency),
                serde_json::json!(now),
            ];
            let mut repository =
                PgFinanceOwnerWriteRepository::new(c, command_actor.company_id.clone());
            repository.set_actor(
                command_actor.user_id.as_str(),
                command_actor.assignment_id.as_str(),
            )?;
            {
                let envelope = repository.envelope_mut();
                envelope.operation = Some(MONEY_PREFERENCE_OPERATION.to_owned());
                envelope.record_id = Some(record_id);
                envelope.request_hash = Some(fingerprint);
                envelope.result = Some(serde_json::to_value(&result).map_err(|_| unavailable())?);
                envelope.authority = Some(money_receipt_authority(command_actor)?);
            }
            execute_command(
                "currency_preference_insert",
                values,
                key,
                now,
                &mut repository,
            )
            .await?;
            Ok(result)
        })
    }
}

/// G6 front tax-document view on the caller's connection, over the
/// same Postgres ports the holdings backend binds. `enabled` mirrors
/// that backend; the view path never asserts rollout.
pub async fn pg_front_tax_document(
    connection: &mut PgConnection,
    enabled: Option<Arc<dyn TaxDocumentEnabledPort>>,
    actor: &TaxDocumentActor,
    invoice_id: &str,
    app: &str,
) -> Result<TaxDocumentView, BusinessError> {
    front_tax_document(
        PgTaxDocumentPorts::new(connection, enabled),
        actor,
        invoice_id,
        app,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, UserId};
    use erpx_workflow_server::public::commands::{CommandJson, WorkAuthority};

    fn actor(branch: CommandField<String>, iam: CommandField<CommandJson>) -> CommandActor {
        CommandActor {
            user_id: UserId::new("u1").unwrap(),
            assignment_id: AssignmentId::new("a1").unwrap(),
            role: "cashier".to_owned(),
            company_id: CompanyId::new("c1").unwrap(),
            branch_id: branch,
            department_id: CommandField::Omitted,
            authority: CommandField::Value(WorkAuthority {
                session_id: "s1".to_owned(),
                revision: 3,
                assignment_version: 2,
            }),
            iam,
            assignment_scope_kind: "holding".to_owned(),
            assignment_scope_node_id: None,
        }
    }

    #[test]
    fn receipt_authority_pins_session_and_scope_presence() {
        let null_branch =
            money_receipt_authority(&actor(CommandField::Null, CommandField::Omitted)).unwrap();
        assert_eq!(null_branch["role"], "cashier");
        assert_eq!(null_branch["assignmentId"], "a1");
        assert_eq!(null_branch["iam"], Value::Null);
        assert_eq!(null_branch["sessionId"], "s1");
        assert_eq!(null_branch["revision"], 3);
        assert_eq!(null_branch["assignmentVersion"], 2);
        assert_eq!(null_branch["companyId"], "c1");
        assert_eq!(null_branch["branchId"], Value::Null);
        assert!(null_branch.get("departmentId").is_none());

        let iam = CommandJson::from_serializable(&serde_json::json!({"permissions": ["pos.read"]}))
            .unwrap();
        let valued = money_receipt_authority(&actor(
            CommandField::Value("b1".to_owned()),
            CommandField::Value(iam),
        ))
        .unwrap();
        assert_eq!(valued["branchId"], "b1");
        assert_eq!(valued["iam"]["permissions"][0], "pos.read");
    }
}
