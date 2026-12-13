//! Native staff presentation read (retire.work_projection.next-read-family-1).
//!
//! Owner-local presenter for the payload the four workplace staff/project
//! screens took from the TS `staffPresentationQueries`/`staffPage` glue:
//! verified work actor, workspace base, staff settings, project list and
//! active-staff record, plus the `projectPickerStrict` derivation. No SQL
//! lives here: settings (`staffSettings`), projects (`listProjects` /
//! `optionalProjectOptions`) and staff (`activeStaff`) are executed by the
//! Operations/Projects/Identity owners and are supplied by composition
//! through [`StaffPresentationReader`]; verified work authority (the
//! `requireWorkContext` equivalent) is supplied through
//! [`StaffPresentationAuthority`]. This module never mints authority, never
//! opens a Holding transaction and never falls back to TypeScript.
//!
//! The TS glue also captured the Holding `write` handle behind ten query
//! closures. Those closures are not wire data and stay with the lead
//! presenter rewire: each delegates to an owner port that already executes
//! natively, and presenters pass the returned actor explicitly. The wire
//! adds only `projectPickerStrict`, which the retired closure used to pick
//! `{strictProduct:true}` for `projectPurchases`.

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

// ---------------------------------------------------------------------------
// domain
// ---------------------------------------------------------------------------

/// Public workspace scope of the verified actor, mirroring `publicScope`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StaffWorkspaceScope {
    Platform,
    Holding {
        holding_slug: String,
    },
    Branch {
        holding_slug: String,
        branch_slug: String,
    },
    Department {
        holding_slug: String,
        branch_slug: Option<String>,
        department_slug: String,
    },
}

fn encode_segment(segment: &str) -> String {
    // Matches `encodeURIComponent` pass-through for slug characters.
    let mut encoded = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => encoded.push(byte as char),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// `workspaceBase(publicScope(actor))` for the scope kinds a work actor can
/// carry. `Err(())` is the fail-closed case: an empty required slug.
pub fn workspace_base(scope: &StaffWorkspaceScope) -> Result<String, ()> {
    fn segment(value: &str) -> Result<String, ()> {
        if value.is_empty() {
            Err(())
        } else {
            Ok(encode_segment(value))
        }
    }
    match scope {
        StaffWorkspaceScope::Platform => Ok("/platform".to_owned()),
        StaffWorkspaceScope::Holding { holding_slug } => {
            Ok(format!("/holdings/{}", segment(holding_slug)?))
        }
        StaffWorkspaceScope::Branch {
            holding_slug,
            branch_slug,
        } => Ok(format!(
            "/holdings/{}/branches/{}",
            segment(holding_slug)?,
            segment(branch_slug)?
        )),
        StaffWorkspaceScope::Department {
            holding_slug,
            branch_slug,
            department_slug,
        } => {
            let branch = match branch_slug {
                Some(branch_slug) if !branch_slug.is_empty() => {
                    format!("/branches/{}", segment(branch_slug)?)
                }
                _ => String::new(),
            };
            Ok(format!(
                "/holdings/{}{}/departments/{}",
                segment(holding_slug)?,
                branch,
                segment(department_slug)?
            ))
        }
    }
}

/// Project read selection. Mirrors the TS strict-pick: optional project
/// options are used only when the caller asked for
/// `projectOptions:'optional'`, and the picker is strict only when that
/// request lands on an `apps` product host. Composition derives the apps
/// fact from `productHostForHost(host)`; this module never reads env.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StaffProjectSelection {
    pub use_optional: bool,
    pub strict_product: bool,
}

pub fn project_selection(
    optional_requested: bool,
    apps_product_host: bool,
) -> StaffProjectSelection {
    StaffProjectSelection {
        use_optional: optional_requested,
        strict_product: optional_requested && apps_product_host,
    }
}

/// Exact presenter wire shape (camelCase), minus the TS-internal `write`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StaffPresentationWire {
    pub actor: Value,
    pub base: String,
    pub options: Value,
    pub projects: Value,
    pub staff: Option<Value>,
    pub project_picker_strict: bool,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "WORK_STAFF_PRESENTATION_INVALID",
        "Review the staff presentation request.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_WORK_UNAVAILABLE",
        "The native Work service is unavailable.",
    )
}

// ---------------------------------------------------------------------------
// application (no SQL, no authority minting)
// ---------------------------------------------------------------------------

pub type StaffPresentationFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Verified actor context supplied by composition. `actor` is the exact
/// work-context wire returned to presenters; `company_id`/`user_id` are the
/// scope the owner reads run under (TS: `actor.companyId`/`actor.userId`).
#[derive(Clone, Debug, PartialEq)]
pub struct StaffActorContext {
    pub actor: Value,
    pub scope: StaffWorkspaceScope,
    pub company_id: String,
    pub user_id: String,
}

/// Composition-supplied work authority (`requireWorkContext` equivalent).
/// Resolves the session for one Holding slug; never widened here.
pub trait StaffPresentationAuthority: Send + Sync {
    fn actor<'a>(
        &'a self,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> StaffPresentationFuture<'a, StaffActorContext>;
}

/// Owner read port. Each method runs on the Holding connection composition
/// binds; no read executes in this module.
pub trait StaffPresentationReader: Send + Sync {
    /// `staffSettings(write, actor)`.
    fn settings<'a>(&'a self, actor: &'a StaffActorContext) -> StaffPresentationFuture<'a, Value>;
    /// `optionalProjectOptions(write, actor, {strictProduct})` when
    /// `selection.use_optional`, else `listProjects(write, actor)`.
    fn projects<'a>(
        &'a self,
        actor: &'a StaffActorContext,
        selection: StaffProjectSelection,
    ) -> StaffPresentationFuture<'a, Value>;
    /// `activeStaff(write, actor.companyId, actor.userId)`. `Ok(None)` is
    /// the expected absence the TS service mapped from `ApiError` to a
    /// null `staff`; any other failure is `Err` and propagates.
    fn staff<'a>(
        &'a self,
        actor: &'a StaffActorContext,
    ) -> StaffPresentationFuture<'a, Option<Value>>;
}

pub struct StaffPresentationRequest<'a> {
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub optional_requested: bool,
    pub apps_product_host: bool,
}

/// Compose one staff presentation payload. Mirrors `createStaffPageService`:
/// actor first, then settings, projects and staff under that actor. The TS
/// service started the three reads concurrently with `Promise.all`; reads
/// are side-effect free, so sequential awaits keep the same results and
/// failure propagation (first failing read in settings/projects/staff
/// order). Expected staff absence stays `staff: null`.
pub async fn staff_presentation<
    A: StaffPresentationAuthority + ?Sized,
    R: StaffPresentationReader + ?Sized,
>(
    authority: &A,
    reader: &R,
    request: StaffPresentationRequest<'_>,
) -> Result<StaffPresentationWire, BusinessError> {
    let actor = authority
        .actor(request.holding_slug, request.headers)
        .await?;
    if actor.actor.as_object().is_none() || actor.company_id.is_empty() || actor.user_id.is_empty()
    {
        return Err(unavailable());
    }
    let base = workspace_base(&actor.scope).map_err(|()| unavailable())?;
    let selection = project_selection(request.optional_requested, request.apps_product_host);
    let options = reader.settings(&actor).await?;
    let projects = reader.projects(&actor, selection).await?;
    let staff = reader.staff(&actor).await?;
    Ok(StaffPresentationWire {
        actor: actor.actor,
        base,
        options,
        projects,
        staff,
        project_picker_strict: selection.strict_product,
    })
}

// ---------------------------------------------------------------------------
// http ingress
// ---------------------------------------------------------------------------

pub const STAFF_PRESENTATION_ROUTE: &str =
    "/api/v1/holdings/{holding_slug}/work/staff-presentation";

#[derive(Clone)]
pub struct StaffPresentationTarget {
    pub host: String,
    pub holding_slug: String,
    /// `productHostForHost(host)` key derived by composition, if any.
    /// Only `"apps"` changes the presenter output.
    pub product_host: Option<String>,
    pub authority: Arc<dyn StaffPresentationAuthority>,
    pub reader: Arc<dyn StaffPresentationReader>,
}

struct AppState {
    targets: BTreeMap<(String, String), StaffPresentationTarget>,
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn unique_header(
    headers: &HeaderMap,
    name: header::HeaderName,
) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values
        .next()
        .map(|value| value.to_str().map(str::to_owned))
        .transpose()
        .map_err(|_| invalid())?;
    if values.next().is_some() {
        return Err(invalid());
    }
    Ok(first)
}

/// Parse the only admitted query: at most one `projectOptions=optional`.
/// Unknown keys, repeated keys and other values fail closed, unlike the TS
/// in-process options object which cannot arrive over the wire.
fn optional_requested(query: Option<&str>) -> Result<bool, BusinessError> {
    let Some(query) = query else {
        return Ok(false);
    };
    let mut optional = false;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').ok_or_else(invalid)?;
        if key != "projectOptions" || value != "optional" || optional {
            return Err(invalid());
        }
        optional = true;
    }
    Ok(optional)
}

async fn read(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async {
        let host = unique_header(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = state
            .targets
            .get(&(host, slug.clone()))
            .ok_or_else(missing)?;
        let wire = staff_presentation(
            target.authority.as_ref(),
            target.reader.as_ref(),
            StaffPresentationRequest {
                holding_slug: slug.as_str(),
                headers: &headers,
                optional_requested: optional_requested(query.as_deref())?,
                apps_product_host: target.product_host.as_deref() == Some("apps"),
            },
        )
        .await?;
        Ok(serde_json::json!({"data": serde_json::to_value(wire).map_err(|_| unavailable())?}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

/// Build the native router over composition-supplied ports. One exact
/// `(host, holding_slug)` target each; `product_host` is the composition
/// derivation of `productHostForHost`. No Origin check: this GET is an
/// authenticated SSR read, following the quick-access GET router.
pub fn staff_presentation_router(
    targets: Vec<StaffPresentationTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || target.product_host.as_deref().is_some_and(str::is_empty)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(invalid());
        }
    }
    if configured.is_empty() {
        return Err(invalid());
    }
    Ok(Router::new()
        .route(STAFF_PRESENTATION_ROUTE, get(read))
        .with_state(Arc::new(AppState {
            targets: configured,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Authority {
        context: Option<StaffActorContext>,
    }

    impl StaffPresentationAuthority for Authority {
        fn actor<'a>(
            &'a self,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> StaffPresentationFuture<'a, StaffActorContext> {
            let context = self.context.clone().unwrap_or_else(|| StaffActorContext {
                actor: serde_json::json!({"userId":"user-1","companyId":"company-1"}),
                scope: StaffWorkspaceScope::Branch {
                    holding_slug: "acme".into(),
                    branch_slug: "main".into(),
                },
                company_id: "company-1".into(),
                user_id: "user-1".into(),
            });
            Box::pin(async move { Ok(context) })
        }
    }

    struct Reader {
        staff: Option<Value>,
        fail_staff: bool,
        seen: Arc<Mutex<Vec<(bool, bool)>>>,
    }

    impl StaffPresentationReader for Reader {
        fn settings<'a>(
            &'a self,
            _actor: &'a StaffActorContext,
        ) -> StaffPresentationFuture<'a, Value> {
            Box::pin(async move { Ok(serde_json::json!({"canManage":true})) })
        }

        fn projects<'a>(
            &'a self,
            _actor: &'a StaffActorContext,
            selection: StaffProjectSelection,
        ) -> StaffPresentationFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push((selection.use_optional, selection.strict_product));
            Box::pin(async move { Ok(serde_json::json!([{"id":"p1"}])) })
        }

        fn staff<'a>(
            &'a self,
            _actor: &'a StaffActorContext,
        ) -> StaffPresentationFuture<'a, Option<Value>> {
            if self.fail_staff {
                Box::pin(async move { Err(unavailable()) })
            } else {
                let staff = self.staff.clone();
                Box::pin(async move { Ok(staff) })
            }
        }
    }

    fn reader(staff: Option<Value>) -> (Reader, Arc<Mutex<Vec<(bool, bool)>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        (
            Reader {
                staff,
                fail_staff: false,
                seen: seen.clone(),
            },
            seen,
        )
    }

    #[test]
    fn selection_pins_the_optional_and_apps_strict_pick() {
        assert_eq!(
            project_selection(true, true),
            StaffProjectSelection {
                use_optional: true,
                strict_product: true
            }
        );
        assert_eq!(
            project_selection(true, false),
            StaffProjectSelection {
                use_optional: true,
                strict_product: false
            }
        );
        assert_eq!(
            project_selection(false, true),
            StaffProjectSelection {
                use_optional: false,
                strict_product: false
            }
        );
        assert_eq!(
            project_selection(false, false),
            StaffProjectSelection {
                use_optional: false,
                strict_product: false
            }
        );
    }

    #[test]
    fn workspace_base_pins_the_public_scope_paths() {
        assert_eq!(
            workspace_base(&StaffWorkspaceScope::Platform).unwrap(),
            "/platform"
        );
        assert_eq!(
            workspace_base(&StaffWorkspaceScope::Holding {
                holding_slug: "acme".into()
            })
            .unwrap(),
            "/holdings/acme"
        );
        assert_eq!(
            workspace_base(&StaffWorkspaceScope::Branch {
                holding_slug: "acme".into(),
                branch_slug: "main office".into()
            })
            .unwrap(),
            "/holdings/acme/branches/main%20office"
        );
        assert_eq!(
            workspace_base(&StaffWorkspaceScope::Department {
                holding_slug: "acme".into(),
                branch_slug: Some("main".into()),
                department_slug: "eng".into()
            })
            .unwrap(),
            "/holdings/acme/branches/main/departments/eng"
        );
        assert_eq!(
            workspace_base(&StaffWorkspaceScope::Department {
                holding_slug: "acme".into(),
                branch_slug: None,
                department_slug: "eng".into()
            })
            .unwrap(),
            "/holdings/acme/departments/eng"
        );
        assert!(
            workspace_base(&StaffWorkspaceScope::Holding {
                holding_slug: String::new()
            })
            .is_err()
        );
    }

    #[tokio::test]
    async fn presenter_composes_actor_base_options_projects_and_staff() {
        let (reader, seen) = reader(Some(serde_json::json!({"id":"staff-1"})));
        let headers = HeaderMap::new();
        let wire = staff_presentation(
            &Authority { context: None },
            &reader,
            StaffPresentationRequest {
                holding_slug: "acme",
                headers: &headers,
                optional_requested: true,
                apps_product_host: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(seen.lock().unwrap().as_slice(), &[(true, true)]);
        assert_eq!(
            serde_json::to_value(&wire).unwrap(),
            serde_json::json!({
                "actor": {"userId":"user-1","companyId":"company-1"},
                "base": "/holdings/acme/branches/main",
                "options": {"canManage":true},
                "projects": [{"id":"p1"}],
                "staff": {"id":"staff-1"},
                "projectPickerStrict": true,
            })
        );
    }

    #[tokio::test]
    async fn presenter_keeps_expected_staff_absence_as_null() {
        let (reader, seen) = reader(None);
        let headers = HeaderMap::new();
        let wire = staff_presentation(
            &Authority { context: None },
            &reader,
            StaffPresentationRequest {
                holding_slug: "acme",
                headers: &headers,
                optional_requested: false,
                apps_product_host: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(seen.lock().unwrap().as_slice(), &[(false, false)]);
        assert_eq!(wire.staff, None);
        assert!(!wire.project_picker_strict);
    }

    #[tokio::test]
    async fn presenter_propagates_unexpected_staff_failure() {
        let (mut failing, _seen) = reader(None);
        failing.fail_staff = true;
        let headers = HeaderMap::new();
        let error = staff_presentation(
            &Authority { context: None },
            &failing,
            StaffPresentationRequest {
                holding_slug: "acme",
                headers: &headers,
                optional_requested: false,
                apps_product_host: false,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "NATIVE_WORK_UNAVAILABLE");
    }

    #[tokio::test]
    async fn presenter_fails_closed_on_unscoped_actor() {
        let (reader, _seen) = reader(None);
        let headers = HeaderMap::new();
        let authority = Authority {
            context: Some(StaffActorContext {
                actor: serde_json::json!({"userId":"user-1"}),
                scope: StaffWorkspaceScope::Holding {
                    holding_slug: "acme".into(),
                },
                company_id: String::new(),
                user_id: "user-1".into(),
            }),
        };
        let error = staff_presentation(
            &authority,
            &reader,
            StaffPresentationRequest {
                holding_slug: "acme",
                headers: &headers,
                optional_requested: false,
                apps_product_host: false,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "NATIVE_WORK_UNAVAILABLE");
    }

    fn target() -> StaffPresentationTarget {
        let (reader, _seen) = reader(Some(serde_json::json!({"id":"staff-1"})));
        StaffPresentationTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            product_host: Some("apps".into()),
            authority: Arc::new(Authority { context: None }),
            reader: Arc::new(reader),
        }
    }

    #[test]
    fn router_configuration_requires_distinct_exact_holdings() {
        assert!(staff_presentation_router(vec![target()]).is_ok());
        assert!(staff_presentation_router(vec![]).is_err());
        assert!(staff_presentation_router(vec![target(), target()]).is_err());
        let bad_slug = StaffPresentationTarget {
            holding_slug: "Acme".into(),
            ..target()
        };
        assert!(staff_presentation_router(vec![bad_slug]).is_err());
    }

    #[test]
    fn query_guard_admits_only_single_optional_project_options() {
        assert_eq!(optional_requested(None).unwrap(), false);
        assert_eq!(
            optional_requested(Some("projectOptions=optional")).unwrap(),
            true
        );
        assert!(optional_requested(Some("projectOptions=full")).is_err());
        assert!(optional_requested(Some("other=optional")).is_err());
        assert!(
            optional_requested(Some("projectOptions=optional&projectOptions=optional")).is_err()
        );
        assert!(optional_requested(Some("projectOptions")).is_err());
    }

    async fn exchange(
        addr: std::net::SocketAddr,
        request: String,
    ) -> (u16, String, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let headers = text.split("\r\n\r\n").next().unwrap_or("").to_lowercase();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            headers,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    #[tokio::test]
    async fn router_serves_the_exact_envelope_and_fails_closed() {
        let router = staff_presentation_router(vec![target()]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let get = |path: &str, host: &str| {
            format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
        };

        let ok = exchange(
            addr,
            get(
                "/api/v1/holdings/acme/work/staff-presentation?projectOptions=optional",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(ok.0, 200);
        assert!(ok.1.contains("cache-control: private, no-store"));
        assert_eq!(ok.2["data"]["base"], "/holdings/acme/branches/main");
        assert_eq!(ok.2["data"]["projectPickerStrict"], true);
        assert_eq!(ok.2["data"]["staff"]["id"], "staff-1");

        let listed = exchange(
            addr,
            get(
                "/api/v1/holdings/acme/work/staff-presentation",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(listed.0, 200);
        assert_eq!(listed.2["data"]["projectPickerStrict"], false);

        let bad_query = exchange(
            addr,
            get(
                "/api/v1/holdings/acme/work/staff-presentation?projectOptions=full",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(bad_query.0, 422);

        let unknown_holding = exchange(
            addr,
            get(
                "/api/v1/holdings/other/work/staff-presentation",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(unknown_holding.0, 404);
        server.abort();
    }
}
