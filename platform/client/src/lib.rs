pub mod http;

pub use http::{
    ClientProbe, HttpError, HttpInbox, Transport, TransportResponse, CLIENT_MAX_API_VERSION,
    CLIENT_MIN_API_VERSION,
};

#[cfg(target_arch = "wasm32")]
pub use http::Browser;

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
pub(crate) const HEADER_NAMES: [&str; 9] = [
    COMPANY_HEADER,
    ASSIGNMENT_HEADER,
    REVISION_HEADER,
    ASSIGNMENT_VERSION_HEADER,
    BRANCH_HEADER,
    DEPARTMENT_HEADER,
    MODULE_HEADER,
    DESTINATION_HEADER,
    PROOF_HEADER,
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
    !value.is_empty()
        && value.len() <= 256
        && value.chars().all(|ch| (' '..='~').contains(&ch))
}

fn header_safe(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 8192
        && value.chars().all(|ch| (' '..='~').contains(&ch))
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

fn slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || byte == b'_'
                || byte == b'-'
        })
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
    company_id: Option<String>,
    company_slug: Option<String>,
    company_name: Option<String>,
    role: Option<String>,
    branch_slug: Option<String>,
    department_slug: Option<String>,
    expires_at: Option<i64>,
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
            company_id: None,
            company_slug: None,
            company_name: None,
            role,
            branch_slug,
            department_slug,
            expires_at,
            sections: Vec::new(),
        }
    }

    pub fn with_sections(mut self, sections: Vec<Section>) -> Self {
        self.sections = sections;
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
        Err(format!("inbox item {id} is not pending"))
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

    fn work_context(&self) -> Option<&WorkContext> {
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
}

impl Inbox {
    pub fn sample() -> Self {
        Self::new(MemoryInbox::sample())
    }
}

impl<P: InboxPort> Inbox<P> {
    pub fn new(inner: P) -> Self {
        Self { inner }
    }

    pub fn items(&self) -> &[Item] {
        self.inner.items()
    }

    pub fn complete(&mut self, id: u64) -> Result<(), String> {
        self.inner.complete(id)
    }

    pub fn refresh(&mut self) -> Result<(), String> {
        self.inner.refresh()
    }

    pub fn flush_pending(&mut self) -> Result<(), String> {
        self.inner.flush_pending()
    }

    pub fn retry_pending(&mut self, id: u64) -> Result<(), String> {
        self.inner.retry_pending(id)
    }

    pub fn pending_completions(&self) -> Vec<u64> {
        self.inner.pending_completions()
    }

    pub fn last_checked(&self) -> Option<i64> {
        self.inner.last_checked()
    }

    pub fn session_expired(&self) -> bool {
        self.inner.session_expired()
    }

    pub fn probe(&self) -> Option<&ClientProbe> {
        self.inner.probe()
    }

    pub fn has_more(&self) -> bool {
        self.inner.has_more()
    }

    pub fn load_more(&mut self) -> Result<usize, String> {
        self.inner.load_more()
    }

    pub fn wire_id(&self, id: u64) -> Option<&str> {
        self.inner.wire_id(id)
    }

    pub fn company_id(&self) -> Option<&str> {
        self.inner.company_id()
    }

    pub fn company_slug(&self) -> Option<&str> {
        self.inner.company_slug()
    }

    pub fn company_name(&self) -> Option<&str> {
        self.inner.company_name()
    }

    pub fn counts(&self) -> Counts {
        self.inner.counts()
    }

    pub fn work_context(&self) -> Option<&WorkContext> {
        self.inner.work_context()
    }

    pub fn work_error(&self) -> Option<&str> {
        self.inner.work_error()
    }

    pub fn fetch_work_context(&mut self) -> Result<Option<WorkContext>, String> {
        self.inner.fetch_work_context()
    }

    pub fn preference(&self) -> Option<&Preference> {
        self.inner.preference()
    }

    pub fn fetch_preference(&mut self) -> Result<Option<Preference>, String> {
        self.inner.fetch_preference()
    }

    pub fn save_preference(
        &mut self,
        section_id: Option<&str>,
        expected_revision: u64,
    ) -> Result<Preference, String> {
        self.inner.save_preference(section_id, expected_revision)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Context, DESTINATION_HEADER, Inbox, InboxPort, MODULE_HEADER, MemoryInbox, PROOF_HEADER,
        Preference, Section, WorkContext, fingerprint_matches, normalize_fingerprint,
    };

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

        assert!(inbox
            .items()
            .iter()
            .all(|item| item.href.is_none()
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
            Context::new(
                "co-acme",
                "as-7",
                42,
                3,
                Some("a".repeat(129)),
                None
            ),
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
        assert!(!context
            .headers()
            .iter()
            .any(|(name, _)| name == MODULE_HEADER
                || name == DESTINATION_HEADER
                || name == PROOF_HEADER));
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
        assert!(headers
            .iter()
            .any(|(name, value)| name == MODULE_HEADER && value == "pos"));
        assert!(headers
            .iter()
            .any(|(name, value)| name == DESTINATION_HEADER && value == "pos"));
        assert!(headers
            .iter()
            .any(|(name, value)| name == PROOF_HEADER
                && value == "__Host-erpx-product=abc123"));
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
    fn memory_adapter_satisfies_the_port() {
        let mut port: Box<dyn InboxPort> = Box::new(MemoryInbox::sample());

        assert_eq!(port.company_id(), None);
        assert_eq!(port.company_slug(), None);
        assert_eq!(port.company_name(), None);
        assert_eq!(Inbox::sample().company_id(), None);
        assert_eq!(Inbox::sample().company_slug(), None);
        assert_eq!(Inbox::sample().company_name(), None);
        assert_eq!(port.items().len(), 5);
        assert_eq!(port.complete(5), Ok(()));
        assert!(port.items()[4].done);
    }
}
