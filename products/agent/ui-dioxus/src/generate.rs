use crate::port::{
    DECISIONS, DEFAULT_SYNTHETIC_ROWS, GenerateInput, GenerationRecord, MenuDefinition,
    MenuEditorError, MenuEditorPort, PublishGate, PublishInput, WorkspaceDocument,
    WorkspaceDraftProvenance, WorkspaceGenerateInput, WorkspaceGenerationRecord, WorkspaceNode,
    parse_definition, parse_workspace_document,
};
use crate::shared::{
    CORE_BINDING_TEXT, UNKNOWN_TEXT, core_bound_value, definition_line, error_line, field_rows,
    gate_line, mutation_ready, outcome_unknown, parse_version, protected_core_definition,
    publish_verify_visible, scoped, workspace_protected,
};
use dioxus::prelude::*;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspacePageRow {
    pub id: String,
    pub title: String,
    pub route: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceNodeRow {
    pub page_id: String,
    pub id: String,
    pub component: String,
    pub detail: String,
}

pub fn funding_line(record: &GenerationRecord) -> String {
    format!(
        "Funding {} · {} · {} · {} input tokens · {} output tokens",
        record.funding, record.provider, record.model, record.input_tokens, record.output_tokens
    )
}

pub fn workspace_definition_line(document: &WorkspaceDocument) -> String {
    format!(
        "{} · v{} · {} · menu {} · {} pages",
        document.title,
        document.version,
        document.state,
        document.menu_id,
        document.pages.len()
    )
}

pub fn workspace_provenance_line(provenance: &WorkspaceDraftProvenance) -> String {
    format!(
        "Funding {} · {} · {} · {} · snapshot {} · menu v{} · source v{}",
        provenance.funding,
        provenance.provider,
        provenance.model,
        provenance.feature,
        provenance.snapshot_id,
        provenance.menu_version,
        provenance.source_version
    )
}

fn workspace_node_count(nodes: &[WorkspaceNode]) -> usize {
    nodes
        .iter()
        .map(|node| 1 + workspace_node_count(&node.children))
        .sum()
}

pub fn workspace_page_rows(document: &WorkspaceDocument) -> Vec<WorkspacePageRow> {
    document
        .pages
        .iter()
        .map(|page| WorkspacePageRow {
            id: page.id.clone(),
            title: page.title.clone(),
            route: page.route.clone(),
            detail: format!("{} nodes", workspace_node_count(&page.children)),
        })
        .collect()
}

fn workspace_collect_nodes(
    page_id: &str,
    nodes: &[WorkspaceNode],
    rows: &mut Vec<WorkspaceNodeRow>,
) {
    for node in nodes {
        let mut parts = Vec::new();
        if let Some(field) = &node.field {
            parts.push(format!("field {field}"));
        }
        if let Some(label) = &node.label {
            parts.push(label.clone());
        }
        if let Some(text) = &node.text {
            parts.push(text.clone());
        }
        rows.push(WorkspaceNodeRow {
            page_id: page_id.to_owned(),
            id: node.id.clone(),
            component: node.component.clone(),
            detail: parts.join(" · "),
        });
        workspace_collect_nodes(page_id, &node.children, rows);
    }
}

pub fn workspace_node_rows(document: &WorkspaceDocument) -> Vec<WorkspaceNodeRow> {
    let mut rows = Vec::new();
    for page in &document.pages {
        workspace_collect_nodes(&page.id, &page.children, &mut rows);
    }
    rows
}

pub fn parse_count(text: &str) -> Result<Option<i64>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value: i64 = trimmed
        .parse()
        .map_err(|_| "Synthetic row count must be a whole number.".to_owned())?;
    if !(0..=100).contains(&value) {
        return Err("Provide a synthetic row count between 0 and 100.".to_owned());
    }
    Ok(Some(value))
}

pub fn generate_ready(instruction: &str, count_text: &str) -> bool {
    !instruction.trim().is_empty()
        && instruction.chars().count() <= crate::port::MAX_INSTRUCTION_CHARS
        && parse_count(count_text).is_ok()
}

fn published_menu(value: &serde_json::Value) -> Result<MenuDefinition, MenuEditorError> {
    let menu = parse_definition(value)?;
    if menu.state != "published" {
        return Err(MenuEditorError::Invalid(
            "Load the published supplementary menu definition before generating a workspace draft."
                .to_owned(),
        ));
    }
    if protected_core_definition(&menu) {
        return Err(MenuEditorError::Invalid(CORE_BINDING_TEXT.to_owned()));
    }
    Ok(menu)
}

pub fn workspace_input(
    source_json: &str,
    workspace_json: &str,
    instruction: &str,
    count_text: &str,
) -> Result<WorkspaceGenerateInput, String> {
    let source: serde_json::Value = serde_json::from_str(source_json)
        .map_err(|_| "Source menu definition is not valid JSON.".to_owned())?;
    if core_bound_value(&source) {
        return Err(CORE_BINDING_TEXT.to_owned());
    }
    let menu = published_menu(&source).map_err(|error| error_line(&error))?;
    let workspace_draft: serde_json::Value = serde_json::from_str(workspace_json)
        .map_err(|_| "Supplementary workspace draft is not valid JSON.".to_owned())?;
    parse_workspace_document(&workspace_draft, &menu).map_err(|error| error_line(&error))?;
    let synthetic_row_count = parse_count(count_text)?;
    if !generate_ready(instruction, count_text) {
        return Err(
            "Provide a bounded generation instruction of at most 4000 characters.".to_owned(),
        );
    }
    Ok(WorkspaceGenerateInput {
        source,
        workspace_draft,
        instruction: instruction.trim().to_owned(),
        synthetic_row_count,
    })
}

pub fn workspace_ready(
    source_json: &str,
    workspace_json: &str,
    instruction: &str,
    count_text: &str,
) -> bool {
    workspace_input(source_json, workspace_json, instruction, count_text).is_ok()
}

pub fn initial_publish_ready(decision: &str) -> bool {
    decision == "publish-approved"
}

#[allow(non_snake_case)]
pub fn GeneratePanel(port: Arc<dyn MenuEditorPort>) -> Element {
    let mut source_json = use_signal(String::new);
    let mut instruction = use_signal(String::new);
    let mut count_text = use_signal(|| DEFAULT_SYNTHETIC_ROWS.to_string());
    let mut intent = use_signal(|| None::<GenerateInput>);
    let mut generated = use_signal(|| None::<GenerationRecord>);
    let mut decision = use_signal(|| "publish-approved".to_owned());
    let mut version_text = use_signal(String::new);
    let mut pub_intent = use_signal(|| None::<(bool, PublishInput)>);
    let mut gate = use_signal(|| None::<PublishGate>);
    let mut problem = use_signal(String::new);
    let mut gen_uncertain = use_signal(|| false);
    let mut pub_uncertain = use_signal(|| false);
    let mut workspace_json = use_signal(String::new);
    let mut ws_intent = use_signal(|| None::<WorkspaceGenerateInput>);
    let mut ws_generated = use_signal(|| None::<WorkspaceGenerationRecord>);
    let mut ws_uncertain = use_signal(|| false);
    let mut live_port = use_signal(|| port.clone());
    let mut applied_port = use_signal(|| port.clone());
    let mut gen_stamp = use_signal(|| 0u64);
    let mut pub_stamp = use_signal(|| 0u64);
    let mut ws_stamp = use_signal(|| 0u64);
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let gen_result = use_resource(move || async move {
        let fetch = *gen_stamp.read();
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(input) => (fetch, p.generate(&input).await.map(Some)),
            None => (fetch, Ok(None)),
        }
    });
    use_effect(
        move || match scoped(gen_result.read().as_ref(), *gen_stamp.read()) {
            Some(Ok(Some(record))) if intent.read().is_some() => {
                version_text.set(String::new());
                generated.set(Some(record.clone()));
                problem.set(String::new());
                gen_uncertain.set(false);
                intent.set(None);
            }
            Some(Ok(Some(_))) => {}
            Some(Ok(None)) => {
                if intent.read().is_some() {
                    intent.set(None);
                }
            }
            Some(Err(error)) if intent.read().is_some() => {
                problem.set(error_line(error));
                if outcome_unknown(error) {
                    gen_uncertain.set(true);
                }
                generated.set(None);
                gate.set(None);
                intent.set(None);
            }
            Some(Err(_)) => {}
            None => {}
        },
    );
    let pub_result = use_resource(move || async move {
        let fetch = *pub_stamp.read();
        let p = live_port.read().clone();
        match pub_intent.read().clone() {
            Some((initial, input)) => {
                if initial {
                    (fetch, p.publish_initial(&input).await.map(Some))
                } else {
                    (fetch, p.publish(&input).await.map(Some))
                }
            }
            None => (fetch, Ok(None)),
        }
    });
    use_effect(
        move || match scoped(pub_result.read().as_ref(), *pub_stamp.read()) {
            Some(Ok(Some(done))) if pub_intent.read().is_some() => {
                gate.set(Some(done.clone()));
                problem.set(String::new());
                pub_uncertain.set(false);
                pub_intent.set(None);
            }
            Some(Ok(Some(_))) => {}
            Some(Ok(None)) => {
                if pub_intent.read().is_some() {
                    pub_intent.set(None);
                }
            }
            Some(Err(error)) if pub_intent.read().is_some() => {
                problem.set(error_line(error));
                if outcome_unknown(error) {
                    pub_uncertain.set(true);
                }
                gate.set(None);
                pub_intent.set(None);
            }
            Some(Err(_)) => {}
            None => {}
        },
    );
    let ws_result = use_resource(move || async move {
        let fetch = *ws_stamp.read();
        let p = live_port.read().clone();
        match ws_intent.read().clone() {
            Some(input) => (fetch, p.generate_workspace(&input).await.map(Some)),
            None => (fetch, Ok(None)),
        }
    });
    use_effect(
        move || match scoped(ws_result.read().as_ref(), *ws_stamp.read()) {
            Some(Ok(Some(record))) if ws_intent.read().is_some() => {
                ws_generated.set(Some(record.clone()));
                problem.set(String::new());
                ws_uncertain.set(false);
                ws_intent.set(None);
            }
            Some(Ok(Some(_))) => {}
            Some(Ok(None)) => {
                if ws_intent.read().is_some() {
                    ws_intent.set(None);
                }
            }
            Some(Err(error)) if ws_intent.read().is_some() => {
                problem.set(error_line(error));
                if outcome_unknown(error) {
                    ws_uncertain.set(true);
                }
                ws_generated.set(None);
                ws_intent.set(None);
            }
            Some(Err(_)) => {}
            None => {}
        },
    );
    use_effect(move || {
        if Arc::ptr_eq(&applied_port.read().clone(), &live_port.read().clone()) {
            return;
        }
        applied_port.set(live_port.read().clone());
        let next = *gen_stamp.read() + 1;
        gen_stamp.set(next);
        let next = *pub_stamp.read() + 1;
        pub_stamp.set(next);
        let next = *ws_stamp.read() + 1;
        ws_stamp.set(next);
        intent.set(None);
        generated.set(None);
        gate.set(None);
        decision.set("publish-approved".to_owned());
        version_text.set(String::new());
        problem.set(String::new());
        gen_uncertain.set(false);
        pub_uncertain.set(false);
        pub_intent.set(None);
        ws_intent.set(None);
        ws_generated.set(None);
        ws_uncertain.set(false);
        let mut r = gen_result;
        r.restart();
        let mut r = pub_result;
        r.restart();
        let mut r = ws_result;
        r.restart();
    });
    let submit = Callback::new(move |_: MouseEvent| {
        if !mutation_ready(*gen_uncertain.read(), intent.read().is_some()) {
            return;
        }
        if ws_intent.read().is_some() {
            return;
        }
        let source: serde_json::Value = match serde_json::from_str(&source_json.read()) {
            Ok(value) => value,
            Err(_) => {
                problem.set("Source menu definition is not valid JSON.".to_owned());
                generated.set(None);
                gate.set(None);
                return;
            }
        };
        if core_bound_value(&source) {
            problem.set(CORE_BINDING_TEXT.to_owned());
            generated.set(None);
            gate.set(None);
            return;
        }
        let count = match parse_count(&count_text.read()) {
            Ok(value) => value,
            Err(message) => {
                problem.set(message);
                generated.set(None);
                gate.set(None);
                return;
            }
        };
        let input = GenerateInput {
            source,
            instruction: instruction.read().trim().to_owned(),
            synthetic_row_count: count,
        };
        if !generate_ready(&input.instruction, &count_text.read()) {
            return;
        }
        problem.set(String::new());
        generated.set(None);
        gate.set(None);
        intent.set(Some(input));
        let next = *gen_stamp.read() + 1;
        gen_stamp.set(next);
        let mut r = gen_result;
        r.restart();
    });
    let publish_initial_submit = Callback::new(move |_: MouseEvent| {
        if !mutation_ready(*pub_uncertain.read(), pub_intent.read().is_some()) {
            return;
        }
        if !initial_publish_ready(&decision.read()) {
            problem.set("Publishing initially requires the publish-approved decision.".to_owned());
            gate.set(None);
            return;
        }
        let record = match generated.read().clone() {
            Some(record) => record,
            None => return,
        };
        if protected_core_definition(&record.draft.definition) {
            problem.set(CORE_BINDING_TEXT.to_owned());
            gate.set(None);
            return;
        }
        let draft = match serde_json::to_value(&record.draft.definition) {
            Ok(value) => value,
            Err(_) => {
                problem.set("The generated draft could not be read.".to_owned());
                gate.set(None);
                return;
            }
        };
        let version = if version_text.read().trim().is_empty() {
            None
        } else {
            match parse_version(&version_text.read()) {
                Ok(value) => Some(value),
                Err(message) => {
                    problem.set(message);
                    gate.set(None);
                    return;
                }
            }
        };
        problem.set(String::new());
        gate.set(None);
        pub_intent.set(Some((
            true,
            PublishInput {
                draft,
                decision: decision.read().clone(),
                version_in_use: version,
            },
        )));
        let next = *pub_stamp.read() + 1;
        pub_stamp.set(next);
        let mut r = pub_result;
        r.restart();
    });
    let publish_submit = Callback::new(move |_: MouseEvent| {
        if !mutation_ready(*pub_uncertain.read(), pub_intent.read().is_some()) {
            return;
        }
        let record = match generated.read().clone() {
            Some(record) => record,
            None => return,
        };
        if protected_core_definition(&record.draft.definition) {
            problem.set(CORE_BINDING_TEXT.to_owned());
            gate.set(None);
            return;
        }
        let draft = match serde_json::to_value(&record.draft.definition) {
            Ok(value) => value,
            Err(_) => {
                problem.set("The generated draft could not be read.".to_owned());
                gate.set(None);
                return;
            }
        };
        let version = match parse_version(&version_text.read()) {
            Ok(value) => Some(value),
            Err(message) => {
                problem.set(message);
                gate.set(None);
                return;
            }
        };
        problem.set(String::new());
        gate.set(None);
        pub_intent.set(Some((
            false,
            PublishInput {
                draft,
                decision: decision.read().clone(),
                version_in_use: version,
            },
        )));
        let next = *pub_stamp.read() + 1;
        pub_stamp.set(next);
        let mut r = pub_result;
        r.restart();
    });
    let workspace_submit = Callback::new(move |_: MouseEvent| {
        if !mutation_ready(*ws_uncertain.read(), ws_intent.read().is_some()) {
            return;
        }
        if intent.read().is_some() {
            return;
        }
        let input = match workspace_input(
            &source_json.read(),
            &workspace_json.read(),
            &instruction.read(),
            &count_text.read(),
        ) {
            Ok(input) => input,
            Err(message) => {
                problem.set(message);
                ws_generated.set(None);
                return;
            }
        };
        problem.set(String::new());
        ws_generated.set(None);
        ws_intent.set(Some(input));
        let next = *ws_stamp.read() + 1;
        ws_stamp.set(next);
        let mut r = ws_result;
        r.restart();
    });
    let source_now = source_json.read().clone();
    let instruction_now = instruction.read().clone();
    let count_now = count_text.read().clone();
    let generated_now = generated.read().clone();
    let decision_now = decision.read().clone();
    let version_now = version_text.read().clone();
    let gate_now = gate.read().clone();
    let problem_now = problem.read().clone();
    let gen_busy = intent.read().is_some() && gen_result.read().is_none();
    let pub_busy = pub_intent.read().is_some() && pub_result.read().is_none();
    let gen_blocked = *gen_uncertain.read();
    let pub_blocked = *pub_uncertain.read();
    let ready_now = generate_ready(&instruction_now, &count_now) && !source_now.trim().is_empty();
    let workspace_now = workspace_json.read().clone();
    let ws_generated_now = ws_generated.read().clone();
    let ws_busy = ws_intent.read().is_some() && ws_result.read().is_none();
    let ws_blocked = *ws_uncertain.read();
    rsx! {
        div { class: "me-card",
            h2 { "Generate a supplementary menu draft" }
            p { class: "me-muted", "Funding, provider, and model come from the server provider selection on the returned draft." }
            if !problem_now.is_empty() {
                p { class: "me-error", role: "alert", "{problem_now}" }
            }
            if gen_blocked {
                div { class: "me-actions",
                    p { class: "me-error", role: "alert", "{UNKNOWN_TEXT}" }
                    button {
                        class: "me-btn me-btn-ghost",
                        onclick: move |_| gen_uncertain.set(false),
                        "I verified it was not recorded"
                    }
                }
            }
            if publish_verify_visible(pub_blocked, generated_now.is_some()) {
                div { class: "me-actions",
                    p { class: "me-error", role: "alert", "{UNKNOWN_TEXT}" }
                    button {
                        class: "me-btn me-btn-ghost",
                        onclick: move |_| pub_uncertain.set(false),
                        "I verified it was not recorded"
                    }
                }
            }
            if ws_blocked {
                div { class: "me-actions",
                    p { class: "me-error", role: "alert", "{UNKNOWN_TEXT}" }
                    button {
                        class: "me-btn me-btn-ghost",
                        onclick: move |_| ws_uncertain.set(false),
                        "I verified it was not recorded"
                    }
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-source", "Source menu definition JSON" }
                textarea {
                    id: "me-source",
                    class: "me-input me-area",
                    placeholder: "Supplementary menu definition JSON",
                    value: "{source_now}",
                    disabled: gen_busy || ws_busy,
                    oninput: move |evt| {
                        source_json.set(evt.value());
                        if generated.read().is_some() {
                            generated.set(None);
                            gate.set(None);
                            version_text.set(String::new());
                        }
                        if ws_generated.read().is_some() {
                            ws_generated.set(None);
                        }
                        let next = *ws_stamp.read() + 1;
                        ws_stamp.set(next);
                    },
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-instruction", "Instruction" }
                textarea {
                    id: "me-instruction",
                    class: "me-input",
                    placeholder: "Describe the supplementary menu draft to generate",
                    value: "{instruction_now}",
                    disabled: gen_busy || ws_busy,
                    oninput: move |evt| {
                        instruction.set(evt.value());
                        if ws_generated.read().is_some() {
                            ws_generated.set(None);
                        }
                        let next = *ws_stamp.read() + 1;
                        ws_stamp.set(next);
                    },
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-count", "Synthetic rows" }
                input {
                    id: "me-count",
                    class: "me-input",
                    r#type: "number",
                    min: "0",
                    max: "100",
                    value: "{count_now}",
                    disabled: gen_busy || ws_busy,
                    oninput: move |evt| {
                        count_text.set(evt.value());
                        if ws_generated.read().is_some() {
                            ws_generated.set(None);
                        }
                        let next = *ws_stamp.read() + 1;
                        ws_stamp.set(next);
                    },
                }
            }
            div { class: "me-actions",
                button {
                    class: "me-btn",
                    disabled: gen_busy || ws_busy || gen_blocked || !ready_now,
                    onclick: submit,
                    if gen_busy { "Generating…" } else { "Generate draft" }
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-workspace-draft", "Supplementary workspace draft JSON" }
                textarea {
                    id: "me-workspace-draft",
                    class: "me-input me-area",
                    placeholder: "Supplementary workspace draft JSON bound to the published source menu",
                    value: "{workspace_now}",
                    disabled: gen_busy || ws_busy,
                    oninput: move |evt| {
                        workspace_json.set(evt.value());
                        if ws_generated.read().is_some() {
                            ws_generated.set(None);
                        }
                        let next = *ws_stamp.read() + 1;
                        ws_stamp.set(next);
                    },
                }
            }
            p { class: "me-muted", "Generation uses the published source menu above and returns a draft only. It does not publish." }
            div { class: "me-actions",
                button {
                    class: "me-btn",
                    disabled: gen_busy || ws_busy || ws_blocked,
                    onclick: workspace_submit,
                    if ws_busy { "Generating workspace…" } else { "Generate workspace draft" }
                }
            }
            if let Some(record) = &generated_now {
                div { class: "me-card",
                    p { "{funding_line(record)}" }
                    p { class: "me-muted", "{definition_line(&record.draft.definition)}" }
                    {field_rows(&record.draft.definition)}
                    div { class: "me-field",
                        label { class: "me-label", r#for: "me-publish-decision", "Publish decision" }
                        select {
                            id: "me-publish-decision",
                            class: "me-input",
                            disabled: pub_busy,
                            onchange: move |evt| decision.set(evt.value()),
                            for opt in DECISIONS {
                                option { value: "{opt}", selected: decision_now == opt, "{opt}" }
                            }
                        }
                    }
                    div { class: "me-field",
                        label { class: "me-label", r#for: "me-publish-version", "Version in use" }
                        input {
                            id: "me-publish-version",
                            class: "me-input",
                            r#type: "number",
                            min: "0",
                            value: "{version_now}",
                            disabled: pub_busy,
                            oninput: move |evt| version_text.set(evt.value()),
                        }
                    }
                    div { class: "me-actions",
                        button {
                            class: "me-btn",
                            disabled: pub_busy || pub_blocked || !initial_publish_ready(&decision_now),
                            onclick: publish_initial_submit,
                            "Publish initially"
                        }
                        button {
                            class: "me-btn me-btn-ghost",
                            disabled: pub_busy || pub_blocked,
                            onclick: publish_submit,
                            "Publish"
                        }
                    }
                    if !initial_publish_ready(&decision_now) {
                        p { class: "me-muted", "Publishing initially requires the publish-approved decision." }
                    }
                    if pub_busy {
                        p { class: "me-muted", "Publishing…" }
                    }
                }
            }
            if let Some(record) = &ws_generated_now {
                if workspace_protected(&record.draft.definition) {
                    p { class: "me-error", role: "alert", "{CORE_BINDING_TEXT}" }
                }
                if !workspace_protected(&record.draft.definition) {
                    div { class: "me-card",
                        p { "{workspace_provenance_line(&record.draft.provenance)}" }
                        p { class: "me-muted", "{workspace_definition_line(&record.draft.definition)}" }
                        for row in workspace_page_rows(&record.draft.definition) {
                            div { class: "me-row", key: "{row.id}",
                                span { "{row.title}" }
                                span { class: "me-muted", "{row.id} · {row.route} · {row.detail}" }
                            }
                        }
                        for row in workspace_node_rows(&record.draft.definition) {
                            div { class: "me-row", key: "{row.id}",
                                span { "{row.component}" }
                                span { class: "me-muted", "{row.page_id} · {row.id} · {row.detail}" }
                            }
                        }
                        p { class: "me-muted", "Draft preview only — review before any separate publish step." }
                    }
                }
            }
            if let Some(done) = &gate_now {
                p { role: "status", "{gate_line(done)}" }
            }
        }
    }
}
