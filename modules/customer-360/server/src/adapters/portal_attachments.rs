//! PostgreSQL and file-store adapters for the native customer-portal
//! attachment reads (`application::portal_attachments` ports).
//!
//! The SQL reproduces the retired TypeScript glue exactly: the
//! customer-authority binding-scope read (`customer_access_bindings` +
//! `customer_access_identities` + the Commerce order), the Files portal
//! target/shared-row/preview reads (`attachment_sets`/`attachment_links`/
//! `attachments`/`upload_intents` over the support-ticket shareable sets),
//! and the Collaboration preview access-event insert
//! (`attachment_access_events`, variant `preview`, outcome `allowed`).
//! Emails are lowercased before binding, as the retired callers did.
//!
//! Purchase entitlement (`sales.portal` history) was applied by the retired
//! TS adapters around these reads; it is a composition fact, not SQL in
//! this adapter. Composition must apply that entitlement (or recheck it
//! around the returned rows) before exposing binding, shared-file or
//! preview rows, exactly as `customerPortalPurchaseAllowed(..., 'history')`
//! wrapped the retired reads.
//!
//! Each method is one statement on the Holding pool; the repository opens
//! no transaction of its own. The shared-preview read's source locks and
//! revalidation stay composition responsibilities (see the backend module).
//!
//! Command SQL census: this adapter intentionally carries NO set/link/
//! upload write statements. The six statements above are reads plus the
//! preview access insert only. The missing Files-owned plans awaited by
//! `application::PortalAttachmentCommands` are: sets list + version guard,
//! link status read, `attachment_sets` insert + idempotency receipt,
//! draft attachment/upload-intent/link inserts under a set, link
//! withdrawal update with reason audit, and the reservation read +
//! upload completion writes. Composition binds the Files implementation
//! behind that trait; until then `UnavailablePortalAttachmentCommands`
//! (and an unbound backend port) fail closed with 503.
use crate::application::portal_attachments::{
    PortalAttachmentAccessEvent, PortalAttachmentActor, PortalAttachmentFiles,
    PortalAttachmentRepository, PortalAttachmentTargetKind, PortalAttachmentsFuture,
    PortalBindingScope, PortalPreviewRow, PortalSharedFileRow,
};
use crate::domain::portal_attachments::valid_portal_attachment_id;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgPool, Row};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

fn repository_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_PORTAL_ATTACHMENT_REPOSITORY_UNAVAILABLE",
        "The customer file area is temporarily unavailable.",
    )
}
fn access_invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_PORTAL_ATTACHMENT_ACCESS_INVALID",
        "The customer file access event is invalid.",
    )
}
fn files_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILE_UNAVAILABLE",
        "The shared preview is temporarily unavailable.",
    )
}

const BINDING_SCOPE_SQL: &str = "SELECT b.id,b.company_id,o.branch_id,o.department_id,b.version \
    FROM customer_access_bindings b \
    JOIN commerce_orders o ON o.id=b.order_id AND o.company_id=b.company_id \
      AND o.party_id=b.customer_id \
    JOIN customer_access_identities i ON i.binding_id=b.id AND i.user_id=$1 AND i.email=$2 \
    WHERE b.id=$3 AND b.email=$4 AND b.status='approved' AND b.expires_at>$5 \
      AND o.kind IN ('sales','quote') \
      AND o.state IN ('confirmed','converted','partially_fulfilled','fulfilled')";

const TARGET_SET_SQL: &str = "SELECT s.target_id FROM attachment_sets s \
    WHERE s.id=$1 AND s.target_type='customer_access_binding' \
      AND s.purpose_key='customer_support_evidence'";
const TARGET_LINK_SQL: &str = "SELECT s.target_id FROM attachment_sets s \
    JOIN attachment_links l ON l.set_id=s.id \
    WHERE l.id=$1 AND s.target_type='customer_access_binding' \
      AND s.purpose_key='customer_support_evidence'";
const TARGET_UPLOAD_SQL: &str = "SELECT s.target_id FROM attachment_sets s \
    JOIN upload_intents u ON u.attachment_set_id=s.id \
    WHERE u.id=$1 AND s.target_type='customer_access_binding' \
      AND s.purpose_key='customer_support_evidence'";

fn target_sql(kind: PortalAttachmentTargetKind) -> &'static str {
    match kind {
        PortalAttachmentTargetKind::Set => TARGET_SET_SQL,
        PortalAttachmentTargetKind::Link => TARGET_LINK_SQL,
        PortalAttachmentTargetKind::Upload => TARGET_UPLOAD_SQL,
    }
}

const SHARED_FILE_ROWS_SQL: &str = "SELECT b.company_id,b.id AS binding_id,l.id AS link_id, \
      COALESCE(NULLIF(l.caption,''),'Shared support document') AS label \
    FROM customer_access_bindings b \
    JOIN customer_access_identities i ON i.binding_id=b.id AND i.user_id=$1 AND i.email=$2 \
    JOIN commerce_orders o ON o.id=b.order_id AND o.company_id=b.company_id \
      AND o.party_id=b.customer_id AND o.kind IN ('sales','quote') \
      AND o.state IN ('confirmed','converted','partially_fulfilled','fulfilled') \
    JOIN support_tickets t ON t.order_id=b.order_id AND t.company_id=b.company_id \
      AND t.source_kind='sales_order' \
    JOIN attachment_sets s ON s.company_id=t.company_id \
      AND s.target_type='support_ticket' AND s.target_id=t.id \
      AND s.purpose_key='customer_shareable' AND s.state='bound' \
    JOIN attachment_links l ON l.set_id=s.id AND l.state='bound' \
    JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id \
      AND a.source_state='available' AND a.preview_object_key IS NOT NULL \
    WHERE b.id = ANY($3::text[]) AND b.email=$4 \
      AND b.status='approved' AND b.expires_at>$5 \
    ORDER BY b.id,l.bound_at,l.id";

const PREVIEW_ROW_SQL: &str = "SELECT s.company_id,l.id AS link_id,a.id AS attachment_id, \
      a.preview_object_key,a.preview_media_type \
    FROM attachment_links l \
    JOIN attachment_sets s ON s.id=l.set_id AND s.target_type='support_ticket' \
      AND s.purpose_key='customer_shareable' AND s.state='bound' \
    JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id \
      AND a.source_state='available' AND a.preview_object_key IS NOT NULL \
    JOIN support_tickets t ON t.id=s.target_id AND t.company_id=s.company_id \
      AND t.source_kind='sales_order' \
    JOIN customer_access_bindings b ON b.order_id=t.order_id AND b.company_id=t.company_id \
      AND b.email=$1 AND b.status='approved' AND b.expires_at>$2 \
    JOIN commerce_orders o ON o.id=b.order_id AND o.company_id=b.company_id \
      AND o.party_id=b.customer_id AND o.kind IN ('sales','quote') \
      AND o.state IN ('confirmed','converted','partially_fulfilled','fulfilled') \
    JOIN customer_access_identities i ON i.binding_id=b.id \
      AND i.user_id=$3 AND i.email=$4 \
    WHERE l.id=$5 AND l.state='bound'";

const RECORD_ACCESS_SQL: &str = "INSERT INTO attachment_access_events(\
    id,company_id,attachment_id,link_id,actor_id,variant,outcome,created_at) \
    VALUES($1,$2,$3,$4,$5,'preview','allowed',$6)";

/// The retired callers lowercased the verified email before every bind.
fn lower_email(email: &str) -> String {
    email.to_lowercase()
}

fn valid_actor(actor: &PortalAttachmentActor) -> bool {
    !actor.user_id.is_empty()
        && actor.user_id.chars().count() <= 200
        && !actor.user_id.chars().any(char::is_control)
        && !actor.email.is_empty()
        && actor.email.chars().count() <= 320
        && !actor.email.chars().any(char::is_control)
}

fn valid_object_key(key: &str) -> bool {
    !key.is_empty()
        && key.chars().count() <= 4096
        && !key.chars().any(char::is_control)
        && key.split('/').all(|segment| segment != "..")
}

fn valid_access_event(event: &PortalAttachmentAccessEvent) -> bool {
    valid_portal_attachment_id(&event.id)
        && valid_portal_attachment_id(&event.company_id)
        && valid_portal_attachment_id(&event.attachment_id)
        && valid_portal_attachment_id(&event.link_id)
        && valid_portal_attachment_id(&event.user_id)
        && event.now > 0
}

/// PostgreSQL [`PortalAttachmentRepository`] over one Holding pool.
/// Composition supplies the Holding database pool (the retired `db` /
/// `resources.write` handle); this adapter opens no transaction.
#[derive(Clone)]
pub struct PgPortalAttachmentRepository {
    pool: PgPool,
}

impl PgPortalAttachmentRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Bind the adapter to a platform [`DatabasePool`] for a Holding.
    pub fn from_database_pool(pool: &DatabasePool) -> Self {
        Self::new(pool.raw().clone())
    }
}

impl PortalAttachmentRepository for PgPortalAttachmentRepository {
    fn binding_scope<'a>(
        &'a self,
        actor: &'a PortalAttachmentActor,
        binding_id: &'a str,
        now: i64,
    ) -> PortalAttachmentsFuture<'a, Option<PortalBindingScope>> {
        Box::pin(async move {
            if !valid_actor(actor) || !valid_portal_attachment_id(binding_id) || now <= 0 {
                return Ok(None);
            }
            let email = lower_email(&actor.email);
            let row = sqlx::query(BINDING_SCOPE_SQL)
                .bind(actor.user_id.as_str())
                .bind(&email)
                .bind(binding_id)
                .bind(&email)
                .bind(now)
                .fetch_optional(&self.pool)
                .await
                .map_err(|_| repository_unavailable())?;
            row.map(|row| {
                Ok(PortalBindingScope {
                    id: row.try_get("id").map_err(|_| repository_unavailable())?,
                    company_id: row
                        .try_get("company_id")
                        .map_err(|_| repository_unavailable())?,
                    branch_id: row
                        .try_get("branch_id")
                        .map_err(|_| repository_unavailable())?,
                    department_id: row
                        .try_get("department_id")
                        .map_err(|_| repository_unavailable())?,
                    version: row
                        .try_get("version")
                        .map_err(|_| repository_unavailable())?,
                })
            })
            .transpose()
        })
    }

    fn attachment_target<'a>(
        &'a self,
        kind: PortalAttachmentTargetKind,
        id: &'a str,
    ) -> PortalAttachmentsFuture<'a, Option<String>> {
        Box::pin(async move {
            if !valid_portal_attachment_id(id) {
                return Ok(None);
            }
            sqlx::query_scalar::<_, String>(target_sql(kind))
                .bind(id)
                .fetch_optional(&self.pool)
                .await
                .map_err(|_| repository_unavailable())
        })
    }

    fn shared_file_rows<'a>(
        &'a self,
        actor: &'a PortalAttachmentActor,
        binding_ids: &'a [String],
        now: i64,
    ) -> PortalAttachmentsFuture<'a, Vec<PortalSharedFileRow>> {
        Box::pin(async move {
            if binding_ids.is_empty() {
                // The retired application queries nothing for an empty set;
                // keep the same no-query short-circuit at this layer too.
                return Ok(Vec::new());
            }
            if !valid_actor(actor)
                || now <= 0
                || binding_ids.len() > 1000
                || binding_ids.iter().any(|id| !valid_portal_attachment_id(id))
            {
                return Ok(Vec::new());
            }
            let email = lower_email(&actor.email);
            let ids = binding_ids.to_vec();
            let rows = sqlx::query(SHARED_FILE_ROWS_SQL)
                .bind(actor.user_id.as_str())
                .bind(&email)
                .bind(&ids)
                .bind(&email)
                .bind(now)
                .fetch_all(&self.pool)
                .await
                .map_err(|_| repository_unavailable())?;
            let mut shared = Vec::with_capacity(rows.len());
            for row in &rows {
                shared.push(PortalSharedFileRow {
                    binding_id: row
                        .try_get("binding_id")
                        .map_err(|_| repository_unavailable())?,
                    link_id: row
                        .try_get("link_id")
                        .map_err(|_| repository_unavailable())?,
                    label: row.try_get("label").map_err(|_| repository_unavailable())?,
                });
            }
            Ok(shared)
        })
    }

    fn preview_row<'a>(
        &'a self,
        actor: &'a PortalAttachmentActor,
        link_id: &'a str,
        now: i64,
    ) -> PortalAttachmentsFuture<'a, Option<PortalPreviewRow>> {
        Box::pin(async move {
            if !valid_actor(actor) || !valid_portal_attachment_id(link_id) || now <= 0 {
                return Ok(None);
            }
            let email = lower_email(&actor.email);
            let row = sqlx::query(PREVIEW_ROW_SQL)
                .bind(&email)
                .bind(now)
                .bind(actor.user_id.as_str())
                .bind(&email)
                .bind(link_id)
                .fetch_optional(&self.pool)
                .await
                .map_err(|_| repository_unavailable())?;
            row.map(|row| {
                Ok(PortalPreviewRow {
                    company_id: row
                        .try_get("company_id")
                        .map_err(|_| repository_unavailable())?,
                    link_id: row
                        .try_get("link_id")
                        .map_err(|_| repository_unavailable())?,
                    attachment_id: row
                        .try_get("attachment_id")
                        .map_err(|_| repository_unavailable())?,
                    preview_object_key: row
                        .try_get("preview_object_key")
                        .map_err(|_| repository_unavailable())?,
                    preview_media_type: row
                        .try_get::<Option<String>, _>("preview_media_type")
                        .map_err(|_| repository_unavailable())?
                        .unwrap_or_default(),
                })
            })
            .transpose()
        })
    }

    fn record_access<'a>(
        &'a self,
        event: &'a PortalAttachmentAccessEvent,
    ) -> PortalAttachmentsFuture<'a, ()> {
        Box::pin(async move {
            if !valid_access_event(event) {
                return Err(access_invalid());
            }
            sqlx::query(RECORD_ACCESS_SQL)
                .bind(event.id.as_str())
                .bind(event.company_id.as_str())
                .bind(event.attachment_id.as_str())
                .bind(event.link_id.as_str())
                .bind(event.user_id.as_str())
                .bind(event.now)
                .execute(&self.pool)
                .await
                .map_err(|_| repository_unavailable())?;
            Ok(())
        })
    }
}

/// One Holding object-store read by preview object key. Composition
/// implements this over the platform FileStore (Minio/local) for the
/// Holding; this owner never depends on the Files crate for bytes.
pub trait PortalAttachmentObjectReader: Send + Sync {
    fn read_object<'a>(&'a self, key: &'a str) -> PortalAttachmentsFuture<'a, Option<Vec<u8>>>;
}

impl<R: PortalAttachmentObjectReader + ?Sized> PortalAttachmentObjectReader for Arc<R> {
    fn read_object<'a>(&'a self, key: &'a str) -> PortalAttachmentsFuture<'a, Option<Vec<u8>>> {
        (**self).read_object(key)
    }
}

/// [`PortalAttachmentFiles`] over a composition-supplied object reader.
/// Invalid keys never reach the reader and answer `None`, which the
/// application maps to the retired `FILE_UNAVAILABLE` error.
pub struct ObjectReaderPortalAttachmentFiles<R> {
    reader: R,
}

impl<R> ObjectReaderPortalAttachmentFiles<R> {
    pub fn new(reader: R) -> Self {
        Self { reader }
    }
}

impl<R: PortalAttachmentObjectReader> PortalAttachmentFiles
    for ObjectReaderPortalAttachmentFiles<R>
{
    fn get<'a>(&'a self, key: &'a str) -> PortalAttachmentsFuture<'a, Option<Vec<u8>>> {
        Box::pin(async move {
            if !valid_object_key(key) {
                return Ok(None);
            }
            self.reader.read_object(key).await
        })
    }
}

/// Fail-closed [`PortalAttachmentFiles`] used until composition binds a
/// Holding file store: every read is the retired unavailable error.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailablePortalAttachmentFiles;

impl PortalAttachmentFiles for UnavailablePortalAttachmentFiles {
    fn get<'a>(&'a self, _key: &'a str) -> PortalAttachmentsFuture<'a, Option<Vec<u8>>> {
        Box::pin(async move { Err(files_unavailable()) })
    }
}

/// In-memory [`PortalAttachmentFiles`] for tests and local wiring checks.
/// Bytes are copied in and out; never mount this for a real Holding.
#[derive(Default)]
pub struct InMemoryPortalAttachmentFiles {
    objects: Mutex<HashMap<String, Vec<u8>>>,
}

impl InMemoryPortalAttachmentFiles {
    pub fn new() -> Self {
        Self::default()
    }

    /// Store bytes under a valid key; returns `false` for an invalid key.
    pub fn put(&self, key: &str, bytes: Vec<u8>) -> bool {
        if !valid_object_key(key) {
            return false;
        }
        self.objects.lock().unwrap().insert(key.to_owned(), bytes);
        true
    }

    pub fn len(&self) -> usize {
        self.objects.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl PortalAttachmentFiles for InMemoryPortalAttachmentFiles {
    fn get<'a>(&'a self, key: &'a str) -> PortalAttachmentsFuture<'a, Option<Vec<u8>>> {
        Box::pin(async move {
            if !valid_object_key(key) {
                return Ok(None);
            }
            Ok(self.objects.lock().unwrap().get(key).cloned())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::postgres::PgPoolOptions;

    fn actor() -> PortalAttachmentActor {
        PortalAttachmentActor {
            user_id: "customer".into(),
            email: "Customer@Example.Test".into(),
        }
    }

    fn lazy_repository() -> PgPortalAttachmentRepository {
        // Lazy pool: no connection is opened unless a query actually runs,
        // so the fail-closed short-circuits below never touch a database.
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://127.0.0.1:1/erpx_unused")
            .expect("lazy pool");
        PgPortalAttachmentRepository::new(pool)
    }

    fn access_event() -> PortalAttachmentAccessEvent {
        PortalAttachmentAccessEvent {
            id: "portal-attachment-access-1".into(),
            company_id: "company-1".into(),
            attachment_id: "attachment-1".into(),
            link_id: "link-1".into(),
            user_id: "customer".into(),
            now: 100,
        }
    }

    #[test]
    fn target_sql_pins_the_retired_set_link_and_upload_joins() {
        let set = target_sql(PortalAttachmentTargetKind::Set);
        assert!(set.contains("FROM attachment_sets s"));
        assert!(set.contains("s.target_type='customer_access_binding'"));
        assert!(set.contains("s.purpose_key='customer_support_evidence'"));
        let link = target_sql(PortalAttachmentTargetKind::Link);
        assert!(link.contains("JOIN attachment_links l ON l.set_id=s.id"));
        assert!(link.contains("WHERE l.id=$1"));
        let upload = target_sql(PortalAttachmentTargetKind::Upload);
        assert!(upload.contains("JOIN upload_intents u ON u.attachment_set_id=s.id"));
        assert!(upload.contains("WHERE u.id=$1"));
    }

    #[test]
    fn reads_pin_the_retired_predicates_and_access_insert_shape() {
        for sql in [SHARED_FILE_ROWS_SQL, PREVIEW_ROW_SQL] {
            assert!(sql.contains("b.status='approved'"), "{sql:.60}");
            assert!(sql.contains("o.kind IN ('sales','quote')"), "{sql:.60}");
            assert!(sql.contains("customer_shareable"), "{sql:.60}");
            assert!(sql.contains("l.state='bound'"), "{sql:.60}");
            assert!(sql.contains("a.source_state='available'"), "{sql:.60}");
            assert!(
                sql.contains("a.preview_object_key IS NOT NULL"),
                "{sql:.60}"
            );
        }
        assert!(SHARED_FILE_ROWS_SQL.contains("caption"));
        assert!(PREVIEW_ROW_SQL.contains("preview_object_key"));
        assert!(RECORD_ACCESS_SQL.contains("INSERT INTO attachment_access_events"));
        assert!(RECORD_ACCESS_SQL.contains("'preview','allowed'"));
    }

    #[test]
    fn email_lowercasing_and_key_validation_match_the_retired_guards() {
        assert_eq!(
            lower_email("Customer@Example.Test"),
            "customer@example.test"
        );
        assert!(valid_object_key("previews/link-1.webp"));
        assert!(!valid_object_key(""));
        assert!(!valid_object_key("previews/../secret"));
        assert!(!valid_object_key("bad\0key"));
        assert!(!valid_object_key(&"x".repeat(4097)));
    }

    #[tokio::test]
    async fn invalid_actor_binding_link_and_now_never_query() {
        let repository = lazy_repository();
        let empty = PortalAttachmentActor {
            user_id: String::new(),
            email: "a@example.test".into(),
        };
        assert!(
            repository
                .binding_scope(&empty, "binding-1", 100)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            repository
                .binding_scope(&actor(), "", 100)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            repository
                .binding_scope(&actor(), "binding-1", 0)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            repository
                .attachment_target(PortalAttachmentTargetKind::Set, "")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            repository
                .preview_row(&actor(), "link\n1", 100)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            repository
                .shared_file_rows(&actor(), &[], 100)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            repository
                .shared_file_rows(&empty, &["b-1".to_owned()], 100)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn record_access_rejects_invalid_events_before_any_insert() {
        let repository = lazy_repository();
        for event in [
            PortalAttachmentAccessEvent {
                company_id: String::new(),
                ..access_event()
            },
            PortalAttachmentAccessEvent {
                link_id: String::new(),
                ..access_event()
            },
            PortalAttachmentAccessEvent {
                now: 0,
                ..access_event()
            },
            PortalAttachmentAccessEvent {
                user_id: "bad\nuser".into(),
                ..access_event()
            },
        ] {
            let error = repository.record_access(&event).await.unwrap_err();
            assert_eq!(error.kind, FailureKind::InvalidInput);
            assert_eq!(error.code, "CUSTOMER_PORTAL_ATTACHMENT_ACCESS_INVALID");
        }
    }

    #[tokio::test]
    async fn valid_reads_on_an_unreachable_pool_fail_unavailable() {
        let repository = lazy_repository();
        let error = repository
            .binding_scope(&actor(), "binding-1", 100)
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(
            error.code,
            "CUSTOMER_PORTAL_ATTACHMENT_REPOSITORY_UNAVAILABLE"
        );
    }
}

#[cfg(test)]
mod files_tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    #[derive(Default)]
    struct CountingReader {
        calls: StdMutex<Vec<String>>,
        object: Option<Vec<u8>>,
        error: Option<BusinessError>,
    }

    impl PortalAttachmentObjectReader for CountingReader {
        fn read_object<'a>(&'a self, key: &'a str) -> PortalAttachmentsFuture<'a, Option<Vec<u8>>> {
            Box::pin(async move {
                self.calls.lock().unwrap().push(key.to_owned());
                if let Some(error) = &self.error {
                    return Err(error.clone());
                }
                Ok(self.object.clone())
            })
        }
    }

    #[tokio::test]
    async fn object_reader_adapter_rejects_invalid_keys_without_reading() {
        let reader = CountingReader {
            object: Some(b"bytes".to_vec()),
            ..Default::default()
        };
        let files = ObjectReaderPortalAttachmentFiles::new(reader);
        for key in ["", "a/../b", "bad\0key"] {
            assert!(files.get(key).await.unwrap().is_none(), "{key:?}");
        }
        assert!(files.get("previews/link-1.webp").await.unwrap().is_some());
        assert_eq!(
            files.reader.calls.lock().unwrap().clone(),
            vec!["previews/link-1.webp"]
        );
    }

    #[tokio::test]
    async fn object_reader_adapter_propagates_reader_errors() {
        let reader = CountingReader {
            error: Some(BusinessError::new(
                FailureKind::Unavailable,
                "FILE_UNAVAILABLE",
                "The shared preview is temporarily unavailable.",
            )),
            ..Default::default()
        };
        let files = ObjectReaderPortalAttachmentFiles::new(reader);
        let error = files.get("previews/link-1.webp").await.unwrap_err();
        assert_eq!(error.code, "FILE_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[tokio::test]
    async fn in_memory_files_round_trip_and_reject_invalid_keys() {
        let files = InMemoryPortalAttachmentFiles::new();
        assert!(files.is_empty());
        assert!(!files.put("", b"x".to_vec()));
        assert!(!files.put("../secret", b"x".to_vec()));
        assert!(files.put("previews/link-1.webp", b"preview".to_vec()));
        assert_eq!(files.len(), 1);
        assert_eq!(
            files.get("previews/link-1.webp").await.unwrap(),
            Some(b"preview".to_vec())
        );
        assert!(files.get("previews/missing.webp").await.unwrap().is_none());
        assert!(files.get("").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn unavailable_files_always_fail_closed() {
        let files = UnavailablePortalAttachmentFiles;
        let error = files.get("previews/link-1.webp").await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "FILE_UNAVAILABLE");
    }
}
