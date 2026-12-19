use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AffectedField, DECISIONS, DEFAULT_SYNTHETIC_ROWS, GenerateInput, GenerationRecord,
    MenuDefinition, MenuEditorError, MenuEditorPort, MenuField, PermissionImpact,
    PermissionImpactChange, PermissionImpactInput, PublishGate, PublishInput, REVIEW_DECISIONS,
    ReviewInput, SubmissionInput, SubmissionReceipt, SubmissionRow,
};

const CSS: &str = ".me-root{font-family:system-ui,sans-serif;max-width:56rem;margin:0 auto;padding:1rem;display:grid;gap:1rem}.me-card{border:1px solid #d4d4d8;border-radius:.5rem;padding:1rem;display:grid;gap:.75rem}.me-field{display:grid;gap:.25rem}.me-label{font-weight:600}.me-input{padding:.4rem;border:1px solid #a1a1aa;border-radius:.375rem}.me-area{min-height:7rem}.me-btn{padding:.5rem 1rem;border-radius:.375rem;border:1px solid #18181b;background:#18181b;color:#fff;cursor:pointer}.me-btn-ghost{background:#fff;color:#18181b}.me-btn[disabled]{opacity:.5;cursor:default}.me-error{color:#b91c1c}.me-muted{color:#52525b}.me-row{display:flex;justify-content:space-between;gap:1rem;border-top:1px solid #e4e4e7;padding:.5rem 0}.me-actions{display:flex;gap:.5rem;flex-wrap:wrap}h1{font-size:1.4rem}h2{font-size:1.1rem;margin:0}";
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftFieldRow {
    pub name: String,
    pub label: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubmissionRowLine {
    pub id: i64,
    pub head: String,
    pub values: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a MenuEditorError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, MenuEditorError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn error_line(error: &MenuEditorError) -> String {
    match error {
        MenuEditorError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        MenuEditorError::Forbidden(message) => message.clone(),
        MenuEditorError::NotFound => {
            "That supplementary menu was not found. It may belong to another Company scope."
                .to_owned()
        }
        MenuEditorError::Conflict(message) => message.clone(),
        MenuEditorError::Unavailable(message) => message.clone(),
        MenuEditorError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &MenuEditorError) -> bool {
    matches!(
        error,
        MenuEditorError::Unauthorized | MenuEditorError::Unavailable(_)
    )
}

fn field_detail(field: &MenuField) -> String {
    let mut parts = vec![field.kind.clone()];
    if field.required {
        parts.push("required".to_owned());
    }
    if let Some(rule) = &field.validation {
        if let Some(value) = rule.min_length {
            parts.push(format!("minLength {value}"));
        }
        if let Some(value) = rule.max_length {
            parts.push(format!("maxLength {value}"));
        }
        if let Some(value) = rule.min_value {
            parts.push(format!("minValue {value}"));
        }
        if let Some(value) = rule.max_value {
            parts.push(format!("maxValue {value}"));
        }
    }
    if let Some(default) = &field.default {
        parts.push(format!("default {}", default));
    }
    for tag in &field.audience {
        parts.push(format!("audience {tag}"));
    }
    for tag in &field.read_audience {
        parts.push(format!("read {tag}"));
    }
    for tag in &field.export_audience {
        parts.push(format!("export {tag}"));
    }
    parts.join(" · ")
}

fn draft_field_row(field: &MenuField) -> DraftFieldRow {
    DraftFieldRow {
        name: field.name.clone(),
        label: field.label.clone(),
        detail: field_detail(field),
    }
}

pub fn draft_field_rows(definition: &MenuDefinition) -> Vec<DraftFieldRow> {
    definition.fields.iter().map(draft_field_row).collect()
}

pub fn definition_line(definition: &MenuDefinition) -> String {
    format!(
        "{} · v{} · {} · {}",
        definition.title, definition.version, definition.state, definition.storage.collection
    )
}

pub fn funding_line(record: &GenerationRecord) -> String {
    format!(
        "Funding {} · {} · {} · {} input tokens · {} output tokens",
        record.funding, record.provider, record.model, record.input_tokens, record.output_tokens
    )
}

pub fn gate_line(gate: &PublishGate) -> String {
    let mut line = format!(
        "{} · {} · decision {} · published v{} → draft v{} · impact {}",
        gate.outcome,
        gate.reason,
        gate.decision,
        gate.published_version,
        gate.draft_version,
        gate.impact_level
    );
    if !gate.reasons.is_empty() {
        line.push_str(&format!(" · reasons {}", gate.reasons.join(", ")));
    }
    line
}

pub fn impact_headline(impact: &PermissionImpact) -> String {
    format!(
        "{} · impact {} · published v{} → draft v{}",
        impact.menu_id, impact.impact_level, impact.published_version, impact.draft_version
    )
}

pub fn affected_field_line(field: &AffectedField) -> String {
    let mut line = field.name.clone();
    if field.sensitive {
        line.push_str(" (money)");
    }
    if field.added {
        line.push_str(" (added)");
    }
    if field.removed {
        line.push_str(" (removed)");
    }
    line
}

pub fn affected_fields_line(impact: &PermissionImpact) -> String {
    if impact.affected_fields.is_empty() {
        return "none".to_owned();
    }
    impact
        .affected_fields
        .iter()
        .map(affected_field_line)
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn impact_reasons_line(impact: &PermissionImpact) -> String {
    if impact.reasons.is_empty() {
        "none".to_owned()
    } else {
        impact.reasons.join(", ")
    }
}

pub fn access_change_line(change: &PermissionImpactChange, gained: bool) -> String {
    let verb = if gained { "gains" } else { "loses" };
    let money = if change.sensitive { " (money field)" } else { "" };
    format!(
        "{} {}{} — {} {}",
        change.field,
        change.action,
        money,
        verb,
        change.tags.join(", ")
    )
}

pub fn impact_records_line(impact: &PermissionImpact) -> String {
    format!(
        "Stored records using an affected field: {} of {} examined",
        impact.affected_records, impact.records_examined
    )
}

pub fn receipt_line(receipt: &SubmissionReceipt) -> String {
    format!(
        "{} · v{} · {}",
        receipt.menu_id, receipt.version, receipt.collection
    )
}

pub fn submission_rows(rows: &[SubmissionRow]) -> Vec<SubmissionRowLine> {
    rows.iter()
        .map(|row| SubmissionRowLine {
            id: row.id,
            head: format!("{} · v{} · {}", row.menu_id, row.version, row.actor_id),
            values: serde_json::to_string(&row.values).unwrap_or_default(),
        })
        .collect()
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

pub fn parse_version(text: &str) -> Result<i64, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("Provide the menu version in use.".to_owned());
    }
    let value: i64 = trimmed
        .parse()
        .map_err(|_| "Menu version must be a whole number.".to_owned())?;
    if value < 0 {
        return Err("Provide a menu version in use of at least 0.".to_owned());
    }
    Ok(value)
}

pub fn generate_ready(instruction: &str, count_text: &str) -> bool {
    !instruction.trim().is_empty()
        && instruction.chars().count() <= crate::port::MAX_INSTRUCTION_CHARS
        && parse_count(count_text).is_ok()
}

pub fn decision_options(review: bool) -> &'static [&'static str] {
    if review {
        &REVIEW_DECISIONS
    } else {
        &DECISIONS
    }
}

pub fn initial_publish_ready(decision: &str) -> bool {
    decision == "publish-approved"
}

fn fail_block(error: &MenuEditorError, retry: Callback<()>) -> Element {
    if *error == MenuEditorError::Unauthorized {
        rsx! {
            div { class: "me-card", role: "alert",
                p { class: "me-error", "{SIGN_IN_TEXT}" }
                button {
                    class: "me-btn me-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "me-card", role: "alert",
                p { class: "me-error", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "me-btn me-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn field_rows(definition: &MenuDefinition) -> Element {
    rsx! {
        div {
            for row in draft_field_rows(definition) {
                div { class: "me-row", key: "{row.name}",
                    span { "{row.label}" }
                    span { class: "me-muted", "{row.name} · {row.detail}" }
                }
            }
        }
    }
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
    let gen_port = port.clone();
    let gen_result = use_resource(move || {
        let p = gen_port.clone();
        async move {
            match intent.read().clone() {
                Some(input) => p.generate(&input).await.map(Some),
                None => Ok(None),
            }
        }
    });
    use_effect(move || match &*gen_result.read() {
        Some(Ok(Some(record))) => {
            version_text.set(String::new());
            generated.set(Some(record.clone()));
            problem.set(String::new());
            intent.set(None);
        }
        Some(Ok(None)) => {
            if intent.read().is_some() {
                intent.set(None);
            }
        }
        Some(Err(error)) => {
            problem.set(error_line(error));
            generated.set(None);
            gate.set(None);
            intent.set(None);
        }
        None => {}
    });
    let pub_port = port.clone();
    let pub_result = use_resource(move || {
        let p = pub_port.clone();
        async move {
            match pub_intent.read().clone() {
                Some((initial, input)) => {
                    if initial {
                        p.publish_initial(&input).await.map(Some)
                    } else {
                        p.publish(&input).await.map(Some)
                    }
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || match &*pub_result.read() {
        Some(Ok(Some(done))) => {
            gate.set(Some(done.clone()));
            problem.set(String::new());
            pub_intent.set(None);
        }
        Some(Ok(None)) => {
            if pub_intent.read().is_some() {
                pub_intent.set(None);
            }
        }
        Some(Err(error)) => {
            problem.set(error_line(error));
            gate.set(None);
            pub_intent.set(None);
        }
        None => {}
    });
    let submit = Callback::new(move |_: MouseEvent| {
        if intent.read().is_some() {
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
        let mut r = gen_result;
        r.restart();
    });
    let publish_initial_submit = Callback::new(move |_: MouseEvent| {
        if pub_intent.read().is_some() {
            return;
        }
        if !initial_publish_ready(&decision.read()) {
            problem.set(
                "Publishing initially requires the publish-approved decision.".to_owned(),
            );
            gate.set(None);
            return;
        }
        let record = match generated.read().clone() {
            Some(record) => record,
            None => return,
        };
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
        let mut r = pub_result;
        r.restart();
    });
    let publish_submit = Callback::new(move |_: MouseEvent| {
        if pub_intent.read().is_some() {
            return;
        }
        let record = match generated.read().clone() {
            Some(record) => record,
            None => return,
        };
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
        let mut r = pub_result;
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
    let ready_now = generate_ready(&instruction_now, &count_now) && !source_now.trim().is_empty();
    rsx! {
        div { class: "me-card",
            h2 { "Generate a supplementary menu draft" }
            p { class: "me-muted", "Funding, provider, and model come from the server provider selection on the returned draft." }
            if !problem_now.is_empty() {
                p { class: "me-error", role: "alert", "{problem_now}" }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-source", "Source menu definition JSON" }
                textarea {
                    id: "me-source",
                    class: "me-input me-area",
                    placeholder: "Supplementary menu definition JSON",
                    value: "{source_now}",
                    disabled: gen_busy,
                    oninput: move |evt| source_json.set(evt.value()),
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-instruction", "Instruction" }
                textarea {
                    id: "me-instruction",
                    class: "me-input",
                    placeholder: "Describe the supplementary menu draft to generate",
                    value: "{instruction_now}",
                    disabled: gen_busy,
                    oninput: move |evt| instruction.set(evt.value()),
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
                    disabled: gen_busy,
                    oninput: move |evt| count_text.set(evt.value()),
                }
            }
            div { class: "me-actions",
                button {
                    class: "me-btn",
                    disabled: gen_busy || !ready_now,
                    onclick: submit,
                    if gen_busy { "Generating…" } else { "Generate draft" }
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
                            disabled: pub_busy || !initial_publish_ready(&decision_now),
                            onclick: publish_initial_submit,
                            "Publish initially"
                        }
                        button {
                            class: "me-btn me-btn-ghost",
                            disabled: pub_busy,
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
            if let Some(done) = &gate_now {
                p { role: "status", "{gate_line(done)}" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PendingReviewPanel(port: Arc<dyn MenuEditorPort>) -> Element {
    let mut menu_id = use_signal(String::new);
    let mut load_intent = use_signal(|| None::<String>);
    let mut version_text = use_signal(String::new);
    let mut synced = use_signal(|| false);
    let mut decision = use_signal(|| "publish-approved".to_owned());
    let mut decide_intent = use_signal(|| None::<(String, ReviewInput)>);
    let mut decided = use_signal(|| None::<PublishGate>);
    let mut problem = use_signal(String::new);
    let load_port = port.clone();
    let load_result = use_resource(move || {
        let p = load_port.clone();
        async move {
            match load_intent.read().clone() {
                Some(id) => p.pending_review(&id).await.map(Some),
                None => Ok(None),
            }
        }
    });
    use_effect(move || match &*load_result.read() {
        Some(Ok(Some(pending))) => {
            if !*synced.read() {
                version_text.set(pending.gate.published_version.to_string());
                synced.set(true);
            }
        }
        Some(Ok(None)) => {}
        Some(Err(_)) => {}
        None => {}
    });
    let decide_port = port.clone();
    let decide_result = use_resource(move || {
        let p = decide_port.clone();
        async move {
            match decide_intent.read().clone() {
                Some((id, input)) => p.review_decision(&id, &input).await.map(Some),
                None => Ok(None),
            }
        }
    });
    use_effect(move || match &*decide_result.read() {
        Some(Ok(Some(done))) => {
            decided.set(Some(done.clone()));
            problem.set(String::new());
            decide_intent.set(None);
        }
        Some(Ok(None)) => {
            if decide_intent.read().is_some() {
                decide_intent.set(None);
            }
        }
        Some(Err(error)) => {
            problem.set(error_line(error));
            decided.set(None);
            decide_intent.set(None);
        }
        None => {}
    });
    let load_submit = Callback::new(move |_: MouseEvent| {
        let id = menu_id.read().trim().to_owned();
        if id.is_empty() {
            return;
        }
        synced.set(false);
        decided.set(None);
        problem.set(String::new());
        load_intent.set(Some(id));
        let mut r = load_result;
        r.restart();
    });
    let retry_load = Callback::new(move |_: ()| {
        let mut r = load_result;
        r.restart();
    });
    let decide_submit = Callback::new(move |_: MouseEvent| {
        if decide_intent.read().is_some() {
            return;
        }
        let id = match load_intent.read().clone() {
            Some(id) => id,
            None => return,
        };
        let version = match parse_version(&version_text.read()) {
            Ok(value) => value,
            Err(message) => {
                problem.set(message);
                decided.set(None);
                return;
            }
        };
        problem.set(String::new());
        decided.set(None);
        decide_intent.set(Some((
            id,
            ReviewInput {
                decision: decision.read().clone(),
                version_in_use: version,
            },
        )));
        let mut r = decide_result;
        r.restart();
    });
    let menu_now = menu_id.read().clone();
    let version_now = version_text.read().clone();
    let decision_now = decision.read().clone();
    let decided_now = decided.read().clone();
    let problem_now = problem.read().clone();
    let decide_busy = decide_intent.read().is_some() && decide_result.read().is_none();
    let loaded = load_result.read();
    rsx! {
        div { class: "me-card",
            h2 { "Pending menu review" }
            p { class: "me-muted", "Load the pending review for one menu, then record an approval or denial decision." }
            if !problem_now.is_empty() {
                p { class: "me-error", role: "alert", "{problem_now}" }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-review-menu", "Menu ID" }
                input {
                    id: "me-review-menu",
                    class: "me-input",
                    r#type: "text",
                    placeholder: "Supplementary menu ID",
                    value: "{menu_now}",
                    oninput: move |evt| menu_id.set(evt.value()),
                }
            }
            div { class: "me-actions",
                button {
                    class: "me-btn",
                    disabled: menu_now.trim().is_empty(),
                    onclick: load_submit,
                    "Load pending review"
                }
            }
            match view(loaded.as_ref()) {
                View::Wait => rsx! {
                    p { class: "me-muted", "Enter a menu ID and load its pending review." }
                },
                View::Fail(error) => fail_block(error, retry_load),
                View::Ready(pending) => rsx! {
                    match pending {
                        Some(review) => rsx! {
                            p { class: "me-muted", "{definition_line(&review.definition)}" }
                            {field_rows(&review.definition)}
                            p { role: "status", "{gate_line(&review.gate)}" }
                            div { class: "me-field",
                                label { class: "me-label", r#for: "me-review-decision", "Review decision" }
                                select {
                                    id: "me-review-decision",
                                    class: "me-input",
                                    disabled: decide_busy,
                                    onchange: move |evt| decision.set(evt.value()),
                                    for opt in REVIEW_DECISIONS {
                                        option { value: "{opt}", selected: decision_now == opt, "{opt}" }
                                    }
                                }
                            }
                            div { class: "me-field",
                                label { class: "me-label", r#for: "me-review-version", "Version in use" }
                                input {
                                    id: "me-review-version",
                                    class: "me-input",
                                    r#type: "number",
                                    min: "0",
                                    value: "{version_now}",
                                    disabled: decide_busy,
                                    oninput: move |evt| version_text.set(evt.value()),
                                }
                            }
                            div { class: "me-actions",
                                button {
                                    class: "me-btn",
                                    disabled: decide_busy,
                                    onclick: decide_submit,
                                    if decide_busy { "Saving decision…" } else { "Record decision" }
                                }
                            }
                        },
                        None => rsx! {
                            p { class: "me-muted", "Enter a menu ID and load its pending review." }
                        },
                    }
                },
            }
            if let Some(done) = &decided_now {
                p { role: "status", "{gate_line(done)}" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PermissionImpactPanel(port: Arc<dyn MenuEditorPort>) -> Element {
    let mut menu_id = use_signal(String::new);
    let mut definition_json = use_signal(String::new);
    let mut intent = use_signal(|| None::<(String, PermissionImpactInput)>);
    let mut impact = use_signal(|| None::<PermissionImpact>);
    let mut problem = use_signal(String::new);
    let impact_port = port.clone();
    let impact_result = use_resource(move || {
        let p = impact_port.clone();
        async move {
            match intent.read().clone() {
                Some((id, input)) => p.permission_impact(&id, &input).await.map(Some),
                None => Ok(None),
            }
        }
    });
    use_effect(move || match &*impact_result.read() {
        Some(Ok(Some(done))) => {
            impact.set(Some(done.clone()));
            problem.set(String::new());
            intent.set(None);
        }
        Some(Ok(None)) => {
            if intent.read().is_some() {
                intent.set(None);
            }
        }
        Some(Err(error)) => {
            problem.set(error_line(error));
            impact.set(None);
            intent.set(None);
        }
        None => {}
    });
    let submit = Callback::new(move |_: MouseEvent| {
        if intent.read().is_some() {
            return;
        }
        let id = menu_id.read().trim().to_owned();
        if id.is_empty() {
            problem.set("Provide the supplementary menu ID.".to_owned());
            impact.set(None);
            return;
        }
        let definition: serde_json::Value = match serde_json::from_str(&definition_json.read()) {
            Ok(value) => value,
            Err(_) => {
                problem.set("Paste a valid menu definition as JSON.".to_owned());
                impact.set(None);
                return;
            }
        };
        problem.set(String::new());
        impact.set(None);
        intent.set(Some((
            id,
            PermissionImpactInput { definition },
        )));
        let mut r = impact_result;
        r.restart();
    });
    let menu_now = menu_id.read().clone();
    let definition_now = definition_json.read().clone();
    let impact_now = impact.read().clone();
    let problem_now = problem.read().clone();
    let busy = intent.read().is_some() && impact_result.read().is_none();
    rsx! {
        div { class: "me-card",
            h2 { "Menu permission impact" }
            p { class: "me-muted", "Compare a draft menu definition with the published version before publishing. Shows which fields change read, write, or export access, who loses access, and how many stored records use an affected field." }
            if !problem_now.is_empty() {
                p { class: "me-error", role: "alert", "{problem_now}" }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-impact-menu", "Menu ID" }
                input {
                    id: "me-impact-menu",
                    class: "me-input",
                    r#type: "text",
                    placeholder: "Supplementary menu ID",
                    value: "{menu_now}",
                    disabled: busy,
                    oninput: move |evt| menu_id.set(evt.value()),
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-impact-definition", "Draft definition (JSON)" }
                textarea {
                    id: "me-impact-definition",
                    class: "me-input me-area",
                    placeholder: "Draft menu definition JSON",
                    value: "{definition_now}",
                    disabled: busy,
                    oninput: move |evt| definition_json.set(evt.value()),
                }
            }
            div { class: "me-actions",
                button {
                    class: "me-btn",
                    disabled: busy,
                    onclick: submit,
                    if busy { "Checking…" } else { "Check permission impact" }
                }
            }
            if let Some(done) = &impact_now {
                div { role: "status",
                    p { "{impact_headline(done)}" }
                    p { "Reasons: {impact_reasons_line(done)}" }
                    p { "Affected fields: {affected_fields_line(done)}" }
                    p { "{impact_records_line(done)}" }
                    h3 { "Denied by this change" }
                    if done.denied_by_change.is_empty() {
                        p { class: "me-muted", "Nothing loses access." }
                    } else {
                        ul {
                            for change in done.denied_by_change.clone() {
                                li { key: "{change.field}-{change.action}", "{access_change_line(&change, false)}" }
                            }
                        }
                    }
                    h3 { "Gained by this change" }
                    if done.gained_by_change.is_empty() {
                        p { class: "me-muted", "Nothing gains access." }
                    } else {
                        ul {
                            for change in done.gained_by_change.clone() {
                                li { key: "{change.field}-{change.action}", "{access_change_line(&change, true)}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SubmissionsPanel(port: Arc<dyn MenuEditorPort>) -> Element {
    let mut menu_id = use_signal(String::new);
    let mut version_text = use_signal(String::new);
    let mut values_json = use_signal(String::new);
    let mut submit_intent = use_signal(|| None::<(String, SubmissionInput)>);
    let mut receipt = use_signal(|| None::<SubmissionReceipt>);
    let mut list_intent = use_signal(|| None::<(String, i64)>);
    let mut rows = use_signal(Vec::<SubmissionRow>::new);
    let mut problem = use_signal(String::new);
    let submit_port = port.clone();
    let submit_result = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match submit_intent.read().clone() {
                Some((id, input)) => p.submit(&id, &input).await.map(Some),
                None => Ok(None),
            }
        }
    });
    use_effect(move || match &*submit_result.read() {
        Some(Ok(Some(done))) => {
            receipt.set(Some(done.clone()));
            problem.set(String::new());
            submit_intent.set(None);
        }
        Some(Ok(None)) => {
            if submit_intent.read().is_some() {
                submit_intent.set(None);
            }
        }
        Some(Err(error)) => {
            problem.set(error_line(error));
            receipt.set(None);
            submit_intent.set(None);
        }
        None => {}
    });
    let list_port = port.clone();
    let list_result = use_resource(move || {
        let p = list_port.clone();
        async move {
            match list_intent.read().clone() {
                Some((id, version)) => p.list_submissions(&id, version).await.map(Some),
                None => Ok(None),
            }
        }
    });
    use_effect(move || match &*list_result.read() {
        Some(Ok(Some(found))) => {
            rows.set(found.clone());
            problem.set(String::new());
            list_intent.set(None);
        }
        Some(Ok(None)) => {
            if list_intent.read().is_some() {
                list_intent.set(None);
            }
        }
        Some(Err(error)) => {
            problem.set(error_line(error));
            rows.set(Vec::new());
            list_intent.set(None);
        }
        None => {}
    });
    let submit = Callback::new(move |_: MouseEvent| {
        if submit_intent.read().is_some() {
            return;
        }
        let id = menu_id.read().trim().to_owned();
        if id.is_empty() {
            problem.set("Provide the supplementary menu ID.".to_owned());
            receipt.set(None);
            return;
        }
        let version = match parse_version(&version_text.read()) {
            Ok(value) if value >= 1 => value,
            Ok(_) => {
                problem.set("Provide the published supplementary menu version.".to_owned());
                receipt.set(None);
                return;
            }
            Err(message) => {
                problem.set(message);
                receipt.set(None);
                return;
            }
        };
        let values: serde_json::Value = match serde_json::from_str(&values_json.read()) {
            Ok(value) => value,
            Err(_) => {
                problem.set("Submission values must be a JSON object.".to_owned());
                receipt.set(None);
                return;
            }
        };
        if !values.is_object() {
            problem.set("Submission values must be a JSON object.".to_owned());
            receipt.set(None);
            return;
        }
        problem.set(String::new());
        receipt.set(None);
        submit_intent.set(Some((
            id,
            SubmissionInput {
                expected_version: version,
                values,
            },
        )));
        let mut r = submit_result;
        r.restart();
    });
    let list_submit = Callback::new(move |_: MouseEvent| {
        if list_intent.read().is_some() {
            return;
        }
        let id = menu_id.read().trim().to_owned();
        if id.is_empty() {
            problem.set("Provide the supplementary menu ID.".to_owned());
            rows.set(Vec::new());
            return;
        }
        let version = match parse_version(&version_text.read()) {
            Ok(value) if value >= 1 => value,
            Ok(_) => {
                problem.set("Provide the published supplementary menu version.".to_owned());
                rows.set(Vec::new());
                return;
            }
            Err(message) => {
                problem.set(message);
                rows.set(Vec::new());
                return;
            }
        };
        problem.set(String::new());
        rows.set(Vec::new());
        list_intent.set(Some((id, version)));
        let mut r = list_result;
        r.restart();
    });
    let menu_now = menu_id.read().clone();
    let version_now = version_text.read().clone();
    let values_now = values_json.read().clone();
    let receipt_now = receipt.read().clone();
    let rows_now = rows.read().clone();
    let problem_now = problem.read().clone();
    let submit_busy = submit_intent.read().is_some() && submit_result.read().is_none();
    let list_busy = list_intent.read().is_some() && list_result.read().is_none();
    rsx! {
        div { class: "me-card",
            h2 { "Menu submissions" }
            p { class: "me-muted", "Submit values for the published menu version, then list the recorded submissions for that version." }
            if !problem_now.is_empty() {
                p { class: "me-error", role: "alert", "{problem_now}" }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-submit-menu", "Menu ID" }
                input {
                    id: "me-submit-menu",
                    class: "me-input",
                    r#type: "text",
                    placeholder: "Supplementary menu ID",
                    value: "{menu_now}",
                    disabled: submit_busy || list_busy,
                    oninput: move |evt| menu_id.set(evt.value()),
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-submit-version", "Published version" }
                input {
                    id: "me-submit-version",
                    class: "me-input",
                    r#type: "number",
                    min: "1",
                    value: "{version_now}",
                    disabled: submit_busy || list_busy,
                    oninput: move |evt| version_text.set(evt.value()),
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-submit-values", "Submission values JSON" }
                textarea {
                    id: "me-submit-values",
                    class: "me-input me-area",
                    placeholder: "Submission values JSON object",
                    value: "{values_now}",
                    disabled: submit_busy || list_busy,
                    oninput: move |evt| values_json.set(evt.value()),
                }
            }
            div { class: "me-actions",
                button {
                    class: "me-btn",
                    disabled: submit_busy || list_busy,
                    onclick: submit,
                    if submit_busy { "Submitting…" } else { "Submit values" }
                }
                button {
                    class: "me-btn me-btn-ghost",
                    disabled: submit_busy || list_busy,
                    onclick: list_submit,
                    if list_busy { "Loading…" } else { "List submissions" }
                }
            }
            if let Some(done) = &receipt_now {
                p { role: "status", "{receipt_line(done)}" }
            }
            for line in submission_rows(&rows_now) {
                div { class: "me-row", key: "{line.id}",
                    span { "{line.head}" }
                    span { class: "me-muted", "{line.values}" }
                }
            }
        }
    }
}

#[derive(Clone)]
struct PortRef(Arc<dyn MenuEditorPort>);

impl PartialEq for PortRef {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn GenerateView(port: PortRef) -> Element {
    GeneratePanel(port.0)
}

#[component]
fn ReviewView(port: PortRef) -> Element {
    PendingReviewPanel(port.0)
}

#[component]
fn ImpactView(port: PortRef) -> Element {
    PermissionImpactPanel(port.0)
}

#[component]
fn SubmissionsView(port: PortRef) -> Element {
    SubmissionsPanel(port.0)
}

#[allow(non_snake_case)]
pub fn MenuEditor(port: Arc<dyn MenuEditorPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "me-root", style { "{CSS}" }
            div {
                p { class: "me-muted", "Supplementary menus · {holding_slug}" }
                h1 { "Supplementary menu editor" }
            }
            GenerateView { port: PortRef(port.clone()) }
            ReviewView { port: PortRef(port.clone()) }
            ImpactView { port: PortRef(port.clone()) }
            SubmissionsView { port: PortRef(port) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{
        MenuDraftProvenance, MenuDraftRecord, MenuField, MenuFieldRule, MenuStorage,
        parse_definition,
    };

    fn field(name: &str, kind: &str) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind: kind.to_owned(),
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: format!("shift.{name}"),
        }
    }

    fn definition() -> MenuDefinition {
        let mut note = field("note", "text");
        note.label = "Note".to_owned();
        note.required = true;
        note.validation = Some(MenuFieldRule {
            min_length: Some(2),
            max_length: Some(9),
            min_value: None,
            max_value: None,
        });
        let mut amount = field("amount", "money");
        amount.label = "Amount".to_owned();
        amount.audience = vec!["managers".to_owned()];
        MenuDefinition {
            id: "shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 3,
            state: "draft".to_owned(),
            storage: MenuStorage {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![note, amount],
        }
    }

    #[test]
    fn error_line_surfaces_generation_permission_denial() {
        let denied = MenuEditorError::Forbidden(
            "MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED: Generating a supplementary menu draft requires menu publish permission."
                .to_owned(),
        );
        let line = error_line(&denied);
        assert!(line.contains("MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED"));
        assert!(line.contains("requires menu publish permission"));
        assert!(!retryable(&denied));
        assert!(retryable(&MenuEditorError::Unauthorized));
        assert!(retryable(&MenuEditorError::Unavailable("down".to_owned())));
        assert!(error_line(&MenuEditorError::Unauthorized).contains("Sign-in required"));
        assert!(error_line(&MenuEditorError::NotFound).contains("not found"));
    }

    #[test]
    fn draft_field_rows_render_only_returned_fields() {
        let rows = draft_field_rows(&definition());
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, vec!["note", "amount"]);
        assert_eq!(rows[0].label, "Note");
        assert!(rows[0].detail.contains("text"));
        assert!(rows[0].detail.contains("required"));
        assert!(rows[0].detail.contains("minLength 2"));
        assert!(rows[0].detail.contains("maxLength 9"));
        assert!(rows[1].detail.contains("money"));
        assert!(rows[1].detail.contains("audience managers"));
        let joined = rows
            .iter()
            .map(|row| format!("{} {}", row.name, row.detail))
            .collect::<Vec<_>>()
            .join(" ");
        for fabricated in ["companyId", "actorId", "hasPublishPermission", "funding"] {
            assert!(!joined.contains(fabricated), "fabricated {fabricated}");
        }
    }

    #[test]
    fn draft_rows_from_parsed_fixture_match_definition() {
        let parsed = parse_definition(&serde_json::json!({
            "id": "shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 3,
            "state": "draft",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"}
            ]
        }))
        .expect("fixture definition");
        let rows = draft_field_rows(&parsed);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "note");
        assert_eq!(rows[0].detail, "text · required");
        assert_eq!(
            definition_line(&parsed),
            "Shift record · v3 · draft · ext_shift_records"
        );
    }

    #[test]
    fn funding_and_gate_lines_come_from_response() {
        let record = GenerationRecord {
            draft: MenuDraftRecord {
                definition: definition(),
                provenance: MenuDraftProvenance {
                    snapshot_id: "snap-1".to_owned(),
                    funding: "local".to_owned(),
                    provider: "prov".to_owned(),
                    model: "m1".to_owned(),
                    feature: "menu-generation".to_owned(),
                    connection_id: None,
                    revision: 3,
                    settings_version: 1,
                    source_version: 2,
                },
            },
            funding: "local".to_owned(),
            provider: "prov".to_owned(),
            model: "m1".to_owned(),
            input_tokens: 120,
            output_tokens: 45,
        };
        assert_eq!(
            funding_line(&record),
            "Funding local · prov · m1 · 120 input tokens · 45 output tokens"
        );
        let gate = PublishGate {
            outcome: "requires-review".to_owned(),
            reason: "awaiting-decision".to_owned(),
            decision: "pending".to_owned(),
            version_in_use: 2,
            has_publish_permission: true,
            actor_id: None,
            published_version: 2,
            draft_version: 3,
            impact_level: "medium".to_owned(),
            reasons: vec!["field-added".to_owned()],
        };
        let line = gate_line(&gate);
        assert!(line.contains("requires-review"));
        assert!(line.contains("awaiting-decision"));
        assert!(line.contains("published v2"));
        assert!(line.contains("draft v3"));
        assert!(line.contains("field-added"));
    }

    #[test]
    fn generate_ready_mirrors_server_bounds() {
        assert!(generate_ready("Draft a menu", "2"));
        assert!(generate_ready("Draft a menu", ""));
        assert!(generate_ready("Draft a menu", "0"));
        assert!(generate_ready("Draft a menu", "100"));
        assert!(!generate_ready("", "2"));
        assert!(!generate_ready("   ", "2"));
        assert!(!generate_ready("Draft a menu", "101"));
        assert!(!generate_ready("Draft a menu", "-1"));
        assert!(!generate_ready("Draft a menu", "many"));
        assert!(!generate_ready(&"x".repeat(4001), "2"));
        assert!(generate_ready(&"x".repeat(4000), "2"));
    }

    #[test]
    fn parse_count_and_version_bounds() {
        assert_eq!(parse_count(""), Ok(None));
        assert_eq!(parse_count("  "), Ok(None));
        assert_eq!(parse_count(" 3 "), Ok(Some(3)));
        assert!(parse_count("abc").is_err());
        assert!(parse_count("-1").is_err());
        assert!(parse_count("101").is_err());
        assert_eq!(parse_version("2"), Ok(2));
        assert_eq!(parse_version("0"), Ok(0));
        assert!(parse_version("").is_err());
        assert!(parse_version("-1").is_err());
        assert!(parse_version("v2").is_err());
    }

    #[test]
    fn decision_options_split_publish_and_review() {
        assert_eq!(
            decision_options(true).to_vec(),
            vec!["publish-approved", "publish-denied"]
        );
        assert_eq!(decision_options(false).len(), 4);
        assert!(decision_options(false).contains(&"sent-for-review"));
        assert!(decision_options(false).contains(&"pending"));
    }

    #[test]
    fn initial_publish_ready_requires_approved_decision() {
        assert!(initial_publish_ready("publish-approved"));
        for decision in ["pending", "publish-denied", "sent-for-review"] {
            assert!(!initial_publish_ready(decision), "{decision}");
        }
    }

    #[test]
    fn submission_lines_come_from_rows_only() {
        let rows = vec![SubmissionRow {
            id: 7,
            menu_id: "shift-record".to_owned(),
            company_id: "company".to_owned(),
            version: 2,
            actor_id: "actor-1".to_owned(),
            values: serde_json::json!({"note": "done"}),
        }];
        let lines = submission_rows(&rows);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].id, 7);
        assert_eq!(lines[0].head, "shift-record · v2 · actor-1");
        assert_eq!(lines[0].values, "{\"note\":\"done\"}");
        let receipt = SubmissionReceipt {
            menu_id: "shift-record".to_owned(),
            company_id: "company".to_owned(),
            version: 2,
            collection: "ext_shift_records".to_owned(),
            values: serde_json::json!({"note": "done"}),
            extension_values: serde_json::json!({"shift.note": "done"}),
        };
        assert_eq!(
            receipt_line(&receipt),
            "shift-record · v2 · ext_shift_records"
        );
    }

    struct Fake;

    impl MenuEditorPort for Fake {}

    #[derive(Clone, PartialEq)]
    struct EditorProps {
        port: PortRef,
    }

    fn editor_root(props: EditorProps) -> Element {
        MenuEditor(props.port.0, "acme".to_owned())
    }

    #[test]
    fn impact_lines_mirror_ts_rendering() {
        let impact = PermissionImpact {
            menu_id: "shift-record".to_owned(),
            company_id: "company".to_owned(),
            published_version: 2,
            draft_version: 3,
            impact_level: "high".to_owned(),
            reasons: vec!["audience-narrowed".to_owned()],
            affected_fields: vec![
                AffectedField {
                    name: "note".to_owned(),
                    sensitive: false,
                    added: false,
                    removed: false,
                },
                AffectedField {
                    name: "amount".to_owned(),
                    sensitive: true,
                    added: true,
                    removed: false,
                },
            ],
            denied_by_change: vec![PermissionImpactChange {
                field: "note".to_owned(),
                action: "write".to_owned(),
                sensitive: false,
                tags: vec!["*".to_owned()],
            }],
            gained_by_change: vec![PermissionImpactChange {
                field: "amount".to_owned(),
                action: "write".to_owned(),
                sensitive: true,
                tags: vec!["managers".to_owned()],
            }],
            affected_records: 1,
            records_examined: 2,
        };
        assert_eq!(
            impact_headline(&impact),
            "shift-record · impact high · published v2 → draft v3"
        );
        assert_eq!(impact_reasons_line(&impact), "audience-narrowed");
        assert_eq!(
            affected_fields_line(&impact),
            "note, amount (money) (added)"
        );
        assert_eq!(
            impact_records_line(&impact),
            "Stored records using an affected field: 1 of 2 examined"
        );
        assert_eq!(
            access_change_line(&impact.denied_by_change[0], false),
            "note write — loses *"
        );
        assert_eq!(
            access_change_line(&impact.gained_by_change[0], true),
            "amount write (money field) — gains managers"
        );
        let empty = PermissionImpact {
            reasons: Vec::new(),
            affected_fields: Vec::new(),
            ..impact
        };
        assert_eq!(impact_reasons_line(&empty), "none");
        assert_eq!(affected_fields_line(&empty), "none");
    }

    #[test]
    fn menu_editor_mounts_all_panels() {
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            editor_root,
            EditorProps {
                port: PortRef(Arc::new(Fake)),
            },
        );
        let mutations = dom.rebuild_to_vec();
        let text = format!("{mutations:?}");
        assert!(text.contains("Supplementary menu editor"));
        assert!(text.contains("Generate a supplementary menu draft"));
        assert!(text.contains("Pending menu review"));
        assert!(text.contains("Menu permission impact"));
        assert!(text.contains("Menu submissions"));
    }
}
