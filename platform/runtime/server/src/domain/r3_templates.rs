//! R3 native-read templates mounted by composition but routed three ways.
//!
//! Census for `integration.r3.next-api-native-reads`: every Axum route in
//! the R3 slice (Agent governance/workspace/assistant, People Payroll
//! summary/runs) classified by how the dev gateway reaches it.
//! - `R3_PIN`: browser-gateway pin entries in
//!   `scripts/local/native-api-paths.json` (`holdingPaths`), pin order.
//! - `R3_DIRECT`: the `agents` direct holding resource (`scripts/local/
//!   native-cutover-routes.ts`, admin app, GET/HEAD/POST), bypassing the pin.
//! - `R3_TRANSPORT`: server-side direct native transport only (the People
//!   Payroll native client calls the native API base directly); no browser
//!   gateway route. Paths are the exact Axum templates (`{group_id}`).
//!
//! Matching reuses `gateway_native_templates::gw_template_matches`.

use super::gateway_native_templates::gw_template_matches;

/// One holding-relative `(method, path)` template, pin/Axum spelling.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct R3Template {
    pub method: &'static str,
    pub path: &'static str,
}

const fn t(method: &'static str, path: &'static str) -> R3Template {
    R3Template { method, path }
}

/// Pinned browser-gateway templates, in pin-file order (11).
pub const R3_PIN: &[R3Template] = &[
    t("GET", "people/payroll/summary"),
    t("GET", "people/payroll/runs"),
    t("POST", "people/payroll/runs"),
    t("GET", "people/payroll/runs/{id}"),
    t("POST", "people/payroll/runs/{id}/calculate"),
    t("POST", "people/payroll/runs/{id}/cancel"),
    t("POST", "people/payroll/runs/{id}/post"),
    t("POST", "people/payroll/runs/{id}/approve"),
    t("GET", "assistant"),
    t("POST", "assistant"),
    t("POST", "agent/workspace-read"),
];

/// `agents` direct holding resource templates (2); absent from the pin.
pub const R3_DIRECT: &[R3Template] = &[t("GET", "agents"), t("POST", "agents")];

/// Direct-transport-only templates (3); absent from the pin and the
/// direct-resource list. `runs-page` has no browser caller found.
pub const R3_TRANSPORT: &[R3Template] = &[
    t("GET", "people/payroll/runs-page"),
    t("GET", "people/payroll/work-rows"),
    t("POST", "people/payroll/groups/{group_id}/schedule"),
];

fn hit(list: &[R3Template], method: &str, path: &str) -> bool {
    list.iter()
        .any(|x| x.method == method && gw_template_matches(x.path, path))
}

/// True when `path` is a pinned R3 browser-gateway route for `method`.
pub fn r3_pin_is_native(method: &str, path: &str) -> bool {
    hit(R3_PIN, method, path)
}

/// True when `path` is the R3 `agents` direct holding resource for `method`.
pub fn r3_direct_is_native(method: &str, path: &str) -> bool {
    hit(R3_DIRECT, method, path)
}

/// True when `path` is an R3 direct-transport-only route for `method`.
pub fn r3_transport_is_native(method: &str, path: &str) -> bool {
    hit(R3_TRANSPORT, method, path)
}

/// Expand `R3_PIN` into gateway env entries for one holding host, mirroring
/// `expandNativeApiPaths` (no prefixes or platform entries in this slice).
pub fn r3_pin_expand(hostname: &str, slug: &str) -> Vec<String> {
    R3_PIN
        .iter()
        .map(|x| format!("{hostname}|{}|/api/v1/holdings/{slug}/{}", x.method, x.path))
        .collect()
}
