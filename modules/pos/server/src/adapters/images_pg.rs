//! PostgreSQL adapter for the POS-owned database facts of
//! [`PosImageStorePort`]: catalog version/branch membership reads, the prior
//! image-source probe, the `pos_product_images` insert (registry kind
//! `images_writeposproductimages1_60`, `ON CONFLICT(id) DO NOTHING` exactly
//! as the TS statement) and the bound image-source read (registry kind
//! `pos_lock_product_image_source`, read mode: both product binds null).
//!
//! File-byte, attachment-set, scanning, preview, commerce-version,
//! access-event and `catalog.image` bind effects are cross-owner or
//! command-unit work: composition overrides those trait methods over this
//! adapter, and the inherited defaults fail closed with
//! `POS_IMAGE_STORE_UNAVAILABLE` until it does. All SQL is POS-owned except
//! the attachments join predicates, which mirror the existing
//! `require_pos_image_source` read in `adapters/commands.rs`.
use crate::application::commands::PosFuture;
use crate::application::images::{ImageSourceFacts, PosImageStorePort, ProductImageRow};
use crate::domain::commands::PosActor;
use crate::domain::images::{image_input, store_unavailable};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::{Connection, PgConnection, Row};

/// TS `readPosCatalog1` predicate (`images_readposcatalog_531`); the
/// `product_id` projection is dropped because only `version` is consumed.
pub const CATALOG_VERSION_SQL: &str =
    "SELECT version FROM pos_catalog WHERE product_id=$1 AND company_id=$2";
/// TS `readPosRegisterCatalog1` (`core_readposregistercatalog_524`).
pub const CATALOG_IN_BRANCH_SQL: &str = "SELECT rc.product_id FROM pos_register_catalog rc JOIN pos_registers r ON r.id=rc.register_id WHERE rc.product_id=$1 AND r.branch_id=$2 AND r.company_id=$3";
/// TS `readPosProductImages1` (`images_readposproductimages_532`).
pub const PRIOR_IMAGE_SOURCE_SQL: &str = "SELECT attachment_source_id FROM pos_product_images WHERE id=$1 AND company_id=$2 AND product_id=$3";
/// TS `writePosProductImages1` (`images_writeposproductimages1_60`).
pub const WRITE_PRODUCT_IMAGE_SQL: &str = "INSERT INTO pos_product_images(id,company_id,product_id,object_key,thumbnail_key,sha256,width,height,mime_type,source,metadata_json,created_by,created_at,attachment_source_id,attachment_link_id,attachment_set_id,thumbnail_checksum_sha256) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11::jsonb,$12,$13,$14,$15,$16,$17) ON CONFLICT(id) DO NOTHING";
/// TS `requirePosImageSource` read (`pos_lock_product_image_source`):
/// image facts plus set/link states under the scanning/binding join.
pub const IMAGE_SOURCE_SQL: &str = "SELECT image.product_id,image.object_key,image.thumbnail_key,image.mime_type,image.sha256,image.thumbnail_checksum_sha256,image.attachment_source_id,image.attachment_link_id,image.attachment_set_id,set_row.state set_state,link.state link_state FROM pos_product_images image JOIN attachments source ON source.id=image.attachment_source_id AND source.company_id=image.company_id AND source.owner_type='product' AND source.owner_id=image.product_id AND source.source_state='available' AND source.checksum_sha256=image.sha256 AND source.object_key=image.object_key JOIN attachment_links link ON link.id=image.attachment_link_id AND link.attachment_id=source.id JOIN attachment_sets set_row ON set_row.id=image.attachment_set_id AND link.set_id=set_row.id AND set_row.company_id=image.company_id AND set_row.target_type='product' AND set_row.target_id=image.product_id AND set_row.purpose_key='product_image' AND set_row.component_kind='record' WHERE image.id=$1 AND image.company_id=$2 AND ($3::text IS NULL OR image.product_id=$4) FOR SHARE OF image,source,link,set_row";

fn unavailable(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "POS_IMAGE_UNAVAILABLE", message)
}

fn invalid_id(value: &str) -> bool {
    value.is_empty() || value.chars().count() > 200
}

pub struct PgPosImageStore<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgPosImageStore<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn ready(&mut self) -> Result<(), BusinessError> {
        if !self.connection.is_in_transaction()
            || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| store_unavailable())?
                != "serializable"
        {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_IMAGE_SERIALIZABLE_REQUIRED",
                "The POS image store requires a serializable transaction.",
            ));
        }
        Ok(())
    }
}

impl PosImageStorePort for PgPosImageStore<'_> {
    fn catalog_version<'a>(
        &'a mut self,
        company: &'a CompanyId,
        product_id: &'a str,
    ) -> PosFuture<'a, Option<i64>> {
        Box::pin(async move {
            self.ready().await?;
            if invalid_id(product_id) {
                return Err(image_input());
            }
            sqlx::query_scalar::<_, i64>(CATALOG_VERSION_SQL)
                .bind(product_id)
                .bind(company.as_str())
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| store_unavailable())
        })
    }

    fn catalog_in_branch<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch_id: &'a str,
        product_id: &'a str,
    ) -> PosFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            if invalid_id(branch_id) || invalid_id(product_id) {
                return Err(image_input());
            }
            let row: Option<String> = sqlx::query_scalar(CATALOG_IN_BRANCH_SQL)
                .bind(product_id)
                .bind(branch_id)
                .bind(company.as_str())
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| store_unavailable())?;
            Ok(row.is_some())
        })
    }

    fn prior_image_source_id<'a>(
        &'a mut self,
        company: &'a CompanyId,
        product_id: &'a str,
        image_id: &'a str,
    ) -> PosFuture<'a, Option<String>> {
        Box::pin(async move {
            self.ready().await?;
            if invalid_id(product_id) || invalid_id(image_id) {
                return Err(image_input());
            }
            let row: Option<Option<String>> = sqlx::query_scalar(PRIOR_IMAGE_SOURCE_SQL)
                .bind(image_id)
                .bind(company.as_str())
                .bind(product_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| store_unavailable())?;
            Ok(row.flatten().filter(|value| !value.is_empty()))
        })
    }

    fn write_product_image<'a>(
        &'a mut self,
        actor: &'a PosActor,
        row: &'a ProductImageRow,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            if invalid_id(&row.image_id)
                || invalid_id(&row.product_id)
                || row.width <= 0
                || row.height <= 0
            {
                return Err(image_input());
            }
            sqlx::query(WRITE_PRODUCT_IMAGE_SQL)
                .bind(&row.image_id)
                .bind(actor.company_id.as_str())
                .bind(&row.product_id)
                .bind(row.object_key.as_deref())
                .bind(&row.thumbnail_key)
                .bind(&row.sha256)
                .bind(row.width)
                .bind(row.height)
                .bind(&row.mime)
                .bind(&row.source)
                .bind(&row.metadata_json)
                .bind(&row.created_by)
                .bind(row.created_at)
                .bind(&row.attachment_source_id)
                .bind(&row.attachment_link_id)
                .bind(&row.attachment_set_id)
                .bind(row.thumbnail_checksum_sha256.as_deref())
                .execute(&mut *self.connection)
                .await
                .map_err(|_| store_unavailable())?;
            Ok(())
        })
    }

    fn require_image_source<'a>(
        &'a mut self,
        actor: &'a PosActor,
        image_id: &'a str,
    ) -> PosFuture<'a, ImageSourceFacts> {
        Box::pin(async move {
            self.ready().await?;
            if invalid_id(image_id) {
                return Err(image_input());
            }
            let row = sqlx::query(IMAGE_SOURCE_SQL)
                .bind(image_id)
                .bind(actor.company_id.as_str())
                .bind(None::<&str>)
                .bind(None::<&str>)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| store_unavailable())?
                .ok_or_else(|| {
                    unavailable(
                        "Product image is unavailable until its File Source passes scanning.",
                    )
                })?;
            if row
                .try_get::<String, _>("set_state")
                .map_err(|_| store_unavailable())?
                != "bound"
                || row
                    .try_get::<String, _>("link_state")
                    .map_err(|_| store_unavailable())?
                    != "bound"
            {
                return Err(unavailable(
                    "Product image has no current bound File Source.",
                ));
            }
            Ok(ImageSourceFacts {
                product_id: row.try_get("product_id").map_err(|_| store_unavailable())?,
                object_key: row.try_get("object_key").map_err(|_| store_unavailable())?,
                thumbnail_key: row
                    .try_get("thumbnail_key")
                    .map_err(|_| store_unavailable())?,
                mime_type: row.try_get("mime_type").map_err(|_| store_unavailable())?,
                sha256: row.try_get("sha256").map_err(|_| store_unavailable())?,
                // Nullable in schema; TS returns it as-is and the checksum
                // comparison then fails closed as a mismatch.
                thumbnail_checksum_sha256: row
                    .try_get::<Option<String>, _>("thumbnail_checksum_sha256")
                    .map_err(|_| store_unavailable())?
                    .unwrap_or_default(),
                attachment_source_id: row
                    .try_get("attachment_source_id")
                    .map_err(|_| store_unavailable())?,
                attachment_link_id: row
                    .try_get("attachment_link_id")
                    .map_err(|_| store_unavailable())?,
                attachment_set_id: row
                    .try_get("attachment_set_id")
                    .map_err(|_| store_unavailable())?,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Exact registry literals (owner_writes/read_tail_r34_reads) with `?`
    // translated to numbered binds; the `?::jsonb` cast travels with its
    // placeholder as `$11::jsonb`.
    const EXPECTED: &[(&str, &str, usize)] = &[
        (
            CATALOG_VERSION_SQL,
            "SELECT version FROM pos_catalog WHERE product_id=$1 AND company_id=$2",
            2,
        ),
        (
            CATALOG_IN_BRANCH_SQL,
            "SELECT rc.product_id FROM pos_register_catalog rc JOIN pos_registers r ON r.id=rc.register_id WHERE rc.product_id=$1 AND r.branch_id=$2 AND r.company_id=$3",
            3,
        ),
        (
            PRIOR_IMAGE_SOURCE_SQL,
            "SELECT attachment_source_id FROM pos_product_images WHERE id=$1 AND company_id=$2 AND product_id=$3",
            3,
        ),
        (WRITE_PRODUCT_IMAGE_SQL, "INSERT INTO pos_product_images(id,company_id,product_id,object_key,thumbnail_key,sha256,width,height,mime_type,source,metadata_json,created_by,created_at,attachment_source_id,attachment_link_id,attachment_set_id,thumbnail_checksum_sha256) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11::jsonb,$12,$13,$14,$15,$16,$17) ON CONFLICT(id) DO NOTHING", 17),
    ];

    #[test]
    fn image_store_sql_matches_registry_literals() {
        for (sql, expected, binds) in EXPECTED {
            assert_eq!(*sql, *expected);
            assert_eq!(sql.matches('$').count(), *binds, "bind count drifted");
        }
        assert!(IMAGE_SOURCE_SQL.contains("FOR SHARE OF image,source,link,set_row"));
        assert!(IMAGE_SOURCE_SQL.contains("source.source_state='available'"));
        assert_eq!(IMAGE_SOURCE_SQL.matches('$').count(), 4);
    }

    #[test]
    fn writes_are_insert_only_and_reads_are_select_only() {
        for sql in [
            CATALOG_VERSION_SQL,
            CATALOG_IN_BRANCH_SQL,
            PRIOR_IMAGE_SOURCE_SQL,
            IMAGE_SOURCE_SQL,
        ] {
            assert!(sql.starts_with("SELECT "), "{sql}");
        }
        assert!(WRITE_PRODUCT_IMAGE_SQL.starts_with("INSERT INTO pos_product_images"));
    }
}
