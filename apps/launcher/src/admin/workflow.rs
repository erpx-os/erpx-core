use std::sync::Arc;

use dioxus::prelude::*;
use erpx_ui::graph_editor::{GraphDocumentView, GraphEditor};
use erpx_ui::graph_preview::{
    GraphPreview, GraphPreviewPort, GraphPreviewPortHandle, GraphRevision, PreviewAuthority,
};

mod codec;
mod publication;

fn mix(hash: &mut u64, value: &str) {
    for byte in (value.len() as u64)
        .to_le_bytes()
        .into_iter()
        .chain(value.bytes())
    {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

fn scope_of(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    product: &str,
    workflow: &str,
    context: &erpx_client::Context,
) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for value in [
        base,
        slug,
        product,
        workflow,
        context.company(),
        context.assignment(),
    ] {
        mix(&mut hash, value);
    }
    mix(&mut hash, &context.revision().to_string());
    mix(&mut hash, &context.assignment_version().to_string());
    for value in [
        context.branch(),
        context.department(),
        context.module(),
        context.destination(),
        context.proof(),
    ] {
        match value {
            Some(value) => {
                mix(&mut hash, "\u{1}");
                mix(&mut hash, value);
            }
            None => mix(&mut hash, "\u{0}"),
        }
    }
    let mut sorted: Vec<(String, String)> = headers.to_vec();
    sorted.sort();
    mix(&mut hash, &sorted.len().to_string());
    for (name, value) in &sorted {
        mix(&mut hash, name);
        mix(&mut hash, value);
    }
    format!("wf-{hash:x}")
}

fn draft_key(
    base: &str,
    slug: &str,
    product: &str,
    workflow: &str,
    context: &erpx_client::Context,
) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for value in [
        base,
        slug,
        product,
        workflow,
        context.company(),
        context.assignment(),
    ] {
        mix(&mut hash, value);
    }
    for value in [
        context.branch(),
        context.department(),
        context.module(),
        context.destination(),
    ] {
        match value {
            Some(value) => {
                mix(&mut hash, "\u{1}");
                mix(&mut hash, value);
            }
            None => mix(&mut hash, "\u{0}"),
        }
    }
    format!("wf-draft-{hash:x}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Draft {
    key: String,
    candidate: Option<GraphDocumentView>,
    previous: Option<GraphRevision>,
    dirty: bool,
}

fn prev_of(rev: &GraphRevision) -> Option<GraphRevision> {
    (rev.version > 0).then(|| rev.clone())
}

fn prev_before(rev: &GraphRevision, current: u64) -> Option<GraphRevision> {
    (rev.version > 0 && rev.version < current).then(|| rev.clone())
}

fn draft_get<'a>(drafts: &'a [Draft], key: &str) -> Option<&'a Draft> {
    drafts.iter().find(|held| held.key == key)
}

fn draft_put(drafts: &mut Vec<Draft>, mut next: Draft) {
    if next.previous.as_ref().is_some_and(|rev| rev.version == 0) {
        next.previous = None;
    }
    if let Some(slot) = drafts.iter_mut().find(|held| held.key == next.key) {
        *slot = next;
    } else {
        drafts.push(next);
    }
}

fn other_dirty(drafts: &[Draft], key: &str) -> bool {
    drafts.iter().any(|held| held.key != key && held.dirty)
}

fn store(draft: &mut Signal<Vec<Draft>>, next: Draft) {
    let mut held = draft.peek().clone();
    draft_put(&mut held, next);
    draft.set(held);
}

fn view_width() -> u32 {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|window| window.inner_width().ok())
            .and_then(|value| value.as_f64())
            .map(|value| value.max(0.0) as u32)
            .filter(|width| *width > 0)
            .unwrap_or(erpx_ui::WIDE_MIN_WIDTH)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        erpx_ui::WIDE_MIN_WIDTH
    }
}

pub fn editor(
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    product: String,
    workflow: String,
    context: erpx_client::Context,
) -> Element {
    let scope = scope_of(&base, &slug, &headers, &product, &workflow, &context);
    rsx! {
        Wrap {
            scope: scope,
            base: base,
            slug: slug,
            headers: headers,
            product: product,
            workflow: workflow,
            context: context,
        }
    }
}

#[component]
fn Wrap(
    scope: String,
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    product: String,
    workflow: String,
    context: erpx_client::Context,
) -> Element {
    let stable = draft_key(&base, &slug, &product, &workflow, &context);
    let draft = use_signal(Vec::<Draft>::new);
    rsx! {
        Host {
            key: "{scope}",
            scope: scope,
            base: base,
            slug: slug,
            headers: headers,
            product: product,
            workflow: workflow,
            context: context,
            draft: draft,
            draft_key: stable,
        }
    }
}

#[component]
fn Host(
    scope: String,
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    product: String,
    workflow: String,
    context: erpx_client::Context,
    draft: Signal<Vec<Draft>>,
    draft_key: String,
) -> Element {
    let graph_id = format!("{product}/{workflow}");
    let mut epoch = use_signal(|| 0u64);
    let client = use_signal({
        let base = base.clone();
        let slug = slug.clone();
        let headers = headers.clone();
        let product = product.clone();
        let workflow = workflow.clone();
        let context = context.clone();
        move || {
            match publication::GraphClient::new(base, slug, headers, product, workflow, context)
            {
                Ok(client) => (Some(Arc::new(client)), None::<String>),
                Err(error) => (None, Some(error)),
            }
        }
    });
    let restored = draft_get(&draft.peek().clone(), &draft_key).cloned();
    let init_previous = restored
        .as_ref()
        .and_then(|held| held.previous.as_ref())
        .and_then(|rev| prev_of(rev));
    let init_candidate = restored.as_ref().and_then(|held| held.candidate.clone());
    let init_dirty = restored.as_ref().is_some_and(|held| held.dirty);
    let mut published = use_signal(|| None::<GraphRevision>);
    let mut previous = use_signal(move || init_previous);
    let mut candidate = use_signal(move || init_candidate);
    let mut draft_dirty = use_signal(move || init_dirty);
    let mut stale_retry = use_signal(|| None::<u64>);
    let mut can_pub = use_signal(|| false);
    let mut seeded = use_signal(|| None::<(String, u64)>);
    let mut seed_error = use_signal(|| None::<String>);
    let loaded = use_resource({
        let scope = scope.clone();
        move || {
            let now = *epoch.read();
            let held = client.read().0.clone();
            let scope = scope.clone();
            async move {
                let result = match held {
                    Some(client) => client.load(),
                    None => Err("graph publication client unavailable".to_owned()),
                };
                (scope, now, result)
            }
        }
    });
    use_effect({
        let graph_id = graph_id.clone();
        let scope = scope.clone();
        let draft_key = draft_key.clone();
        move || {
            let got = loaded.read().clone();
            let Some((tag_scope, tag_epoch, result)) = got else {
                return;
            };
            if tag_scope != scope || tag_epoch != *epoch.read() {
                return;
            }
            if seeded.peek().as_ref() == Some(&(tag_scope.clone(), tag_epoch)) {
                return;
            }
            seeded.set(Some((tag_scope, tag_epoch)));
            let (revision, allowed) = match result {
                Ok(value) => value,
                Err(error) => {
                    can_pub.set(false);
                    seed_error.set(Some(error));
                    return;
                }
            };
            if revision.graph_id != graph_id {
                can_pub.set(false);
                seed_error.set(Some(
                    "graph publication scope mismatch: reload before reading or writing"
                        .to_owned(),
                ));
                return;
            }
            let published_now = published.peek().clone();
            match published_now {
                None => {
                    if previous.peek().as_ref().is_some_and(|prior| {
                        prior.version == 0 || prior.version >= revision.version
                    }) {
                        previous.set(None);
                    }
                    published.set(Some(revision.clone()));
                    if candidate.peek().is_none() {
                        candidate.set(Some(revision.document.clone()));
                        draft_dirty.set(false);
                    }
                    seed_error.set(None);
                    store(
                        &mut draft,
                        Draft {
                            key: draft_key.clone(),
                            candidate: candidate.peek().clone(),
                            previous: previous.peek().clone(),
                            dirty: *draft_dirty.peek(),
                        },
                    );
                }
                Some(current)
                    if revision.version == current.version
                        && revision.document == current.document =>
                {
                    stale_retry.set(None);
                    seed_error.set(None);
                }
                Some(current) if revision.version > current.version => {
                    let dirty = candidate
                        .peek()
                        .as_ref()
                        .is_some_and(|doc| *doc != current.document);
                    previous.set(prev_of(&current));
                    published.set(Some(revision.clone()));
                    if !dirty {
                        candidate.set(Some(revision.document.clone()));
                    }
                    draft_dirty.set(
                        candidate
                            .peek()
                            .as_ref()
                            .is_some_and(|doc| *doc != revision.document),
                    );
                    seed_error.set(None);
                    store(
                        &mut draft,
                        Draft {
                            key: draft_key.clone(),
                            candidate: candidate.peek().clone(),
                            previous: previous.peek().clone(),
                            dirty: *draft_dirty.peek(),
                        },
                    );
                }
                Some(current) if revision.version < current.version => {
                    if stale_retry.peek().as_ref() == Some(&current.version) {
                        can_pub.set(false);
                        seed_error.set(Some(
                            "published revision changed elsewhere: reload before reading or writing"
                                .to_owned(),
                        ));
                        return;
                    }
                    stale_retry.set(Some(current.version));
                    can_pub.set(false);
                    seeded.set(None);
                    seed_error.set(None);
                    let next = epoch.peek().wrapping_add(1);
                    epoch.set(next);
                    return;
                }
                Some(_) => {
                    can_pub.set(false);
                    seed_error.set(Some(
                        "published revision changed elsewhere: reload before reading or writing"
                            .to_owned(),
                    ));
                    return;
                }
            }
            can_pub.set(allowed);
        }
    });
    let held = client.read().clone();
    if let Some(error) = held.1.clone() {
        return rsx! {
            div { class: "admin-root",
                section { class: "admin-card", aria_label: "Workflow graph unavailable",
                    h2 { class: "admin-h2", "Workflow graph unavailable" }
                    p { class: "admin-muted", role: "alert", "{error}" }
                }
            }
        };
    }
    let got = loaded.read().clone();
    match got {
        None if published.peek().is_none() => {
            return rsx! {
                div { class: "admin-root",
                    section { class: "admin-card", aria_label: "Workflow graph loading",
                        h2 { class: "admin-h2", "Workflow graph" }
                        p { class: "admin-muted", "Loading…" }
                    }
                }
            };
        }
        Some((_, _, Err(error))) if published.peek().is_none() => {
            return rsx! {
                div { class: "admin-root",
                    section { class: "admin-card", aria_label: "Workflow graph unavailable",
                        h2 { class: "admin-h2", "Workflow graph unavailable" }
                        p { class: "admin-muted", role: "alert", "{error}" }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            onclick: move |_| {
                                seeded.set(None);
                                seed_error.set(None);
                                let next = epoch.peek().wrapping_add(1);
                                epoch.set(next);
                            },
                            "Check again"
                        }
                    }
                }
            };
        }
        _ => {}
    }
    let (Some(published_rev), Some(candidate_doc), Some(held_client)) = (
        published.read().clone(),
        candidate.read().clone(),
        held.0.clone(),
    ) else {
        if let Some(message) = seed_error.read().clone() {
            return rsx! {
                div { class: "admin-root",
                    section { class: "admin-card", aria_label: "Workflow graph unavailable",
                        h2 { class: "admin-h2", "Workflow graph unavailable" }
                        p { class: "admin-muted", role: "alert", "{message}" }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            onclick: move |_| {
                                seeded.set(None);
                                seed_error.set(None);
                                let next = epoch.peek().wrapping_add(1);
                                epoch.set(next);
                            },
                            "Check again"
                        }
                    }
                }
            };
        }
        return rsx! {
            div { class: "admin-root",
                section { class: "admin-card", aria_label: "Workflow graph loading",
                    h2 { class: "admin-h2", "Workflow graph" }
                    p { class: "admin-muted", "Loading…" }
                }
            }
        };
    };
    let allowed = *can_pub.read();
    let authority = if allowed {
        PreviewAuthority::Publisher
    } else {
        PreviewAuthority::Viewer
    };
    let version = published_rev.version;
    let prior = previous
        .read()
        .clone()
        .and_then(|rev| prev_before(&rev, version))
        .filter(|rev| rev.graph_id == graph_id);
    let px = view_width();
    let receipt_graph = graph_id.clone();
    let receipt_key = draft_key.clone();
    let change_key = draft_key.clone();
    let role_line = if allowed {
        "Your role can publish this graph."
    } else {
        "Read only: publishing is unavailable for your role."
    };
    rsx! {
        div { class: "admin-root",
            section { class: "admin-card", aria_label: "Workflow graph",
                h2 { class: "admin-h2", "{product} / {workflow}" }
                p { class: "admin-muted", "Published revision v{version}" }
                p { class: "admin-muted", "{role_line}" }
                if other_dirty(&draft.peek().clone(), &draft_key) {
                    p { class: "admin-muted", role: "alert", "Unsaved edits in another work context are preserved. Switch back to that context to continue them." }
                }
                if let Some(message) = seed_error.read().clone() {
                    p { class: "admin-muted", role: "alert", "{message}" }
                    button {
                        class: "fx-btn fx-btn-ghost",
                        r#type: "button",
                        onclick: move |_| {
                            seeded.set(None);
                            seed_error.set(None);
                            let next = epoch.peek().wrapping_add(1);
                            epoch.set(next);
                        },
                        "Check again"
                    }
                }
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    onclick: move |_| {
                        seeded.set(None);
                        seed_error.set(None);
                        let next = epoch.peek().wrapping_add(1);
                        epoch.set(next);
                    },
                    "Reload published revision"
                }
                GraphEditor {
                    document: candidate_doc.clone(),
                    can_edit: allowed,
                    preview_width: px,
                    on_change: Some(Callback::new(move |doc: GraphDocumentView| {
                        let dirty = published
                            .peek()
                            .as_ref()
                            .is_some_and(|rev| doc != rev.document);
                        draft_dirty.set(dirty);
                        store(
                            &mut draft,
                            Draft {
                                key: change_key.clone(),
                                candidate: Some(doc.clone()),
                                previous: previous.peek().clone(),
                                dirty,
                            },
                        );
                        candidate.set(Some(doc));
                    })),
                }
                GraphPreview {
                    published: published_rev.clone(),
                    previous: prior,
                    candidate: candidate_doc.clone(),
                    authority,
                    port: GraphPreviewPortHandle(held_client.clone() as Arc<dyn GraphPreviewPort>),
                    on_published: Some(Callback::new(move |revision: GraphRevision| {
                        if revision.graph_id != receipt_graph {
                            return;
                        }
                        let Some(old) = published.peek().clone() else {
                            return;
                        };
                        if revision.version <= old.version {
                            return;
                        }
                        previous.set(prev_of(&old));
                        published.set(Some(revision.clone()));
                        candidate.set(Some(revision.document.clone()));
                        draft_dirty.set(false);
                        store(
                            &mut draft,
                            Draft {
                                key: receipt_key.clone(),
                                candidate: Some(revision.document.clone()),
                                previous: prev_of(&old),
                                dirty: false,
                            },
                        );
                    })),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    fn held(proof: Option<&str>) -> erpx_client::Context {
        let context =
            erpx_client::Context::new("acme", "assignment", 1, 1, None, None).expect("context");
        match proof {
            Some(proof) => context.with_proof(proof.to_owned()),
            None => context,
        }
    }

    #[test]
    fn scope_binds_session_and_proof_without_exposing_them() {
        let headers = vec![("cookie".to_owned(), "session-secret".to_owned())];
        let first = super::scope_of(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            "finance",
            "invoice-approval",
            &held(Some("proof-secret")),
        );
        let rotated = vec![("cookie".to_owned(), "session-rotated".to_owned())];
        let second = super::scope_of(
            "http://127.0.0.1:3100",
            "acme",
            &rotated,
            "finance",
            "invoice-approval",
            &held(Some("proof-secret")),
        );
        assert_ne!(first, second);
        let reproved = super::scope_of(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            "finance",
            "invoice-approval",
            &held(Some("proof-rotated")),
        );
        assert_ne!(first, reproved);
        let unproved = super::scope_of(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            "finance",
            "invoice-approval",
            &held(None),
        );
        assert_ne!(first, unproved);
        assert_eq!(
            first,
            super::scope_of(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                "finance",
                "invoice-approval",
                &held(Some("proof-secret")),
            )
        );
        assert!(!first.contains("secret"));
        assert!(!first.contains("session"));
    }

    #[test]
    fn scope_ignores_header_order() {
        let forward = vec![
            ("cookie".to_owned(), "session-secret".to_owned()),
            ("x-trace".to_owned(), "trace-1".to_owned()),
        ];
        let reversed = vec![
            ("x-trace".to_owned(), "trace-1".to_owned()),
            ("cookie".to_owned(), "session-secret".to_owned()),
        ];
        let context = held(Some("proof-secret"));
        assert_eq!(
            super::scope_of(
                "http://127.0.0.1:3100",
                "acme",
                &forward,
                "finance",
                "approve",
                &context
            ),
            super::scope_of(
                "http://127.0.0.1:3100",
                "acme",
                &reversed,
                "finance",
                "approve",
                &context
            )
        );
    }

    #[test]
    fn draft_key_ignores_volatile_stamps_but_binds_graph_scope() {
        let first = super::draft_key(
            "http://127.0.0.1:3100",
            "acme",
            "finance",
            "approve",
            &held(Some("proof-one")),
        );
        let rotated = erpx_client::Context::new("acme", "assignment", 2, 9, None, None)
            .expect("context")
            .with_proof("proof-two".to_owned());
        assert_eq!(
            first,
            super::draft_key(
                "http://127.0.0.1:3100",
                "acme",
                "finance",
                "approve",
                &rotated
            )
        );
        assert_ne!(
            first,
            super::draft_key(
                "http://127.0.0.1:3100",
                "acme",
                "finance",
                "payroll",
                &held(Some("proof-one"))
            )
        );
        let other_company = erpx_client::Context::new("other", "assignment", 1, 1, None, None)
            .expect("context")
            .with_proof("proof-one".to_owned());
        assert_ne!(
            first,
            super::draft_key(
                "http://127.0.0.1:3100",
                "acme",
                "finance",
                "approve",
                &other_company
            )
        );
        assert!(!first.contains("proof"));
    }

    fn doc() -> super::GraphDocumentView {
        super::GraphDocumentView {
            schema_version: erpx_ui::graph_editor::GRAPH_SCHEMA_VERSION,
            nodes: Vec::new(),
            edges: Vec::new(),
        }
    }

    #[test]
    fn prev_excludes_unpublished_and_current_versions() {
        let v0 = super::GraphRevision::new("finance/approve", 0, doc());
        let v1 = super::GraphRevision::new("finance/approve", 1, doc());
        assert_eq!(super::prev_of(&v0), None);
        assert_eq!(super::prev_before(&v0, 1), None);
        assert_eq!(super::prev_before(&v1, 1), None);
        assert_eq!(super::prev_before(&v1, 2), Some(v1.clone()));
        assert_eq!(super::prev_of(&v1), Some(v1));
    }

    #[test]
    fn drafts_keep_each_context_key_and_strip_v0_previous() {
        let v0 = super::GraphRevision::new("finance/approve", 0, doc());
        let mut drafts = Vec::new();
        super::draft_put(
            &mut drafts,
            super::Draft {
                key: "ctx-a".to_owned(),
                candidate: Some(doc()),
                previous: Some(v0),
                dirty: true,
            },
        );
        super::draft_put(
            &mut drafts,
            super::Draft {
                key: "ctx-b".to_owned(),
                candidate: None,
                previous: None,
                dirty: false,
            },
        );
        let kept = super::draft_get(&drafts, "ctx-a").expect("draft a");
        assert!(kept.dirty);
        assert_eq!(kept.previous, None);
        assert!(super::other_dirty(&drafts, "ctx-b"));
        assert!(!super::other_dirty(&drafts, "ctx-a"));
        super::draft_put(
            &mut drafts,
            super::Draft {
                key: "ctx-b".to_owned(),
                candidate: Some(doc()),
                previous: None,
                dirty: false,
            },
        );
        assert!(super::draft_get(&drafts, "ctx-a").is_some_and(|held| held.dirty));
        assert_eq!(drafts.len(), 2);
    }

    #[test]
    fn draft_key_differs_by_branch() {
        let plain = held(None);
        let branched = erpx_client::Context::new(
            "acme",
            "assignment",
            1,
            1,
            Some("north".to_owned()),
            None,
        )
        .expect("context");
        assert_ne!(
            super::draft_key(
                "http://127.0.0.1:3100",
                "acme",
                "finance",
                "approve",
                &plain
            ),
            super::draft_key(
                "http://127.0.0.1:3100",
                "acme",
                "finance",
                "approve",
                &branched
            )
        );
    }
}
