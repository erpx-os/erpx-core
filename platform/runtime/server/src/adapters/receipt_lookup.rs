use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::{future::Future, pin::Pin};

pub const SQL: &str = "SELECT command_id,operation,COALESCE(CASE WHEN authority_json IS JSON OBJECT THEN authority_json::jsonb->>'companyId' END,CASE WHEN result_json IS JSON OBJECT THEN result_json::jsonb->>'companyId' END) company_id,result_json,created_at FROM command_receipts WHERE command_id=$1";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Stored {
    pub id: String,
    pub op: String,
    pub company: String,
    pub result: Option<Value>,
    pub at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Status {
    Found(Stored),
    NotFound,
}

pub type LookupFuture<'a> = Pin<Box<dyn Future<Output = Result<Status, BusinessError>> + Send + 'a>>;

pub trait Lookup: Send {
    fn lookup<'a>(&'a mut self, company: &'a str, id: &'a CommandKey) -> LookupFuture<'a>;
}

fn denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "RECEIPT_COMPANY_FORBIDDEN",
        "This command belongs to another company.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "RECEIPT_LOOKUP_UNAVAILABLE",
        "Receipt status is unavailable.",
    )
}

pub fn status(company: &str, id: &CommandKey, row: Option<Stored>) -> Result<Status, BusinessError> {
    if company.is_empty() {
        return Err(BusinessError::invalid(
            "RECEIPT_COMPANY_REQUIRED",
            "Use the company that owns this command.",
        ));
    }
    let Some(row) = row else {
        return Ok(Status::NotFound);
    };
    if row.id != id.as_str() || row.company != company {
        return Err(denied());
    }
    Ok(Status::Found(row))
}

pub struct PgReceipts<'c> {
    c: &'c mut PgConnection,
}

impl<'c> PgReceipts<'c> {
    pub fn new(c: &'c mut PgConnection) -> Self {
        Self { c }
    }
}

impl Lookup for PgReceipts<'_> {
    fn lookup<'a>(&'a mut self, company: &'a str, id: &'a CommandKey) -> LookupFuture<'a> {
        Box::pin(async move {
            let row = sqlx::query(SQL)
                .bind(id.as_str())
                .fetch_optional(&mut *self.c)
                .await
                .map_err(|_| unavailable())?;
            let stored = match row {
                Some(row) => {
                    let raw: Option<String> = row.try_get("result_json").map_err(|_| unavailable())?;
                    Some(Stored {
                        id: row.try_get("command_id").map_err(|_| unavailable())?,
                        op: row.try_get("operation").map_err(|_| unavailable())?,
                        company: row
                            .try_get::<Option<String>, _>("company_id")
                            .map_err(|_| unavailable())?
                            .unwrap_or_default(),
                        result: raw.and_then(|text| serde_json::from_str(&text).ok()),
                        at: row.try_get("created_at").map_err(|_| unavailable())?,
                    })
                }
                None => None,
            };
            status(company, id, stored)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> CommandKey {
        CommandKey::new("pos-charge-1").unwrap()
    }

    fn stored() -> Stored {
        Stored {
            id: "pos-charge-1".to_owned(),
            op: "pms.room-charge".to_owned(),
            company: "company-1".to_owned(),
            result: Some(serde_json::json!({"amount": 1500})),
            at: 42,
        }
    }

    #[test]
    fn found_returns_the_stored_receipt() {
        let found = stored();
        assert_eq!(
            status("company-1", &key(), Some(found.clone())),
            Ok(Status::Found(found))
        );
    }

    #[test]
    fn not_found_never_creates_a_command() {
        assert_eq!(status("company-1", &key(), None), Ok(Status::NotFound));
        assert_eq!(status("company-1", &key(), None), Ok(Status::NotFound));
    }

    #[test]
    fn forged_company_is_denied() {
        let mut row = stored();
        row.company = "company-2".to_owned();
        let err = status("company-1", &key(), Some(row)).unwrap_err();
        assert_eq!(err.kind, FailureKind::Forbidden);
        assert_eq!(err.code, "RECEIPT_COMPANY_FORBIDDEN");
    }

    #[test]
    fn mismatched_id_and_empty_company_are_denied() {
        let mut row = stored();
        row.id = "pos-charge-2".to_owned();
        assert_eq!(
            status("company-1", &key(), Some(row)).unwrap_err().kind,
            FailureKind::Forbidden
        );
        assert_eq!(
            status("", &key(), Some(stored())).unwrap_err().kind,
            FailureKind::InvalidInput
        );
    }

    #[test]
    fn sql_is_read_only_by_command_id() {
        assert!(SQL.starts_with("SELECT "));
        assert!(SQL.contains("FROM command_receipts WHERE command_id=$1"));
        let upper = SQL.to_ascii_uppercase();
        assert!(!upper.contains("INSERT INTO"));
        assert!(!upper.contains("UPDATE "));
        assert!(!upper.contains("DELETE FROM"));
        assert!(!upper.contains("FOR UPDATE"));
    }
}
