use axum::Router;

pub fn transit_browser_bundle_router(
    root: std::path::PathBuf,
    forms_hosts: &[(String, String)],
) -> Result<Router, &'static str> {
    super::local_web_bundle_router(root, forms_hosts)
}
