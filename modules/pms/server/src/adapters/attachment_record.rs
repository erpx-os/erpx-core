//! PMS record-document authority and version step on the caller's Files unit.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsAttachmentRecordKind {
    Guest,
    Reservation,
    Stay,
    LostProperty,
}

impl PmsAttachmentRecordKind {
    pub fn from_policy(target_type: &str, purpose: &str) -> Option<Self> {
        match (target_type, purpose) {
            ("pms_guest", "identity_document" | "consent") => Some(Self::Guest),
            ("pms_reservation", "voucher") => Some(Self::Reservation),
            ("pms_stay", "signed_registration" | "transfer_slip") => Some(Self::Stay),
            ("pms_lost_property", "lost_property_photo") => Some(Self::LostProperty),
            _ => None,
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Self::Guest => "guest",
            Self::Reservation => "reservation",
            Self::Stay => "stay",
            Self::LostProperty => "lost",
        }
    }

    pub fn bind_permission(self) -> &'static str {
        match self {
            Self::Guest | Self::Reservation => "pms.reservations",
            Self::Stay => "pms.frontdesk",
            Self::LostProperty => "pms.housekeeping",
        }
    }

    pub fn capability(self) -> &'static str {
        match self {
            Self::Stay => "pms.front-desk",
            _ => self.bind_permission(),
        }
    }
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_TARGET_NOT_FOUND",
        "The file owner was not found in this Company.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_TARGET_CHANGED",
        "The record changed before evidence was bound.",
    )
}

#[derive(Debug)]
pub struct PmsAttachmentRecord {
    id: String,
    company_id: String,
    property_id: String,
    property_branch: Option<String>,
    kind: PmsAttachmentRecordKind,
    version: i64,
}

impl PmsAttachmentRecord {
    /// The caller verifies live PMS permissions and purchased capability on
    /// the same unit. This port locks both owner rows and verifies their scope.
    pub async fn lock(
        c: &mut PgConnection,
        company_id: &str,
        branch_id: Option<&str>,
        id: &str,
        kind: PmsAttachmentRecordKind,
    ) -> Result<Self, Error> {
        if !c.is_in_transaction() {
            return Err(PersistenceError::new("PMS_ATTACHMENT_TRANSACTION_REQUIRED").into());
        }
        let (property_id, property_branch, actual_kind, version): (
            String,
            Option<String>,
            String,
            i64,
        ) = sqlx::query_as(
            "SELECT p.id,p.branch_id,r.kind,r.version
                 FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
                 WHERE r.id=$1 AND p.company_id=$2 FOR UPDATE OF r FOR SHARE OF p",
        )
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or_else(not_found)?;
        if matches!((branch_id, property_branch.as_deref()), (Some(actor), Some(owner)) if actor != owner)
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ATTACHMENT_SCOPE_FORBIDDEN",
                "The file owner is outside your Branch scope.",
            )
            .into());
        }
        if actual_kind != kind.kind() {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_TARGET_NOT_FOUND",
                "The selected hotel record does not match this file owner type.",
            )
            .into());
        }
        Ok(Self {
            id: id.into(),
            company_id: company_id.into(),
            property_id,
            property_branch,
            kind,
            version,
        })
    }

    pub fn version(&self) -> i64 {
        self.version
    }

    pub async fn step(self, c: &mut PgConnection, expected: i64, now: i64) -> Result<i64, Error> {
        if !c.is_in_transaction() {
            return Err(PersistenceError::new("PMS_ATTACHMENT_TRANSACTION_REQUIRED").into());
        }
        if self.version != expected {
            return Err(changed().into());
        }
        let next = expected.checked_add(1).ok_or_else(changed)?;
        sqlx::query_scalar(
            "UPDATE pms_records r SET version=$1,updated_at=$2
             FROM pms_properties p
             WHERE r.id=$3 AND r.property_id=$4 AND p.id=r.property_id
               AND p.company_id=$5 AND r.kind=$6 AND r.version=$7
               AND p.branch_id IS NOT DISTINCT FROM $8
             RETURNING r.version",
        )
        .bind(next)
        .bind(now)
        .bind(self.id)
        .bind(self.property_id)
        .bind(self.company_id)
        .bind(self.kind.kind())
        .bind(expected)
        .bind(self.property_branch)
        .fetch_optional(c)
        .await?
        .ok_or_else(|| changed().into())
    }
}
