//! Native POS product-image save/upload/serve application, mirroring TS
//! `createPosImages` (application/pos-images.ts:131-189) step for step.
//!
//! All file-byte, attachment-set, scanning and preview effects sit behind
//! [`PosImageStorePort`], defined here in the POS crate. Composition binds
//! the real files backend later; the default trait bodies and
//! [`UnavailablePosImageStore`] fail closed with `POS_IMAGE_STORE_UNAVAILABLE`
//! so an unbound mount can never store or serve bytes. Purchase-boundary and
//! session/actor minting fences stay composition/backend duties exactly as
//! in the other POS routers; the `pos.configure` / `pos.read` permission
//! checks are owner application facts and are enforced here.
use crate::application::commands::PosFuture;
use crate::domain::commands::{PosAcknowledgement, PosActor, PosResult};
use crate::domain::images::{
    MAX_IMAGE_BYTES, MAX_SAFE_INTEGER, PosImageMime, UploadFacts, checksum_mismatch, image_format,
    image_id_for, image_input, image_missing, js_number_header, matches_signature, sha256_hex,
    store_unavailable, upload_size, valid_command_key, version_changed,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};

/// One uploaded file reservation inside a product-image attachment set:
/// TS `createAttachmentSet(...):image-set` then
/// `reserveAttachmentFile(...):image-file` then `completeAttachmentUpload`
/// then `scanAttachmentNow` (pos-images.ts:156-164).
#[derive(Clone, Debug)]
pub struct StoreUploadRequest<'a> {
    pub set_key: String,
    pub file_key: String,
    pub image_id: &'a str,
    pub product_id: &'a str,
    pub product_version: i64,
    pub filename: String,
    pub media_type: &'a str,
    pub bytes: &'a [u8],
}

/// Facts read back from the scanned attachment source (TS
/// `readAttachments1`, pos-images.ts:165-168).
#[derive(Clone, Debug, Default)]
pub struct StoredImageFacts {
    pub source_id: String,
    pub attachment_link_id: String,
    pub attachment_set_id: String,
    pub object_key: Option<String>,
    pub preview_object_key: Option<String>,
    pub preview_checksum_sha256: Option<String>,
    pub scan_state: String,
}

/// TS `writePosProductImages1` insert row (pos-images.ts:168,
/// owner_writes kind `images_writeposproductimages1_60`).
#[derive(Clone, Debug)]
pub struct ProductImageRow {
    pub image_id: String,
    pub product_id: String,
    pub object_key: Option<String>,
    pub thumbnail_key: String,
    pub sha256: String,
    pub width: i64,
    pub height: i64,
    pub mime: String,
    pub source: String,
    pub metadata_json: String,
    pub created_by: String,
    pub created_at: i64,
    pub attachment_source_id: String,
    pub attachment_link_id: String,
    pub attachment_set_id: String,
    pub thumbnail_checksum_sha256: Option<String>,
}

/// TS `imageMetadata` via sharp in the TS adapter (pos-images.ts:150-152).
#[derive(Clone, Copy, Debug, Default)]
pub struct ImageMetadata {
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub pages: Option<i64>,
}

/// TS `requirePosImageSource` row (pos-image-source.ts:4-19) as consumed by
/// the serve path (pos-images.ts:180-188).
#[derive(Clone, Debug)]
pub struct ImageSourceFacts {
    pub product_id: String,
    pub object_key: String,
    pub thumbnail_key: String,
    pub mime_type: String,
    pub sha256: String,
    pub thumbnail_checksum_sha256: String,
    pub attachment_source_id: String,
    pub attachment_link_id: String,
    pub attachment_set_id: String,
}

#[derive(Clone, Debug)]
pub struct ServedPosImage {
    pub bytes: Vec<u8>,
    pub media_type: String,
    pub size: usize,
}

/// File/attachment store port for POS product images. Composition supplies
/// one implementation per request unit (files set/reserve/complete/scan/
/// preview, commerce product version, POS catalog reads and the
/// `catalog.image` bind). Every default fails closed.
pub trait PosImageStorePort: Send {
    fn catalog_version<'a>(
        &'a mut self,
        company: &'a CompanyId,
        product_id: &'a str,
    ) -> PosFuture<'a, Option<i64>> {
        let _ = (company, product_id);
        Box::pin(async { Err(store_unavailable()) })
    }
    fn catalog_in_branch<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch_id: &'a str,
        product_id: &'a str,
    ) -> PosFuture<'a, bool> {
        let _ = (company, branch_id, product_id);
        Box::pin(async { Err(store_unavailable()) })
    }
    /// Existing `attachment_source_id` for this image id under the same
    /// company/product (TS `readPosProductImages1`, pos-images.ts:144-146).
    fn prior_image_source_id<'a>(
        &'a mut self,
        company: &'a CompanyId,
        product_id: &'a str,
        image_id: &'a str,
    ) -> PosFuture<'a, Option<String>> {
        let _ = (company, product_id, image_id);
        Box::pin(async { Err(store_unavailable()) })
    }
    /// TS `authorizePosProductImageTarget(actor, productId, 'write')`
    /// (pos-images.ts:149), files attachment policy.
    fn authorize_image_write<'a>(
        &'a mut self,
        actor: &'a PosActor,
        product_id: &'a str,
    ) -> PosFuture<'a, ()> {
        let _ = (actor, product_id);
        Box::pin(async { Err(store_unavailable()) })
    }
    fn image_metadata<'a>(&'a mut self, bytes: &'a [u8]) -> PosFuture<'a, ImageMetadata> {
        let _ = bytes;
        Box::pin(async { Err(store_unavailable()) })
    }
    /// Current commerce product version, or `None` when the product does not
    /// exist in this company (TS `readCommerceProducts1`, pos-images.ts:153-155).
    fn product_version<'a>(
        &'a mut self,
        company: &'a CompanyId,
        product_id: &'a str,
    ) -> PosFuture<'a, Option<i64>> {
        let _ = (company, product_id);
        Box::pin(async { Err(store_unavailable()) })
    }
    fn store_uploaded_image<'a>(
        &'a mut self,
        actor: &'a PosActor,
        request: &'a StoreUploadRequest<'a>,
    ) -> PosFuture<'a, StoredImageFacts> {
        let _ = (actor, request);
        Box::pin(async { Err(store_unavailable()) })
    }
    fn write_product_image<'a>(
        &'a mut self,
        actor: &'a PosActor,
        row: &'a ProductImageRow,
    ) -> PosFuture<'a, ()> {
        let _ = (actor, row);
        Box::pin(async { Err(store_unavailable()) })
    }
    /// TS final `posCommand(actor, 'catalog.image', ...)` bind
    /// (pos-images.ts:146,169). Composition runs the native command inside
    /// the same owner unit; the HTTP upload must not answer before it binds.
    fn bind_catalog_image<'a>(
        &'a mut self,
        actor: &'a PosActor,
        product_id: &'a str,
        image_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> PosFuture<'a, ()> {
        let _ = (actor, product_id, image_id, expected_version, key);
        Box::pin(async { Err(store_unavailable()) })
    }
    /// TS `requirePosImageSource(actor, imageId)` read mode
    /// (pos-images.ts:180): bound File Source rows only.
    fn require_image_source<'a>(
        &'a mut self,
        actor: &'a PosActor,
        image_id: &'a str,
    ) -> PosFuture<'a, ImageSourceFacts> {
        let _ = (actor, image_id);
        Box::pin(async { Err(store_unavailable()) })
    }
    /// TS `file(key)` byte read (pos-images.ts:181-183).
    fn read_file<'a>(&'a mut self, object_key: &'a str) -> PosFuture<'a, Option<Vec<u8>>> {
        let _ = object_key;
        Box::pin(async { Err(store_unavailable()) })
    }
    /// TS attachment access event write (pos-images.ts:187).
    fn record_access<'a>(
        &'a mut self,
        actor: &'a PosActor,
        source: &'a ImageSourceFacts,
        original: bool,
    ) -> PosFuture<'a, ()> {
        let _ = (actor, source, original);
        Box::pin(async { Err(store_unavailable()) })
    }
}

/// Fail-closed store used until composition binds the files backend.
pub struct UnavailablePosImageStore;

impl PosImageStorePort for UnavailablePosImageStore {}

fn catalog_image_result(product_id: &str, image_id: &str) -> PosResult {
    PosResult::new(product_id.to_owned(), None).acknowledged(PosAcknowledgement::CatalogImage {
        image_id: image_id.to_owned(),
    })
}

/// TS `savePosProductImage` (pos-images.ts:131-170). `source` is the TS
/// `'generated' | 'upload'` row source; the HTTP upload path passes
/// `'upload'`. `expected_version` is `None` for a missing/non-integer
/// `x-pos-catalog-version` header (JS NaN), rejected like TS.
#[allow(clippy::too_many_arguments)]
pub async fn save_pos_product_image<S: PosImageStorePort>(
    store: &mut S,
    actor: &PosActor,
    now: TimestampMillis,
    product_id: &str,
    bytes: &[u8],
    mime: &str,
    source: &str,
    key: &str,
    expected_version: Option<i64>,
    metadata_json: &str,
) -> Result<PosResult, BusinessError> {
    actor.require_configure(now)?;
    let expected_version = match expected_version {
        Some(version) if valid_command_key(key) && (1..=MAX_SAFE_INTEGER).contains(&version) => {
            version
        }
        _ => return Err(image_input()),
    };
    let mime = PosImageMime::parse(mime)
        .filter(|mime| matches_signature(*mime, bytes) && bytes.len() <= MAX_IMAGE_BYTES)
        .ok_or_else(|| image_format("Use a PNG, JPEG or WebP image up to 10 MB"))?;
    let catalog_version = store
        .catalog_version(&actor.company_id, product_id)
        .await?
        .ok_or_else(|| {
            BusinessError::invalid("POS_PRODUCT_INVALID", "Save the product catalog first")
        })?;
    // TS pos-images.ts:141: `actor.departmentId || actor.branchId && !member`.
    // require_configure already rejects a department actor, so the branch
    // membership read is the reachable arm.
    let outside_branch = match &actor.branch_id {
        None => false,
        Some(branch_id) => {
            !store
                .catalog_in_branch(&actor.company_id, branch_id.as_str(), product_id)
                .await?
        }
    };
    if outside_branch {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "POS_PRODUCT_INVALID",
            "Catalog is outside this Branch",
        ));
    }
    let digest = sha256_hex(bytes);
    let image_id = image_id_for(actor.company_id.as_str(), product_id, &digest);
    let prior = store
        .prior_image_source_id(&actor.company_id, product_id, &image_id)
        .await?;
    if prior.as_deref().is_some_and(|value| !value.is_empty()) {
        store
            .bind_catalog_image(actor, product_id, &image_id, expected_version, key)
            .await?;
        return Ok(catalog_image_result(product_id, &image_id));
    }
    if catalog_version != expected_version {
        return Err(version_changed());
    }
    store.authorize_image_write(actor, product_id).await?;
    let info = store.image_metadata(bytes).await?;
    if !info.width.is_positive() || !info.height.is_positive() || info.pages.is_some_and(|p| p > 1)
    {
        return Err(image_format("Use a single static image"));
    }
    let product_version = store
        .product_version(&actor.company_id, product_id)
        .await?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "POS_PRODUCT_INVALID",
                "Product not found",
            )
        })?;
    let stored = store
        .store_uploaded_image(
            actor,
            &StoreUploadRequest {
                set_key: format!("{key}:image-set"),
                file_key: format!("{key}:image-file"),
                image_id: &image_id,
                product_id,
                product_version,
                filename: format!("{image_id}.{}", mime.extension()),
                media_type: mime.as_str(),
                bytes,
            },
        )
        .await?;
    if stored.scan_state != "available" {
        let code = if stored.scan_state == "malware_rejected" {
            "POS_IMAGE_REJECTED"
        } else {
            "POS_IMAGE_SCAN_PENDING"
        };
        return Err(BusinessError::new(
            FailureKind::Conflict,
            code,
            "The image must pass file scanning before it can be used",
        ));
    }
    let preview_object_key = stored
        .preview_object_key
        .as_deref()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Conflict,
                "POS_IMAGE_PREVIEW_UNAVAILABLE",
                "A safe image preview could not be generated",
            )
        })?;
    store
        .write_product_image(
            actor,
            &ProductImageRow {
                image_id: image_id.clone(),
                product_id: product_id.to_owned(),
                object_key: stored.object_key.clone(),
                thumbnail_key: preview_object_key.to_owned(),
                sha256: digest,
                width: info.width.unwrap_or_default(),
                height: info.height.unwrap_or_default(),
                mime: mime.as_str().to_owned(),
                source: source.to_owned(),
                metadata_json: metadata_json.to_owned(),
                created_by: actor.user_id.as_str().to_owned(),
                created_at: now.get(),
                attachment_source_id: stored.source_id.clone(),
                attachment_link_id: stored.attachment_link_id.clone(),
                attachment_set_id: stored.attachment_set_id.clone(),
                thumbnail_checksum_sha256: stored.preview_checksum_sha256.clone(),
            },
        )
        .await?;
    store
        .bind_catalog_image(actor, product_id, &image_id, expected_version, key)
        .await?;
    Ok(catalog_image_result(product_id, &image_id))
}

/// TS `uploadPosProductImage` (pos-images.ts:171-176) over the bounded body
/// reader (files application/attachments/upload.ts:5-31): the declared
/// Content-Length is the expected byte count, so a collected body longer
/// than the reservation fails as an exceed, shorter as a mismatch.
pub async fn upload_pos_product_image<S: PosImageStorePort>(
    store: &mut S,
    actor: &PosActor,
    now: TimestampMillis,
    facts: &UploadFacts,
    declared_content_length: Option<&str>,
    body: &[u8],
) -> Result<PosResult, BusinessError> {
    actor.require_configure(now)?;
    let expected = js_number_header(declared_content_length)
        .filter(|value| (1..=MAX_IMAGE_BYTES as i64).contains(value));
    let Some(expected) = expected else {
        return Err(upload_size(
            "Content-Length must exactly match the bounded file reservation.",
        ));
    };
    let expected = expected as usize;
    if body.len() > expected {
        return Err(upload_size(
            "The uploaded bytes exceed the file reservation.",
        ));
    }
    if body.len() != expected {
        return Err(upload_size(
            "The uploaded bytes do not match Content-Length.",
        ));
    }
    save_pos_product_image(
        store,
        actor,
        now,
        &facts.product_id,
        body,
        &facts.content_type,
        "upload",
        &facts.key,
        facts.catalog_version,
        "{}",
    )
    .await
}

/// TS `posProductImage` (pos-images.ts:177-189). The TS adapter wraps this
/// in the leased read transaction (`withPosProductImageRead`); that unit is
/// the composition store's transaction, not repeated here.
pub async fn pos_product_image<S: PosImageStorePort>(
    store: &mut S,
    actor: &PosActor,
    now: TimestampMillis,
    image_id: &str,
    original: bool,
) -> Result<ServedPosImage, BusinessError> {
    actor.require_read(now)?;
    let row = store.require_image_source(actor, image_id).await?;
    let object_key = if original {
        &row.object_key
    } else {
        &row.thumbnail_key
    };
    let bytes = store
        .read_file(object_key)
        .await?
        .ok_or_else(image_missing)?;
    let expected = if original {
        &row.sha256
    } else {
        &row.thumbnail_checksum_sha256
    };
    if sha256_hex(&bytes) != *expected {
        return Err(checksum_mismatch());
    }
    store.record_access(actor, &row, original).await?;
    Ok(ServedPosImage {
        size: bytes.len(),
        media_type: if original {
            row.mime_type.clone()
        } else {
            "image/webp".to_owned()
        },
        bytes,
    })
}

trait IsPositive {
    fn is_positive(&self) -> bool;
}

impl IsPositive for Option<i64> {
    fn is_positive(&self) -> bool {
        self.is_some_and(|value| value > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, HoldingId, RecordId, UserId};

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);
    const KEY: &str = "command-key-0001";
    const PNG: [u8; 11] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3];

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::task::{Context, Poll, Waker};
        let mut future = Box::pin(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn make_actor(permissions: &[&str], branch: Option<&str>) -> PosActor {
        PosActor {
            user_id: UserId::new("user-1").unwrap(),
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: branch.map(|value| RecordId::new(value).unwrap()),
            department_id: None,
            assignment_id: AssignmentId::new("assign-1").unwrap(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            modules: vec!["pos".to_owned()],
            expires_at: NOW.get() + 60_000,
        }
    }

    fn configure_actor() -> PosActor {
        make_actor(&["pos.configure", "pos.read"], Some("branch-1"))
    }

    #[derive(Clone)]
    struct FakeStore {
        catalog_version: Option<i64>,
        in_branch: bool,
        prior: Option<String>,
        product_version: Option<i64>,
        metadata: ImageMetadata,
        stored: StoredImageFacts,
        source: Option<ImageSourceFacts>,
        files: Vec<(String, Vec<u8>)>,
        log: Vec<String>,
        bound: Option<(String, String, i64, String)>,
        row: Option<ProductImageRow>,
        access: Vec<bool>,
    }

    impl Default for FakeStore {
        fn default() -> Self {
            Self {
                catalog_version: Some(3),
                in_branch: true,
                prior: None,
                product_version: Some(2),
                metadata: ImageMetadata {
                    width: Some(10),
                    height: Some(20),
                    pages: Some(1),
                },
                stored: StoredImageFacts {
                    source_id: "source-1".to_owned(),
                    attachment_link_id: "link-1".to_owned(),
                    attachment_set_id: "set-1".to_owned(),
                    object_key: Some("objects/original".to_owned()),
                    preview_object_key: Some("objects/preview".to_owned()),
                    preview_checksum_sha256: Some("preview-sum".to_owned()),
                    scan_state: "available".to_owned(),
                },
                source: None,
                files: Vec::new(),
                log: Vec::new(),
                bound: None,
                row: None,
                access: Vec::new(),
            }
        }
    }

    impl PosImageStorePort for FakeStore {
        fn catalog_version<'a>(
            &'a mut self,
            _company: &'a CompanyId,
            _product_id: &'a str,
        ) -> PosFuture<'a, Option<i64>> {
            self.log.push("catalog_version".to_owned());
            let value = self.catalog_version;
            Box::pin(async move { Ok(value) })
        }
        fn catalog_in_branch<'a>(
            &'a mut self,
            _company: &'a CompanyId,
            _branch_id: &'a str,
            _product_id: &'a str,
        ) -> PosFuture<'a, bool> {
            self.log.push("catalog_in_branch".to_owned());
            let value = self.in_branch;
            Box::pin(async move { Ok(value) })
        }
        fn prior_image_source_id<'a>(
            &'a mut self,
            _company: &'a CompanyId,
            _product_id: &'a str,
            _image_id: &'a str,
        ) -> PosFuture<'a, Option<String>> {
            self.log.push("prior".to_owned());
            let value = self.prior.clone();
            Box::pin(async move { Ok(value) })
        }
        fn authorize_image_write<'a>(
            &'a mut self,
            _actor: &'a PosActor,
            _product_id: &'a str,
        ) -> PosFuture<'a, ()> {
            self.log.push("authorize".to_owned());
            Box::pin(async { Ok(()) })
        }
        fn image_metadata<'a>(&'a mut self, _bytes: &'a [u8]) -> PosFuture<'a, ImageMetadata> {
            self.log.push("metadata".to_owned());
            let value = self.metadata;
            Box::pin(async move { Ok(value) })
        }
        fn product_version<'a>(
            &'a mut self,
            _company: &'a CompanyId,
            _product_id: &'a str,
        ) -> PosFuture<'a, Option<i64>> {
            self.log.push("product_version".to_owned());
            let value = self.product_version;
            Box::pin(async move { Ok(value) })
        }
        fn store_uploaded_image<'a>(
            &'a mut self,
            _actor: &'a PosActor,
            request: &'a StoreUploadRequest<'a>,
        ) -> PosFuture<'a, StoredImageFacts> {
            self.log.push(format!(
                "store:{}:{}:{}:{}",
                request.set_key, request.file_key, request.filename, request.product_version
            ));
            let value = self.stored.clone();
            Box::pin(async move { Ok(value) })
        }
        fn write_product_image<'a>(
            &'a mut self,
            _actor: &'a PosActor,
            row: &'a ProductImageRow,
        ) -> PosFuture<'a, ()> {
            self.log.push("write_row".to_owned());
            self.row = Some(row.clone());
            Box::pin(async { Ok(()) })
        }
        fn bind_catalog_image<'a>(
            &'a mut self,
            _actor: &'a PosActor,
            product_id: &'a str,
            image_id: &'a str,
            expected_version: i64,
            key: &'a str,
        ) -> PosFuture<'a, ()> {
            self.log.push("bind".to_owned());
            self.bound = Some((
                product_id.to_owned(),
                image_id.to_owned(),
                expected_version,
                key.to_owned(),
            ));
            Box::pin(async { Ok(()) })
        }
        fn require_image_source<'a>(
            &'a mut self,
            _actor: &'a PosActor,
            _image_id: &'a str,
        ) -> PosFuture<'a, ImageSourceFacts> {
            self.log.push("require_source".to_owned());
            let value = self.source.clone().ok_or_else(store_unavailable);
            Box::pin(async move { value })
        }
        fn read_file<'a>(&'a mut self, object_key: &'a str) -> PosFuture<'a, Option<Vec<u8>>> {
            self.log.push(format!("read_file:{object_key}"));
            let value = self
                .files
                .iter()
                .find(|(key, _)| key == object_key)
                .map(|(_, bytes)| bytes.clone());
            Box::pin(async move { Ok(value) })
        }
        fn record_access<'a>(
            &'a mut self,
            _actor: &'a PosActor,
            _source: &'a ImageSourceFacts,
            original: bool,
        ) -> PosFuture<'a, ()> {
            self.log.push("access".to_owned());
            self.access.push(original);
            Box::pin(async { Ok(()) })
        }
    }

    fn save(store: &mut FakeStore, actor: &PosActor) -> Result<PosResult, BusinessError> {
        block_on(save_pos_product_image(
            store,
            actor,
            NOW,
            "product-1",
            &PNG,
            "image/png",
            "upload",
            KEY,
            Some(3),
            "{}",
        ))
    }

    #[test]
    fn save_happy_path_order_and_wire() {
        let mut store = FakeStore::default();
        let result = save(&mut store, &configure_actor()).unwrap();
        let wire = result.to_wire();
        let image_id = wire["imageId"].as_str().unwrap().to_owned();
        assert_eq!(wire["id"], "product-1");
        assert!(image_id.starts_with("pos-image-"));
        assert_eq!(
            store.log,
            [
                "catalog_version",
                "catalog_in_branch",
                "prior",
                "authorize",
                "metadata",
                "product_version",
                &format!("store:{KEY}:image-set:{KEY}:image-file:{image_id}.png:2"),
                "write_row",
                "bind",
            ]
        );
        let row = store.row.unwrap();
        assert_eq!(row.thumbnail_key, "objects/preview");
        assert_eq!(row.object_key.as_deref(), Some("objects/original"));
        assert_eq!(row.width, 10);
        assert_eq!(row.sha256, sha256_hex(&PNG));
        assert_eq!(
            store.bound,
            Some(("product-1".to_owned(), image_id.clone(), 3, KEY.to_owned()))
        );
        assert!(result.acknowledges(&crate::domain::commands::PosCommand::parse(
            crate::domain::commands::PosOperation::CatalogImage,
            erpx_platform_shared_server::public::CommandKey::new(KEY).unwrap(),
            &serde_json::json!({"productId":"product-1","imageId":image_id,"expectedVersion":3}),
        ).unwrap()));
    }

    #[test]
    fn prior_image_shortcuts_to_bind_before_version_check() {
        let mut store = FakeStore {
            prior: Some("source-existing".to_owned()),
            catalog_version: Some(99),
            ..FakeStore::default()
        };
        let result = save(&mut store, &configure_actor()).unwrap();
        assert_eq!(result.to_wire()["id"], "product-1");
        assert!(store.log.iter().all(|entry| !entry.starts_with("store:")));
        assert_eq!(store.log.last().map(String::as_str), Some("bind"));
        assert!(store.row.is_none());
    }

    #[test]
    fn save_rejections() {
        let actor = configure_actor();
        // Bad key / version -> POS_IMAGE_INPUT.
        let mut store = FakeStore::default();
        let err = block_on(save_pos_product_image(
            &mut store,
            &actor,
            NOW,
            "product-1",
            &PNG,
            "image/png",
            "upload",
            "short",
            Some(3),
            "{}",
        ))
        .unwrap_err();
        assert_eq!(err.code, "POS_IMAGE_INPUT");
        assert_eq!(err.kind, FailureKind::InvalidInput);
        // Bad signature -> POS_IMAGE_FORMAT.
        let mut store = FakeStore::default();
        let err = block_on(save_pos_product_image(
            &mut store,
            &actor,
            NOW,
            "product-1",
            b"not png",
            "image/png",
            "upload",
            KEY,
            Some(3),
            "{}",
        ))
        .unwrap_err();
        assert_eq!(err.code, "POS_IMAGE_FORMAT");
        // Missing catalog -> POS_PRODUCT_INVALID 422.
        let mut store = FakeStore {
            catalog_version: None,
            ..FakeStore::default()
        };
        let err = save(&mut store, &actor).unwrap_err();
        assert_eq!(err.code, "POS_PRODUCT_INVALID");
        assert_eq!(err.kind, FailureKind::InvalidInput);
        // Outside branch -> 404 same code.
        let mut store = FakeStore {
            in_branch: false,
            ..FakeStore::default()
        };
        let err = save(&mut store, &actor).unwrap_err();
        assert_eq!(err.code, "POS_PRODUCT_INVALID");
        assert_eq!(err.kind, FailureKind::NotFound);
        // Version mismatch -> conflict.
        let mut store = FakeStore {
            catalog_version: Some(4),
            ..FakeStore::default()
        };
        let err = save(&mut store, &actor).unwrap_err();
        assert_eq!(err.code, "POS_VERSION_CONFLICT");
        assert_eq!(err.kind, FailureKind::Conflict);
        // Animated metadata -> format.
        let mut store = FakeStore {
            metadata: ImageMetadata {
                width: Some(10),
                height: Some(20),
                pages: Some(2),
            },
            ..FakeStore::default()
        };
        let err = save(&mut store, &actor).unwrap_err();
        assert_eq!(err.code, "POS_IMAGE_FORMAT");
        assert_eq!(err.message, "Use a single static image");
        // Missing commerce product -> 404.
        let mut store = FakeStore {
            product_version: None,
            ..FakeStore::default()
        };
        let err = save(&mut store, &actor).unwrap_err();
        assert_eq!(err.code, "POS_PRODUCT_INVALID");
        assert_eq!(err.kind, FailureKind::NotFound);
        // Scan states.
        for (state, code) in [
            ("scanning", "POS_IMAGE_SCAN_PENDING"),
            ("malware_rejected", "POS_IMAGE_REJECTED"),
        ] {
            let mut store = FakeStore::default();
            store.stored.scan_state = state.to_owned();
            let err = save(&mut store, &actor).unwrap_err();
            assert_eq!(err.code, code);
            assert_eq!(err.kind, FailureKind::Conflict);
        }
        // Missing preview -> conflict.
        let mut store = FakeStore::default();
        store.stored.preview_object_key = None;
        let err = save(&mut store, &actor).unwrap_err();
        assert_eq!(err.code, "POS_IMAGE_PREVIEW_UNAVAILABLE");
        // Permission fence.
        let mut store = FakeStore::default();
        let err = save(&mut store, &make_actor(&["pos.read"], Some("branch-1"))).unwrap_err();
        assert_eq!(err.code, "POS_PERMISSION_REQUIRED");
    }

    #[test]
    fn upload_size_fences() {
        let actor = configure_actor();
        let facts =
            UploadFacts::from_headers(Some("product-1"), Some("image/png"), Some(KEY), Some("3"));
        // Short body -> do-not-match message.
        let mut store = FakeStore::default();
        let err = block_on(upload_pos_product_image(
            &mut store,
            &actor,
            NOW,
            &facts,
            Some("11"),
            &PNG[..5],
        ))
        .unwrap_err();
        assert_eq!(err.code, "UPLOAD_SIZE");
        assert!(err.message.contains("do not match"));
        // Missing Content-Length -> exact-reservation message.
        let mut store = FakeStore::default();
        let err = block_on(upload_pos_product_image(
            &mut store, &actor, NOW, &facts, None, &PNG,
        ))
        .unwrap_err();
        assert!(err.message.contains("exactly match"));
        // Over-long collected body -> exceed message.
        let mut store = FakeStore::default();
        let err = block_on(upload_pos_product_image(
            &mut store,
            &actor,
            NOW,
            &facts,
            Some("5"),
            &PNG,
        ))
        .unwrap_err();
        assert!(err.message.contains("exceed"));
        // Exact length flows into save.
        let mut store = FakeStore::default();
        let result = block_on(upload_pos_product_image(
            &mut store,
            &actor,
            NOW,
            &facts,
            Some("11"),
            &PNG,
        ))
        .unwrap();
        assert_eq!(result.to_wire()["id"], "product-1");
    }

    fn serve_store() -> FakeStore {
        let preview = b"preview-bytes".to_vec();
        FakeStore {
            source: Some(ImageSourceFacts {
                product_id: "product-1".to_owned(),
                object_key: "objects/original".to_owned(),
                thumbnail_key: "objects/preview".to_owned(),
                mime_type: "image/png".to_owned(),
                sha256: sha256_hex(&PNG),
                thumbnail_checksum_sha256: sha256_hex(&preview),
                attachment_source_id: "source-1".to_owned(),
                attachment_link_id: "link-1".to_owned(),
                attachment_set_id: "set-1".to_owned(),
            }),
            files: vec![
                ("objects/original".to_owned(), PNG.to_vec()),
                ("objects/preview".to_owned(), preview),
            ],
            ..FakeStore::default()
        }
    }

    #[test]
    fn serve_preview_and_original() {
        let actor = configure_actor();
        let mut store = serve_store();
        let served = block_on(pos_product_image(
            &mut store,
            &actor,
            NOW,
            "pos-image-x",
            false,
        ))
        .unwrap();
        assert_eq!(served.media_type, "image/webp");
        assert_eq!(served.bytes, b"preview-bytes");
        assert_eq!(served.size, served.bytes.len());
        assert_eq!(store.access, [false]);

        let mut store = serve_store();
        let served = block_on(pos_product_image(
            &mut store,
            &actor,
            NOW,
            "pos-image-x",
            true,
        ))
        .unwrap();
        assert_eq!(served.media_type, "image/png");
        assert_eq!(served.bytes, PNG);
        assert_eq!(store.access, [true]);
    }

    #[test]
    fn serve_rejections() {
        let actor = configure_actor();
        // Checksum mismatch.
        let mut store = serve_store();
        store.files[0].1 = b"tampered".to_vec();
        let err = block_on(pos_product_image(
            &mut store,
            &actor,
            NOW,
            "pos-image-x",
            true,
        ))
        .unwrap_err();
        assert_eq!(err.code, "POS_IMAGE_CHECKSUM_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        // Missing bytes.
        let mut store = serve_store();
        store.files.clear();
        let err = block_on(pos_product_image(
            &mut store,
            &actor,
            NOW,
            "pos-image-x",
            false,
        ))
        .unwrap_err();
        assert_eq!(err.code, "POS_IMAGE_MISSING");
        assert_eq!(err.kind, FailureKind::NotFound);
        // Read permission fence.
        let mut store = serve_store();
        let err = block_on(pos_product_image(
            &mut store,
            &make_actor(&["pos.configure"], Some("branch-1")),
            NOW,
            "pos-image-x",
            false,
        ))
        .unwrap_err();
        assert_eq!(err.code, "POS_PERMISSION_REQUIRED");
    }

    #[test]
    fn unavailable_store_fails_closed() {
        let mut store = UnavailablePosImageStore;
        let err = block_on(save_pos_product_image(
            &mut store,
            &configure_actor(),
            NOW,
            "product-1",
            &PNG,
            "image/png",
            "upload",
            KEY,
            Some(3),
            "{}",
        ))
        .unwrap_err();
        assert_eq!(err.code, "POS_IMAGE_STORE_UNAVAILABLE");
        assert_eq!(err.kind, FailureKind::Unavailable);
    }
}
