use crate::adapters::branding::{BrandAttachmentTarget, BrandingError};
use erpx_platform_runtime_server::public::postgres::PersistenceError;
use erpx_platform_shared_server::public::CompanyId;
use sqlx::{Connection, PgConnection};

/// Opaque images of the Brand and Organization records. The Files owner
/// compares them before and after its deferred effects in the same transaction.
#[derive(Eq, PartialEq)]
pub struct BrandAttachmentReadWitness {
    brand: String,
    organization: String,
}

/// Take the legacy owner leases before the caller's first Holding snapshot.
pub async fn lock_brand_attachment_witness_sources(
    connection: &mut PgConnection,
) -> Result<(), BrandingError> {
    require_transaction(connection)?;
    for statement in [
        "LOCK TABLE organization_nodes IN SHARE ROW EXCLUSIVE MODE NOWAIT",
        "LOCK TABLE organization_brand_profiles,storefront_app_brands IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(&mut *connection)
            .await
            .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    }
    Ok(())
}

/// Capture the two legacy source images, retaining their null-slot semantics.
/// Source visibility and selected Company authority are checked by the caller.
pub async fn read_brand_attachment_witness(
    connection: &mut PgConnection,
    company: &CompanyId,
    target: BrandAttachmentTarget,
    target_id: &str,
) -> Result<BrandAttachmentReadWitness, BrandingError> {
    require_transaction(connection)?;
    let (scope_kind, profile_id, storefront, branch_id) = match target {
        BrandAttachmentTarget::Holding => ("holding", Some(target_id), false, None),
        BrandAttachmentTarget::Branch => (
            "branch",
            Some(target_id),
            false,
            Some(target_id).filter(|id| !id.is_empty()),
        ),
        BrandAttachmentTarget::CompanyStorefront => ("branch", None, true, None),
    };
    let (brand, organization) = sqlx::query_as(BRAND_ATTACHMENT_WITNESS_SQL)
        .bind(scope_kind)
        .bind(profile_id)
        .bind(company.as_str())
        .bind(storefront)
        .bind(branch_id)
        .fetch_one(connection)
        .await?;
    Ok(BrandAttachmentReadWitness {
        brand,
        organization,
    })
}

fn require_transaction(connection: &PgConnection) -> Result<(), BrandingError> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("BRAND_FILE_READ_TRANSACTION_REQUIRED").into());
    }
    Ok(())
}

const BRAND_ATTACHMENT_WITNESS_SQL: &str = r#"
SELECT jsonb_build_object(
    'profile', (SELECT to_jsonb(profile) FROM organization_brand_profiles profile
                WHERE profile.scope_kind=$1 AND profile.scope_id=$2),
    'storefront', (SELECT to_jsonb(storefront) FROM storefront_app_brands storefront
                   WHERE storefront.company_id=$3 AND $4)
)::text,
jsonb_build_object(
    'company', (SELECT to_jsonb(company) FROM organization_nodes company
                WHERE company.id=$3 AND company.kind='company'),
    'branch', (SELECT to_jsonb(branch) FROM organization_nodes branch
               WHERE branch.id=$5 AND branch.company_id=$3 AND branch.kind='branch')
)::text
"#;
