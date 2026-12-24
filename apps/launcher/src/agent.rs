use std::sync::Arc;

use dioxus::prelude::*;
use erpx_agent_product_ui::{HttpMenuEditorPort, MenuEditor, MenuEditorPort};

use crate::select::{Gate, gate};

#[derive(Clone)]
struct Port(Arc<dyn MenuEditorPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn with_selector_header(
    mut headers: Vec<(String, String)>,
    held: Option<&erpx_client::Context>,
    stored: Option<String>,
) -> Vec<(String, String)> {
    let company = held
        .map(|context| context.company().to_owned())
        .or_else(|| stored.filter(|value| crate::select::valid_company_selector(value)));
    if let Some(company) = company {
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("x-erpx-requested-company"))
        {
            headers.push(("x-erpx-requested-company".to_owned(), company));
        }
    }
    headers
}

fn scope_key(context: &erpx_client::Context) -> String {
    fn push(out: &mut String, value: &str) {
        out.push_str(&value.len().to_string());
        out.push(':');
        out.push_str(value);
        out.push(';');
    }
    let mut out = String::new();
    push(&mut out, context.company());
    push(&mut out, context.assignment());
    push(&mut out, &context.revision().to_string());
    push(&mut out, &context.assignment_version().to_string());
    out
}

fn route_key(scope: &Scope, tick: u64) -> String {
    fn push(out: &mut String, value: &str) {
        out.push_str(&value.len().to_string());
        out.push(':');
        out.push_str(value);
        out.push(';');
    }
    fn push_opt(out: &mut String, value: Option<&str>) {
        match value {
            Some(value) => push(out, value),
            None => out.push_str("-;"),
        }
    }
    fn push_digest(out: &mut String, value: &str) {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in value.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        out.push_str(&format!("{hash:016x};"));
    }
    let mut out = String::new();
    push(&mut out, &tick.to_string());
    push(&mut out, &scope.base);
    push(&mut out, &scope.slug);
    push_opt(&mut out, scope.user.as_deref());
    push_opt(&mut out, scope.context.branch());
    push_opt(&mut out, scope.context.department());
    push_opt(&mut out, scope.context.module());
    push_opt(&mut out, scope.context.destination());
    push(&mut out, &scope.headers.len().to_string());
    for (name, value) in &scope.headers {
        push(&mut out, name);
        push(&mut out, value);
    }
    match scope.context.proof() {
        Some(proof) => push_digest(&mut out, proof),
        None => out.push_str("-;"),
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Scope {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    user: Option<String>,
    context: erpx_client::Context,
}

fn port_scope(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: &erpx_client::Context,
    user: Option<&str>,
) -> Scope {
    Scope {
        base: base.to_owned(),
        slug: slug.to_owned(),
        headers: headers.to_vec(),
        user: user.map(str::to_owned),
        context: context.clone(),
    }
}

fn workspace_actor(scope: &Scope) -> Option<(&erpx_client::Context, &str)> {
    let actor = scope.user.as_deref().filter(|actor| {
        !actor.trim().is_empty() && actor.trim() == *actor && actor.len() <= 256
    })?;
    Some((&scope.context, actor))
}

#[component]
fn EditorView(port: Port, slug: String) -> Element {
    MenuEditor(port.0, slug)
}

#[component]
pub fn AgentStandalone() -> Element {
    let stand = crate::select::stand("AGENT");
    let fallback = crate::select::context("AGENT");
    let (live, held_user, denied) = crate::select::use_bound_context(&stand);
    let held_context = crate::select::resolve_context(live, fallback, denied)
        .ok()
        .flatten();
    let route_tick = crate::select::use_route_tick();
    let opened = gate(held_context);
    let scoped = match &opened {
        Gate::Open(context) => Some(port_scope(
            &stand.base,
            &stand.slug,
            &with_selector_header(
                stand.headers.clone(),
                Some(context),
                crate::select::company_selector(),
            ),
            context,
            held_user.as_deref(),
        )),
        Gate::SignInRequired => None,
    };
    let mut memo = use_signal({
        let scoped = scoped.clone();
        move || (scoped, None::<Arc<dyn MenuEditorPort>>)
    });
    let Gate::Open(context) = opened else {
        return rsx! {
            div { class: "me-root",
                section { class: "me-card", aria_label: "Agent sign in required",
                    h2 { "Sign in required" }
                    p { class: "me-muted", "Sign in and choose a company workspace to open Agent." }
                }
            }
        };
    };
    let scope = scoped.expect("open gate carries a port scope");
    let current = memo.read().clone();
    if current.0.as_ref() != Some(&scope) || current.1.is_none() {
        let mut fresh = HttpMenuEditorPort::new(
            stand.base.clone(),
            stand.slug.clone(),
            scope.headers.clone(),
            erpx_ui::live_transport(),
        );
        if let Some((actor_context, actor)) = workspace_actor(&scope) {
            fresh = fresh.with_workspace_actor(actor_context.clone(), actor);
        }
        let built: Arc<dyn MenuEditorPort> = Arc::new(fresh);
        memo.set((Some(scope.clone()), Some(built)));
    }
    let port = memo.read().clone().1.expect("memoized agent port");
    let slug = stand.slug;
    let key = format!("{}|{}", scope_key(&context), route_key(&scope, route_tick));
    rsx! {
        EditorView { key: "{key}", port: Port(port), slug: slug }
    }
}

#[cfg(test)]
mod tests {
    use super::{Gate, gate, port_scope, route_key, scope_key, with_selector_header, workspace_actor};

    #[test]
    fn gate_requires_a_live_context_and_open_carries_the_four_stamps() {
        assert_eq!(gate(None), Gate::SignInRequired);
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let Gate::Open(open) = gate(Some(context)) else {
            panic!("held context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
    }

    #[test]
    fn selector_header_prefers_the_held_company_and_falls_back_to_the_stored_selector() {
        let held =
            erpx_client::Context::new("co-beacon", "as-7", 4, 2, None, None).expect("context");
        assert_eq!(
            with_selector_header(Vec::new(), Some(&held), Some("co-acme".to_owned())),
            vec![(
                "x-erpx-requested-company".to_owned(),
                "co-beacon".to_owned()
            )]
        );
        assert_eq!(
            with_selector_header(Vec::new(), None, Some("co-beacon".to_owned())),
            vec![(
                "x-erpx-requested-company".to_owned(),
                "co-beacon".to_owned()
            )]
        );
        assert_eq!(with_selector_header(Vec::new(), None, None), Vec::new());
        assert_eq!(
            with_selector_header(Vec::new(), None, Some("bad\nco".to_owned())),
            Vec::new()
        );
    }

    #[test]
    fn selector_header_never_duplicates_an_existing_requested_company() {
        let held =
            erpx_client::Context::new("co-beacon", "as-7", 4, 2, None, None).expect("context");
        let existing = vec![("X-ERPX-Requested-Company".to_owned(), "co-acme".to_owned())];
        assert_eq!(
            with_selector_header(existing.clone(), Some(&held), None),
            existing
        );
    }

    #[test]
    fn denied_or_contested_context_never_opens_editor() {
        let ctx = |company: &str, assignment: &str, revision: u64, version: u64| {
            erpx_client::Context::new(company, assignment, revision, version, None, None)
                .expect("context")
        };
        let live = ctx("co-acme", "as-7", 4, 2);
        let fallback = ctx("co-acme", "as-7", 4, 2);
        assert_eq!(gate(None), Gate::SignInRequired);
        for denied in [
            crate::select::resolve_context(Some(live.clone()), Some(fallback.clone()), true)
                .ok()
                .flatten(),
            crate::select::resolve_context(None, Some(fallback.clone()), true)
                .ok()
                .flatten(),
            crate::select::resolve_context(Some(live.clone()), None, true)
                .ok()
                .flatten(),
            crate::select::resolve_context(None, None, true)
                .ok()
                .flatten(),
        ] {
            assert_eq!(gate(denied), Gate::SignInRequired);
        }
        for contested in [
            ctx("co-other", "as-7", 4, 2),
            ctx("co-acme", "as-9", 4, 2),
            ctx("co-acme", "as-7", 5, 2),
            ctx("co-acme", "as-7", 4, 3),
        ] {
            let mismatched =
                crate::select::resolve_context(Some(live.clone()), Some(contested.clone()), false)
                    .ok()
                    .flatten();
            assert_eq!(gate(mismatched), Gate::SignInRequired);
            let flipped =
                crate::select::resolve_context(Some(contested.clone()), Some(live.clone()), false)
                    .ok()
                    .flatten();
            assert_eq!(gate(flipped), Gate::SignInRequired);
        }
        let scoped = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        for contested in [
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
        ] {
            let mismatched =
                crate::select::resolve_context(Some(scoped.clone()), Some(contested), false)
                    .ok()
                    .flatten();
            assert_eq!(gate(mismatched), Gate::SignInRequired);
        }
        let scoped_agreed =
            crate::select::resolve_context(Some(scoped.clone()), Some(scoped), false)
                .ok()
                .flatten();
        assert!(matches!(gate(scoped_agreed), Gate::Open(_)));
        let agreed =
            crate::select::resolve_context(Some(live.clone()), Some(fallback.clone()), false)
                .ok()
                .flatten();
        assert!(matches!(gate(agreed), Gate::Open(_)));
        let fallback_only =
            crate::select::resolve_context(None, Some(fallback), false)
                .ok()
                .flatten();
        assert!(matches!(gate(fallback_only), Gate::Open(_)));
        let live_only = crate::select::resolve_context(Some(live), None, false)
            .ok()
            .flatten();
        assert!(matches!(gate(live_only), Gate::Open(_)));
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_agent_fetch() {
        let source = include_str!("agent.rs");
        let start = source.find("pub fn AgentStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        assert_eq!(
            mount.matches("crate::select::use_bound_context(&stand)").count(),
            1
        );
        assert!(mount.contains(
            "let (live, held_user, denied) = crate::select::use_bound_context(&stand);"
        ));
        assert!(!mount.contains("crate::select::live_context"));
        assert!(!mount.contains("live_context(&stand.base"));
        assert!(!source[..start].contains("fn live_context"));
        assert!(!source[..start].contains("fn company_selector"));
        assert!(!mount.contains(".or(fallback)"));
        assert_eq!(mount.matches("use_signal").count(), 1);
        assert!(mount.contains("held_user.as_deref()"));
        let fallback_at = mount
            .find("crate::select::context(\"AGENT\")")
            .expect("fallback");
        let resolve_at = mount
            .find("crate::select::resolve_context(live, fallback, denied)")
            .expect("resolve");
        assert!(mount.contains(".ok()\n        .flatten()"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let header_at = mount.find("with_selector_header(").expect("selector header");
        let company_at = mount
            .find("crate::select::company_selector()")
            .expect("company selector");
        let port = mount.find("HttpMenuEditorPort::new").expect("port");
        let scope_at = mount.find("scope_key(&context)").expect("scope key");
        let view = mount.find("EditorView").expect("view");
        let memo_at = mount.find("use_signal").expect("port memo");
        let gate_return_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let build_at = mount
            .find("current.0.as_ref() != Some(&scope)")
            .expect("scope check");
        assert!(fallback_at < boot && boot < resolve_at);
        assert!(boot < resolve_at && resolve_at < gate_at);
        assert!(gate_at < header_at && header_at < company_at && company_at < port);
        assert!(gate_at < port && port < scope_at && scope_at < view);
        assert!(gate_at < memo_at && memo_at < gate_return_at);
        assert!(memo_at < build_at && build_at < port);
        assert!(mount.contains("key: \"{key}\""));
        assert!(mount.contains("Sign in required"));
        assert!(source.contains("MenuEditor(port.0, slug)"));
        let helper = source.find("fn scope_key").expect("scope helper");
        let helper_body = &source[helper..start];
        assert!(helper_body.contains("context.company()"));
        assert!(helper_body.contains("context.assignment()"));
        assert!(helper_body.contains("context.revision()"));
        assert!(helper_body.contains("context.assignment_version()"));
    }

    #[test]
    fn second_window_route_keeps_its_own_stamps_on_the_shared_editor() {
        let ctx = |company: &str, assignment: &str| {
            erpx_client::Context::new(company, assignment, 4, 2, None, None).expect("context")
        };
        let first = ctx("co-acme", "as-7");
        let second = ctx("co-beacon", "as-9");
        let contested =
            crate::select::resolve_context(Some(second.clone()), Some(first.clone()), false)
                .ok()
                .flatten();
        assert_eq!(gate(contested), Gate::SignInRequired);
        let agreed =
            crate::select::resolve_context(Some(second.clone()), Some(second.clone()), false)
                .ok()
                .flatten();
        let Gate::Open(open) = gate(agreed) else {
            panic!("agreed second window must open");
        };
        assert_eq!(open.company(), "co-beacon");
        assert_eq!(open.assignment(), "as-9");
        assert_eq!(
            with_selector_header(Vec::new(), Some(&open), Some("co-acme".to_owned())),
            vec![(
                "x-erpx-requested-company".to_owned(),
                "co-beacon".to_owned()
            )]
        );
        assert_ne!(scope_key(&first), scope_key(&second));
    }

    #[test]
    fn scope_key_changes_on_any_core_stamp_change() {
        let ctx = |company: &str, assignment: &str, revision: u64, version: u64| {
            erpx_client::Context::new(company, assignment, revision, version, None, None)
                .expect("context")
        };
        let base = ctx("co-acme", "as-7", 4, 2);
        assert_eq!(scope_key(&base), "7:co-acme;4:as-7;1:4;1:2;");
        assert_eq!(scope_key(&base), scope_key(&ctx("co-acme", "as-7", 4, 2)));
        assert_ne!(scope_key(&base), scope_key(&ctx("co-other", "as-7", 4, 2)));
        assert_ne!(scope_key(&base), scope_key(&ctx("co-acme", "as-9", 4, 2)));
        assert_ne!(scope_key(&base), scope_key(&ctx("co-acme", "as-7", 5, 2)));
        assert_ne!(scope_key(&base), scope_key(&ctx("co-acme", "as-7", 4, 3)));
    }

    #[test]
    fn port_scope_stable_until_user_header_or_context_changes() {
        let ctx =
            |company: &str, assignment: &str, revision: u64, version: u64, branch: Option<&str>| {
                erpx_client::Context::new(
                    company,
                    assignment,
                    revision,
                    version,
                    branch.map(str::to_owned),
                    Some("ops".to_owned()),
                )
                .expect("context")
            };
        let context = ctx("co-acme", "as-7", 4, 2, Some("main"));
        let headers = vec![(
            "x-erpx-requested-company".to_owned(),
            "co-acme".to_owned(),
        )];
        let first = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-1"),
        );
        assert_eq!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-2")
            )
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &headers, &context, None)
        );
        let other_headers = vec![(
            "x-erpx-requested-company".to_owned(),
            "co-beacon".to_owned(),
        )];
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &other_headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &[], &context, Some("u-1"))
        );
        assert_ne!(
            first,
            port_scope(
                "https://api.example.test",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "beacon",
                &headers,
                &context,
                Some("u-1")
            )
        );
        for changed in [
            ctx("co-other", "as-7", 4, 2, Some("main")),
            ctx("co-acme", "as-9", 4, 2, Some("main")),
            ctx("co-acme", "as-7", 5, 2, Some("main")),
            ctx("co-acme", "as-7", 4, 3, Some("main")),
            ctx("co-acme", "as-7", 4, 2, Some("east")),
            ctx("co-acme", "as-7", 4, 2, None),
        ] {
            assert_ne!(
                first,
                port_scope(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1")
                )
            );
        }
        let branched = ctx("co-acme", "as-7", 4, 2, Some("east"));
        assert_eq!(scope_key(&context), scope_key(&branched));
        for changed in [
            context.clone().with_module("ops"),
            context.clone().with_destination("ops"),
            context.clone().with_proof("proof-b"),
        ] {
            assert_ne!(
                first,
                port_scope(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1")
                )
            );
        }
    }

    #[test]
    fn standalone_mount_binds_verified_scope_actor_and_fails_closed_without_one() {
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let headers = vec![(
            "x-erpx-requested-company".to_owned(),
            "co-acme".to_owned(),
        )];
        let scoped = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-1"),
        );
        let (bound_context, actor) = workspace_actor(&scoped).expect("verified actor");
        assert_eq!(bound_context, &context);
        assert_eq!(actor, "u-1");
        for absent in [None, Some(""), Some("  ")] {
            let unbound = port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                absent,
            );
            assert_eq!(workspace_actor(&unbound), None);
            assert_ne!(scoped, unbound);
        }
        for padded in [" u-1", "u-1 ", "u-1\t"] {
            let unbound = port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some(padded),
            );
            assert_eq!(workspace_actor(&unbound), None);
            assert_ne!(scoped, unbound);
        }
        let oversized = "u".repeat(257);
        let unbound = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some(oversized.as_str()),
        );
        assert_eq!(workspace_actor(&unbound), None);
        let exact_limit = "u".repeat(256);
        let bounded = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some(exact_limit.as_str()),
        );
        assert_eq!(workspace_actor(&bounded).expect("actor").1, exact_limit.as_str());
        let switched = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-2"),
        );
        assert_ne!(scoped, switched);
        assert_eq!(workspace_actor(&switched).expect("actor").1, "u-2");
        for changed in [
            context.clone().with_module("sales"),
            context.clone().with_destination("sales"),
            erpx_client::Context::new("co-beacon", "as-7", 4, 2, None, None)
                .expect("context"),
        ] {
            let rescoped = port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &changed,
                Some("u-1"),
            );
            assert_ne!(scoped, rescoped);
            assert_eq!(workspace_actor(&rescoped).expect("actor").0, &changed);
        }
        let source = include_str!("agent.rs");
        let start = source.find("pub fn AgentStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let build_at = mount
            .find("current.0.as_ref() != Some(&scope)")
            .expect("scope check");
        let port_at = mount.find("HttpMenuEditorPort::new").expect("port");
        let bind_at = mount.find("workspace_actor(&scope)").expect("actor lookup");
        let call_at = mount.find(".with_workspace_actor(").expect("actor bind");
        assert_eq!(mount.matches(".with_workspace_actor(").count(), 1);
        assert!(build_at < port_at && port_at < bind_at && bind_at < call_at);
        assert!(mount.contains("if let Some((actor_context, actor)) = workspace_actor(&scope)"));
        assert!(mount.contains("fresh.with_workspace_actor(actor_context.clone(), actor)"));
        assert!(!mount[call_at..].contains("held_user"));
        let helper = source.find("fn workspace_actor").expect("actor helper");
        let helper_body = &source[helper..start];
        assert!(helper_body.contains("scope.user.as_deref()"));
        assert!(helper_body.contains("&scope.context"));
        assert!(helper_body.contains("!actor.trim().is_empty()"));
    }

    #[test]
    fn route_tick_and_screen_change_invalidate_detail_state() {
        let ctx = |branch: Option<&str>| {
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                branch.map(str::to_owned),
                Some("ops".to_owned()),
            )
            .expect("context")
        };
        let headers = vec![(
            "x-erpx-requested-company".to_owned(),
            "co-acme".to_owned(),
        )];
        let main = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &ctx(Some("main")),
            Some("u-1"),
        );
        assert_eq!(route_key(&main, 3), route_key(&main, 3));
        assert_ne!(route_key(&main, 3), route_key(&main, 4));
        let east = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &ctx(Some("east")),
            Some("u-1"),
        );
        assert_eq!(scope_key(&main.context), scope_key(&east.context));
        assert_ne!(route_key(&main, 3), route_key(&east, 3));
        let other_user = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &ctx(Some("main")),
            Some("u-2"),
        );
        assert_ne!(route_key(&main, 3), route_key(&other_user, 3));
        let module = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &ctx(Some("main")).with_module("sales"),
            Some("u-1"),
        );
        assert_ne!(route_key(&main, 3), route_key(&module, 3));
        let source = include_str!("agent.rs");
        let start = source.find("pub fn AgentStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert_eq!(mount.matches("crate::select::use_route_tick()").count(), 1);
        let tick_at = mount
            .find("crate::select::use_route_tick()")
            .expect("route tick");
        let gate_return_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let port_at = mount.find("HttpMenuEditorPort::new").expect("port");
        assert!(tick_at < gate_return_at && gate_return_at < port_at);
        assert!(mount.contains("route_key(&scope, route_tick)"));
        assert!(mount.contains("key: \"{key}\""));
    }

    #[test]
    fn company_change_keys_never_collide_across_pipe_boundaries() {
        let first_context = erpx_client::Context::new(
            "a|b",
            "c",
            4,
            2,
            Some("x".to_owned()),
            None,
        )
        .expect("context");
        let second_context = erpx_client::Context::new(
            "a",
            "b|c",
            4,
            2,
            Some("b".to_owned()),
            Some("x".to_owned()),
        )
        .expect("context");
        assert_ne!(
            scope_key(&first_context),
            scope_key(&second_context)
        );
        let headers = vec![(
            "x-erpx-requested-company".to_owned(),
            "a|b".to_owned(),
        )];
        let first = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &first_context,
            Some("u-1"),
        );
        let second_headers = vec![(
            "x-erpx-requested-company".to_owned(),
            "a".to_owned(),
        )];
        let second = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &second_headers,
            &second_context.clone(),
            Some("u-1"),
        );
        assert_ne!(route_key(&first, 3), route_key(&second, 3));
        let reproofed = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &first_context.clone().with_proof("proof-b"),
            Some("u-1"),
        );
        let proved = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &first_context.with_proof("proof-a"),
            Some("u-1"),
        );
        assert_ne!(route_key(&proved, 3), route_key(&reproofed, 3));
        let other_headers = vec![("cookie".to_owned(), "bb".to_owned())];
        let cookie_first = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &other_headers,
            &second_context,
            Some("u-1"),
        );
        let cookie_second = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &vec![("cookie".to_owned(), "aa".to_owned())],
            &second_context,
            Some("u-1"),
        );
        assert_ne!(
            route_key(&cookie_first, 3),
            route_key(&cookie_second, 3)
        );
    }
}
