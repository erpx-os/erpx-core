//! Self-contained L16 media/assistant composition slice.
//!
//! It mounts the three native media-publication commands and the exact
//! assistant GET. The owner routers own the bytes, headers, authority and SQL:
//! this module only binds each registered Holding's exact Host/slug/origin and
//! its writer pool, following the existing Files service/authority pattern, and
//! reuses the already-assembled `AssistantViewHttpTarget` backends for the GET.
//! No Files service, no duplicate SQL and no TypeScript fallback is added.
//!
//! Lead integration lines:
//! `lib.rs`: `#[cfg(feature = "private-field-api")] pub mod media_r3;`
//! `native_lane_mounts.rs`: `router = crate::media_r3::mount(router, config, pools)?;`
//! `assistant.rs`: `crate::assistant::mount` registers its already-assembled
//! `AssistantViewHttpTarget` vector via
//! `crate::media_r3::register_assistant_targets(targets)?` (full Holding
//! coverage only) before this `mount` runs; partial coverage leaves the
//! assistant GET in `assistant::mount`. Until a backend is registered the
//! assistant GET stays unmounted here; the media commands and profile-media
//! slices mount independently (see `mount`). Backends are reused by `Arc`,
//! never rebuilt here.
//!
//! The media-publications GET/POST root is mounted by `mount_publications`
//! below (real actor enrichment and real ports for every publishable
//! family; see its doc). Gaps deliberately not mounted: assistant POST,
//! assistant/intake and calendar GET/POST (no owner port for the
//! provider/quota/turn writes or the calendar aggregate/command).

use crate::private_development_api::DevelopmentApiConfiguration;
use axum::Router;
use erpx_agent_server::public::{
    assistant_view::AssistantViewHttpTarget,
    native_r3_assistant_get::assistant_get_router_for_holdings,
};
use erpx_files_server::public::native_media_publications::{
    MediaPublicationsTarget, MinioPublicationFileStore, PgPublicationStore, PublicationEnvironment,
    PublicationFileStore, PublicationManagePort, PublicationStore, media_publications_router_bundle,
};
use erpx_files_server::public::native_r3_media_commands::{
    CommandTarget, media_commands_router_for_holdings,
};
use erpx_files_server::public::native_r3_public_content::{
    PublicContentTarget, public_content_router_per_target,
};
use erpx_files_server::public::native_r3_profile_media::{
    HeaderProfileMediaAuthority, MinioProfileMediaFileStore, PgProfileMediaRowStore,
    ProfileMediaFileStore, ProfileMediaRowStore, ProfileMediaTarget,
};
use erpx_files_server::public::native_r3_profile_media_writes::profile_media_writes_router_per_target;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::HoldingId;
use std::{
    collections::BTreeSet,
    sync::{Arc, OnceLock, RwLock},
};

const MEDIA_ERROR: &str = "PRIVATE_API_MEDIA_R3_COMMANDS_INVALID";
const ASSISTANT_ERROR: &str = "PRIVATE_API_MEDIA_R3_ASSISTANT_GET_INVALID";
const TARGET_INVALID: &str = "PRIVATE_API_MEDIA_R3_TARGET_INVALID";
const BACKEND_MISMATCH: &str = "PRIVATE_API_MEDIA_R3_ASSISTANT_BACKEND_MISMATCH";

/// The exact transport facts of one registered Holding, shared by both owner
/// routers. `origin` is always derived from the registered Host, never inferred
/// from a request header.
#[derive(Clone, Debug, Eq, PartialEq)]
struct HoldingSpec {
    host: String,
    slug: String,
}

/// A cloneable view of the composition's already-assembled backend target. The
/// backend is reused by `Arc`; no assistant-view port or SQL is rebuilt here.
#[derive(Clone)]
struct AssistantSpec {
    host: String,
    holding_slug: String,
    holding_id: String,
    origin: String,
    backend: Arc<dyn erpx_agent_server::public::assistant_view::AssistantViewHttpBackend>,
}

impl From<AssistantViewHttpTarget> for AssistantSpec {
    fn from(target: AssistantViewHttpTarget) -> Self {
        Self {
            host: target.host,
            holding_slug: target.holding_slug,
            holding_id: target.holding_id,
            origin: target.origin,
            backend: target.backend,
        }
    }
}

impl From<AssistantSpec> for AssistantViewHttpTarget {
    fn from(spec: AssistantSpec) -> Self {
        Self {
            host: spec.host,
            holding_slug: spec.holding_slug,
            holding_id: spec.holding_id,
            origin: spec.origin,
            backend: spec.backend,
        }
    }
}

static ASSISTANT_BACKENDS: OnceLock<RwLock<Vec<AssistantSpec>>> = OnceLock::new();

/// Called by the already-assembled private API with the exact same
/// `AssistantViewHttpTarget`s used by `assistant_view_router_for_holdings`.
/// Registration is transport-only validation; the owner router repeats it on
/// every request. A later registration replaces the previous one, so a stale
/// backend can never outlive the composition that supplied it.
pub fn register_assistant_targets(
    targets: impl IntoIterator<Item = AssistantViewHttpTarget>,
) -> Result<(), &'static str> {
    let specs: Vec<AssistantSpec> = targets.into_iter().map(Into::into).collect();
    validate_assistant_specs(&specs)?;
    let mut registered = ASSISTANT_BACKENDS
        .get_or_init(|| RwLock::new(Vec::new()))
        .write()
        .unwrap_or_else(|error| error.into_inner());
    *registered = specs;
    Ok(())
}

fn registered_assistant_specs() -> Vec<AssistantSpec> {
    ASSISTANT_BACKENDS
        .get()
        .and_then(|registered| registered.read().ok())
        .map(|registered| registered.clone())
        .unwrap_or_default()
}

fn holdings(config: &DevelopmentApiConfiguration) -> Vec<HoldingSpec> {
    config
        .holdings
        .iter()
        .map(|holding| HoldingSpec {
            host: holding.host.clone(),
            slug: holding.registration.slug.clone(),
        })
        .collect()
}

/// Transport-only validation, repeated by both owner routers on every request.
fn validate_holdings(specs: &[HoldingSpec]) -> Result<(), &'static str> {
    let mut seen = BTreeSet::new();
    for spec in specs {
        if spec.host.is_empty()
            || spec.slug.is_empty()
            || !seen.insert((spec.host.clone(), spec.slug.clone()))
        {
            return Err(TARGET_INVALID);
        }
    }
    if seen.is_empty() {
        return Err(TARGET_INVALID);
    }
    Ok(())
}

/// Object-storage environment segment for per-Holding MinIO stores.
/// The Rust development profile is named "development", but the TS
/// gateway prefixes objects `environments/local/...` (runtime env.ts
/// deploymentEnvironment defaults to "local"), so map like
/// `attachment_storage_environment` in private_development_api does;
/// otherwise Rust stores HEAD a prefix TS never writes.
fn storage_environment(config: &DevelopmentApiConfiguration) -> String {
    if config.environment() == "development" {
        std::env::var("ERPX_ENVIRONMENT").unwrap_or_else(|_| "local".to_owned())
    } else {
        config.environment().to_owned()
    }
}

fn command_targets(specs: &[HoldingSpec]) -> Vec<CommandTarget> {
    specs
        .iter()
        .map(|spec| CommandTarget {
            host: spec.host.clone(),
            holding_slug: spec.slug.clone(),
            origin: format!("https://{}", spec.host),
        })
        .collect()
}

fn validate_assistant_specs(specs: &[AssistantSpec]) -> Result<(), &'static str> {
    let mut seen = BTreeSet::new();
    for spec in specs {
        if spec.host.is_empty()
            || spec.holding_slug.is_empty()
            || spec.holding_id.is_empty()
            || spec.origin != format!("https://{}", spec.host)
            || !seen.insert((spec.host.clone(), spec.holding_slug.clone()))
        {
            return Err(BACKEND_MISMATCH);
        }
    }
    if seen.is_empty() {
        return Err(BACKEND_MISMATCH);
    }
    Ok(())
}

/// The registered backends must cover exactly the configured Holding targets;
/// a missing or unregistered pair fails closed rather than reading another
/// Holding's assistant state.
fn assistant_targets_match(
    specs: &[AssistantSpec],
    expected: &[HoldingSpec],
) -> Result<(), &'static str> {
    if specs.len() != expected.len()
        || specs.iter().any(|spec| {
            !expected
                .iter()
                .any(|holding| holding.host == spec.host && holding.slug == spec.holding_slug)
        })
        || expected.iter().any(|holding| {
            !specs
                .iter()
                .any(|spec| spec.host == holding.host && spec.holding_slug == holding.slug)
        })
    {
        return Err(BACKEND_MISMATCH);
    }
    Ok(())
}

/// Merge the native media commands, profile-media read and assistant GET into
/// the private API. `pools[0]` is the Control pool; `pools[i + 1]` is the
/// registered Holding pool used by the owner command store. A mismatched
/// assistant backend fails the whole mount closed. An absent assistant backend
/// (partial Holding coverage registers nothing) mounts the media
/// commands and profile-media slices without the assistant GET, mirroring
/// `mount_publications`; no anonymous GET is ever exposed, because the
/// assistant route simply stays absent.
pub fn mount(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    if pools.len() != config.holdings.len() + 1 {
        return Err("PRIVATE_API_MEDIA_R3_POOL_MISMATCH");
    }
    let specs = holdings(config);
    validate_holdings(&specs)?;
    let commands = media_commands_router_for_holdings(
        command_targets(&specs)
            .into_iter()
            .zip(pools[1..].iter().cloned())
            .collect(),
    )
    .map_err(|_| MEDIA_ERROR)?;

    // Profile-media byte read: mount per Holding only when every Holding's
    // MinIO store constructs from env; otherwise leave unmounted so boot
    // never fails on this slice (TS route keeps serving until its rewire).
    let storage_env = storage_environment(config);
    let mut profile_targets = Vec::new();
    let mut profile_media_ready = true;
    for (index, spec) in specs.iter().enumerate() {
        let holding = &config.holdings[index];
        let Ok(holding_id) = HoldingId::new(holding.registration.holding_id.clone()) else {
            profile_media_ready = false;
            break;
        };
        let Ok(files) = MinioProfileMediaFileStore::from_env(&storage_env, &holding_id)
        else {
            profile_media_ready = false;
            break;
        };
        let files: Arc<dyn ProfileMediaFileStore> = Arc::new(files);
        let rows: Arc<dyn ProfileMediaRowStore> =
            Arc::new(PgProfileMediaRowStore::new(pools[index + 1].clone()));
        profile_targets.push((
            ProfileMediaTarget {
                host: spec.host.clone(),
                holding_slug: spec.slug.clone(),
            },
            rows,
            files,
        ));
    }
    // Single registration for every Holding slug: merging per-Holding
    // routers with the same {holding_slug} path panics in Axum.
    let profile_media = if profile_media_ready {
        erpx_files_server::public::native_r3_profile_media::router_per_target(
            profile_targets.clone(),
            Arc::new(HeaderProfileMediaAuthority),
        )
        .unwrap_or_default()
    } else {
        Router::new()
    };

    // Profile-media writes (N491 prep): same all-Holdings MinIO gate and the
    // same per-Holding targets as the byte read above. The owner module
    // `native_r3_profile_media_writes` does not exist yet at this base; this
    // merge compiles only once that handler lands. Never pin the gateway
    // (patch 001) before this router is mounted.
    let profile_media_writes = if profile_media_ready {
        profile_media_writes_router_per_target(
            profile_targets,
            Arc::new(HeaderProfileMediaAuthority),
        )
        .unwrap_or_default()
    } else {
        Router::new()
    };

    let registered = registered_assistant_specs();
    if registered.is_empty() {
        // No assistant backend is registered yet. That must not discard the
        // media-command and profile-media routers built above: returning an
        // error here made the caller soft-skip the whole mount, so
        // profile-media answered plain Axum 404 while the independent
        // `mount_publications` slice served its JSON errors.
        return Ok(router.merge(commands).merge(profile_media).merge(profile_media_writes));
    }
    assistant_targets_match(&registered, &specs)?;
    let assistant =
        assistant_get_router_for_holdings(registered.into_iter().map(Into::into).collect())
            .map_err(|_| ASSISTANT_ERROR)?;
    Ok(router.merge(commands).merge(assistant).merge(profile_media).merge(profile_media_writes))
}

/// Native media-publications GET/POST root, one router per Holding.
/// Deliberately independent of `mount`: that entry also owns the assistant
/// GET and fails closed until assistant backends are registered.
///
/// Per-Holding construction (OC326 wiring, OC304 §6 shape) mirrors the
/// profile-media block in `mount`: environment
/// `Arc::new(|k| std::env::var(k).ok())` cloned per Holding,
/// `PublicationActorEnrichment` + `StaffAttachmentDispatcherPorts` from
/// `attachment_dispatcher_ports`, `permission_ids()` from
/// `media_publication_manage`, a per-Holding
/// `MinioPublicationFileStore::from_env` (never the shared
/// `_for_holdings` store), then `media_publications_router`.
///
/// Enabled (OC326 gate removed after B-lite): enrichment is a real
/// identity/organization read, and every `publication: true` target
/// family (brand, product incl. the POS product-image pre-claim,
/// marketing campaign/asset, ecommerce listing, PMS) has a real port
/// in the aggregate. The 44 remaining stub families are all
/// non-publishable and unreachable from the publish probe: it rejects
/// non-publication targets before dispatch, and each dispatcher
/// section gates on its target kind before touching its port.
/// Fail-closed is otherwise preserved: any per-Holding MinIO,
/// holding-id or router construction failure leaves the whole slice
/// unmounted (boot never fails on it, TS keeps serving), mirroring
/// profile-media in `mount`. POST create probes publish authorization
/// inside `create_publication` on the source target, after the source
/// read and policy gates and before the mismatch check.
pub fn mount_publications(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    if pools.len() != config.holdings.len() + 1 {
        return Err("PRIVATE_API_MEDIA_PUBLICATIONS_POOL_MISMATCH");
    }
    let specs = holdings(config);
    validate_holdings(&specs)?;
    let environment: PublicationEnvironment = Arc::new(|k: &str| std::env::var(k).ok());
    let storage_env = storage_environment(config);
    let mut bundles = Vec::new();
    let mut ready = true;
    for (index, spec) in specs.iter().enumerate() {
        let holding = &config.holdings[index];
        let holding_id = holding.registration.holding_id.as_str().to_owned();
        let Ok(parsed_holding_id) = HoldingId::new(holding_id.clone()) else {
            ready = false;
            break;
        };
        let Ok(files) =
            MinioPublicationFileStore::from_env(&storage_env, &parsed_holding_id)
        else {
            ready = false;
            break;
        };
        let files: Arc<dyn PublicationFileStore> = Arc::new(files);
        let manage: Arc<dyn PublicationManagePort> = Arc::new(
            crate::media_publication_manage::DispatcherPublicationManagePort::new(
                pools[index + 1].clone(),
                holding_id,
                crate::attachment_dispatcher_ports::PublicationActorEnrichment,
                crate::attachment_dispatcher_ports::StaffAttachmentDispatcherPorts::new(),
                crate::media_publication_manage::permission_ids().clone(),
                environment.clone(),
            ),
        );
        let store: Arc<dyn PublicationStore> =
            Arc::new(PgPublicationStore::new(pools[index + 1].clone()));
        bundles.push((
            MediaPublicationsTarget {
                host: spec.host.clone(),
                holding_slug: spec.slug.clone(),
                origin: format!("https://{}", spec.host),
            },
            store,
            files,
            manage,
            environment.clone(),
        ));
    }
    // Single registration for every Holding slug (see profile-media above).
    let publications = if ready {
        media_publications_router_bundle(bundles).unwrap_or_default()
    } else {
        Router::new()
    };
    Ok(router.merge(publications))
}

/// Native public publication content
/// (`GET /api/public/holdings/{holding_slug}/media-publications/{id}/content`),
/// one router for every registered Holding (N491 prep).
///
/// Mirrors `mount_publications`: per-Holding `MinioPublicationFileStore`
/// plus that Holding's pool, and any per-Holding MinIO/holding-id failure
/// leaves the whole slice unmounted (boot continues, TS keeps serving).
/// The owner module `native_r3_public_content` does not exist yet at this
/// base; this compiles only once that handler lands. Never pin the gateway
/// (patch 003) before this mount: the public URL is on the critical path of
/// every published brand/product/campaign image, and a pin without a
/// handler turns live image URLs into Rust 404s.
pub fn mount_public_content(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    if pools.len() != config.holdings.len() + 1 {
        return Err("PRIVATE_API_MEDIA_PUBLIC_CONTENT_POOL_MISMATCH");
    }
    let specs = holdings(config);
    validate_holdings(&specs)?;
    let storage_env = storage_environment(config);
    let mut targets = Vec::new();
    let mut ready = true;
    for (index, spec) in specs.iter().enumerate() {
        let holding = &config.holdings[index];
        let Ok(parsed_holding_id) =
            HoldingId::new(holding.registration.holding_id.clone())
        else {
            ready = false;
            break;
        };
        let Ok(files) =
            MinioPublicationFileStore::from_env(&storage_env, &parsed_holding_id)
        else {
            ready = false;
            break;
        };
        let files: Arc<dyn PublicationFileStore> = Arc::new(files);
        targets.push((
            PublicContentTarget {
                host: spec.host.clone(),
                holding_slug: spec.slug.clone(),
            },
            pools[index + 1].clone(),
            files.clone(),
        ));
        // Booking-host alias (idx232): the booking app serves /book/{slug}
        // on booking-dev-erpx.jesadakorn.com and BookingGallery embeds
        // relative content URLs, so the same (pool, files) must answer for
        // that exact Host too. Mirrors the PDA registration of
        // holding.host + booking-dev host per Holding for the public
        // booking API (private_development_api.rs pms_public_booking_targets).
        targets.push((
            PublicContentTarget {
                host: "booking-dev-erpx.jesadakorn.com".to_owned(),
                holding_slug: spec.slug.clone(),
            },
            pools[index + 1].clone(),
            files.clone(),
        ));
        // Forms-host alias (idx232 sibling): the forms app serves
        // /forms/{slug}/{formId} on forms-dev-erpx.jesadakorn.com and the
        // approved-media <Image> embeds a relative content URL, so the
        // same (pool, files) must answer for that exact Host too.
        // Distinct (host, slug) keys: the router duplicate guard is
        // unaffected (exact-pair duplicates only).
        targets.push((
            PublicContentTarget {
                host: "forms-dev-erpx.jesadakorn.com".to_owned(),
                holding_slug: spec.slug.clone(),
            },
            pools[index + 1].clone(),
            files,
        ));
    }
    // Single registration for every Holding slug (see profile-media above).
    let content = if ready {
        public_content_router_per_target(targets).unwrap_or_default()
    } else {
        Router::new()
    };
    Ok(router.merge(content))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_agent_server::public::assistant_view::{
        AssistantViewHttpBackend, AssistantViewHttpFuture, AssistantViewHttpRequest,
    };
    use erpx_platform_runtime_server::public::http_support::{
        Body, Request, Response, StatusCode, body::to_bytes, header,
    };
    use tower::ServiceExt;

    fn spec(host: &str, slug: &str) -> HoldingSpec {
        HoldingSpec {
            host: host.to_owned(),
            slug: slug.to_owned(),
        }
    }

    fn assistant_spec(host: &str, slug: &str, id: &str) -> AssistantSpec {
        AssistantSpec {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
            holding_id: id.to_owned(),
            origin: format!("https://{host}"),
            backend: Arc::new(Noop),
        }
    }

    #[derive(Clone, Copy)]
    struct Noop;

    impl AssistantViewHttpBackend for Noop {
        fn view<'a>(
            &'a self,
            request: AssistantViewHttpRequest<'a>,
        ) -> AssistantViewHttpFuture<'a> {
            assert_eq!(request.holding_slug, "acme");
            assert_eq!(request.holding_id, "holding-1");
            Box::pin(async { Ok(serde_json::json!({"title":"Today"})) })
        }
    }

    #[test]
    fn command_targets_are_exact_and_distinct() {
        let specs = [
            spec("acme.jesadakorn.com", "acme"),
            spec("northstar.jesadakorn.com", "northstar"),
        ];
        assert_eq!(validate_holdings(&specs), Ok(()));
        let targets = command_targets(&specs);
        assert_eq!(targets.len(), 2);
        for (target, host, slug) in [
            (&targets[0], "acme.jesadakorn.com", "acme"),
            (&targets[1], "northstar.jesadakorn.com", "northstar"),
        ] {
            assert_eq!(target.host, host);
            assert_eq!(target.holding_slug, slug);
            assert_eq!(target.origin, format!("https://{host}"));
        }
        for invalid in [
            vec![],
            vec![spec("acme.jesadakorn.com", "acme"); 2],
            vec![spec("", "acme")],
            vec![spec("acme.jesadakorn.com", "")],
        ] {
            assert_eq!(validate_holdings(&invalid), Err(TARGET_INVALID));
        }
    }

    fn target() -> AssistantViewHttpTarget {
        assistant_spec("acme.jesadakorn.com", "acme", "holding-1").into()
    }

    #[test]
    fn assistant_registration_is_exact_and_distinct() {
        assert_eq!(register_assistant_targets([target()]), Ok(()));
        for invalid in [
            vec![],
            vec![target(), target()],
            vec![AssistantViewHttpTarget {
                origin: "https://evil.test".into(),
                ..target()
            }],
        ] {
            assert!(register_assistant_targets(invalid).is_err());
        }
    }

    #[test]
    fn registered_backends_must_match_configured_holdings() {
        let expected = [
            spec("acme.jesadakorn.com", "acme"),
            spec("northstar.jesadakorn.com", "northstar"),
        ];
        assert_eq!(
            assistant_targets_match(
                &[
                    assistant_spec("acme.jesadakorn.com", "acme", "holding-1"),
                    assistant_spec("northstar.jesadakorn.com", "northstar", "holding-2"),
                ],
                &expected,
            ),
            Ok(())
        );
        for invalid in [
            vec![assistant_spec("acme.jesadakorn.com", "acme", "holding-1")],
            vec![
                assistant_spec("acme.jesadakorn.com", "acme", "holding-1"),
                assistant_spec("evil.test", "northstar", "holding-2"),
            ],
            vec![
                assistant_spec("acme.jesadakorn.com", "acme", "holding-1"),
                assistant_spec("acme.jesadakorn.com", "acme", "holding-1"),
            ],
        ] {
            assert_eq!(
                assistant_targets_match(&invalid, &expected),
                Err(BACKEND_MISMATCH)
            );
        }
    }

    async fn get(path: &str, host: &str) -> Response {
        let router = assistant_get_router_for_holdings(vec![
            assistant_spec("acme.jesadakorn.com", "acme", "holding-1").into(),
        ])
        .unwrap();
        router
            .oneshot(
                Request::builder()
                    .uri(path)
                    .header("host", host)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn registered_backend_preserves_the_exact_get() {
        let response = get(
            "/api/v1/holdings/acme/assistant?path=%2Fwork",
            "acme.jesadakorn.com",
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let body = to_bytes(response.into_body(), 8192).await.unwrap();
        assert_eq!(&body[..], br#"{"data":{"title":"Today"}}"#);
    }

    #[tokio::test]
    async fn unregistered_host_fails_closed() {
        let response = get("/api/v1/holdings/acme/assistant?path=%2Fwork", "evil.test").await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
