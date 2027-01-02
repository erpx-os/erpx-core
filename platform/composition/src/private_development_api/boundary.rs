use super::*;

pub(crate) struct Boundary {
    pub(super) service_package_provider_host: Option<String>,
    pub(super) account_mfa: bool,
    pub(super) policy: Arc<AccountPolicy>,
    pub(super) sso_product_hosts: BTreeSet<String>,
    pub(super) test_profile: bool,
    pub(super) oasis_demo_staging: bool,
    pub(super) holding_browser_selection: bool,
    pub(super) loopback: String,
    pub(super) permits: Arc<Semaphore>,
    pub(super) timeout: Duration,
    pub(super) finance_targets: BTreeSet<(String, String)>,
    pub(super) finance_service_invoice_targets: BTreeSet<(String, String)>,
    pub(super) finance_service_invoice_post_targets: BTreeSet<(String, String)>,
    pub(super) finance_service_receipt_targets: BTreeSet<(String, String)>,
    pub(super) finance_post_targets: BTreeSet<(String, String)>,
    pub(super) finance_create_targets: BTreeSet<(String, String)>,
    pub(super) finance_edit_targets: BTreeSet<(String, String)>,
    pub(super) finance_reversal_targets: BTreeSet<(String, String)>,
    pub(super) pos_targets: BTreeSet<(String, String)>,
    pub(super) operations_targets: BTreeSet<(String, String)>,
    pub(super) platform_targets: BTreeSet<(String, String)>,
    pub(super) holding_targets: BTreeSet<(String, String)>,
    pub(super) crm_targets: BTreeSet<(String, String)>,
    pub(super) crm_command_targets: BTreeSet<(String, String)>,
    pub(super) crm_identity_targets: BTreeSet<(String, String)>,
    pub(super) crm_intake_targets: BTreeSet<(String, String)>,
    pub(super) crm_activity_command_targets: BTreeSet<(String, String)>,
    pub(super) crm_activity_workspace_targets: BTreeSet<(String, String)>,
    pub(super) quality_work_context_targets: BTreeSet<(String, String)>,
    pub(super) marketing_command_targets: BTreeSet<(String, String)>,
    pub(super) brand_targets: BTreeSet<(String, String)>,
    pub(super) branding_targets: BTreeSet<(String, String)>,
    pub(super) bank_targets: BTreeSet<(String, String)>,
    pub(super) generic_payment_targets: BTreeSet<(String, String)>,
    pub(super) due_draft_targets: BTreeSet<(String, String)>,
    pub(super) bank_workspace_targets: BTreeSet<(String, String)>,
    pub(super) service_read_targets: BTreeSet<(String, String)>,
    pub(super) work_role_targets: BTreeSet<(String, String)>,
    pub(super) service_workspace_targets: BTreeSet<(String, String)>,
    pub(super) service_parts_posting_targets: BTreeSet<(String, String)>,
    pub(super) service_parts_prerequisite_targets: BTreeSet<(String, String)>,
    pub(super) service_stock_setup_targets: BTreeSet<(String, String)>,
    pub(super) service_parts_posting_read_targets: BTreeSet<(String, String)>,
    pub(super) service_parts_prerequisite_read_targets: BTreeSet<(String, String)>,
    pub(super) service_stock_read_targets: BTreeSet<(String, String)>,
    pub(super) service_initial_count_targets: BTreeSet<(String, String)>,
    pub(super) field_files_targets: BTreeSet<(String, String)>,
    pub(super) generic_attachment_targets: BTreeSet<(String, String)>,
    pub(super) withdrawal_targets: BTreeSet<(String, String)>,
    pub(super) field_attachment_targets: BTreeSet<(String, String)>,
    pub(super) field_attachment_bind_targets: BTreeSet<(String, String)>,
    pub(super) service_work_targets: BTreeSet<(String, String)>,
    pub(super) service_source_record_targets: BTreeSet<(String, String)>,
    pub(super) service_detail_targets: BTreeSet<(String, String)>,
    pub(super) service_reservation_targets: BTreeSet<(String, String)>,
    pub(super) service_issue_targets: BTreeSet<(String, String)>,
    pub(super) service_request_targets: BTreeSet<(String, String)>,
    pub(super) service_order_create_targets: BTreeSet<(String, String)>,
    pub(super) service_visit_targets: BTreeSet<(String, String)>,
    pub(super) service_billing_targets: BTreeSet<(String, String)>,
    pub(super) service_agreement_review_targets: BTreeSet<(String, String)>,
    pub(super) service_agreement_create_targets: BTreeSet<(String, String)>,
    pub(super) support_ticket_targets: BTreeSet<(String, String)>,
    pub(super) support_incident_targets: BTreeSet<(String, String)>,
    pub(super) support_session_targets: BTreeSet<(String, String)>,
    pub(super) support_sla_targets: BTreeSet<(String, String)>,
    pub(super) support_evidence_targets: BTreeSet<(String, String)>,
    pub(super) support_ticket_portal_targets: BTreeSet<(String, String)>,
    pub(super) workspace_submission_targets: BTreeSet<(String, String)>,
    pub(super) inventory_availability_targets: BTreeSet<(String, String)>,
    pub(super) inventory_stock_targets: BTreeSet<(String, String)>,
    pub(super) stock_count_targets: BTreeSet<(String, String)>,
    pub(super) organization_targets: BTreeSet<(String, String)>,
    pub(super) authority_flow_preview_targets: BTreeSet<(String, String)>,
    pub(super) authority_catch_all_targets: BTreeSet<(String, String)>,
    pub(super) account_bootstrap: bool,
    pub(super) directory_sign_in: bool,
    pub(super) directory_source: bool,
    pub(super) directory_connection: bool,
}
pub(crate) enum BoundaryDenial {
    InvalidAuthority,
    ProxyMetadata,
    NotFound,
}
impl BoundaryDenial {
    fn into_response(self) -> Response {
        match self {
            Self::InvalidAuthority => {
                rejected(StatusCode::BAD_REQUEST, "INVALID_REQUEST_AUTHORITY")
            }
            Self::ProxyMetadata => rejected(StatusCode::FORBIDDEN, "UNTRUSTED_PROXY_METADATA"),
            Self::NotFound => (StatusCode::NOT_FOUND, "Not Found").into_response(),
        }
    }
}

pub(crate) fn validate_request(state: &Boundary, request: &Request) -> Result<(), BoundaryDenial> {
    let mut values = request.headers().get_all(header::HOST).iter();
    let host = values
        .next()
        .and_then(|h| h.to_str().ok())
        .ok_or(BoundaryDenial::InvalidAuthority)?;
    if values.next().is_some()
        || request.uri().authority().is_some()
        || request.uri().scheme().is_some()
        || request.headers().get_all(header::ORIGIN).iter().count() > 1
    {
        return Err(BoundaryDenial::InvalidAuthority);
    }
    if [
        "forwarded",
        "x-forwarded-host",
        "x-forwarded-proto",
        "x-forwarded-port",
        "x-original-host",
    ]
    .iter()
    .any(|h| request.headers().contains_key(*h))
    {
        return Err(BoundaryDenial::ProxyMetadata);
    }
    // System callers (workers, migrations) have no browser WorkContext and
    // cannot set Host from Node fetch. The Company-keyed native command route is
    // therefore reachable on the loopback listener, which is never public.
    let path = request.uri().path();
    if path == erpx_platform_runtime_server::public::readiness::OPERATOR_READINESS_PATH {
        return if host == state.loopback {
            Ok(())
        } else {
            Err(BoundaryDenial::NotFound)
        };
    }
    let finance_expansion = path.starts_with("/api/v1/companies/")
        && path.ends_with("/finance/expansion-close/pending");
    if finance_expansion && host != state.loopback {
        return Err(BoundaryDenial::NotFound);
    }
    let loopback_system_command = host == state.loopback
        && (path.starts_with("/api/v1/companies/")
            && (path.ends_with("/native-command")
                || path.ends_with("/collaboration/native-command")
                || path.ends_with("/workflow/wave3-command")
                || path.ends_with("/customer-authority/wave3-command")
                || path.ends_with("/collaboration/notification-statement")
                || path.ends_with("/collaboration/owner-write")
                || path.ends_with("/technology/position-gpo")
                || finance_expansion
                || path.ends_with("/finance/owner-write")
                || path.contains("/finance/company-money/"))
            || path.starts_with("/api/v1/holdings/")
                && path.ends_with("/collaboration/notification-statement-by-holding")
            || path.starts_with("/api/v1/holdings/")
                && path.ends_with("/legal/wave3-command-by-holding")
            || *request.method() == axum::http::Method::POST
                && path.starts_with("/api/v1/holdings/")
                && path.ends_with("/workflow/wave3-command-by-holding")
            || path.starts_with("/api/v1/holdings/") && path.ends_with("/workflow/wave3-execute")
            || path.starts_with("/api/v1/holdings/") && path.ends_with("/commercial/owner-write")
            || path.starts_with("/api/v1/holdings/")
                && path.ends_with("/commercial/owner-write-plan")
            || path.starts_with("/api/v1/holdings/") && path.ends_with("/commercial/owner-read")
            || path.starts_with("/api/v1/holdings/") && path.ends_with("/manufacturing/read-plan")
            || path.starts_with("/api/v1/holdings/")
                && path.ends_with("/manufacturing/write-plan")
            || path.starts_with("/api/v1/holdings/") && path.ends_with("/marketing/read-plan")
            || path.starts_with("/api/v1/holdings/") && path.ends_with("/assets/read-plan")
            || path.ends_with("/pos/owner-write")
            || path.ends_with("/pms/owner-write")
            || path.ends_with("/organization/owner-write")
            || path.ends_with("/organization/owner-write-plan")
            || path.ends_with("/system/collaboration/owner-write"));
    // Public media content (idx232): booking/forms app hosts embed
    // relative content URLs; their exact Hosts are admitted for this
    // path only. The owner handler still requires an exact
    // registered (host, slug) target before serving bytes.
    let public_content_alias_host = *request.method() == axum::http::Method::GET
        && matches!(
            host,
            "booking-dev-erpx.jesadakorn.com" | "forms-dev-erpx.jesadakorn.com"
        )
        && path.starts_with("/api/public/holdings/")
        && path.contains("/media-publications/")
        && path.ends_with("/content");
    let health_probe_host = *request.method() == axum::http::Method::GET
        && request.uri().path() == "/api/health"
        && matches!(
            host,
            "127.0.0.1:3100" | "localhost:3100" | "[::1]:3100" | "console-dev-erpx.jesadakorn.com"
        );
    if state.policy.audience(host).is_none()
        && !public_content_alias_host
        && !health_probe_host
        && !(host == state.loopback
            && (matches!(request.uri().path(), "/api/health" | "/api/ready")
                || loopback_system_command))
    {
        return Err(BoundaryDenial::NotFound);
    }
    if path == "/api/auth/get-session"
        && !matches!(
            *request.method(),
            axum::http::Method::GET | axum::http::Method::HEAD
        )
    {
        return Err(BoundaryDenial::NotFound);
    }
    let account_mfa = state.account_mfa
        && request.method() == axum::http::Method::POST
        && matches!(
            request.uri().path(),
            "/api/v1/account/iam/mfa/enroll" | "/api/v1/account/iam/mfa/verify"
        );
    let account_join = request.method() == axum::http::Method::POST
        && path == "/api/v1/join"
        && host == state.policy.account_host;
    let account_self_update = request.method() == axum::http::Method::POST
        && path == "/api/auth/update-user"
        && state.policy.audience(host).is_some();
    let account_session_ops = request.method() == axum::http::Method::POST
        && matches!(
            path,
            "/api/auth/revoke-session"
                | "/api/auth/revoke-sessions"
                | "/api/auth/revoke-other-sessions"
                | "/api/auth/verify-password"
        )
        && state.policy.audience(host).is_some();
    let account_work_context = request.method() == axum::http::Method::GET
        && path == "/api/v1/account/work-context"
        && (host == state.policy.account_host
            || state.sso_product_hosts.contains(host)
            || state
                .holding_targets
                .iter()
                .any(|(target_host, _)| target_host.as_str() == host));
    let time_preference = path == "/api/v1/account/time-preference";
    let service_packages = state.service_package_provider_host.as_deref() == Some(host)
        && matches!(
            (request.method(), request.uri().path()),
            (
                &axum::http::Method::GET,
                "/api/v1/platform/commercial" | "/api/v1/platform/commercial/packages"
            ) | (
                &axum::http::Method::POST,
                "/api/v1/platform/commercial/packages/preview"
                    | "/api/v1/platform/commercial/packages/apply"
                    | "/api/v1/platform/commercial/legacy-grants/preview"
                    | "/api/v1/platform/commercial/legacy-grants/apply"
            )
        );
    let path_segments = path.split('/').collect::<Vec<_>>();
    let platform_iam = request.method() == axum::http::Method::POST
        && (state
            .platform_targets
            .iter()
            .any(|(h, _)| h.as_str() == host)
            || (!state.platform_targets.is_empty()
                && matches!(
                    host,
                    "admin.jesadakorn.com" | "erpx-internal.jesadakorn.com"
                )))
        && matches!(
            path_segments.as_slice(),
            ["", "api", "v1", "platform", "iam", "roles"]
                | ["", "api", "v1", "platform", "iam", "access-reviews"]
                | ["", "api", "v1", "platform", "iam", "reviews", _, "decide"]
                | [
                    "",
                    "api",
                    "v1",
                    "platform",
                    "iam",
                    "access-review-items",
                    _,
                    "decide"
                ]
                | [
                    "",
                    "api",
                    "v1",
                    "platform",
                    "iam",
                    "access-reviews",
                    _,
                    "cancel"
                ]
        )
        && (path_segments.len() != 8 || !path_segments[6].is_empty());
    let attachment_withdrawal = request.method() == axum::http::Method::POST
        && matches!(path_segments.as_slice(), ["", "api", "v1", "holdings", slug, "attachment-links", id, "withdraw"]
            if !id.is_empty() && state.withdrawal_targets.contains(&(host.to_owned(), (*slug).to_owned())));

    let finance_surface = path_segments
        .get(4)
        .map(|slug| {
            state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        })
        .unwrap_or(false)
        && matches!(
            request.method(),
            &axum::http::Method::GET | &axum::http::Method::POST
        )
        && match path_segments.as_slice() {
            ["", "api", "v1", "holdings", slug, "finance", seg]
                if !slug.is_empty()
                    && [
                        "group-editions",
                        "bank-match-groups",
                        "collection-cases",
                        "cash-forecast",
                        "planning",
                        "statement-packages",
                        "year-closings",
                        "assets",
                        "tax-identities",
                        "withholding-months",
                        "withholding",
                        "tax-register",
                        "charts",
                        "refunds",
                        "periods",
                        "intercompany",
                        "group-entities",
                        "consolidation-runs",
                        "accrual-schedules",
                        "aging",
                        "accounting-profiles",
                        "bank-csv-mappings",
                        "bank-csv-imports",
                        "intercompany-pairs",
                        "parties",
                        "tax-codes",
                        "budgets",
                        "leases",
                        "loans",
                        "revenue-contracts",
                        "revenue-obligations",
                        "refund-instructions",
                        "setup",
                        "payments",
                    ]
                        .contains(seg) => state.policy.audience(host).is_some(),
            ["", "api", "v1", "holdings", slug, "finance", seg, id]
                if !slug.is_empty()
                    && !id.is_empty()
                    && [
                        "statement-packages",
                        "assets",
                        "thai-documents",
                        "tax-entries",
                        "vat-corrections",
                        "vat-packages",
                        "refunds",
                        "calculation-runs",
                        "tax-identities",
                    ]
                        .contains(seg) => state.policy.audience(host).is_some(),
            ["", "api", "v1", "holdings", slug, "finance", _, id, action]
                if !slug.is_empty() && !id.is_empty() && !action.is_empty() => {
                state.policy.audience(host).is_some()
            }
            ["", "api", "v1", "holdings", slug, "finance", "setup", "starter"]
            | ["", "api", "v1", "holdings", slug, "finance", "refund-instructions", "export"]
            | ["", "api", "v1", "holdings", slug, "finance", "payments", "export"]
                if !slug.is_empty() => state.policy.audience(host).is_some(),
            _ => false,
        };
    let finance_workspace = match path_segments.as_slice() {
        ["", "api", "v1", "holdings", slug, "finance"]
            if matches!(
                *request.method(),
                axum::http::Method::GET | axum::http::Method::HEAD
            ) =>
        {
            state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        ["", "api", "v1", "holdings", slug, "finance", "journals"]
            if request.method() == axum::http::Method::GET =>
        {
            state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "finance",
            "sales",
            "invoices",
        ] if matches!(
            request.method(),
            &axum::http::Method::GET | &axum::http::Method::POST
        ) =>
        {
            state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        ["", "api", "v1", "holdings", slug, "finance", "field-work"]
            if request.method() == axum::http::Method::GET =>
        {
            let key = (host.to_owned(), (*slug).to_owned());
            state.finance_targets.contains(&key)
                && state.finance_service_invoice_targets.contains(&key)
        }
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "finance",
            "invoices",
            id,
            "workspace",
        ] if !id.is_empty() => state
            .finance_service_invoice_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "finance",
            "journals",
            id,
            "workspace",
        ] if !id.is_empty() => state
            .finance_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        ["", "api", "v1", "holdings", slug, "finance", "journals", id] if !id.is_empty() => state
            .finance_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let finance_field_journal_flow = matches!(
        request.method(),
        &axum::http::Method::GET | &axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "finance",
            "journals",
            id,
            "flow",
        ] if !id.is_empty() => state
            .finance_service_invoice_post_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let finance_invoice_post = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "invoices",
                id,
                "post" | "flow" | "confirm-no-charge",
            ] if !id.is_empty() => state
                .finance_service_invoice_post_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_receipt_review = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "bank",
                "statements",
                "import",
            ],
        )
        | (&axum::http::Method::POST, ["", "api", "v1", "holdings", slug, "finance", "payments"]) => {
            state
                .finance_service_receipt_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payments",
                _id,
                "workspace" | "runtime",
            ],
        ) => state
            .finance_service_receipt_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "invoices",
                id,
                "payment-runtime",
            ],
        ) if !id.is_empty() => state
            .finance_service_receipt_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "sales",
                "receipts",
                id,
                "workspace" | "runtime",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payments",
                id,
                "approve" | "release" | "confirm",
            ],
        ) if !id.is_empty() => state
            .finance_service_receipt_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let finance_invoice_runtime = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "invoices",
                id,
                "post-runtime",
            ] if !id.is_empty() => state
                .finance_service_invoice_post_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_create = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "finance", "journals"] => state
                .finance_create_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_edit = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journals",
                id,
                "edit",
            ] if !id.is_empty() => state
                .finance_edit_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_post = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journals",
                id,
                "post",
            ] if !id.is_empty() => state
                .finance_post_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_reverse = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journals",
                id,
                "reverse",
            ] if !id.is_empty() => state
                .finance_reversal_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    // Journal operations have separate opt-ins even where they share a router.
    let journal_admission = match (request.method(), path_segments.as_slice()) {
        (&axum::http::Method::POST, ["", "api", "v1", "holdings", _, "finance", "journals"]) => {
            Some(finance_create)
        }
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "finance",
                "journals",
                id,
                operation,
            ],
        ) if !id.is_empty() => match *operation {
            "edit" => Some(finance_edit),
            "post" => Some(finance_post),
            "reverse" => Some(finance_reverse),
            _ => None,
        },
        (
            &axum::http::Method::GET | &axum::http::Method::HEAD,
            ["", "api", "v1", "holdings", _, "finance", "journals", id],
        ) if !id.is_empty() => Some(finance_workspace),
        _ => None,
    };
    if journal_admission == Some(false) {
        return Err(BoundaryDenial::NotFound);
    }
    let service_read = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "orders",
            id,
            "detail",
        ] if !id.is_empty() => state
            .service_detail_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "workspace",
        ] => state
            .service_workspace_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "orders",
            id,
            "source-record",
        ] if !id.is_empty() => state
            .service_source_record_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        ["", "api", "v1", "holdings", slug, "field-service", "work"] => state
            .service_work_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            order,
            kind @ ("reservations" | "issues"),
            reservation,
        ] if !order.is_empty()
            && !reservation.is_empty()
            && (kind == &"reservations"
                || state
                    .service_issue_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))) =>
        {
            state
                .service_read_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "agreements",
            "creates",
            key,
        ] if !key.is_empty() => state
            .service_agreement_create_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "agreements",
            "reviews",
            key,
        ] if !key.is_empty() => state
            .service_agreement_review_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "billings",
            key,
        ] if !key.is_empty() => state
            .service_billing_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "visits",
            key,
        ] if !key.is_empty() => state
            .service_visit_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "requests",
            key,
        ] if !key.is_empty() => state
            .service_request_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "orders",
            key,
        ] if !key.is_empty() => state
            .service_order_create_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let service_parts_posting = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "parts-setup",
            ],
        ) => {
            state
                .service_parts_posting_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
                || state
                    .service_parts_posting_read_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))
        },
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "parts-setup",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "parts-setup",
                "existing",
            ],
        ) => state
            .service_parts_posting_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let service_parts_prerequisite = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "parts-setup",
                "prerequisites",
            ],
        ) => {
            state
                .service_parts_prerequisite_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
                || state
                    .service_parts_prerequisite_read_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "parts-setup",
                "charts" | "accounts" | "periods" | "rates",
            ],
        ) => state
            .service_parts_prerequisite_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let service_initial_count = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "initial-physical-stock",
            ],
        )
        | (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "initial-physical-stock",
                _,
            ],
        )
        | (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "initial-physical-stock",
                _,
                "stock-count",
            ],
        )
        | (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "initial-physical-stock",
                _,
                "flow",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "initial-physical-stock",
                _,
                "update" | "submit" | "approve" | "post" | "reject" | "cancel",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "initial-physical-stock",
                _,
                "stock-count",
                "flow" | "submit" | "approve" | "post" | "reject" | "cancel",
            ],
        ) => state
            .service_initial_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let service_initial_count =
        service_initial_count && request.uri().path().split('/').nth(7) != Some("masters");
    let service_stock_setup = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "customer-preparation",
            ],
        )
        | (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "parts-setup",
                "stock",
            ],
        ) => {
            state
                .service_stock_setup_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
                || state
                    .service_stock_read_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "customer-preparation",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "customer-preparation",
                "confirmations",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "parts-setup",
                "masters",
                "products" | "warehouses",
            ],
        ) => state
            .service_stock_setup_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let service_reserve = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "field-service"] => state
                .service_reservation_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let field_files = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "attachment-sets",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "attachment-sets",
                _,
                "files",
            ],
        )
        | (
            &axum::http::Method::PUT,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "uploads",
                _,
                "content",
            ],
        )
        | (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "attachment-links",
                _,
                "status" | "content",
            ],
        ) => state
            .field_files_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payment-files",
                "attachment-sets",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payment-files",
                "attachment-sets",
                _,
                "files",
            ],
        )
        | (
            &axum::http::Method::PUT,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payment-files",
                "uploads",
                _,
                "content",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payment-files",
                "attachment-links",
                _,
                "withdraw",
            ],
        )
        | (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payment-files",
                "attachment-links",
                _,
                "status" | "content",
            ],
        ) => {
            state
                .field_files_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
                && state
                    .finance_service_receipt_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journal-files",
                "attachment-sets",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journal-files",
                "attachment-sets",
                _,
                "files",
            ],
        )
        | (
            &axum::http::Method::PUT,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journal-files",
                "uploads",
                _,
                "content",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journal-files",
                "attachment-links",
                _,
                "withdraw",
            ],
        )
        | (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journal-files",
                "attachment-links",
                _,
                "status" | "content",
            ],
        ) => {
            state
                .field_files_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
                && state
                    .finance_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journal-files",
                "attachment-sets",
                _,
                "bind",
            ],
        ) => {
            state
                .field_files_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
                && state
                    .finance_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))
                && state
                    .field_attachment_bind_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        _ => false,
    };
    let field_attachment = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "attachment-links",
                id,
                "status",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "attachment-links",
                id,
                "withdraw",
            ],
        ) if !id.is_empty() => state
            .field_attachment_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let field_attachment_bind = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "attachment-sets",
                id,
                "bind",
            ] if !id.is_empty() => state
                .field_attachment_bind_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let field_operations = matches!(
        request.method(),
        &axum::http::Method::GET | &axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "operations",
        ] => state
            .service_source_record_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "operations",
            id,
        ] => {
            !id.is_empty()
                && state
                    .service_source_record_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        _ => false,
    };
    let field_support = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "support",
                id,
            ] => {
                !id.is_empty()
                    && state
                        .service_source_record_targets
                        .contains(&(host.to_owned(), (*slug).to_owned()))
            }
            _ => false,
        };
    let field_work_roles = matches!(
        request.method(),
        &axum::http::Method::GET | &axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "work-roles",
        ]
        | [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "work-roles",
            "current"
            | "initialize"
            | "companies"
            | "preferences"
            | "workspace-preference"
            | "access"
            | "context",
        ] => state
            .work_role_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        ["", "api", "v1", "workspace-preference"] => state
            .work_role_targets
            .iter()
            .any(|(target_host, _)| target_host == host),
        ["", "api", "v1", "holdings", slug, "workspace-preference"] => state
            .work_role_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        ["", "api", "v1", "holdings", slug, "assignments", "active"] => {
            (state.oasis_demo_staging && host == OASIS_DEMO_HOLDING_HOST && *slug == "oasis-demo")
                || (state.holding_browser_selection
                    && matches!(
                        *request.method(),
                        axum::http::Method::GET
                            | axum::http::Method::HEAD
                            | axum::http::Method::POST
                    )
                    && state
                        .work_role_targets
                        .contains(&(host.to_owned(), (*slug).to_owned())))
        }
        ["", "api", "v1", "holdings", slug, "companies", "active"] => {
            request.method() == axum::http::Method::POST
                && ((state.oasis_demo_staging
                    && host == OASIS_DEMO_HOLDING_HOST
                    && *slug == "oasis-demo")
                    || (state.holding_browser_selection
                        && state
                            .work_role_targets
                            .contains(&(host.to_owned(), (*slug).to_owned()))))
        }
        _ => false,
    };
    let field_evidence = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "executive-evidence",
                "search" | "open",
            ] => state
                .service_source_record_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let field_collaboration_write = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "collaboration",
            ] => state
                .service_source_record_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let field_collaboration = field_evidence
        || field_collaboration_write
        || request.method() == axum::http::Method::GET
            && match request
                .uri()
                .path()
                .split('/')
                .collect::<Vec<_>>()
                .as_slice()
            {
                [
                    "",
                    "api",
                    "v1",
                    "holdings",
                    slug,
                    "field-service",
                    "collaboration" | "inbox-candidates" | "executive",
                ] => state
                    .service_source_record_targets
                    .contains(&(host.to_owned(), (*slug).to_owned())),
                _ => false,
            };
    let field_inbox_state = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "inbox",
                id,
                "state",
            ] if !id.is_empty() => state
                .service_source_record_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let test_password_hash = state.test_profile
        && request.method() == axum::http::Method::POST
        && request.uri().path() == "/api/v1/test/account-password-hash";
    let bootstrap = state.account_bootstrap
        && (match (request.method(), request.uri().path()) {
            (&axum::http::Method::POST, "/api/auth/sign-in/email" | "/api/auth/sign-out")
            | (
                &axum::http::Method::GET | &axum::http::Method::DELETE,
                "/api/v1/account/device-accounts",
            )
            | (
                &axum::http::Method::POST,
                "/api/v1/account/device-accounts/initialize"
                | "/api/v1/account/device-accounts/active"
                | "/api/v1/account/device-accounts/sign-in",
            )
            | (
                &axum::http::Method::OPTIONS,
                "/api/v1/account/device-accounts"
                | "/api/v1/account/device-accounts/initialize"
                | "/api/v1/account/device-accounts/active"
                | "/api/v1/account/device-accounts/sign-in",
            ) => {
                host == state.policy.account_host
                    || request.uri().path() == "/api/auth/sign-out"
                        && state.policy.audience(host).is_some()
            }
            (&axum::http::Method::POST, "/api/v1/account/legal-enrollment") => {
                host == state.policy.account_host
            }
            (&axum::http::Method::GET, "/api/auth/verify-email") => {
                host == state.policy.account_host
            }
            (&axum::http::Method::GET, "/sso/authorize") => host == state.policy.account_host,
            (&axum::http::Method::GET, "/sso/start" | "/sso/callback") => {
                (state.oasis_demo_staging && host == OASIS_DEMO_HOLDING_HOST)
                    || state.sso_product_hosts.contains(host)
                    || state
                        .policy
                        .holdings
                        .iter()
                        .any(|holding| holding.host == host)
            }
            _ => false,
        } || request.method() == axum::http::Method::GET
            && request
                .uri()
                .path()
                .starts_with("/api/auth/reset-password/")
            && host == state.policy.account_host);
    if matches!(
        path,
        "/api/auth/sign-in/email"
            | "/api/auth/sign-out"
            | "/sso/start"
            | "/sso/authorize"
            | "/sso/callback"
    ) && !bootstrap
    {
        return Err(BoundaryDenial::NotFound);
    }
    let directory_sign_in = state.directory_sign_in
        && request.method() == axum::http::Method::POST
        && request.uri().path() == "/api/auth/directory/sign-in"
        && host == state.policy.account_host;
    let support_ticket = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "support"] => state
                .support_ticket_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let support_incident = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "support", "incidents"] => state
                .support_incident_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let support_session = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "support", "sessions"] => state
                .support_session_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let support_sla = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "support", "sla"] => state
                .support_sla_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let support_evidence = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "support", "evidence"] => state
                .support_evidence_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let support_ticket_portal = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "support",
                "ticket-portal",
            ] => state
                .support_ticket_portal_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "support",
                "ticket-portal",
                binding_id,
                "decisions" | "responses",
            ] if !binding_id.is_empty() => state
                .support_ticket_portal_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "customer-portal",
                slug,
                "tickets",
                binding_id,
                "acknowledgements",
            ] if !binding_id.is_empty() => state
                .support_ticket_portal_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let support_attachment = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "support-attachments",
                "attachment-sets",
            ],
        ) => state
            .support_evidence_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "support-attachments",
                "attachment-sets",
                set_id,
                "files",
            ],
        ) if !set_id.is_empty() => state
            .support_evidence_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::PUT,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "support-attachments",
                "uploads",
                upload_id,
                "content",
            ],
        ) if !upload_id.is_empty() => state
            .support_evidence_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "support-attachments",
                "uploads",
                upload_id,
                "scan",
            ],
        ) if !upload_id.is_empty() => state
            .support_evidence_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let finance_opening_balances = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "opening-balances",
                "preview",
            ]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "opening-balances",
                "import",
            ] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_report = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "finance", "reports"] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_money = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "money", "preference"]
            | ["", "api", "v1", "holdings", slug, "money", "convert"]
            | ["", "api", "v1", "holdings", slug, "money", "rates"]
            | ["", "api", "v1", "holdings", slug, "money", "scales"] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_setup = match *request.method() {
        axum::http::Method::GET => match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "charts",
                _,
                "accounts",
            ] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        },
        axum::http::Method::POST => match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "finance", "charts"]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "charts",
                "import",
            ]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "charts",
                _,
                "accounts",
            ]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "charts",
                _,
                "accounts",
                _,
                "status",
            ]
            | ["", "api", "v1", "holdings", slug, "finance", "periods"] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        },
        _ => false,
    };
    let finance_invoice_read = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "finance", "invoices"]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "invoices",
                "aging",
            ] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            ["", "api", "v1", "holdings", slug, "finance", "invoices", id]
                if !id.is_empty() =>
            {
                state
                    .finance_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))
            }
            _ => false,
        };
    let finance_sales_invoice_edit = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "finance", "invoices", id]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "invoices",
                id,
                "void",
            ] if !id.is_empty() => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_sales_receipts = match *request.method() {
        axum::http::Method::GET => match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "sales",
                "receipts",
                _,
            ]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "sales",
                "receipts",
                _,
                "export" | "source-entry",
            ] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        },
        axum::http::Method::POST => match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "sales",
                "receipts",
                _,
                "issue",
            ] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        },
        _ => false,
    };
    let finance_sales_defaults = match request.method() {
        &axum::http::Method::GET | &axum::http::Method::POST => {
            match request
                .uri()
                .path()
                .split('/')
                .collect::<Vec<_>>()
                .as_slice()
            {
                [
                    "",
                    "api",
                    "v1",
                    "holdings",
                    slug,
                    "finance",
                    "sales",
                    "defaults",
                ] => state
                    .finance_targets
                    .contains(&(host.to_owned(), (*slug).to_owned())),
                [
                    "",
                    "api",
                    "v1",
                    "holdings",
                    slug,
                    "finance",
                    "sales",
                    "defaults",
                    _,
                    "decide",
                ] => {
                    request.method() == axum::http::Method::POST
                        && state
                            .finance_targets
                            .contains(&(host.to_owned(), (*slug).to_owned()))
                }
                _ => false,
            }
        }
        _ => false,
    };
    let finance_sales_invoice_create = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "sales",
                "invoices",
            ] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let brand = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "brand"],
        ) => state
            .brand_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let branding = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "branding"],
        ) => state
            .branding_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (_, ["", "api", "v1", "holdings", slug, "branding-browser", ..])
            if request
                .headers()
                .get("x-erpx-api-transport")
                .is_some_and(|value| value == "public") =>
        {
            state
                .branding_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        _ => false,
    };
    let generic_payment = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payments",
                "generic",
            ],
        ) => state
            .generic_payment_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let finance_due_draft = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "finance", "due-drafts"],
        ) => state
            .due_draft_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "due-drafts",
                id,
                "retry" | "cancel",
            ],
        ) if !id.is_empty() => state
            .due_draft_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let finance_supplier_bill = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            ["", "api", "v1", "holdings", slug, "finance", "payables", id],
        ) if !id.is_empty() => state
            .finance_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (&axum::http::Method::POST, ["", "api", "v1", "holdings", slug, "finance", "payables"]) => {
            state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "finance", "payables", id],
        ) if !id.is_empty() => state
            .finance_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payables",
                id,
                "post" | "void",
            ],
        ) if !id.is_empty() => state
            .finance_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let finance_period_close = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "periods",
                id,
                "workspace",
            ],
        ) if !id.is_empty() => state
            .finance_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "periods",
                id,
                "begin-close" | "cancel-close" | "close" | "reopen",
            ],
        ) if !id.is_empty() => state
            .finance_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let bank = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "bank",
                "statements",
                "generic-import",
            ],
        ) => state
            .bank_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "bank",
                "transactions",
                id,
                "reconcile",
            ],
        ) if !id.is_empty() => state
            .bank_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (&axum::http::Method::GET, ["", "api", "v1", "holdings", slug, "finance", "bank"]) => state
            .bank_workspace_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let inventory_availability = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "inventory",
                "availability" | "movements",
            ] => state
                .inventory_availability_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let inventory_stock = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "inventory",
                "stock-register",
            ],
        ) => state
            .inventory_stock_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "inventory",
                "receipts",
                id,
            ],
        ) if !id.is_empty() => state
            .inventory_stock_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let stock_counts = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "stock-counts"],
        ) => state
            .stock_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "stock-counts", id],
        ) if !id.is_empty() && *id != "page" => state
            .stock_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (&axum::http::Method::GET, ["", "api", "v1", "holdings", slug, "stock-counts", "page"]) => {
            state
                .stock_count_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "stock-counts",
                id,
                action,
            ],
        ) if !id.is_empty() && !action.is_empty() => state
            .stock_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "stock-counts",
                "initial-physical",
            ],
        ) => state
            .stock_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "stock-counts",
                "initial-physical",
                id,
            ],
        ) if !id.is_empty() => state
            .stock_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "stock-counts",
                "initial-physical",
                id,
                "flow",
            ],
        ) if !id.is_empty() => state
            .stock_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "stock-counts",
                "initial-physical",
                id,
                action,
            ],
        ) if !id.is_empty() && !action.is_empty() && *action != "flow" => state
            .stock_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let learning = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            ["", "api", "v1", "holdings", slug, "learning", "workspace"],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "learning",
                "eligibility",
                person,
            ],
        ) if !person.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "learning",
                "assignments",
                id,
            ],
        ) if !id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (&axum::http::Method::POST, ["", "api", "v1", "holdings", slug, "learning", "courses"]) => {
            state
                .organization_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "learning", "courses", id],
        ) if !id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "learning", "assignments"],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "learning",
                "certificates",
                id,
                "revoke",
            ],
        ) if !id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "learning",
                "executive-metric",
            ],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "learning",
                "benefits",
                "consumption",
            ],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "learning",
                "evidence-detail",
            ],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "learning",
                "evidence-search",
            ],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let handbook = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "handbook"],
        )
        | (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "handbook", "editors"],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "handbook", id],
        ) if !id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "handbook", id, "actions"],
        ) if !id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let staff_api = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "staff", ..],
        )
        | (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "approvals", ..],
        ) => state.policy.audience(host).is_some() && !slug.is_empty(),
        _ => false,
    };
    let workflow_approvals = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            ["", "api", "v1", "holdings", slug, "workflow", "approvals"],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "workflow",
                "approvals",
                kind,
                record_id,
                "evidence",
            ],
        ) if !kind.is_empty() && !record_id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let organization_setup = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "organization",
                "levels",
            ],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "organization",
                "templates",
            ],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "organization",
                "templates",
                id,
            ],
        ) if !id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "organization",
                "templates",
                id,
                "apply",
            ],
        ) if !id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let organization_nodes = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            ["", "api", "v1", "holdings", slug, "people", "organization"],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "organization",
                "changes",
            ],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "organization",
                "changes",
                "preview",
            ],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "organization",
                "changes",
                id,
                "review" | "cancel",
            ],
        ) if !id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let operations = matches!(
        *request.method(),
        axum::http::Method::GET | axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", slug, "operations"] => state
            .operations_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let platform_operations = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (&axum::http::Method::GET, ["", "api", "v1", "platform", "operations"]) => state
            .platform_targets
            .iter()
            .any(|(target_host, _)| target_host == host),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "platform",
                "operations",
                "provision" | "recover" | "migrate",
            ],
        ) => state
            .platform_targets
            .iter()
            .any(|(target_host, _)| target_host == host),
        _ => false,
    };
    let platform_layouts = *request.method() == axum::http::Method::GET
        && matches!(
            host,
            "admin.jesadakorn.com" | "erpx-internal.jesadakorn.com"
        )
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "platform", "page-layouts", page] => !page.is_empty(),
            _ => false,
        };
    let people_core_read = *request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "people", "hr-settings"] => state
                .holding_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "hire-handoffs",
                id,
                "pay-groups",
            ] => {
                !id.is_empty()
                    && state
                        .holding_targets
                        .contains(&(host.to_owned(), (*slug).to_owned()))
            }
            _ => false,
        };
    let people_roster = matches!(
        *request.method(),
        axum::http::Method::GET | axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", slug, "people", "roster"] => state
            .holding_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let people_evaluation = matches!(
        *request.method(),
        axum::http::Method::GET | axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "people",
            "evaluation",
            ..,
        ] => state
            .holding_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let hire_pay_groups_post = *request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "hire-handoffs",
                id,
                "pay-groups",
            ] => {
                !id.is_empty()
                    && state
                        .holding_targets
                        .contains(&(host.to_owned(), (*slug).to_owned()))
            }
            _ => false,
        };
    let me_page_layouts = matches!(
        *request.method(),
        axum::http::Method::GET | axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "me", "page-layouts", page] => !page.is_empty(),
        _ => false,
    };
    let crm = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "crm", ..] => state
                .crm_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let collaboration_feed = matches!(
        request.method(),
        &axum::http::Method::GET | &axum::http::Method::HEAD | &axum::http::Method::POST
    ) && match path.split('/').collect::<Vec<_>>().as_slice() {
        ["", "api", "v1", "holdings", _, "feed"]
        | ["", "api", "v1", "holdings", _, "plugins"]
        | ["", "api", "v1", "holdings", _, "posts", _, "comments"] => state
            .policy
            .holdings
            .iter()
            .any(|holding| holding.host == host),
        _ => false,
    };
    let collaboration_page = request.method() == axum::http::Method::GET
        && matches!(
            path.split('/').collect::<Vec<_>>().as_slice(),
            ["", "api", "v1", "holdings", _, "page"]
                | ["", "api", "v1", "holdings", _, "posts", _, "source-entry"]
        )
        && state
            .policy
            .holdings
            .iter()
            .any(|holding| holding.host == host);
    let crm_sales_report = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "reports",
                "sales-crm",
            ] => state
                .crm_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let crm_marketing_report = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "reports",
                "crm-marketing",
            ] => state
                .crm_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let crm_command = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "crm",
                "leads",
                _,
                "changes",
            ] => state
                .crm_command_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "crm",
                "leads",
                _,
                "opportunity",
                "changes",
            ] => state
                .crm_command_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let crm_identity = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "crm",
                "identity",
                "changes",
            ] => state
                .crm_identity_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let crm_intake = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "crm", "leads"] => state
                .crm_intake_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "crm",
                "leads",
                id,
                "qualification",
                "changes",
            ] if !id.is_empty() => state
                .crm_intake_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let crm_activity_command = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "crm", "activities"] => state
                .crm_activity_command_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "crm",
                "activities",
                id,
                "changes",
            ] if !id.is_empty() => state
                .crm_activity_command_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let crm_activity_workspace = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "crm", "activities"]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "crm",
                "activities",
                "work",
            ] => state
                .crm_activity_workspace_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let marketing_command = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "marketing",
                "leads",
                _,
                "changes",
            ] => state
                .marketing_command_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let quality = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "quality", ..] => state.policy.audience(host).is_some(),
        _ => false,
    };
    let quality_work_context = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "quality",
                "work-context",
                "work",
            ]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "quality",
                "work-context",
                "holds",
                _,
                "detail-core",
            ] => state
                .quality_work_context_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let authority_catch_all = matches!(
        *request.method(),
        axum::http::Method::GET | axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", slug, "authority", ..] => state
            .authority_catch_all_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let authority_flow_preview = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "authority",
                "flows",
                "preview",
            ] => state
                .authority_flow_preview_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let pms = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "pms", ..] => state.policy.audience(host).is_some(),
        _ => false,
    };
    let legal = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "legal", ..] => state.policy.audience(host).is_some(),
        _ => false,
    };
    let messaging = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "messaging", ..] => state.policy.audience(host).is_some(),
        _ => false,
    };
    let customer_timeline = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "customers", _, "timeline"] => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let customer_notes = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "customer-notes"] => state.policy.audience(host).is_some(),
        _ => false,
    };
    let customer_activity = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "customers", "activity"] => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let planning = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "planning", "workspace"] => {
            state.policy.audience(host).is_some()
        }
        [
            "",
            "api",
            "v1",
            "holdings",
            _,
            "planning",
            "evidence",
            "search",
        ] => state.policy.audience(host).is_some(),
        _ => false,
    };
    let projects = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "projects",
                project_id,
                "wbs",
            ] if !project_id.is_empty() => state.policy.audience(host).is_some(),
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "projects",
                project_id,
                "graph",
            ] if !project_id.is_empty() => state.policy.audience(host).is_some(),
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "projects",
                project_id,
                "attachment-sets",
                ..,
            ] if !project_id.is_empty() => state.policy.audience(host).is_some(),
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "projects",
                project_id,
                "attachment-links",
                ..,
            ] if !project_id.is_empty() => state.policy.audience(host).is_some(),
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "projects",
                project_id,
                "work-logs" | "cost-allocations",
            ] if !project_id.is_empty() => matches!(
                state.policy.audience(host),
                Some(erpx_identity_access_server::public::RequestAudience::Holding { .. })
            ),
            _ => false,
        };
    let benefits = matches!(
        *request.method(),
        axum::http::Method::GET | axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "benefits"] => state.policy.audience(host).is_some(),
        _ => false,
    };
    let account_security = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "account", "security"]
            if matches!(
                *request.method(),
                axum::http::Method::GET | axum::http::Method::POST
            ) =>
        {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let commerce = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::HEAD,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "pending-quotations",
            ],
        ) if !slug.is_empty() => state
            .policy
            .holdings
            .iter()
            .any(|holding| holding.host == host),
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "request-page-currency",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "quality-receipt-origin",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "commerce", "orders"],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "orders",
                order_id,
            ],
        ) if !slug.is_empty() && !order_id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "orders",
                order_id,
                "transition",
            ],
        ) if !slug.is_empty() && !order_id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "orders",
                order_id,
                "reservations",
            ],
        ) if !slug.is_empty() && !order_id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::GET | &axum::http::Method::HEAD | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "sales-service-products",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::GET | &axum::http::Method::HEAD | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "posting-setup",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::GET | &axum::http::Method::HEAD | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "sales-goods-posting-setup",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "posting-setup",
                "charts" | "accounts" | "periods" | "rates",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "sales-posting-setup",
                "charts" | "accounts" | "periods" | "rates" | "defaults",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "sales-posting-setup",
                "defaults",
                default_id,
                "decide",
            ],
        ) if !slug.is_empty() && !default_id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::GET | &axum::http::Method::HEAD,
            ["", "api", "v1", "holdings", slug, "commerce"],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::GET | &axum::http::Method::HEAD,
            ["", "api", "v1", "holdings", slug, "commerce", "pricing"],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (&axum::http::Method::POST, ["", "api", "v1", "holdings", slug, "commerce", "pricing"]) => {
            state
                .policy
                .audience(host)
                .is_some_and(|_| !slug.is_empty())
        }
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "pricing",
                pricing_id,
                "edit",
            ],
        ) if !slug.is_empty() && !pricing_id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "pricing",
                pricing_id,
            ],
        ) if !slug.is_empty() && !pricing_id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "orders",
                order_id,
                "fulfill",
            ],
        ) if !slug.is_empty() && !order_id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "invoices",
                invoice_id,
                "settle",
            ],
        ) if !slug.is_empty() && !invoice_id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "fulfillments",
                fulfillment_id,
                "returns" | "notify",
            ],
        ) if !slug.is_empty() && !fulfillment_id.is_empty() => {
            state.policy.audience(host).is_some()
        }
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "returns",
                return_id,
                "approve" | "reject" | "complete",
            ],
        ) if !slug.is_empty() && !return_id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "purchase-orders",
                order_id,
                "goods-receipts",
            ],
        ) if !slug.is_empty() && !order_id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "customer-notifications",
                "settings",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "customer-notifications",
                notification_id,
                "reconcile" | "retry",
            ],
        ) if !slug.is_empty() && !notification_id.is_empty() => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let pos_owner_write = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (&axum::http::Method::POST, ["", "api", "v1", "holdings", slug, "pos", "owner-write"]) => {
            state
                .policy
                .audience(host)
                .is_some_and(|_| !slug.is_empty())
        }
        _ => false,
    };
    let organization_owner_write = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "organization",
                "owner-write",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        _ => false,
    };
    let commercial_owner_write = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commercial",
                "owner-write",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commercial",
                "owner-write-plan",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        _ => false,
    };
    let commercial_owner_read = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commercial",
                "owner-read",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        _ => false,
    };
    let manufacturing_owner_read = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "manufacturing",
                "read-plan",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        _ => false,
    };
    let marketing_owner_read = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "marketing", "read-plan"],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        _ => false,
    };
    let assets_owner_read = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (&axum::http::Method::POST, ["", "api", "v1", "holdings", slug, "assets", "read-plan"]) => {
            state
                .policy
                .audience(host)
                .is_some_and(|_| !slug.is_empty())
        }
        _ => false,
    };
    let talent = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", _, "talent", "requisitions"],
        ) => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", _, "talent", "requisitions", id],
        ) if !id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "talent",
                "candidates",
                id,
                "privacy",
            ],
        ) if !slug.is_empty() && !id.is_empty() => state.policy.audience(host).is_some(),
        (&axum::http::Method::POST, ["", "api", "v1", "holdings", _, "talent"]) => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let identity_access = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "iam", "assignments"]
            if request.method() == axum::http::Method::GET =>
        {
            state.policy.audience(host).is_some()
        }
        [
            "",
            "api",
            "v1",
            "holdings",
            _,
            "iam",
            "assignments",
            id,
            "revoke",
        ] if request.method() == axum::http::Method::POST && !id.is_empty() => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let inbox = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", _, "inbox", "summary"]
            | ["", "api", "v1", "holdings", _, "inbox", "notifications"]
            | ["", "api", "v1", "holdings", _, "inbox", "people"]
            | ["", "api", "v1", "holdings", _, "inbox", "notices"] => {
                state.policy.audience(host).is_some()
            }
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "inbox",
                "notices",
                notice_id,
            ] if !notice_id.is_empty() => state.policy.audience(host).is_some(),
            _ => false,
        };
    let directory_source = state.directory_source
        && request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "iam",
                "connections",
                connection,
                "source",
                "preview",
            ]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "iam",
                "connections",
                connection,
                "source",
                "reviews",
                _,
                "approve",
            ] if !slug.is_empty() && !connection.is_empty() => {
                state.policy.audience(host).is_some()
            }
            _ => false,
        };
    let technology_directory = {
        let segments = request.uri().path().split('/').collect::<Vec<_>>();
        let admitted = match request.method() {
            &axum::http::Method::GET => match segments.as_slice() {
                ["", "api", "v1", "holdings", slug, "technology"]
                | [
                    "",
                    "api",
                    "v1",
                    "holdings",
                    slug,
                    "technology",
                    "organization",
                ] if !slug.is_empty() => state.policy.audience(host).is_some(),
                _ => false,
            },
            &axum::http::Method::POST => match segments.as_slice() {
                [
                    "",
                    "api",
                    "v1",
                    "holdings",
                    slug,
                    "technology",
                    "directory",
                    "refresh" | "configure" | "preview" | "submit" | "apply" | "cancel" | "retry",
                ]
                | [
                    "",
                    "api",
                    "v1",
                    "holdings",
                    slug,
                    "technology",
                    "directory",
                    "fields",
                    "preview" | "sync",
                ]
                | [
                    "",
                    "api",
                    "v1",
                    "holdings",
                    slug,
                    "technology",
                    "provisioning",
                    "preview" | "apply" | "retry",
                ] if !slug.is_empty() => state.policy.audience(host).is_some(),
                [
                    "",
                    "api",
                    "v1",
                    "holdings",
                    slug,
                    "technology",
                    "provisioning",
                    operation_id,
                    "evidence",
                ] if !slug.is_empty() && !operation_id.is_empty() => {
                    state.policy.audience(host).is_some()
                }
                _ => false,
            },
            _ => false,
        };
        admitted
    };
    let directory_connection = state.directory_connection
        && request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "iam", "connections"] if !slug.is_empty() => {
                state.policy.audience(host).is_some()
            }
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "iam",
                "connections",
                connection,
                "test" | "activate" | "disable",
            ] if !slug.is_empty() && !connection.is_empty() => {
                state.policy.audience(host).is_some()
            }
            _ => false,
        };
    let ecommerce = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", _, "ecommerce", "catalog"] => {
                state.policy.audience(host).is_some()
            }
            _ => false,
        };
    let procurement = procurement_admits(
        request.method().as_str(),
        request.uri().path(),
        state.policy.audience(host).is_some(),
    );
    let supplementary_menu = supplementary_menu_admits(
        request.method().as_str(),
        request.uri().path(),
        state.policy.audience(host).is_some(),
    );
    let workspace_submission = workspace_submission_admits(
        request.method().as_str(),
        request.uri().path(),
        host,
        &state.workspace_submission_targets,
    );
    let manufacturing = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            ["", "api", "v1", "holdings", _, "manufacturing", "specifications"],
        )
        | (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", _, "manufacturing", "specifications"],
        ) => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "manufacturing",
                "specifications",
                specification_id,
            ],
        ) if !specification_id.is_empty() => state.policy.audience(host).is_some(),
        _ => false,
    };
    let agents_root = matches!(
        *request.method(),
        axum::http::Method::GET | axum::http::Method::HEAD | axum::http::Method::POST
    ) && matches!(
        state.policy.audience(host),
        Some(erpx_identity_access_server::public::RequestAudience::Holding { .. })
    ) && matches!(path_segments.as_slice(), ["", "api", "v1", "holdings", slug, "agents"] if !slug.is_empty());
    let customer_access = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "customer-access", ..] => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let sales_review_counts = matches!(
        *request.method(),
        axum::http::Method::GET | axum::http::Method::HEAD
    ) && matches!(
        state.policy.audience(host),
        Some(erpx_identity_access_server::public::RequestAudience::Holding { .. })
    ) && matches!(
        request.uri().path().split('/').collect::<Vec<_>>().as_slice(),
        ["", "api", "v1", "holdings", slug, "customer-reviews", "counts"] if !slug.is_empty()
    );
    let payroll = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "people", "payroll", ..] => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let landed_cost_detail = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", _, "landed-costs", id] if !id.is_empty() => {
                state.policy.audience(host).is_some()
            }
            _ => false,
        };
    let landed_options = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", _, "landed-costs", "options", id]
            | ["", "api", "v1", "holdings", _, "landed-costs", "for-order", id]
                if !id.is_empty() =>
            {
                state.policy.audience(host).is_some()
            }
            _ => false,
        };
    let holding_people_read = matches!(
        *request.method(),
        axum::http::Method::GET | axum::http::Method::HEAD
    ) && matches!(
        state.policy.audience(host),
        Some(erpx_identity_access_server::public::RequestAudience::Holding { .. })
    ) && matches!(
        request.uri().path().split('/').collect::<Vec<_>>().as_slice(),
        ["", "api", "v1", "holdings", slug, "leave", "calendar"]
            | ["", "api", "v1", "holdings", slug, "people-public-directory"] if !slug.is_empty()
    );
    let maintenance = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "maintenance", ..] => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let assets = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "assets", ..] => state.policy.audience(host).is_some(),
        _ => false,
    };
    let pos_command = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "pos", "cash", "create"] => state
                .pos_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "pos",
                "initial-physical-stock",
            ] => state
                .pos_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "pos",
                "initial-physical-stock",
                count_id,
            ] if !count_id.is_empty() => state
                .pos_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "pos",
                "initial-physical-stock",
                count_id,
                "flow",
            ] if !count_id.is_empty() => state
                .pos_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "pos",
                "initial-physical-stock",
                count_id,
                "submit" | "approve" | "post" | "reject" | "cancel",
            ] if !count_id.is_empty() => state
                .pos_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "pos",
                "commands",
                operation,
            ] if !operation.is_empty() => state
                .pos_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let work_card_preferences = matches!(
        request.method(),
        &axum::http::Method::GET | &axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "work",
            "card-preferences",
        ] if !slug.is_empty() => state.policy.audience(host).is_some(),
        _ => false,
    };
    let work_navigation = matches!(
        request.method(),
        &axum::http::Method::GET | &axum::http::Method::HEAD | &axum::http::Method::POST
    ) && matches!(
        request.uri().path().split('/').collect::<Vec<_>>().as_slice(),
        ["", "api", "v1", "holdings", slug, "navigation"] if !slug.is_empty()
    ) && state.policy.audience(host).is_some();
    let work_snapshot = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "work", "native-snapshot"] if !slug.is_empty() => {
                state.policy.audience(host).is_some()
            }
            _ => false,
        };
    let work_summary = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "work", "summary"] if !slug.is_empty() => {
                state.policy.audience(host).is_some()
            }
            _ => false,
        };
    let daily_plan = matches!(
        request.method(),
        &axum::http::Method::GET | &axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", slug, "daily-plan"] if !slug.is_empty() => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let work_home_unread = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "work", "home-unread"] if !slug.is_empty() => {
                state.policy.audience(host).is_some()
            }
            _ => false,
        };
    let work_intake = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "work", "intake"] if !slug.is_empty() => {
                state.policy.audience(host).is_some()
            }
            _ => false,
        };
    let executive_generate = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "executive",
                report_id,
                "generate",
            ],
        ) if !slug.is_empty() && !report_id.is_empty() => state.policy.audience(host).is_some(),
        _ => false,
    };
    let executive_cancel = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "executive",
                report_id,
                "cancel",
            ],
        ) if !slug.is_empty() && !report_id.is_empty() => state.policy.audience(host).is_some(),
        _ => false,
    };
    let executive_jobs = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "executive",
                report_id,
                "jobs",
            ],
        ) if !slug.is_empty() && !report_id.is_empty() => state.policy.audience(host).is_some(),
        _ => false,
    };
    let generic_attachment_reads = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (&axum::http::Method::GET, ["", "api", "v1", "holdings", slug, "attachment-sets"]) => state
            .generic_attachment_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "attachment-links",
                id,
                "content",
            ],
        )
        | (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "attachments",
                id,
                "content",
            ],
        ) if !id.is_empty() => state
            .generic_attachment_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (&axum::http::Method::POST, ["", "api", "v1", "holdings", slug, "attachment-sets"]) => {
            state
                .generic_attachment_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        _ => false,
    };
    let generic_attachment_write = generic_attachment_write_admits(
        request.method().as_str(),
        request.uri().path(),
        host,
        &state.generic_attachment_targets,
    );
    let allowed = (matches!(
        request.uri().path(),
        "/api/auth/get-session" | "/api/health" | "/api/ready"
    ) || account_mfa
        || account_join
        || account_self_update
        || account_session_ops
        || account_work_context
        || time_preference
        || pos_command
        || operations
        || platform_operations
        || platform_layouts
        || people_core_read
        || people_roster
        || people_posting_prerequisites_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_lifecycle_extras_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_core_writes_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_time_entries_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_recoveries_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_org_writes_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_directory_access_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_org_drafts_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_account_mappings_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_advances_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_payment_batches_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_other_remittances_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_run_writes_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_lifecycle_writes_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_lifecycle_cases_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_hire_consume_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_tail_reads_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_money_reads_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_deferred_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_country_packs_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_catchall_reads_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_lifecycle_read_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_organization_readiness_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || people_access_reads_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || front_admits(
            request.method().as_str(),
            request.uri().path(),
            host,
            &state.holding_targets,
        )
        || hire_pay_groups_post
        || me_page_layouts
        || crm
        || crm_sales_report
        || crm_marketing_report
        || collaboration_feed
        || collaboration_page
        || crm_command
        || crm_identity
        || crm_intake
        || crm_activity_command
        || crm_activity_workspace
        || marketing_command
        || maintenance
        || assets
        || payroll
        || people_evaluation
        || landed_cost_detail
        || landed_options
        || holding_people_read
        || agents_root
        || attachment_withdrawal
        || generic_attachment_reads
        || generic_attachment_write
        || quality
        || quality_work_context
        || authority_flow_preview
        || authority_catch_all
        || pms
        || legal
        || messaging
        || customer_timeline
        || customer_notes
        || customer_activity
        || planning
        || manufacturing
        || procurement
        || supplementary_menu
        || workspace_submission
        || ecommerce
        || identity_access
        || inbox
        || projects
        || talent
        || benefits
        || account_security
        || commerce
        || executive_generate
        || executive_cancel
        || executive_jobs
        || commercial_owner_write
        || commercial_owner_read
        || manufacturing_owner_read
        || marketing_owner_read
        || assets_owner_read
        || organization_owner_write
        || pos_owner_write
        || customer_access
        || sales_review_counts
        || service_packages
        || platform_iam
        || field_work_roles
        || work_card_preferences
        || work_navigation
        || work_snapshot
        || work_summary
        || daily_plan
        || work_home_unread
        || work_intake
        || field_operations
        || field_support
        || field_collaboration
        || field_inbox_state
        || support_ticket
        || support_incident
        || support_session
        || support_sla
        || support_evidence
        || support_ticket_portal
        || support_attachment
        || inventory_availability
        || inventory_stock
        || stock_counts
        || organization_nodes
        || organization_setup
        || workflow_approvals
        || staff_api
        || handbook
        || learning
        || brand
        || branding
        || bank
        || generic_payment
        || finance_due_draft
        || finance_supplier_bill
        || finance_period_close
        || finance_workspace
        || finance_surface
        || finance_invoice_read
        || finance_opening_balances
        || finance_report
        || finance_money
        || finance_setup
        || finance_sales_invoice_create
        || finance_sales_invoice_edit
        || finance_sales_defaults
        || finance_sales_receipts
        || finance_invoice_runtime
        || finance_field_journal_flow
        || finance_invoice_post
        || finance_receipt_review
        || finance_post
        || finance_create
        || finance_edit
        || finance_reverse
        || service_read
        || service_parts_posting
        || service_parts_prerequisite
        || service_stock_setup
        || service_initial_count
        || service_reserve
        || field_files
        || field_attachment
        || field_attachment_bind
        || test_password_hash
        || bootstrap
        || directory_sign_in
        || directory_source
        || technology_directory
        || directory_connection)
        || !(test_password_hash
            || bootstrap
            || directory_sign_in
            || directory_source
            || directory_connection
            || account_mfa
            || account_join
            || account_work_context
            || time_preference
            || service_packages
            || platform_iam
            || field_work_roles
            || field_inbox_state
            || field_evidence
            || field_collaboration_write
            || collaboration_feed && request.method() == axum::http::Method::POST
            || field_operations
            || crm_command
            || crm_identity
            || crm_intake
            || marketing_command
            || support_ticket
            || support_incident
            || support_session
            || support_sla
            || support_evidence
            || authority_flow_preview
            || authority_catch_all
            || support_ticket_portal
            || support_attachment
            || organization_setup
            || workflow_approvals
            || handbook
            || learning
            || brand
            || bank
            || generic_payment
            || finance_due_draft
            || finance_supplier_bill
            || finance_period_close
            || finance_field_journal_flow
            || finance_invoice_post
            || finance_receipt_review
            || finance_post
            || finance_create
            || finance_edit
            || finance_reverse
            || finance_opening_balances
            || finance_setup
            || finance_money
            || finance_sales_invoice_create
            || finance_sales_invoice_edit
            || finance_sales_defaults
            || finance_sales_receipts
            || service_reserve
            || service_parts_posting
            || service_parts_prerequisite
            || service_stock_setup
            || service_initial_count
            || field_files
            || field_attachment
            || field_attachment_bind
            || generic_attachment_reads)
        || request.method() == axum::http::Method::POST
            && request.uri().path().ends_with("/customer-360/read-plan")
        || request.method() == axum::http::Method::GET
        || request.method() == axum::http::Method::HEAD;
    if !allowed {
        return Err(BoundaryDenial::NotFound);
    }
    Ok(())
}
pub(crate) async fn boundary(State(state): State<Arc<Boundary>>, request: Request, next: Next) -> Response {
    if let Err(denial) = validate_request(&state, &request) {
        return private(denial.into_response());
    }
    let Ok(permit) = state.permits.clone().try_acquire_owned() else {
        return private(rejected(
            StatusCode::SERVICE_UNAVAILABLE,
            "PRIVATE_API_BUSY",
        ));
    };
    let result = tokio::time::timeout(state.timeout, next.run(request)).await;
    drop(permit);
    private(result.unwrap_or_else(|_| {
        rejected(
            StatusCode::SERVICE_UNAVAILABLE,
            "PRIVATE_API_REQUEST_TIMEOUT",
        )
    }))
}
