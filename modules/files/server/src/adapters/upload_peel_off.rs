//! Bare-upload peel-off classification (r14r99 §2 File 1): probes
//! the three field-owner upload markers in the retained TS route
//! order — journal, then payment, then writer only when both
//! finance probes are false — so composition can dispatch peeled
//! legs to their native services and let generic uploads fall
//! through unchanged. The peel grants nothing: each native leg
//! rechecks authority inside its own transaction. Marker SQL
//! texts come only from the `files_wave1b` registry via
//! [`sql`]; no SQL text is copied here.

use crate::domain::files_wave1b::{
    RD_FILES_FIELD_JOURNAL_UPLOAD, RD_FILES_FIELD_PAYMENT_UPLOAD, RD_FILES_FIELD_WRITER_UPLOAD, sql,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Peel-off outcome for one bare upload id: which native leg owns
/// it, or `Generic` when no field marker claims it and the generic
/// reservation load decides.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UploadPeelOff {
    Generic,
    FinanceJournal,
    FinancePayment,
    FieldWriter,
}

fn attachment_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_NOT_FOUND",
        "File evidence not found.",
    )
}

fn owner_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_OWNER_UNAVAILABLE",
        "File evidence ownership is unavailable.",
    )
}

/// Generic-leg refusal for field-owned uploads, byte-identical to
/// the retained TS `completeAttachmentUpload` wrapper.
pub fn field_files_native_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FIELD_FILES_NATIVE_REQUIRED",
        "The native Field file service is required.",
    )
}

/// TS guard (`field-file-writer-owner.ts` upload probes): an empty
/// or NUL-bearing id is `ATTACHMENT_NOT_FOUND` before any query.
fn require_upload_id(upload_id: &str) -> Result<(), Error> {
    if upload_id.is_empty() || upload_id.contains('\0') {
        return Err(attachment_not_found().into());
    }
    Ok(())
}

/// Marker semantics, identical for all three kinds (`marker` and
/// `scoped` already decoded as booleans): `!marker` is not owned
/// and `scoped` is deliberately unchecked, so a foreign id falls
/// through to the generic leg; `marker && !scoped` is a hard 404
/// `ATTACHMENT_NOT_FOUND`, never a generic fallthrough.
fn decide(marker: bool, scoped: bool) -> Result<bool, Error> {
    if !marker {
        return Ok(false);
    }
    if scoped {
        Ok(true)
    } else {
        Err(attachment_not_found().into())
    }
}

/// Route ternary precedence (`route.ts:41`): journal beats
/// payment beats writer.
fn from_probes(journal: bool, payment: bool, writer: bool) -> UploadPeelOff {
    if journal {
        UploadPeelOff::FinanceJournal
    } else if payment {
        UploadPeelOff::FinancePayment
    } else if writer {
        UploadPeelOff::FieldWriter
    } else {
        UploadPeelOff::Generic
    }
}

/// One registry probe over the upload kinds: binds
/// `[id, id, id, company_id]` (`$1..$4`) exactly as TS, then
/// applies [`decide`]. Any sqlx or decode failure, a missing
/// registry text, or no row is 503 `ATTACHMENT_OWNER_UNAVAILABLE`
/// — never a persistence error and never a generic fallthrough.
async fn probe(
    connection: &mut PgConnection,
    kind: &str,
    upload_id: &str,
    company_id: &str,
) -> Result<bool, Error> {
    require_upload_id(upload_id)?;
    let text = sql(kind).ok_or_else(owner_unavailable)?;
    let row = sqlx::query(text)
        .bind(upload_id)
        .bind(upload_id)
        .bind(upload_id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| owner_unavailable())?
        .ok_or_else(owner_unavailable)?;
    let marker: bool = row.try_get("marker").map_err(|_| owner_unavailable())?;
    let scoped: bool = row.try_get("scoped").map_err(|_| owner_unavailable())?;
    decide(marker, scoped)
}

/// Classify one bare upload id by the retained route probe order:
/// journal and payment probes run unconditionally (either may
/// refuse), the writer probe runs only when both are false, and
/// the route ternary picks the leg. Deviation from the TS writer
/// function only: classify does not re-run the finance probes
/// before the writer query — they already ran in this call on the
/// same snapshot, so the outcome is identical in at most three
/// queries instead of five.
pub async fn classify_upload_peel_off(
    connection: &mut PgConnection,
    upload_id: &str,
    company_id: &str,
) -> Result<UploadPeelOff, Error> {
    let journal = probe(
        connection,
        RD_FILES_FIELD_JOURNAL_UPLOAD,
        upload_id,
        company_id,
    )
    .await?;
    let payment = probe(
        connection,
        RD_FILES_FIELD_PAYMENT_UPLOAD,
        upload_id,
        company_id,
    )
    .await?;
    let writer = !journal
        && !payment
        && probe(
            connection,
            RD_FILES_FIELD_WRITER_UPLOAD,
            upload_id,
            company_id,
        )
        .await?;
    Ok(from_probes(journal, payment, writer))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::PgTransactionError as Tx;

    fn business(result: Result<(), Error>) -> BusinessError {
        match result {
            Err(Tx::Business(error)) => error,
            Err(Tx::Persistence(error)) => panic!("persistence error, not business: {error}"),
            Ok(()) => panic!("expected business error, got Ok"),
        }
    }

    fn bool_business(result: Result<bool, Error>) -> BusinessError {
        match result {
            Err(Tx::Business(error)) => error,
            Err(Tx::Persistence(error)) => panic!("persistence error, not business: {error}"),
            Ok(value) => panic!("expected business error, got Ok({value})"),
        }
    }

    #[test]
    fn peel_guard_rejects_empty_and_nul_ids() {
        for id in ["", "a\0b", "\0"] {
            let error = business(require_upload_id(id));
            assert_eq!(error.kind, FailureKind::NotFound);
            assert_eq!(error.code, "ATTACHMENT_NOT_FOUND");
            assert_eq!(error.message, "File evidence not found.");
        }
        assert!(require_upload_id("upload-1").is_ok());
    }

    #[test]
    fn peel_marker_semantics_never_merge_foreign_codes() {
        // Marker false: not owned, scoped deliberately unchecked.
        assert_eq!(decide(false, false).unwrap(), false);
        assert_eq!(decide(false, true).unwrap(), false);
        // Marker true and scoped in the caller company: owned.
        assert_eq!(decide(true, true).unwrap(), true);
        // Marker true but another company: hard 404, distinct from
        // the generic leg's UPLOAD_NOT_FOUND after fallthrough.
        let error = bool_business(decide(true, false));
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_NOT_FOUND");
        assert_eq!(error.message, "File evidence not found.");
    }

    #[test]
    fn peel_precedence_journal_then_payment_then_writer() {
        assert_eq!(from_probes(true, true, true), UploadPeelOff::FinanceJournal);
        assert_eq!(
            from_probes(true, false, true),
            UploadPeelOff::FinanceJournal
        );
        assert_eq!(
            from_probes(false, true, true),
            UploadPeelOff::FinancePayment
        );
        assert_eq!(from_probes(false, false, true), UploadPeelOff::FieldWriter);
        assert_eq!(from_probes(false, false, false), UploadPeelOff::Generic);
    }

    #[test]
    fn peel_error_texts_byte_exact() {
        let unavailable = owner_unavailable();
        assert_eq!(unavailable.kind, FailureKind::Unavailable);
        assert_eq!(unavailable.code, "ATTACHMENT_OWNER_UNAVAILABLE");
        assert_eq!(
            unavailable.message,
            "File evidence ownership is unavailable."
        );
        let required = field_files_native_required();
        assert_eq!(required.kind, FailureKind::Unavailable);
        assert_eq!(required.code, "FIELD_FILES_NATIVE_REQUIRED");
        assert_eq!(
            required.message,
            "The native Field file service is required."
        );
    }

    #[test]
    fn peel_registry_kinds_resolve_upload_marker_scoped_sql() {
        let kinds = [
            RD_FILES_FIELD_JOURNAL_UPLOAD,
            RD_FILES_FIELD_PAYMENT_UPLOAD,
            RD_FILES_FIELD_WRITER_UPLOAD,
        ];
        let mut texts = Vec::new();
        for kind in kinds {
            let text = sql(kind).unwrap_or_else(|| panic!("{kind} missing from registry"));
            assert!(text.contains(" marker"), "{kind} lacks marker column");
            assert!(text.contains(" scoped"), "{kind} lacks scoped column");
            assert!(text.contains("$4"), "{kind} lacks fourth bind");
            texts.push(text);
        }
        assert_ne!(texts[0], texts[1]);
        assert_ne!(texts[1], texts[2]);
        assert_ne!(texts[0], texts[2]);
    }
}
