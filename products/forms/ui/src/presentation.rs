use erpx_client::wire::escape;

use crate::attempt::View;
use crate::port::{Field, FormError, Presentation};

pub(crate) const CSS: &str = ".frm-root{font-family:var(--ui-font-sans,system-ui,sans-serif);color:var(--ui-ink-strong,#17202b);background:var(--ui-card,#fff)}\
.frm-card{max-width:680px;margin:3rem auto;padding:var(--ui-space-4,1rem)}\
.frm-title{font-size:var(--ui-type-page,1.75rem);margin:0 0 .5rem}\
.frm-muted{color:var(--ui-muted,#4b5b6b)}\
.frm-input{width:100%;box-sizing:border-box;padding:.5rem;margin:.25rem 0 .75rem;border:1px solid var(--ui-line-strong,#9db0c3);border-radius:var(--ui-radius-md,.375rem);background:var(--ui-card,#fff);color:var(--ui-ink-strong,#17202b);font:inherit}\
.frm-label{display:block;font-weight:600;margin-top:.5rem}\
.frm-btn{background:var(--ui-brand,#1450a0);color:var(--ui-on-brand,#fff);border:0;border-radius:var(--ui-radius-md,.375rem);padding:.5rem 1rem;cursor:pointer;font:inherit}\
.frm-btn-ghost{background:var(--ui-card,#fff);color:var(--ui-brand,#1450a0);border:1px solid var(--ui-brand,#1450a0);margin-left:.5rem}\
.frm-btn:disabled{opacity:.55;cursor:not-allowed}\
.frm-btn[aria-disabled=\"true\"]{opacity:.55;cursor:not-allowed}\
.frm-root :focus-visible{outline:3px solid var(--ui-brand,#1450a0);outline-offset:2px}\
.frm-error{color:var(--ui-red,#a11d21)}\
.frm-load-error{border:1px solid var(--ui-line-strong,#e5b4b6);background:var(--ui-red-soft,#fdf1f1);border-radius:var(--ui-radius-md,.375rem);padding:.75rem;margin:1rem 0}\
.frm-media{width:100%;height:auto;object-fit:contain}\
.frm-note{color:var(--ui-muted,#4b5b6b);font-size:.875rem}\
.frm-leave{border:1px solid var(--ui-line-strong,#9db0c3);border-radius:var(--ui-radius-md,.375rem);padding:.75rem;margin:1rem 0}\
.frm-btn-danger{background:var(--ui-red,#a11d21);color:var(--ui-on-brand,#fff);margin-left:.5rem}\
@media (prefers-reduced-motion:reduce){.frm-root,.frm-root *{transition:none!important;animation:none!important;scroll-behavior:auto!important}}";

pub fn intro_text(presentation: &Presentation) -> String {
    presentation
        .headline
        .clone()
        .or_else(|| presentation.summary.clone())
        .unwrap_or_else(|| "Contact our team.".to_owned())
}

pub fn show_approved(presentation: &Presentation) -> bool {
    presentation.approved_text || presentation.media.is_some()
}

pub(crate) fn approved_lines(presentation: &Presentation) -> (Option<String>, Option<String>) {
    if presentation.approved_text {
        (presentation.headline.clone(), presentation.summary.clone())
    } else {
        (None, None)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Invalid {
    pub name: bool,
    pub detail: bool,
    pub brief: bool,
    pub consent: bool,
}

pub fn invalid_fields(field: Option<Field>) -> Invalid {
    match field {
        Some(Field::Name) => Invalid {
            name: true,
            ..Default::default()
        },
        Some(Field::Detail) => Invalid {
            detail: true,
            ..Default::default()
        },
        Some(Field::Brief) => Invalid {
            brief: true,
            ..Default::default()
        },
        Some(Field::Consent) => Invalid {
            consent: true,
            ..Default::default()
        },
        _ => Invalid::default(),
    }
}

pub fn error_focus(
    local: Option<&(Option<Field>, FormError)>,
    view: &View,
) -> Option<(&'static str, String)> {
    if let Some((field, error)) = local {
        let target = match field {
            Some(Field::Name) => "frm-name",
            Some(Field::Detail) => "frm-detail",
            Some(Field::Brief) => "frm-brief",
            Some(Field::Consent) => "frm-consent",
            _ => "frm-form-error",
        };
        return Some((target, format!("local:{field:?}:{}", error.message())));
    }
    match view {
        View::Failed(error) => Some(("frm-submit-error", format!("failed:{}", error.message()))),
        View::Uncertain(error) => {
            Some(("frm-submit-error", format!("uncertain:{}", error.message())))
        }
        View::Recorded(receipt, true) => Some((
            "frm-thanks",
            format!("recorded:{}:{}", receipt.id, receipt.status),
        )),
        _ => None,
    }
}

pub fn media_url(base_url: &str, holding_slug: &str, media_id: &str) -> String {
    format!(
        "{}/api/public/holdings/{}/media-publications/{}/content",
        base_url.trim_end_matches('/'),
        escape(holding_slug),
        escape(media_id)
    )
}
