//! Query port for the native R3 country-packs read. No SQL here: the Postgres
//! adapter owns the statement and the domain owns validation and the DTO.

use super::domain::CountryPackRow;
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin};

pub type CountryPackFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner reader behind the axum router. Composition injects the Pg-backed
/// implementation; the HTTP layer transports only the bounded Company value.
pub trait CountryPacksRead: Send + Sync {
    fn packs<'a>(&'a self, company: &'a str) -> CountryPackFuture<'a, Vec<CountryPackRow>>;
}

pub const CREATE_OPERATION: &str = "people.country-pack.create";

pub fn transition_operation(status: &str) -> String {
    format!("people.country-pack.{status}")
}

/// Current command identity after the retained Holding proof.
#[derive(Clone, Debug)]
pub struct CountryPackActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: String,
    pub holding_id: String,
    /// Same-person alias user ids (TS `actor.iam.personUserIds`).
    pub person_user_ids: Vec<String>,
}

impl CountryPackActor {
    /// Mirror of platform/contracts iam.ts:145-152 `samePerson`.
    pub fn same_person(&self, user_id: &str) -> bool {
        self.user_id == user_id || self.person_user_ids.iter().any(|id| id == user_id)
    }
}

pub(crate) fn fingerprint(actor: &CountryPackActor, operation: &str, record: &str, input: &serde_json::Value) -> String {
    use sha2::Digest;
    let string = |value: &str| serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned());
    let canonical = super::domain::canonical_json(input);
    sha2::Sha256::digest(format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":{},\"company\":{},\"holding\":{},\"operation\":{},\"recordId\":{},\"input\":{}}}",
        string(&actor.user_id), string(&actor.assignment_id), string(&actor.role),
        string(&actor.company_id), string(&actor.holding_id), string(operation),
        string(record), canonical,
    ).as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn authority_json(actor: &CountryPackActor) -> String {
    serde_json::json!({
        "role": actor.role, "assignmentId": actor.assignment_id,
        "companyId": actor.company_id, "holdingId": actor.holding_id,
        "branchId": serde_json::Value::Null, "departmentId": serde_json::Value::Null,
    }).to_string()
}
