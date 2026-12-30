fn people_admitted(
    targets: &std::collections::BTreeSet<(String, String)>,
    host: &str,
    slug: &str,
) -> bool {
    targets.contains(&(host.to_owned(), slug.to_owned()))
}

fn people_segments(path: &str) -> Vec<&str> {
    path.split('/').collect()
}

pub fn people_tail_reads_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    let parts = people_segments(path);
    let tail = match parts.as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            (method == "GET" || method == "POST")
                && people_admitted(targets, host, slug)
                && match (method, rest) {
                    ("GET", ["pay-groups", id, "schedule"]) => !id.is_empty(),
                    ("GET", ["summary"]) => true,
                    ("GET", ["payroll", "thai-configuration"]) => true,
                    ("GET", ["payroll", "posting-options"]) => true,
                    ("GET", ["payroll", "cost-assignments", id]) => !id.is_empty(),
                    ("GET", ["payroll", "runs", id, "review-file"]) => !id.is_empty(),
                    ("GET", ["payroll", "runs", id, "liabilities"]) => !id.is_empty(),
                    ("GET", ["payments", "batches", id, "file"]) => !id.is_empty(),
                    ("POST", ["payroll", "thai-profiles"]) => true,
                    ("POST", ["payroll", "thai-profiles", id, "decision"]) => !id.is_empty(),
                    _ => false,
                }
        }
        _ => false,
    };
    tail
}

pub fn people_money_reads_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "GET" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    ["payroll", "payslips"] => true,
                    ["payroll", "payslips", id] => !id.is_empty(),
                    ["payroll", "payslips", id, "export"] => !id.is_empty(),
                    ["payroll", "runs", id, "payslips"] => !id.is_empty(),
                    ["payroll", "advances"] => true,
                    ["payroll", "recoveries"] => true,
                    ["payroll", "recoveries", id, "agreement"] => !id.is_empty(),
                    _ => false,
                }
        }
        _ => false,
    }
}

pub fn people_deferred_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "GET" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    [id] => !id.is_empty(),
                    ["payroll", "runs", id, "readiness"] => !id.is_empty(),
                    ["payroll", "runs", id, "other-liabilities"] => !id.is_empty(),
                    _ => false,
                }
        }
        _ => false,
    }
}

pub fn people_country_packs_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match (method, rest) {
                    ("GET", ["country-packs"]) => true,
                    ("POST", ["country-packs"]) => true,
                    ("POST", ["country-packs", id, "transition"]) => !id.is_empty(),
                    _ => false,
                }
        }
        _ => false,
    }
}

pub fn people_catchall_reads_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "GET" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && matches!(rest, ["hire-handoffs"] | ["templates"])
        }
        _ => false,
    }
}

/// A6 lifecycle read (GET people/lifecycle).
pub fn people_lifecycle_read_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "GET" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug) && matches!(rest, ["lifecycle"])
        }
        _ => false,
    }
}

/// A10 organization readiness (GET people/organization/readiness).
pub fn people_organization_readiness_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "GET" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && matches!(rest, ["organization", "readiness"])
        }
        _ => false,
    }
}

/// People access reads (GET people/access[/tree|/entries|/objects/{id}|/compare]).
pub fn people_access_reads_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "GET" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    ["access"] | ["access", "tree"] | ["access", "entries"] => true,
                    ["access", "objects", id] => !id.is_empty(),
                    ["access", "compare"] => true,
                    _ => false,
                }
        }
        _ => false,
    }
}

/// Front catch-all ingress (GET|POST|PUT /api/v1/front/{holding}/{company}/{app}/{*rest}).
pub fn front_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if !matches!(method, "GET" | "POST" | "PUT") {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "front", slug, _company, _app, ..] => {
            people_admitted(targets, host, slug)
        }
        _ => false,
    }
}

/// Table B run writes (POST): payroll/runs/{id}/adjustments,
/// payroll/runs/{id}/adjustment-edit, payroll/runs/{id}/corrections,
/// payroll/corrections/{id}/decide, payroll/runs/{id}/submit-review,
/// payroll/runs/{id}/export-review,
/// payroll/runs/{id}/accounting-preview.
pub fn people_run_writes_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "POST" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    ["payroll", "runs", id, "adjustments"] => !id.is_empty(),
                    ["payroll", "runs", id, "adjustment-edit"] => !id.is_empty(),
                    ["payroll", "runs", id, "corrections"] => !id.is_empty(),
                    ["payroll", "corrections", id, "decide"] => !id.is_empty(),
                    ["payroll", "runs", id, "submit-review"] => !id.is_empty(),
                    ["payroll", "runs", id, "export-review"] => !id.is_empty(),
                    ["payroll", "runs", id, "accounting-preview"] => !id.is_empty(),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// Table B lifecycle writes (POST): lifecycle/placements/{id}/cancel,
/// lifecycle/cases/{id}/cancel, lifecycle/rehire, lifecycle/settings.
pub fn people_lifecycle_writes_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "POST" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    ["lifecycle", "placements", id, "cancel"] => !id.is_empty(),
                    ["lifecycle", "cases", id, "cancel"] => !id.is_empty(),
                    ["lifecycle", "rehire"] => true,
                    ["lifecycle", "settings"] => true,
                    _ => false,
                }
        }
        _ => false,
    }
}

/// Table B lifecycle cases (POST): lifecycle/placements/{preview,
/// draft,submit}, placements/batch/{preview,submit},
/// cases/{preview,draft,submit}, tasks/{id}/complete.
pub fn people_lifecycle_cases_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "POST" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    ["lifecycle", "placements", "preview"] => true,
                    ["lifecycle", "placements", "draft"] => true,
                    ["lifecycle", "placements", "submit"] => true,
                    ["lifecycle", "placements", "batch", "preview"] => true,
                    ["lifecycle", "placements", "batch", "submit"] => true,
                    ["lifecycle", "cases", "preview"] => true,
                    ["lifecycle", "cases", "draft"] => true,
                    ["lifecycle", "cases", "submit"] => true,
                    ["lifecycle", "tasks", id, "complete"] => !id.is_empty(),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// Table B hire consume (POST): hire-handoffs, hire-handoffs/consume.
pub fn people_hire_consume_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "POST" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && matches!(rest, ["hire-handoffs"] | ["hire-handoffs", "consume"])
        }
        _ => false,
    }
}

/// D28–D34 core writes (POST): people, engagements,
/// engagements/{id}/pay-group, engagements/{id}/transition,
/// compensation, compensation/{id}/transition, pay-groups.
/// NOTE overlap discipline: `people/people` here vs deferred GET
/// `people/{id}` — methods differ (POST vs GET), both arms needed.
pub fn people_core_writes_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "POST" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    ["people"] => true,
                    ["engagements"] => true,
                    ["engagements", id, "pay-group"] => !id.is_empty(),
                    ["engagements", id, "transition"] => !id.is_empty(),
                    ["compensation"] => true,
                    ["compensation", id, "transition"] => !id.is_empty(),
                    ["pay-groups"] => true,
                    _ => false,
                }
        }
        _ => false,
    }
}

/// D40–D43 time entries (POST): time-entries, time-entries/{id},
/// time-entries/{id}/reject, time-entries/{id}/approve.
pub fn people_time_entries_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "POST" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    ["time-entries"] => true,
                    ["time-entries", id] => !id.is_empty(),
                    ["time-entries", id, "reject"] => !id.is_empty(),
                    ["time-entries", id, "approve"] => !id.is_empty(),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// D47–D50 recoveries (POST): payroll/runs/{id}/recoveries,
/// payroll/recoveries/{id}/{consent,review,recognize}.
pub fn people_recoveries_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "POST" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    ["payroll", "runs", id, "recoveries"] => !id.is_empty(),
                    ["payroll", "recoveries", id, "consent"] => !id.is_empty(),
                    ["payroll", "recoveries", id, "review"] => !id.is_empty(),
                    ["payroll", "recoveries", id, "recognize"] => !id.is_empty(),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// D1–D7 posting prerequisites (POST): payroll/posting-prerequisites/
/// {confirmations,charts,accounts,periods,rates},
/// payroll/runs/{id}/final-pay-cancellation (pin already present),
/// payroll/runs/{id}/issue-payslips.
pub fn people_posting_prerequisites_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match (method, rest) {
                    ("POST", ["payroll", "posting-prerequisites", "confirmations"]) => true,
                    ("POST", ["payroll", "posting-prerequisites", "charts"]) => true,
                    ("POST", ["payroll", "posting-prerequisites", "accounts"]) => true,
                    ("POST", ["payroll", "posting-prerequisites", "periods"]) => true,
                    ("POST", ["payroll", "posting-prerequisites", "rates"]) => true,
                    ("POST", ["payroll", "runs", id, "final-pay-cancellation"]) => !id.is_empty(),
                    ("POST", ["payroll", "runs", id, "issue-payslips"]) => !id.is_empty(),
                    ("GET", ["payroll", "posting-prerequisites"]) => true,
                    ("GET", ["payroll", "runs", id, "final-pay-cancellation"]) => !id.is_empty(),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// D8–D17 lifecycle extras (POST): templates/{publish,preview,adopt},
/// lifecycle/packages/{preview,draft,publish},
/// lifecycle/position/{preview,bind},
/// lifecycle/cases/{id}/request-access,
/// lifecycle/tasks/{id}/final-pay.
pub fn people_lifecycle_extras_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "POST" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    ["templates", "publish"] => true,
                    ["templates", "preview"] => true,
                    ["templates", "adopt"] => true,
                    ["lifecycle", "packages", "preview"] => true,
                    ["lifecycle", "packages", "draft"] => true,
                    ["lifecycle", "packages", "publish"] => true,
                    ["lifecycle", "position", "preview"] => true,
                    ["lifecycle", "position", "bind"] => true,
                    ["lifecycle", "cases", id, "request-access"] => !id.is_empty(),
                    ["lifecycle", "tasks", id, "final-pay"] => !id.is_empty(),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// D19–D22 org writes (POST): organization/levels/{id}/default-leave,
/// organization/acceptance/{submit,review,revoke}.
pub fn people_org_writes_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "POST" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    ["organization", "levels", id, "default-leave"] => !id.is_empty(),
                    ["organization", "acceptance", "submit"] => true,
                    ["organization", "acceptance", "review"] => true,
                    ["organization", "acceptance", "revoke"] => true,
                    _ => false,
                }
        }
        _ => false,
    }
}

/// D23–D27 directory access (POST): directory/{person}/invite,
/// directory/{person}/invitations/{id}/{retry,revoke},
/// directory/{person}/{grant,revoke}.
pub fn people_directory_access_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "POST" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    ["directory", person, "invite"] => !person.is_empty(),
                    ["directory", person, "invitations", id, "retry"] => {
                        !person.is_empty() && !id.is_empty()
                    }
                    ["directory", person, "invitations", id, "revoke"] => {
                        !person.is_empty() && !id.is_empty()
                    }
                    ["directory", person, "grant"] => !person.is_empty(),
                    ["directory", person, "revoke"] => !person.is_empty(),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// D18 org drafts (POST): organization/drafts,
/// organization/drafts/{id}/{save,discard,rebase,preview,submit,
/// continue}. (Falsy-body active read is slice-internal dispatch,
/// not a separate template.)
pub fn people_org_drafts_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "POST" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    ["organization", "drafts"] => true,
                    ["organization", "drafts", id, "save"] => !id.is_empty(),
                    ["organization", "drafts", id, "discard"] => !id.is_empty(),
                    ["organization", "drafts", id, "rebase"] => !id.is_empty(),
                    ["organization", "drafts", id, "preview"] => !id.is_empty(),
                    ["organization", "drafts", id, "submit"] => !id.is_empty(),
                    ["organization", "drafts", id, "continue"] => !id.is_empty(),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// D44–D46 account mappings (POST): payroll/pay-groups/{id}/
/// account-mappings, payroll/cost-assignments/{id}/verify,
/// payroll/account-mappings/{id}/approve.
pub fn people_account_mappings_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "POST" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    ["payroll", "pay-groups", id, "account-mappings"] => !id.is_empty(),
                    ["payroll", "cost-assignments", id, "verify"] => !id.is_empty(),
                    ["payroll", "account-mappings", id, "approve"] => !id.is_empty(),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// D55, D56 advances (POST): payroll/advances,
/// payroll/advances/{id}/decide. (GET payroll/advances is the
/// money-reads arm above — method distinguishes them.)
pub fn people_advances_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "POST" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    ["payroll", "advances"] => true,
                    ["payroll", "advances", id, "decide"] => !id.is_empty(),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// D57–D62 payment batches (POST): payments/batches,
/// payments/batches/{id}/{retry,approve,export,confirm,
/// import-result}. (GET payments/batches/{id}/file is tail-reads.)
pub fn people_payment_batches_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "POST" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    ["payments", "batches"] => true,
                    ["payments", "batches", id, "retry"] => !id.is_empty(),
                    ["payments", "batches", id, "approve"] => !id.is_empty(),
                    ["payments", "batches", id, "export"] => !id.is_empty(),
                    ["payments", "batches", id, "confirm"] => !id.is_empty(),
                    ["payments", "batches", id, "import-result"] => !id.is_empty(),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// D51–D54 other remittances (POST): payroll/runs/{id}/
/// other-remittances, .../other-remittances/bank-evidence,
/// .../bank-evidence/ignore, payroll/runs/{id}/remit.
pub fn people_other_remittances_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    if method != "POST" {
        return false;
    }
    match people_segments(path).as_slice() {
        ["", "api", "v1", "holdings", slug, "people", rest @ ..] => {
            people_admitted(targets, host, slug)
                && match rest {
                    ["payroll", "runs", id, "other-remittances"] => !id.is_empty(),
                    ["payroll", "runs", id, "other-remittances", "bank-evidence"] => !id.is_empty(),
                    [
                        "payroll",
                        "runs",
                        id,
                        "other-remittances",
                        "bank-evidence",
                        "ignore",
                    ] => !id.is_empty(),
                    ["payroll", "runs", id, "remit"] => !id.is_empty(),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// Combined term for the PDA `allowed` chain (paste form):
/// `|| people_tail_reads || people_money_reads || people_deferred
/// || people_country_packs || people_catchall_reads
/// || people_run_writes || people_lifecycle_writes
/// || people_lifecycle_cases || people_hire_consume
/// || people_core_writes || people_time_entries || people_recoveries
/// || people_posting_prerequisites || people_lifecycle_extras
/// || people_org_writes || people_directory_access
/// || people_org_drafts || people_account_mappings
/// || people_advances || people_payment_batches
/// || people_other_remittances`
/// (each `people_<group>` = the `*_admits(...)` body above evaluated
/// in the PDA fn's scope). Add each term only with its mount+pin
/// family, mirroring the existing incremental `people_roster` terms.
#[allow(clippy::too_many_arguments)]
pub fn people_catchall_family_admits(
    method: &str,
    path: &str,
    host: &str,
    targets: &std::collections::BTreeSet<(String, String)>,
) -> bool {
    people_tail_reads_admits(method, path, host, targets)
        || people_money_reads_admits(method, path, host, targets)
        || people_deferred_admits(method, path, host, targets)
        || people_country_packs_admits(method, path, host, targets)
        || people_catchall_reads_admits(method, path, host, targets)
        || people_run_writes_admits(method, path, host, targets)
        || people_lifecycle_writes_admits(method, path, host, targets)
        || people_lifecycle_cases_admits(method, path, host, targets)
        || people_hire_consume_admits(method, path, host, targets)
        || people_core_writes_admits(method, path, host, targets)
        || people_time_entries_admits(method, path, host, targets)
        || people_recoveries_admits(method, path, host, targets)
        || people_posting_prerequisites_admits(method, path, host, targets)
        || people_lifecycle_extras_admits(method, path, host, targets)
        || people_org_writes_admits(method, path, host, targets)
        || people_directory_access_admits(method, path, host, targets)
        || people_org_drafts_admits(method, path, host, targets)
        || people_account_mappings_admits(method, path, host, targets)
        || people_advances_admits(method, path, host, targets)
        || people_payment_batches_admits(method, path, host, targets)
        || people_other_remittances_admits(method, path, host, targets)
}
