//! Files-owned adapter for the native Records employee-request evidence port.
//!
//! Records supplies the exact employee_request target, action purpose,
//! expected version and command identity. Files reuses the shared
//! business-evidence binding over the existing attachment ledger, so there is
//! one scan/quarantine implementation and no duplicate request or byte storage.
//! The caller's serializable transaction is required and never committed here.
use crate::adapters::business_evidence::{
    PgBusinessEvidenceFiles, PreparedBusinessEvidence, policy_fact,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use erpx_records_server::public::{
    business_evidence::{
        BusinessEvidenceBinding, BusinessEvidenceFilesPort, EvidencePolicyFact, EvidenceSetFact,
    },
    employee_request_attachment::{COMPONENT_KIND, TARGET_TYPE},
};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

/// Files-owned policy version for employee-request submission/fulfillment sets.
pub const EMPLOYEE_REQUEST_EVIDENCE_POLICY_VERSION: i64 = 1;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILES_EMPLOYEE_REQUEST_EVIDENCE_UNAVAILABLE",
        "The employee-request evidence is temporarily unavailable.",
    )
}

/// Exactly the purposes the retained employee-request writer registers for
/// submit and resolve; any other purpose fails closed before a Files row read.
fn policies() -> Vec<EvidencePolicyFact> {
    ["request_evidence", "it_request_evidence", "fulfillment"]
        .into_iter()
        .map(|purpose| {
            policy_fact(
                TARGET_TYPE,
                purpose,
                &[COMPONENT_KIND],
                EMPLOYEE_REQUEST_EVIDENCE_POLICY_VERSION,
            )
        })
        .collect()
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Files-owned employee-request evidence port on the caller's lent unit.
pub struct PgEmployeeRequestAttachment<'c> {
    inner: PgBusinessEvidenceFiles<'c>,
}

impl<'c> PgEmployeeRequestAttachment<'c> {
    pub fn new(
        connection: &'c mut PgConnection,
        company: CompanyId,
        actor_id: String,
        branch_id: Option<String>,
        department_id: Option<String>,
        now: TimestampMillis,
    ) -> Self {
        Self {
            inner: PgBusinessEvidenceFiles::new(
                connection,
                company,
                actor_id,
                branch_id,
                department_id,
                policies(),
                now,
            ),
        }
    }

    /// Re-read the exact bound request sets and links after the owning command
    /// effects; any drift in the enclosing unit fails closed.
    pub async fn require_current(
        &mut self,
        prepared: &PreparedBusinessEvidence,
    ) -> Result<(), Error> {
        self.inner.require_current(prepared).await
    }

    /// Convert a Files error into the owner-facing business error when the
    /// caller cannot carry the persistence variant.
    pub fn business(error: Error) -> BusinessError {
        business(error)
    }
}

impl BusinessEvidenceFilesPort for PgEmployeeRequestAttachment<'_> {
    type Error = Error;
    type Prepared = PreparedBusinessEvidence;

    async fn read_set_targets(
        &mut self,
        ids: &[String],
    ) -> Result<Vec<EvidenceSetFact>, Self::Error> {
        self.inner.read_set_targets(ids).await
    }

    fn policy_facts(&self) -> &[EvidencePolicyFact] {
        self.inner.policy_facts()
    }

    async fn prepare_binding(
        &mut self,
        input: BusinessEvidenceBinding,
    ) -> Result<Self::Prepared, Self::Error> {
        self.inner.prepare_binding(input).await
    }
}
