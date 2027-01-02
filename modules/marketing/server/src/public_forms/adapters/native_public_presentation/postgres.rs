//! PostgreSQL unit for the native anonymous public-form presentation.
//!
//! Executes only on the caller's connection (composition owns the
//! transaction and any purchase/module witness; this unit never commits).
//! Reads are the exact retired predicates: the active-form source, the
//! lane-40 exact content row, and the Files owner's approved-creative
//! projection. Cross-owner tables are read, never written.
use super::application::{load, Unit, UnitFuture};
use super::domain::{self, presentation_value, provider_value, ContentRow, MediaRow, ProviderRow};
use crate::public_forms::adapters::native_public_submission::domain::refs;
use crate::public_forms::adapters::native_public_form::domain::FormRow;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{PgConnection, Row};

type E = BusinessError;

/// Active-form source (retired `active-form-public`), typed projection.
pub const FORM_SQL: &str = "SELECT id::text AS id,company_id::text AS company_id,name::text AS name,version::bigint AS version,preview_json::text AS preview_json,configuration_json::text AS configuration_json FROM marketing_assets WHERE id=$1 AND kind='form' AND status='active'";

/// Lane-40 form-content row: exact company, version, kind and status.
pub const CONTENT_SQL: &str = "SELECT id::text AS id,version::bigint AS version,preview_json::text AS preview_json FROM marketing_assets WHERE id=$2 AND company_id=$1 AND version=$3 AND kind='content' AND status='active'";

/// Files owner's approved-creative projection (`RD_FILES_MARKETING_CREATIVE`):
/// the publication row only when the bound link/set/attachment chain and the
/// exact marketing-asset target are approved.
pub const MEDIA_SQL: &str = "SELECT p.id::text AS id,p.alt_text::text AS alt_text,p.revision::bigint AS revision,p.derivative_media_type::text AS derivative_media_type FROM attachment_publications p WHERE p.id=$1 AND EXISTS(SELECT 1 FROM attachment_publications p JOIN attachment_links l ON l.id=p.source_link_id AND l.state='bound' JOIN attachment_sets s ON s.id=l.set_id AND s.company_id=p.company_id AND s.state='bound' JOIN attachments a ON a.id=l.attachment_id AND a.company_id=p.company_id AND a.source_state='available' WHERE p.id=$2 AND p.company_id=$3 AND p.state='approved' AND p.target_type='marketing_asset' AND p.target_id=$4 AND s.target_type=p.target_type AND s.target_id=p.target_id AND s.purpose_key='creative')";

pub const PROVIDER_SQL: &str = "SELECT id::text AS id,name::text AS name,version::bigint AS version,configuration_json::text AS configuration_json FROM marketing_assets WHERE id=$2 AND company_id=$1 AND version=$3 AND kind='provider' AND status='active'";

pub struct PgUnit<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgUnit<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }
}

fn text(row: &sqlx::postgres::PgRow, key: &str) -> Result<String, E> {
    row.try_get::<Option<String>, _>(key)
        .map_err(|_| domain::unavailable())?
        .ok_or_else(domain::unavailable)
}

fn integer(row: &sqlx::postgres::PgRow, key: &str) -> Result<i64, E> {
    row.try_get::<Option<i64>, _>(key)
        .map_err(|_| domain::unavailable())?
        .ok_or_else(domain::unavailable)
}

impl Unit for PgUnit<'_> {
    fn form<'a>(&'a mut self, form_id: &'a str) -> UnitFuture<'a, Option<FormRow>> {
        Box::pin(async move {
            let row = sqlx::query(FORM_SQL)
                .bind(form_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| domain::unavailable())?;
            row.map(|row| {
                Ok::<_, E>(FormRow {
                    id: text(&row, "id")?,
                    company_id: text(&row, "company_id")?,
                    name: text(&row, "name")?,
                    version: integer(&row, "version")?,
                    preview_json: text(&row, "preview_json")?,
                    configuration_json: text(&row, "configuration_json")?,
                })
            })
            .transpose()
        })
    }

    fn content<'a>(
        &'a mut self,
        company_id: &'a str,
        asset_id: &'a str,
        version: i64,
    ) -> UnitFuture<'a, Option<ContentRow>> {
        Box::pin(async move {
            let row = sqlx::query(CONTENT_SQL)
                .bind(company_id)
                .bind(asset_id)
                .bind(version)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| domain::unavailable())?;
            row.map(|row| {
                Ok::<_, E>(ContentRow {
                    id: text(&row, "id")?,
                    version: integer(&row, "version")?,
                    preview_json: text(&row, "preview_json")?,
                })
            })
            .transpose()
        })
    }

    fn media<'a>(
        &'a mut self,
        company_id: &'a str,
        publication_id: &'a str,
        asset_id: &'a str,
    ) -> UnitFuture<'a, Option<MediaRow>> {
        Box::pin(async move {
            let row = sqlx::query(MEDIA_SQL)
                .bind(publication_id)
                .bind(publication_id)
                .bind(company_id)
                .bind(asset_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| domain::unavailable())?;
            row.map(|row| {
                Ok::<_, E>(MediaRow {
                    id: text(&row, "id")?,
                    alt_text: text(&row, "alt_text")?,
                    revision: integer(&row, "revision")?,
                    derivative_media_type: text(&row, "derivative_media_type")?,
                })
            })
            .transpose()
        })
    }
}

/// Run the presentation on a caller-owned connection. Composition wraps
/// this in its Holding transaction with the purchase/module witness.
pub async fn load_on_connection(connection: &mut PgConnection, form_id: &str) -> Result<Value, E> {
    load(&mut PgUnit::new(connection), form_id).await
}

pub async fn provider_on_connection(
    connection: &mut PgConnection,
    company_id: &str,
    asset_id: &str,
    version: i64,
) -> Result<Value, E> {
    let row = sqlx::query(PROVIDER_SQL)
        .bind(company_id)
        .bind(asset_id)
        .bind(version)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| domain::unavailable())?;
    let provider = row
        .map(|row| {
            Ok::<_, E>(ProviderRow {
                id: text(&row, "id")?,
                name: text(&row, "name")?,
                version: integer(&row, "version")?,
                configuration_json: text(&row, "configuration_json")?,
            })
        })
        .transpose()?;
    provider_value(provider.as_ref())
}

pub async fn readiness_on_connection(
    connection: &mut PgConnection,
    company_id: &str,
    configuration_json: &str,
) -> Result<Value, E> {
    let parsed = refs(configuration_json)?;
    let mut unit = PgUnit::new(connection);
    let content = match &parsed.content {
        Some((asset_id, version)) => unit.content(company_id, asset_id, *version).await?,
        None => None,
    };
    let media = match &parsed.media {
        Some(publication_id) => {
            let (asset_id, _) = parsed
                .content
                .as_ref()
                .ok_or_else(domain::unavailable)?;
            unit.media(company_id, publication_id, asset_id).await?
        }
        None => None,
    };
    presentation_value(&parsed, content.as_ref(), media.as_ref())
}

/// Pool-backed owner backend for the HTTP router. The lead must compose
/// the purchase/module witness around `load_on_connection` before mounting
/// this in production traffic; this backend alone performs no admission.
#[derive(Clone)]
pub struct PgBackend {
    pool: DatabasePool,
}

impl PgBackend {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl super::http::Backend for PgBackend {
    fn presentation<'a>(&'a self, form_id: &'a str) -> super::http::PresentationFuture<'a> {
        Box::pin(async move {
            let form_id = form_id.to_owned();
            PgUnitOfWork::new(self.pool.clone())
                .run::<_, E, _>(TransactionOptions::default(), move |connection| {
                    let form_id = form_id.clone();
                    Box::pin(async move {
                        load_on_connection(connection, &form_id)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => domain::unavailable(),
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_statements_keep_retired_predicates_and_binds() {
        assert!(FORM_SQL.contains("kind='form' AND status='active'"));
        assert_eq!(FORM_SQL.matches("$1").count(), 1);
        assert!(CONTENT_SQL.contains("company_id=$1 AND version=$3"));
        assert!(CONTENT_SQL.contains("kind='content' AND status='active'"));
        assert!(MEDIA_SQL.contains("p.state='approved'"));
        assert!(MEDIA_SQL.contains("p.target_type='marketing_asset'"));
        assert!(MEDIA_SQL.contains("s.purpose_key='creative'"));
        assert!(PROVIDER_SQL.contains("company_id=$1 AND version=$3"));
        assert!(PROVIDER_SQL.contains("kind='provider' AND status='active'"));
        assert_eq!(PROVIDER_SQL.matches("$1").count(), 1);
        assert_eq!(PROVIDER_SQL.matches("$2").count(), 1);
        assert_eq!(PROVIDER_SQL.matches("$3").count(), 1);
        for sql in [FORM_SQL, CONTENT_SQL, MEDIA_SQL, PROVIDER_SQL] {
            for banned in ["INSERT", "UPDATE ", "DELETE", "RETURNING", "FOR UPDATE"] {
                assert!(
                    !sql.contains(banned),
                    "presentation reads stay read-only: {banned}"
                );
            }
        }
    }
}
