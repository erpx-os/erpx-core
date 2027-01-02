//! Application query and owner port for the native Talent owner read.
//!
//! The port executes one allow-listed W1 read kind; SQL, connections and
//! row mapping stay in the Postgres adapter. There is no command key and
//! no write ledger: the read is one snapshot on one owner unit, exactly
//! the shape the retired TS transport executed on the caller's pool for
//! the product-entry paths (a standalone pool, never an open caller
//! transaction). Kinds whose semantics are the caller's transaction —
//! LOCK TABLE fences and deferred witness guards — are not in the
//! domain allow-list and cannot reach this port.

use crate::native_talent_owner_read::domain_native_talent_owner_read::{
    OwnerReadActor, apply_actor, invalid, validate_values,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type OwnerReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner port injected by composition. The reader executes the
/// owner-authored statement for `query.kind` and returns complete rows;
/// there is no TypeScript preparation or execution behind this port.
pub trait TalentOwnerRead: Send + Sync {
    fn owner_read<'a>(&'a self, query: &'a OwnerReadQuery) -> OwnerReadFuture<'a, Vec<Value>>;
}

/// One validated owner-read request: an allow-listed kind discriminator
/// and its exact positional scalar binds. Never SQL text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OwnerReadQuery {
    pub kind: String,
    pub values: Vec<Value>,
    pub actor: Option<OwnerReadActor>,
}

impl OwnerReadQuery {
    pub fn new(kind: &str, values: Vec<Value>) -> Result<Self, BusinessError> {
        validate_values(kind, &values)?;
        Ok(Self {
            kind: kind.to_owned(),
            values,
            actor: None,
        })
    }

    pub fn with_actor(
        kind: &str,
        values: Vec<Value>,
        actor: OwnerReadActor,
    ) -> Result<Self, BusinessError> {
        let values = apply_actor(kind, &values, &actor)?;
        Ok(Self {
            kind: kind.to_owned(),
            values,
            actor: Some(actor),
        })
    }

    pub fn require_actor(&self) -> Result<&OwnerReadActor, BusinessError> {
        self.actor.as_ref().ok_or_else(invalid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn query_carries_only_validated_kind_and_binds() {
        let query = OwnerReadQuery::new(
            "talent_rd_assignment_version",
            vec![
                json!("assignment-1"),
                json!("user-1"),
                json!("company-1"),
                json!("role-1"),
            ],
        )
        .unwrap();
        assert_eq!(query.kind, "talent_rd_assignment_version");
        assert_eq!(query.values.len(), 4);
        assert!(OwnerReadQuery::new("talent_rd_assignment_version", vec![json!("x")]).is_err());
        assert!(OwnerReadQuery::new("talent_rd_owner_source_locks", vec![]).is_err());
        assert!(
            OwnerReadQuery::new(
                "talent_rd_scope_people_manage",
                vec![
                    json!("a"),
                    json!("u"),
                    json!("r"),
                    json!("c"),
                    Value::Null,
                    Value::Null
                ],
            )
            .is_ok()
        );
    }
}
