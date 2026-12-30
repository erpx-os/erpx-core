use dioxus::prelude::*;

#[cfg(target_arch = "wasm32")]
pub(super) const SELECTOR_KEY: &str = "erpx:standalone-company";

pub(super) fn valid_company_selector(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && !value.starts_with(' ')
        && !value.ends_with(' ')
        && value.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
}

pub(super) fn live_at(work: &erpx_client::WorkContext, now_ms: i64) -> bool {
    now_ms > 0
        && work.valid()
        && matches!(work.expires_at(), Some(expires) if expires > now_ms)
}

pub(super) fn context_live(work: &erpx_client::WorkContext) -> bool {
    live_at(work, now_millis())
}

pub(super) fn confirmed_selector(
    work: Option<&erpx_client::WorkContext>,
    expired: bool,
    now_ms: i64,
) -> Option<String> {
    if expired || now_ms <= 0 {
        return None;
    }
    let work = work.filter(|work| live_at(work, now_ms))?;
    work.company_id()
        .filter(|company| valid_company_selector(company))
        .map(str::to_owned)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Confirmed {
    pub(super) company: String,
    pub(super) company_slug: Option<String>,
    pub(super) company_name: Option<String>,
    pub(super) role: Option<String>,
    pub(super) branch_slug: Option<String>,
    pub(super) department_slug: Option<String>,
    pub(super) user: Option<String>,
    pub(super) expires_at: i64,
}

#[derive(Clone)]
pub struct CompanySelector {
    confirmed: Signal<Option<Confirmed>>,
}

impl CompanySelector {
    pub fn get(&self) -> Option<String> {
        self.confirmed
            .read()
            .as_ref()
            .and_then(|confirmed| confirmed_live(confirmed, now_millis()))
    }

    pub(super) fn set(&self, next: Option<Confirmed>) {
        let mut confirmed = self.confirmed;
        let current = { confirmed.read().clone() };
        if current != next {
            confirmed.set(next);
        }
    }

    fn snapshot(&self) -> Option<Confirmed> {
        self.confirmed
            .read()
            .as_ref()
            .filter(|confirmed| confirmed_live(confirmed, now_millis()).is_some())
            .cloned()
    }
}

pub fn provide_company_selector() -> CompanySelector {
    let confirmed = use_signal(|| None::<Confirmed>);
    use_context_provider(|| CompanySelector { confirmed })
}

pub(super) fn try_context<T: Clone + 'static>() -> Option<T> {
    let runtime = dioxus::dioxus_vdom::Runtime::try_current()?;
    runtime.try_current_scope_id()?;
    try_consume_context::<T>()
}

pub fn company_selector() -> Option<String> {
    try_context::<CompanySelector>().and_then(|selector| selector.get())
}

pub(super) fn company_snapshot() -> Option<Confirmed> {
    try_context::<CompanySelector>().and_then(|selector| selector.snapshot())
}

pub(super) fn selector_next(
    work: Option<&erpx_client::WorkContext>,
    expired: bool,
    denied: bool,
    now_ms: i64,
) -> Option<Confirmed> {
    if expired || denied {
        return None;
    }
    let company = confirmed_selector(work, false, now_ms)?;
    let expires_at = work.and_then(|work| work.expires_at())?;
    let work = work?;
    (expires_at > now_ms).then_some(Confirmed {
        company,
        company_slug: work.company_slug().map(str::to_owned),
        company_name: work.company_name().map(str::to_owned),
        role: work.role().map(str::to_owned),
        branch_slug: work.branch_slug().map(str::to_owned),
        department_slug: work.department_slug().map(str::to_owned),
        user: work.user_id().map(str::to_owned),
        expires_at,
    })
}

pub(super) fn confirmed_live(confirmed: &Confirmed, now_ms: i64) -> Option<String> {
    (now_ms > 0 && confirmed.expires_at > now_ms && valid_company_selector(&confirmed.company))
        .then(|| confirmed.company.clone())
}

pub(super) fn selector_stamp(confirmed: Option<&Confirmed>) -> String {
    confirmed.map_or_else(String::new, |confirmed| {
        format!(
            "{}/{}/{}/{}/{}/{}",
            confirmed.company,
            confirmed.company_slug.as_deref().unwrap_or_default(),
            confirmed.role.as_deref().unwrap_or_default(),
            confirmed.branch_slug.as_deref().unwrap_or_default(),
            confirmed.department_slug.as_deref().unwrap_or_default(),
            confirmed.user.as_deref().unwrap_or_default()
        )
    })
}

#[cfg(target_arch = "wasm32")]
pub(super) fn now_millis() -> i64 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map(|performance| (performance.time_origin() + performance.now()) as i64)
        .unwrap_or(0)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(target_arch = "wasm32")]
pub(super) fn store_company_selector(value: &str) {
    if let Some(storage) = web_sys::window().and_then(|window| window.session_storage().ok().flatten()) {
        let _ = storage.set_item(SELECTOR_KEY, value);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn store_company_selector(_value: &str) {}

#[cfg(target_arch = "wasm32")]
pub(super) fn clear_company_selector() {
    if let Some(storage) = web_sys::window().and_then(|window| window.session_storage().ok().flatten()) {
        let _ = storage.remove_item(SELECTOR_KEY);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn clear_company_selector() {}

#[cfg(target_arch = "wasm32")]
pub(super) fn stored_company_selector() -> Option<String> {
    let storage =
        web_sys::window().and_then(|window| window.session_storage().ok().flatten())?;
    let value = storage.get_item(SELECTOR_KEY).ok().flatten()?;
    if valid_company_selector(&value) {
        Some(value)
    } else {
        clear_company_selector();
        None
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn stored_company_selector() -> Option<String> {
    None
}
