use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    CampaignReceipt, CreateCampaign, MarketingCampaignCreatePort, build_create_campaign,
};
use crate::screens::CSS;

#[derive(Clone)]
struct CreatePort(Arc<dyn MarketingCampaignCreatePort>);

impl PartialEq for CreatePort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) && self.0.scope_stamp() == other.0.scope_stamp()
    }
}

fn flight_stamp(port: &Arc<dyn MarketingCampaignCreatePort>) -> String {
    let ptr = Arc::as_ptr(port) as *const () as usize;
    format!("{ptr:x}\u{1f}{}", port.scope_stamp())
}

fn scope_key(holding_slug: &str, port: &Arc<dyn MarketingCampaignCreatePort>) -> String {
    format!("{holding_slug}\u{1f}{}", flight_stamp(port))
}

fn receipt_matches(built: &CreateCampaign, receipt: &CampaignReceipt) -> bool {
    !receipt.id.trim().is_empty()
        && receipt.id == receipt.id.trim()
        && receipt.version == 1
        && receipt.code == built.code
        && receipt.name == built.name
}

fn completion_stale(
    current_scope: &str,
    scope_at: &str,
    current_generation: i64,
    generation_at: i64,
    port_scope: &str,
) -> bool {
    current_scope != scope_at || current_generation != generation_at || port_scope != scope_at
}

pub fn campaign_create_receipt_line(receipt: &CampaignReceipt) -> String {
    format!(
        "Campaign {} \"{}\" created ({}), version {}.",
        receipt.code, receipt.name, receipt.id, receipt.version
    )
}

#[allow(non_snake_case)]
pub fn MarketingCampaignCreatePanel(
    port: Arc<dyn MarketingCampaignCreatePort>,
    holding_slug: String,
    on_created: Option<EventHandler<()>>,
) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        MarketingCampaignCreateBodyView { key: "{scope}", port: CreatePort(port), holding_slug: holding_slug, on_created: on_created }
    }
}

#[component]
fn MarketingCampaignCreateBodyView(
    port: CreatePort,
    holding_slug: String,
    on_created: Option<EventHandler<()>>,
) -> Element {
    campaign_create_body(port.0, holding_slug, on_created)
}

fn campaign_create_body(
    port: Arc<dyn MarketingCampaignCreatePort>,
    holding_slug: String,
    on_created: Option<EventHandler<()>>,
) -> Element {
    let mut scope_sig = use_signal(|| scope_key(&holding_slug, &port));
    let scope_now = scope_key(&holding_slug, &port);
    let mut f_code = use_signal(String::new);
    let mut f_name = use_signal(String::new);
    let mut create_error = use_signal(|| None::<String>);
    let mut create_receipt = use_signal(|| None::<String>);
    let mut creating = use_signal(|| false);
    let mut pending_create = use_signal(|| None::<(CreateCampaign, Option<CampaignReceipt>)>);
    let mut gen_sig = use_signal(|| 0_i64);
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now.clone());
        let mut held = gen_sig;
        let next_generation = *held.peek() + 1;
        held.set(next_generation);
        let mut held = f_code;
        held.set(String::new());
        let mut held = f_name;
        held.set(String::new());
        let mut held = create_error;
        held.set(None);
        let mut held = create_receipt;
        held.set(None);
        let mut held = creating;
        held.set(false);
        let mut held = pending_create;
        held.set(None);
    }
    let available = !holding_slug.trim().is_empty();
    let submit_port = port.clone();
    let submit_slug = holding_slug.clone();
    let submit_scope = scope_now.clone();
    let live_scope = scope_sig;
    let live_gen = gen_sig;
    let submit_done = on_created;
    let submit = move |_: MouseEvent| {
        if creating.read().clone() {
            return;
        }
        if submit_slug.trim().is_empty() {
            let mut held = create_error;
            held.set(Some(
                "Campaign creation is unavailable in this workspace.".to_owned(),
            ));
            return;
        }
        let built = match build_create_campaign(&f_code.read().clone(), &f_name.read().clone()) {
            Ok(built) => built,
            Err(error) => {
                let mut held = create_error;
                held.set(Some(error.to_string()));
                return;
            }
        };
        let pending = pending_create.read().clone();
        match &pending {
            Some((held_input, Some(receipt))) if *held_input == built => {
                let mut held = create_receipt;
                held.set(Some(campaign_create_receipt_line(receipt)));
                let mut held = create_error;
                held.set(None);
                let mut held_code = f_code;
                held_code.set(String::new());
                let mut held_name = f_name;
                held_name.set(String::new());
                let mut held_pending = pending_create;
                held_pending.set(None);
                if let Some(handler) = &submit_done {
                    handler.call(());
                }
                return;
            }
            _ => {}
        }
        let mut busy = creating;
        busy.set(true);
        let mut held_pending = pending_create;
        held_pending.set(Some((built.clone(), None)));
        let p = submit_port.clone();
        let slug_at = submit_slug.clone();
        let scope_at = submit_scope.clone();
        let live_scope = live_scope;
        let live_gen = live_gen;
        let generation_at = *live_gen.peek();
        let on_created = submit_done;
        spawn(async move {
            if completion_stale(
                &live_scope.peek().clone(),
                &scope_at,
                *live_gen.peek(),
                generation_at,
                &scope_key(&slug_at, &p),
            ) {
                return;
            }
            let outcome = p.create_campaign(&built).await;
            if completion_stale(
                &live_scope.peek().clone(),
                &scope_at,
                *live_gen.peek(),
                generation_at,
                &scope_key(&slug_at, &p),
            ) {
                return;
            }
            match outcome {
                Ok(receipt) if receipt_matches(&built, &receipt) => {
                    let mut held_pending = pending_create;
                    held_pending.set(Some((built.clone(), Some(receipt.clone()))));
                    let mut held_receipt = create_receipt;
                    held_receipt.set(Some(campaign_create_receipt_line(&receipt)));
                    let mut held_code = f_code;
                    held_code.set(String::new());
                    let mut held_name = f_name;
                    held_name.set(String::new());
                    let mut held_error = create_error;
                    held_error.set(None);
                    let mut busy = creating;
                    busy.set(false);
                    if let Some(on_created) = on_created {
                        on_created.call(());
                    }
                }
                Ok(_) => {
                    let mut held = create_error;
                    held.set(Some(
                        "conflict: the campaign was not confirmed as recorded; your entries were kept, review the campaign list before creating again"
                            .to_owned(),
                    ));
                    let mut busy = creating;
                    busy.set(false);
                }
                Err(error) => {
                    let mut held = create_error;
                    held.set(Some(error.to_string()));
                    let mut busy = creating;
                    busy.set(false);
                }
            }
        });
    };
    let code_text = f_code.read().clone();
    let name_text = f_name.read().clone();
    let error_now = create_error.read().clone();
    let receipt_now = create_receipt.read().clone();
    let creating_now = creating.read().clone();
    let label = if creating_now {
        "Creating…"
    } else {
        "Create campaign"
    };
    rsx! {
        section { class: "marketing-card", aria_label: "Create campaign",
            style { "{CSS}" }
            h2 { class: "marketing-h2", "Create campaign" }
            if !available {
                p { class: "marketing-error", role: "alert", "Campaign creation is unavailable in this workspace." }
            }
            label { class: "marketing-form-label",
                "Code"
                input {
                    class: "marketing-input",
                    r#type: "text",
                    value: "{code_text}",
                    maxlength: "60",
                    disabled: !available,
                    oninput: move |event| {
                        let mut held = f_code;
                        held.set(event.value());
                    },
                }
            }
            label { class: "marketing-form-label",
                "Name"
                input {
                    class: "marketing-input",
                    r#type: "text",
                    value: "{name_text}",
                    maxlength: "160",
                    disabled: !available,
                    oninput: move |event| {
                        let mut held = f_name;
                        held.set(event.value());
                    },
                }
            }
            p { class: "marketing-muted", "The code is unique within the company and uses letters, digits, dashes or underscores." }
            if let Some(message) = error_now {
                p { class: "marketing-error", role: "alert", "{message}" }
            }
            if let Some(message) = receipt_now {
                p { class: "marketing-muted", "{message}" }
            }
            button {
                class: "marketing-button",
                r#type: "button",
                disabled: creating_now || !available,
                onclick: submit,
                "{label}"
            }
        }
    }
}
