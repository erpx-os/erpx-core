use erpx_commercial_product_ui::port::{
    CatalogError, CatalogPlan, ReviseInput, parse_workspace, revise_key,
};
use erpx_commercial_product_ui::screens::{
    ReviseIntent, ReviseView, amount_satang, plan_row, revise_view,
};

fn intent() -> ReviseIntent {
    let input = ReviseInput {
        expected_version: 3,
        reason: "Independent reviewed plan revision".to_owned(),
        plan_id: "priority".to_owned(),
        support_satang: 180_000,
        plan_revision: 1,
    };
    let key = revise_key(&input);
    ReviseIntent { input, key }
}

#[test]
fn revise_view_hides_form_without_manage_and_shows_when_ready() {
    assert_eq!(
        revise_view(false, Some(3), None, None, None),
        ReviseView::Hidden
    );
    assert_eq!(
        revise_view(true, Some(3), None, None, None),
        ReviseView::Ready
    );
}

#[test]
fn revise_view_without_account_version_is_read_only_not_editable() {
    assert_eq!(
        revise_view(true, None, None, None, None),
        ReviseView::NoAccount
    );
    assert_eq!(
        revise_view(false, None, None, None, None),
        ReviseView::Hidden
    );
    let wanted = intent();
    assert_eq!(
        revise_view(true, None, Some(&wanted), None, None),
        ReviseView::Sending
    );
}

#[test]
fn revise_view_tracks_sending_recorded_and_failed() {
    let wanted = intent();
    assert_eq!(
        revise_view(true, Some(3), Some(&wanted), None, None),
        ReviseView::Sending
    );
    let recorded = Ok(Some(wanted.key.clone()));
    assert_eq!(
        revise_view(true, Some(3), Some(&wanted), None, Some(&recorded)),
        ReviseView::Recorded
    );
    let failed = Err(CatalogError::Conflict("changed".into()));
    assert_eq!(
        revise_view(true, Some(3), Some(&wanted), None, Some(&failed)),
        ReviseView::Failed(CatalogError::Conflict("changed".into()))
    );
    let local = CatalogError::Invalid("bad amount".into());
    assert_eq!(
        revise_view(true, Some(3), Some(&wanted), Some(&local), None),
        ReviseView::Failed(local)
    );
}

#[test]
fn revise_view_stale_recorded_key_is_not_recorded_for_new_intent() {
    let wanted = intent();
    let mut stale_input = wanted.input.clone();
    stale_input.support_satang = 179_999;
    let stale_key = revise_key(&stale_input);
    assert_ne!(stale_key, wanted.key);
    let failed = ReviseView::Failed(CatalogError::Unavailable(
        "The catalog plan revision was not recorded. Refresh and try again.".into(),
    ));
    let stale_recorded = Ok(Some(stale_key));
    assert_eq!(
        revise_view(true, Some(3), Some(&wanted), None, Some(&stale_recorded)),
        failed
    );
    let no_record: Result<Option<String>, CatalogError> = Ok(None);
    assert_eq!(
        revise_view(true, Some(3), Some(&wanted), None, Some(&no_record)),
        failed
    );
}

#[test]
fn amount_satang_bounds() {
    assert_eq!(amount_satang("180000"), Some(180_000));
    assert_eq!(amount_satang(" 0 "), Some(0));
    assert_eq!(amount_satang("-1"), None);
    assert_eq!(amount_satang("10.5"), None);
    assert_eq!(amount_satang("100000001"), None);
    assert_eq!(amount_satang(""), None);
}

#[test]
fn plan_row_names_revision_price_and_effective_month() {
    let plan = CatalogPlan {
        id: "priority".into(),
        revision: 2,
        name: "Priority".into(),
        support_satang: 180_000,
        effective_month: "2026-02".into(),
    };
    assert_eq!(
        plan_row(&plan),
        "Priority · revision 2 · 180000 satang · effective 2026-02"
    );
}

#[test]
fn screen_and_port_use_native_revise_route() {
    let catalog = include_str!("../src/pages/catalog.rs");
    let plan_revision = include_str!("../src/plans/revise.rs");
    let facade = include_str!("../src/port.rs");
    let http = include_str!("../src/port/http.rs");
    let model = include_str!("../src/port/model.rs");
    assert!(catalog.contains("Publish dated plan revision"));
    assert!(plan_revision.contains("latest_revision(&workspace.plans, plan_id)"));
    assert!(catalog.contains("ReviseView::NoAccount"));
    assert!(catalog.contains(
        "No billing account is available for this workspace, so plan revisions cannot be published. Catalog plans are shown read-only."
    ));
    assert!(facade.contains("pub use http::HttpCatalogPort;"));
    assert!(facade.contains("pub use traits::{CatalogCommand, CatalogPort, CatalogQuery, Fut};"));
    assert!(http.contains("/api/v1/holdings/{}/billing{}"));
    assert!(http.contains("/plans/revise"));
    assert!(http.contains("idempotency-key"));
    assert!(plan_revision.contains("supportSatang"));
    assert!(model.contains("pub fn parse_workspace"));
}

#[test]
fn port_binds_held_company_scope_on_get_and_commands() {
    let http = include_str!("../src/port/http.rs");
    assert!(http.contains("legal_wire::scoped_headers"));
    assert!(http.contains("pub fn with_context(mut self, context: Context)"));
    assert!(http.contains("pub fn with_context_user"));
    assert!(http.contains("fn request_headers(&self)"));
    assert!(http.contains("Refresh the billing workspace, then try again."));
    assert!(http.contains("self.request_headers()?"));
    assert_eq!(http.matches("self.request_headers()?").count(), 2);
}

#[test]
fn catalog_port_facade_keeps_original_methods_and_object_safety() {
    use std::sync::Arc;

    use erpx_commercial_product_ui::port::{
        CatalogCommand, CatalogPort, CatalogQuery, CatalogWorkspace, Fut,
    };

    let traits = include_str!("../src/port/traits.rs");
    assert!(traits.contains("pub trait CatalogPort: Send + Sync {"));
    assert!(traits.contains("fn workspace<'a>(&'a self) -> Fut<'a, CatalogWorkspace>;"));
    assert!(traits.contains(
        "fn revise_plan<'a>(&'a self, input: &'a ReviseInput, key: &'a str) -> Fut<'a, ()>;"
    ));
    assert!(traits.contains("fn catalog_workspace<'a>(&'a self) -> Fut<'a, CatalogWorkspace>;"));
    assert!(traits.contains(
        "fn catalog_revise_plan<'a>(&'a self, input: &'a ReviseInput, key: &'a str) -> Fut<'a, ()>;"
    ));
    assert!(traits.contains("self.catalog_workspace()"));
    assert!(traits.contains("self.catalog_revise_plan(input, key)"));

    struct Direct;
    impl CatalogPort for Direct {
        fn workspace<'a>(&'a self) -> Fut<'a, CatalogWorkspace> {
            Box::pin(async move {
                Ok(CatalogWorkspace {
                    plans: Vec::new(),
                    account_version: None,
                    can_manage: false,
                })
            })
        }
        fn revise_plan<'a>(&'a self, _input: &'a ReviseInput, _key: &'a str) -> Fut<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }

    struct Split;
    impl CatalogQuery for Split {
        fn catalog_workspace<'a>(&'a self) -> Fut<'a, CatalogWorkspace> {
            Box::pin(async move {
                Ok(CatalogWorkspace {
                    plans: Vec::new(),
                    account_version: None,
                    can_manage: false,
                })
            })
        }
    }
    impl CatalogCommand for Split {
        fn catalog_revise_plan<'a>(
            &'a self,
            _input: &'a ReviseInput,
            _key: &'a str,
        ) -> Fut<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }

    let input = intent().input;
    let direct: Arc<dyn CatalogPort> = Arc::new(Direct);
    let _direct_workspace = direct.workspace();
    let _direct_revise = direct.revise_plan(&input, "key");

    let split = Split;
    let _split_workspace = split.catalog_workspace();
    let _split_revise = split.catalog_revise_plan(&input, "key");
    let _facade_workspace = split.workspace();
    let _facade_revise = split.revise_plan(&input, "key");
    let split_port: Arc<dyn CatalogPort> = Arc::new(Split);
    let _split_port_workspace = split_port.workspace();
}

#[test]
fn parse_workspace_grants_manage_only_to_platform_admin_context() {
    let template = r#"{"data":{"sandbox":true,"account":{"version":3},"plans":[]},"context":CTX}"#;
    for (context, want) in [
        (r#"{"platform":true,"role":"platform_admin"}"#, true),
        (r#"{"platform":false,"role":"platform_admin"}"#, false),
        (r#"{"platform":true,"role":"operator"}"#, false),
        (r#"{"role":"platform_admin"}"#, false),
        (r#"{"platform":true}"#, false),
    ] {
        let workspace = parse_workspace(&template.replace("CTX", context)).unwrap();
        assert_eq!(workspace.can_manage, want, "{context}");
        assert_eq!(workspace.account_version, Some(3));
    }
}

#[test]
fn revise_key_matches_trimmed_wire_reason_and_changes_with_each_field() {
    let base = intent().input;
    let key = revise_key(&base);
    for reason in [
        "  Independent reviewed plan revision  ",
        "\u{feff}Independent reviewed plan revision",
    ] {
        let mut retry = base.clone();
        retry.reason = reason.to_owned();
        assert_eq!(revise_key(&retry), key);
    }
    let mut by_version = base.clone();
    by_version.expected_version += 1;
    assert_ne!(revise_key(&by_version), key);
    let mut by_revision = base.clone();
    by_revision.plan_revision += 1;
    assert_ne!(revise_key(&by_revision), key);
    let mut by_amount = base.clone();
    by_amount.support_satang += 1;
    assert_ne!(revise_key(&by_amount), key);
    let mut by_plan = base.clone();
    by_plan.plan_id = "standard".to_owned();
    assert_ne!(revise_key(&by_plan), key);
    let mut by_reason = base.clone();
    by_reason.reason = "Another reviewed plan revision".to_owned();
    assert_ne!(revise_key(&by_reason), key);
}
