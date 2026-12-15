//! Production `PayrollFileRead` binding for the native R3 payroll tail
//! reads (`GET .../people/payroll/runs/{id}/review-file`,
//! `GET .../people/payments/batches/{id}/file`).
//!
//! Lead integration: create `platform/composition/src/payroll_file_read.rs`
//! with this file verbatim and add
//! `#[cfg(feature = "existing-business")] pub mod payroll_file_read;`
//! to `platform/composition/src/lib.rs` (see final-mount-paste-block.rs
//! Block 0). Requires the `head` discovery methods in
//! head-discovery-patch.rs (files crate `LocalOriginalStore::head`,
//! composition `HoldingOriginalStore::head`).
//!
//! The tail slice's Pg reader (`PgPayrollTailRead::review_file` /
//! `payment_file`) already executes `SQL_REVIEW_FILE` / `SQL_PAYMENT_FILE`
//! on the Holding pool and passes only the stored `file_key` here, exactly
//! like the retained TS `ports.files.get(row.file_key)`
//! (`modules/people-payroll/server/src/application/people-payroll.ts`
//! getPayrollReviewFile/getPaymentFile). Neither table stores a byte size,
//! so the trait cannot hand `size` to the verified store read directly:
//! this adapter discovers `(size, checksum)` from the store manifest/head
//! (the same metadata TS `LocalFileStore.get` / `MinioFileStore.get` read),
//! then delegates to `OriginalByteStore::read_verified`, which re-checks
//! the manifest, the byte length and the SHA-256 before returning bytes.
//! A missing object is `Ok(None)` (the slice turns it into the retained
//! 404/503 pair); storage faults propagate as `Err`.
//!
//! The trait returns text because both payroll exports are CSV
//! (`text/csv` / `text/csv; charset=utf-8` in the retained routes);
//! non-UTF-8 stored bytes fail closed instead of being lossy-decoded.

use crate::files_object_store::HoldingOriginalStore;
use erpx_files_server::public::canonical_original::{ORIGINAL_LIMIT, OriginalByteStore};
use erpx_people_payroll_server::public::native_r3_payroll_tail_reads::{
    FileReadFuture, PayrollFileRead, unavailable,
};
use std::sync::Arc;

/// SHA-256 of the empty byte string. `read_verified` rejects size 0, so
/// an honestly empty object (manifest size 0 with this etag) is answered
/// directly instead of failing the whole file read.
const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// Per-Holding `PayrollFileRead` over the composition object store.
/// `store: None` (no local root and no MinIO configured for the Holding)
/// answers `Ok(None)` for every key, so the two file routes fail closed
/// with the retained 503s while the six SQL-only tail routes still serve.
pub(crate) struct HoldingPayrollFileRead {
    store: Option<Arc<HoldingOriginalStore>>,
}

impl HoldingPayrollFileRead {
    pub(crate) fn new(store: Option<Arc<HoldingOriginalStore>>) -> Self {
        Self { store }
    }
}

impl PayrollFileRead for HoldingPayrollFileRead {
    fn get<'a>(&'a self, key: &'a str) -> FileReadFuture<'a, Option<String>> {
        Box::pin(async move {
            let Some(store) = &self.store else {
                return Ok(None);
            };
            let Some((size, checksum)) = store.head(key).await? else {
                return Ok(None);
            };
            if size == 0 {
                return if checksum == EMPTY_SHA256 {
                    Ok(Some(String::new()))
                } else {
                    Err(unavailable())
                };
            }
            let bytes = store
                .read_verified(key, size, &checksum, ORIGINAL_LIMIT)
                .await?;
            String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| unavailable())
        })
    }
}
