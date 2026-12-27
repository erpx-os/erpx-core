pub mod http;
pub mod legal_wire;
pub mod outbox;
pub mod wire;
pub mod workspace_submission;
#[cfg(any(target_arch = "wasm32", test))]
pub mod visit_download;

pub use http::{
    CLIENT_MAX_API_VERSION, CLIENT_MIN_API_VERSION, ClientProbe, HttpError, HttpInbox, HttpSession,
    Transport, TransportResponse,
};
pub use outbox::{Draft, Entry, Fact, MemStore, Outbox, Plan, Queued, State, Store};

pub const BLITZ: bool = cfg!(feature = "blitz");
pub const DATE_INPUT_TYPE: &str = if BLITZ { "text" } else { "date" };
pub const DATE_INPUT_PLACEHOLDER: &str = "YYYY-MM-DD";

#[cfg(target_arch = "wasm32")]
pub use http::Browser;

#[cfg(not(target_arch = "wasm32"))]
pub fn now_ms() -> Option<i64> {
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    i64::try_from(elapsed.as_millis()).ok()
}

#[cfg(target_arch = "wasm32")]
pub fn now_ms() -> Option<i64> {
    let clock = web_sys::window()?.performance()?;
    let millis = clock.time_origin() + clock.now();
    (0.0..i64::MAX as f64).contains(&millis).then_some(millis as i64)
}

pub(crate) fn trusted_max(first: Option<i64>, second: Option<i64>) -> Option<i64> {
    match (first, second) {
        (Some(first), Some(second)) => Some(first.max(second)),
        (Some(first), None) => Some(first),
        (None, Some(second)) => Some(second),
        (None, None) => None,
    }
}

pub(crate) fn lease_expired_at(
    expires: Option<i64>,
    now: Option<i64>,
    last_checked: Option<i64>,
) -> bool {
    let Some(expires) = expires else {
        return false;
    };
    match trusted_max(now, last_checked) {
        Some(trusted) => expires <= trusted,
        None => true,
    }
}

pub fn new_intent_nonce() -> Option<String> {
    let mut bytes = [0u8; 16];
    random_bytes(&mut bytes)?;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut nonce = String::with_capacity(32);
    for byte in bytes {
        nonce.push(char::from(HEX[usize::from(byte >> 4)]));
        nonce.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    Some(nonce)
}

#[cfg(target_arch = "wasm32")]
fn random_bytes(bytes: &mut [u8]) -> Option<()> {
    let crypto = web_sys::window()?.crypto().ok()?;
    crypto.get_random_values_with_u8_array(bytes).ok()?;
    Some(())
}

#[cfg(not(target_arch = "wasm32"))]
fn random_bytes(bytes: &mut [u8]) -> Option<()> {
    getrandom::fill(bytes).ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiMatch {
    Current(i64),
    Previous(i64),
    Incompatible,
}

impl ApiMatch {
    pub fn negotiated(self) -> Option<i64> {
        match self {
            Self::Current(version) | Self::Previous(version) => Some(version),
            Self::Incompatible => None,
        }
    }

    pub fn allows_writes(self, server_writes_allowed: bool) -> bool {
        matches!(self, Self::Current(_)) && server_writes_allowed
    }
}

pub fn negotiate_api(
    client_min: i64,
    client_max: i64,
    server_min: i64,
    server_max: i64,
) -> ApiMatch {
    if client_min > client_max || server_min > server_max {
        return ApiMatch::Incompatible;
    }
    let floor = client_min.max(client_max.saturating_sub(1));
    let hi = client_max.min(server_max);
    let lo = client_min.max(server_min);
    if lo > hi || hi < floor {
        return ApiMatch::Incompatible;
    }
    if hi == client_max {
        ApiMatch::Current(hi)
    } else {
        ApiMatch::Previous(hi)
    }
}

pub fn negotiate_server_api(server_min: i64, server_max: i64) -> ApiMatch {
    negotiate_api(
        CLIENT_MIN_API_VERSION,
        CLIENT_MAX_API_VERSION,
        server_min,
        server_max,
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u64,
    pub title: String,
    pub context: String,
    pub done: bool,
    pub href: Option<String>,
    pub source_id: Option<String>,
    pub created_at: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    pub loaded: usize,
    pub open: usize,
    pub done: usize,
    pub total_known: Option<usize>,
}

impl Counts {
    pub fn complete(&self) -> bool {
        self.total_known.is_some()
    }
}

const MAX_REVISION: u64 = 9_007_199_254_740_991;

pub(crate) const COMPANY_HEADER: &str = "x-erpx-context-company";
pub(crate) const ASSIGNMENT_HEADER: &str = "x-erpx-context-assignment";
pub(crate) const REVISION_HEADER: &str = "x-erpx-context-revision";
pub(crate) const ASSIGNMENT_VERSION_HEADER: &str = "x-erpx-context-assignment-version";
pub(crate) const BRANCH_HEADER: &str = "x-erpx-workspace-branch";
pub(crate) const DEPARTMENT_HEADER: &str = "x-erpx-workspace-department";
pub(crate) const MODULE_HEADER: &str = "x-erpx-context-module";
pub(crate) const DESTINATION_HEADER: &str = "x-erpx-context-destination";
pub(crate) const PROOF_HEADER: &str = "x-erpx-context-proof";
pub(crate) const REQUESTED_COMPANY_HEADER: &str = "x-erpx-requested-company";
pub(crate) const RECEIPT_VERSION_HEADER: &str = "x-erpx-receipt-version";
pub(crate) const HEADER_NAMES: [&str; 10] = [
    COMPANY_HEADER,
    ASSIGNMENT_HEADER,
    REVISION_HEADER,
    ASSIGNMENT_VERSION_HEADER,
    BRANCH_HEADER,
    DEPARTMENT_HEADER,
    MODULE_HEADER,
    DESTINATION_HEADER,
    PROOF_HEADER,
    RECEIPT_VERSION_HEADER,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
    company: String,
    assignment: String,
    revision: u64,
    assignment_version: u64,
    branch: Option<String>,
    department: Option<String>,
    module: Option<String>,
    destination: Option<String>,
    proof: Option<String>,
}

fn printable(value: &str) -> bool {
    !value.is_empty() && value.len() <= 256 && value.chars().all(|ch| (' '..='~').contains(&ch))
}

fn header_safe(value: &str) -> bool {
    !value.is_empty() && value.len() <= 8192 && value.chars().all(|ch| (' '..='~').contains(&ch))
}

pub fn normalize_fingerprint(value: &str) -> Option<String> {
    let compact: String = value.chars().filter(|ch| *ch != ':').collect();
    if compact.len() != 64 || !compact.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(compact.to_ascii_uppercase())
}

pub fn fingerprint_matches(pinned: &str, presented: &str) -> bool {
    let (Some(want), Some(got)) = (
        normalize_fingerprint(pinned),
        normalize_fingerprint(presented),
    ) else {
        return false;
    };
    let diff = want
        .bytes()
        .zip(got.bytes())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b));
    diff == 0
}

pub fn slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

pub fn slug_for_host(host: &str) -> Option<&'static str> {
    let lowered = host.to_ascii_lowercase();
    let host = lowered.strip_suffix(":443").unwrap_or(&lowered);
    match host {
        "acme.jesadakorn.com" => Some("acme"),
        "northstar.jesadakorn.com" => Some("northstar"),
        "admin.jesadakorn.com" => Some("erpx"),
        "ezze-dev.jesadakorn.com" => Some("ezze"),
        "acme.erpxbrowser.test:3102" => Some("acme"),
        "northstar.erpxbrowser.test:3102" => Some("northstar"),
        "admin.erpxbrowser.test:3102" => Some("erpx"),
        "127.0.0.1" | "localhost" | "::1" => Some("local"),
        _ => None,
    }
}

pub fn slug_from(preferred: Option<&str>, host: Option<&str>) -> String {
    if let Some(slug) = preferred.filter(|slug| !slug.is_empty()) {
        return slug.to_owned();
    }
    host.and_then(slug_for_host)
        .map(str::to_owned)
        .unwrap_or_default()
}

impl Context {
    pub fn new(
        company: impl Into<String>,
        assignment: impl Into<String>,
        revision: u64,
        assignment_version: u64,
        branch: Option<String>,
        department: Option<String>,
    ) -> Option<Self> {
        let company = company.into();
        let assignment = assignment.into();
        if !printable(&company)
            || !printable(&assignment)
            || revision > MAX_REVISION
            || assignment_version == 0
            || branch.as_deref().is_some_and(|value| !slug(value))
            || department.as_deref().is_some_and(|value| !slug(value))
        {
            return None;
        }
        Some(Self {
            company,
            assignment,
            revision,
            assignment_version,
            branch,
            department,
            module: None,
            destination: None,
            proof: None,
        })
    }

    pub fn with_module(mut self, module: impl Into<String>) -> Self {
        let module = module.into();
        if slug(&module) {
            self.module = Some(module);
        }
        self
    }

    pub fn with_destination(mut self, destination: impl Into<String>) -> Self {
        let destination = destination.into();
        if slug(&destination) {
            self.destination = Some(destination);
        }
        self
    }

    pub fn with_proof(mut self, proof: impl Into<String>) -> Self {
        let proof = proof.into();
        if header_safe(&proof) {
            self.proof = Some(proof);
        }
        self
    }

    pub fn company(&self) -> &str {
        &self.company
    }

    pub fn assignment(&self) -> &str {
        &self.assignment
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn assignment_version(&self) -> u64 {
        self.assignment_version
    }

    pub fn branch(&self) -> Option<&str> {
        self.branch.as_deref()
    }

    pub fn department(&self) -> Option<&str> {
        self.department.as_deref()
    }

    pub fn module(&self) -> Option<&str> {
        self.module.as_deref()
    }

    pub fn destination(&self) -> Option<&str> {
        self.destination.as_deref()
    }

    pub fn proof(&self) -> Option<&str> {
        self.proof.as_deref()
    }

    pub(crate) fn headers(&self) -> Vec<(String, String)> {
        let mut headers = vec![
            (COMPANY_HEADER.to_owned(), self.company.clone()),
            (ASSIGNMENT_HEADER.to_owned(), self.assignment.clone()),
            (REVISION_HEADER.to_owned(), self.revision.to_string()),
            (
                ASSIGNMENT_VERSION_HEADER.to_owned(),
                self.assignment_version.to_string(),
            ),
        ];
        if let Some(branch) = &self.branch {
            headers.push((BRANCH_HEADER.to_owned(), branch.clone()));
        }
        if let Some(department) = &self.department {
            headers.push((DEPARTMENT_HEADER.to_owned(), department.clone()));
        }
        if let Some(module) = &self.module {
            headers.push((MODULE_HEADER.to_owned(), module.clone()));
        }
        if let Some(destination) = &self.destination {
            headers.push((DESTINATION_HEADER.to_owned(), destination.clone()));
        }
        if let Some(proof) = &self.proof {
            headers.push((PROOF_HEADER.to_owned(), proof.clone()));
        }
        headers
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ContextIdentity {
    company: String,
    assignment: String,
    revision: u64,
    assignment_version: u64,
    branch: Option<String>,
    department: Option<String>,
    module: Option<String>,
    destination: Option<String>,
    proof_present: bool,
}

impl ContextIdentity {
    pub fn of(context: &Context) -> Self {
        Self {
            company: context.company.clone(),
            assignment: context.assignment.clone(),
            revision: context.revision,
            assignment_version: context.assignment_version,
            branch: context.branch.clone(),
            department: context.department.clone(),
            module: context.module.clone(),
            destination: context.destination.clone(),
            proof_present: context.proof.is_some(),
        }
    }

    pub fn stamp_of(held: &Option<Context>) -> String {
        held.as_ref()
            .map_or_else(String::new, |context| Self::of(context).stamp())
    }

    pub fn stamp_with_user(held: &Option<Context>, user: Option<&str>) -> String {
        format!("{}|{}", Self::stamp_of(held), user.unwrap_or_default())
    }

    pub fn stamp_with_selector(base: &str, headers: &[(String, String)]) -> String {
        let count = headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(REQUESTED_COMPANY_HEADER))
            .count();
        let mut out = format!("{}:{}|{}|", base.len(), base, count);
        for (_, value) in headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(REQUESTED_COMPANY_HEADER))
        {
            out.push_str(&value.len().to_string());
            out.push(':');
            out.push_str(value);
            out.push(';');
        }
        out
    }

    pub fn matches(&self, context: &Context) -> bool {
        *self == Self::of(context)
    }

    pub fn stamp(&self) -> String {
        fn push(out: &mut String, value: &str) {
            out.push_str(&value.len().to_string());
            out.push(':');
            out.push_str(value);
            out.push(';');
        }
        fn push_opt(out: &mut String, value: &Option<String>) {
            match value {
                Some(value) => push(out, value),
                None => out.push_str("-;"),
            }
        }
        let mut out = String::new();
        push(&mut out, &self.company);
        push(&mut out, &self.assignment);
        push(&mut out, &self.revision.to_string());
        push(&mut out, &self.assignment_version.to_string());
        push_opt(&mut out, &self.branch);
        push_opt(&mut out, &self.department);
        push_opt(&mut out, &self.module);
        push_opt(&mut out, &self.destination);
        out.push_str(if self.proof_present { "1" } else { "0" });
        out
    }

    pub fn company(&self) -> &str {
        &self.company
    }

    pub fn assignment(&self) -> &str {
        &self.assignment
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn assignment_version(&self) -> u64 {
        self.assignment_version
    }

    pub fn branch(&self) -> Option<&str> {
        self.branch.as_deref()
    }

    pub fn department(&self) -> Option<&str> {
        self.department.as_deref()
    }

    pub fn module(&self) -> Option<&str> {
        self.module.as_deref()
    }

    pub fn destination(&self) -> Option<&str> {
        self.destination.as_deref()
    }

    pub fn proof_present(&self) -> bool {
        self.proof_present
    }
}

impl From<&Context> for ContextIdentity {
    fn from(context: &Context) -> Self {
        Self::of(context)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    id: String,
    label: String,
    permission: Option<String>,
}

impl Section {
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        permission: Option<String>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            permission,
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn permission(&self) -> Option<&str> {
        self.permission.as_deref()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preference {
    section_id: Option<String>,
    revision: u64,
}

impl Preference {
    pub fn new(section_id: Option<String>, revision: u64) -> Self {
        Self {
            section_id,
            revision,
        }
    }

    pub fn section_id(&self) -> Option<&str> {
        self.section_id.as_deref()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkContext {
    valid: bool,
    permissions: Vec<String>,
    modules: Vec<String>,
    user_id: Option<String>,
    company_id: Option<String>,
    company_slug: Option<String>,
    company_name: Option<String>,
    role: Option<String>,
    branch_slug: Option<String>,
    department_slug: Option<String>,
    expires_at: Option<i64>,
    last_checked: Option<i64>,
    sections: Vec<Section>,
}

impl WorkContext {
    pub fn new(
        valid: bool,
        permissions: Vec<String>,
        modules: Vec<String>,
        role: Option<String>,
        branch_slug: Option<String>,
        department_slug: Option<String>,
        expires_at: Option<i64>,
    ) -> Self {
        Self {
            valid,
            permissions,
            modules,
            user_id: None,
            company_id: None,
            company_slug: None,
            company_name: None,
            role,
            branch_slug,
            department_slug,
            expires_at,
            last_checked: None,
            sections: Vec::new(),
        }
    }

    pub(crate) fn with_trusted_last_checked(mut self, checked: Option<i64>) -> Self {
        self.last_checked = trusted_max(self.last_checked, checked);
        self
    }

    pub fn with_sections(mut self, sections: Vec<Section>) -> Self {
        self.sections = sections;
        self
    }

    pub fn with_user_id(mut self, user_id: Option<String>) -> Self {
        self.user_id = user_id;
        self
    }

    pub fn with_company(
        mut self,
        company_id: Option<String>,
        company_slug: Option<String>,
        company_name: Option<String>,
    ) -> Self {
        self.company_id = company_id;
        self.company_slug = company_slug;
        self.company_name = company_name;
        self
    }

    pub fn valid(&self) -> bool {
        self.valid
    }

    pub fn permissions(&self) -> &[String] {
        &self.permissions
    }

    pub fn modules(&self) -> &[String] {
        &self.modules
    }

    pub fn user_id(&self) -> Option<&str> {
        self.user_id.as_deref()
    }

    pub fn company_id(&self) -> Option<&str> {
        self.company_id.as_deref()
    }

    pub fn company_slug(&self) -> Option<&str> {
        self.company_slug.as_deref()
    }

    pub fn company_name(&self) -> Option<&str> {
        self.company_name.as_deref()
    }

    pub fn role(&self) -> Option<&str> {
        self.role.as_deref()
    }

    pub fn branch_slug(&self) -> Option<&str> {
        self.branch_slug.as_deref()
    }

    pub fn department_slug(&self) -> Option<&str> {
        self.department_slug.as_deref()
    }

    pub fn expires_at(&self) -> Option<i64> {
        self.expires_at
    }

    pub fn last_checked(&self) -> Option<i64> {
        self.last_checked
    }

    pub fn lease_expired(&self, now: Option<i64>) -> bool {
        lease_expired_at(self.expires_at, now, self.last_checked)
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }
}

pub trait InboxPort {
    fn items(&self) -> &[Item];
    fn complete(&mut self, id: u64) -> Result<(), String>;

    fn refresh(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn flush_pending(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn retry_pending(&mut self, id: u64) -> Result<(), String> {
        if self.items().iter().any(|item| item.id == id) {
            Err(format!("inbox item {id} is not pending"))
        } else {
            Err(format!("inbox item {id} was not found"))
        }
    }

    fn pending_completions(&self) -> Vec<u64> {
        Vec::new()
    }

    fn last_checked(&self) -> Option<i64> {
        None
    }

    fn session_expired(&self) -> bool {
        false
    }

    fn probe(&self) -> Option<&ClientProbe> {
        None
    }

    fn probe_required(&self) -> bool {
        false
    }

    fn context_conflict(&self) -> bool {
        false
    }

    fn work_context(&self) -> Option<&WorkContext> {
        None
    }

    fn context(&self) -> Option<&Context> {
        None
    }

    fn company_id(&self) -> Option<&str> {
        self.work_context().and_then(|work| work.company_id())
    }

    fn company_slug(&self) -> Option<&str> {
        self.work_context().and_then(|work| work.company_slug())
    }

    fn company_name(&self) -> Option<&str> {
        self.work_context().and_then(|work| work.company_name())
    }

    fn work_error(&self) -> Option<&str> {
        None
    }

    fn fetch_work_context(&mut self) -> Result<Option<WorkContext>, String> {
        Ok(None)
    }

    fn preference(&self) -> Option<&Preference> {
        None
    }

    fn fetch_preference(&mut self) -> Result<Option<Preference>, String> {
        Ok(None)
    }

    fn save_preference(
        &mut self,
        _section_id: Option<&str>,
        _expected_revision: u64,
    ) -> Result<Preference, String> {
        Err("workspace preference is not available".to_owned())
    }

    fn wire_id(&self, _id: u64) -> Option<&str> {
        None
    }

    fn has_more(&self) -> bool {
        false
    }

    fn load_more(&mut self) -> Result<usize, String> {
        Ok(0)
    }

    fn counts(&self) -> Counts {
        let items = self.items();
        let done = items.iter().filter(|item| item.done).count();
        Counts {
            loaded: items.len(),
            open: items.len() - done,
            done,
            total_known: Some(items.len()),
        }
    }
}

pub trait SessionPort {
    fn sign_out(&mut self) -> Result<(), HttpError> {
        Err(HttpError::Invalid("sign-out is not available".to_owned()))
    }

    fn signed_out(&self) -> bool {
        false
    }
}

pub struct MemoryInbox {
    items: Vec<Item>,
}

impl MemoryInbox {
    pub fn new(items: Vec<Item>) -> Self {
        Self { items }
    }

    fn sample() -> Self {
        Self::new(vec![
            Item {
                id: 1,
                title: "Approve the March payroll run for the Bangkok office".to_string(),
                context: "People & Payroll · 148 employees · net pay THB 4,280,500".to_string(),
                done: false,
                href: None,
                source_id: None,
                created_at: None,
            },
            Item {
                id: 2,
                title: "Release purchase order PO-10482 to the paper supplier".to_string(),
                context: "Procurement · Acme Stationery Co. · delivery due Friday".to_string(),
                done: false,
                href: None,
                source_id: None,
                created_at: None,
            },
            Item {
                id: 3,
                title: "Issue invoice INV-2026-0317 to Northstar Retail Group".to_string(),
                context: "Finance · THB 186,400 · payment terms Net 30".to_string(),
                done: false,
                href: None,
                source_id: None,
                created_at: None,
            },
            Item {
                id: 4,
                title: "Confirm the warehouse transfer for SKU-4410 to Chiang Mai".to_string(),
                context: "Inventory · 240 units · goods arrive Monday morning".to_string(),
                done: false,
                href: None,
                source_id: None,
                created_at: None,
            },
            Item {
                id: 5,
                title: "Schedule maintenance for compressor COMP-07 before the holiday shutdown"
                    .to_string(),
                context: "Maintenance · Plant 2 · technician Hex available Thursday".to_string(),
                done: false,
                href: None,
                source_id: None,
                created_at: None,
            },
        ])
    }
}

impl InboxPort for MemoryInbox {
    fn items(&self) -> &[Item] {
        &self.items
    }

    fn complete(&mut self, id: u64) -> Result<(), String> {
        let item = self
            .items
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or_else(|| format!("inbox item {id} was not found"))?;
        if item.done {
            return Err(format!("inbox item {id} is already completed"));
        }
        item.done = true;
        Ok(())
    }
}

pub struct Inbox<P = MemoryInbox> {
    inner: P,
    server: Option<String>,
    reconnect: bool,
    work_authority: Option<String>,
    context_authority: Option<String>,
}

impl Inbox {
    pub fn sample() -> Self {
        Self::new(MemoryInbox::sample())
    }
}

impl<P: InboxPort> Inbox<P> {
    pub fn new(inner: P) -> Self {
        let work_authority = inner.work_context().map(Self::work_stamp);
        let context_authority = inner
            .context()
            .map(|context| ContextIdentity::of(context).stamp());
        Self {
            inner,
            server: None,
            reconnect: false,
            work_authority,
            context_authority,
        }
    }

    fn work_stamp(work: &WorkContext) -> String {
        fn push(out: &mut String, value: &Option<String>) {
            match value {
                Some(value) => {
                    out.push_str(&value.len().to_string());
                    out.push(':');
                    out.push_str(value);
                    out.push(';');
                }
                None => out.push_str("-;"),
            }
        }
        let mut out = String::new();
        push(&mut out, &work.user_id);
        push(&mut out, &work.company_id);
        push(&mut out, &work.company_slug);
        push(&mut out, &work.role);
        push(&mut out, &work.branch_slug);
        push(&mut out, &work.department_slug);
        out
    }

    fn adopt_authority(&mut self) {
        self.work_authority = self.inner.work_context().map(Self::work_stamp);
        self.context_authority = self
            .inner
            .context()
            .map(|context| ContextIdentity::of(context).stamp());
    }

    fn authority_stale(&self) -> bool {
        let work_moved = match (&self.work_authority, self.inner.work_context()) {
            (Some(held), Some(work)) => held != &Self::work_stamp(work),
            _ => false,
        };
        let context_moved = match (&self.context_authority, self.inner.context()) {
            (Some(held), Some(context)) => held != &ContextIdentity::of(context).stamp(),
            _ => false,
        };
        work_moved || context_moved
    }

    pub fn change_server(&mut self, server: impl Into<String>) {
        let server = server.into().trim_end_matches('/').to_owned();
        if server.is_empty() || self.server.as_deref() == Some(server.as_str()) {
            return;
        }
        if self.server.is_some() {
            self.reconnect = true;
        }
        self.server = Some(server);
    }

    pub fn reconnect(&mut self) -> Result<(), String> {
        if !self.reconnect {
            return Ok(());
        }
        match self.inner.probe() {
            Some(probe) if probe.allows_writes() => {}
            Some(probe) => return Err(format!("writes blocked: {}", probe.reason)),
            None if self.inner.probe_required() => {
                return Err(
                    "writes blocked: version unverified: no probe has completed".to_owned(),
                )
            }
            None => {}
        }
        let fetched = self.inner.fetch_work_context()?;
        if self.inner.context_conflict() {
            return Err(
                "writes blocked: work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing"
                    .to_owned(),
            );
        }
        match self.inner.probe() {
            Some(probe) if probe.allows_writes() => {}
            Some(probe) => return Err(format!("writes blocked: {}", probe.reason)),
            None if self.inner.probe_required() => {
                return Err(
                    "writes blocked: version unverified: no probe has completed".to_owned(),
                )
            }
            None => {}
        }
        let work = fetched
            .or_else(|| self.inner.work_context().cloned())
            .map(|work| work.with_trusted_last_checked(self.inner.last_checked()));
        if let Some(work) = work {
            if !work.valid() {
                let reason = self
                    .inner
                    .work_error()
                    .unwrap_or("stale work context after server change")
                    .to_owned();
                return Err(format!("writes blocked: {reason}"));
            }
            if work.lease_expired(now_ms()) {
                return Err(
                    "writes blocked: work context expired: reload before writing".to_owned(),
                );
            }
        }
        self.adopt_authority();
        self.reconnect = false;
        Ok(())
    }

    pub fn context_conflict(&self) -> bool {
        self.reconnect || self.authority_stale() || self.inner.context_conflict()
    }

    pub fn items(&self) -> &[Item] {
        self.inner.items()
    }

    pub fn complete(&mut self, id: u64) -> Result<(), String> {
        self.gate_write()?;
        self.inner.complete(id)
    }

    pub fn refresh(&mut self) -> Result<(), String> {
        self.gate_stale()?;
        let result = self.inner.refresh();
        if result.is_ok() {
            self.adopt_authority();
        }
        result
    }

    pub fn flush_pending(&mut self) -> Result<(), String> {
        self.gate_write()?;
        self.inner.flush_pending()
    }

    pub fn retry_pending(&mut self, id: u64) -> Result<(), String> {
        self.gate_write()?;
        self.inner.retry_pending(id)
    }

    pub fn pending_completions(&self) -> Vec<u64> {
        self.inner.pending_completions()
    }

    pub fn last_checked(&self) -> Option<i64> {
        self.inner.last_checked()
    }

    pub fn session_expired(&self) -> bool {
        self.inner.session_expired() || self.lease_expired()
    }

    pub fn probe(&self) -> Option<&ClientProbe> {
        if self.context_conflict() {
            None
        } else {
            self.inner.probe()
        }
    }

    pub fn writes_allowed(&self) -> bool {
        if self.context_conflict() || self.session_expired() {
            return false;
        }
        match self.inner.probe() {
            Some(probe) => probe.allows_writes(),
            None => !self.inner.probe_required(),
        }
    }

    fn lease_expired(&self) -> bool {
        let now = now_ms();
        let Some(work) = self.inner.work_context() else {
            return false;
        };
        work.lease_expired(now)
            || lease_expired_at(work.expires_at(), now, self.inner.last_checked())
    }

    fn gate_stale(&self) -> Result<(), String> {
        if self.reconnect {
            return Err(
                "writes blocked: stale work context after server change: reconnect required"
                    .to_owned(),
            );
        }
        if self.inner.context_conflict() {
            return Err(
                "writes blocked: work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing"
                    .to_owned(),
            );
        }
        if self.authority_stale() {
            return Err(
                "writes blocked: work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing"
                    .to_owned(),
            );
        }
        Ok(())
    }

    fn gate_write(&self) -> Result<(), String> {
        self.gate_stale()?;
        if self.inner.session_expired() {
            return Err("writes blocked: session expired: reload before writing".to_owned());
        }
        if self.lease_expired() {
            return Err(
                "writes blocked: work context expired: reload before writing".to_owned(),
            );
        }
        match self.inner.probe() {
            Some(probe) if probe.allows_writes() => Ok(()),
            Some(probe) => Err(format!("writes blocked: {}", probe.reason)),
            None if self.inner.probe_required() => {
                Err("writes blocked: version unverified: no probe has completed".to_owned())
            }
            None => Ok(()),
        }
    }

    pub fn has_more(&self) -> bool {
        self.inner.has_more()
    }

    pub fn load_more(&mut self) -> Result<usize, String> {
        self.gate_stale()?;
        let result = self.inner.load_more();
        if result.is_ok() {
            self.adopt_authority();
        }
        result
    }

    pub fn wire_id(&self, id: u64) -> Option<&str> {
        self.inner.wire_id(id)
    }

    pub fn company_id(&self) -> Option<&str> {
        if self.context_conflict() {
            None
        } else {
            self.inner.company_id()
        }
    }

    pub fn company_slug(&self) -> Option<&str> {
        if self.context_conflict() {
            None
        } else {
            self.inner.company_slug()
        }
    }

    pub fn company_name(&self) -> Option<&str> {
        if self.context_conflict() {
            None
        } else {
            self.inner.company_name()
        }
    }

    pub fn counts(&self) -> Counts {
        self.inner.counts()
    }

    pub fn work_context(&self) -> Option<&WorkContext> {
        if self.context_conflict() {
            None
        } else {
            self.inner.work_context()
        }
    }

    pub fn context(&self) -> Option<&Context> {
        if self.context_conflict() {
            None
        } else {
            self.inner.context()
        }
    }

    pub fn work_error(&self) -> Option<&str> {
        self.inner.work_error()
    }

    pub fn fetch_work_context(&mut self) -> Result<Option<WorkContext>, String> {
        if self.reconnect {
            return Err(
                "writes blocked: stale work context after server change: reconnect required"
                    .to_owned(),
            );
        }
        let fetched = self.inner.fetch_work_context()?;
        self.adopt_authority();
        Ok(fetched.map(|work| work.with_trusted_last_checked(self.inner.last_checked())))
    }

    pub fn preference(&self) -> Option<&Preference> {
        if self.context_conflict() {
            None
        } else {
            self.inner.preference()
        }
    }

    pub fn fetch_preference(&mut self) -> Result<Option<Preference>, String> {
        self.gate_stale()?;
        self.inner.fetch_preference()
    }

    pub fn save_preference(
        &mut self,
        section_id: Option<&str>,
        expected_revision: u64,
    ) -> Result<Preference, String> {
        self.gate_write()?;
        self.inner.save_preference(section_id, expected_revision)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ApiMatch, BLITZ, CLIENT_MAX_API_VERSION, CLIENT_MIN_API_VERSION, ClientProbe, Context,
        ContextIdentity, DATE_INPUT_PLACEHOLDER, DATE_INPUT_TYPE, DESTINATION_HEADER,
        HEADER_NAMES, Inbox, InboxPort, Item, MODULE_HEADER,
        MemoryInbox, PROOF_HEADER, Preference, RECEIPT_VERSION_HEADER, REQUESTED_COMPANY_HEADER,
        Section, SessionPort, WorkContext, fingerprint_matches, lease_expired_at, negotiate_api,
        negotiate_server_api, new_intent_nonce, now_ms, normalize_fingerprint, slug_for_host,
        slug_from,
    };

    #[test]
    fn session_port_default_is_unavailable_and_not_revoked() {
        struct Stub;

        impl SessionPort for Stub {}

        let mut stub = Stub;
        assert!(!stub.signed_out());
        assert!(stub.sign_out().is_err());
    }

    #[test]
    fn date_input_type_matches_active_renderer() {
        assert_eq!(DATE_INPUT_TYPE, if BLITZ { "text" } else { "date" });
        assert_eq!(DATE_INPUT_PLACEHOLDER, "YYYY-MM-DD");
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn new_intent_nonce_is_fresh_lowercase_hex() {
        let first = new_intent_nonce().unwrap();
        let second = new_intent_nonce().unwrap();
        assert_eq!(first.len(), 32);
        assert!(
            first
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        );
        assert_ne!(first, second);
    }

    #[test]
    fn slug_for_host_maps_each_registered_holding_host_to_its_slug() {
        assert_eq!(slug_for_host("acme.jesadakorn.com"), Some("acme"));
        assert_eq!(slug_for_host("northstar.jesadakorn.com"), Some("northstar"));
        assert_eq!(slug_for_host("admin.jesadakorn.com"), Some("erpx"));
        assert_eq!(slug_for_host("ezze-dev.jesadakorn.com"), Some("ezze"));
    }

    #[test]
    fn slug_for_host_maps_loopback_hosts_to_the_local_slug() {
        assert_eq!(slug_for_host("localhost"), Some("local"));
        assert_eq!(slug_for_host("127.0.0.1"), Some("local"));
        assert_eq!(slug_for_host("::1"), Some("local"));
        assert_eq!(slug_for_host("LOCALHOST"), Some("local"));
        assert_eq!(slug_for_host("127.0.0.1:443"), Some("local"));
    }

    #[test]
    fn slug_for_host_maps_browser_loopback_registered_holdings() {
        assert_eq!(slug_for_host("acme.erpxbrowser.test:3102"), Some("acme"));
        assert_eq!(
            slug_for_host("northstar.erpxbrowser.test:3102"),
            Some("northstar")
        );
        assert_eq!(slug_for_host("admin.erpxbrowser.test:3102"), Some("erpx"));
        assert_eq!(slug_for_host("ACME.ERPXBROWSER.TEST:3102"), Some("acme"));
    }

    #[test]
    fn slug_for_host_rejects_unregistered_browser_loopback_hosts() {
        assert_eq!(slug_for_host("account.erpxbrowser.test:3102"), None);
        assert_eq!(slug_for_host("evil.erpxbrowser.test:3102"), None);
        assert_eq!(slug_for_host("ezze-dev.erpxbrowser.test:3102"), None);
        assert_eq!(slug_for_host("acme.erpxbrowser.test"), None);
        assert_eq!(slug_for_host("acme.erpxbrowser.test:3103"), None);
        assert_eq!(slug_for_host("acme.erpxbrowser.test:3104"), None);
        assert_eq!(slug_for_host("acme.erpxbrowser.test:443"), None);
    }

    #[test]
    fn slug_for_host_rejects_the_account_and_retired_console_hosts() {
        assert_eq!(slug_for_host("account-dev-erpx.jesadakorn.com"), None);
        assert_eq!(slug_for_host("console-dev-erpx.jesadakorn.com"), None);
    }

    #[test]
    fn slug_for_host_rejects_unknown_and_empty_hosts() {
        assert_eq!(slug_for_host("example.com"), None);
        assert_eq!(slug_for_host(""), None);
        assert_eq!(slug_for_host("acme.jesadakorn.com."), None);
    }

    #[test]
    fn slug_for_host_ignores_host_case_and_the_default_https_port() {
        assert_eq!(slug_for_host("ACME.JESADAKORN.COM"), Some("acme"));
        assert_eq!(slug_for_host("acme.jesadakorn.com:443"), Some("acme"));
        assert_eq!(slug_for_host("acme.jesadakorn.com:8443"), None);
    }

    #[test]
    fn slug_from_prefers_the_preferred_slug_over_the_host() {
        assert_eq!(
            slug_from(Some("custom"), Some("acme.jesadakorn.com")),
            "custom"
        );
        assert_eq!(slug_from(Some("custom"), Some("localhost")), "custom");
    }

    #[test]
    fn slug_from_derives_the_slug_from_the_host_without_a_preferred_slug() {
        assert_eq!(
            slug_from(None, Some("northstar.jesadakorn.com")),
            "northstar"
        );
        assert_eq!(slug_from(Some(""), Some("admin.jesadakorn.com")), "erpx");
        assert_eq!(slug_from(None, Some("localhost")), "local");
        assert_eq!(slug_from(None, Some("127.0.0.1")), "local");
    }

    #[test]
    fn slug_from_is_empty_without_a_preferred_slug_or_a_holding_host() {
        assert_eq!(slug_from(None, None), "");
        assert_eq!(slug_from(None, Some("account-dev-erpx.jesadakorn.com")), "");
        assert_eq!(slug_from(Some(""), None), "");
        assert_eq!(slug_from(None, Some("example.com")), "");
    }

    #[test]
    fn normalize_fingerprint_accepts_plain_and_colon_hex() {
        let plain = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let colon = "01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF";
        assert_eq!(
            normalize_fingerprint(plain),
            Some("0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF".to_owned())
        );
        assert_eq!(normalize_fingerprint(colon), normalize_fingerprint(plain));
    }

    #[test]
    fn normalize_fingerprint_rejects_short_long_and_non_hex() {
        for value in [
            "",
            "ab12",
            &"a".repeat(63),
            &"a".repeat(65),
            &"g".repeat(64),
        ] {
            assert_eq!(normalize_fingerprint(value), None, "{value}");
        }
    }

    #[test]
    fn fingerprint_matches_requires_exact_normalized_equality() {
        let pin = "a".repeat(64);
        assert!(fingerprint_matches(&pin, &"A".repeat(64)));
        assert!(fingerprint_matches(
            &pin,
            &format!("{}:{}", "aa".repeat(16), "aa".repeat(16))
        ));
        assert!(!fingerprint_matches(&pin, &"b".repeat(64)));
        assert!(!fingerprint_matches(&pin, "ab12"));
        assert!(!fingerprint_matches("ab12", &pin));
    }

    #[test]
    fn sample_has_five_pending_items() {
        let inbox = Inbox::sample();

        assert_eq!(inbox.items().len(), 5);
        assert_eq!(
            inbox.items().iter().map(|item| item.id).collect::<Vec<_>>(),
            vec![1, 2, 3, 4, 5]
        );
        assert!(inbox.items().iter().all(|item| !item.done));
        assert!(inbox.items().iter().all(|item| !item.title.is_empty()));
        assert!(inbox.items().iter().all(|item| !item.context.is_empty()));
    }

    #[test]
    fn sample_items_carry_no_link_source_or_created_at() {
        let inbox = Inbox::sample();

        assert!(inbox.items().iter().all(|item| item.href.is_none()
            && item.source_id.is_none()
            && item.created_at.is_none()));
    }

    #[test]
    fn complete_marks_only_the_named_item_done() {
        let mut inbox = Inbox::sample();

        assert_eq!(inbox.complete(3), Ok(()));

        assert!(inbox.items()[2].done);
        assert_eq!(inbox.items().iter().filter(|item| item.done).count(), 1);
    }

    #[test]
    fn complete_unknown_id_errors_without_mutating() {
        let mut inbox = Inbox::sample();

        assert_eq!(
            inbox.complete(99),
            Err("inbox item 99 was not found".to_string())
        );
        assert!(inbox.items().iter().all(|item| !item.done));
    }

    #[test]
    fn completing_twice_errors_and_stays_done() {
        let mut inbox = Inbox::sample();

        assert_eq!(inbox.complete(1), Ok(()));
        assert_eq!(
            inbox.complete(1),
            Err("inbox item 1 is already completed".to_string())
        );
        assert!(inbox.items()[0].done);
    }

    #[test]
    fn sample_wrapper_has_no_pending_expiry_or_last_checked() {
        let mut inbox = Inbox::sample();

        assert_eq!(inbox.refresh(), Ok(()));
        assert_eq!(inbox.flush_pending(), Ok(()));
        assert_eq!(
            inbox.retry_pending(1),
            Err("inbox item 1 is not pending".to_string())
        );
        assert!(inbox.pending_completions().is_empty());
        assert_eq!(inbox.last_checked(), None);
        assert!(!inbox.session_expired());
    }

    #[test]
    fn context_new_holds_the_complete_set_and_its_slugs() {
        let context = Context::new(
            "co-acme",
            "as-7",
            42,
            3,
            Some("bangkok".to_owned()),
            Some("payroll".to_owned()),
        )
        .unwrap();

        assert_eq!(context.company(), "co-acme");
        assert_eq!(context.assignment(), "as-7");
        assert_eq!(context.revision(), 42);
        assert_eq!(context.assignment_version(), 3);
        assert_eq!(context.branch(), Some("bangkok"));
        assert_eq!(context.department(), Some("payroll"));
    }

    #[test]
    fn context_new_accepts_the_revision_bounds_without_slugs() {
        for revision in [0, 9_007_199_254_740_991] {
            let context = Context::new("co-acme", "as-7", revision, 1, None, None).unwrap();

            assert_eq!(context.revision(), revision);
            assert_eq!(context.branch(), None);
            assert_eq!(context.department(), None);
        }
    }

    #[test]
    fn context_new_rejects_every_partial_or_invalid_set() {
        assert_eq!(Context::new("", "as-7", 42, 3, None, None), None);
        assert_eq!(Context::new("co-acme", "", 42, 3, None, None), None);
        assert_eq!(
            Context::new("co-acme", "as-7", 9_007_199_254_740_992, 3, None, None),
            None
        );
        assert_eq!(Context::new("co-acme", "as-7", 42, 0, None, None), None);
        assert_eq!(
            Context::new("co-acme", "as-7", 42, 3, Some("Bangkok".to_owned()), None),
            None
        );
        assert_eq!(
            Context::new("co-acme", "as-7", 42, 3, None, Some("pay roll".to_owned())),
            None
        );
        assert_eq!(
            Context::new("co-acme", "as-7", 42, 3, Some("a".repeat(129)), None),
            None
        );
        assert_eq!(
            Context::new("x".repeat(257), "as-7", 42, 3, None, None),
            None
        );
    }

    #[test]
    fn context_new_has_no_stamp_until_set() {
        let context = Context::new("co-acme", "as-7", 42, 3, None, None).unwrap();

        assert_eq!(context.module(), None);
        assert_eq!(context.destination(), None);
        assert_eq!(context.proof(), None);
        assert!(
            !context
                .headers()
                .iter()
                .any(|(name, _)| name == MODULE_HEADER
                    || name == DESTINATION_HEADER
                    || name == PROOF_HEADER)
        );
    }

    #[test]
    fn context_stamp_builders_hold_valid_values() {
        let context = Context::new("co-acme", "as-7", 42, 3, None, None)
            .unwrap()
            .with_module("pos")
            .with_destination("pos")
            .with_proof("__Host-erpx-product=abc123");

        assert_eq!(context.module(), Some("pos"));
        assert_eq!(context.destination(), Some("pos"));
        assert_eq!(context.proof(), Some("__Host-erpx-product=abc123"));
        let headers = context.headers();
        assert!(
            headers
                .iter()
                .any(|(name, value)| name == MODULE_HEADER && value == "pos")
        );
        assert!(
            headers
                .iter()
                .any(|(name, value)| name == DESTINATION_HEADER && value == "pos")
        );
        assert!(
            headers
                .iter()
                .any(|(name, value)| name == PROOF_HEADER && value == "__Host-erpx-product=abc123")
        );
    }

    #[test]
    fn context_stamp_builders_reject_invalid_values() {
        let context = Context::new("co-acme", "as-7", 42, 3, None, None)
            .unwrap()
            .with_module("POS")
            .with_destination("pos sale")
            .with_proof("abc\r\nx-erpx-context-module: crm");

        assert_eq!(context.module(), None);
        assert_eq!(context.destination(), None);
        assert_eq!(context.proof(), None);
    }

    #[test]
    fn context_identity_binds_every_context_field() {
        let base = ContextIdentity::of(
            &Context::new(
                "co-acme",
                "as-7",
                42,
                3,
                Some("bangkok".to_owned()),
                Some("payroll".to_owned()),
            )
            .unwrap()
            .with_module("pos")
            .with_destination("pos")
            .with_proof("proof-1"),
        );
        assert_eq!(base.company(), "co-acme");
        assert_eq!(base.assignment(), "as-7");
        assert_eq!(base.revision(), 42);
        assert_eq!(base.assignment_version(), 3);
        assert_eq!(base.branch(), Some("bangkok"));
        assert_eq!(base.department(), Some("payroll"));
        assert_eq!(base.module(), Some("pos"));
        assert_eq!(base.destination(), Some("pos"));
        assert!(base.proof_present());
        struct Cfg {
            company: &'static str,
            assignment: &'static str,
            revision: u64,
            version: u64,
            branch: Option<&'static str>,
            department: Option<&'static str>,
            module: &'static str,
            destination: &'static str,
            proof: Option<&'static str>,
        }
        impl Default for Cfg {
            fn default() -> Self {
                Self {
                    company: "co-acme",
                    assignment: "as-7",
                    revision: 42,
                    version: 3,
                    branch: Some("bangkok"),
                    department: Some("payroll"),
                    module: "pos",
                    destination: "pos",
                    proof: Some("proof-1"),
                }
            }
        }
        fn make(cfg: Cfg) -> Context {
            let context = Context::new(
                cfg.company,
                cfg.assignment,
                cfg.revision,
                cfg.version,
                cfg.branch.map(str::to_owned),
                cfg.department.map(str::to_owned),
            )
            .unwrap()
            .with_module(cfg.module)
            .with_destination(cfg.destination);
            match cfg.proof {
                Some(proof) => context.with_proof(proof),
                None => context,
            }
        }
        let same = make(Cfg::default());
        assert_eq!(base, ContextIdentity::of(&same));
        assert!(base.matches(&same));
        let variants = [
            make(Cfg {
                company: "co-other",
                ..Cfg::default()
            }),
            make(Cfg {
                assignment: "as-8",
                ..Cfg::default()
            }),
            make(Cfg {
                revision: 43,
                ..Cfg::default()
            }),
            make(Cfg {
                version: 4,
                ..Cfg::default()
            }),
            make(Cfg {
                branch: Some("sin"),
                ..Cfg::default()
            }),
            make(Cfg {
                branch: None,
                ..Cfg::default()
            }),
            make(Cfg {
                department: Some("ops"),
                ..Cfg::default()
            }),
            make(Cfg {
                department: None,
                ..Cfg::default()
            }),
            make(Cfg {
                module: "crm",
                ..Cfg::default()
            }),
            make(Cfg {
                destination: "crm",
                ..Cfg::default()
            }),
            make(Cfg {
                proof: None,
                ..Cfg::default()
            }),
        ];
        for variant in &variants {
            assert_ne!(base, ContextIdentity::of(variant));
            assert_ne!(base.stamp(), ContextIdentity::of(variant).stamp());
            assert!(!base.matches(variant));
        }
    }

    #[test]
    fn context_identity_stamp_hides_proof_and_separators() {
        let first = ContextIdentity::of(
            &Context::new("a/b", "c", 1, 1, None, None)
                .unwrap()
                .with_proof("secret-token-1"),
        );
        let shifted = ContextIdentity::of(
            &Context::new("a", "b/c", 1, 1, None, None)
                .unwrap()
                .with_proof("secret-token-2"),
        );
        let reproved = ContextIdentity::of(
            &Context::new("a/b", "c", 1, 1, None, None)
                .unwrap()
                .with_proof("secret-token-9"),
        );
        assert_ne!(first, shifted);
        assert_ne!(first.stamp(), shifted.stamp());
        assert_eq!(first, reproved);
        assert!(!first.stamp().contains("secret-token"));
        assert!(!shifted.stamp().contains("secret-token"));
    }

    #[test]
    fn context_identity_stamps_option_and_user() {
        let held = Context::new("co-acme", "as-7", 42, 3, None, None)
            .unwrap()
            .with_module("pos")
            .with_destination("pos")
            .with_proof("proof-1");
        assert_eq!(ContextIdentity::stamp_of(&None), "");
        assert_eq!(
            ContextIdentity::stamp_of(&Some(held.clone())),
            ContextIdentity::of(&held).stamp()
        );
        assert_eq!(ContextIdentity::stamp_with_user(&None, None), "|");
        assert_eq!(
            ContextIdentity::stamp_with_user(&Some(held.clone()), Some("us-1")),
            format!("{}|us-1", ContextIdentity::of(&held).stamp())
        );
        assert_ne!(
            ContextIdentity::stamp_with_user(&Some(held.clone()), Some("us-1")),
            ContextIdentity::stamp_with_user(&Some(held), Some("us-2"))
        );
    }

    #[test]
    fn context_identity_stamp_with_selector_binds_requested_company_only() {
        let owned = |headers: &[(&str, &str)]| -> Vec<(String, String)> {
            headers
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect()
        };
        let stamp = |headers: &[(&str, &str)]| {
            ContextIdentity::stamp_with_selector("base", &owned(headers))
        };
        assert_eq!(stamp(&[]), "4:base|0|");
        assert_eq!(
            stamp(&[
                ("authorization", "secret-token"),
                ("cookie", "secret-token"),
                ("x-erpx-context-company", "co-other"),
            ]),
            "4:base|0|"
        );
        let selected = stamp(&[("x-erpx-requested-company", "co-acme")]);
        assert_eq!(selected, "4:base|1|7:co-acme;");
        assert_eq!(
            stamp(&[("X-ERPX-Requested-Company", "co-acme")]),
            selected
        );
        assert_ne!(
            stamp(&[("x-erpx-requested-company", "co-other")]),
            selected
        );
        assert!(!selected.contains("secret-token"));
        assert_eq!(
            stamp(&[
                ("x-erpx-requested-company", "co-acme"),
                ("authorization", "secret-token"),
            ]),
            selected
        );
        assert_ne!(stamp(&[("x-erpx-requested-company", "")]), "4:base|0|");
        assert_ne!(
            stamp(&[
                ("x-erpx-requested-company", "a"),
                ("x-erpx-requested-company", "b"),
            ]),
            stamp(&[
                ("x-erpx-requested-company", "b"),
                ("x-erpx-requested-company", "a"),
            ])
        );
        assert_ne!(
            stamp(&[("x-erpx-requested-company", "a")]),
            stamp(&[
                ("x-erpx-requested-company", "a"),
                ("x-erpx-requested-company", "a"),
            ])
        );
        assert_ne!(
            stamp(&[
                ("x-erpx-requested-company", "ab"),
                ("x-erpx-requested-company", "c"),
            ]),
            stamp(&[
                ("x-erpx-requested-company", "a"),
                ("x-erpx-requested-company", "bc"),
            ])
        );
        assert_ne!(
            stamp(&[("x-erpx-requested-company", "a;1:b")]),
            stamp(&[
                ("x-erpx-requested-company", "a"),
                ("x-erpx-requested-company", "b"),
            ])
        );
        assert_ne!(
            stamp(&[("x-erpx-requested-company", "a|1:b;")]),
            stamp(&[("x-erpx-requested-company", "a")])
        );
        assert_ne!(
            ContextIdentity::stamp_with_selector("x|1|1:a;", &owned(&[])),
            ContextIdentity::stamp_with_selector(
                "x",
                &owned(&[("x-erpx-requested-company", "a")])
            )
        );
        assert_eq!(
            ContextIdentity::stamp_with_selector("base", &owned(&[])),
            ContextIdentity::stamp_with_selector("base", &owned(&[]))
        );
    }

    #[test]
    fn work_context_new_holds_every_parsed_field() {
        let work = WorkContext::new(
            true,
            vec!["payroll.read".to_owned(), "records.read".to_owned()],
            vec!["people_payroll".to_owned(), "collaboration".to_owned()],
            Some("payroll_approver".to_owned()),
            Some("bangkok".to_owned()),
            Some("payroll".to_owned()),
            Some(1893456000),
        )
        .with_company(
            Some("co-acme".to_owned()),
            Some("acme".to_owned()),
            Some("Acme Corporation".to_owned()),
        )
        .with_sections(vec![
            Section::new("payroll", "Payroll", Some("payroll.read".to_owned())),
            Section::new("finance", "Finance", None),
        ]);

        assert!(work.valid());
        assert_eq!(work.permissions(), ["payroll.read", "records.read"]);
        assert_eq!(work.modules(), ["people_payroll", "collaboration"]);
        assert_eq!(work.role(), Some("payroll_approver"));
        assert_eq!(work.branch_slug(), Some("bangkok"));
        assert_eq!(work.department_slug(), Some("payroll"));
        assert_eq!(work.company_id(), Some("co-acme"));
        assert_eq!(work.company_slug(), Some("acme"));
        assert_eq!(work.company_name(), Some("Acme Corporation"));
        assert_eq!(work.expires_at(), Some(1893456000));
        assert_eq!(work.sections().len(), 2);

        let bare = WorkContext::new(false, Vec::new(), Vec::new(), None, None, None, None);

        assert_eq!(bare.company_id(), None);
        assert_eq!(bare.company_slug(), None);
        assert_eq!(bare.company_name(), None);
        assert_eq!(work.sections()[0].id(), "payroll");
        assert_eq!(work.sections()[0].label(), "Payroll");
        assert_eq!(work.sections()[0].permission(), Some("payroll.read"));
        assert_eq!(work.sections()[1].id(), "finance");
        assert_eq!(work.sections()[1].permission(), None);
    }

    #[test]
    fn preference_new_holds_the_choice_and_its_revision() {
        let saved = Preference::new(Some("finance".to_owned()), 7);
        let absent = Preference::new(None, 0);

        assert_eq!(saved.section_id(), Some("finance"));
        assert_eq!(saved.revision(), 7);
        assert_eq!(absent.section_id(), None);
        assert_eq!(absent.revision(), 0);
    }

    #[test]
    fn negotiate_server_api_matches_compiled_client_overlap() {
        assert_eq!(
            negotiate_server_api(CLIENT_MIN_API_VERSION, CLIENT_MAX_API_VERSION),
            ApiMatch::Current(CLIENT_MAX_API_VERSION)
        );
        for (server_min, server_max) in [
            (CLIENT_MIN_API_VERSION, CLIENT_MAX_API_VERSION * 9),
            (CLIENT_MIN_API_VERSION - 1, CLIENT_MAX_API_VERSION),
            (CLIENT_MIN_API_VERSION - 1, CLIENT_MAX_API_VERSION * 9),
        ] {
            assert_eq!(
                negotiate_server_api(server_min, server_max),
                ApiMatch::Current(CLIENT_MAX_API_VERSION),
                "server {server_min}..{server_max}"
            );
        }
        for (server_min, server_max) in [
            (CLIENT_MAX_API_VERSION + 1, CLIENT_MAX_API_VERSION + 1),
            (CLIENT_MIN_API_VERSION - 1, CLIENT_MIN_API_VERSION - 1),
            (CLIENT_MAX_API_VERSION + 2, CLIENT_MAX_API_VERSION + 4),
        ] {
            assert_eq!(
                negotiate_server_api(server_min, server_max),
                ApiMatch::Incompatible,
                "server {server_min}..{server_max}"
            );
        }
    }

    #[test]
    fn negotiate_api_applies_n_n_minus_one_rules() {
        let n = CLIENT_MAX_API_VERSION + 2;
        let prev = n - 1;
        assert_eq!(negotiate_api(prev, n, n, n), ApiMatch::Current(n));
        assert_eq!(negotiate_api(prev, n, prev, prev), ApiMatch::Previous(prev));
        assert_eq!(negotiate_api(prev, n, prev, n), ApiMatch::Current(n));
        assert_eq!(negotiate_api(prev, n, n, n + 1), ApiMatch::Current(n));
        assert_eq!(negotiate_api(prev, prev, n, n), ApiMatch::Incompatible);
        assert_eq!(negotiate_api(prev, prev, prev, n), ApiMatch::Current(prev));
        assert_eq!(negotiate_api(n, n, prev, prev), ApiMatch::Incompatible);
        assert_eq!(
            negotiate_api(prev - 1, n, prev - 1, prev - 1),
            ApiMatch::Incompatible
        );
        assert_eq!(negotiate_api(prev, n, n + 1, n + 1), ApiMatch::Incompatible);
        assert_eq!(negotiate_api(prev, n, n, prev), ApiMatch::Incompatible);
        assert_eq!(negotiate_api(n, prev, prev, n), ApiMatch::Incompatible);
    }

    #[test]
    fn previous_match_blocks_writes_until_current_semantics_return() {
        assert!(!ApiMatch::Previous(CLIENT_MAX_API_VERSION - 1).allows_writes(true));
        assert!(!ApiMatch::Incompatible.allows_writes(true));
        assert!(ApiMatch::Current(CLIENT_MAX_API_VERSION).allows_writes(true));
        assert!(!ApiMatch::Current(CLIENT_MAX_API_VERSION).allows_writes(false));
        assert_eq!(ApiMatch::Incompatible.negotiated(), None);
    }

    struct ProbeStub {
        probe: Option<ClientProbe>,
        required: bool,
        conflict: bool,
        work: Option<WorkContext>,
        inner: MemoryInbox,
    }

    impl InboxPort for ProbeStub {
        fn items(&self) -> &[Item] {
            self.inner.items()
        }

        fn complete(&mut self, id: u64) -> Result<(), String> {
            self.inner.complete(id)
        }

        fn probe(&self) -> Option<&ClientProbe> {
            self.probe.as_ref()
        }

        fn probe_required(&self) -> bool {
            self.required
        }

        fn context_conflict(&self) -> bool {
            self.conflict
        }

        fn fetch_work_context(&mut self) -> Result<Option<WorkContext>, String> {
            Ok(self.work.clone())
        }

        fn save_preference(
            &mut self,
            _section_id: Option<&str>,
            _expected_revision: u64,
        ) -> Result<Preference, String> {
            Ok(Preference::new(None, 7))
        }
    }

    #[test]
    fn wrapper_blocks_writes_on_blocked_probe_without_delegating() {
        let stub = ProbeStub {
            probe: Some(ClientProbe {
                compatible: true,
                writes_allowed: false,
                reason: "server api downgraded".to_owned(),
            }),
            required: false,
            conflict: false,
            work: None,
            inner: MemoryInbox::sample(),
        };
        let mut inbox = Inbox::new(stub);

        assert!(!inbox.writes_allowed());
        assert_eq!(
            inbox.complete(1),
            Err("writes blocked: server api downgraded".to_string())
        );
        assert!(!inbox.items()[0].done);
        assert_eq!(
            inbox.save_preference(None, 0),
            Err("writes blocked: server api downgraded".to_string())
        );
        assert_eq!(
            inbox.retry_pending(1),
            Err("writes blocked: server api downgraded".to_string())
        );
    }

    #[test]
    fn wrapper_delegates_writes_on_allowed_or_absent_probe() {
        let allowed = ProbeStub {
            probe: Some(ClientProbe {
                compatible: true,
                writes_allowed: true,
                reason: String::new(),
            }),
            required: false,
            conflict: false,
            work: None,
            inner: MemoryInbox::sample(),
        };
        let mut inbox = Inbox::new(allowed);

        assert!(inbox.writes_allowed());
        assert_eq!(inbox.complete(1), Ok(()));
        assert!(inbox.items()[0].done);
        assert_eq!(inbox.save_preference(None, 0), Ok(Preference::new(None, 7)));
    }

    #[test]
    fn wrapper_blocks_writes_when_required_probe_is_absent() {
        let stub = ProbeStub {
            probe: None,
            required: true,
            conflict: false,
            work: None,
            inner: MemoryInbox::sample(),
        };
        let mut inbox = Inbox::new(stub);
        let blocked = "writes blocked: version unverified: no probe has completed";

        assert!(!inbox.writes_allowed());
        assert_eq!(inbox.complete(1), Err(blocked.to_string()));
        assert!(!inbox.items()[0].done);
        assert_eq!(inbox.save_preference(None, 0), Err(blocked.to_string()));
        assert_eq!(inbox.retry_pending(1), Err(blocked.to_string()));
        assert_eq!(inbox.flush_pending(), Err(blocked.to_string()));
    }

    fn allowed_stub() -> ProbeStub {
        ProbeStub {
            probe: Some(ClientProbe {
                compatible: true,
                writes_allowed: true,
                reason: String::new(),
            }),
            required: false,
            conflict: false,
            work: Some(WorkContext::new(
                true,
                Vec::new(),
                Vec::new(),
                None,
                None,
                None,
                None,
            )),
            inner: MemoryInbox::sample(),
        }
    }

    #[test]
    fn server_change_blocks_writes_until_reconnect_with_fresh_context() {
        let mut inbox = Inbox::new(allowed_stub());
        let stale =
            "writes blocked: stale work context after server change: reconnect required";

        inbox.change_server("https://a.example");
        assert_eq!(inbox.complete(1), Ok(()));
        inbox.change_server("https://b.example");
        assert!(inbox.context_conflict());
        assert!(!inbox.writes_allowed());
        assert_eq!(inbox.complete(2), Err(stale.to_string()));
        assert!(!inbox.items()[1].done);
        assert_eq!(inbox.refresh(), Err(stale.to_string()));
        assert_eq!(inbox.reconnect(), Ok(()));
        assert!(!inbox.context_conflict());
        assert_eq!(inbox.complete(2), Ok(()));
        assert!(inbox.items()[1].done);
    }

    #[test]
    fn reconnect_stays_pending_under_incompatible_probe() {
        let mut stub = allowed_stub();
        stub.probe = Some(ClientProbe {
            compatible: false,
            writes_allowed: false,
            reason: "client api 1..1 does not overlap server api 2..3".to_owned(),
        });
        stub.work = Some(WorkContext::new(
            false,
            Vec::new(),
            Vec::new(),
            None,
            None,
            None,
            None,
        ));
        let mut inbox = Inbox::new(stub);

        inbox.change_server("https://a.example");
        inbox.change_server("https://b.example");
        assert_eq!(
            inbox.reconnect(),
            Err("writes blocked: client api 1..1 does not overlap server api 2..3".to_string())
        );
        assert_eq!(
            inbox.complete(1),
            Err("writes blocked: stale work context after server change: reconnect required"
                .to_string())
        );
        inbox.inner.probe = Some(ClientProbe {
            compatible: true,
            writes_allowed: true,
            reason: String::new(),
        });
        inbox.inner.work = Some(WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            None,
            None,
            None,
            None,
        ));
        assert_eq!(inbox.reconnect(), Ok(()));
        assert_eq!(inbox.complete(1), Ok(()));
    }

    #[test]
    fn reconnect_stays_pending_without_any_probe() {
        let mut stub = allowed_stub();
        stub.probe = None;
        stub.required = true;
        let mut inbox = Inbox::new(stub);

        inbox.change_server("https://a.example");
        inbox.change_server("https://b.example");
        assert_eq!(
            inbox.reconnect(),
            Err("writes blocked: version unverified: no probe has completed".to_string())
        );
        assert!(inbox.context_conflict());
    }

    #[test]
    fn reconnect_stays_pending_until_fresh_work_context_is_valid() {
        let mut stub = allowed_stub();
        stub.work = Some(WorkContext::new(
            false,
            Vec::new(),
            Vec::new(),
            None,
            None,
            None,
            None,
        ));
        let mut inbox = Inbox::new(stub);

        inbox.change_server("https://a.example");
        inbox.change_server("https://b.example");
        assert_eq!(
            inbox.reconnect(),
            Err("writes blocked: stale work context after server change".to_string())
        );
        assert!(!inbox.items()[0].done);
        inbox.inner.work = Some(WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            None,
            None,
            None,
            None,
        ));
        assert_eq!(inbox.reconnect(), Ok(()));
        assert_eq!(inbox.complete(1), Ok(()));
    }

    #[test]
    fn same_server_change_keeps_writes_open() {
        let mut inbox = Inbox::new(allowed_stub());

        inbox.change_server("https://a.example");
        inbox.change_server("https://a.example/");
        inbox.change_server("");
        assert!(!inbox.context_conflict());
        assert_eq!(inbox.reconnect(), Ok(()));
        assert_eq!(inbox.complete(1), Ok(()));
    }

    #[test]
    fn conflict_port_blocks_writes_despite_allowed_probe() {
        let mut stub = allowed_stub();
        stub.conflict = true;
        let mut inbox = Inbox::new(stub);

        assert!(inbox.context_conflict());
        assert!(!inbox.writes_allowed());
        assert_eq!(
            inbox.complete(1),
            Err("writes blocked: work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing".to_string())
        );
        assert!(!inbox.items()[0].done);
    }

    #[test]
    fn memory_adapter_satisfies_the_port() {
        let mut port: Box<dyn InboxPort> = Box::new(MemoryInbox::sample());

        assert_eq!(port.company_id(), None);
        assert_eq!(port.company_slug(), None);
        assert_eq!(port.company_name(), None);
        assert_eq!(Inbox::sample().company_id(), None);
        assert_eq!(Inbox::sample().company_slug(), None);
        assert_eq!(Inbox::sample().company_name(), None);
        assert_eq!(port.context(), None);
        assert_eq!(port.items().len(), 5);
        assert_eq!(port.complete(5), Ok(()));
        assert!(port.items()[4].done);
    }

    #[test]
    fn context_forwards_the_held_stamp_and_defaults_to_none() {
        struct Held {
            held: Option<Context>,
            inner: MemoryInbox,
        }

        impl InboxPort for Held {
            fn items(&self) -> &[Item] {
                self.inner.items()
            }

            fn complete(&mut self, id: u64) -> Result<(), String> {
                self.inner.complete(id)
            }

            fn context(&self) -> Option<&Context> {
                self.held.as_ref()
            }
        }

        let held = Context::new("co-acme", "as-7", 42, 3, None, None).expect("held");
        let stamped = Inbox::new(Held {
            held: Some(held.clone()),
            inner: MemoryInbox::sample(),
        });
        assert_eq!(stamped.context(), Some(&held));
        let unstamped = Inbox::new(Held {
            held: None,
            inner: MemoryInbox::sample(),
        });
        assert_eq!(unstamped.context(), None);
        assert_eq!(Inbox::sample().context(), None);
    }

    #[test]
    fn memory_sample_reports_writes_allowed_without_a_probe() {
        assert!(Inbox::sample().writes_allowed());
    }

    #[test]
    fn memory_reconnect_clears_the_stale_flag_without_a_probe() {
        let mut inbox = Inbox::sample();

        inbox.change_server("https://a.example");
        inbox.change_server("https://b.example");
        assert!(inbox.context_conflict());
        assert_eq!(
            inbox.complete(1),
            Err("writes blocked: stale work context after server change: reconnect required"
                .to_string())
        );
        assert_eq!(inbox.reconnect(), Ok(()));
        assert!(!inbox.context_conflict());
        assert_eq!(inbox.complete(1), Ok(()));
        assert!(inbox.items()[0].done);
    }

    #[test]
    fn reconnect_stays_pending_under_writes_blocked_probe() {
        let mut stub = allowed_stub();
        stub.probe = Some(ClientProbe {
            compatible: true,
            writes_allowed: false,
            reason: "server api downgraded".to_owned(),
        });
        let mut inbox = Inbox::new(stub);

        inbox.change_server("https://a.example");
        inbox.change_server("https://b.example");
        assert_eq!(
            inbox.reconnect(),
            Err("writes blocked: server api downgraded".to_string())
        );
        assert!(inbox.context_conflict());
        assert_eq!(
            inbox.complete(1),
            Err("writes blocked: stale work context after server change: reconnect required"
                .to_string())
        );
        inbox.inner.probe = Some(ClientProbe {
            compatible: true,
            writes_allowed: true,
            reason: String::new(),
        });
        assert_eq!(inbox.reconnect(), Ok(()));
        assert_eq!(inbox.complete(1), Ok(()));
    }

    struct FetchStub {
        probe: Option<ClientProbe>,
        conflict: bool,
        fetch_conflict: bool,
        fetch_blocked_probe: bool,
        inner: MemoryInbox,
    }

    impl InboxPort for FetchStub {
        fn items(&self) -> &[Item] {
            self.inner.items()
        }

        fn complete(&mut self, id: u64) -> Result<(), String> {
            self.inner.complete(id)
        }

        fn probe(&self) -> Option<&ClientProbe> {
            self.probe.as_ref()
        }

        fn probe_required(&self) -> bool {
            true
        }

        fn context_conflict(&self) -> bool {
            self.conflict
        }

        fn fetch_work_context(&mut self) -> Result<Option<WorkContext>, String> {
            if self.fetch_blocked_probe {
                self.probe = Some(ClientProbe {
                    compatible: true,
                    writes_allowed: false,
                    reason: "server api downgraded".to_owned(),
                });
            }
            if self.fetch_conflict {
                self.conflict = true;
            }
            Ok(Some(WorkContext::new(
                true,
                Vec::new(),
                Vec::new(),
                None,
                None,
                None,
                None,
            )))
        }
    }

    fn fetch_stub() -> FetchStub {
        FetchStub {
            probe: Some(ClientProbe {
                compatible: true,
                writes_allowed: true,
                reason: String::new(),
            }),
            conflict: false,
            fetch_conflict: false,
            fetch_blocked_probe: false,
            inner: MemoryInbox::sample(),
        }
    }

    #[test]
    fn reconnect_stays_pending_when_fetch_blocks_writes() {
        let mut stub = fetch_stub();
        stub.fetch_blocked_probe = true;
        let mut inbox = Inbox::new(stub);

        inbox.change_server("https://a.example");
        inbox.change_server("https://b.example");
        assert_eq!(
            inbox.reconnect(),
            Err("writes blocked: server api downgraded".to_string())
        );
        assert!(inbox.context_conflict());
        assert_eq!(
            inbox.complete(1),
            Err("writes blocked: stale work context after server change: reconnect required"
                .to_string())
        );
        inbox.inner.fetch_blocked_probe = false;
        inbox.inner.probe = Some(ClientProbe {
            compatible: true,
            writes_allowed: true,
            reason: String::new(),
        });
        assert_eq!(inbox.reconnect(), Ok(()));
        assert_eq!(inbox.complete(1), Ok(()));
    }

    #[test]
    fn reconnect_stays_pending_when_fetch_leaves_conflict() {
        let mut stub = fetch_stub();
        stub.fetch_conflict = true;
        let mut inbox = Inbox::new(stub);

        inbox.change_server("https://a.example");
        inbox.change_server("https://b.example");
        assert_eq!(
            inbox.reconnect(),
            Err(
                "writes blocked: work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing"
                    .to_string()
            )
        );
        assert!(inbox.context_conflict());
        assert_eq!(
            inbox.complete(1),
            Err("writes blocked: stale work context after server change: reconnect required"
                .to_string())
        );
        inbox.inner.fetch_conflict = false;
        inbox.inner.conflict = false;
        assert_eq!(inbox.reconnect(), Ok(()));
        assert_eq!(inbox.complete(1), Ok(()));
    }

    struct HeldReads {
        held: Option<Context>,
        work: Option<WorkContext>,
        pref: Option<Preference>,
        probe: Option<ClientProbe>,
        conflict: bool,
        inner: MemoryInbox,
    }

    impl InboxPort for HeldReads {
        fn items(&self) -> &[Item] {
            self.inner.items()
        }

        fn complete(&mut self, id: u64) -> Result<(), String> {
            self.inner.complete(id)
        }

        fn probe(&self) -> Option<&ClientProbe> {
            self.probe.as_ref()
        }

        fn context_conflict(&self) -> bool {
            self.conflict
        }

        fn work_context(&self) -> Option<&WorkContext> {
            self.work.as_ref()
        }

        fn context(&self) -> Option<&Context> {
            self.held.as_ref()
        }

        fn preference(&self) -> Option<&Preference> {
            self.pref.as_ref()
        }

        fn fetch_work_context(&mut self) -> Result<Option<WorkContext>, String> {
            Ok(self.work.clone())
        }

        fn fetch_preference(&mut self) -> Result<Option<Preference>, String> {
            Ok(self.pref.clone())
        }
    }

    fn held_reads() -> HeldReads {
        let work = WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            None,
            None,
            None,
            None,
        )
        .with_company(
            Some("co-acme".to_owned()),
            Some("acme".to_owned()),
            Some("Acme Corporation".to_owned()),
        );
        HeldReads {
            held: Context::new("co-acme", "as-7", 42, 3, None, None),
            work: Some(work),
            pref: Some(Preference::new(Some("inbox".to_owned()), 3)),
            probe: Some(ClientProbe {
                compatible: true,
                writes_allowed: true,
                reason: String::new(),
            }),
            conflict: false,
            inner: MemoryInbox::sample(),
        }
    }

    #[test]
    fn server_change_hides_stale_context_until_reconnect() {
        let mut inbox = Inbox::new(held_reads());

        assert!(inbox.work_context().is_some());
        assert!(inbox.context().is_some());
        assert_eq!(inbox.company_id(), Some("co-acme"));
        assert_eq!(inbox.preference().map(|pref| pref.revision()), Some(3));
        assert!(inbox.probe().is_some());

        inbox.change_server("https://a.example");
        inbox.change_server("https://b.example");
        assert!(inbox.context_conflict());
        assert_eq!(inbox.work_context(), None);
        assert_eq!(inbox.context(), None);
        assert_eq!(inbox.company_id(), None);
        assert_eq!(inbox.company_slug(), None);
        assert_eq!(inbox.company_name(), None);
        assert_eq!(inbox.preference(), None);
        assert_eq!(inbox.probe(), None);
        assert_eq!(
            inbox.fetch_preference(),
            Err("writes blocked: stale work context after server change: reconnect required"
                .to_string())
        );

        assert_eq!(inbox.reconnect(), Ok(()));
        assert!(inbox.work_context().is_some());
        assert!(inbox.context().is_some());
        assert_eq!(inbox.company_id(), Some("co-acme"));
        assert_eq!(inbox.preference().map(|pref| pref.revision()), Some(3));
        assert!(inbox.probe().is_some());
        assert_eq!(
            inbox.fetch_preference(),
            Ok(Some(Preference::new(Some("inbox".to_owned()), 3)))
        );
    }

    #[test]
    fn conflict_hides_held_reads_and_blocks_preference_fetch() {
        let mut stub = held_reads();
        stub.conflict = true;
        let mut inbox = Inbox::new(stub);

        assert!(inbox.context_conflict());
        assert_eq!(inbox.work_context(), None);
        assert_eq!(inbox.context(), None);
        assert_eq!(inbox.preference(), None);
        assert_eq!(
            inbox.fetch_preference(),
            Err(
                "writes blocked: work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing"
                    .to_string()
            )
        );
    }

    struct LeaseStub {
        work: WorkContext,
        checked: Option<i64>,
        inner: MemoryInbox,
    }

    impl InboxPort for LeaseStub {
        fn items(&self) -> &[Item] {
            self.inner.items()
        }

        fn complete(&mut self, id: u64) -> Result<(), String> {
            self.inner.complete(id)
        }

        fn work_context(&self) -> Option<&WorkContext> {
            Some(&self.work)
        }

        fn last_checked(&self) -> Option<i64> {
            self.checked
        }

        fn fetch_work_context(&mut self) -> Result<Option<WorkContext>, String> {
            Ok(Some(self.work.clone()))
        }
    }

    fn lease_stub(expires: i64, checked: Option<i64>) -> LeaseStub {
        LeaseStub {
            work: WorkContext::new(
                true,
                Vec::new(),
                Vec::new(),
                None,
                None,
                None,
                Some(expires),
            ),
            checked,
            inner: MemoryInbox::sample(),
        }
    }

    #[test]
    fn lease_stays_expired_when_clock_rolls_back_before_expiry() {
        let Some(now) = now_ms() else { return };
        let expires = now + 60_000;
        let mut inbox = Inbox::new(lease_stub(expires, Some(expires + 60_000)));

        assert!(inbox.session_expired());
        assert!(!inbox.writes_allowed());
        assert_eq!(
            inbox.complete(1),
            Err("writes blocked: work context expired: reload before writing".to_string())
        );
        assert!(!inbox.items()[0].done);
    }

    #[test]
    fn lease_boundary_expires_at_expires_at_and_allows_before() {
        let Some(now) = now_ms() else { return };
        let expires = now + 60_000;
        let at = Inbox::new(lease_stub(expires, Some(expires)));
        let before = Inbox::new(lease_stub(expires, Some(expires - 1)));

        assert!(at.session_expired());
        assert!(!before.session_expired());
        assert!(before.writes_allowed());
    }

    #[test]
    fn lease_expired_at_denies_when_both_times_missing_and_allows_unleased() {
        assert!(lease_expired_at(Some(100), None, None));
        assert!(!lease_expired_at(None, None, None));
        assert!(!lease_expired_at(None, Some(200), Some(200)));
    }

    #[test]
    fn lease_expired_at_uses_last_trusted_when_clock_missing() {
        assert!(!lease_expired_at(Some(100), None, Some(99)));
        assert!(lease_expired_at(Some(100), None, Some(100)));
        assert!(lease_expired_at(Some(100), None, Some(101)));
        assert!(!lease_expired_at(Some(100), Some(99), None));
        assert!(lease_expired_at(Some(100), Some(101), None));
    }

    #[test]
    fn lease_expired_at_stays_expired_when_clock_rolls_back() {
        assert!(lease_expired_at(Some(100), Some(50), Some(150)));
        assert!(lease_expired_at(Some(100), Some(50), Some(100)));
        assert!(!lease_expired_at(Some(100), Some(50), Some(99)));
    }

    #[test]
    fn lease_expired_at_expires_exactly_at_deadline() {
        assert!(lease_expired_at(Some(100), Some(100), None));
        assert!(lease_expired_at(Some(100), None, Some(100)));
        assert!(lease_expired_at(Some(100), Some(99), Some(100)));
        assert!(lease_expired_at(Some(100), Some(100), Some(99)));
        assert!(!lease_expired_at(Some(100), Some(99), Some(99)));
    }

    fn leased_work_context(expires: Option<i64>) -> WorkContext {
        WorkContext::new(true, Vec::new(), Vec::new(), None, None, None, expires)
    }

    #[test]
    fn work_context_lease_expired_uses_captured_trusted_last_checked() {
        let work = leased_work_context(Some(100)).with_trusted_last_checked(Some(150));

        assert_eq!(work.last_checked(), Some(150));
        assert!(work.lease_expired(Some(50)));
        assert!(work.lease_expired(None));
        assert!(work.lease_expired(Some(99)));
    }

    #[test]
    fn work_context_lease_expired_without_watermark_uses_now_only() {
        let work = leased_work_context(Some(100));

        assert_eq!(work.last_checked(), None);
        assert!(!work.lease_expired(Some(50)));
        assert!(!work.lease_expired(Some(99)));
        assert!(work.lease_expired(Some(100)));
        assert!(work.lease_expired(None));
        assert!(!leased_work_context(None)
            .with_trusted_last_checked(Some(150))
            .lease_expired(Some(200)));
    }

    #[test]
    fn work_context_trusted_last_checked_never_moves_backwards() {
        let work = leased_work_context(Some(100))
            .with_trusted_last_checked(Some(150))
            .with_trusted_last_checked(Some(50))
            .with_trusted_last_checked(None);

        assert_eq!(work.last_checked(), Some(150));
        assert!(work.lease_expired(Some(50)));
        assert!(work.lease_expired(None));
    }

    #[test]
    fn fetched_work_context_carries_session_trusted_last_checked() {
        let mut inbox = Inbox::new(lease_stub(100, Some(150)));

        let fetched = inbox.fetch_work_context().unwrap().unwrap();

        assert_eq!(fetched.last_checked(), Some(150));
        assert!(fetched.lease_expired(Some(50)));
        assert!(fetched.lease_expired(None));
    }

    #[test]
    fn reconnect_stays_pending_when_fetched_lease_expired_by_trusted_watermark() {
        let Some(now) = now_ms() else { return };
        let expires = now + 60_000;
        let mut inbox = Inbox::new(lease_stub(expires, Some(expires + 60_000)));

        inbox.change_server("https://a.example");
        inbox.change_server("https://b.example");
        assert_eq!(
            inbox.reconnect(),
            Err("writes blocked: work context expired: reload before writing".to_string())
        );
        assert!(inbox.context_conflict());
        assert_eq!(inbox.work_context(), None);
        assert_eq!(
            inbox.complete(1),
            Err("writes blocked: stale work context after server change: reconnect required"
                .to_string())
        );
        assert!(!inbox.items()[0].done);
    }

    struct SwitchStub {
        work: WorkContext,
        checked: Option<i64>,
        inner: MemoryInbox,
    }

    impl InboxPort for SwitchStub {
        fn items(&self) -> &[Item] {
            self.inner.items()
        }

        fn complete(&mut self, id: u64) -> Result<(), String> {
            self.inner.complete(id)
        }

        fn work_context(&self) -> Option<&WorkContext> {
            Some(&self.work)
        }

        fn last_checked(&self) -> Option<i64> {
            self.checked
        }

        fn fetch_work_context(&mut self) -> Result<Option<WorkContext>, String> {
            Ok(Some(self.work.clone()))
        }
    }

    fn switch_work(company: &str, branch: &str, role: &str, expires: Option<i64>) -> WorkContext {
        WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            Some(role.to_owned()),
            Some(branch.to_owned()),
            None,
            expires,
        )
        .with_user_id(Some("us-1".to_owned()))
        .with_company(
            Some(company.to_owned()),
            Some(company.to_owned()),
            None,
        )
    }

    #[test]
    fn authority_switch_blocks_writes_and_retries_until_refetch() {
        let Some(now) = now_ms() else { return };
        let expires = now + 60_000;
        let base = switch_work("co-a", "hq", "employee", Some(expires));
        let switched = [
            switch_work("co-b", "hq", "employee", Some(expires)),
            switch_work("co-a", "north", "employee", Some(expires)),
            switch_work("co-a", "hq", "reviewer", Some(expires)),
        ];
        let blocked = Err(
            "writes blocked: work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing"
                .to_string(),
        );
        for next in switched {
            let mut inbox = Inbox::new(SwitchStub {
                work: base.clone(),
                checked: None,
                inner: MemoryInbox::sample(),
            });

            assert!(inbox.writes_allowed());
            inbox.inner.work = next;
            assert!(inbox.context_conflict());
            assert!(!inbox.writes_allowed());
            assert_eq!(inbox.work_context(), None);
            assert_eq!(inbox.complete(1), blocked.clone());
            assert_eq!(inbox.retry_pending(1), blocked.clone());
            assert_eq!(inbox.flush_pending(), blocked.clone());
            assert!(!inbox.items()[0].done);

            let fetched = inbox.fetch_work_context().unwrap().unwrap();
            assert_eq!(fetched.company_id(), inbox.inner.work.company_id());
            assert!(!inbox.context_conflict());
            assert_eq!(inbox.complete(1), Ok(()));
        }
    }

    #[test]
    fn refetched_switch_keeps_trusted_watermark_expiry() {
        let mut inbox = Inbox::new(SwitchStub {
            work: switch_work("co-a", "hq", "employee", Some(100)),
            checked: Some(150),
            inner: MemoryInbox::sample(),
        });
        inbox.inner.work = switch_work("co-b", "north", "reviewer", Some(100));

        assert!(inbox.context_conflict());
        let fetched = inbox.fetch_work_context().unwrap().unwrap();

        assert_eq!(fetched.company_id(), Some("co-b"));
        assert_eq!(fetched.last_checked(), Some(150));
        assert!(fetched.lease_expired(Some(50)));
        assert!(!inbox.context_conflict());
        assert!(inbox.session_expired());
        assert_eq!(
            inbox.complete(1),
            Err("writes blocked: work context expired: reload before writing".to_string())
        );
        assert!(!inbox.items()[0].done);
    }

    #[test]
    fn receipt_version_is_reserved_and_stripped_from_inherited_headers() {
        assert_eq!(HEADER_NAMES.len(), 10);
        assert_eq!(RECEIPT_VERSION_HEADER, "x-erpx-receipt-version");
        assert_eq!(
            HEADER_NAMES
                .iter()
                .filter(|name| name.eq_ignore_ascii_case(RECEIPT_VERSION_HEADER))
                .count(),
            1
        );
        assert!(
            !HEADER_NAMES
                .iter()
                .any(|name| name.eq_ignore_ascii_case("x-erpx-context-user"))
        );
        assert!(
            !HEADER_NAMES
                .iter()
                .any(|name| name.eq_ignore_ascii_case(REQUESTED_COMPANY_HEADER))
        );
        let inherited = [
            ("x-erpx-receipt-version".to_owned(), "1".to_owned()),
            ("X-ERPX-RECEIPT-VERSION".to_owned(), "2".to_owned()),
            ("x-erpx-context-user".to_owned(), "editor-1".to_owned()),
            ("x-custom".to_owned(), "kept".to_owned()),
        ];
        let retained: Vec<(String, String)> = inherited
            .iter()
            .filter(|(name, _)| {
                !HEADER_NAMES
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
                    && !name.eq_ignore_ascii_case(REQUESTED_COMPANY_HEADER)
                    && !name.eq_ignore_ascii_case("origin")
            })
            .cloned()
            .collect();
        assert!(
            retained
                .iter()
                .all(|(name, _)| !name.eq_ignore_ascii_case(RECEIPT_VERSION_HEADER))
        );
        assert_eq!(
            retained
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["editor-1"]
        );
        assert_eq!(
            retained
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-custom"))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["kept"]
        );
        let context = Context::new(
            "company-1",
            "assign-1",
            3,
            2,
            Some("main".to_owned()),
            None,
        )
        .unwrap();
        let out = crate::workspace_submission::send_headers(
            &retained,
            &context,
            "editor-1",
            "submission-key-001",
        )
        .unwrap();
        assert_eq!(
            out.iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case(RECEIPT_VERSION_HEADER))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["2"]
        );
        assert_eq!(
            out.iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["editor-1"]
        );
    }
}
