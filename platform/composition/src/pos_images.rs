// r74f execution copy for register [141] (content unchanged from the
// r65f03 assembly: base r61b05/draft-pos-image-store.rs.txt with D1(i)
// Direct complete + D4b receipt-fenced bind deltas — complete_pos_upload
// and require_source_bind deleted, PosCatalogImageBinder added,
// bind_catalog_image receipt-fenced, PosImageFiles fields pub for the
// PDA struct literal). Evidence re-checked at HEAD 45301fd2f0 blobs
// (see r74f REPORT.md; files/pos/pos.rs byte-identical d16c8ef514..45301fd2f0;
// PDA/lib/pins drift is finance C5a/C5c only, FINDs re-verified count=1).
// NOT compiled by this lane (draft only, no cargo): landing must
// cargo-check platform/composition with existing-business +
// files-scan-worker.
// DRAFT for register [141] landing — concrete Pg/files-backed
// PosImageStorePort impl + PosImagesHttpBackend.
// New file: platform/composition/src/pos_images.rs
//   (+ `pub mod pos_images;` in platform/composition/src/lib.rs beside
//    `pub mod pos;`, gated any(business-http, finance-field-write):
//    the same gate as crate::business_http, pos.rs's unconditional
//    prerequisite — r72e gate fix (carried) so G3's unconditional binder
//    injection resolves in every profile that compiles pos.rs.
//    Store deps (files/pos/commercial servers) ride field-service,
//    pulled by both gate features.)
// Evidence: HEAD af0f013d7c blobs only (see REPORT.md map).
// Owner application/router already exist and are NOT re-drafted here:
//   modules/pos/server/src/application/images.rs:106 PosImageStorePort
//     (12 fail-closed defaults; UnavailablePosImageStore at :217)
//   modules/pos/server/src/application/images.rs:232 save_pos_product_image
//   modules/pos/server/src/application/images.rs:379 upload_pos_product_image
//   modules/pos/server/src/application/images.rs:424 pos_product_image
//   modules/pos/server/src/adapters/images_http.rs:356 pos_images_router
//     (POST .../pos/images/upload, GET .../pos/images/{image_id})
// Zero production PosImageStorePort impls at HEAD (grep: trait, defaults,
// UnavailablePosImageStore, FakeStore tests and public re-export only).
//
// TS unit being mirrored (adapters/pos-images.ts:25-87 unit()):
//   readPosCatalog1 / readPosRegisterCatalog1 / readPosProductImages1
//     -> nativePos*Statement -> owner_writes.rs kinds 531/524/532
//   readCommerceProducts1 -> commerce_rd_pos_product_version
//   readAttachments1 -> RD_POS_IMAGE_SOURCE (files_wave1b.rs:287)
//   writePosProductImages1 -> images_writeposproductimages1_60
//   writeAttachmentEvents1 -> collaboration attachment_event_statement
//   authorizePosProductImageTarget -> files policy direct POS branch
//   createAttachmentSet/reserveAttachmentFile/completeAttachmentUpload/
//     scanAttachmentNow -> files attachment service (compatibilityAdapter)
//   requirePosImageSource -> pos-image-source.ts bound/draft-bind logic
//   posCommand('catalog.image') -> Rust catalog_image application
//   file(key) -> holding FileStore.get (MinioFileStore / LocalFileStore)
//
// DECISIONS EMBEDDED (lead rulings recorded in r72e REPORT.md, carried):
//   D1 complete step (r65f03 D1-i): shared files executor planned
//      Direct (plan_direct_upload / complete_direct_upload_in_unit in
//      the files crate) — no legacy-mapping gate for server-side
//      direct callers (TS service.ts completeInternal), no scan inside
//      complete (store scans after, pos-images.ts:161-162). The r61
//      complete_pos_upload copy is DELETED in this copy; its
//      exact-witness re-read is inherited from the executor.
//   D2 read_file missing-vs-corrupt: local existence probe (sha256(key)
//      dir) distinguishes None (POS_IMAGE_MISSING) from Err (storage
//      failure); MinIO-era objects: MinioOriginalStore fallback chain.
//   D3 persistence errors: trait returns BusinessError only, so sqlx
//      failures map to store_unavailable() (fail-closed, masked).
//   D4 bind staging (r65f03 D4b-i): single composition binder
//      (PosCatalogImageBinder below) executes TS prepare steps inline
//      (guard conditions evaluated in-unit, SR_058/SR_020 with
//      rows_affected==1 fences, SR_021 verbatim) — no
//      command_assertions rows. Store path adds pos_receipts
//      pre-check/insert around the binder (receipt-fenced exact
//      retry); command path is receipt-fenced by execute_pos_command
//      and injects this binder via PosCatalogImageBindPort.
//   D5 serve leases: backend takes purchase fences + store FOR SHARE
//      lease + record_access witness re-verify; the full TS
//      withPosProductImageRead lock set is NOT replicated (REPORT S1).

use crate::business_http::BusinessScopeSlugs;
use crate::pos::PosConfiguration;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PgCompanyPurchaseReader, PurchaseRequest, current_package_catalogue,
};
use erpx_files_server::public::attachment_create_set::{
    AttachmentIntakeReadinessPort, CreateSetCall, create_attachment_set,
    create_set_environment,
};
use erpx_files_server::public::attachment_reserve::{
    ReserveFileInput, StoragePolicySnapshot, reserve_attachment_file,
};
use erpx_files_server::public::attachment_upload::{
    CompleteGenericUploadOutcome, GenericUploadAuthority, GenericUploadEnvironment, GenericUploadReservation, GenericUploadScanner,
    complete_generic_upload_in_unit,
};
use erpx_files_server::public::canonical_original::{
    LocalOriginalStore, OriginalByteStore,
};
use erpx_files_server::public::native_r3_uploads::LocalGenericUploadQuarantineWriter;
use erpx_files_server::public::pos_product_image_policy::{
    PosProductImageOperation as PosImageOp, PosProductImageActor, PosProductImageFactsPort,
    pos_product_image_query, pos_product_image_scope,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{AuthorizedWorkContext, HoldingWorkAuthorizer, WorkAuthorizationRequest},
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest},
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
    TimestampMillis,
};
use erpx_pos_server::public::commands::{
    PosAcknowledgement, PosActor, PosCommand, PosFuture, PosOperation,
    PosResult,
};
use erpx_pos_server::public::images::{
    ImageMetadata, ImageSourceFacts, PosImageStorePort, ProductImageRow, ServedPosImage,
    StoreUploadRequest, StoredImageFacts, pos_product_image, upload_pos_product_image,
};
use erpx_pos_server::public::images_http::{
    PosImagesHttpBackend, PosImagesHttpFuture, PosImagesServeRequest,
    PosImagesUploadRequest,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

// ---------- small helpers (mirror platform/composition/src/pos.rs) ----------

fn scope() -> BusinessError {
    // pos.rs:70-76 POS_SCOPE_REQUIRED.
    BusinessError::new(
        FailureKind::Forbidden,
        "POS_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}
fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn unavailable() -> BusinessError {
    // pos.rs:82-88 POS_UNAVAILABLE (business() persistence arm).
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_UNAVAILABLE",
        "The POS workspace is unavailable.",
    )
}
fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}
fn store_failure() -> BusinessError {
    // D3: PosImageStorePort has no Error assoc type (application/images.rs:106);
    // domain/images.rs:54-60 store_unavailable() shape, reused verbatim.
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_IMAGE_STORE_UNAVAILABLE",
        "Native product image storage is unavailable.",
    )
}
fn pg<T>(result: Result<T, sqlx::Error>) -> Result<T, BusinessError> {
    result.map_err(|_| store_failure())
}
fn idempotency_conflict() -> BusinessError {
    // domain/commands.rs:2103-2109 (pub(crate) in pos domain; the
    // store path mirrors execute_pos_command's same-key/different-hash
    // refusal verbatim: application/commands.rs receipt pre-check).
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "Command number is already used for other data.",
    )
}
fn version_changed() -> BusinessError {
    // domain/images.rs:45-51 (TS POS_VERSION_CONFLICT 409).
    BusinessError::new(
        FailureKind::Conflict,
        "POS_VERSION_CONFLICT",
        "Product data changed",
    )
}
fn image_unavailable_scanning() -> BusinessError {
    // application/pos-image-source.ts:69-70 (404 POS_IMAGE_UNAVAILABLE).
    BusinessError::new(
        FailureKind::NotFound,
        "POS_IMAGE_UNAVAILABLE",
        "Product image is unavailable until its File Source passes scanning.",
    )
}
fn image_unavailable_unbound() -> BusinessError {
    // application/pos-image-source.ts:80-82 (404 POS_IMAGE_UNAVAILABLE).
    BusinessError::new(
        FailureKind::NotFound,
        "POS_IMAGE_UNAVAILABLE",
        "Product image has no current bound File Source.",
    )
}
fn read_changed() -> BusinessError {
    // adapters/product-image-read.ts:19 (409 POS_IMAGE_READ_CHANGED).
    BusinessError::new(
        FailureKind::Conflict,
        "POS_IMAGE_READ_CHANGED",
        "The product image, original POS scope or current account changed while its private bytes were read.",
    )
}
fn policy_snapshot(
    company: &CompanyId,
    limit: Option<i64>,
) -> Result<StoragePolicySnapshot, BusinessError> {
    StoragePolicySnapshot::new(vec![(company.as_str().to_owned(), limit)])
}

// ---------- byte reader (TS FileStore.get, pos-images.ts:181-183) ----------
//
// TS: `file: key => files.get(key)` (adapters/pos-images.ts:86) over the
// holding FileStore from registeredResources (platform/runtime/ui holding-
// registry.ts:56-64): MinioFileStore.get (runtime/minio.ts:63-84: HEAD,
// erpx-key/erpx-sha256 manifest check, legacy fallback) or LocalFileStore.
// Rust landed equivalents, both key=`{holding}/quarantine/...` opaque:
//   * LocalOriginalStore::read_verified (files local_original_store.rs:46)
//     reads the B0 layout {root}/{sha256(key)}/current.json — the same
//     layout LocalFieldQuarantineWriter publishes into (SanitizationIo).
//   * MinioOriginalStore::read_verified (composition files_object_store.rs:
//     178-262; doc :527 "parity with TS files.get + hash check") reads
//     {bucket}/{prefix}/{sha256(key)} with x-amz-meta-erpx-key/sha256 and
//     falls back to LocalOriginalStore on HEAD 404 (:215-220) — the TS
//     MinioFileStore legacy fallback (minio.ts:61-65).
// PublicationFileStore::get is NOT reusable here: its put side accepts only
// WebP (publishable_media_type, native_media_publications/file_store.rs:63)
// and its head_fact filters by publishable contentType (:416), so PNG/JPEG
// originals would vanish. OriginalByteStore needs (size, checksum), which
// require_image_source stashes from the attachments row (see store below).
// ORIGINAL_LIMIT is exactly 10 MiB (files domain/canonical_original.rs:5),
// so limit = MAX_IMAGE_BYTES (pos domain/images.rs:10) is admitted.
pub struct PosImageByteReader {
    local: Option<Arc<LocalOriginalStore>>,
    local_root: Option<std::path::PathBuf>,
    #[cfg(feature = "private-field-api")]
    minio: Option<Arc<crate::files_object_store::MinioOriginalStore>>,
}

impl PosImageByteReader {
    // Missing is distinguished from corrupt BEFORE reading (D2): the local
    // B0 object directory is {root}/{sha256(key)} (local_quarantine_store.rs:
    // 67, local_original_store read_file) — presence is a directory stat the
    // composition owns because it opened the root. MinIO-only deployments
    // (no local root) map read_verified failures to Err (TS throws
    // INVALID_OBJECT_MANIFEST there too); only a local miss yields None.
    async fn get_verified(
        &self,
        key: &str,
        size: usize,
        checksum: &str,
    ) -> Result<Option<Vec<u8>>, BusinessError> {
        const LIMIT: usize = 10 * 1024 * 1024; // domain/images.rs MAX_IMAGE_BYTES
        if let (Some(root), Some(local)) = (&self.local_root, &self.local) {
            let dir = root.join(hex_sha256(key.as_bytes()));
            if !dir.is_dir() {
                // Not written by the local quarantine writer. A MinIO-era
                // object (written by the TS handler before cutover) may
                // still exist remotely — fall through instead of None.
                #[cfg(feature = "private-field-api")]
                if let Some(minio) = &self.minio {
                    return minio
                        .read_verified(key, size, checksum, LIMIT)
                        .await
                        .map(Some)
                        .map_err(|_| store_failure());
                }
                return Ok(None);
            }
            return local
                .read_verified(key, size, checksum, LIMIT)
                .await
                .map(Some);
        }
        #[cfg(feature = "private-field-api")]
        if let Some(minio) = &self.minio {
            return minio
                .read_verified(key, size, checksum, LIMIT)
                .await
                .map(Some)
                .map_err(|_| store_failure());
        }
        Err(store_failure())
    }
}

fn hex_sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

// Per-holding factory (composition binding draft calls this): local store
// on the SAME root the per-holding LocalFieldQuarantineWriter publishes to
// (field_files::assemble roots, private_development_api/field_files.rs:104-
// 120), plus MinioOriginalStore::for_holding (files_object_store.rs:47-120)
// when ERPX_MINIO_* storage config is present (media_r3 storage_environment
// precedent), with the local store as its legacy fallback (:217-220).
// Landing detail: assemble() returns only writers, not roots; recover the
// root from the parsed FieldFilesProviderTarget files_roots[files_binding]
// exactly as assemble does (:116-120), or extend assemble's return tuple.
#[cfg(feature = "private-field-api")]
pub(crate) fn pos_image_byte_reader(
    config: &crate::private_development_api::DevelopmentApiConfiguration,
    holding_id: &HoldingId,
    local_root: Option<std::path::PathBuf>,
) -> Result<Arc<PosImageByteReader>, BusinessError> {
    let local = local_root
        .as_ref()
        .map(|root| LocalOriginalStore::open(root, 8))
        .transpose()?;
    // MinIO config from the deployment storage environment (media_r3.rs:
    // 167 storage_environment(config) -> ERPX_MINIO_* carrier string;
    // MinioPublicationConfig::from_env precedent media_r3.rs:375). LANDING:
    // write the MinioOriginalConfig parse beside storage_environment —
    // no such helper exists at HEAD (files_object_store.rs:24-30 config
    // struct + :47-120 for_holding are the landed shapes).
    let minio = crate::files_object_store::minio_config_for_holding(holding_id)?
        .map(|cfg| {
            crate::files_object_store::MinioOriginalStore::for_holding(
                cfg,
                config.environment(),
                holding_id,
                local.clone().map(Arc::new),
            )
        })
        .transpose()?;
    Ok(Arc::new(PosImageByteReader {
        local: local.map(Arc::new),
        local_root,
        minio: minio.map(Arc::new),
    }))
}

// ---------- image metadata (TS sharp, adapters/pos-images.ts:89) ----------
//
// TS imageMetadata = sharp(bytes, {limitInputPixels: 25_000_000,
// animated: false}).metadata() -> {width?, height?, pages?}.
// No `image` crate exists in the workspace at HEAD (no Cargo.toml entry),
// and the application gate only consumes width/height/pages
// (application/images.rs:293-297: both dims positive, pages <= 1).
// Draft: header-only parse, no pixel decode (sharp .metadata() likewise
// does not decode full frames; the 25M pixel cap is a sharp decode limit
// and is NOT reproduced here — a >25Mpx single image that TS rejects at
// scan/preview time surfaces here as POS_IMAGE_PREVIEW_UNAVAILABLE from
// the scanner instead. Landing check: fixture parity vs sharp metadata
// for PNG/JPEG/WebP incl. animated variants).
fn image_metadata(bytes: &[u8]) -> Result<ImageMetadata, BusinessError> {
    fn bad() -> BusinessError {
        BusinessError::invalid("POS_IMAGE_FORMAT", "Use a single static image")
    }
    fn be32(b: &[u8], at: usize) -> Option<i64> {
        Some(i64::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
    }
    fn be16(b: &[u8], at: usize) -> Option<i64> {
        Some(i64::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
    }
    // PNG: 8-byte signature, IHDR width/height BE u32 at 16/20; an acTL
    // chunk marks APNG (animated -> pages > 1, rejected by the caller).
    if bytes.starts_with(&[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]) {
        let animated = bytes.windows(4).any(|w| w == b"acTL");
        return Ok(ImageMetadata {
            width: be32(bytes, 16),
            height: be32(bytes, 20),
            pages: animated.then_some(2),
        });
    }
    // JPEG: walk segments to SOF0 (0xC0) / SOF2 (0xC2): precision@+4,
    // height BE u16 @+5, width BE u16 @+7 (marker-relative after length).
    if bytes.starts_with(&[0xff, 0xd8]) {
        let mut i = 2usize;
        while i + 4 <= bytes.len() {
            if bytes[i] != 0xff {
                return Err(bad());
            }
            let marker = bytes[i + 1];
            if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
                i += 2;
                continue;
            }
            let len = usize::from(u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]));
            if len < 2 {
                return Err(bad());
            }
            if marker == 0xc0 || marker == 0xc2 {
                return Ok(ImageMetadata {
                    width: be16(bytes, i + 7),
                    height: be16(bytes, i + 5),
                    pages: None,
                });
            }
            i += 2 + len;
        }
        return Err(bad());
    }
    // WebP: RIFF/WEBP chunks. VP8X canvas = 24-bit LE (size-1) pairs;
    // VP8L = 0x2f signature + 14-bit dims packed LE; VP8 (lossy) = frame
    // tag(3) + magic(3) + scaling(2) + 14-bit dims. ANIM chunk (inside
    // VP8X files) marks animation -> pages > 1.
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        let mut i = 12usize;
        let animated = bytes.windows(4).any(|w| w == b"ANIM");
        while i + 8 <= bytes.len() {
            let kind = &bytes[i..i + 4];
            let size = u32::from_le_bytes(bytes[i + 4..i + 8].try_into().unwrap()) as usize;
            let body = i + 8;
            let end = body.checked_add(size).ok_or_else(|| bad())?;
            let chunk = bytes.get(body..end).ok_or_else(|| bad())?;
            if kind == b"VP8X" && chunk.len() >= 10 {
                let w = (chunk[4] as i64)
                    | ((chunk[5] as i64) << 8)
                    | ((chunk[6] as i64) << 16);
                let h = (chunk[7] as i64)
                    | ((chunk[8] as i64) << 8)
                    | ((chunk[9] as i64) << 16);
                return Ok(ImageMetadata {
                    width: Some(w + 1),
                    height: Some(h + 1),
                    pages: animated.then_some(2),
                });
            }
            if kind == b"VP8L" && chunk.len() >= 5 && chunk[0] == 0x2f {
                let v = u32::from_le_bytes([chunk[1], chunk[2], chunk[3], chunk[4]]);
                return Ok(ImageMetadata {
                    width: Some(i64::from(v & 0x3fff) + 1),
                    height: Some(i64::from((v >> 14) & 0x3fff) + 1),
                    pages: animated.then_some(2),
                });
            }
            if kind == b"VP8 " && chunk.len() >= 10 && &chunk[3..6] == b"\x9d\x01\x2a" {
                let w = u16::from_le_bytes([chunk[6], chunk[7]]) & 0x3fff;
                let h = u16::from_le_bytes([chunk[8], chunk[9]]) & 0x3fff;
                return Ok(ImageMetadata {
                    width: Some(i64::from(w)),
                    height: Some(i64::from(h)),
                    pages: animated.then_some(2),
                });
            }
            i = end
                .checked_add(size % 2)
                .ok_or_else(|| bad())?;
        }
        return Err(bad());
    }
    Err(bad())
}

// ---------- the store ----------
//
// Constructed per request inside the authorizer unit (PosService::command
// precedent, pos.rs:1216-1274): connection is the caller's serializable
// Holding transaction; `current` is captured into dispatch facts NOW
// because PosActor carries no role (domain/commands.rs:52-62) while the
// files dispatcher/facts ports bind `role` (attachment_dispatcher_ports
// StaffPosProductFacts 12 binds include role + now twice + branch x3).
pub struct PgPosImageStore<'c> {
    connection: &'c mut PgConnection,
    holding_id: HoldingId,
    role: String,
    reader_expires_at: i64,
    now: i64,
    intake: Arc<dyn AttachmentIntakeReadinessPort>,
    dispatch_actor: erpx_files_server::public::attachment_dispatcher::AttachmentDispatchActor,
    catalogue: Vec<String>,
    modules: Vec<String>,
    generic_authority: Arc<dyn GenericUploadAuthority>,
    writer: Arc<LocalGenericUploadQuarantineWriter>,
    scanner: Arc<dyn GenericUploadScanner>,
    bytes: Arc<PosImageByteReader>,
    upload_url_prefix: String,
    // Serve witness stashed by require_image_source, re-verified by
    // record_access (TS withPosProductImageRead before/after compare,
    // product-image-read.ts): (object_key,size,sha) + (preview_key,
    // preview_size, preview_sha) + product image json + link witness.
    serve_witness: Option<ServeWitness>,
}

#[derive(Clone)]
struct ServeWitness {
    image_id: String,
    object_key: String,
    object_size: usize,
    object_sha256: String,
    preview_key: String,
    preview_size: usize,
    preview_sha256: String,
    product_image: String,
    set_state: String,
    link_state: String,
    expected_target_version: i64,
    component_ref: Option<String>,
}

impl<'c> PgPosImageStore<'c> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        connection: &'c mut PgConnection,
        current: &AuthorizedWorkContext,
        now: TimestampMillis,
        intake: Arc<dyn AttachmentIntakeReadinessPort>,
        generic_authority: Arc<dyn GenericUploadAuthority>,
        writer: Arc<LocalGenericUploadQuarantineWriter>,
        scanner: Arc<dyn GenericUploadScanner>,
        bytes: Arc<PosImageByteReader>,
        holding_slug: &str,
    ) -> Result<Self, BusinessError> {
        let selected = current.selection();
        let assignment = selected.assignment();
        Ok(Self {
            connection,
            holding_id: current.holding_id().clone(),
            role: assignment.role.clone(),
            reader_expires_at: current.expires_at(),
            now: now.get(),
            intake,
            // generic_attachment_bind.rs:854-889 dispatch_actor(current)
            dispatch_actor: crate::generic_attachment_bind::dispatch_actor(current),
            catalogue: crate::media_publication_manage::permission_ids().clone(),
            modules: current.modules().to_vec(),
            generic_authority,
            writer,
            scanner,
            bytes,
            // files.rs:1160-1161 reserve upload_url_prefix shape (unused by
            // the server-side complete, required by the reserve signature).
            upload_url_prefix: format!("/api/v1/holdings/{holding_slug}/uploads"),
            serve_witness: None,
        })
    }

    async fn ready(&mut self) -> Result<(), BusinessError> {
        // PgPosCommandRepository::ready (adapters/commands.rs:57-67).
        if !self.connection.is_in_transaction()
            || pg(sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
                .fetch_one(&mut *self.connection)
                .await)?
                != "serializable"
        {
            return Err(store_failure());
        }
        Ok(())
    }

    fn reader(&self, actor: &PosActor) -> Result<erpx_files_server::public::attachment_read::AttachmentReader, BusinessError> {
        // files.rs:1009-1022 construction from the selected workspace.
        erpx_files_server::public::attachment_read::AttachmentReader::new(
            actor.user_id.as_str().to_owned(),
            actor.company_id.clone(),
            actor.branch_id.as_ref().map(|v| v.as_str().to_owned()),
            actor.department_id.as_ref().map(|v| v.as_str().to_owned()),
            self.reader_expires_at,
        )
    }

    fn authority(
        &self,
    ) -> erpx_files_server::public::attachment_create_set::PgAttachmentCreateSetAuthority<
        crate::attachment_dispatcher_ports::StaffAttachmentDispatcherPorts,
    > {
        // files.rs:1025-1032 / :1128-1135 per-request authority assembly
        // (constructor: attachment_create_set_authority.rs:341-356).
        let now = self.now;
        erpx_files_server::public::attachment_create_set::PgAttachmentCreateSetAuthority::new(
            crate::attachment_dispatcher_ports::StaffAttachmentDispatcherPorts::new(),
            self.dispatch_actor.clone(),
            self.catalogue.clone(),
            self.modules.clone(),
            self.intake.clone(),
        )
        .with_clock(Arc::new(move || now))
    }

    fn pos_facts_actor(&self, actor: &PosActor) -> PosProductImageActor {
        PosProductImageActor {
            user_id: actor.user_id.as_str().to_owned(),
            company_id: actor.company_id.as_str().to_owned(),
            branch_id: actor.branch_id.as_ref().map(|v| v.as_str().to_owned()),
            department_id: actor.department_id.as_ref().map(|v| v.as_str().to_owned()),
            assignment_id: actor.assignment_id.as_str().to_owned(),
            role: self.role.clone(),
            permissions: actor.permissions.clone(),
        }
    }

    // Direct POS branch (policy.ts:88-93) — NOT the dispatcher-conditional
    // authorize_pos_product_image_attachment_target (which returns Ok(None)
    // fall-through when a commerce permission is held). TS save path calls
    // authorizePosProductImageTarget directly at pos-images.ts:149.
    async fn authorize_direct(
        &mut self,
        actor: &PosActor,
        product_id: &str,
        operation: PosImageOp,
    ) -> Result<(), BusinessError> {
        let facts_actor = self.pos_facts_actor(actor);
        let query = pos_product_image_query(&facts_actor, product_id, operation, self.now);
        let row = crate::attachment_dispatcher_ports::StaffPosProductFacts
            .read_pos_product(self.connection, &query)
            .await
            .map_err(business)?;
        // pos_product_image_scope: missing row -> 404
        // ATTACHMENT_TARGET_NOT_FOUND exact (domain pos_product_image_policy.rs:164-174).
        pos_product_image_scope(operation, row.as_ref())?;
        Ok(())
    }
}

impl PosImageStorePort for PgPosImageStore<'_> {
    // TS readPosCatalog1 {productId, companyId}
    //   -> nativePosCatalogStatement 'images_readposcatalog_531'
    //   -> owner_writes.rs:740 SELECT product_id,version FROM pos_catalog
    //      WHERE product_id=? AND company_id=?  (plain read, no lock —
    //      the FOR UPDATE form core_readposcatalog1lock_549 is the
    //      catalog.image command's read, adapters/commands.rs:1281.)
    fn catalog_version<'a>(
        &'a mut self,
        company: &'a CompanyId,
        product_id: &'a str,
    ) -> PosFuture<'a, Option<i64>> {
        Box::pin(async move {
            self.ready().await?;
            pg(sqlx::query_scalar::<_, i64>(
                "SELECT version FROM pos_catalog WHERE product_id=$1 AND company_id=$2",
            )
            .bind(product_id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await)
        })
    }

    // TS readPosRegisterCatalog1 {productId, branchId, companyId}
    //   -> 'core_readposregistercatalog_524' (owner_writes.rs:733);
    //      landed PG EXISTS form adapters/commands.rs:1299-1306.
    fn catalog_in_branch<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch_id: &'a str,
        product_id: &'a str,
    ) -> PosFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            pg(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM pos_register_catalog rc JOIN pos_registers r ON r.id=rc.register_id WHERE rc.product_id=$1 AND r.branch_id=$2 AND r.company_id=$3)",
            )
            .bind(product_id)
            .bind(branch_id)
            .bind(company.as_str())
            .fetch_one(&mut *self.connection)
            .await)
        })
    }

    // TS readPosProductImages1 {imageId, companyId, productId}
    //   -> 'images_readposproductimages_532' (owner_writes.rs:741):
    //      SELECT attachment_source_id FROM pos_product_images
    //      WHERE id=? AND company_id=? AND product_id=?
    fn prior_image_source_id<'a>(
        &'a mut self,
        company: &'a CompanyId,
        product_id: &'a str,
        image_id: &'a str,
    ) -> PosFuture<'a, Option<String>> {
        Box::pin(async move {
            self.ready().await?;
            pg(sqlx::query_scalar::<_, Option<String>>(
                "SELECT attachment_source_id FROM pos_product_images WHERE id=$1 AND company_id=$2 AND product_id=$3",
            )
            .bind(image_id)
            .bind(company.as_str())
            .bind(product_id)
            .fetch_optional(&mut *self.connection)
            .await
            .map(|row| row.flatten()))
        })
    }

    // TS authorizePosProductImageTarget(actor, productId, 'write')
    // pos-images.ts:149 -> files policy.ts:88-93 direct POS branch.
    fn authorize_image_write<'a>(
        &'a mut self,
        actor: &'a PosActor,
        product_id: &'a str,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            self.authorize_direct(actor, product_id, PosImageOp::Write)
                .await
        })
    }

    fn image_metadata<'a>(&'a mut self, bytes: &'a [u8]) -> PosFuture<'a, ImageMetadata> {
        Box::pin(async move { image_metadata(bytes) })
    }

    // TS readCommerceProducts1 {productId, companyId}
    //   -> posImagesCommerceFacts 'commerce_rd_pos_product_version'
    //      (commerce pos-images-facts.ts:5-11)
    //   -> native_commerce_read_sql.rs:1084-1086:
    //      SELECT version FROM commerce_products WHERE id=? AND company_id=?
    fn product_version<'a>(
        &'a mut self,
        company: &'a CompanyId,
        product_id: &'a str,
    ) -> PosFuture<'a, Option<i64>> {
        Box::pin(async move {
            self.ready().await?;
            pg(sqlx::query_scalar::<_, i64>(
                "SELECT version FROM commerce_products WHERE id=$1 AND company_id=$2",
            )
            .bind(product_id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await)
        })
    }

    // TS pos-images.ts:156-168 (application) over adapter unit():
    //   createAttachmentSet {...expectedTargetVersion: product.version}
    //     `${key}:image-set` {compatibilityAdapter:true}   (:157-158)
    //   reserveAttachmentFile(set.id, {filename, mediaType, bytes})
    //     `${key}:image-file` compat                        (:159-160)
    //   completeAttachmentUpload(actor, intent, buffer, compat) (:161)
    //   scanAttachmentNow(sourceId) -> state                 (:162)
    //   readAttachments1 {sourceId, companyId} preview facts (:165)
    // StoreUploadRequest carries set_key/file_key/filename/media/bytes/
    // product_version already shaped by application/images.rs:308-322.
    fn store_uploaded_image<'a>(
        &'a mut self,
        actor: &'a PosActor,
        request: &'a StoreUploadRequest<'a>,
    ) -> PosFuture<'a, StoredImageFacts> {
        Box::pin(async move {
            self.ready().await?;
            let reader = self.reader(actor)?;
            let now = self.now;
            // 1. create set (files.rs:1033-1044 precedent;
            //    create_attachment_set signature attachment_create_set_use_cases.rs:286-298;
            //    compatibility_adapter=true mirrors TS options :156).
            let create_ports =
                erpx_files_server::public::attachment_create_set::PostgresAttachmentCreateSet::new(
                    self.authority(),
                );
            let set = create_attachment_set(
                self.connection,
                &create_ports,
                &reader,
                &erpx_files_server::public::attachment_create_set::CreateAttachmentSetInput {
                    target_type: "product".to_owned(),
                    target_id: request.product_id.to_owned(),
                    component_kind: "record".to_owned(),
                    component_ref: Some(request.image_id.to_owned()),
                    purpose_key: "product_image".to_owned(),
                    expected_target_version: request.product_version,
                },
                CreateSetCall {
                    idempotency_key: &request.set_key,
                    environment: &create_set_environment(),
                    compatibility_adapter: true,
                    now,
                },
            )
            .await
            .map_err(business)?;
            // 2. reserve (files.rs:1136-1178 precedent; reserve_attachment_file
            //    signature attachment_reserve_use_cases.rs:289-300).
            let storage_limit = erpx_manage_erpx_server::public::company_storage_limit(
                self.connection,
                &actor.company_id,
            )
            .await
            .map_err(business)?;
            let reserve_ports =
                erpx_files_server::public::attachment_reserve::PostgresAttachmentReserve::with_storage_policy_snapshot(
                    self.authority(),
                    policy_snapshot(&actor.company_id, storage_limit)?,
                );
            let reserved = reserve_attachment_file(
                self.connection,
                &reserve_ports,
                &reader,
                self.holding_id.as_str(),
                &set.id,
                &ReserveFileInput {
                    filename: request.filename.clone(),
                    media_type: request.media_type.to_owned(),
                    bytes: request.bytes.len() as i64,
                    caption: None,
                    supersedes_link_id: None,
                },
                &request.file_key,
                &self.upload_url_prefix,
                &erpx_files_server::public::attachment_reserve::AttachmentReserveEnvironment {
                    v2_enabled: erpx_files_server::public::attachment_features::attachments_v2_enabled(),
                    uploads_frozen: erpx_files_server::public::attachment_features::attachment_uploads_frozen(),
                },
                now,
            )
            .await
            .map_err(business)?;
            // 3. complete (D1-i Direct) + scan: shared files executor
            //    planned direct — no legacy-mapping gate, no scan
            //    inside complete; the landed scan drain runs on this
            //    same unit right after (TS pos-images.ts:161-162).
            let reservation = GenericUploadReservation {
                declared_bytes: request.bytes.len() as i64,
                media_type: request.media_type,
                attachment_set_id: &set.id,
                owner_type: "product",
                purpose: "product_image",
                component_kind: "record",
                component_ref: Some(request.image_id),
                purpose_key: "product_image",
                expected_target_version: request.product_version,
                compatibility_adapter: false,
            };
            let readiness = self
                .intake
                .readiness(
                    erpx_files_server::public::attachment_features::attachments_v2_enabled(),
                )
                .await
                .map_err(business)?;
            let environment = GenericUploadEnvironment {
                v2_enabled: erpx_files_server::public::attachment_features::attachments_v2_enabled(),
                v2_read_only: erpx_files_server::public::attachment_features::attachments_v2_read_only(),
                uploads_frozen: erpx_files_server::public::attachment_features::attachment_uploads_frozen(),
                scanner_enabled: readiness.enabled,
                scanner_ready: readiness.ready,
                preview_ready: readiness.preview_ready,
            };
            let generic_actor =
                erpx_files_server::public::attachment_upload::GenericUploadActor {
                    user_id: actor.user_id.as_str().to_owned(),
                    company_id: actor.company_id.as_str().to_owned(),
                    branch_id: actor.branch_id.as_ref().map(|v| v.as_str().to_owned()),
                    department_id: actor
                        .department_id
                        .as_ref()
                        .map(|v| v.as_str().to_owned()),
                };
            let length = request.bytes.len().to_string();
            let outcome = complete_generic_upload_in_unit(
                self.connection,
                self.generic_authority.as_ref(),
                self.writer.as_ref(),
                self.scanner.as_ref(),
                &generic_actor,
                &reserved.upload_intent_id,
                &reservation,
                Some(request.media_type),
                Some(&length),
                request.bytes,
                &environment,
                now,
            )
            .await
            .map_err(business)?;
            // WT generic complete: NonCompatibility plan (starter
            // product/record, non-compat reservation) stages bytes and
            // inserts the quarantined source; scan-now drains below.
            let source_id = match outcome {
                CompleteGenericUploadOutcome::NonCompatibility(value) => value
                    .get("sourceId")
                    .and_then(serde_json::Value::as_str)
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        format!("attachment-{}", reserved.upload_intent_id)
                    }),
                _ => return Err(store_failure()),
            };
            let scan_state = self
                .scanner
                .scan_now(self.connection, &source_id)
                .await?;
            // 4. readAttachments1 (pos-image-source facts):
            //    RD_POS_IMAGE_SOURCE files_wave1b.rs:287
            //    SELECT object_key,preview_object_key,preview_checksum_sha256
            //    FROM attachments WHERE id=$1 AND company_id=$2
            //    AND source_state='available'  binds [source_id, company]
            //    (files pos-images-facts.ts:13-28). Missing/preview-less row
            //    -> preview None; the application raises
            //    POS_IMAGE_PREVIEW_UNAVAILABLE (application/images.rs:335-345).
            let row: Option<(Option<String>, Option<String>, Option<String>)> = pg(
                sqlx::query_as(
                    "SELECT object_key,preview_object_key,preview_checksum_sha256 FROM attachments WHERE id=$1 AND company_id=$2 AND source_state='available'",
                )
                .bind(&source_id)
                .bind(actor.company_id.as_str())
                .fetch_optional(&mut *self.connection)
                .await,
            )?;
            let (object_key, preview_object_key, preview_checksum) =
                row.unwrap_or((None, None, None));
            Ok(StoredImageFacts {
                source_id,
                attachment_link_id: reserved.attachment_link_id.clone(),
                attachment_set_id: set.id.clone(),
                object_key,
                preview_object_key,
                preview_checksum_sha256: preview_checksum,
                scan_state,
            })
        })
    }

    // TS writePosProductImages1 (pos-images.ts:168)
    //   -> nativePosRun 'images_writeposproductimages1_60' binds (adapter :61):
    //   [imageId, companyId, productId, object_key, preview_object_key,
    //    digest, width, height, mime, source, fact10(metadata), userId,
    //    fact12(now), sourceId, attachmentLinkId, id(setId),
    //    preview_checksum_sha256]
    //   -> owner_writes.rs:798-799 INSERT ... ON CONFLICT(id) DO NOTHING
    //      (metadata_json bound ?::jsonb at position 11).
    fn write_product_image<'a>(
        &'a mut self,
        actor: &'a PosActor,
        row: &'a ProductImageRow,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let company = actor.company_id.as_str();
            pg(sqlx::query(
                "INSERT INTO pos_product_images(id,company_id,product_id,object_key,thumbnail_key,sha256,width,height,mime_type,source,metadata_json,created_by,created_at,attachment_source_id,attachment_link_id,attachment_set_id,thumbnail_checksum_sha256) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11::jsonb,$12,$13,$14,$15,$16,$17) ON CONFLICT(id) DO NOTHING",
            )
            .bind(&row.image_id)
            .bind(company)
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
            .await)?;
            Ok(())
        })
    }

    // TS final posCommand('catalog.image', {productId, imageId,
    //   expectedVersion}, key) (pos-images.ts:146,169).
    // Receipt-fenced (r65f03 D4b-i, r64e05 must-fix): identity/hash/
    // result mirror execute_pos_command (receipt_identity domain
    // /commands.rs:4194; sha256 SQL digest adapters/commands.rs:824;
    // pre-check application/commands.rs receipt branch; insert with
    // ON CONFLICT DO NOTHING + rows==1 else IDEMPOTENCY_CONFLICT).
    // Exact retry therefore replays Ok instead of a false
    // POS_VERSION_CONFLICT after the catalog version moved. The draft
    // bind itself is the shared PosCatalogImageBinder (below); the
    // version FOR UPDATE read + branch check + set_catalog_image keep
    // the adapters/commands.rs:1273-1378 SQL shapes.
    fn bind_catalog_image<'a>(
        &'a mut self,
        actor: &'a PosActor,
        product_id: &'a str,
        image_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let command = PosCommand::parse(
                PosOperation::CatalogImage,
                CommandKey::new(key)?,
                &serde_json::json!({
                    "productId": product_id,
                    "imageId": image_id,
                    "expectedVersion": expected_version,
                }),
            )?;
            let hash: String = pg(sqlx::query_scalar(
                "SELECT encode(sha256(convert_to($1,'UTF8')),'hex')",
            )
            .bind(command.receipt_identity(actor))
            .fetch_one(&mut *self.connection)
            .await)?;
            let prior: Option<String> = pg(sqlx::query_scalar(
                "SELECT request_hash FROM pos_receipts WHERE id=$1",
            )
            .bind(key)
            .fetch_optional(&mut *self.connection)
            .await)?;
            if let Some(prior_hash) = prior {
                if prior_hash != hash {
                    return Err(idempotency_conflict());
                }
                return Ok(());
            }
            let company = actor.company_id.as_str();
            let current: Option<i64> = pg(sqlx::query_scalar(
                "SELECT version FROM pos_catalog WHERE product_id=$1 AND company_id=$2 FOR UPDATE",
            )
            .bind(product_id)
            .bind(company)
            .fetch_optional(&mut *self.connection)
            .await)?;
            let current = current.ok_or_else(|| {
                BusinessError::new(
                    FailureKind::NotFound,
                    "POS_PRODUCT_INVALID",
                    "Catalog not found.",
                )
            })?;
            if current != expected_version {
                return Err(version_changed());
            }
            if let Some(branch_id) = &actor.branch_id {
                let inside: bool = pg(sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM pos_register_catalog rc JOIN pos_registers r ON r.id=rc.register_id WHERE rc.product_id=$1 AND r.branch_id=$2 AND r.company_id=$3)",
                )
                .bind(product_id)
                .bind(branch_id.as_str())
                .bind(company)
                .fetch_one(&mut *self.connection)
                .await)?;
                if !inside {
                    return Err(BusinessError::new(
                        FailureKind::NotFound,
                        "POS_PRODUCT_INVALID",
                        "Catalog is outside this Branch.",
                    ));
                }
            }
            let binder = PosCatalogImageBinder::new(self.role.clone());
            binder
                .bind_draft(
                    &mut *self.connection,
                    actor,
                    product_id,
                    image_id,
                    key,
                    TimestampMillis::new(self.now),
                )
                .await?;
            let changed = pg(sqlx::query(
                "UPDATE pos_catalog SET image_id=$1,version=version+1 WHERE product_id=$2 AND company_id=$3 AND version=$4",
            )
            .bind(image_id)
            .bind(product_id)
            .bind(company)
            .bind(expected_version)
            .execute(&mut *self.connection)
            .await)?
            .rows_affected();
            if changed != 1 {
                return Err(version_changed());
            }
            let result = PosResult::new(product_id.to_owned(), None).acknowledged(
                PosAcknowledgement::CatalogImage {
                    image_id: image_id.to_owned(),
                },
            );
            let result_json =
                serde_json::to_string(&result.to_wire()).map_err(|_| store_failure())?;
            let inserted = pg(sqlx::query(
                "INSERT INTO pos_receipts(id,company_id,request_hash,result_json,created_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT(id) DO NOTHING",
            )
            .bind(key)
            .bind(company)
            .bind(&hash)
            .bind(&result_json)
            .bind(self.now)
            .execute(&mut *self.connection)
            .await)?
            .rows_affected();
            if inserted != 1 {
                return Err(idempotency_conflict());
            }
            // Audit mirror (adapters/commands.rs audit()): direct
            // catalog.image commands write this row in
            // execute_pos_command; the upload path must not skip it.
            let details = serde_json::json!({
                "input": serde_json::from_str::<serde_json::Value>(&command.canonical_input).unwrap_or(serde_json::Value::Null),
                "result": serde_json::from_str::<serde_json::Value>(&result_json).unwrap_or(serde_json::Value::Null),
                "assignmentId": actor.assignment_id.as_str(),
            })
            .to_string();
            pg(sqlx::query(
                "INSERT INTO pos_audit(id,company_id,branch_id,actor_id,operation,record_id,details_json,created_at) VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(company)
            .bind(actor.branch_id.as_ref().map(|value| value.as_str()))
            .bind(actor.user_id.as_str())
            .bind(command.operation())
            .bind(product_id)
            .bind(&details)
            .bind(self.now)
            .execute(&mut *self.connection)
            .await)?;
            Ok(())
        })
    }

    // TS requirePosImageSource(actor, imageId) serve mode
    // (application/pos-images.ts:180 -> pos-image-source.ts:67-84):
    // row -> authorize read -> bound-only. Row read is
    // PRODUCT_IMAGE_SOURCE_LOCK (read_tail_r34_reads.rs:306-317,
    // kind pos_lock_product_image_source; PG form adapters/commands.rs:
    // 1323-1333) FOR SHARE OF image,source,link,set_row — the lease TS
    // withPosProductImageRead also holds around the byte read.
    // Draft adds source.bytes/preview_bytes to the projection (needed
    // by read_verified; ImageSourceFacts has no size field) and the
    // nullable product filter (? IS NULL OR product_id=?) binds.
    fn require_image_source<'a>(
        &'a mut self,
        actor: &'a PosActor,
        image_id: &'a str,
    ) -> PosFuture<'a, ImageSourceFacts> {
        Box::pin(async move {
            self.ready().await?;
            let row = self
                .read_source_lock(actor, image_id, None)
                .await?
                .ok_or_else(image_unavailable_scanning)?;
            // authorize read (direct POS branch, permission pos.read).
            self.authorize_direct(actor, &row.product_id, PosImageOp::Read)
                .await?;
            if row.set_state != "bound" || row.link_state != "bound" {
                return Err(image_unavailable_unbound());
            }
            // Witness for record_access re-verify: product image json is
            // commerce_rd_pos_product_image (native_commerce_read_sql.rs:
            // 1095-1097 SELECT to_jsonb(product)::text ... WHERE id=? AND
            // company_id=?) binds [product_id, company] — TS
            // posImageProductSourceImage (commerce pos-images-facts.ts:14-16).
            let product_image: Option<String> = pg(sqlx::query_scalar(
                "SELECT to_jsonb(product)::text FROM commerce_products product WHERE product.id=$1 AND product.company_id=$2",
            )
            .bind(&row.product_id)
            .bind(actor.company_id.as_str())
            .fetch_optional(&mut *self.connection)
            .await)?;
            self.serve_witness = Some(ServeWitness {
                image_id: image_id.to_owned(),
                object_key: row.facts.object_key.clone(),
                object_size: row.source_bytes,
                object_sha256: row.facts.sha256.clone(),
                preview_key: row.facts.thumbnail_key.clone(),
                preview_size: row.preview_bytes,
                preview_sha256: row.facts.thumbnail_checksum_sha256.clone(),
                product_image: product_image.unwrap_or_default(),
                set_state: row.set_state.clone(),
                link_state: row.link_state.clone(),
                expected_target_version: row.expected_target_version,
                component_ref: row.component_ref.clone(),
            });
            Ok(row.facts)
        })
    }

    // TS file(key) (pos-images.ts:181-183): null -> POS_IMAGE_MISSING in
    // the application (application/images.rs:438-441). Size/checksum come
    // from the serve witness stash; an unstashed key is a programming
    // error against the trait contract -> fail closed.
    fn read_file<'a>(&'a mut self, object_key: &'a str) -> PosFuture<'a, Option<Vec<u8>>> {
        Box::pin(async move {
            let witness = self.serve_witness.as_ref().ok_or_else(store_failure)?;
            let (size, checksum) = if object_key == witness.object_key {
                (witness.object_size, witness.object_sha256.clone())
            } else if object_key == witness.preview_key {
                (witness.preview_size, witness.preview_sha256.clone())
            } else {
                return Err(store_failure());
            };
            self.bytes.get_verified(object_key, size, &checksum).await
        })
    }

    // TS writeAttachmentEvents1 (pos-images.ts:187) via adapter:
    //   nativeWriteAttachmentEvents1 -> collaboration
    //   native-attachment-access-event.ts:8-22 -> attachment_event_statement
    //   INSERT INTO attachment_events(id,company_id,attachment_id,link_id,
    //     set_id,actor_id,action,details_json,created_at)
    //     VALUES(?,?,?,?,?,?,'content.read',?::jsonb,?)
    //   binds [uuid, company, source_id(identifier), link_id(recordId),
    //          set_id(item_id), userId, details(fact6), now(fact7)]
    //   (notification_statement.rs:5451-5463 — executed here directly;
    //    same bytes the TS planner+run produced.)
    // Before inserting: re-verify the serve witness (TS
    // withPosProductImageRead after-read compare ->
    // POS_IMAGE_READ_CHANGED): source row re-read under its FOR SHARE
    // lease + product json + authorize read again. Draft scope: image
    // row fields + set/link states + product json (see REPORT S1 for
    // the full TS lock/witness set not replicated).
    fn record_access<'a>(
        &'a mut self,
        actor: &'a PosActor,
        source: &'a ImageSourceFacts,
        original: bool,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let witness = self.serve_witness.clone().ok_or_else(store_failure)?;
            let _ = source;
            let row = self
                .read_source_lock(actor, &witness.image_id, None)
                .await?
                .ok_or_else(read_changed)?;
            let product_image: Option<String> = pg(sqlx::query_scalar(
                "SELECT to_jsonb(product)::text FROM commerce_products product WHERE product.id=$1 AND product.company_id=$2",
            )
            .bind(&row.product_id)
            .bind(actor.company_id.as_str())
            .fetch_optional(&mut *self.connection)
            .await)?;
            if row.facts.object_key != witness.object_key
                || row.facts.thumbnail_key != witness.preview_key
                || row.facts.sha256 != witness.object_sha256
                || row.facts.thumbnail_checksum_sha256 != witness.preview_sha256
                || row.facts.attachment_source_id != source.attachment_source_id
                || row.set_state != witness.set_state
                || row.link_state != witness.link_state
                || row.expected_target_version != witness.expected_target_version
                || row.component_ref != witness.component_ref
                || product_image.unwrap_or_default() != witness.product_image
            {
                return Err(read_changed());
            }
            self.authorize_direct(actor, &row.product_id, PosImageOp::Read)
                .await
                .map_err(|_| read_changed())?;
            let details = serde_json::json!({
                "owner": "pos_product_image",
                "variant": if original { "original" } else { "preview" },
            })
            .to_string();
            pg(sqlx::query(
                "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,'content.read',$7::jsonb,$8)",
            )
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(actor.company_id.as_str())
            .bind(&source.attachment_source_id)
            .bind(&source.attachment_link_id)
            .bind(&source.attachment_set_id)
            .bind(actor.user_id.as_str())
            .bind(&details)
            .bind(self.now)
            .execute(&mut *self.connection)
            .await)?;
            Ok(())
        })
    }
}

// ---------- store internals ----------

struct SourceRow {
    product_id: String,
    facts: ImageSourceFacts,
    set_state: String,
    link_state: String,
    expected_target_version: i64,
    component_ref: Option<String>,
    source_bytes: usize,
    preview_bytes: usize,
}

impl<'c> PgPosImageStore<'c> {
    // PG form of PRODUCT_IMAGE_SOURCE_LOCK (read_tail_r34_reads.rs:306-317;
    // landed subset adapters/commands.rs:1323-1333) + source byte sizes.
    // Binds [image_id, company_id, product_id?]: ($3 IS NULL OR ...) is the
    // TS nullable-filter shape (read_tail :316). FOR SHARE lease retained.
    async fn read_source_lock(
        &mut self,
        actor: &PosActor,
        image_id: &str,
        product_filter: Option<&str>,
    ) -> Result<Option<SourceRow>, BusinessError> {
        let row = pg(sqlx::query(
            "SELECT image.product_id,image.object_key,image.thumbnail_key,image.mime_type,image.sha256,image.thumbnail_checksum_sha256,image.attachment_source_id,image.attachment_link_id,image.attachment_set_id,set_row.state AS set_state,link.state AS link_state,set_row.expected_target_version,set_row.component_ref,source.bytes AS source_bytes,COALESCE(source.preview_bytes,0) AS preview_bytes FROM pos_product_images image JOIN attachments source ON source.id=image.attachment_source_id AND source.company_id=image.company_id AND source.owner_type='product' AND source.owner_id=image.product_id AND source.source_state='available' AND source.checksum_sha256=image.sha256 AND source.object_key=image.object_key JOIN attachment_links link ON link.id=image.attachment_link_id AND link.attachment_id=source.id JOIN attachment_sets set_row ON set_row.id=image.attachment_set_id AND link.set_id=set_row.id AND set_row.company_id=image.company_id AND set_row.target_type='product' AND set_row.target_id=image.product_id AND set_row.purpose_key='product_image' AND set_row.component_kind='record' WHERE image.id=$1 AND image.company_id=$2 AND ($3::text IS NULL OR image.product_id=$3) FOR SHARE OF image,source,link,set_row",
        )
        .bind(image_id)
        .bind(actor.company_id.as_str())
        .bind(product_filter)
        .fetch_optional(&mut *self.connection)
        .await)?;
        row.map(|r| {
            let object_key: Option<String> = r.try_get("object_key").unwrap_or_default();
            let thumbnail_key: Option<String> = r.try_get("thumbnail_key").unwrap_or_default();
            let product_id: String = pg(r.try_get("product_id"))?;
            Ok(SourceRow {
                product_id: product_id.clone(),
                facts: ImageSourceFacts {
                    product_id,
                    object_key: object_key.ok_or_else(store_failure)?,
                    thumbnail_key: thumbnail_key.ok_or_else(store_failure)?,
                    mime_type: pg(r.try_get("mime_type"))?,
                    sha256: pg(r.try_get("sha256"))?,
                    thumbnail_checksum_sha256: pg(
                        r.try_get::<Option<String>, _>("thumbnail_checksum_sha256"),
                    )?
                        .unwrap_or_default(),
                    attachment_source_id: pg(r.try_get("attachment_source_id"))?,
                    attachment_link_id: pg(r.try_get("attachment_link_id"))?,
                    attachment_set_id: pg(r.try_get("attachment_set_id"))?,
                },
                set_state: pg(r.try_get("set_state"))?,
                link_state: pg(r.try_get("link_state"))?,
                expected_target_version: pg(r.try_get("expected_target_version"))?,
                component_ref: pg(r.try_get("component_ref"))?,
                source_bytes: usize::try_from(pg(r.try_get::<i64, _>("source_bytes"))?)
                    .map_err(|_| store_failure())?,
                preview_bytes: usize::try_from(pg(r.try_get::<i64, _>("preview_bytes"))?)
                    .map_err(|_| store_failure())?,
            })
        })
        .transpose()
    }

}

// ---------- service + backend (mirror PosService/PosBackend, pos.rs) ----------

// ---------- catalog.image draft-bind (D4b-i) ----------
//
// Single bind implementation shared by both bind paths:
// * store path: PgPosImageStore::bind_catalog_image (above) wraps
//   this call with pos_receipts pre-check/insert + audit (the r64e05
//   store-path must-fix);
// * command path: PgPosCommandRepository::require_catalog_image_source
//   delegates here through PosCatalogImageBindPort when composition
//   injects it (pos.rs command wiring); execute_pos_command already
//   receipt-fences that path (pre-check + insert).
// Guards evaluate inline (document_derivative_postgres.rs eval_guard
// precedent) instead of staging command_assertions rows: outcome-
// identical to TS prepareAttachmentBinding; the sole observable
// divergence is the absence of assertion rows under the catalog.image
// key (D4b-Q1, lead decision owed). Guard 1 (sanitization
// attestation, files_wave1b.rs:790-794) does not apply to product
// targets and is skipped, as in TS.

fn binding_changed() -> BusinessError {
    // Code precedent finance_attachment_command.rs changed();
    // message follows the r61 draft guard-failure surface.
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_BINDING_CHANGED",
        "The file binding changed. Refresh before retrying.",
    )
}

#[derive(Clone)]
pub struct PosCatalogImageBinder {
    role: String,
}

impl PosCatalogImageBinder {
    pub fn new(role: String) -> Self {
        Self { role }
    }

    fn facts_actor(&self, actor: &PosActor) -> PosProductImageActor {
        PosProductImageActor {
            user_id: actor.user_id.as_str().to_owned(),
            company_id: actor.company_id.as_str().to_owned(),
            branch_id: actor.branch_id.as_ref().map(|v| v.as_str().to_owned()),
            department_id: actor.department_id.as_ref().map(|v| v.as_str().to_owned()),
            assignment_id: actor.assignment_id.as_str().to_owned(),
            role: self.role.clone(),
            permissions: actor.permissions.clone(),
        }
    }

    async fn authorize_bind(
        &self,
        connection: &mut PgConnection,
        actor: &PosActor,
        product_id: &str,
        now: i64,
    ) -> Result<(), BusinessError> {
        // Direct POS branch (policy.ts) via StaffPosProductFacts,
        // same shape as PgPosImageStore::authorize_direct.
        let facts_actor = self.facts_actor(actor);
        let query = pos_product_image_query(&facts_actor, product_id, PosImageOp::Bind, now);
        let row = crate::attachment_dispatcher_ports::StaffPosProductFacts
            .read_pos_product(connection, &query)
            .await
            .map_err(business)?;
        pos_product_image_scope(PosImageOp::Bind, row.as_ref())?;
        Ok(())
    }

    /// TS requirePosImageSource bind mode (pos-image-source.ts:67-84)
    /// (service.ts:613-659), inline form. Bound/bound answers Ok;
    /// draft/draft executes the bind; anything else is the TS 404.
    pub async fn bind_draft(
        &self,
        connection: &mut PgConnection,
        actor: &PosActor,
        product_id: &str,
        image_id: &str,
        command_key: &str,
        now: TimestampMillis,
    ) -> Result<(), BusinessError> {
        let now_ms = now.get();
        let company = actor.company_id.as_str();
        // Source lock: adapters/commands.rs:1323-1333 shape extended
        // with guard-2 binds (expected_target_version, component_ref).
        let row = pg(sqlx::query(
            "SELECT image.product_id,image.attachment_set_id,set_row.state AS set_state,link.state AS link_state,set_row.expected_target_version,set_row.component_ref FROM pos_product_images image JOIN attachments source ON source.id=image.attachment_source_id AND source.company_id=image.company_id AND source.owner_type='product' AND source.owner_id=image.product_id AND source.source_state='available' AND source.checksum_sha256=image.sha256 AND source.object_key=image.object_key JOIN attachment_links link ON link.id=image.attachment_link_id AND link.attachment_id=source.id JOIN attachment_sets set_row ON set_row.id=image.attachment_set_id AND link.set_id=set_row.id AND set_row.company_id=image.company_id AND set_row.target_type='product' AND set_row.target_id=image.product_id AND set_row.purpose_key='product_image' AND set_row.component_kind='record' WHERE image.id=$1 AND image.company_id=$2 AND image.product_id=$3 FOR SHARE OF image,source,link,set_row",
        )
        .bind(image_id)
        .bind(company)
        .bind(product_id)
        .fetch_optional(&mut *connection)
        .await)?
        .ok_or_else(image_unavailable_scanning)?;
        let row_product: String = pg(row.try_get("product_id"))?;
        if row_product != product_id {
            return Err(image_unavailable_scanning());
        }
        let set_id: String = pg(row.try_get("attachment_set_id"))?;
        let set_state: String = pg(row.try_get("set_state"))?;
        let link_state: String = pg(row.try_get("link_state"))?;
        let lock_expected: i64 = pg(row.try_get("expected_target_version"))?;
        let lock_component_ref: Option<String> = pg(row.try_get("component_ref"))?;
        // TS authorize bind first (pos-image-source.ts:71).
        self.authorize_bind(connection, actor, product_id, now_ms)
            .await?;
        if set_state == "bound" && link_state == "bound" {
            return Ok(());
        }
        if !(set_state == "draft" && link_state == "draft") {
            return Err(image_unavailable_unbound());
        }
        // legacyWriterGuard("set", id) (prepare order); pg() masks the
        // field-native refusal as store-unavailable (retained D3).
        pg(sqlx::query_scalar::<_, bool>(
            "SELECT erpx_files_assert_legacy_writer('set',$1)",
        )
        .bind(&set_id)
        .fetch_one(&mut *connection)
        .await)?;
        // Set re-read + TS prepare checks: target 422, context 422,
        // locked 409, stale 409 (service.ts:622-629).
        let set_row = pg(sqlx::query(
            "SELECT target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,required_count,state FROM attachment_sets WHERE id=$1 AND company_id=$2",
        )
        .bind(&set_id)
        .bind(company)
        .fetch_optional(&mut *connection)
        .await)?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_SET_NOT_FOUND",
                "Attachment set not found.",
            )
        })?;
        let s_target_type: String = pg(set_row.try_get("target_type"))?;
        let s_target_id: String = pg(set_row.try_get("target_id"))?;
        let s_component_kind: String = pg(set_row.try_get("component_kind"))?;
        let s_component_ref: Option<String> = pg(set_row.try_get("component_ref"))?;
        let s_purpose_key: String = pg(set_row.try_get("purpose_key"))?;
        let s_expected: i64 = pg(set_row.try_get("expected_target_version"))?;
        let s_policy_version: i64 = pg(set_row.try_get("policy_version"))?;
        let s_required: i64 = pg(set_row.try_get("required_count"))?;
        let s_state: String = pg(set_row.try_get("state"))?;
        if s_target_type != "product" || s_target_id != product_id {
            return Err(BusinessError::invalid(
                "ATTACHMENT_SET_TARGET",
                "A file set belongs to another record.",
            ));
        }
        if s_purpose_key != "product_image"
            || s_component_kind != "record"
            || s_component_ref != lock_component_ref
        {
            return Err(BusinessError::invalid(
                "ATTACHMENT_BINDING_CONTEXT",
                "Choose only files prepared for this exact domain action and component.",
            ));
        }
        if s_state != "draft" {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "ATTACHMENT_SET_LOCKED",
                "A file set was already bound or closed.",
            ));
        }
        if s_expected != lock_expected {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "ATTACHMENT_SET_STALE",
                "Create a file set for the current record version.",
            ));
        }
        // Owner version guard inline (service.ts:639): EXISTS commerce
        // product at the set's expected (commerce) version. Distinct
        // from the pos_catalog version set_catalog_image bumps.
        let guard: bool = pg(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM commerce_products WHERE id=$1 AND company_id=$2 AND version=$3)",
        )
        .bind(product_id)
        .bind(company)
        .bind(lock_expected)
        .fetch_one(&mut *connection)
        .await)?;
        if !guard {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "ATTACHMENT_TARGET_CHANGED",
                "The record changed after this file reservation. Create a file set for its current version.",
            ));
        }
        // Links: active draft links, scan state, required count
        // (service.ts:640-643); guard-3 inline per link
        // (files_wave1b.rs:810-812 condition, 4 binds).
        let links = pg(sqlx::query(
            "SELECT l.id AS link_id,l.attachment_id,a.source_state,a.checksum_sha256,a.media_type,a.bytes FROM attachment_links l JOIN attachments a ON a.id=l.attachment_id AND a.company_id=l.company_id WHERE l.set_id=$1 AND l.company_id=$2 AND l.state='draft' ORDER BY l.created_at,l.id",
        )
        .bind(&set_id)
        .bind(company)
        .fetch_all(&mut *connection)
        .await)?;
        if links.is_empty() {
            return Err(BusinessError::invalid(
                "ATTACHMENT_SET_EMPTY",
                "Bind at least one available file.",
            ));
        }
        let mut manifest = Vec::new();
        for link in &links {
            let source_state: String = pg(link.try_get("source_state"))?;
            if source_state != "available" {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "ATTACHMENT_SCAN_PENDING",
                    "Every active file must pass malware scanning before this action.",
                ));
            }
            let link_id: String = pg(link.try_get("link_id"))?;
            let checksum: String = pg(link.try_get("checksum_sha256"))?;
            let g3: bool = pg(sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id WHERE l.id=$1 AND l.set_id=$2 AND s.company_id=$3 AND l.state='draft' AND a.source_state='available' AND a.checksum_sha256=$4)",
            )
            .bind(&link_id)
            .bind(&set_id)
            .bind(company)
            .bind(&checksum)
            .fetch_one(&mut *connection)
            .await)?;
            if !g3 {
                return Err(binding_changed());
            }
            manifest.push(serde_json::json!({
                "linkId": link_id,
                "sourceId": pg(link.try_get::<String, _>("attachment_id"))?,
                "purposeKey": "product_image",
                "checksumSha256": checksum,
                "mediaType": pg(link.try_get::<String, _>("media_type"))?,
                "bytes": pg(link.try_get::<i64, _>("bytes"))?,
            }));
        }
        if (links.len() as i64) < s_required {
            return Err(BusinessError::invalid(
                "ATTACHMENT_REQUIRED",
                "At least 1 product_image file(s) are required.",
            ));
        }
        // Guard-2 inline (files_wave1b.rs:798-800 condition, 9 binds).
        let g2: bool = pg(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM attachment_sets WHERE id=$1 AND company_id=$2 AND target_type=$3 AND target_id=$4 AND state='draft' AND expected_target_version=$5 AND policy_version=$6 AND purpose_key=$7 AND component_kind=$8 AND component_ref IS NOT DISTINCT FROM $9)",
        )
        .bind(&set_id)
        .bind(company)
        .bind("product")
        .bind(product_id)
        .bind(lock_expected)
        .bind(s_policy_version)
        .bind("product_image")
        .bind("record")
        .bind(lock_component_ref.as_deref())
        .fetch_one(&mut *connection)
        .await)?;
        if !g2 {
            return Err(binding_changed());
        }
        // SR_058 per link (files_wave1b.rs:143) with ==1 fence
        // (finance_attachment_command.rs bind precedent).
        for link in &links {
            let link_id: String = pg(link.try_get("link_id"))?;
            let updated = pg(sqlx::query(
                "UPDATE attachment_links l SET state='bound',bound_at=$1,binding_type=$2,binding_id=$3 FROM attachment_sets s WHERE l.id=$4 AND l.set_id=s.id AND s.company_id=$5 AND l.state='draft'",
            )
            .bind(now_ms)
            .bind("record_document")
            .bind(product_id)
            .bind(&link_id)
            .bind(company)
            .execute(&mut *connection)
            .await)?
            .rows_affected();
            if updated != 1 {
                return Err(binding_changed());
            }
        }
        // SR_020 set bound under the catalog.image command key (==1).
        let updated = pg(sqlx::query(
            "UPDATE attachment_sets SET state='bound',bound_at=$1,bound_command_id=$2,updated_at=$3 WHERE id=$4 AND company_id=$5 AND state='draft'",
        )
        .bind(now_ms)
        .bind(command_key)
        .bind(now_ms)
        .bind(&set_id)
        .bind(company)
        .execute(&mut *connection)
        .await)?
        .rows_affected();
        if updated != 1 {
            return Err(binding_changed());
        }
        // SR_021 set.bound event, deterministic id (TS
        // attachment-bind-<hash(commandId\0setId)[..32]>). Verbatim
        // insert: a replay race hits the SR fences above first
        // (D4b-Q5; finance-style ON CONFLICT DO NOTHING not taken).
        let event_id = format!(
            "attachment-bind-{}",
            &hex_sha256(format!("{command_key}\\0{set_id}").as_bytes())[..32]
        );
        let details = serde_json::json!({
            "bindingType": "record_document",
            "bindingId": product_id,
            "manifest": manifest,
        })
        .to_string();
        pg(sqlx::query(
            "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,'set.bound',$5,$6)",
        )
        .bind(&event_id)
        .bind(company)
        .bind(&set_id)
        .bind(actor.user_id.as_str())
        .bind(&details)
        .bind(now_ms)
        .execute(&mut *connection)
        .await)?;
        Ok(())
    }
}

// Per-(holding, company) files ports captured at binding time. Every
// field is fail-closed at binding: a company whose intake probe cannot
// be built is simply not mounted (binding draft), never mounted with
// UnavailableIntakeReadiness (contrast FilesService::create_set using
// UnavailableIntakeReadiness at files.rs:1030 for the generic route —
// POS upload must not mint sets the scanner cannot accept).
pub struct PosImageFiles {
    pub intake: Arc<dyn AttachmentIntakeReadinessPort>,
    pub generic_authority: Arc<dyn GenericUploadAuthority>,
    pub writer: Arc<LocalGenericUploadQuarantineWriter>,
    pub scanner: Arc<dyn GenericUploadScanner>,
    pub bytes: Arc<PosImageByteReader>,
}

#[derive(Clone, Copy)]
struct PosImageSources;

impl erpx_identity_access_server::public::effective_authority::HoldingWorkSourcePreparation
    for PosImageSources
{
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        // PosCommandSources (pos.rs:109-119) verbatim.
        Box::pin(async move {
            erpx_finance_server::public::pos_sources::lock_pos_finance_sources(connection)
                .await
                .map_err(business)?;
            erpx_organization_server::public::pos_issuer::lock_pos_issuer_source(connection)
                .await
                .map_err(business)?;
            erpx_commerce_server::public::pos_catalog::lock_pos_catalog(connection)
                .await
                .map_err(business)?;
            erpx_inventory_server::public::availability_read::lock_availability_sources(
                connection,
            )
            .await
            .map_err(business)?;
            erpx_manage_erpx_server::public::lock_beta_policy_sources(connection)
                .await
                .map_err(business)?;
            Ok(())
        })
    }
}

pub struct UploadArgs<'a> {
    pub host: &'a str,
    pub proof: DeviceProof,
    pub selection: HoldingWorkspaceRequest,
    pub holding_slug: String,
    pub facts: erpx_pos_server::public::images::UploadFacts,
    pub content_length: Option<String>,
    pub body: Vec<u8>,
}

pub struct PosImagesService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: PosConfiguration,
    clock: Arc<C>,
    files: Arc<PosImageFiles>,
}

impl<C: Clock + Send + Sync + 'static> PosImagesService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: PosConfiguration,
        clock: Arc<C>,
        files: Arc<PosImageFiles>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            files,
        }
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    fn configure_access() -> WorkAuthorizationRequest {
        // upload: TS require pos.configure (adapters/pos-images.ts:92 +
        // application pos-images.ts:132); application also enforces.
        WorkAuthorizationRequest {
            permission: "pos.configure".into(),
            module: Some("pos".into()),
            destination: "pos".into(),
            api: true,
        }
    }
    fn read_access() -> WorkAuthorizationRequest {
        // PosService::read_access (pos.rs:675-682).
        WorkAuthorizationRequest {
            permission: "pos.read".into(),
            module: Some("pos".into()),
            destination: "pos".into(),
            api: true,
        }
    }

    // Purchase fence (TS requirePosPurchased, adapters/purchase-boundary.ts:
    // 18-20 -> checkPurchasedCapability(pos.sales, purpose)).
    // Rust precedent: PgCompanyPurchaseReader::inspect + require_allowed
    // (generic_attachment_bind.rs:600-619; workspace_entitlements batch
    // pos.rs:1554-1568). Mode helper: landing lifts pos_purchase_mode
    // (pos.rs:1486-1511, ERPX_POS_PACKAGE_ENFORCEMENT) to pub(crate).
    async fn require_purchase(
        connection: &mut PgConnection,
        holding: &HoldingId,
        company: &CompanyId,
        capability: &str,
        purpose: CapabilityPurpose,
        now: TimestampMillis,
    ) -> Result<(), Error> {
        let mode = crate::pos::pos_purchase_mode()?;
        if mode
            == erpx_commercial_server::public::purchases::PackageEnforcementMode::Disabled
        {
            return Ok(());
        }
        let catalogue = current_package_catalogue()?;
        let mut reader = PgCompanyPurchaseReader::new(
            holding.clone(),
            company.clone(),
            connection,
            &catalogue,
        );
        reader
            .inspect(
                &PurchaseRequest {
                    capabilities: vec![capability.to_owned()],
                    purpose,
                    mode,
                },
                now,
            )
            .await?
            .require_allowed()?;
        Ok(())
    }

    fn mint_actor(current: &AuthorizedWorkContext) -> Result<PosActor, BusinessError> {
        // PosService::command actor mint (pos.rs:1264-1274); holding/company
        // fences already ran in the closure before this call.
        let selected = current.selection();
        let workspace = selected.workspace();
        let assignment = selected.assignment();
        Ok(PosActor {
            user_id: current.user_id().clone(),
            holding_id: current.holding_id().clone(),
            company_id: workspace.company_id.clone(),
            branch_id: workspace.branch_id.clone(),
            department_id: workspace.department_id.clone(),
            assignment_id: assignment.id.clone(),
            permissions: current.command_iam_metadata().permissions.clone(),
            modules: current.modules().to_vec(),
            expires_at: current.expires_at(),
        })
    }

    // Upload: PosService::command shape (pos.rs:1198-1222
    // execute_with_sources + require_permission), then the TS adapter
    // purchase fence (pos.sales/new-work, adapters/pos-images.ts:92)
    // inside the same unit, then the owner application over the store.
    pub async fn upload_image(&self, a: UploadArgs<'_>) -> Result<Value, Error> {
        let UploadArgs {
            host,
            proof,
            selection,
            holding_slug,
            facts,
            content_length,
            body,
        } = a;
        // LANDING: add `pub fn holding()` beside company() (pos.rs:594-596);
        // PosConfiguration fields are module-private to crate::pos.
        let holding = self.configuration.holding().clone();
        let company = self.configuration.company().clone();
        let clock = self.clock.clone();
        let files = self.files.clone();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                Self::configure_access(),
                PosImageSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let files = files.clone();
                    let holding_slug = holding_slug.clone();
                    let facts = facts.clone();
                    let content_length = content_length.clone();
                    let body = body.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("pos.configure")?;
                        let now = clock.now();
                        Self::require_purchase(
                            connection,
                            &holding,
                            &company,
                            "pos.sales",
                            CapabilityPurpose::NewWork,
                            now,
                        )
                        .await?;
                        let actor = Self::mint_actor(current)?;
                        let mut store = PgPosImageStore::new(
                            connection,
                            current,
                            now,
                            files.intake.clone(),
                            files.generic_authority.clone(),
                            files.writer.clone(),
                            files.scanner.clone(),
                            files.bytes.clone(),
                            &holding_slug,
                        )?;
                        let result = upload_pos_product_image(
                            &mut store,
                            &actor,
                            now,
                            &facts,
                            content_length.as_deref(),
                            &body,
                        )
                        .await?;
                        // {"id": productId, "imageId": ..} — CatalogImage
                        // ack to_wire (domain/commands.rs:1920-1922);
                        // images_http valid_receipt pins exactly these keys.
                        Ok(result.to_wire())
                    })
                },
            )
            .await
    }

    // Serve: PosService::workspace shape (pos.rs:715-732
    // execute_with_sources_deferred + read_access), purchase history
    // fence before AND after the byte read (TS adapter :93 +
    // product-image-read.ts re-check), owner application over store.
    // NOTE D5: TS withPosProductImageRead additionally leases package
    // settlement sources, commerce product writer lock
    // (posImageProductSourceLocks = COMMERCE_LOCK_PRODUCT_WRITER),
    // attachment private-read locks, file-denial locks, queued-command
    // and scheduled-feature locks, and re-verifies the private reader
    // (requirePrivateAttachmentReaderCurrent) + flushes finance deferred
    // effects. None of those lock helpers are replicated here; the
    // store FOR SHARE lease + witness re-verify is the draft minimum.
    pub async fn serve_image<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        holding_slug: String,
        image_id: String,
        original: bool,
    ) -> Result<ServedPosImage, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding().clone();
        let company = self.configuration.company().clone();
        let clock = self.clock.clone();
        let files = self.files.clone();
        let slug = holding_slug;
        let fence_company = company.clone();
        let input = move || {
            let mut request = input()?;
            if request.company_id != fence_company {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        };
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                Self::read_access(),
                PosImageSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let files = files.clone();
                    let image_id = image_id.clone();
                    let slug = slug.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("pos.read")?;
                        let now = clock.now();
                        Self::require_purchase(
                            connection,
                            &holding,
                            &company,
                            "pos.sales",
                            CapabilityPurpose::History,
                            now,
                        )
                        .await?;
                        let actor = Self::mint_actor(current)?;
                        let mut store = PgPosImageStore::new(
                            connection,
                            current,
                            now,
                            files.intake.clone(),
                            files.generic_authority.clone(),
                            files.writer.clone(),
                            files.scanner.clone(),
                            files.bytes.clone(),
                            &slug,
                        )?;
                        let served =
                            pos_product_image(&mut store, &actor, now, &image_id, original)
                                .await?;
                        Self::require_purchase(
                            connection,
                            &holding,
                            &company,
                            "pos.sales",
                            CapabilityPurpose::History,
                            now,
                        )
                        .await?;
                        Ok(served)
                    })
                },
            )
            .await
    }
}

// Backend mirroring PosBackend (pos.rs:1606-1824): context() for reads,
// command_context() (revision+assignment mutation headers, pos.rs:
// 1648-1688) for upload. TS upload required a work context through the
// session (route requireWorkContext); the PDA gateway injects the same
// x-erpx-context-* headers the command backend consumes.
pub struct PosImagesBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<PosImagesService<C>>,
}

impl<C: Clock + Send + Sync + 'static> PosImagesBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<PosImagesService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        // PosBackend::context (pos.rs:1625-1644) verbatim shape.
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }

    fn command_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        // PosBackend::command_context (pos.rs:1648-1688) verbatim.
        let (proof, mut selection) = self.context(headers)?;
        let revision = unique_request_header(headers, "x-erpx-context-revision")?
            .ok_or_else(|| {
                BusinessError::invalid("POS_CONTEXT_REQUIRED", "Use the current work revision.")
            })?
            .parse()
            .map_err(|_| {
                BusinessError::invalid("POS_CONTEXT_REQUIRED", "Use the current work revision.")
            })?;
        let assignment = unique_request_header(headers, "x-erpx-context-assignment")?
            .ok_or_else(|| {
                BusinessError::invalid("POS_CONTEXT_REQUIRED", "Choose the current assignment.")
            })?
            .to_owned();
        let assignment_version =
            unique_request_header(headers, "x-erpx-context-assignment-version")?
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "POS_CONTEXT_REQUIRED",
                        "Use the current assignment version.",
                    )
                })?
                .parse()
                .map_err(|_| {
                    BusinessError::invalid(
                        "POS_CONTEXT_REQUIRED",
                        "Use the current assignment version.",
                    )
                })?;
        selection.mutation = true;
        selection.expected = Some(ExpectedWorkSelection {
            revision,
            assignment_id: AssignmentId::new(assignment)?,
            assignment_version,
        });
        Ok((proof, selection))
    }
}

impl<C: Clock + Send + Sync + 'static> PosImagesHttpBackend for PosImagesBackend<C> {
    fn company_id(&self) -> &str {
        self.service.company().as_str()
    }

    fn upload<'a>(
        &'a self,
        request: PosImagesUploadRequest<'a>,
    ) -> PosImagesHttpFuture<'a, Value> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            self.service
                .upload_image(UploadArgs {
                    host: request.host,
                    proof,
                    selection,
                    holding_slug: request.holding_slug.to_owned(),
                    facts: request.facts.clone(),
                    content_length: request.content_length.map(str::to_owned),
                    body: request.body.to_vec(),
                })
                .await
                .map_err(business)
        })
    }

    fn serve<'a>(
        &'a self,
        request: PosImagesServeRequest<'a>,
    ) -> PosImagesHttpFuture<'a, ServedPosImage> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let slug = request.holding_slug.to_owned();
            self.service
                .serve_image(
                    request.host,
                    proof,
                    move || Ok(selection),
                    slug,
                    request.image_id.to_owned(),
                    request.original,
                )
                .await
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_snapshot_keeps_explicit_limit() {
        let company = CompanyId::new("co-1").unwrap();
        let zero = policy_snapshot(&company, Some(0)).unwrap();
        assert_eq!(zero.limit(company.as_str()), Some(0));
        let open = policy_snapshot(&company, None).unwrap();
        assert_eq!(open.limit(company.as_str()), None);
        assert!(!open.is_empty());
        assert_eq!(
            policy_snapshot(&company, Some(-1)).unwrap_err().code,
            "STORAGE_POLICY_SNAPSHOT_INVALID"
        );
    }

    fn webp(kind: &[u8; 4], size: u32, body: &[u8]) -> Vec<u8> {
        let mut bytes = b"RIFF\x00\x00\x00\x00WEBP".to_vec();
        bytes.extend_from_slice(kind);
        bytes.extend_from_slice(&size.to_le_bytes());
        bytes.extend_from_slice(body);
        bytes
    }

    #[test]
    fn truncated_webp_chunks_are_format_errors() {
        for bytes in [
            webp(b"VP8X", 10, &[]),
            webp(b"VP8X", 10, &[0, 0, 0, 1]),
            webp(b"VP8L", 5, &[0x2f]),
            webp(b"VP8L", 5, &[0x2f, 0, 0]),
            webp(b"VP8 ", 10, &[0, 0, 0]),
            webp(b"VP8 ", 10, &[0, 0, 0, 0x9d, 0x01, 0x2a, 1]),
        ] {
            assert_eq!(
                image_metadata(&bytes).unwrap_err().code,
                "POS_IMAGE_FORMAT"
            );
        }
    }

    #[test]
    fn valid_webp_chunks_keep_dimensions() {
        let vp8x = image_metadata(&webp(b"VP8X", 10, &[0, 0, 0, 0, 2, 0, 0, 1, 0, 0])).unwrap();
        assert_eq!((vp8x.width, vp8x.height), (Some(3), Some(2)));
        let v = 4u32 | (3 << 14);
        let mut body = vec![0x2f];
        body.extend_from_slice(&v.to_le_bytes());
        let vp8l = image_metadata(&webp(b"VP8L", 5, &body)).unwrap();
        assert_eq!((vp8l.width, vp8l.height), (Some(5), Some(4)));
        let vp8 =
            image_metadata(&webp(b"VP8 ", 10, &[0, 0, 0, 0x9d, 0x01, 0x2a, 7, 0, 9, 0])).unwrap();
        assert_eq!((vp8.width, vp8.height), (Some(7), Some(9)));
    }
}
