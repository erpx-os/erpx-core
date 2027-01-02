use std::collections::BTreeSet;

pub(crate) fn procurement_admits(method: &str, path: &str, audience: bool) -> bool {
    if !audience {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    match (method, segments.as_slice()) {
        (
            "GET",
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "procurement",
                "purchase-orders",
                order_id,
                "supplier-promises",
            ],
        ) if !order_id.is_empty() => true,
        (
            "GET" | "POST",
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "supplier-promises",
                order_id,
            ],
        ) if !order_id.is_empty() => true,
        (
            "GET" | "POST",
            ["", "api", "v1", "holdings", _, "supplier-bills", bill_id],
        ) if !bill_id.is_empty() => true,
        (
            "GET" | "POST",
            ["", "api", "v1", "holdings", _, "supplier-bills"],
        ) => true,
        (
            "GET" | "POST",
            ["", "api", "v1", "holdings", _, "procurement-rfqs", rfq_id],
        ) if !rfq_id.is_empty() => true,
        (
            "GET" | "POST",
            ["", "api", "v1", "holdings", _, "procurement-rfqs"],
        ) => true,
        _ => false,
    }
}
pub(crate) fn workspace_submission_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &BTreeSet<(String, String)>,
) -> bool {
    let segments: Vec<&str> = path.split('/').collect();
    match (method, segments.as_slice()) {
        (
            "POST",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "workspaces",
                workspace,
                "forms",
                form,
                "submissions",
            ],
        ) => {
            !slug.is_empty()
                && !workspace.is_empty()
                && !form.is_empty()
                && targets.contains(&(host.to_owned(), (*slug).to_owned()))
        }
        _ => false,
    }
}
pub(crate) fn generic_attachment_write_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &BTreeSet<(String, String)>,
) -> bool {
    let segments: Vec<&str> = path.split('/').collect();
    match (method, segments.as_slice()) {
        (
            "POST",
            ["", "api", "v1", "holdings", slug, "attachment-sets", id, "files"],
        ) => {
            !slug.is_empty()
                && !id.is_empty()
                && targets.contains(&(host.to_owned(), (*slug).to_owned()))
        }
        (
            "PUT",
            ["", "api", "v1", "holdings", slug, "uploads", id, "content"],
        ) => {
            !slug.is_empty()
                && !id.is_empty()
                && targets.contains(&(host.to_owned(), (*slug).to_owned()))
        }
        (
            "POST",
            ["", "api", "v1", "holdings", slug, "attachment-sets", id, "bind"],
        ) => {
            !slug.is_empty()
                && !id.is_empty()
                && targets.contains(&(host.to_owned(), (*slug).to_owned()))
        }
        _ => false,
    }
}
pub(crate) fn supplementary_menu_admits(method: &str, path: &str, audience: bool) -> bool {
    if !audience {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    match (method, segments.as_slice()) {
        (
            "GET",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "agent",
                "supplementary-menus",
                menu_id,
                "published",
            ],
        ) => !slug.is_empty() && !menu_id.is_empty(),
        (
            "GET",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "agent",
                "supplementary-menus",
                menu_id,
                "published",
                "workspace",
            ],
        ) => {
            !slug.is_empty()
                && !menu_id.is_empty()
                && menu_id.chars().count() <= 180
                && !menu_id.chars().any(char::is_control)
        }
        (
            "POST",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "agent",
                "supplementary-menus",
                menu_id,
                "pending-review",
                "decisions",
            ],
        ) => !slug.is_empty() && !menu_id.is_empty(),
        (
            "POST",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "agent",
                "supplementary-menus",
                menu_id,
                "submissions",
            ],
        ) => !slug.is_empty() && !menu_id.is_empty(),
        (
            "GET",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "agent",
                "supplementary-menus",
                menu_id,
                "submissions",
            ],
        ) => !slug.is_empty() && !menu_id.is_empty(),
        (
            "GET",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "agent",
                "supplementary-menus",
                menu_id,
                "submissions",
                "export",
            ],
        ) => !slug.is_empty() && !menu_id.is_empty(),
        (
            "POST",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "agent",
                "supplementary-menus",
                menu_id,
                "submissions",
                submission_id,
            ],
        ) => {
            !slug.is_empty()
                && !menu_id.is_empty()
                && menu_id.chars().count() <= 180
                && !menu_id.chars().any(char::is_control)
                && matches!(submission_id.parse::<i64>(), Ok(value) if value >= 1)
        }
        (
            "GET",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "agent",
                "supplementary-menus",
                menu_id,
                "pending-review",
            ],
        ) => !slug.is_empty() && !menu_id.is_empty(),
        (
            "GET",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "agent",
                "supplementary-menus",
                menu_id,
                "assessments",
            ],
        ) => !slug.is_empty() && !menu_id.is_empty(),
        (
            "POST",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "agent",
                "supplementary-menus",
                menu_id,
                "permission-impact",
            ],
        ) => !slug.is_empty() && !menu_id.is_empty(),
        (
            "GET",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "agent",
                "supplementary-menus",
                "published",
            ],
        ) => !slug.is_empty(),
        (
            "POST",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "agent",
                "supplementary-menus",
                "publish-initial",
            ],
        ) => !slug.is_empty(),
        (
            "POST",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "agent",
                "supplementary-menus",
                "publish",
            ],
        ) => !slug.is_empty(),
        (
            "POST",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "agent",
                "supplementary-menus",
                "generate",
            ],
        ) => !slug.is_empty(),
        (
            "POST",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "agent",
                "supplementary-menus",
                menu_id,
                "disable",
            ],
        ) => !slug.is_empty() && !menu_id.is_empty(),
        (
            "POST",
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "agent",
                "supplementary-menus",
                menu_id,
                "uninstall",
            ],
        ) => !slug.is_empty() && !menu_id.is_empty(),
        _ => false,
    }
}

#[cfg(test)]
mod procurement_gate_tests {
    use super::procurement_admits;

    #[test]
    fn rfq_collection_and_detail_admit_get_and_post() {
        assert!(procurement_admits("POST", "/api/v1/holdings/acme/procurement-rfqs", true));
        assert!(procurement_admits("POST", "/api/v1/holdings/acme/procurement-rfqs/rfq-1", true));
        assert!(procurement_admits("GET", "/api/v1/holdings/acme/procurement-rfqs", true));
        assert!(procurement_admits("GET", "/api/v1/holdings/acme/procurement-rfqs/rfq-1", true));
    }

    #[test]
    fn rfq_gate_stays_closed_without_audience_id_or_write_method() {
        assert!(!procurement_admits("POST", "/api/v1/holdings/acme/procurement-rfqs", false));
        assert!(!procurement_admits("POST", "/api/v1/holdings/acme/procurement-rfqs/rfq-1", false));
        assert!(!procurement_admits("POST", "/api/v1/holdings/acme/procurement-rfqs/", true));
        assert!(!procurement_admits("DELETE", "/api/v1/holdings/acme/procurement-rfqs", true));
        assert!(!procurement_admits("PUT", "/api/v1/holdings/acme/procurement-rfqs/rfq-1", true));
        assert!(!procurement_admits("POST", "/api/v1/holdings/acme/procurement-rfqs/rfq-1/offers", true));
    }

    #[test]
    fn existing_procurement_arms_are_preserved() {
        assert!(procurement_admits("POST", "/api/v1/holdings/acme/supplier-bills", true));
        assert!(procurement_admits("POST", "/api/v1/holdings/acme/supplier-bills/bill-1", true));
        assert!(procurement_admits("POST", "/api/v1/holdings/acme/supplier-promises/order-1", true));
        assert!(procurement_admits("GET", "/api/v1/holdings/acme/procurement/purchase-orders/order-1/supplier-promises", true));
        assert!(!procurement_admits("POST", "/api/v1/holdings/acme/procurement/purchase-orders/order-1/supplier-promises", true));
        assert!(!procurement_admits("POST", "/api/v1/holdings/acme/supplier-bills/bill-1", false));
        assert!(!procurement_admits("POST", "/api/v1/holdings/acme/unknown", true));
    }
}

#[cfg(test)]
mod generic_attachment_write_gate_tests {
    use super::generic_attachment_write_admits;
    use std::collections::BTreeSet;

    fn targets() -> BTreeSet<(String, String)> {
        BTreeSet::from([("acme.example.test".to_owned(), "acme".to_owned())])
    }

    #[test]
    fn exact_generic_reserve_and_upload_admit() {
        let targets = targets();
        assert!(generic_attachment_write_admits(
            "POST",
            "/api/v1/holdings/acme/attachment-sets/set-1/files",
            "acme.example.test",
            &targets,
        ));
        assert!(generic_attachment_write_admits(
            "PUT",
            "/api/v1/holdings/acme/uploads/up-1/content",
            "acme.example.test",
            &targets,
        ));
        assert!(generic_attachment_write_admits(
            "POST",
            "/api/v1/holdings/acme/attachment-sets/set-1/bind",
            "acme.example.test",
            &targets,
        ));
    }

    #[test]
    fn mismatched_host_slug_or_empty_targets_deny() {
        let targets = targets();
        let reserve = "/api/v1/holdings/acme/attachment-sets/set-1/files";
        let upload = "/api/v1/holdings/acme/uploads/up-1/content";
        assert!(!generic_attachment_write_admits(
            "POST",
            reserve,
            "northstar.example.test",
            &targets,
        ));
        assert!(!generic_attachment_write_admits(
            "PUT",
            upload,
            "northstar.example.test",
            &targets,
        ));
        assert!(!generic_attachment_write_admits(
            "POST",
            "/api/v1/holdings/northstar/attachment-sets/set-1/files",
            "acme.example.test",
            &targets,
        ));
        assert!(!generic_attachment_write_admits(
            "PUT",
            "/api/v1/holdings/northstar/uploads/up-1/content",
            "acme.example.test",
            &targets,
        ));
        assert!(!generic_attachment_write_admits(
            "POST",
            reserve,
            "acme.example.test",
            &BTreeSet::new(),
        ));
        assert!(!generic_attachment_write_admits(
            "PUT",
            upload,
            "acme.example.test",
            &BTreeSet::new(),
        ));
        let bind = "/api/v1/holdings/acme/attachment-sets/set-1/bind";
        assert!(!generic_attachment_write_admits(
            "POST",
            bind,
            "northstar.example.test",
            &targets,
        ));
        assert!(!generic_attachment_write_admits(
            "POST",
            "/api/v1/holdings/northstar/attachment-sets/set-1/bind",
            "acme.example.test",
            &targets,
        ));
        assert!(!generic_attachment_write_admits(
            "POST",
            bind,
            "acme.example.test",
            &BTreeSet::new(),
        ));
    }

    #[test]
    fn wrong_method_empty_id_and_extra_segments_deny() {
        let targets = targets();
        let host = "acme.example.test";
        for (method, path) in [
            ("GET", "/api/v1/holdings/acme/attachment-sets/set-1/files"),
            ("PUT", "/api/v1/holdings/acme/attachment-sets/set-1/files"),
            ("POST", "/api/v1/holdings/acme/uploads/up-1/content"),
            ("DELETE", "/api/v1/holdings/acme/uploads/up-1/content"),
            ("POST", "/api/v1/holdings/acme/attachment-sets//files"),
            ("PUT", "/api/v1/holdings/acme/uploads//content"),
            ("POST", "/api/v1/holdings//attachment-sets/set-1/files"),
            ("PUT", "/api/v1/holdings//uploads/up-1/content"),
            ("POST", "/api/v1/holdings/acme/attachment-sets/set-1/files/"),
            ("PUT", "/api/v1/holdings/acme/uploads/up-1/content/extra"),
            ("POST", "/api/v1/holdings/acme/attachment-sets/set-1/files/extra"),
            ("GET", "/api/v1/holdings/acme/attachment-sets/set-1/bind"),
            ("PUT", "/api/v1/holdings/acme/attachment-sets/set-1/bind"),
            ("POST", "/api/v1/holdings/acme/attachment-sets//bind"),
            ("POST", "/api/v1/holdings//attachment-sets/set-1/bind"),
            ("POST", "/api/v1/holdings/acme/attachment-sets/set-1/bind/"),
            ("POST", "/api/v1/holdings/acme/attachment-sets/set-1/bind/extra"),
        ] {
            assert!(
                !generic_attachment_write_admits(method, path, host, &targets),
                "{method} {path} {host}"
            );
        }
    }

    #[test]
    fn sibling_attachment_shapes_stay_outside_write_gate() {
        let targets = targets();
        let host = "acme.example.test";
        for (method, path) in [
            ("POST", "/api/v1/holdings/acme/attachment-sets"),
            ("GET", "/api/v1/holdings/acme/attachment-sets"),
            (
                "PUT",
                "/api/v1/holdings/acme/attachment-sets/set-1/uploads/up-1/content",
            ),
            ("POST", "/api/v1/holdings/acme/uploads"),
            ("POST", "/api/v1/holdings/acme/attachment-sets/set-1/links"),
        ] {
            assert!(
                !generic_attachment_write_admits(method, path, host, &targets),
                "{method} {path} {host}"
            );
        }
    }
}

#[cfg(test)]
mod supplementary_menu_gate_tests {
    use super::supplementary_menu_admits;

    #[test]
    fn published_and_review_decision_admit_with_audience() {
        assert!(supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/published", true));
        assert!(supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/published/workspace", true));
        assert!(supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/pending-review/decisions", true));
        assert!(supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions", true));
        assert!(supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions", true));
        assert!(supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions/export", true));
        assert!(supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions/7", true));
        assert!(supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/pending-review", true));
        assert!(supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/assessments", true));
        assert!(supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/publish-initial", true));
        assert!(supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/publish", true));
        assert!(supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/generate", true));
        assert!(supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/published", true));
        assert!(supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/disable", true));
        assert!(supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/uninstall", true));
        assert!(supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/permission-impact", true));
    }

    #[test]
    fn gate_stays_closed_without_audience_id_or_wrong_method() {
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/published", false));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/published/workspace", false));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/published/workspace", true));
        assert!(!supplementary_menu_admits("PUT", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/published/workspace", true));
        assert!(!supplementary_menu_admits("DELETE", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/published/workspace", true));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/published/workspace/extra", true));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus//published/workspace", true));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings//agent/supplementary-menus/menu-1/published/workspace", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/pending-review/decisions", false));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus//published", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings//agent/supplementary-menus/menu-1/pending-review/decisions", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/published", true));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/pending-review/decisions", true));
        assert!(!supplementary_menu_admits("DELETE", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/published", true));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/published/extra", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/pending-review", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions", false));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions", false));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions/export", false));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions/export", true));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions/export/extra", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus//submissions", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions/extra", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions/7", false));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions/7", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions/0", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions/-1", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions/99999999999999999999999999", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions/7/extra", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/submissions/", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus//submissions/7", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings//agent/supplementary-menus/menu-1/submissions/7", true));
        let long_menu = "m".repeat(181);
        assert!(!supplementary_menu_admits("GET", &format!("/api/v1/holdings/acme/agent/supplementary-menus/{long_menu}/published/workspace"), true));
        assert!(!supplementary_menu_admits("POST", &format!("/api/v1/holdings/acme/agent/supplementary-menus/{long_menu}/submissions/7"), true));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/publish", true));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/generate", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/publish", false));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/published", false));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/published", true));
        assert!(!supplementary_menu_admits("PUT", "/api/v1/holdings/acme/agent/supplementary-menus/published", true));
        assert!(!supplementary_menu_admits("DELETE", "/api/v1/holdings/acme/agent/supplementary-menus/published", true));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings//agent/supplementary-menus/published", true));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/published/extra", true));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/assessments", true));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/assessments", false));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus//assessments", true));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/assessments/extra", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/disable", false));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/uninstall", false));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/disable", true));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/uninstall", true));
        assert!(!supplementary_menu_admits("DELETE", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/disable", true));
        assert!(!supplementary_menu_admits("DELETE", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/uninstall", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus//disable", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus//uninstall", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings//agent/supplementary-menus/menu-1/disable", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings//agent/supplementary-menus/menu-1/uninstall", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/disable/extra", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/uninstall/extra", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/permission-impact", false));
        assert!(!supplementary_menu_admits("GET", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/permission-impact", true));
        assert!(!supplementary_menu_admits("PUT", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/permission-impact", true));
        assert!(!supplementary_menu_admits("DELETE", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/permission-impact", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings//agent/supplementary-menus/menu-1/permission-impact", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus//permission-impact", true));
        assert!(!supplementary_menu_admits("POST", "/api/v1/holdings/acme/agent/supplementary-menus/menu-1/permission-impact/extra", true));
    }
}
