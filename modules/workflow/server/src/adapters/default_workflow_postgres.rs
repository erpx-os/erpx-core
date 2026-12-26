use crate::application::default_workflow::SelectionStore;
use crate::domain::default_workflow::{Origin, Selection};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::{Connection, PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

const CURRENT: &str = "SELECT company_id,product,workflow,version,origin \
 FROM default_workflow_selections WHERE company_id=$1 AND product=$2";
const INSTALL: &str = "INSERT INTO default_workflow_selections(company_id,product,workflow,version,origin,created_at,updated_at) \
 VALUES($1,$2,$3,$4,$5,floor(extract(epoch FROM clock_timestamp())*1000)::bigint,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 ON CONFLICT(company_id,product) DO NOTHING";
const REPLACE: &str = "UPDATE default_workflow_selections \
 SET workflow=$3,version=$4,origin=$5,updated_at=floor(extract(epoch FROM clock_timestamp())*1000)::bigint \
 WHERE company_id=$1 AND product=$2 AND workflow=$6 AND version=$7 AND origin='default'";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgDefaultWorkflowSelectionStore;

impl PgDefaultWorkflowSelectionStore {
    pub const fn new() -> Self {
        Self
    }
}

fn stored_origin(origin: Origin) -> &'static str {
    match origin {
        Origin::Default => "default",
        Origin::Published => "published",
    }
}

fn origin_from_stored(stored: &str) -> Result<Origin, BusinessError> {
    match stored {
        "default" => Ok(Origin::Default),
        "published" => Ok(Origin::Published),
        _ => Err(source_invalid()),
    }
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "DEFAULT_WORKFLOW_SOURCE_INVALID",
        "The stored default workflow selection is invalid.",
    )
}

fn selection_from_stored(
    company: &CompanyId,
    product: &str,
    stored_company: &str,
    stored_product: &str,
    workflow: &str,
    version: i64,
    origin: &str,
) -> Result<Selection, Error> {
    if stored_company != company.as_str() {
        return Err(source_invalid().into());
    }
    if stored_product != product {
        return Err(BusinessError::invalid(
            "DEFAULT_WORKFLOW_PRODUCT_MISMATCH",
            "The current workflow selection belongs to a different product.",
        )
        .into());
    }
    let selection = Selection {
        product: stored_product.to_owned(),
        workflow: workflow.to_owned(),
        version,
        origin: origin_from_stored(origin)?,
    };
    selection.validate()?;
    Ok(selection)
}

fn install_conflict() -> Error {
    PgTransactionError::Persistence(PersistenceError::serialization_failure(
        "DEFAULT_WORKFLOW_INSTALL_CONFLICT",
    ))
}

fn install_outcome(inserted: bool, winner_visible: bool) -> Result<bool, Error> {
    match (inserted, winner_visible) {
        (true, _) => Ok(true),
        (false, true) => Ok(false),
        (false, false) => Err(install_conflict()),
    }
}

fn replaceable(expected: &Selection, selection: &Selection) -> Result<(), Error> {
    if expected.origin != Origin::Default
        || selection.origin != Origin::Default
        || expected.product != selection.product
    {
        return Err(source_invalid().into());
    }
    Ok(())
}

async fn stored_row(
    connection: &mut PgConnection,
    company: &CompanyId,
    product: &str,
) -> Result<Option<sqlx::postgres::PgRow>, Error> {
    require_transaction(connection)?;
    Ok(sqlx::query(CURRENT)
        .bind(company.as_str())
        .bind(product)
        .fetch_optional(&mut *connection)
        .await?)
}

fn require_transaction(connection: &PgConnection) -> Result<(), Error> {
    if connection.is_in_transaction() {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Unavailable,
            "DEFAULT_WORKFLOW_TRANSACTION_REQUIRED",
            "A caller transaction is required.",
        )
        .into())
    }
}

impl SelectionStore<PgConnection> for PgDefaultWorkflowSelectionStore {
    fn current<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
        product: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Option<Selection>, Error>> + Send + 'a>> {
        Box::pin(async move {
            let Some(row) = stored_row(connection, company, product).await? else {
                return Ok(None);
            };
            let stored_company: String = row.try_get("company_id")?;
            let stored_product: String = row.try_get("product")?;
            let workflow: String = row.try_get("workflow")?;
            let version: i64 = row.try_get("version")?;
            let origin: String = row.try_get("origin")?;
            selection_from_stored(
                company,
                product,
                &stored_company,
                &stored_product,
                &workflow,
                version,
                &origin,
            )
            .map(Some)
        })
    }

    fn install<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
        selection: &'a Selection,
    ) -> Pin<Box<dyn Future<Output = Result<bool, Error>> + Send + 'a>> {
        Box::pin(async move {
            require_transaction(connection)?;
            selection.validate()?;
            let result = sqlx::query(INSTALL)
                .bind(company.as_str())
                .bind(&selection.product)
                .bind(&selection.workflow)
                .bind(selection.version)
                .bind(stored_origin(selection.origin))
                .execute(&mut *connection)
                .await?;
            if result.rows_affected() == 1 {
                return install_outcome(true, false);
            }
            let winner = stored_row(connection, company, &selection.product).await?;
            install_outcome(false, winner.is_some())
        })
    }

    fn replace<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
        expected: &'a Selection,
        selection: &'a Selection,
    ) -> Pin<Box<dyn Future<Output = Result<bool, Error>> + Send + 'a>> {
        Box::pin(async move {
            require_transaction(connection)?;
            expected.validate()?;
            selection.validate()?;
            replaceable(expected, selection)?;
            let result = sqlx::query(REPLACE)
                .bind(company.as_str())
                .bind(&selection.product)
                .bind(&selection.workflow)
                .bind(selection.version)
                .bind(stored_origin(selection.origin))
                .bind(&expected.workflow)
                .bind(expected.version)
                .execute(&mut *connection)
                .await?;
            if result.rows_affected() == 1 {
                return install_outcome(true, false);
            }
            let winner = stored_row(connection, company, &selection.product).await?;
            install_outcome(false, winner.is_some())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn company() -> CompanyId {
        CompanyId::new("company-1").unwrap()
    }

    fn business(error: Error) -> BusinessError {
        match error {
            Error::Business(error) => error,
            Error::Persistence(error) => panic!("expected business error, got {error:?}"),
        }
    }

    #[test]
    fn origin_maps_exactly_and_roundtrips() {
        assert_eq!(stored_origin(Origin::Default), "default");
        assert_eq!(stored_origin(Origin::Published), "published");
        assert_eq!(origin_from_stored("default").unwrap(), Origin::Default);
        assert_eq!(origin_from_stored("published").unwrap(), Origin::Published);
    }

    #[test]
    fn unknown_stored_origin_fails_closed() {
        for stored in ["", "DEFAULT", "Default", "custom", " default", "default "] {
            let error = origin_from_stored(stored).unwrap_err();
            assert_eq!(error.code, "DEFAULT_WORKFLOW_SOURCE_INVALID", "{stored:?}");
            assert_eq!(error.kind, FailureKind::Unavailable, "{stored:?}");
        }
    }

    #[test]
    fn stored_row_maps_to_selection_for_both_origins() {
        let company = company();
        let published = selection_from_stored(
            &company,
            "finance",
            "company-1",
            "finance",
            "custom",
            2,
            "published",
        )
        .unwrap();
        assert_eq!(published.origin, Origin::Published);
        assert_eq!(published.workflow, "custom");
        let default = selection_from_stored(
            &company,
            "finance",
            "company-1",
            "finance",
            "approve",
            3,
            "default",
        )
        .unwrap();
        assert_eq!(default.origin, Origin::Default);
        assert_eq!(default.version, 3);
    }

    #[test]
    fn stored_row_from_another_company_fails_closed() {
        let error = business(
            selection_from_stored(
                &company(),
                "finance",
                "company-2",
                "finance",
                "custom",
                2,
                "published",
            )
            .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SOURCE_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn stored_row_for_another_product_is_a_mismatch() {
        let error = business(
            selection_from_stored(
                &company(),
                "finance",
                "company-1",
                "people",
                "custom",
                2,
                "published",
            )
            .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_PRODUCT_MISMATCH");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn stored_row_with_invalid_facts_fails_closed() {
        let company = company();
        for (workflow, version, origin) in [
            ("custom", 0, "published"),
            ("custom", -1, "published"),
            ("", 2, "published"),
            ("custom", 2, "archived"),
        ] {
            assert!(
                selection_from_stored(
                    &company,
                    "finance",
                    "company-1",
                    "finance",
                    workflow,
                    version,
                    origin,
                )
                .is_err(),
                "{workflow:?} {version} {origin:?}"
            );
        }
    }

    #[test]
    fn read_is_scoped_to_company_and_product() {
        assert!(
            CURRENT.contains("WHERE company_id=$1 AND product=$2"),
            "{CURRENT}"
        );
    }

    #[test]
    fn install_never_overwrites_an_existing_selection() {
        assert!(
            INSTALL.contains("ON CONFLICT(company_id,product) DO NOTHING"),
            "{INSTALL}"
        );
        assert!(
            INSTALL.contains("INSERT INTO default_workflow_selections"),
            "{INSTALL}"
        );
    }

    #[test]
    fn install_reports_inserted_and_visible_winner_without_retry() {
        assert!(install_outcome(true, false).unwrap());
        assert!(install_outcome(true, true).unwrap());
        assert!(!install_outcome(false, true).unwrap());
    }

    #[test]
    fn install_conflict_with_invisible_winner_is_retryable() {
        let Error::Persistence(error) = install_outcome(false, false).unwrap_err() else {
            panic!("expected persistence error");
        };
        assert_eq!(error.code, "DEFAULT_WORKFLOW_INSTALL_CONFLICT");
        assert_eq!(error.sql_state(), Some("40001"));
        assert!(error.retryable());
    }

    #[test]
    fn replace_is_cas_guarded_on_expected_retired_default() {
        assert!(
            REPLACE.contains("UPDATE default_workflow_selections"),
            "{REPLACE}"
        );
        assert!(
            REPLACE.contains("SET workflow=$3,version=$4,origin=$5"),
            "{REPLACE}"
        );
        assert!(
            REPLACE.contains(
                "WHERE company_id=$1 AND product=$2 AND workflow=$6 AND version=$7 AND origin='default'"
            ),
            "{REPLACE}"
        );
        assert!(!REPLACE.contains("INSERT"), "{REPLACE}");
        assert!(!REPLACE.contains("ON CONFLICT"), "{REPLACE}");
    }

    #[test]
    fn replaceable_accepts_only_default_origin_same_product() {
        let expected = Selection {
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version: 2,
            origin: Origin::Default,
        };
        let selection = Selection {
            version: 3,
            ..expected.clone()
        };
        assert!(replaceable(&expected, &selection).is_ok());
        let published_expected = Selection {
            workflow: "custom".to_owned(),
            origin: Origin::Published,
            ..expected.clone()
        };
        let error = business(replaceable(&published_expected, &selection).unwrap_err());
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SOURCE_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let published_selection = Selection {
            origin: Origin::Published,
            ..selection.clone()
        };
        let error = business(replaceable(&expected, &published_selection).unwrap_err());
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SOURCE_INVALID");
        let other_product = Selection {
            product: "people".to_owned(),
            ..selection.clone()
        };
        let error = business(replaceable(&expected, &other_product).unwrap_err());
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SOURCE_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn store_constructs_as_default() {
        assert_eq!(
            PgDefaultWorkflowSelectionStore::new(),
            PgDefaultWorkflowSelectionStore
        );
    }

    #[test]
    fn customized_origin_only_revision_is_not_replaceable() {
        let company = company();
        let customized = selection_from_stored(
            &company,
            "finance",
            "company-1",
            "finance",
            "approve",
            2,
            "published",
        )
        .unwrap();
        assert_eq!(customized.origin, Origin::Published);
        let successor = Selection {
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version: 3,
            origin: Origin::Default,
        };
        let error = business(replaceable(&customized, &successor).unwrap_err());
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SOURCE_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert!(
            REPLACE.contains("workflow=$6 AND version=$7 AND origin='default'"),
            "{REPLACE}"
        );
    }
}
