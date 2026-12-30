use erpx_commercial_product_ui::port::{CatalogError, CatalogPlan, ReviseInput, revise_key};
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
    let screens = include_str!("../src/screens.rs");
    let port = include_str!("../src/port.rs");
    assert!(screens.contains("Publish dated plan revision"));
    assert!(screens.contains("latest_revision(&workspace.plans, plan_id)"));
    assert!(screens.contains("ReviseView::NoAccount"));
    assert!(screens.contains(
        "No billing account is available for this workspace, so plan revisions cannot be published. Catalog plans are shown read-only."
    ));
    assert!(port.contains("/api/v1/holdings/{}/billing{}"));
    assert!(port.contains("/plans/revise"));
    assert!(port.contains("idempotency-key"));
    assert!(port.contains("supportSatang"));
}

#[test]
fn port_binds_held_company_scope_on_get_and_commands() {
    let port = include_str!("../src/port.rs");
    assert!(port.contains("legal_wire::scoped_headers"));
    assert!(port.contains("pub fn with_context(mut self, context: Context)"));
    assert!(port.contains("pub fn with_context_user"));
    assert!(port.contains("fn request_headers(&self)"));
    assert!(port.contains("Refresh the billing workspace, then try again."));
    assert!(port.contains("self.request_headers()?"));
    assert_eq!(port.matches("self.request_headers()?").count(), 2);
}
