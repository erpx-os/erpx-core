//! Actual Organization nodes used to create a Service Agreement; no grant.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::{Connection, PgConnection};
type Error = PgTransactionError<BusinessError>;
type Unit = (String, i32, String, String);
pub const LOCK_SQL: &str = "LOCK TABLE organization_nodes IN SHARE MODE";
pub const BRANCH_IMAGE_SQL: &str = "SELECT encode(sha256(convert_to(to_jsonb(n)::text,'UTF8')),'hex') FROM organization_nodes n WHERE n.id=$1 AND n.company_id=$2 AND n.kind IN ('branch','headquarters') AND n.status='active' FOR SHARE OF n";
pub const DEPARTMENT_IMAGE_SQL: &str = "SELECT encode(sha256(convert_to(to_jsonb(n)::text,'UTF8')),'hex') FROM organization_nodes n WHERE n.id=$1 AND n.company_id=$2 AND n.kind='department' AND n.branch_id=$3 AND n.status='active' FOR SHARE OF n";
pub const ISOLATION_SQL: &str = "SHOW transaction_isolation";
pub const UNIT_SQL: &str = "SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text";
#[derive(Clone, Debug, Eq, PartialEq)]
struct Image {
    branch: String,
    department: Option<String>,
}
pub struct CurrentAgreementOrganization {
    company: CompanyId,
    branch: String,
    department: Option<String>,
    image: Image,
    unit: Unit,
}
impl CurrentAgreementOrganization {
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || capture(c, &self.company, &self.branch, self.department.as_deref())
                .await?
                .as_ref()
                != Some(&self.image)
        {
            return Err(changed());
        }
        Ok(())
    }
}
pub async fn lock_agreement_organization_sources(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("ORGANIZATION_TRANSACTION_REQUIRED").into());
    }
    sqlx::query(LOCK_SQL)
        .execute(c)
        .await?;
    Ok(())
}
pub async fn read_agreement_organization(
    c: &mut PgConnection,
    company: &CompanyId,
    branch: &str,
    department: Option<&str>,
) -> Result<Option<CurrentAgreementOrganization>, Error> {
    let unit = unit(c).await?;
    Ok(capture(c, company, branch, department)
        .await?
        .map(|image| CurrentAgreementOrganization {
            company: company.clone(),
            branch: branch.into(),
            department: department.map(str::to_owned),
            image,
            unit,
        }))
}
async fn capture(
    c: &mut PgConnection,
    company: &CompanyId,
    branch: &str,
    department: Option<&str>,
) -> Result<Option<Image>, Error> {
    let branch_image:Option<String>=sqlx::query_scalar(BRANCH_IMAGE_SQL).bind(branch).bind(company.as_str()).fetch_optional(&mut *c).await?;
    let Some(branch_image) = branch_image else {
        return Ok(None);
    };
    let department_image = if let Some(id) = department {
        let image:Option<String>=sqlx::query_scalar(DEPARTMENT_IMAGE_SQL).bind(id).bind(company.as_str()).bind(branch).fetch_optional(c).await?;
        let Some(image) = image else { return Ok(None) };
        Some(image)
    } else {
        None
    };
    Ok(Some(Image {
        branch: branch_image,
        department: department_image,
    }))
}
async fn unit(c: &mut PgConnection) -> Result<Unit, Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>(ISOLATION_SQL)
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("ORGANIZATION_SERIALIZABLE_REQUIRED").into());
    }
    Ok(sqlx::query_as(UNIT_SQL).fetch_one(c).await?)
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_SERVICE_ORGANIZATION_CHANGED",
        "The original Service Organization source changed.",
    )
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_sql_takes_share_lock_on_organization_nodes() {
        assert_eq!(LOCK_SQL, "LOCK TABLE organization_nodes IN SHARE MODE");
    }

    #[test]
    fn branch_image_sql_binds_branch_then_company_within_tenant() {
        assert!(BRANCH_IMAGE_SQL.contains("n.id=$1"));
        assert!(BRANCH_IMAGE_SQL.contains("n.company_id=$2"));
        assert!(BRANCH_IMAGE_SQL.contains("n.kind IN ('branch','headquarters')"));
        assert!(BRANCH_IMAGE_SQL.contains("n.status='active'"));
        assert!(BRANCH_IMAGE_SQL.contains("FOR SHARE OF n"));
        assert!(!BRANCH_IMAGE_SQL.contains('?'));
    }

    #[test]
    fn department_image_sql_binds_department_company_then_branch() {
        assert!(DEPARTMENT_IMAGE_SQL.contains("n.id=$1"));
        assert!(DEPARTMENT_IMAGE_SQL.contains("n.company_id=$2"));
        assert!(DEPARTMENT_IMAGE_SQL.contains("n.kind='department'"));
        assert!(DEPARTMENT_IMAGE_SQL.contains("n.branch_id=$3"));
        assert!(DEPARTMENT_IMAGE_SQL.contains("n.status='active'"));
        assert!(DEPARTMENT_IMAGE_SQL.contains("FOR SHARE OF n"));
        assert!(!DEPARTMENT_IMAGE_SQL.contains('?'));
    }

    #[test]
    fn unit_sql_identifies_the_serializable_transaction() {
        assert_eq!(ISOLATION_SQL, "SHOW transaction_isolation");
        assert!(UNIT_SQL.contains("current_database()"));
        assert!(UNIT_SQL.contains("pg_backend_pid()"));
        assert!(UNIT_SQL.contains("pg_current_xact_id()::text"));
        assert!(UNIT_SQL.contains("pg_postmaster_start_time()::text"));
    }

    #[test]
    fn changed_error_is_the_agreement_conflict() {
        let PgTransactionError::Business(error) = changed() else {
            panic!("changed error must stay a business error");
        };
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "FIELD_SERVICE_ORGANIZATION_CHANGED");
    }

    #[test]
    fn image_equality_requires_branch_and_department_match() {
        let image = Image {
            branch: "b1".into(),
            department: Some("d1".into()),
        };
        assert_eq!(
            image,
            Image {
                branch: "b1".into(),
                department: Some("d1".into()),
            }
        );
        assert_ne!(
            image,
            Image {
                branch: "b1".into(),
                department: Some("d2".into()),
            }
        );
        assert_ne!(
            image,
            Image {
                branch: "b1".into(),
                department: None,
            }
        );
        assert_ne!(
            image,
            Image {
                branch: "b2".into(),
                department: Some("d1".into()),
            }
        );
    }
}
