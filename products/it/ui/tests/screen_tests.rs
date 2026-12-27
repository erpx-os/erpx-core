use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_it_product_ui::port::{
    Assignment, AssignmentPage, Entry, EntryDetail, EntryPage, Fut, HttpItPort, ItError, ItPort,
};
use erpx_it_product_ui::directory::{
    DirCase, DirConnection, DirJob, DirReceipt, DirRefresh, DirectoryData, dir_cancel_key,
    dir_can_cancel, dir_can_refresh, dir_can_retry, dir_refresh_key, dir_retry_key,
    dir_review_key,
};
use erpx_it_product_ui::resources::{
    ResOperation, ResPackage, ResReceipt, ResourcesData, res_can_retry, res_retry_key,
};
use erpx_it_product_ui::gpo::{
    GpoOverview, GpoPolicyInput, GpoPreview, GpoReceipt, GpoRule, GpoTask, gpo_expected_version,
    gpo_publish_key, new_gpo_policy, policies_grant,
};
use erpx_it_product_ui::settings::{
    MappingProposal, SetGroup, SetMapping, SetNode, SetReceipt, SetRole, SettingsData,
    new_mapping_proposal, set_mapping_key,
};
use erpx_it_product_ui::screens::{
    Grant, HeldApply, Pick, Probes, Section, View, apply_replayable, assignment_rows,
    can_revoke, dir_case_rows, dir_connection_rows, dir_job_rows, entry_rows, error_line,
    find_assignment, find_entry, list_blocked, pick_assignment, pick_entry, picked_assignment,
    res_operation_rows, res_package_rows, retryable, scoped_record, set_group_rows,
    set_mapping_rows, set_role_rows, state_line, suite_grant, suite_open, view,
};

fn run<T>(future: impl Future<Output = T>) -> T {
    let mut future = Box::pin(future);
    let waker = Waker::noop();
    let mut cx = TaskContext::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    reply: Arc<Result<(u16, String), String>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("post is not used by reads".to_owned())
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("patch is not used by reads".to_owned())
    }
}

fn sample_entry() -> Entry {
    Entry {
        id: "person:p-1".to_owned(),
        kind: "person".to_owned(),
        label: "Ada".to_owned(),
        email: "ada@example.test".to_owned(),
        user_id: "u-1".to_owned(),
        person_id: "p-1".to_owned(),
        connection_id: String::new(),
        external_id: String::new(),
        source: "ERPX".to_owned(),
        status: "active".to_owned(),
        account: "ERPX account".to_owned(),
        sync: "Local record".to_owned(),
        access_status: String::new(),
    }
}

fn sample_assignment() -> Assignment {
    Assignment {
        id: "as-1".to_owned(),
        user_id: "u-1".to_owned(),
        role: "role-admin".to_owned(),
        scope_kind: "company".to_owned(),
        source: "manual".to_owned(),
        version: 3,
        active: true,
        company_id: "co-1".to_owned(),
        branch_id: Some("br-1".to_owned()),
        scope_node_id: Some("node-1".to_owned()),
        valid_from: 10,
        valid_until: 99000,
        revoked_at: None,
        person_id: Some("p-1".to_owned()),
        connection_id: Some("conn-1".to_owned()),
        identity_status: Some("active".to_owned()),
        login_policy: Some("directory".to_owned()),
        group_name: Some("Ops directory".to_owned()),
        connection_status: Some("connected".to_owned()),
        directory_enabled: Some(true),
    }
}

struct Mock {
    entries: Vec<Entry>,
    assignments: Vec<Assignment>,
    directory: Option<Result<DirectoryData, ItError>>,
    dir_retry: Option<Result<DirReceipt, ItError>>,
    dir_cancel: Option<Result<DirReceipt, ItError>>,
    dir_refresh: Option<Result<DirRefresh, ItError>>,
    resources: Option<Result<ResourcesData, ItError>>,
    res_retry: Option<Result<ResReceipt, ItError>>,
    settings: Option<Result<SettingsData, ItError>>,
    set_propose: Option<Result<SetReceipt, ItError>>,
    gpo: Option<Result<GpoOverview, ItError>>,
    gpo_preview: Option<Result<GpoPreview, ItError>>,
    gpo_publish: Option<Result<GpoReceipt, ItError>>,
    fail: Option<ItError>,
}

fn sample_directory() -> DirectoryData {
    DirectoryData {
        connections: vec![DirConnection {
            id: "conn-1".to_owned(),
            name: "Main AD".to_owned(),
            provider: "active_directory".to_owned(),
            version: 4,
            write_enabled: true,
            tested_version: Some(4),
            inventory_objects: Some(2),
            inventory_provider_version: Some("p1".to_owned()),
            inventory_observed_at: Some(5),
            mappings: 1,
        }],
        jobs: vec![DirJob {
            id: "job-1".to_owned(),
            connection_id: "conn-1".to_owned(),
            status: "completed".to_owned(),
            version: 2,
            created_at: 1000,
            last_error: None,
            review_id: None,
            approval_mode: None,
        }],
        cases: vec![DirCase {
            id: "case-1".to_owned(),
            name: "Ada".to_owned(),
            kind: "offboarding".to_owned(),
            effective_at: 2000,
            account_ids: vec!["acct-1".to_owned()],
        }],
        can_apply: true,
        can_manage: false,
        can_review: true,
    }
}

fn sample_resources() -> ResourcesData {
    ResourcesData {
        packages: vec![ResPackage {
            id: "app-1".to_owned(),
            person_id: "p-1".to_owned(),
            package_id: "pkg-standard".to_owned(),
            package_revision: 3,
            source_kind: "position".to_owned(),
            active: true,
            created_at: 1700000000000,
            valid_until: Some(1800000000000),
            ended_at: None,
        }],
        operations: vec![ResOperation {
            id: "op-1".to_owned(),
            status: "retry".to_owned(),
            version: 2,
            last_error: Some("PROVISIONING_RETRY_REQUIRED".to_owned()),
            steps: 2,
            reviews_pending: 1,
            created_at: 1700000001000,
        }],
    }
}

impl Mock {
    fn sample() -> Self {
        Self {
            entries: vec![
                sample_entry(),
                Entry {
                    id: "group:c-1:g-1".to_owned(),
                    kind: "group".to_owned(),
                    label: "Ops".to_owned(),
                    email: String::new(),
                    user_id: String::new(),
                    person_id: String::new(),
                    connection_id: "c-1".to_owned(),
                    external_id: "g-1".to_owned(),
                    source: "Directory".to_owned(),
                    status: "Read-only directory group".to_owned(),
                    account: "Scoped ERPX mappings".to_owned(),
                    sync: "Synced".to_owned(),
                    access_status: String::new(),
                },
            ],
            assignments: vec![
                sample_assignment(),
                Assignment {
                    id: "as-2".to_owned(),
                    user_id: "u-2".to_owned(),
                    role: "role-viewer".to_owned(),
                    scope_kind: "branch".to_owned(),
                    source: "directory".to_owned(),
                    version: 1,
                    active: false,
                    company_id: "co-1".to_owned(),
                    branch_id: None,
                    scope_node_id: None,
                    valid_from: 10,
                    valid_until: 99000,
                    revoked_at: Some(55),
                    person_id: None,
                    connection_id: None,
                    identity_status: Some("suspended".to_owned()),
                    login_policy: Some("local".to_owned()),
                    group_name: None,
                    connection_status: None,
                    directory_enabled: None,
                },
            ],
            directory: None,
            dir_retry: None,
            dir_cancel: None,
            dir_refresh: None,
            resources: None,
            res_retry: None,
            settings: None,
            set_propose: None,
            gpo: None,
            gpo_preview: None,
            gpo_publish: None,
            fail: None,
        }
    }
}

impl ItPort for Mock {
    fn list_entries<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, EntryPage> {
        let page = EntryPage {
            items: self.entries.clone(),
            total: self.entries.len() as i64,
            next_cursor: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_entry<'a>(&'a self, id: &'a str) -> Fut<'a, Option<EntryDetail>> {
        let found = self.entries.iter().find(|entry| entry.id == id).cloned();
        let assignment = sample_assignment();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found.map(|entry| EntryDetail {
                    entry,
                    assignments: vec![assignment],
                    linked: Vec::new(),
                })),
            }
        })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        let page = AssignmentPage {
            items: self.assignments.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>> {
        let found = self.assignments.iter().find(|item| item.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_directory<'a>(&'a self) -> Fut<'a, DirectoryData> {
        let directory = self.directory.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match directory {
                    Some(result) => result,
                    None => Err(ItError::Invalid(
                        "directory is not available on this access path".to_owned(),
                    )),
                },
            }
        })
    }

    fn retry_job<'a>(&'a self, _job: &'a DirJob, _key: &'a str) -> Fut<'a, DirReceipt> {
        let stored = self.dir_retry.clone();
        Box::pin(async move {
            match stored {
                Some(result) => result,
                None => Err(ItError::Invalid(
                    "directory work actions are not available on this access path".to_owned(),
                )),
            }
        })
    }

    fn cancel_job<'a>(&'a self, _job: &'a DirJob, _key: &'a str) -> Fut<'a, DirReceipt> {
        let stored = self.dir_cancel.clone();
        Box::pin(async move {
            match stored {
                Some(result) => result,
                None => Err(ItError::Invalid(
                    "directory work actions are not available on this access path".to_owned(),
                )),
            }
        })
    }

    fn refresh_connection<'a>(
        &'a self,
        _connection: &'a DirConnection,
        _key: &'a str,
    ) -> Fut<'a, DirRefresh> {
        let stored = self.dir_refresh.clone();
        Box::pin(async move {
            match stored {
                Some(result) => result,
                None => Err(ItError::Invalid(
                    "directory work actions are not available on this access path".to_owned(),
                )),
            }
        })
    }

    fn list_resources<'a>(&'a self) -> Fut<'a, ResourcesData> {
        let resources = self.resources.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match resources {
                    Some(result) => result,
                    None => Err(ItError::Invalid(
                        "resources are not available on this access path".to_owned(),
                    )),
                },
            }
        })
    }

    fn retry_operation<'a>(&'a self, _operation: &'a ResOperation, _key: &'a str) -> Fut<'a, ResReceipt> {
        let stored = self.res_retry.clone();
        Box::pin(async move {
            match stored {
                Some(result) => result,
                None => Err(ItError::Invalid(
                    "resource work actions are not available on this access path".to_owned(),
                )),
            }
        })
    }

    fn list_settings<'a>(&'a self) -> Fut<'a, SettingsData> {
        let settings = self.settings.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match settings {
                    Some(result) => result,
                    None => Err(ItError::Invalid(
                        "settings are not available on this access path".to_owned(),
                    )),
                },
            }
        })
    }

    fn propose_mapping<'a>(
        &'a self,
        _proposal: &'a MappingProposal,
        _key: &'a str,
    ) -> Fut<'a, SetReceipt> {
        let stored = self.set_propose.clone();
        Box::pin(async move {
            match stored {
                Some(result) => result,
                None => Err(ItError::Invalid(
                    "settings actions are not available on this access path".to_owned(),
                )),
            }
        })
    }

    fn list_gpo_overview<'a>(&'a self) -> Fut<'a, GpoOverview> {
        let gpo = self.gpo.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match gpo {
                    Some(result) => result,
                    None => Err(ItError::Invalid(
                        "policies are not available on this access path".to_owned(),
                    )),
                },
            }
        })
    }

    fn preview_gpo_policy<'a>(&'a self, _input: &'a GpoPolicyInput) -> Fut<'a, GpoPreview> {
        let stored = self.gpo_preview.clone();
        Box::pin(async move {
            match stored {
                Some(result) => result,
                None => Err(ItError::Invalid(
                    "policy actions are not available on this access path".to_owned(),
                )),
            }
        })
    }

    fn publish_gpo_policy<'a>(
        &'a self,
        _input: &'a GpoPolicyInput,
        _token: &'a str,
        _key: &'a str,
    ) -> Fut<'a, GpoReceipt> {
        let stored = self.gpo_publish.clone();
        Box::pin(async move {
            match stored {
                Some(result) => result,
                None => Err(ItError::Invalid(
                    "policy actions are not available on this access path".to_owned(),
                )),
            }
        })
    }
}

fn sample_gpo() -> GpoOverview {
    GpoOverview {
        rules: vec![GpoRule {
            id: "rule-1".to_owned(),
            target_kind: "position".to_owned(),
            target_id: "pos-1".to_owned(),
            target_name: "Operations Manager".to_owned(),
            version: 3,
            revision: 2,
            connection_id: "conn-1".to_owned(),
            gpo_id: "gpo-1".to_owned(),
            user_filter_group_id: "grp-1".to_owned(),
            computer_target_ou_id: "ou-1".to_owned(),
            active: true,
            directory_status: "pending".to_owned(),
            legacy_position_id: "pos-1".to_owned(),
        }],
        tasks: vec![GpoTask {
            position_id: "pos-1".to_owned(),
            position_name: "Operations Manager".to_owned(),
            version: 5,
            policy_version: 3,
            status: "pending".to_owned(),
            mapping_count: 1,
            verified_count: 0,
        }],
        can_manage: true,
    }
}

const GPO_TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn sample_gpo_preview() -> GpoPreview {
    GpoPreview {
        token: GPO_TOKEN.to_owned(),
        expires_at: 1700000600000,
        target_name: "Operations Manager".to_owned(),
        positions: vec![erpx_it_product_ui::gpo::GpoPosition {
            id: "pos-1".to_owned(),
            title: "Operations Manager".to_owned(),
        }],
        holders: vec![erpx_it_product_ui::gpo::GpoHolder {
            person_id: "p-1".to_owned(),
            engagement_id: "e-1".to_owned(),
            name: "Ada".to_owned(),
            account_ids: vec!["acct-1".to_owned()],
        }],
        changes: erpx_it_product_ui::gpo::GpoChanges {
            add: vec!["acct-1".to_owned()],
            remove: Vec::new(),
            retained: Vec::new(),
        },
    }
}

#[test]
fn mock_entry_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_entries(None)).expect("entry page");
    let rows = entry_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Ada");
    assert_eq!(rows[0].sub, "person · active");
    assert_eq!(rows[0].tag, "Local record");
    assert_eq!(
        pick_entry(&page, "group:c-1:g-1"),
        Pick::Show("group:c-1:g-1".to_owned())
    );
    assert_eq!(pick_entry(&page, "gone"), Pick::Missing("gone".to_owned()));
    assert!(find_entry(&page, "person:p-1").is_some());
    let found = run(mock.get_entry("person:p-1")).expect("entry read");
    let detail = found.expect("some detail");
    assert_eq!(detail.entry.label, "Ada");
    assert_eq!(detail.assignments.len(), 1);
    let absent = run(mock.get_entry("gone")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn mock_assignment_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_assignments()).expect("assignment page");
    let rows = assignment_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "role-admin");
    assert_eq!(rows[0].sub, "u-1 · company");
    assert_eq!(rows[0].tag, "active");
    assert_eq!(rows[1].tag, "inactive");
    assert_eq!(
        pick_assignment(&page, "as-2"),
        Pick::Show("as-2".to_owned())
    );
    assert_eq!(pick_assignment(&page, "gone"), Pick::Missing("gone".to_owned()));
    assert!(find_assignment(&page, "as-1").is_some());
    let found = run(mock.get_assignment("as-1")).expect("assignment read");
    assert_eq!(found.map(|item| item.role), Some("role-admin".to_owned()));
    assert_eq!(state_line(true), "active");
    assert_eq!(state_line(false), "inactive");
}

#[test]
fn assignment_wire_fields_survive_selection_and_gate_revoke() {
    let mock = Mock::sample();
    let first = run(mock.get_assignment("as-1"))
        .expect("assignment read")
        .expect("some assignment");
    assert_eq!(first.company_id, "co-1");
    assert_eq!(first.branch_id.as_deref(), Some("br-1"));
    assert_eq!(first.scope_node_id.as_deref(), Some("node-1"));
    assert_eq!(first.valid_from, 10);
    assert_eq!(first.valid_until, 99000);
    assert_eq!(first.revoked_at, None);
    assert_eq!(first.person_id.as_deref(), Some("p-1"));
    assert_eq!(first.connection_id.as_deref(), Some("conn-1"));
    assert_eq!(first.identity_status.as_deref(), Some("active"));
    assert_eq!(first.login_policy.as_deref(), Some("directory"));
    assert_eq!(first.group_name.as_deref(), Some("Ops directory"));
    assert_eq!(first.connection_status.as_deref(), Some("connected"));
    assert_eq!(first.directory_enabled, Some(true));
    assert!(can_revoke(&first));
    let second = run(mock.get_assignment("as-2"))
        .expect("assignment read")
        .expect("some assignment");
    assert_eq!(second.revoked_at, Some(55));
    assert_eq!(second.branch_id, None);
    assert_eq!(second.identity_status.as_deref(), Some("suspended"));
    assert!(!can_revoke(&second));
    let mut revoked_active = first.clone();
    revoked_active.revoked_at = Some(77);
    assert!(!can_revoke(&revoked_active));
}

#[test]
fn empty_pages_have_no_rows() {
    let entries = EntryPage {
        items: Vec::new(),
        total: 0,
        next_cursor: None,
    };
    let assignments = AssignmentPage { items: Vec::new() };
    assert!(entry_rows(&entries).is_empty());
    assert!(assignment_rows(&assignments).is_empty());
    assert_eq!(pick_entry(&entries, "x"), Pick::Missing("x".to_owned()));
    assert_eq!(
        pick_assignment(&assignments, "x"),
        Pick::Missing("x".to_owned())
    );
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&ItError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&ItError::Unauthorized));
    assert_eq!(
        error_line(&ItError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&ItError::NotFound));
    assert_eq!(
        error_line(&ItError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&ItError::Unavailable("down".to_owned())));
    assert!(!retryable(&ItError::Invalid("bad".to_owned())));
}

#[test]
fn denied_renders_server_message_without_sign_in() {
    let denied = ItError::Denied("This module is unavailable for the current role.".to_owned());
    let line = error_line(&denied);
    assert_eq!(line, "This module is unavailable for the current role.");
    assert!(!line.to_lowercase().contains("sign"));
    assert!(!retryable(&denied));
    assert_eq!(
        error_line(&ItError::Denied(String::new())),
        "Permission denied."
    );
    assert!(error_line(&ItError::Unauthorized).contains("Sign-in required"));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(ItError::Unavailable("down".to_owned()));
    let err = run(mock.list_entries(None)).expect_err("page must fail");
    assert_eq!(err, ItError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpItPort<Rec> {
    HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        transport,
    )
    .with_context(ctx())
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

#[test]
fn http_list_entries_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"total":0,"nextCursor":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_entries(Some("cur/1"))).expect("page");
    assert!(page.items.is_empty());
    assert_eq!(page.total, 0);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/access/entries?cursor=cur%2F1"
    );
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
}

#[test]
fn http_list_entries_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"person:p-1","kind":"person","label":"Ada","email":"ada@example.test","userId":"u-1","personId":"p-1","connectionId":null,"externalId":null,"source":"ERPX","status":"active","account":"ERPX account","sync":"Local record","nodes":["root"]}],"total":41,"nextCursor":"cur2"},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_entries(None)).expect("page");
    assert_eq!(page.next_cursor.as_deref(), Some("cur2"));
    assert_eq!(page.total, 41);
    assert_eq!(page.items.len(), 1);
    let entry = &page.items[0];
    assert_eq!(entry.id, "person:p-1");
    assert_eq!(entry.label, "Ada");
    assert_eq!(entry.user_id, "u-1");
    assert_eq!(entry.person_id, "p-1");
    assert_eq!(entry.email, "ada@example.test");
    assert_eq!(entry.status, "active");
    assert_eq!(entry.sync, "Local record");
}

#[test]
fn http_get_entry_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"entry":{"id":"person:p-1","kind":"person","label":"Ada","userId":"u-1","personId":"p-1","status":"active","accessStatus":"granted"},"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","scope_kind":"company","source":"manual","version":3,"active":true}],"linked":[{"id":"identity:i-1","kind":"identity","label":"Ada AD","userId":"u-1"}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_entry("person:p-1")).expect("entry");
    let detail = got.expect("some detail");
    assert_eq!(detail.entry.label, "Ada");
    assert_eq!(detail.entry.access_status, "granted");
    assert_eq!(detail.assignments.len(), 1);
    assert_eq!(detail.assignments[0].role, "role-admin");
    assert!(detail.assignments[0].active);
    assert_eq!(detail.linked.len(), 1);
    assert_eq!(detail.linked[0].kind, "identity");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/access/objects/person%3Ap-1"
    );
}

#[test]
fn http_list_assignments_parse_workspace() {
    let rec = Rec::new(
        200,
        r#"{"data":{"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","company_id":"co1","scope_kind":"company","source":"manual","version":3,"active":true},{"id":"as-2","user_id":"u-2","role":"role-viewer","scope_kind":"branch","source":"directory","version":1,"active":false}],"roles":[{"id":"role-admin","name":"Admin"}],"evaluatedAt":99},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_assignments()).expect("page");
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].id, "as-1");
    assert_eq!(page.items[0].user_id, "u-1");
    assert_eq!(page.items[0].role, "role-admin");
    assert_eq!(page.items[0].scope_kind, "company");
    assert_eq!(page.items[0].version, 3);
    assert!(page.items[0].active);
    assert!(!page.items[1].active);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/assignments"
    );
}

#[test]
fn http_get_assignment_derives_picked_row_from_list() {
    let rec = Rec::new(
        200,
        r#"{"data":{"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","company_id":"co1","scope_kind":"company","source":"manual","version":3,"active":true},{"id":"as-2","user_id":"u-2","role":"role-viewer","scope_kind":"branch","source":"directory","version":1,"active":false}],"roles":[{"id":"role-admin","name":"Admin"}],"evaluatedAt":99},"context":{}}"#,
    );
    let port = http(rec.clone());
    let found = run(port.get_assignment("as-2")).expect("assignment read");
    let assignment = found.expect("some assignment");
    assert_eq!(assignment.id, "as-2");
    assert_eq!(assignment.user_id, "u-2");
    assert_eq!(assignment.role, "role-viewer");
    assert_eq!(assignment.scope_kind, "branch");
    assert_eq!(assignment.source, "directory");
    assert_eq!(assignment.version, 1);
    assert!(!assignment.active);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/assignments"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
}

#[test]
fn http_get_assignment_missing_id_is_none() {
    let rec = Rec::new(
        200,
        r#"{"data":{"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","scope_kind":"company","source":"manual","version":3,"active":true}],"roles":[],"evaluatedAt":99},"context":{}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_assignment("gone")).expect("missing read"),
        None
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/assignments"
    );
}

#[test]
fn http_get_assignment_transport_failure_is_unavailable() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.get_assignment("as-1")).expect_err("must be unavailable");
    assert_eq!(err, ItError::Unavailable("connection refused".to_owned()));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_auth_statuses_split() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_entries(None)).expect_err("must be unauthorized");
    assert_eq!(err, ItError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_entry("person:p-1")).expect_err("must be denied");
    assert_eq!(err, ItError::Denied("No access".to_owned()));
}

#[test]
fn http_403_module_unavailable_is_denied_with_server_message() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"MODULE_UNAVAILABLE","message":"This module is unavailable for the current role."}}"#,
    ));
    let err = run(port.list_entries(None)).expect_err("403 must fail");
    assert_eq!(
        err,
        ItError::Denied("This module is unavailable for the current role.".to_owned())
    );
    assert!(!error_line(&err).to_lowercase().contains("sign"));
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"ACCESS_OBJECT_NOT_FOUND","message":"This object is unavailable in your selected work context."}}"#,
    ));
    assert_eq!(run(port.get_entry("person:gone")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_assignments()).expect_err("list 404 must fail");
    assert_eq!(err, ItError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_assignments()).expect_err("must be unavailable");
    assert_eq!(
        err,
        ItError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"PEOPLE_PAYROLL_ACCESS_UNAVAILABLE","message":"The access service is unavailable."}}"#,
    ));
    let err = run(port.list_entries(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        ItError::Unavailable("The access service is unavailable.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpItPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_entries(None)).expect_err("empty slug must fail");
    assert_eq!(
        err,
        ItError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_entry("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ItError::Invalid("entry id is required".to_owned())
    );
    let err = run(port.get_assignment("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ItError::Invalid("assignment id is required".to_owned())
    );
}

#[test]
fn http_list_entries_missing_items_is_unavailable() {
    let rec = Rec::new(200, r#"{"data":{"total":0,"nextCursor":null},"context":{}}"#);
    let port = http(rec.clone());
    let err = run(port.list_entries(None)).expect_err("missing items must fail");
    assert_eq!(err, ItError::Unavailable("missing items list".to_owned()));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_list_assignments_missing_assignments_is_unavailable() {
    let rec = Rec::new(200, r#"{"data":{"roles":[],"evaluatedAt":99},"context":{}}"#);
    let port = http(rec.clone());
    let err = run(port.list_assignments()).expect_err("missing assignments must fail");
    assert_eq!(
        err,
        ItError::Unavailable("missing assignments list".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_assignment_missing_assignments_is_unavailable() {
    let rec = Rec::new(200, r#"{"data":{"roles":[],"evaluatedAt":99},"context":{}}"#);
    let port = http(rec.clone());
    let err = run(port.get_assignment("as-1")).expect_err("missing assignments must fail");
    assert_eq!(
        err,
        ItError::Unavailable("missing assignments list".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_assignment_list_not_found_is_error() {
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_assignment("as-1")).expect_err("list 404 must fail, not read as not found");
    assert_eq!(err, ItError::NotFound);
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_assignment_reads_denied_are_denied() {
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.list_assignments()).expect_err("denied list must fail");
    assert_eq!(err, ItError::Denied("No access".to_owned()));
    let err = run(port.get_assignment("as-1")).expect_err("denied read must fail");
    assert_eq!(err, ItError::Denied("No access".to_owned()));
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_assignment_reads_conflict_are_conflict() {
    let rec = Rec::new(
        409,
        r#"{"error":{"code":"IAM_ACCESS_CHANGED","message":"Your current identity or selected role changed. Reload before retrying."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.list_assignments()).expect_err("conflict list must fail");
    assert_eq!(
        err,
        ItError::Conflict(
            "Your current identity or selected role changed. Reload before retrying.".to_owned()
        )
    );
    let err = run(port.get_assignment("as-1")).expect_err("conflict read must fail");
    assert_eq!(
        err,
        ItError::Conflict(
            "Your current identity or selected role changed. Reload before retrying.".to_owned()
        )
    );
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_assignment_other_company_is_unavailable_branch_accepted() {
    let bad = ItError::Unavailable("malformed assignment row".to_owned());
    let other_company = r#"{"data":{"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","company_id":"co2","scope_kind":"company","source":"manual","version":3,"active":true}],"roles":[],"evaluatedAt":99},"context":{}}"#;
    let port = http(Rec::new(200, other_company));
    assert_eq!(run(port.list_assignments()), Err(bad.clone()));
    let port = http(Rec::new(200, other_company));
    assert_eq!(run(port.get_assignment("as-1")), Err(bad.clone()));
    let other_branch = r#"{"data":{"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","company_id":"co1","branch_id":"hkt","scope_kind":"branch","source":"manual","version":3,"active":true}],"roles":[],"evaluatedAt":99},"context":{}}"#;
    let port = http(Rec::new(200, other_branch));
    let page = run(port.list_assignments()).expect("other branch id page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].branch_id.as_deref(), Some("hkt"));
    let port = http(Rec::new(200, other_branch));
    let found = run(port.get_assignment("as-1"))
        .expect("other branch id read")
        .expect("some assignment");
    assert_eq!(found.branch_id.as_deref(), Some("hkt"));
    let unscoped = r#"{"data":{"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","scope_kind":"company","source":"manual","version":3,"active":true}],"roles":[],"evaluatedAt":99},"context":{}}"#;
    let port = http(Rec::new(200, unscoped));
    let page = run(port.list_assignments()).expect("absent company stays readable");
    assert_eq!(page.items.len(), 1);
    let entry_other_company = r#"{"data":{"entry":{"id":"person:p-1","kind":"person","label":"Ada"},"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","company_id":"co2","scope_kind":"company","source":"manual","version":3,"active":true}],"linked":[]},"context":{}}"#;
    let port = http(Rec::new(200, entry_other_company));
    assert_eq!(run(port.get_entry("person:p-1")), Err(bad));
}

#[test]
fn http_get_entry_malformed_entry_is_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":{"entry":{"kind":"person"},"assignments":[],"linked":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_entry("person:p-1")).expect_err("malformed entry must fail");
    assert_eq!(
        err,
        ItError::Unavailable("malformed entry record".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_entry_missing_detail_lists_is_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":{"entry":{"id":"person:p-1","kind":"person","label":"Ada"}},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_entry("person:p-1")).expect_err("missing lists must fail");
    assert_eq!(
        err,
        ItError::Unavailable("missing assignments list".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_entry_transport_failure_is_unavailable() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.get_entry("person:p-1")).expect_err("must be unavailable");
    assert_eq!(err, ItError::Unavailable("connection refused".to_owned()));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_list_entries_id_less_row_is_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"person:p-1","kind":"person","label":"Ada","status":"active"},{"kind":"person","label":"No id"}],"total":2,"nextCursor":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.list_entries(None)).expect_err("id-less entry row must fail");
    assert_eq!(err, ItError::Unavailable("malformed entry row".to_owned()));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_list_entries_empty_id_row_is_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"","kind":"person","label":"Empty id"}],"total":1,"nextCursor":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.list_entries(None)).expect_err("empty-id entry row must fail");
    assert_eq!(err, ItError::Unavailable("malformed entry row".to_owned()));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_list_assignments_id_less_row_is_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":{"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","scope_kind":"company","source":"manual","version":3,"active":true},{"user_id":"u-2","role":"role-viewer"}],"roles":[],"evaluatedAt":99},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.list_assignments()).expect_err("id-less assignment row must fail");
    assert_eq!(
        err,
        ItError::Unavailable("malformed assignment row".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_entry_id_less_detail_row_is_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":{"entry":{"id":"person:p-1","kind":"person","label":"Ada"},"assignments":[{"user_id":"u-1","role":"role-admin"}],"linked":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_entry("person:p-1")).expect_err("id-less assignment must fail");
    assert_eq!(
        err,
        ItError::Unavailable("malformed assignment row".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(
        200,
        r#"{"data":{"entry":{"id":"person:p-1","kind":"person","label":"Ada"},"assignments":[],"linked":[{"kind":"identity","label":"No id"}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_entry("person:p-1")).expect_err("id-less linked entry must fail");
    assert_eq!(err, ItError::Unavailable("malformed entry row".to_owned()));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_assignment_id_less_row_is_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":{"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","scope_kind":"company","source":"manual","version":3,"active":true},{"user_id":"u-9","role":"role-viewer"}],"roles":[],"evaluatedAt":99},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_assignment("as-1")).expect_err("id-less list row must fail");
    assert_eq!(
        err,
        ItError::Unavailable("malformed assignment row".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_access_snapshot_id_less_rows_are_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":{"subjects":[{"email":"no-id@example.test"}],"roles":[],"units":[],"permissions":[],"canApply":false,"authorizingUntil":0},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_access_snapshot()).expect_err("id-less subject must fail");
    assert_eq!(err, ItError::Unavailable("malformed subject row".to_owned()));
    let rec = Rec::new(
        200,
        r#"{"data":{"subjects":[],"roles":[],"units":[],"permissions":[{"label":"No id"}],"canApply":false,"authorizingUntil":0},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_access_snapshot()).expect_err("id-less permission must fail");
    assert_eq!(
        err,
        ItError::Unavailable("malformed permission row".to_owned())
    );
}

#[test]
fn http_access_snapshot_protected_permissions_still_excluded() {
    let rec = Rec::new(
        200,
        r#"{"data":{"subjects":[],"roles":[],"units":[],"permissions":[{"id":"company.owner","label":"Owner"},{"id":"module.x.read","label":"X read"}],"canApply":false,"authorizingUntil":0},"context":{}}"#,
    );
    let port = http(rec.clone());
    let snap = run(port.get_access_snapshot()).expect("snapshot");
    assert_eq!(snap.permissions.len(), 1);
    assert_eq!(snap.permissions[0].id, "module.x.read");
}

#[test]
fn http_list_agents_id_less_row_is_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":{"agents":[{"name":"No id"}],"versions":[],"pools":[],"assignments":[],"invocations":[],"sessions":[],"members":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.list_agents()).expect_err("id-less agent row must fail");
    assert_eq!(err, ItError::Unavailable("malformed agent row".to_owned()));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_ai_overview_id_less_rows_are_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":{"connections":[{"name":"No id"}],"selection":{"version":1,"mode":"deployment"},"usage":[],"deploymentAvailable":false,"keyStorageReady":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.ai_overview()).expect_err("id-less connection must fail");
    assert_eq!(
        err,
        ItError::Unavailable("malformed AI connection row".to_owned())
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"connections":[],"selection":{"version":1,"mode":"deployment"},"usage":[{"requests":3}],"deploymentAvailable":false,"keyStorageReady":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.ai_overview()).expect_err("model-less usage row must fail");
    assert_eq!(
        err,
        ItError::Unavailable("malformed AI usage row".to_owned())
    );
}

#[test]
fn standalone_port_without_context_uses_slug_url_and_no_context_headers() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"total":0,"nextCursor":null},"context":{}}"#,
    );
    let port = HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    assert_eq!(port.scope_stamp(), "4:acme|0|");
    let page = run(port.list_entries(None)).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/access/entries"
    );
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
}

#[test]
fn context_sends_branch_and_department_on_assignments() {
    let rec = Rec::new(
        200,
        r#"{"data":{"assignments":[],"roles":[],"evaluatedAt":99},"context":{}}"#,
    );
    let both = Context::new(
        "co1",
        "asg1",
        7,
        3,
        Some("bkk".to_owned()),
        Some("ops".to_owned()),
    )
    .expect("context");
    let port = HttpItPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(both);
    let page = run(port.list_assignments()).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-department"),
        Some("ops")
    );
}

#[test]
fn server_only_and_stale_context_headers_are_never_sent() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"total":0,"nextCursor":null},"context":{}}"#,
    );
    let port = HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-user".to_owned(), "u-9".to_owned()),
            (
                "x-erpx-context-permissions".to_owned(),
                "iam.read".to_owned(),
            ),
            ("x-erpx-context-scope-kind".to_owned(), "holding".to_owned()),
            ("x-erpx-context-scope-node".to_owned(), "node-9".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            (
                "x-erpx-workspace-branch".to_owned(),
                "stale-branch".to_owned(),
            ),
        ],
        rec.clone(),
    )
    .with_context(ctx());
    run(port.list_entries(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-permissions"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-scope-kind"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-scope-node"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
}

fn stamp_for(company: &str, branch: Option<&str>, department: Option<&str>) -> String {
    let context = Context::new(
        company,
        "asg1",
        7,
        3,
        branch.map(str::to_owned),
        department.map(str::to_owned),
    )
    .expect("context");
    HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        Rec::new(200, "{}"),
    )
    .with_context(context)
    .scope_stamp()
}

#[test]
fn scope_stamp_tracks_company_branch_and_department() {
    let base = stamp_for("co1", Some("bkk"), None);
    assert_eq!(base, stamp_for("co1", Some("bkk"), None));
    assert_ne!(base, stamp_for("co2", Some("bkk"), None));
    assert_ne!(base, stamp_for("co1", Some("hkt"), None));
    assert_ne!(base, stamp_for("co1", None, None));
    assert_ne!(base, stamp_for("co1", Some("bkk"), Some("ops")));
}

#[test]
fn stale_workspace_and_failed_reload_assignment_cannot_remain_actionable() {
    let prior_stamp = stamp_for("co1", Some("bkk"), None);
    let current_stamp = stamp_for("co2", Some("hkt"), None);
    assert_ne!(prior_stamp, current_stamp);
    let assignment = sample_assignment();
    let want = Some(current_stamp.clone());
    let stale = Some(Some((prior_stamp, Ok(Some(assignment.clone())))));
    let stale_shown = scoped_record(&stale, &want);
    assert_eq!(stale_shown, None);
    assert!(matches!(view(stale_shown.as_ref()), View::Wait));
    let denied_reload: Option<Option<(String, Result<Option<Assignment>, ItError>)>> =
        Some(Some((
            current_stamp.clone(),
            Err(ItError::Denied("No access".to_owned())),
        )));
    let denied_shown = scoped_record(&denied_reload, &want);
    assert_eq!(
        denied_shown,
        Some(Err(ItError::Denied("No access".to_owned())))
    );
    assert!(matches!(view(denied_shown.as_ref()), View::Fail(_)));
    let refreshed = Some(Some((current_stamp, Ok(Some(assignment.clone())))));
    let refreshed_shown = scoped_record(&refreshed, &want);
    assert_eq!(refreshed_shown, Some(Ok(Some(assignment.clone()))));
    let shown = refreshed_shown
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .and_then(|found| found.as_ref())
        .expect("current record must be shown");
    assert_eq!(picked_assignment("as-1", Some(shown)), Some(shown));
    assert!(can_revoke(shown));
}

#[test]
fn revoked_or_unavailable_list_blocks_and_uncertain_apply_replays_held() {
    assert!(list_blocked(&ItError::Unauthorized));
    assert!(list_blocked(&ItError::Denied("revoked".to_owned())));
    assert!(list_blocked(&ItError::Unavailable("down".to_owned())));
    assert!(!list_blocked(&ItError::Invalid("bad".to_owned())));
    assert!(!list_blocked(&ItError::Conflict("stale".to_owned())));
    let held = HeldApply {
        token: "123e4567-e89b-42d3-a456-426614174000".to_owned(),
        key: "it-access-apply-key-1".to_owned(),
    };
    assert!(apply_replayable(
        &Some(ItError::Uncertain("lost".to_owned())),
        &Some(held.clone())
    ));
    assert!(apply_replayable(
        &Some(ItError::Unavailable("down".to_owned())),
        &Some(held.clone())
    ));
    assert!(!apply_replayable(
        &Some(ItError::Conflict("stale".to_owned())),
        &Some(held.clone())
    ));
    assert!(!apply_replayable(
        &Some(ItError::Uncertain("lost".to_owned())),
        &None
    ));
    assert!(!apply_replayable(&None, &Some(held)));
}

fn denied_http() -> (HttpItPort<Rec>, Rec) {
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    );
    (http(rec.clone()), rec)
}

#[test]
fn agents_and_snapshot_surfaces_carry_context() {
    let (port, rec) = denied_http();
    let err = run(port.list_agents()).expect_err("must be denied");
    assert_eq!(err, ItError::Denied("No access".to_owned()));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));

    let (port, rec) = denied_http();
    let err = run(port.get_access_snapshot()).expect_err("must be denied");
    assert_eq!(err, ItError::Denied("No access".to_owned()));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/people-access"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
}

#[test]
fn adapter_surfaces_carry_company_context() {
    let (port, rec) = denied_http();
    assert!(run(port.ai_overview()).is_err());
    let calls = rec.calls();
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));

    let (port, rec) = denied_http();
    assert!(run(port.get_usage("2026-12")).is_err());
    let calls = rec.calls();
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));

    let (port, rec) = denied_http();
    assert!(run(port.get_readiness()).is_err());
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/business-readiness"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), None);
}

#[test]
fn css_fallbacks_are_canonical_horizon_pulse_values() {
    let css = format!(
        "{}{}",
        include_str!("../src/it.css"),
        include_str!("../src/administration.css")
    );
    for want in [
        "var(--ui-ink-strong,#182534)",
        "var(--ui-muted,#586577)",
        "var(--ui-card,#fff)",
        "var(--ui-line,#dce2e9)",
        "var(--ui-line-strong,#b9c4d1)",
        "var(--ui-brand,#2f69f5)",
        "var(--ui-brand-strong,#2457d6)",
        "var(--ui-brand-soft,#eaf0ff)",
        "var(--ui-on-brand,#fff)",
        "var(--ui-red,#a43f39)",
        "var(--ui-green,#306746)",
        "var(--ui-control-height,44px)",
        "var(--ui-motion-fast,140ms)",
        "var(--ui-ease-standard,cubic-bezier(0.2,0,0,1))",
        "var(--ui-radius-md,9px)",
        "var(--ui-radius-lg,12px)",
    ] {
        assert!(css.contains(want), "{want}");
    }
    for legacy in [
        "#1d5fb8",
        "#17202b",
        "#62748a",
        "#d8e0ea",
        "#e6ecf2",
        "#b9cbdf",
        "#eef4fc",
        "#b3261e",
        "#137333",
        "var(--ui-ease-standard,ease)",
    ] {
        assert!(!css.contains(legacy), "{legacy}");
    }
    assert!(css.contains("@media (prefers-reduced-motion:reduce)"));
    assert!(css.contains(":focus-visible"));
}

#[derive(Clone)]
struct PostRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
    status: u16,
    body: String,
}

impl PostRec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            status,
            body: body.to_owned(),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for PostRec {
    fn get(
        &self,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
            String::new(),
        ));
        Err("get is not used by revoke".to_owned())
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "POST".to_owned(),
            url.to_owned(),
            headers.to_vec(),
            body.to_owned(),
        ));
        Ok(TransportResponse {
            status: self.status,
            body: self.body.clone(),
        })
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by revoke".to_owned())
    }
}

#[test]
fn http_it_port_revoke_executive_share_delegates() {
    use erpx_it_product_ui::executive::share_revoke_key;
    let rec = PostRec::new(200, r#"{"data":{"id":"share-9"},"context":{}}"#);
    let port = HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(ctx());
    let key = share_revoke_key("report-9", "share-9");
    let got = run(port.revoke_executive_share("report-9", "share-9", &key)).expect("revoke");
    assert_eq!(got, "share-9");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/executive/report-9/revoke"
    );
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("body");
    assert_eq!(body, serde_json::json!({ "shareId": "share-9" }));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
}

#[test]
fn http_it_port_revoke_executive_share_denied_is_denied() {
    use erpx_it_product_ui::executive::share_revoke_key;
    let rec = PostRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    );
    let port = HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec,
    )
    .with_context(ctx());
    let err = run(port.revoke_executive_share(
        "report-9",
        "share-9",
        &share_revoke_key("report-9", "share-9"),
    ))
    .expect_err("denied must fail");
    assert_eq!(err, ItError::Denied("No access".to_owned()));
}

fn agent_assign() -> erpx_it_product_ui::port::AgentAssign {
    erpx_it_product_ui::port::AgentAssign {
        id: "aga-1".to_owned(),
        agent_version_id: "av-1".to_owned(),
        version_number: 2,
        agent_name: "Support agent".to_owned(),
        pool_id: "pool-1".to_owned(),
        user_id: "u-1".to_owned(),
        scope_path: "/work".to_owned(),
        status: "active".to_owned(),
        effective_status: "active".to_owned(),
        version: 3,
        created_at: 100,
        updated_at: 200,
    }
}

fn agent_revoke_port(rec: PostRec) -> HttpItPort<PostRec> {
    HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec,
    )
    .with_context(ctx())
}

#[test]
fn http_revoke_agent_assignment_sends_assignment_revoke() {
    use erpx_it_product_ui::port::agent_revoke_key;
    let assign = agent_assign();
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"aga-1","status":"revoked","version":4},"context":{}}"#,
    );
    let port = agent_revoke_port(rec.clone());
    let key = agent_revoke_key(&assign, "No longer needed");
    run(port.revoke_agent_assignment(&assign, "No longer needed", &key)).expect("revoke");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
    let body: serde_json::Value = serde_json::from_str(&calls[0].3).expect("body");
    assert_eq!(
        body,
        serde_json::json!({
            "id": "aga-1",
            "entity": "assignment",
            "action": "revoke",
            "expectedVersion": 3,
            "reason": "No longer needed",
        })
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
}

#[test]
fn http_revoke_agent_assignment_receipt_mismatch_is_uncertain() {
    use erpx_it_product_ui::port::agent_revoke_key;
    let assign = agent_assign();
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"aga-1","status":"revoked","version":9},"context":{}}"#,
    );
    let port = agent_revoke_port(rec);
    let key = agent_revoke_key(&assign, "No longer needed");
    let err = run(port.revoke_agent_assignment(&assign, "No longer needed", &key))
        .expect_err("mismatched receipt must fail");
    assert!(matches!(err, ItError::Uncertain(_)));
}

#[test]
fn http_revoke_agent_assignment_transport_failure_is_uncertain() {
    use erpx_it_product_ui::port::agent_revoke_key;
    let assign = agent_assign();
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let key = agent_revoke_key(&assign, "No longer needed");
    let err = run(port.revoke_agent_assignment(&assign, "No longer needed", &key))
        .expect_err("transport failure must fail");
    assert!(matches!(err, ItError::Uncertain(_)));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_revoke_agent_assignment_denied_is_denied() {
    use erpx_it_product_ui::port::agent_revoke_key;
    let assign = agent_assign();
    let rec = PostRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"ai.manage required"}}"#,
    );
    let port = agent_revoke_port(rec);
    let key = agent_revoke_key(&assign, "No longer needed");
    let err = run(port.revoke_agent_assignment(&assign, "No longer needed", &key))
        .expect_err("denied must fail");
    assert_eq!(err, ItError::Denied("ai.manage required".to_owned()));
}

#[test]
fn http_revoke_agent_assignment_stale_version_is_conflict() {
    use erpx_it_product_ui::port::agent_revoke_key;
    let assign = agent_assign();
    let rec = PostRec::new(
        409,
        r#"{"error":{"code":"CONFLICT","message":"Record changed"}}"#,
    );
    let port = agent_revoke_port(rec);
    let key = agent_revoke_key(&assign, "No longer needed");
    let err = run(port.revoke_agent_assignment(&assign, "No longer needed", &key))
        .expect_err("stale version must fail");
    assert_eq!(err, ItError::Conflict("Record changed".to_owned()));
}

#[test]
fn http_revoke_agent_assignment_invalid_inputs_never_send() {
    use erpx_it_product_ui::port::agent_revoke_key;
    let assign = agent_assign();
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"aga-1","status":"revoked","version":4},"context":{}}"#,
    );
    let port = agent_revoke_port(rec.clone());
    let key = agent_revoke_key(&assign, "No longer needed");
    let short_reason =
        run(port.revoke_agent_assignment(&assign, "ab", &key)).expect_err("short reason");
    assert!(matches!(short_reason, ItError::Invalid(_)));
    let bad_key =
        run(port.revoke_agent_assignment(&assign, "No longer needed", "short"))
            .expect_err("bad key");
    assert!(matches!(bad_key, ItError::Invalid(_)));
    let mut stale = agent_assign();
    stale.version = 0;
    let bad_version = run(port.revoke_agent_assignment(
        &stale,
        "No longer needed",
        &agent_revoke_key(&stale, "No longer needed"),
    ))
    .expect_err("bad version");
    assert!(matches!(bad_version, ItError::Invalid(_)));
    let mut blank = agent_assign();
    blank.id = String::new();
    let blank_id = run(port.revoke_agent_assignment(
        &blank,
        "No longer needed",
        &agent_revoke_key(&blank, "No longer needed"),
    ))
    .expect_err("blank id");
    assert!(matches!(blank_id, ItError::Invalid(_)));
    assert!(rec.calls().is_empty());
}

#[test]
fn mock_agent_revoke_uses_default_unavailable_path() {
    let mock = Mock::sample();
    let assign = agent_assign();
    let err = run(mock.revoke_agent_assignment(&assign, "No longer needed", "valid-key-123"))
        .expect_err("default path must fail");
    assert_eq!(
        err,
        ItError::Invalid("agents are not available on this access path".to_owned())
    );
}

use erpx_it_product_ui::ai_admin::{
    AiConnectionInput, AiDiscoveryInput, AiSelectionInput, connection_input, discovery_input,
};
use erpx_it_product_ui::executive::{ReportFilters, ShareRequest, create_key, preview_key, share_key};
use erpx_it_product_ui::notifications::{PushPreferenceInput, save_body, save_key};
use erpx_it_product_ui::port::{access_preview_key, revoke_key};
use erpx_it_product_ui::readiness::{Feature, rollout_key};

fn wport(rec: PostRec) -> HttpItPort<PostRec> {
    HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec,
    )
    .with_context(ctx())
}

fn err_json(code: &str, message: &str) -> String {
    format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
}

fn ai_input() -> AiConnectionInput {
    connection_input(
        0,
        "Zen",
        "https://example.com/v1",
        "bearer",
        "typed-secret",
        false,
        "custom",
        "gpt-5",
        "",
    )
    .expect("ai input")
}

fn ai_discovery() -> AiDiscoveryInput {
    discovery_input(
        "http://127.0.0.1:11434/v1",
        "local",
        "none",
        "",
        None,
        false,
    )
    .expect("discovery input")
}

fn ai_selection() -> AiSelectionInput {
    AiSelectionInput {
        expected_version: 3,
        mode: "disabled".to_owned(),
        text_connection_id: None,
        image_mode: "disabled".to_owned(),
        image_connection_id: None,
        home_ai_name: None,
    }
}

fn push_input() -> PushPreferenceInput {
    PushPreferenceInput {
        work: true,
        mention: false,
        system: true,
        calendar: false,
        notice: true,
        quiet_start: Some(1320),
        quiet_end: Some(420),
    }
}

fn share_req() -> ShareRequest {
    ShareRequest {
        report_id: "report-1".to_owned(),
        recipient_id: "user-2".to_owned(),
        mode: "distribution".to_owned(),
        widget_ids: vec!["w1".to_owned()],
        assignment_id: None,
        filters: ReportFilters {
            from: "2026-01-01".to_owned(),
            to: "2026-12-31".to_owned(),
            currency: "THB".to_owned(),
        },
    }
}

fn pilot_feature() -> Feature {
    Feature {
        id: "pms".to_owned(),
        name: "PMS".to_owned(),
        state: "Pilot".to_owned(),
        delivery: "partial".to_owned(),
        rollout: "off".to_owned(),
        version: 2,
        setup_ready: true,
        setup_checked: true,
        production_accepted: false,
        business_accepted: false,
        permitted: true,
        environment: "development".to_owned(),
        reason: None,
        changed_at: None,
    }
}

#[test]
fn http_revoke_assignment_success_receipt() {
    let assign = sample_assignment();
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"as-1","status":"revoked","version":4},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let key = revoke_key(&assign, "Left the company");
    run(port.revoke_assignment(&assign, "Left the company", &key)).expect("revoke");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/assignments/as-1/revoke"
    );
    let body: serde_json::Value = serde_json::from_str(&calls[0].3).expect("body");
    assert_eq!(
        body,
        serde_json::json!({"expectedVersion": 3, "reason": "Left the company"})
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_revoke_assignment_validation_never_sends_and_server_400_is_invalid() {
    let assign = sample_assignment();
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"as-1","status":"revoked","version":4},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let key = revoke_key(&assign, "Left the company");
    assert!(matches!(
        run(port.revoke_assignment(&assign, "ab", &key)),
        Err(ItError::Invalid(_))
    ));
    assert!(matches!(
        run(port.revoke_assignment(&assign, "Left the company", "short")),
        Err(ItError::Invalid(_))
    ));
    let mut stale = sample_assignment();
    stale.version = 0;
    assert!(matches!(
        run(port.revoke_assignment(
            &stale,
            "Left the company",
            &revoke_key(&stale, "Left the company")
        )),
        Err(ItError::Invalid(_))
    ));
    let mut revoked = sample_assignment();
    revoked.revoked_at = Some(55);
    assert_eq!(
        run(port.revoke_assignment(
            &revoked,
            "Left the company",
            &revoke_key(&revoked, "Left the company")
        )),
        Err(ItError::Invalid(
            "assignment is already revoked; reload the assignment".to_owned()
        ))
    );
    let mut blank = sample_assignment();
    blank.id = String::new();
    assert!(matches!(
        run(port.revoke_assignment(
            &blank,
            "Left the company",
            &revoke_key(&blank, "Left the company")
        )),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(400, &err_json("VALIDATION", "reason is required"));
    let port = wport(rec);
    assert_eq!(
        run(port.revoke_assignment(&assign, "Left the company", &key)),
        Err(ItError::Invalid("reason is required".to_owned()))
    );
}

#[test]
fn http_revoke_assignment_forbidden_is_denied() {
    let assign = sample_assignment();
    let rec = PostRec::new(403, &err_json("FORBIDDEN", "No access"));
    let port = wport(rec.clone());
    let key = revoke_key(&assign, "Left the company");
    assert_eq!(
        run(port.revoke_assignment(&assign, "Left the company", &key)),
        Err(ItError::Denied("No access".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_revoke_assignment_result_unknown_is_uncertain() {
    let assign = sample_assignment();
    let key = revoke_key(&assign, "Left the company");
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert!(matches!(
        run(port.revoke_assignment(&assign, "Left the company", &key)),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"as-1","status":"revoked","version":9},"context":{}}"#,
    );
    let port = wport(rec);
    assert!(matches!(
        run(port.revoke_assignment(&assign, "Left the company", &key)),
        Err(ItError::Uncertain(_))
    ));
    let rec = PostRec::new(200, r#"{"context":{}}"#);
    let port = wport(rec);
    assert!(matches!(
        run(port.revoke_assignment(&assign, "Left the company", &key)),
        Err(ItError::Uncertain(_))
    ));
}

fn access_change() -> serde_json::Value {
    serde_json::json!({"operation": "account", "name": "Ada Person", "email": "ada@example.test", "reason": "New starter"})
}

#[test]
fn http_preview_access_change_success_receipt() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"token":"123e4567-e89b-42d3-a456-426614174000","summary":"ok","expiresAt":99},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let change = access_change();
    let preview = run(port.preview_access_change(&change)).expect("preview");
    assert_eq!(preview.token, "123e4567-e89b-42d3-a456-426614174000");
    assert_eq!(preview.summary, "ok");
    assert_eq!(preview.expires_at, 99);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/people-access/preview"
    );
    let body: serde_json::Value = serde_json::from_str(&calls[0].3).expect("body");
    assert_eq!(body, serde_json::json!({"change": change}));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(access_preview_key(&calls[0].3).as_str())
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_preview_access_change_validation_never_sends_and_server_400_is_invalid() {
    let rec = PostRec::new(200, "{}");
    let port = wport(rec.clone());
    let bad_op = serde_json::json!({"operation": "delete", "reason": "x"});
    assert_eq!(
        run(port.preview_access_change(&bad_op)),
        Err(ItError::Invalid("reviewed change is invalid".to_owned()))
    );
    let not_object = serde_json::json!("account");
    assert!(matches!(
        run(port.preview_access_change(&not_object)),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(400, &err_json("VALIDATION", "change is invalid"));
    let port = wport(rec);
    let change = access_change();
    assert_eq!(
        run(port.preview_access_change(&change)),
        Err(ItError::Invalid("change is invalid".to_owned()))
    );
}

#[test]
fn http_preview_access_change_forbidden_is_denied() {
    let rec = PostRec::new(403, &err_json("FORBIDDEN", "No access"));
    let port = wport(rec.clone());
    let change = access_change();
    assert_eq!(
        run(port.preview_access_change(&change)),
        Err(ItError::Denied("No access".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_preview_access_change_transport_unknown_and_bad_token_uncertain() {
    let change = access_change();
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert!(matches!(
        run(port.preview_access_change(&change)),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
    let rec = PostRec::new(
        200,
        r#"{"data":{"token":"short","summary":"ok","expiresAt":99},"context":{}}"#,
    );
    let port = wport(rec);
    assert_eq!(
        run(port.preview_access_change(&change)),
        Err(ItError::Uncertain(
            "preview receipt did not confirm the change; reload access setup before trying again"
                .to_owned()
        ))
    );
    let rec = PostRec::new(200, "not json");
    let port = wport(rec);
    assert!(matches!(
        run(port.preview_access_change(&change)),
        Err(ItError::Uncertain(_))
    ));
}

#[test]
fn http_apply_access_change_success_receipt() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"subj-1","subjectId":"subj-1","assignmentId":"as-9","change":{"operation":"grant","subjectId":"subj-1"}},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let token = "123e4567-e89b-42d3-a456-426614174000";
    let receipt = run(port.apply_access_change(token, "it-access-apply-key-1")).expect("apply");
    assert_eq!(receipt.id, "subj-1");
    assert_eq!(receipt.assignment_id.as_deref(), Some("as-9"));
    assert_eq!(receipt.invitation_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/people-access/apply"
    );
    let body: serde_json::Value = serde_json::from_str(&calls[0].3).expect("body");
    assert_eq!(body, serde_json::json!({"previewToken": token}));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("it-access-apply-key-1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_apply_access_change_validation_never_sends_and_server_400_is_invalid() {
    let rec = PostRec::new(200, "{}");
    let port = wport(rec.clone());
    let token = "123e4567-e89b-42d3-a456-426614174000";
    assert_eq!(
        run(port.apply_access_change("short", "it-access-apply-key-1")),
        Err(ItError::Invalid("preview token is invalid".to_owned()))
    );
    assert_eq!(
        run(port.apply_access_change(token, "short")),
        Err(ItError::Invalid("idempotency key is invalid".to_owned()))
    );
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(400, &err_json("VALIDATION", "token expired"));
    let port = wport(rec);
    assert_eq!(
        run(port.apply_access_change(token, "it-access-apply-key-1")),
        Err(ItError::Invalid("token expired".to_owned()))
    );
}

#[test]
fn http_apply_access_change_forbidden_is_denied() {
    let rec = PostRec::new(403, &err_json("FORBIDDEN", "No access"));
    let port = wport(rec.clone());
    let token = "123e4567-e89b-42d3-a456-426614174000";
    assert_eq!(
        run(port.apply_access_change(token, "it-access-apply-key-1")),
        Err(ItError::Denied("No access".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_apply_access_change_result_unknown_is_uncertain() {
    let token = "123e4567-e89b-42d3-a456-426614174000";
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert!(matches!(
        run(port.apply_access_change(token, "it-access-apply-key-1")),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
    let rec = PostRec::new(200, r#"{"data":{"id":""},"context":{}}"#);
    let port = wport(rec);
    assert!(matches!(
        run(port.apply_access_change(token, "it-access-apply-key-1")),
        Err(ItError::Uncertain(_))
    ));
    let rec = PostRec::new(200, r#"{"context":{}}"#);
    let port = wport(rec);
    assert!(matches!(
        run(port.apply_access_change(token, "it-access-apply-key-1")),
        Err(ItError::Uncertain(_))
    ));
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"chg-1","assignmentId":"as-9","invitationId":null},"context":{}}"#,
    );
    let port = wport(rec);
    assert!(matches!(
        run(port.apply_access_change(token, "it-access-apply-key-1")),
        Err(ItError::Uncertain(_))
    ));
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"subj-1","subjectId":"subj-1","change":{"operation":"grant","subjectId":"subj-1"}},"context":{}}"#,
    );
    let port = wport(rec);
    assert!(matches!(
        run(port.apply_access_change(token, "it-access-apply-key-1")),
        Err(ItError::Uncertain(_))
    ));
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"subj-1","subjectId":"other-1","assignmentId":"as-9","change":{"operation":"grant","subjectId":"subj-1"}},"context":{}}"#,
    );
    let port = wport(rec);
    assert!(matches!(
        run(port.apply_access_change(token, "it-access-apply-key-1")),
        Err(ItError::Uncertain(_))
    ));
}

#[test]
fn http_ai_discover_success_receipt() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"models":["gpt-5","gpt-5-mini"],"totalModels":9,"fetchedAt":"2026-01-01T00:00:00Z"},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let input = ai_discovery();
    let found = run(port.ai_discover(&input)).expect("discover");
    assert_eq!(found.models, vec!["gpt-5".to_owned(), "gpt-5-mini".to_owned()]);
    assert_eq!(found.total_models, 9);
    assert_eq!(found.fetched_at, "2026-01-01T00:00:00Z");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/ai-providers/discover"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
    assert!(!calls[0].3.contains("apiKey"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_ai_discover_server_validation_is_invalid() {
    let rec = PostRec::new(400, &err_json("VALIDATION", "discover failed"));
    let port = wport(rec);
    let input = ai_discovery();
    assert_eq!(
        run(port.ai_discover(&input)),
        Err(ItError::Invalid("discover failed".to_owned()))
    );
}

#[test]
fn http_ai_discover_forbidden_is_denied() {
    let rec = PostRec::new(403, &err_json("FORBIDDEN", "No access"));
    let port = wport(rec.clone());
    let input = ai_discovery();
    assert_eq!(
        run(port.ai_discover(&input)),
        Err(ItError::Denied("No access".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_ai_discover_transport_unknown_is_uncertain() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let input = ai_discovery();
    assert!(matches!(
        run(port.ai_discover(&input)),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_ai_save_success_receipts() {
    let rec = PostRec::new(201, r#"{"data":{"id":"ai-9","version":1},"context":{}}"#);
    let port = wport(rec.clone());
    let input = ai_input();
    let receipt = run(port.ai_save(None, &input, "ai-admin-save-key-1")).expect("save");
    assert_eq!(receipt.id, "ai-9");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/ai-providers"
    );
    assert!(calls[0].3.contains("typed-secret"));
    assert!(calls[0].3.contains("\"providerPreset\":\"custom\""));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("ai-admin-save-key-1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let rec = PostRec::new(200, r#"{"data":{"id":"ai-1","version":5},"context":{}}"#);
    let port = wport(rec.clone());
    let edit = connection_input(
        4,
        "Zen",
        "https://example.com/v1",
        "bearer",
        "",
        false,
        "custom",
        "gpt-5",
        "",
    )
    .expect("edit input");
    let receipt = run(port.ai_save(Some("ai-1"), &edit, "ai-admin-save-key-2")).expect("save edit");
    assert_eq!(receipt.id, "ai-1");
    assert_eq!(receipt.version, 5);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/ai-providers/ai-1"
    );
}

#[test]
fn http_ai_save_validation_never_sends_and_server_400_is_invalid() {
    let rec = PostRec::new(200, "{}");
    let port = wport(rec.clone());
    let input = ai_input();
    assert!(matches!(
        run(port.ai_save(None, &input, "short")),
        Err(ItError::Invalid(_))
    ));
    assert!(matches!(
        run(port.ai_save(Some(""), &input, "ai-admin-save-key-1")),
        Err(ItError::Invalid(_))
    ));
    let bad = AiConnectionInput {
        expected_version: 0,
        name: "x".to_owned(),
        base_url: "https://example.com/v1".to_owned(),
        auth_mode: "bearer".to_owned(),
        api_key: None,
        remove_key: false,
        provider_preset: "custom".to_owned(),
        text_model: "gpt-5".to_owned(),
        image_model: String::new(),
    };
    assert_eq!(
        run(port.ai_save(None, &bad, "ai-admin-save-key-1")),
        Err(ItError::Invalid("connection is invalid".to_owned()))
    );
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(400, &err_json("VALIDATION", "connection is invalid"));
    let port = wport(rec);
    assert_eq!(
        run(port.ai_save(None, &input, "ai-admin-save-key-1")),
        Err(ItError::Invalid("connection is invalid".to_owned()))
    );
}

#[test]
fn http_ai_save_forbidden_is_denied() {
    let rec = PostRec::new(403, &err_json("FORBIDDEN", "ai.manage required"));
    let port = wport(rec.clone());
    let input = ai_input();
    assert_eq!(
        run(port.ai_save(None, &input, "ai-admin-save-key-1")),
        Err(ItError::Denied("ai.manage required".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_ai_save_result_unknown_is_uncertain() {
    let input = ai_input();
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert!(matches!(
        run(port.ai_save(None, &input, "ai-admin-save-key-1")),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
    let rec = PostRec::new(200, r#"{"data":{"id":"wrong","version":9},"context":{}}"#);
    let port = wport(rec);
    assert!(matches!(
        run(port.ai_save(None, &input, "ai-admin-save-key-1")),
        Err(ItError::Uncertain(_))
    ));
    let rec = PostRec::new(200, r#"{"context":{}}"#);
    let port = wport(rec);
    assert!(matches!(
        run(port.ai_save(None, &input, "ai-admin-save-key-1")),
        Err(ItError::Uncertain(_))
    ));
}

#[test]
fn http_ai_test_success_receipt() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"ai-1","version":5,"textVerified":true,"imageVerified":false,"error":null},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let receipt = run(port.ai_test("ai-1", 4, "ai-admin-test-key-1")).expect("test");
    assert_eq!(receipt.id, "ai-1");
    assert_eq!(receipt.version, 5);
    assert!(receipt.text_verified);
    assert!(!receipt.image_verified);
    assert_eq!(receipt.error, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/ai-providers/ai-1/test"
    );
    let body: serde_json::Value = serde_json::from_str(&calls[0].3).expect("body");
    assert_eq!(body, serde_json::json!({"expectedVersion": 4}));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("ai-admin-test-key-1")
    );
}

#[test]
fn http_ai_test_validation_never_sends_and_server_400_is_invalid() {
    let rec = PostRec::new(200, "{}");
    let port = wport(rec.clone());
    assert!(matches!(
        run(port.ai_test("ai-1", 4, "short")),
        Err(ItError::Invalid(_))
    ));
    assert!(matches!(
        run(port.ai_test("ai-1", 0, "ai-admin-test-key-1")),
        Err(ItError::Invalid(_))
    ));
    assert!(matches!(
        run(port.ai_test("", 4, "ai-admin-test-key-1")),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(400, &err_json("VALIDATION", "connection is invalid"));
    let port = wport(rec);
    assert_eq!(
        run(port.ai_test("ai-1", 4, "ai-admin-test-key-1")),
        Err(ItError::Invalid("connection is invalid".to_owned()))
    );
}

#[test]
fn http_ai_test_forbidden_is_denied() {
    let rec = PostRec::new(403, &err_json("FORBIDDEN", "ai.manage required"));
    let port = wport(rec.clone());
    assert_eq!(
        run(port.ai_test("ai-1", 4, "ai-admin-test-key-1")),
        Err(ItError::Denied("ai.manage required".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_ai_test_result_unknown_is_uncertain() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert!(matches!(
        run(port.ai_test("ai-1", 4, "ai-admin-test-key-1")),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"ai-1","version":99,"textVerified":true},"context":{}}"#,
    );
    let port = wport(rec);
    assert!(matches!(
        run(port.ai_test("ai-1", 4, "ai-admin-test-key-1")),
        Err(ItError::Uncertain(_))
    ));
    let rec = PostRec::new(200, r#"{"data":{"id":"ai-1","version":5},"context":{}}"#);
    let port = wport(rec);
    assert!(matches!(
        run(port.ai_test("ai-1", 4, "ai-admin-test-key-1")),
        Err(ItError::Uncertain(_))
    ));
}

#[test]
fn http_ai_activate_success_receipt() {
    let rec = PostRec::new(200, r#"{"data":{"id":"ai-1","version":5},"context":{}}"#);
    let port = wport(rec.clone());
    let receipt = run(port.ai_activate("ai-1", 4, "ai-admin-activate-key-1")).expect("activate");
    assert_eq!(receipt.id, "ai-1");
    assert_eq!(receipt.version, 5);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/ai-providers/ai-1/activate"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("ai-admin-activate-key-1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_ai_activate_validation_never_sends_and_server_400_is_invalid() {
    let rec = PostRec::new(200, "{}");
    let port = wport(rec.clone());
    assert!(matches!(
        run(port.ai_activate("ai-1", 4, "short")),
        Err(ItError::Invalid(_))
    ));
    assert!(matches!(
        run(port.ai_activate("ai-1", 0, "ai-admin-activate-key-1")),
        Err(ItError::Invalid(_))
    ));
    assert!(matches!(
        run(port.ai_activate("", 4, "ai-admin-activate-key-1")),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(400, &err_json("VALIDATION", "connection is invalid"));
    let port = wport(rec);
    assert_eq!(
        run(port.ai_activate("ai-1", 4, "ai-admin-activate-key-1")),
        Err(ItError::Invalid("connection is invalid".to_owned()))
    );
}

#[test]
fn http_ai_activate_forbidden_is_denied() {
    let rec = PostRec::new(403, &err_json("FORBIDDEN", "ai.manage required"));
    let port = wport(rec.clone());
    assert_eq!(
        run(port.ai_activate("ai-1", 4, "ai-admin-activate-key-1")),
        Err(ItError::Denied("ai.manage required".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_ai_activate_result_unknown_is_uncertain() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert!(matches!(
        run(port.ai_activate("ai-1", 4, "ai-admin-activate-key-1")),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
    let rec = PostRec::new(200, r#"{"data":{"id":"ai-2","version":5},"context":{}}"#);
    let port = wport(rec);
    assert!(matches!(
        run(port.ai_activate("ai-1", 4, "ai-admin-activate-key-1")),
        Err(ItError::Uncertain(_))
    ));
}

#[test]
fn http_ai_set_disabled_success_receipts() {
    let rec = PostRec::new(200, r#"{"data":{"id":"ai-1","version":7},"context":{}}"#);
    let port = wport(rec.clone());
    let receipt =
        run(port.ai_set_disabled("ai-1", 6, true, false, "ai-admin-disable-key-1")).expect("disable");
    assert_eq!(receipt.id, "ai-1");
    assert_eq!(receipt.version, 7);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/ai-providers/ai-1/disable"
    );
    let body: serde_json::Value = serde_json::from_str(&calls[0].3).expect("body");
    assert_eq!(
        body,
        serde_json::json!({"expectedVersion": 6, "disableUses": true})
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("ai-admin-disable-key-1")
    );
    let rec = PostRec::new(200, r#"{"data":{"id":"ai-1","version":8},"context":{}}"#);
    let port = wport(rec.clone());
    let receipt =
        run(port.ai_set_disabled("ai-1", 7, false, true, "ai-admin-delete-key-1")).expect("delete");
    assert_eq!(receipt.version, 8);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/ai-providers/ai-1/delete"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("ai-admin-delete-key-1")
    );
}

#[test]
fn http_ai_set_disabled_validation_never_sends_and_server_400_is_invalid() {
    let rec = PostRec::new(200, "{}");
    let port = wport(rec.clone());
    assert!(matches!(
        run(port.ai_set_disabled("ai-1", 6, true, false, "short")),
        Err(ItError::Invalid(_))
    ));
    assert!(matches!(
        run(port.ai_set_disabled("ai-1", 0, true, false, "ai-admin-disable-key-1")),
        Err(ItError::Invalid(_))
    ));
    assert!(matches!(
        run(port.ai_set_disabled("", 6, true, false, "ai-admin-disable-key-1")),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(400, &err_json("VALIDATION", "connection is invalid"));
    let port = wport(rec);
    assert_eq!(
        run(port.ai_set_disabled("ai-1", 6, true, false, "ai-admin-disable-key-1")),
        Err(ItError::Invalid("connection is invalid".to_owned()))
    );
}

#[test]
fn http_ai_set_disabled_forbidden_is_denied() {
    let rec = PostRec::new(403, &err_json("FORBIDDEN", "ai.manage required"));
    let port = wport(rec.clone());
    assert_eq!(
        run(port.ai_set_disabled("ai-1", 6, true, false, "ai-admin-disable-key-1")),
        Err(ItError::Denied("ai.manage required".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_ai_set_disabled_result_unknown_is_uncertain() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert!(matches!(
        run(port.ai_set_disabled("ai-1", 6, true, false, "ai-admin-disable-key-1")),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
    let rec = PostRec::new(200, r#"{"data":{"id":"ai-1","version":99},"context":{}}"#);
    let port = wport(rec);
    assert!(matches!(
        run(port.ai_set_disabled("ai-1", 6, true, false, "ai-admin-disable-key-1")),
        Err(ItError::Uncertain(_))
    ));
    let rec = PostRec::new(200, r#"{"data":{"id":"ai-1","version":99},"context":{}}"#);
    let port = wport(rec);
    assert!(matches!(
        run(port.ai_set_disabled("ai-1", 6, false, true, "ai-admin-delete-key-1")),
        Err(ItError::Uncertain(_))
    ));
}

#[test]
fn http_ai_select_success_receipt() {
    let rec = PostRec::new(200, r#"{"data":{"version":4},"context":{}}"#);
    let port = wport(rec.clone());
    let input = ai_selection();
    assert_eq!(
        run(port.ai_select(&input, "ai-admin-select-key-1")).expect("select"),
        4
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/ai-providers/selection"
    );
    assert_eq!(calls[0].3, input.value().to_string());
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("ai-admin-select-key-1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_ai_select_validation_never_sends_and_server_400_is_invalid() {
    let rec = PostRec::new(200, "{}");
    let port = wport(rec.clone());
    let input = ai_selection();
    assert!(matches!(
        run(port.ai_select(&input, "short")),
        Err(ItError::Invalid(_))
    ));
    let mut bad_mode = ai_selection();
    bad_mode.mode = "bogus".to_owned();
    assert!(matches!(
        run(port.ai_select(&bad_mode, "ai-admin-select-key-1")),
        Err(ItError::Invalid(_))
    ));
    let mut bad_image = ai_selection();
    bad_image.image_mode = "bogus".to_owned();
    assert!(matches!(
        run(port.ai_select(&bad_image, "ai-admin-select-key-1")),
        Err(ItError::Invalid(_))
    ));
    let mut bad_version = ai_selection();
    bad_version.expected_version = -1;
    assert!(matches!(
        run(port.ai_select(&bad_version, "ai-admin-select-key-1")),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(400, &err_json("VALIDATION", "company defaults are invalid"));
    let port = wport(rec);
    assert_eq!(
        run(port.ai_select(&input, "ai-admin-select-key-1")),
        Err(ItError::Invalid("company defaults are invalid".to_owned()))
    );
}

#[test]
fn http_ai_select_forbidden_is_denied() {
    let rec = PostRec::new(403, &err_json("FORBIDDEN", "ai.manage required"));
    let port = wport(rec.clone());
    let input = ai_selection();
    assert_eq!(
        run(port.ai_select(&input, "ai-admin-select-key-1")),
        Err(ItError::Denied("ai.manage required".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_ai_select_result_unknown_is_uncertain() {
    let input = ai_selection();
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert!(matches!(
        run(port.ai_select(&input, "ai-admin-select-key-1")),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
    let rec = PostRec::new(200, r#"{"data":{"version":99},"context":{}}"#);
    let port = wport(rec);
    assert!(matches!(
        run(port.ai_select(&input, "ai-admin-select-key-1")),
        Err(ItError::Uncertain(_))
    ));
}

#[test]
fn http_save_notification_preferences_success_receipt() {
    let rec = PostRec::new(200, r#"{"data":{"saved":true},"context":{}}"#);
    let port = wport(rec.clone());
    let input = push_input();
    let key = save_key(&input);
    run(port.save_notification_preferences(&input, &key)).expect("save");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/push"
    );
    assert_eq!(calls[0].3, save_body(&input));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_save_notification_preferences_validation_never_sends_and_server_400_is_invalid() {
    let rec = PostRec::new(200, "{}");
    let port = wport(rec.clone());
    let mut bad = push_input();
    bad.quiet_end = None;
    assert_eq!(
        run(port.save_notification_preferences(&bad, &save_key(&bad))),
        Err(ItError::Invalid(
            "choose valid quiet hours, or clear them".to_owned()
        ))
    );
    let input = push_input();
    assert_eq!(
        run(port.save_notification_preferences(&input, "short")),
        Err(ItError::Invalid("idempotency key is invalid".to_owned()))
    );
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(400, &err_json("VALIDATION", "preferences are invalid"));
    let port = wport(rec);
    assert_eq!(
        run(port.save_notification_preferences(&input, &save_key(&input))),
        Err(ItError::Invalid("preferences are invalid".to_owned()))
    );
}

#[test]
fn http_save_notification_preferences_forbidden_is_denied() {
    let rec = PostRec::new(403, &err_json("FORBIDDEN", "No access"));
    let port = wport(rec.clone());
    let input = push_input();
    assert_eq!(
        run(port.save_notification_preferences(&input, &save_key(&input))),
        Err(ItError::Denied("No access".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_save_notification_preferences_result_unknown_is_uncertain() {
    let input = push_input();
    let key = save_key(&input);
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert!(matches!(
        run(port.save_notification_preferences(&input, &key)),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
    let rec = PostRec::new(200, r#"{"data":{"saved":false},"context":{}}"#);
    let port = wport(rec);
    assert!(matches!(
        run(port.save_notification_preferences(&input, &key)),
        Err(ItError::Uncertain(_))
    ));
    let rec = PostRec::new(200, r#"{"context":{}}"#);
    let port = wport(rec);
    assert!(matches!(
        run(port.save_notification_preferences(&input, &key)),
        Err(ItError::Uncertain(_))
    ));
}

fn origins_of(headers: &[(String, String)]) -> Vec<&str> {
    headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("origin"))
        .map(|(_, value)| value.as_str())
        .collect()
}

#[test]
fn http_save_notification_preferences_sends_only_configured_origin() {
    let input = push_input();
    let key = save_key(&input);
    let build = |rec: PostRec| {
        HttpItPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                (
                    "Origin".to_owned(),
                    "https://stale.example.test".to_owned(),
                ),
                (
                    "x-erpx-context-company".to_owned(),
                    "stale".to_owned(),
                ),
            ],
            rec,
        )
        .with_context(ctx())
        .with_origin("https://acme.example.test")
    };
    let rec = PostRec::new(200, r#"{"data":{"saved":true},"context":{}}"#);
    let port = build(rec.clone());
    run(port.save_notification_preferences(&input, &key)).expect("save");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/push"
    );
    assert_eq!(calls[0].3, save_body(&input));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(origins_of(&calls[0].2), vec!["https://acme.example.test"]);

    let rec = PostRec::new(403, &err_json("FORBIDDEN", "No access"));
    let port = build(rec.clone());
    assert_eq!(
        run(port.save_notification_preferences(&input, &key)),
        Err(ItError::Denied("No access".to_owned()))
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(origins_of(&calls[0].2), vec!["https://acme.example.test"]);

    let rec = Rec::down("connection refused");
    let port = HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![(
            "Origin".to_owned(),
            "https://stale.example.test".to_owned(),
        )],
        rec.clone(),
    )
    .with_context(ctx())
    .with_origin("https://acme.example.test");
    assert!(matches!(
        run(port.save_notification_preferences(&input, &key)),
        Err(ItError::Uncertain(_))
    ));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(origins_of(&calls[0].2), vec!["https://acme.example.test"]);
}

#[test]
fn http_create_executive_report_success_receipt() {
    let key = create_key("Sales report");
    let body =
        serde_json::json!({"data": {"id": format!("report-{key}")}, "context": {}}).to_string();
    let rec = PostRec::new(200, &body);
    let port = wport(rec.clone());
    let got = run(port.create_executive_report("Sales report", &key)).expect("create");
    assert_eq!(got, format!("report-{key}"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/executive"
    );
    let sent: serde_json::Value = serde_json::from_str(&calls[0].3).expect("body");
    assert_eq!(sent, serde_json::json!({"title": "Sales report"}));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_create_executive_report_validation_never_sends_and_server_400_is_invalid() {
    let rec = PostRec::new(200, "{}");
    let port = wport(rec.clone());
    assert!(matches!(
        run(port.create_executive_report("", &create_key(""))),
        Err(ItError::Invalid(_))
    ));
    assert!(matches!(
        run(port.create_executive_report("Sales report", "short")),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(400, &err_json("VALIDATION", "title is invalid"));
    let port = wport(rec);
    assert_eq!(
        run(port.create_executive_report("Sales report", &create_key("Sales report"))),
        Err(ItError::Invalid("title is invalid".to_owned()))
    );
}

#[test]
fn http_create_executive_report_forbidden_is_denied() {
    let rec = PostRec::new(403, &err_json("FORBIDDEN", "No access"));
    let port = wport(rec.clone());
    assert_eq!(
        run(port.create_executive_report("Sales report", &create_key("Sales report"))),
        Err(ItError::Denied("No access".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_create_executive_report_transport_unknown_and_mismatch_unavailable() {
    let key = create_key("Sales report");
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert!(matches!(
        run(port.create_executive_report("Sales report", &key)),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
    let rec = PostRec::new(200, r#"{"data":{"id":"report-other"},"context":{}}"#);
    let port = wport(rec);
    assert_eq!(
        run(port.create_executive_report("Sales report", &key)),
        Err(ItError::Unavailable(
            "invalid executive report response".to_owned()
        ))
    );
}

#[test]
fn http_preview_executive_share_success_receipt() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"mode":"distribution","recipientContext":null,"widgets":[{"id":"w1","title":"Sales","metric":"revenue","data":{"metric":"revenue","total":"100","unit":"THB","status":"ok"}}],"updatedAt":99},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let req = share_req();
    let preview = run(port.preview_executive_share(&req)).expect("preview");
    assert_eq!(preview.mode, "distribution");
    assert_eq!(preview.recipient_context, None);
    assert_eq!(preview.updated_at, 99);
    assert_eq!(preview.widgets.len(), 1);
    assert_eq!(preview.widgets[0].id, "w1");
    assert_eq!(preview.widgets[0].total, "100");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/executive/report-1/preview"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(preview_key(&req).as_str())
    );
    let sent: serde_json::Value = serde_json::from_str(&calls[0].3).expect("body");
    assert_eq!(
        sent,
        serde_json::json!({
            "recipientId": "user-2",
            "mode": "distribution",
            "widgetIds": ["w1"],
            "filters": {"from": "2026-01-01", "to": "2026-12-31", "currency": "THB"},
            "assignmentId": null
        })
    );
}

#[test]
fn http_preview_executive_share_validation_never_sends_and_server_400_is_invalid() {
    let rec = PostRec::new(200, "{}");
    let port = wport(rec.clone());
    let mut empty = share_req();
    empty.widget_ids = Vec::new();
    assert!(matches!(
        run(port.preview_executive_share(&empty)),
        Err(ItError::Invalid(_))
    ));
    let mut bad_mode = share_req();
    bad_mode.mode = "bogus".to_owned();
    assert!(matches!(
        run(port.preview_executive_share(&bad_mode)),
        Err(ItError::Invalid(_))
    ));
    let mut dup = share_req();
    dup.widget_ids = vec!["w1".to_owned(), "w1".to_owned()];
    assert!(matches!(
        run(port.preview_executive_share(&dup)),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(400, &err_json("VALIDATION", "share request is invalid"));
    let port = wport(rec);
    let req = share_req();
    assert_eq!(
        run(port.preview_executive_share(&req)),
        Err(ItError::Invalid("share request is invalid".to_owned()))
    );
}

#[test]
fn http_preview_executive_share_forbidden_is_denied() {
    let rec = PostRec::new(403, &err_json("FORBIDDEN", "No access"));
    let port = wport(rec.clone());
    let req = share_req();
    assert_eq!(
        run(port.preview_executive_share(&req)),
        Err(ItError::Denied("No access".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_preview_executive_share_transport_unknown_and_mismatch_unavailable() {
    let req = share_req();
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert!(matches!(
        run(port.preview_executive_share(&req)),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
    let rec = PostRec::new(
        200,
        r#"{"data":{"mode":"recipient","recipientContext":null,"widgets":[],"updatedAt":99},"context":{}}"#,
    );
    let port = wport(rec);
    assert_eq!(
        run(port.preview_executive_share(&req)),
        Err(ItError::Unavailable(
            "invalid executive report response".to_owned()
        ))
    );
}

#[test]
fn http_share_executive_report_success_receipt() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"share-report-1-user-2"},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let req = share_req();
    let key = share_key(&req);
    let got = run(port.share_executive_report(&req, &key)).expect("share");
    assert_eq!(got, "share-report-1-user-2");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/executive/report-1/share"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let sent: serde_json::Value = serde_json::from_str(&calls[0].3).expect("body");
    assert_eq!(
        sent,
        serde_json::json!({
            "recipientId": "user-2",
            "mode": "distribution",
            "widgetIds": ["w1"],
            "filters": {"from": "2026-01-01", "to": "2026-12-31", "currency": "THB"},
            "role": "viewer",
            "expiresAt": null
        })
    );
}

#[test]
fn http_share_executive_report_validation_never_sends_and_server_400_is_invalid() {
    let rec = PostRec::new(200, "{}");
    let port = wport(rec.clone());
    let mut empty = share_req();
    empty.widget_ids = Vec::new();
    assert!(matches!(
        run(port.share_executive_report(&empty, &share_key(&empty))),
        Err(ItError::Invalid(_))
    ));
    let req = share_req();
    assert!(matches!(
        run(port.share_executive_report(&req, "short")),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(400, &err_json("VALIDATION", "share request is invalid"));
    let port = wport(rec);
    assert_eq!(
        run(port.share_executive_report(&req, &share_key(&req))),
        Err(ItError::Invalid("share request is invalid".to_owned()))
    );
}

#[test]
fn http_share_executive_report_forbidden_is_denied() {
    let rec = PostRec::new(403, &err_json("FORBIDDEN", "No access"));
    let port = wport(rec.clone());
    let req = share_req();
    assert_eq!(
        run(port.share_executive_report(&req, &share_key(&req))),
        Err(ItError::Denied("No access".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_share_executive_report_transport_unknown_and_mismatch_unavailable() {
    let req = share_req();
    let key = share_key(&req);
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert!(matches!(
        run(port.share_executive_report(&req, &key)),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
    let rec = PostRec::new(200, r#"{"data":{"id":"share-other"},"context":{}}"#);
    let port = wport(rec);
    assert_eq!(
        run(port.share_executive_report(&req, &key)),
        Err(ItError::Unavailable(
            "invalid executive report response".to_owned()
        ))
    );
}

#[test]
fn http_it_port_revoke_executive_share_validation_never_sends_and_server_400_is_invalid() {
    use erpx_it_product_ui::executive::share_revoke_key;
    let rec = PostRec::new(200, "{}");
    let port = wport(rec.clone());
    let key = share_revoke_key("report-9", "share-9");
    assert!(matches!(
        run(port.revoke_executive_share("", "share-9", &key)),
        Err(ItError::Invalid(_))
    ));
    assert!(matches!(
        run(port.revoke_executive_share("report-9", "bad id", &key)),
        Err(ItError::Invalid(_))
    ));
    assert!(matches!(
        run(port.revoke_executive_share("report-9", "share-9", "short")),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(400, &err_json("VALIDATION", "share revoke is invalid"));
    let port = wport(rec);
    assert_eq!(
        run(port.revoke_executive_share("report-9", "share-9", &key)),
        Err(ItError::Invalid("share revoke is invalid".to_owned()))
    );
}

#[test]
fn http_it_port_revoke_executive_share_transport_unknown_and_mismatch_unavailable() {
    use erpx_it_product_ui::executive::share_revoke_key;
    let key = share_revoke_key("report-9", "share-9");
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert!(matches!(
        run(port.revoke_executive_share("report-9", "share-9", &key)),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
    let rec = PostRec::new(200, r#"{"data":{"id":"share-2"},"context":{}}"#);
    let port = wport(rec);
    assert_eq!(
        run(port.revoke_executive_share("report-9", "share-9", &key)),
        Err(ItError::Unavailable(
            "invalid executive report response".to_owned()
        ))
    );
}

#[test]
fn http_revoke_agent_assignment_server_validation_is_invalid() {
    use erpx_it_product_ui::port::agent_revoke_key;
    let assign = agent_assign();
    let rec = PostRec::new(400, &err_json("VALIDATION", "reason is required"));
    let port = agent_revoke_port(rec);
    let key = agent_revoke_key(&assign, "No longer needed");
    assert_eq!(
        run(port.revoke_agent_assignment(&assign, "No longer needed", &key)),
        Err(ItError::Invalid("reason is required".to_owned()))
    );
}

#[test]
fn http_set_pilot_rollout_success_receipt() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"pms","state":"pilot","version":3},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let feature = pilot_feature();
    let key = rollout_key(&feature, "pilot", "  Hotel pilot starts  ");
    assert_eq!(key, rollout_key(&feature, "pilot", "Hotel pilot starts"));
    let receipt =
        run(port.set_pilot_rollout(&feature, "pilot", "  Hotel pilot starts  ", &key))
            .expect("rollout");
    assert_eq!(receipt.id, "pms");
    assert_eq!(receipt.state, "pilot");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/feature-catalogue"
    );
    let sent: serde_json::Value = serde_json::from_str(&calls[0].3).expect("body");
    assert_eq!(
        sent,
        serde_json::json!({
            "moduleId": "pms",
            "state": "pilot",
            "expectedVersion": 2,
            "reason": "Hotel pilot starts"
        })
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_set_pilot_rollout_validation_never_sends_and_server_400_is_invalid() {
    let rec = PostRec::new(200, "{}");
    let port = wport(rec.clone());
    let feature = pilot_feature();
    let key = rollout_key(&feature, "pilot", "Hotel pilot starts");
    assert!(matches!(
        run(port.set_pilot_rollout(&feature, "pilot", "ab", &key)),
        Err(ItError::Invalid(_))
    ));
    assert!(matches!(
        run(port.set_pilot_rollout(&feature, "on", "Hotel pilot starts", &key)),
        Err(ItError::Invalid(_))
    ));
    assert!(matches!(
        run(port.set_pilot_rollout(&feature, "pilot", "Hotel pilot starts", "short")),
        Err(ItError::Invalid(_))
    ));
    let mut other = pilot_feature();
    other.id = "agent".to_owned();
    assert!(matches!(
        run(port.set_pilot_rollout(&other, "pilot", "Hotel pilot starts", "k-12345678")),
        Err(ItError::Invalid(_))
    ));
    let mut denied = pilot_feature();
    denied.permitted = false;
    assert!(matches!(
        run(port.set_pilot_rollout(&denied, "pilot", "Hotel pilot starts", "k-12345678")),
        Err(ItError::Invalid(_))
    ));
    let mut stale = pilot_feature();
    stale.version = -1;
    assert!(matches!(
        run(port.set_pilot_rollout(&stale, "pilot", "Hotel pilot starts", "k-12345678")),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(400, &err_json("VALIDATION", "rollout state is invalid"));
    let port = wport(rec);
    assert_eq!(
        run(port.set_pilot_rollout(&feature, "pilot", "Hotel pilot starts", &key)),
        Err(ItError::Invalid("rollout state is invalid".to_owned()))
    );
}

#[test]
fn http_set_pilot_rollout_forbidden_is_denied() {
    let rec = PostRec::new(403, &err_json("FORBIDDEN", "No access"));
    let port = wport(rec.clone());
    let feature = pilot_feature();
    let key = rollout_key(&feature, "pilot", "Hotel pilot starts");
    assert_eq!(
        run(port.set_pilot_rollout(&feature, "pilot", "Hotel pilot starts", &key)),
        Err(ItError::Denied("No access".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_set_pilot_rollout_result_unknown_is_uncertain() {
    let feature = pilot_feature();
    let key = rollout_key(&feature, "pilot", "Hotel pilot starts");
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert!(matches!(
        run(port.set_pilot_rollout(&feature, "pilot", "Hotel pilot starts", &key)),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"pms","state":"off","version":3},"context":{}}"#,
    );
    let port = wport(rec);
    assert!(matches!(
        run(port.set_pilot_rollout(&feature, "pilot", "Hotel pilot starts", &key)),
        Err(ItError::Uncertain(_))
    ));
    let rec = PostRec::new(200, r#"{"context":{}}"#);
    let port = wport(rec);
    assert!(matches!(
        run(port.set_pilot_rollout(&feature, "pilot", "Hotel pilot starts", &key)),
        Err(ItError::Uncertain(_))
    ));
}

const DIRECTORY_BODY: &str = r#"{"data":{"cases":[{"id":"case-1","name":"Ada","kind":"offboarding","effectiveAt":2000,"accountIds":["acct-1"]}],"connections":[{"id":"conn-1","name":"Main AD","provider":"active_directory","version":4,"writeEnabled":true,"testedVersion":4,"inventory":{"objects":[{"id":"o-1","dn":"CN=Ops","version":"v1"},{"id":"o-2","dn":"CN=Dev","version":"v1"}],"providerVersion":"p1","observedAt":5,"complete":true},"mappings":[{"id":"m-1"}]}],"jobs":[{"id":"job-1","connection_id":"conn-1","status":"completed","version":2,"definition":{},"last_error":null,"result":null,"review_id":null,"created_at":1000,"approval_mode":null,"steps":[]}],"canApply":true,"canManage":false,"canReview":true},"context":{}}"#;

#[test]
fn http_list_directory_parse_populated() {
    let rec = Rec::new(200, DIRECTORY_BODY);
    let port = http(rec.clone());
    let data = run(port.list_directory()).expect("directory");
    assert_eq!(data.connections.len(), 1);
    let connection = &data.connections[0];
    assert_eq!(connection.id, "conn-1");
    assert_eq!(connection.name, "Main AD");
    assert_eq!(connection.provider, "active_directory");
    assert_eq!(connection.version, 4);
    assert!(connection.write_enabled);
    assert_eq!(connection.tested_version, Some(4));
    assert_eq!(connection.inventory_objects, Some(2));
    assert_eq!(connection.mappings, 1);
    assert_eq!(data.jobs.len(), 1);
    assert_eq!(data.jobs[0].status, "completed");
    assert_eq!(data.jobs[0].connection_id, "conn-1");
    assert_eq!(data.cases.len(), 1);
    assert_eq!(data.cases[0].name, "Ada");
    assert_eq!(data.cases[0].account_ids, vec!["acct-1".to_owned()]);
    assert!(data.can_apply);
    assert!(!data.can_manage);
    assert!(data.can_review);
    assert!(!data.is_empty());
    let rows = dir_connection_rows(&data);
    assert_eq!(rows[0].title, "Main AD");
    assert_eq!(rows[0].sub, "active_directory · version 4");
    assert_eq!(rows[0].tag, "2 objects");
    assert_eq!(dir_job_rows(&data)[0].title, "completed");
    assert_eq!(dir_case_rows(&data)[0].tag, "1 accounts");
    let result = Ok(data);
    let probes = Probes {
        directory: Some(&result),
        ..Default::default()
    };
    assert_eq!(suite_grant(Section::Directory, probes), Grant::Granted);
    assert!(suite_open(probes).contains(&Section::Directory));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/directory-operations"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
}

#[test]
fn http_list_directory_empty_has_no_rows() {
    let rec = Rec::new(
        200,
        r#"{"data":{"cases":[],"connections":[],"jobs":[],"canApply":false,"canManage":false,"canReview":false},"context":{}}"#,
    );
    let port = http(rec);
    let data = run(port.list_directory()).expect("directory");
    assert!(data.is_empty());
    assert!(dir_connection_rows(&data).is_empty());
    assert!(dir_job_rows(&data).is_empty());
    assert!(dir_case_rows(&data).is_empty());
    assert!(!data.can_apply && !data.can_manage && !data.can_review);
    let result = Ok(data);
    let probes = Probes {
        directory: Some(&result),
        ..Default::default()
    };
    assert_eq!(suite_grant(Section::Directory, probes), Grant::Granted);
}

#[test]
fn http_list_directory_auth_split() {
    for (status, want) in [
        (401u16, ItError::Unauthorized),
        (403, ItError::Denied("No access".to_owned())),
    ] {
        let rec = Rec::new(status, r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#);
        let port = http(rec.clone());
        let result = run(port.list_directory());
        assert_eq!(result, Err(want));
        let probes = Probes {
            directory: Some(&result),
            ..Default::default()
        };
        assert_eq!(suite_grant(Section::Directory, probes), Grant::Denied);
        assert!(!suite_open(probes).contains(&Section::Directory));
        assert_eq!(rec.calls().len(), 1);
    }
}

#[test]
fn http_list_directory_malformed_fails_closed() {
    let bodies = [
        r#"{"data":{"cases":[],"jobs":[],"canApply":true,"canManage":true,"canReview":true},"context":{}}"#,
        r#"{"data":{"cases":[],"connections":[{"name":"No id","provider":"active_directory","version":1,"writeEnabled":false,"testedVersion":null,"inventory":null,"mappings":[]}],"jobs":[],"canApply":true,"canManage":true,"canReview":true},"context":{}}"#,
        r#"{"data":{"cases":[],"connections":[{"id":"c-1","name":"A","provider":"active_directory","version":1,"writeEnabled":false,"testedVersion":null,"inventory":{"objects":[{"id":"o-1","dn":"CN=A","version":"1"},{"id":"o-1","dn":"CN=B","version":"1"}]},"mappings":[]},{"id":"c-1","name":"B","provider":"active_directory","version":1,"writeEnabled":false,"testedVersion":null,"inventory":null,"mappings":[]}],"jobs":[],"canApply":true,"canManage":true,"canReview":true},"context":{}}"#,
        r#"{"data":{"cases":[],"connections":[{"id":"c-1","name":"A","provider":"active_directory","version":1,"writeEnabled":false,"testedVersion":null,"inventory":{"objects":[{"id":"o-1","dn":"CN=A","version":"1"},{"id":"o-1","dn":"CN=B","version":"1"}]},"mappings":[]}],"jobs":[],"canApply":true,"canManage":true,"canReview":true},"context":{}}"#,
        r#"{"data":{"cases":[],"connections":[],"jobs":[{"id":"j-1","connection_id":"c-1","version":1,"created_at":5}],"canApply":true,"canManage":true,"canReview":true},"context":{}}"#,
        r#"{"data":{"cases":[],"connections":[],"jobs":[],"canManage":true,"canReview":true},"context":{}}"#,
        r#"{"data":[],"context":{}}"#,
    ];
    for body in bodies {
        let rec = Rec::new(200, body);
        let port = http(rec);
        assert_eq!(
            run(port.list_directory()),
            Err(ItError::Unavailable("invalid directory data".to_owned()))
        );
    }
}

#[test]
fn http_list_directory_transport_failure_is_unavailable() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert_eq!(
        run(port.list_directory()),
        Err(ItError::Unavailable("connection refused".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_list_directory_empty_slug_stays_local() {
    let rec = Rec::new(200, DIRECTORY_BODY);
    let port = HttpItPort::new(
        "http://127.0.0.1:4100",
        "",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    assert!(matches!(
        run(port.list_directory()),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn mock_directory_populated_then_denied() {
    let mut mock = Mock::sample();
    mock.directory = Some(Ok(sample_directory()));
    let data = run(mock.list_directory()).expect("directory");
    assert_eq!(dir_connection_rows(&data).len(), 1);
    assert_eq!(dir_job_rows(&data).len(), 1);
    assert_eq!(dir_case_rows(&data)[0].title, "Ada");
    mock.directory = Some(Err(ItError::Unauthorized));
    assert_eq!(run(mock.list_directory()), Err(ItError::Unauthorized));
    let result = Err(ItError::Unauthorized);
    let probes = Probes {
        directory: Some(&result),
        ..Default::default()
    };
    assert_eq!(suite_grant(Section::Directory, probes), Grant::Denied);
    assert!(!suite_open(probes).contains(&Section::Directory));
}

fn sample_retry_job() -> DirJob {
    DirJob {
        id: "job-9".to_owned(),
        connection_id: "conn-1".to_owned(),
        status: "retry".to_owned(),
        version: 3,
        created_at: 1000,
        last_error: None,
        review_id: None,
        approval_mode: Some("direct".to_owned()),
    }
}

fn sample_connection() -> DirConnection {
    DirConnection {
        id: "conn-1".to_owned(),
        name: "Main AD".to_owned(),
        provider: "active_directory".to_owned(),
        version: 4,
        write_enabled: true,
        tested_version: Some(4),
        inventory_objects: Some(2),
        inventory_provider_version: Some("p1".to_owned()),
        inventory_observed_at: Some(5),
        mappings: 1,
    }
}

#[test]
fn http_directory_retry_success_receipt_and_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"job-9","status":"queued"},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let job = sample_retry_job();
    let key = dir_retry_key(&job);
    let receipt = run(port.retry_job(&job, &key)).expect("retry receipt");
    assert_eq!(receipt.id, "job-9");
    assert_eq!(receipt.status, "queued");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/directory-operations/retry"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let sent: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("retry body is json");
    assert_eq!(sent["id"], "job-9");
    assert_eq!(sent["expectedVersion"], 3);
}

#[test]
fn http_directory_review_apply_success_receipt_and_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"job-9","status":"queued"},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let job = sample_retry_job();
    let key = dir_review_key(&job, "approve");
    let receipt =
        run(port.apply_directory_review(&job, "approve", &key)).expect("review receipt");
    assert_eq!(receipt.id, "job-9");
    assert_eq!(receipt.status, "queued");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/directory-operations/reviews/apply"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let sent: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("review body is json");
    assert_eq!(sent["operationId"], "job-9");
    assert_eq!(sent["decision"], "approve");
    assert_eq!(sent["expectedVersion"], 3);
}

#[test]
fn http_directory_cancel_success_receipt_and_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"job-9","status":"cancelled"},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let job = sample_retry_job();
    let key = dir_cancel_key(&job);
    let receipt = run(port.cancel_job(&job, &key)).expect("cancel receipt");
    assert_eq!(receipt.id, "job-9");
    assert_eq!(receipt.status, "cancelled");
    assert_ne!(key, dir_retry_key(&job));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/directory-operations/cancel"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let sent: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("cancel body is json");
    assert_eq!(sent["id"], "job-9");
    assert_eq!(sent["expectedVersion"], 3);
}

#[test]
fn http_directory_refresh_success_receipt_and_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"count":42,"providerVersion":"p-9"},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let connection = sample_connection();
    let key = dir_refresh_key(&connection);
    let done = run(port.refresh_connection(&connection, &key)).expect("refresh receipt");
    assert_eq!(done.count, 42);
    assert_eq!(done.provider_version, "p-9");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/directory-operations/refresh"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let sent: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("refresh body is json");
    assert_eq!(sent["connectionId"], "conn-1");
    assert_eq!(sent["expectedVersion"], 4);
}

#[test]
fn http_directory_retry_replay_reuses_same_key_and_body() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"job-9","status":"queued"},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let job = sample_retry_job();
    let first_key = dir_retry_key(&job);
    assert_eq!(first_key, dir_retry_key(&job));
    let first = run(port.retry_job(&job, &first_key)).expect("first retry");
    let second = run(port.retry_job(&job, &first_key)).expect("replayed retry");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(calls[0].3, calls[1].3);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
}

#[test]
fn http_directory_retry_after_denied_reuses_key_and_keeps_selection() {
    let job = sample_retry_job();
    let mut data = DirectoryData {
        jobs: vec![job.clone()],
        ..sample_directory()
    };
    let key = dir_retry_key(&job);
    assert!(dir_can_retry(&data, &job));
    assert_eq!(dir_job_rows(&data)[0].id, "job-9");
    let denied_rec = PostRec::new(403, &err_json("FORBIDDEN", "No access"));
    let denied_port = wport(denied_rec.clone());
    assert_eq!(
        run(denied_port.retry_job(&job, &key)),
        Err(ItError::Denied("No access".to_owned()))
    );
    let denied_calls = denied_rec.calls();
    assert_eq!(denied_calls.len(), 1);
    data.can_apply = false;
    assert!(!dir_can_retry(&data, &job));
    assert_eq!(dir_job_rows(&data)[0].id, "job-9");
    data.can_apply = true;
    assert!(dir_can_retry(&data, &job));
    assert_eq!(dir_retry_key(&job), key);
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"job-9","status":"queued"},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let receipt = run(port.retry_job(&job, &key)).expect("retry after denied");
    assert_eq!(receipt.status, "queued");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, denied_calls[0].1);
    assert_eq!(calls[0].3, denied_calls[0].3);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&denied_calls[0].2, "idempotency-key")
    );
}

#[test]
fn http_directory_writes_validation_stays_local() {
    let job = sample_retry_job();
    let zero_version = DirJob {
        version: 0,
        ..sample_retry_job()
    };
    let blank_id = DirJob {
        id: String::new(),
        ..sample_retry_job()
    };
    let spaced_id = DirJob {
        id: "job 9".to_owned(),
        ..sample_retry_job()
    };
    let connection = sample_connection();
    let zero_connection = DirConnection {
        version: 0,
        ..sample_connection()
    };
    for (make_job, key) in [
        (&job, "bad key!"),
        (&zero_version, "erpx-v1-validkey0001"),
        (&blank_id, "erpx-v1-validkey0001"),
        (&spaced_id, "erpx-v1-validkey0001"),
    ] {
        let rec = PostRec::new(
            200,
            r#"{"data":{"id":"job-9","status":"queued"},"context":{}}"#,
        );
        let port = wport(rec.clone());
        assert!(matches!(
            run(port.retry_job(make_job, key)),
            Err(ItError::Invalid(_))
        ));
        assert!(matches!(
            run(port.cancel_job(make_job, key)),
            Err(ItError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }
    let rec = PostRec::new(
        200,
        r#"{"data":{"count":1,"providerVersion":"p"},"context":{}}"#,
    );
    let port = wport(rec.clone());
    assert!(matches!(
        run(port.refresh_connection(&zero_connection, "erpx-v1-validkey0001")),
        Err(ItError::Invalid(_))
    ));
    assert!(matches!(
        run(port.refresh_connection(&connection, "x")),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"job-9","status":"queued"},"context":{}}"#,
    );
    let port = HttpItPort::new(
        "http://127.0.0.1:4100",
        "",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    assert!(matches!(
        run(port.retry_job(&job, &dir_retry_key(&job))),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_directory_writes_denied_and_conflict() {
    let job = sample_retry_job();
    let key = dir_retry_key(&job);
    for (status, want) in [
        (401u16, ItError::Unauthorized),
        (403, ItError::Denied("No access".to_owned())),
    ] {
        let rec = PostRec::new(status, &err_json("FORBIDDEN", "No access"));
        let port = wport(rec);
        assert_eq!(run(port.retry_job(&job, &key)), Err(want));
    }
    let rec = PostRec::new(409, &err_json("CONNECTION_CHANGED", "The connection changed."));
    let port = wport(rec);
    assert_eq!(
        run(port.retry_job(&job, &key)),
        Err(ItError::Conflict("The connection changed.".to_owned()))
    );
    let rec = PostRec::new(404, &err_json("NOT_FOUND", "Not found."));
    let port = wport(rec);
    let connection = sample_connection();
    assert_eq!(
        run(port.refresh_connection(&connection, &dir_refresh_key(&connection))),
        Err(ItError::NotFound)
    );
}

#[test]
fn http_directory_write_receipt_mismatch_is_uncertain() {
    let job = sample_retry_job();
    let key = dir_retry_key(&job);
    for body in [
        r#"{"data":{"id":"other","status":"queued"},"context":{}}"#,
        r#"{"data":{"id":"job-9","status":"cancelled"},"context":{}}"#,
        r#"{"data":{"id":"job-9"},"context":{}}"#,
        r#"{"data":{"status":"queued"},"context":{}}"#,
        r#"{"context":{}}"#,
    ] {
        let rec = PostRec::new(200, body);
        let port = wport(rec);
        assert!(
            matches!(run(port.retry_job(&job, &key)), Err(ItError::Uncertain(_))),
            "body {body} must fail closed"
        );
    }
    let connection = sample_connection();
    let refresh_key = dir_refresh_key(&connection);
    for body in [
        r#"{"data":{"providerVersion":"p"},"context":{}}"#,
        r#"{"data":{"count":1},"context":{}}"#,
        r#"{"data":{"count":-1,"providerVersion":"p"},"context":{}}"#,
        r#"{"data":{"count":1,"providerVersion":""},"context":{}}"#,
    ] {
        let rec = PostRec::new(200, body);
        let port = wport(rec);
        assert!(
            matches!(
                run(port.refresh_connection(&connection, &refresh_key)),
                Err(ItError::Uncertain(_))
            ),
            "body {body} must fail closed"
        );
    }
}

#[test]
fn http_directory_write_transport_failure_is_uncertain() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"job-9","status":"queued"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let job = sample_retry_job();
    assert!(matches!(
        run(port.retry_job(&job, &dir_retry_key(&job))),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
    assert!(rec.calls()[0].0.starts_with("POST {"));
}

#[test]
fn directory_write_gates_follow_permissions_and_status() {
    let mut data = sample_directory();
    let mut job = sample_retry_job();
    assert!(dir_can_retry(&data, &job));
    assert!(!dir_can_refresh(&data, &sample_connection()));
    data.can_manage = true;
    assert!(dir_can_refresh(&data, &sample_connection()));
    data.can_apply = false;
    assert!(!dir_can_retry(&data, &job));
    data.can_apply = true;
    job.status = "completed".to_owned();
    assert!(!dir_can_retry(&data, &job));
    assert!(!dir_can_cancel(&data, &job));
    job.status = "queued".to_owned();
    assert!(dir_can_cancel(&data, &job));
    job.status = "pending_review".to_owned();
    assert!(dir_can_cancel(&data, &job));
    job.status = "blocked".to_owned();
    job.last_error = Some("OTHER".to_owned());
    job.approval_mode = Some("direct".to_owned());
    assert!(!dir_can_retry(&data, &job));
    assert!(dir_can_cancel(&data, &job));
    job.last_error = Some("FRESH_MFA_REQUIRED".to_owned());
    assert!(dir_can_retry(&data, &job));
    job.approval_mode = Some("reviewed".to_owned());
    assert!(!dir_can_retry(&data, &job));
    job.approval_mode = None;
    assert!(!dir_can_retry(&data, &job));
    job.version = 0;
    job.status = "retry".to_owned();
    job.approval_mode = Some("direct".to_owned());
    assert!(!dir_can_retry(&data, &job));
    assert!(!dir_can_cancel(&data, &job));
    data.can_manage = false;
    assert!(!dir_can_refresh(&data, &sample_connection()));
    data.can_manage = true;
    let stale_connection = DirConnection {
        version: 0,
        ..sample_connection()
    };
    assert!(!dir_can_refresh(&data, &stale_connection));
}

#[test]
fn mock_directory_write_round_trip() {
    let mut mock = Mock::sample();
    let job = sample_retry_job();
    assert!(matches!(
        run(mock.retry_job(&job, &dir_retry_key(&job))),
        Err(ItError::Invalid(_))
    ));
    mock.dir_retry = Some(Ok(DirReceipt {
        id: "job-9".to_owned(),
        status: "queued".to_owned(),
    }));
    mock.dir_cancel = Some(Ok(DirReceipt {
        id: "job-9".to_owned(),
        status: "cancelled".to_owned(),
    }));
    mock.dir_refresh = Some(Ok(DirRefresh {
        count: 7,
        provider_version: "p-7".to_owned(),
    }));
    assert_eq!(
        run(mock.retry_job(&job, &dir_retry_key(&job))).expect("mock retry"),
        DirReceipt {
            id: "job-9".to_owned(),
            status: "queued".to_owned(),
        }
    );
    assert_eq!(
        run(mock.cancel_job(&job, &dir_cancel_key(&job))).expect("mock cancel"),
        DirReceipt {
            id: "job-9".to_owned(),
            status: "cancelled".to_owned(),
        }
    );
    let connection = sample_connection();
    assert_eq!(
        run(mock.refresh_connection(&connection, &dir_refresh_key(&connection)))
            .expect("mock refresh"),
        DirRefresh {
            count: 7,
            provider_version: "p-7".to_owned(),
        }
    );
    mock.dir_retry = Some(Err(ItError::Unauthorized));
    assert_eq!(
        run(mock.retry_job(&job, &dir_retry_key(&job))),
        Err(ItError::Unauthorized)
    );
}

const RESOURCES_BODY: &str = r#"{"data":{"applications":[{"id":"app-1","company_id":"co1","person_id":"p-1","engagement_id":"e-1","position_id":"pos-1","package_id":"pkg-standard","package_revision":3,"definition":{},"source_kind":"position","scope":{},"case_id":"case-1","operation_id":"op-1","authorizing_assignment_id":"asg-1","valid_from":1700000000000,"valid_until":1800000000000,"ended_at":null,"created_at":1700000000000,"active":true},{"id":"app-2","company_id":"co1","person_id":"p-2","engagement_id":"e-2","position_id":null,"package_id":"pkg-legacy","package_revision":1,"definition":{},"source_kind":"supplemental","scope":{},"case_id":null,"operation_id":"op-2","authorizing_assignment_id":"asg-1","valid_from":1690000000000,"valid_until":null,"ended_at":1710000000000,"created_at":1690000000000,"active":false}],"operations":[{"id":"op-1","status":"retry","version":2,"last_error":"PROVISIONING_RETRY_REQUIRED","steps":[{"kind":"grant"},{"kind":"directory"}],"created_at":1700000001000,"reviewsPending":1},{"id":"op-2","status":"completed","version":5,"last_error":null,"steps":[],"created_at":1690000001000,"reviewsPending":0}]},"context":{}}"#;

#[test]
fn http_list_resources_parse_populated() {
    let rec = Rec::new(200, RESOURCES_BODY);
    let port = http(rec.clone());
    let data = run(port.list_resources()).expect("resources");
    assert_eq!(data.packages.len(), 2);
    let package = &data.packages[0];
    assert_eq!(package.id, "app-1");
    assert_eq!(package.person_id, "p-1");
    assert_eq!(package.package_id, "pkg-standard");
    assert_eq!(package.package_revision, 3);
    assert_eq!(package.source_kind, "position");
    assert!(package.active);
    assert_eq!(package.valid_until, Some(1800000000000));
    assert_eq!(package.ended_at, None);
    assert_eq!(data.packages[1].active, false);
    assert_eq!(data.packages[1].ended_at, Some(1710000000000));
    assert_eq!(data.operations.len(), 2);
    assert_eq!(data.operations[0].status, "retry");
    assert_eq!(data.operations[0].steps, 2);
    assert_eq!(data.operations[0].reviews_pending, 1);
    assert_eq!(data.active_count(), 1);
    assert!(!data.is_empty());
    let rows = res_package_rows(&data);
    assert_eq!(rows[0].title, "pkg-standard");
    assert_eq!(rows[0].sub, "p-1 · position · revision 3");
    assert_eq!(rows[0].tag, "Active");
    assert_eq!(rows[1].tag, "Ended");
    assert_eq!(res_operation_rows(&data)[0].title, "retry");
    assert_eq!(res_operation_rows(&data)[0].sub, "version 2 · 2 steps");
    let result = Ok(data);
    let probes = Probes {
        resources: Some(&result),
        ..Default::default()
    };
    assert_eq!(suite_grant(Section::Resources, probes), Grant::Granted);
    assert!(suite_open(probes).contains(&Section::Resources));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/technology"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
}

#[test]
fn http_list_resources_empty_has_no_rows() {
    let rec = Rec::new(
        200,
        r#"{"data":{"applications":[],"operations":[]},"context":{}}"#,
    );
    let port = http(rec);
    let data = run(port.list_resources()).expect("resources");
    assert!(data.is_empty());
    assert_eq!(data.active_count(), 0);
    assert!(res_package_rows(&data).is_empty());
    assert!(res_operation_rows(&data).is_empty());
    let result = Ok(data);
    let probes = Probes {
        resources: Some(&result),
        ..Default::default()
    };
    assert_eq!(suite_grant(Section::Resources, probes), Grant::Granted);
}

#[test]
fn http_list_resources_auth_split() {
    for (status, want) in [
        (401u16, ItError::Unauthorized),
        (403, ItError::Denied("No access".to_owned())),
    ] {
        let rec = Rec::new(status, r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#);
        let port = http(rec.clone());
        let result = run(port.list_resources());
        assert_eq!(result, Err(want));
        let probes = Probes {
            resources: Some(&result),
            ..Default::default()
        };
        assert_eq!(suite_grant(Section::Resources, probes), Grant::Denied);
        assert!(!suite_open(probes).contains(&Section::Resources));
        assert_eq!(rec.calls().len(), 1);
    }
}

#[test]
fn http_list_resources_malformed_fails_closed() {
    let bodies = [
        r#"{"data":{"applications":[]},"context":{}}"#,
        r#"{"data":{"operations":[]},"context":{}}"#,
        r#"{"data":{"applications":[{"id":"app-1","person_id":"p-1","package_id":"pkg-1","package_revision":1,"source_kind":"position","created_at":1}],"operations":[]},"context":{}}"#,
        r#"{"data":{"applications":[{"person_id":"p-1","package_id":"pkg-1","package_revision":1,"source_kind":"position","active":true,"created_at":1}],"operations":[]},"context":{}}"#,
        r#"{"data":{"applications":[{"id":"app-1","person_id":"p-1","package_id":"pkg-1","package_revision":0,"source_kind":"position","active":true,"created_at":1}],"operations":[]},"context":{}}"#,
        r#"{"data":{"applications":[{"id":"app-1","person_id":"p-1","package_id":"pkg-1","package_revision":1,"source_kind":"position","active":true,"created_at":1},{"id":"app-1","person_id":"p-2","package_id":"pkg-2","package_revision":1,"source_kind":"position","active":true,"created_at":2}],"operations":[]},"context":{}}"#,
        r#"{"data":{"applications":[],"operations":[{"id":"op-1","status":"retry","version":2,"last_error":null,"steps":{},"created_at":1,"reviewsPending":0}]},"context":{}}"#,
        r#"{"data":{"applications":[],"operations":[{"id":"op-1","status":"retry","version":2,"last_error":null,"steps":[],"created_at":1,"reviewsPending":-1}]},"context":{}}"#,
        r#"{"data":{"applications":[],"operations":[{"id":"op-1","status":"retry","version":2,"last_error":null,"steps":[],"created_at":1,"reviewsPending":0},{"id":"op-1","status":"completed","version":1,"last_error":null,"steps":[],"created_at":2,"reviewsPending":0}]},"context":{}}"#,
        r#"{"data":[],"context":{}}"#,
    ];
    for body in bodies {
        let rec = Rec::new(200, body);
        let port = http(rec);
        assert_eq!(
            run(port.list_resources()),
            Err(ItError::Unavailable("invalid resources data".to_owned()))
        );
    }
}

#[test]
fn http_list_resources_transport_failure_is_unavailable() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert_eq!(
        run(port.list_resources()),
        Err(ItError::Unavailable("connection refused".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_list_resources_empty_slug_stays_local() {
    let rec = Rec::new(200, RESOURCES_BODY);
    let port = HttpItPort::new(
        "http://127.0.0.1:4100",
        "",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    assert!(matches!(
        run(port.list_resources()),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn mock_resources_populated_then_denied() {
    let mut mock = Mock::sample();
    mock.resources = Some(Ok(sample_resources()));
    let data = run(mock.list_resources()).expect("resources");
    assert_eq!(res_package_rows(&data).len(), 1);
    assert_eq!(res_operation_rows(&data).len(), 1);
    assert_eq!(res_package_rows(&data)[0].title, "pkg-standard");
    mock.resources = Some(Err(ItError::Unauthorized));
    assert_eq!(run(mock.list_resources()), Err(ItError::Unauthorized));
    let result = Err(ItError::Unauthorized);
    let probes = Probes {
        resources: Some(&result),
        ..Default::default()
    };
    assert_eq!(suite_grant(Section::Resources, probes), Grant::Denied);
    assert!(!suite_open(probes).contains(&Section::Resources));
}

fn sample_retry_operation() -> ResOperation {
    ResOperation {
        id: "op-9".to_owned(),
        status: "retry".to_owned(),
        version: 3,
        last_error: Some("PROVISIONING_RETRY_REQUIRED".to_owned()),
        steps: 1,
        reviews_pending: 0,
        created_at: 1700000001000,
    }
}

#[test]
fn http_resources_retry_success_receipt_and_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"op-9","status":"queued"},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let operation = sample_retry_operation();
    let key = res_retry_key(&operation);
    let receipt = run(port.retry_operation(&operation, &key)).expect("retry receipt");
    assert_eq!(receipt.id, "op-9");
    assert_eq!(receipt.status, "queued");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/technology/provisioning/retry"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let sent: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("retry body is json");
    assert_eq!(sent["id"], "op-9");
    assert_eq!(sent["expectedVersion"], 3);
}

#[test]
fn http_resources_retry_replay_reuses_same_key_and_body() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"op-9","status":"queued"},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let operation = sample_retry_operation();
    let first_key = res_retry_key(&operation);
    assert_eq!(first_key, res_retry_key(&operation));
    let first = run(port.retry_operation(&operation, &first_key)).expect("first retry");
    let second = run(port.retry_operation(&operation, &first_key)).expect("replayed retry");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(calls[0].3, calls[1].3);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
}

#[test]
fn http_resources_retry_validation_stays_local() {
    let operation = sample_retry_operation();
    let zero_version = ResOperation {
        version: 0,
        ..sample_retry_operation()
    };
    let blank_id = ResOperation {
        id: String::new(),
        ..sample_retry_operation()
    };
    let spaced_id = ResOperation {
        id: "op 9".to_owned(),
        ..sample_retry_operation()
    };
    for (make_operation, key) in [
        (&operation, "bad key!"),
        (&zero_version, "erpx-v1-validkey0001"),
        (&blank_id, "erpx-v1-validkey0001"),
        (&spaced_id, "erpx-v1-validkey0001"),
    ] {
        let rec = PostRec::new(
            200,
            r#"{"data":{"id":"op-9","status":"queued"},"context":{}}"#,
        );
        let port = wport(rec.clone());
        assert!(matches!(
            run(port.retry_operation(make_operation, key)),
            Err(ItError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"op-9","status":"queued"},"context":{}}"#,
    );
    let port = HttpItPort::new(
        "http://127.0.0.1:4100",
        "",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    assert!(matches!(
        run(port.retry_operation(&operation, &res_retry_key(&operation))),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_resources_retry_denied_and_conflict() {
    let operation = sample_retry_operation();
    let key = res_retry_key(&operation);
    for (status, want) in [
        (401u16, ItError::Unauthorized),
        (403, ItError::Denied("No access".to_owned())),
    ] {
        let rec = PostRec::new(status, &err_json("FORBIDDEN", "No access"));
        let port = wport(rec);
        assert_eq!(
            run(port.retry_operation(&operation, &key)),
            Err(want)
        );
    }
    let rec = PostRec::new(409, &err_json("PROVISIONING_CHANGED", "The operation changed."));
    let port = wport(rec);
    assert_eq!(
        run(port.retry_operation(&operation, &key)),
        Err(ItError::Conflict("The operation changed.".to_owned()))
    );
    let rec = PostRec::new(404, &err_json("NOT_FOUND", "Not found."));
    let port = wport(rec);
    assert_eq!(
        run(port.retry_operation(&operation, &key)),
        Err(ItError::NotFound)
    );
}

#[test]
fn http_resources_write_receipt_mismatch_is_uncertain() {
    let operation = sample_retry_operation();
    let key = res_retry_key(&operation);
    for body in [
        r#"{"data":{"id":"other","status":"queued"},"context":{}}"#,
        r#"{"data":{"id":"op-9","status":"completed"},"context":{}}"#,
        r#"{"data":{"id":"op-9"},"context":{}}"#,
        r#"{"data":{"status":"queued"},"context":{}}"#,
        r#"{"context":{}}"#,
    ] {
        let rec = PostRec::new(200, body);
        let port = wport(rec);
        assert!(
            matches!(run(port.retry_operation(&operation, &key)), Err(ItError::Uncertain(_))),
            "body {body} must fail closed"
        );
    }
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"op-9","status":"queued"},"context":{}}"#,
    );
    let port = http(rec.clone());
    assert!(matches!(
        run(port.retry_operation(&operation, &key)),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
    assert!(rec.calls()[0].0.starts_with("POST {"));
}

#[test]
fn resources_retry_gate_follows_server_resumable_shape() {
    let mut operation = sample_retry_operation();
    assert!(res_can_retry(&operation));
    operation.last_error = Some("FRESH_MFA_REQUIRED".to_owned());
    assert!(res_can_retry(&operation));
    operation.status = "blocked".to_owned();
    assert!(res_can_retry(&operation));
    operation.status = "completed".to_owned();
    assert!(!res_can_retry(&operation));
    operation.status = "retry".to_owned();
    operation.last_error = Some("OTHER".to_owned());
    assert!(!res_can_retry(&operation));
    operation.last_error = None;
    assert!(!res_can_retry(&operation));
    operation.last_error = Some("PROVISIONING_RETRY_REQUIRED".to_owned());
    operation.version = 0;
    assert!(!res_can_retry(&operation));
}

#[test]
fn mock_resources_retry_round_trip() {
    let mut mock = Mock::sample();
    let operation = sample_retry_operation();
    assert!(matches!(
        run(mock.retry_operation(&operation, &res_retry_key(&operation))),
        Err(ItError::Invalid(_))
    ));
    mock.res_retry = Some(Ok(ResReceipt {
        id: "op-9".to_owned(),
        status: "queued".to_owned(),
    }));
    assert_eq!(
        run(mock.retry_operation(&operation, &res_retry_key(&operation))).expect("mock retry"),
        ResReceipt {
            id: "op-9".to_owned(),
            status: "queued".to_owned(),
        }
    );
    mock.res_retry = Some(Err(ItError::Unauthorized));
    assert_eq!(
        run(mock.retry_operation(&operation, &res_retry_key(&operation))),
        Err(ItError::Unauthorized)
    );
}

fn sample_settings() -> SettingsData {
    SettingsData {
        mappings: vec![SetMapping {
            id: "map-1".to_owned(),
            connection_id: "conn-1".to_owned(),
            group_id: "g-ops".to_owned(),
            role_id: "role-admin".to_owned(),
            scope_kind: "branch".to_owned(),
            scope_node_id: Some("br-1".to_owned()),
            valid_until: 1800000000000,
            version: 2,
            status: "active".to_owned(),
        }],
        groups: vec![
            SetGroup {
                connection_id: "conn-1".to_owned(),
                external_id: "g-ops".to_owned(),
                name: "Ops".to_owned(),
                preview: false,
            },
            SetGroup {
                connection_id: "conn-1".to_owned(),
                external_id: "g-dev".to_owned(),
                name: "Devs".to_owned(),
                preview: true,
            },
        ],
        roles: vec![
            SetRole {
                id: "role-admin".to_owned(),
                name: "Admin".to_owned(),
                revision: Some(7),
            },
            SetRole {
                id: "role-viewer".to_owned(),
                name: "Viewer".to_owned(),
                revision: None,
            },
        ],
        nodes: vec![SetNode {
            id: "br-1".to_owned(),
            name: "Main branch".to_owned(),
            kind: "branch".to_owned(),
            branch_id: Some("br-1".to_owned()),
        }],
        can_manage: true,
    }
}

fn sample_proposal() -> MappingProposal {
    new_mapping_proposal(
        &sample_settings(),
        "conn-1",
        "g-dev",
        "role-admin",
        "branch",
        Some("br-1"),
        1800000000000,
        "Map the Devs group to the admin role",
    )
    .expect("proposal builds")
}

const SETTINGS_BODY: &str = r#"{"data":{"companyId":"co-1","mappings":[{"id":"map-1","company_id":"co-1","connection_id":"conn-1","group_id":"g-ops","role_id":"role-admin","scope_kind":"branch","scope_node_id":"br-1","valid_until":1800000000000,"parent_id":"rev-0","version":2,"status":"active"}],"groups":[{"connection_id":"conn-1","external_id":"g-ops","name":"Ops"},{"connection_id":"conn-1","external_id":"g-dev","name":"Devs","observed_at":5,"preview":true}],"roles":[{"id":"role-admin","name":"Admin","revision":7,"permissions":[]},{"id":"role-viewer","name":"Viewer","permissions_json":"[]"}],"nodes":[{"id":"br-1","display_name":"Main branch","kind":"branch","branch_id":"br-1"}],"permissions":["iam.read","iam.manage"],"platform":false},"context":{}}"#;

#[test]
fn http_list_settings_parse_populated() {
    let rec = Rec::new(200, SETTINGS_BODY);
    let port = http(rec.clone());
    let data = run(port.list_settings()).expect("settings");
    assert_eq!(data.mappings.len(), 1);
    assert_eq!(data.mappings[0].group_id, "g-ops");
    assert_eq!(data.mappings[0].scope_node_id.as_deref(), Some("br-1"));
    assert_eq!(data.active_count(), 1);
    assert_eq!(data.groups.len(), 2);
    assert!(!data.groups[0].preview);
    assert!(data.groups[1].preview);
    assert_eq!(data.roles[0].revision, Some(7));
    assert_eq!(data.roles[1].revision, None);
    assert_eq!(data.nodes[0].name, "Main branch");
    assert!(data.can_manage);
    assert!(!data.is_empty());
    let rows = set_mapping_rows(&data);
    assert_eq!(rows[0].title, "role-admin");
    assert_eq!(rows[0].sub, "g-ops · branch · version 2");
    assert_eq!(rows[0].tag, "active");
    assert_eq!(set_group_rows(&data)[1].tag, "Preview group");
    assert_eq!(set_role_rows(&data)[0].tag, "Revision 7");
    assert_eq!(set_role_rows(&data)[1].tag, "No revision");
    let result = Ok(data);
    let probes = Probes {
        settings: Some(&result),
        ..Default::default()
    };
    assert_eq!(suite_grant(Section::Settings, probes), Grant::Granted);
    assert!(suite_open(probes).contains(&Section::Settings));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/overview"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
}

#[test]
fn http_list_settings_empty_has_no_rows() {
    let rec = Rec::new(
        200,
        r#"{"data":{"companyId":"co-1","mappings":[],"groups":[],"roles":[],"nodes":[],"permissions":["iam.read"]},"context":{}}"#,
    );
    let port = http(rec);
    let data = run(port.list_settings()).expect("settings");
    assert!(data.is_empty());
    assert!(set_mapping_rows(&data).is_empty());
    assert!(set_group_rows(&data).is_empty());
    assert!(set_role_rows(&data).is_empty());
    assert!(!data.can_manage);
    let result = Ok(data);
    let probes = Probes {
        settings: Some(&result),
        ..Default::default()
    };
    assert_eq!(suite_grant(Section::Settings, probes), Grant::Granted);
}

#[test]
fn http_list_settings_auth_split() {
    for (status, want) in [
        (401u16, ItError::Unauthorized),
        (403, ItError::Denied("No access".to_owned())),
    ] {
        let rec = Rec::new(status, r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#);
        let port = http(rec.clone());
        let result = run(port.list_settings());
        assert_eq!(result, Err(want));
        let probes = Probes {
            settings: Some(&result),
            ..Default::default()
        };
        assert_eq!(suite_grant(Section::Settings, probes), Grant::Denied);
        assert!(!suite_open(probes).contains(&Section::Settings));
        assert_eq!(rec.calls().len(), 1);
    }
}

#[test]
fn http_list_settings_malformed_fails_closed() {
    let bodies = [
        r#"{"data":{"companyId":"co-1","groups":[],"roles":[],"nodes":[],"permissions":[]},"context":{}}"#,
        r#"{"data":{"mappings":[],"groups":[],"roles":[],"nodes":[],"permissions":[]},"context":{}}"#,
        r#"{"data":{"companyId":"co-1","mappings":[],"groups":[],"roles":[],"nodes":[]},"context":{}}"#,
        r#"{"data":{"companyId":"co-1","mappings":[{"connection_id":"conn-1","group_id":"g-ops","role_id":"role-admin","scope_kind":"branch","scope_node_id":null,"valid_until":5,"version":1,"status":"active"}],"groups":[],"roles":[],"nodes":[],"permissions":[]},"context":{}}"#,
        r#"{"data":{"companyId":"co-1","mappings":[],"groups":[{"connection_id":"conn-1","external_id":"g-ops","name":"Ops"},{"connection_id":"conn-1","external_id":"g-ops","name":"Ops again"}],"roles":[],"nodes":[],"permissions":[]},"context":{}}"#,
        r#"{"data":{"companyId":"co-1","mappings":[],"groups":[],"roles":[{"id":"role-admin","name":"Admin","revision":0}],"nodes":[],"permissions":[]},"context":{}}"#,
        r#"{"data":{"companyId":"co-1","mappings":[],"groups":[],"roles":[{"id":"role-admin","name":"Admin","revision":7},{"id":"role-admin","name":"Admin again","revision":8}],"nodes":[],"permissions":[]},"context":{}}"#,
        r#"{"data":{"companyId":"co-1","mappings":[],"groups":[],"roles":[],"nodes":[{"id":"br-1","kind":"branch","branch_id":null}],"permissions":[]},"context":{}}"#,
        r#"{"data":{"companyId":"co-1","mappings":[],"groups":[],"roles":[],"nodes":[],"permissions":["iam.read",7]},"context":{}}"#,
        r#"{"data":[],"context":{}}"#,
    ];
    for body in bodies {
        let rec = Rec::new(200, body);
        let port = http(rec);
        assert_eq!(
            run(port.list_settings()),
            Err(ItError::Unavailable("invalid access settings data".to_owned()))
        );
    }
}

#[test]
fn http_list_settings_transport_failure_is_unavailable() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert_eq!(
        run(port.list_settings()),
        Err(ItError::Unavailable("connection refused".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_list_settings_empty_slug_stays_local() {
    let rec = Rec::new(200, SETTINGS_BODY);
    let port = HttpItPort::new(
        "http://127.0.0.1:4100",
        "",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    assert!(matches!(
        run(port.list_settings()),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn mock_settings_populated_then_denied() {
    let mut mock = Mock::sample();
    mock.settings = Some(Ok(sample_settings()));
    let data = run(mock.list_settings()).expect("settings");
    assert_eq!(set_mapping_rows(&data).len(), 1);
    assert_eq!(set_group_rows(&data).len(), 2);
    assert_eq!(set_role_rows(&data)[0].title, "Admin");
    mock.settings = Some(Err(ItError::Unauthorized));
    assert_eq!(run(mock.list_settings()), Err(ItError::Unauthorized));
    let result = Err(ItError::Unauthorized);
    let probes = Probes {
        settings: Some(&result),
        ..Default::default()
    };
    assert_eq!(suite_grant(Section::Settings, probes), Grant::Denied);
    assert!(!suite_open(probes).contains(&Section::Settings));
}

#[test]
fn http_settings_propose_success_receipt_and_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"rev-9","status":"pending","message":"Submitted for independent review."},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let proposal = sample_proposal();
    assert_eq!(proposal.expected_role_revision, 7);
    let key = set_mapping_key(&proposal);
    let receipt = run(port.propose_mapping(&proposal, &key)).expect("proposal receipt");
    assert_eq!(receipt.id, "rev-9");
    assert_eq!(receipt.status, "pending");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/mappings"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let sent: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("proposal body is json");
    assert_eq!(
        sent,
        serde_json::json!({
            "connectionId": "conn-1",
            "groupId": "g-dev",
            "roleId": "role-admin",
            "scopeKind": "branch",
            "scopeNodeId": "br-1",
            "validUntil": 1800000000000i64,
            "reason": "Map the Devs group to the admin role",
            "expectedRoleRevision": 7,
        })
    );
}

#[test]
fn http_settings_propose_replay_reuses_same_key_and_body() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"rev-9","status":"pending"},"context":{}}"#,
    );
    let port = wport(rec.clone());
    let proposal = sample_proposal();
    let first_key = set_mapping_key(&proposal);
    assert_eq!(first_key, set_mapping_key(&proposal));
    let first = run(port.propose_mapping(&proposal, &first_key)).expect("first proposal");
    let second = run(port.propose_mapping(&proposal, &first_key)).expect("replayed proposal");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(calls[0].3, calls[1].3);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
}

#[test]
fn http_settings_propose_validation_stays_local() {
    let good = sample_proposal();
    let cases: Vec<MappingProposal> = vec![
        MappingProposal {
            connection_id: String::new(),
            ..good.clone()
        },
        MappingProposal {
            connection_id: "conn 1".to_owned(),
            ..good.clone()
        },
        MappingProposal {
            group_id: String::new(),
            ..good.clone()
        },
        MappingProposal {
            role_id: String::new(),
            ..good.clone()
        },
        MappingProposal {
            scope_kind: "platform".to_owned(),
            ..good.clone()
        },
        MappingProposal {
            scope_kind: "holding".to_owned(),
            ..good.clone()
        },
        MappingProposal {
            scope_node_id: None,
            ..good.clone()
        },
        MappingProposal {
            valid_until: 0,
            ..good.clone()
        },
        MappingProposal {
            expected_role_revision: 0,
            ..good.clone()
        },
        MappingProposal {
            reason: "no".to_owned(),
            ..good.clone()
        },
    ];
    for bad in cases {
        let rec = PostRec::new(
            200,
            r#"{"data":{"id":"rev-9","status":"pending"},"context":{}}"#,
        );
        let port = wport(rec.clone());
        assert!(matches!(
            run(port.propose_mapping(&bad, &set_mapping_key(&good))),
            Err(ItError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"rev-9","status":"pending"},"context":{}}"#,
    );
    let port = wport(rec.clone());
    assert!(matches!(
        run(port.propose_mapping(&good, "bad key!")),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let blank = HttpItPort::new(
        "http://127.0.0.1:4100",
        "",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    assert!(matches!(
        run(blank.propose_mapping(&good, &set_mapping_key(&good))),
        Err(ItError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_settings_propose_denied_and_conflict() {
    let proposal = sample_proposal();
    let key = set_mapping_key(&proposal);
    let rec = PostRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    );
    let port = wport(rec.clone());
    assert_eq!(
        run(port.propose_mapping(&proposal, &key)),
        Err(ItError::Denied("No access".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = PostRec::new(
        409,
        r#"{"error":{"code":"REVISION_CONFLICT","message":"Stale role revision"}}"#,
    );
    let port = wport(rec.clone());
    assert_eq!(
        run(port.propose_mapping(&proposal, &key)),
        Err(ItError::Conflict("Stale role revision".to_owned()))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_settings_write_receipt_mismatch_is_uncertain() {
    let proposal = sample_proposal();
    let key = set_mapping_key(&proposal);
    for body in [
        r#"{"data":{"id":"rev-9","status":"active"},"context":{}}"#,
        r#"{"data":{"status":"pending"},"context":{}}"#,
        r#"{"data":{"id":"bad id","status":"pending"},"context":{}}"#,
        "not json",
    ] {
        let rec = PostRec::new(200, body);
        let port = wport(rec);
        assert!(matches!(
            run(port.propose_mapping(&proposal, &key)),
            Err(ItError::Uncertain(_))
        ));
    }
}

#[test]
fn http_settings_write_transport_failure_is_uncertain() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"rev-9","status":"pending"},"context":{}}"#,
    );
    let proposal = sample_proposal();
    let key = set_mapping_key(&proposal);
    let port = HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(ctx());
    assert!(matches!(
        run(port.propose_mapping(&proposal, &key)),
        Err(ItError::Uncertain(_))
    ));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn settings_proposal_gates_follow_permissions_group_role_and_revision() {
    let data = sample_settings();
    assert!(new_mapping_proposal(
        &data,
        "conn-1",
        "g-dev",
        "role-admin",
        "branch",
        Some("br-1"),
        1800000000000,
        "Map the Devs group to the admin role",
    )
    .is_some());
    assert!(new_mapping_proposal(
        &data,
        "conn-1",
        "g-dev",
        "role-admin",
        "holding",
        None,
        1800000000000,
        "Map the Devs group to the admin role",
    )
    .is_some());
    let mut readonly = sample_settings();
    readonly.can_manage = false;
    assert!(new_mapping_proposal(
        &readonly,
        "conn-1",
        "g-dev",
        "role-admin",
        "holding",
        None,
        1800000000000,
        "Map the Devs group to the admin role",
    )
    .is_none());
    assert!(new_mapping_proposal(
        &data,
        "conn-1",
        "g-unknown",
        "role-admin",
        "holding",
        None,
        1800000000000,
        "Map the Devs group to the admin role",
    )
    .is_none());
    assert!(new_mapping_proposal(
        &data,
        "conn-9",
        "g-dev",
        "role-admin",
        "holding",
        None,
        1800000000000,
        "Map the Devs group to the admin role",
    )
    .is_none());
    assert!(new_mapping_proposal(
        &data,
        "conn-1",
        "g-dev",
        "role-viewer",
        "holding",
        None,
        1800000000000,
        "Map the Devs group to the admin role",
    )
    .is_none());
    assert!(new_mapping_proposal(
        &data,
        "conn-1",
        "g-dev",
        "role-admin",
        "branch",
        None,
        1800000000000,
        "Map the Devs group to the admin role",
    )
    .is_none());
    assert!(new_mapping_proposal(
        &data,
        "conn-1",
        "g-dev",
        "role-admin",
        "holding",
        Some("br-1"),
        1800000000000,
        "Map the Devs group to the admin role",
    )
    .is_none());
    assert!(new_mapping_proposal(
        &data,
        "conn-1",
        "g-dev",
        "role-admin",
        "holding",
        None,
        0,
        "Map the Devs group to the admin role",
    )
    .is_none());
    assert!(new_mapping_proposal(
        &data,
        "conn-1",
        "g-dev",
        "role-admin",
        "holding",
        None,
        1800000000000,
        "no",
    )
    .is_none());
}

#[test]
fn mock_settings_propose_round_trip() {
    let mut mock = Mock::sample();
    let proposal = sample_proposal();
    assert!(matches!(
        run(mock.propose_mapping(&proposal, &set_mapping_key(&proposal))),
        Err(ItError::Invalid(_))
    ));
    mock.set_propose = Some(Ok(SetReceipt {
        id: "rev-9".to_owned(),
        status: "pending".to_owned(),
    }));
    assert_eq!(
        run(mock.propose_mapping(&proposal, &set_mapping_key(&proposal)))
            .expect("mock proposal"),
        SetReceipt {
            id: "rev-9".to_owned(),
            status: "pending".to_owned(),
        }
    );
    mock.set_propose = Some(Err(ItError::Unauthorized));
    assert_eq!(
        run(mock.propose_mapping(&proposal, &set_mapping_key(&proposal))),
        Err(ItError::Unauthorized)
    );
}

#[test]
fn http_window_switch_sends_only_selected_company_and_role_context() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"total":0,"nextCursor":null},"context":{}}"#,
    );
    let stale = vec![
        ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        (
            "x-erpx-workspace-branch".to_owned(),
            "stale-branch".to_owned(),
        ),
        (
            "x-erpx-workspace-department".to_owned(),
            "stale-dept".to_owned(),
        ),
    ];
    let first = HttpItPort::new("http://127.0.0.1:4100", "acme", stale.clone(), rec.clone())
        .with_context(
            Context::new(
                "co1",
                "asg1",
                7,
                3,
                Some("bkk".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("first window"),
        );
    let second_context = Context::new("co2", "asg2", 8, 4, Some("hkt".to_owned()), None)
        .expect("second window");
    let second = HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale,
        rec.clone(),
    )
    .with_context(second_context.clone());
    assert_ne!(first.scope_stamp(), second.scope_stamp());
    run(first.list_entries(None)).expect("first window page");
    run(second.list_entries(None)).expect("second window page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-department"),
        Some("ops")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(
        header(&calls[1].2, "x-erpx-context-assignment"),
        Some("asg2")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-revision"), Some("8"));
    assert_eq!(
        header(&calls[1].2, "x-erpx-context-assignment-version"),
        Some("4")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-workspace-branch"), Some("hkt"));
    assert_eq!(header(&calls[1].2, "x-erpx-workspace-department"), None);
    assert!(Context::new("", "asg2", 8, 4, Some("hkt".to_owned()), None).is_none());
    assert!(Context::new("co2", "asg2", 8, 0, Some("hkt".to_owned()), None).is_none());
    assert!(Context::new("co2", "asg2", 8, 4, Some("Bad Branch".to_owned()), None).is_none());
    let invalid = HttpItPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone())
        .with_context(second_context);
    let err = run(invalid.list_assignments()).expect_err("invalid window must fail");
    assert_eq!(
        err,
        ItError::Invalid("holding slug is required".to_owned())
    );
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn forbidden_readiness_keeps_approvals_visible() {
    let apv_rec = Rec::new(
        200,
        r#"{"data":{"evaluatedAt":2000,"approvals":[{"id":"ap-1","company_id":"co1","branch_id":null,"department_id":null,"record_type":"expense","record_id":"exp-1","state":"pending","blocked_reason":null,"version":2,"created_at":1000}]},"context":{}}"#,
    );
    let apv_port = http(apv_rec.clone());
    let queue = run(apv_port.list_approvals()).expect("approvals");
    assert_eq!(queue.evaluated_at, 2000);
    assert_eq!(queue.approvals.len(), 1);
    assert_eq!(queue.approvals[0].id, "ap-1");
    assert_eq!(queue.approvals[0].record_type, "expense");
    assert_eq!(queue.approvals[0].state, "pending");
    let approvals = Ok(queue);
    let rdy_rec = Rec::new(
        403,
        r#"{"error":{"code":"COMPANY_READINESS_ACCESS_REQUIRED","message":"No access"}}"#,
    );
    let rdy_port = http(rdy_rec.clone());
    let ready = run(rdy_port.get_readiness());
    assert_eq!(ready, Err(ItError::Denied("No access".to_owned())));
    let probes = Probes {
        approvals: Some(&approvals),
        ready: Some(&ready),
        ..Default::default()
    };
    assert_eq!(suite_grant(Section::Approvals, probes), Grant::Granted);
    assert_eq!(suite_grant(Section::Readiness, probes), Grant::Denied);
    assert!(suite_open(probes).contains(&Section::Approvals));
    assert!(!suite_open(probes).contains(&Section::Readiness));
    let apv_calls = apv_rec.calls();
    assert_eq!(apv_calls.len(), 1);
    assert_eq!(apv_calls[0].0, "GET");
    assert_eq!(
        apv_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/workflow/approvals"
    );
    assert_eq!(
        header(&apv_calls[0].2, "x-erpx-context-company"),
        Some("co1")
    );
    let rdy_calls = rdy_rec.calls();
    assert_eq!(rdy_calls.len(), 1);
    assert_eq!(rdy_calls[0].0, "GET");
    assert_eq!(
        rdy_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/business-readiness"
    );
    assert_eq!(
        header(&rdy_calls[0].2, "x-erpx-context-company"),
        Some("co1")
    );
}

fn ready_body() -> &'static str {
    r#"{"data":{"scope":"workspace_simulation","companySignOff":true,"setupSignOff":true,"releaseSignOff":false,"releaseAcceptance":{"state":"pending","inputs":{"scopeVersion":"thai-hotel-v1-crm-analytics","softwareVersion":"1.0","configurationRevision":4,"setupVersion":2,"setupAccepted":true,"establishmentCount":1,"currencyCompatible":true},"release":null,"gates":[],"blockers":[]},"companyAcceptance":{"companyId":"co-1","status":"accepted","version":2,"checks":[],"blockers":[],"canSubmit":false,"canReview":false,"canRevoke":true,"requestedBy":null,"reviewedBy":null,"reason":null,"reviewReason":null,"updatedAt":null,"events":[]},"evidenceLedgerSha256":"abc","capabilities":[],"scenarios":[]}}"#
}

fn readiness_port(rec: Rec, context: Context) -> HttpItPort<Rec> {
    HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            (
                "x-erpx-workspace-branch".to_owned(),
                "stale-branch".to_owned(),
            ),
            (
                "x-erpx-workspace-department".to_owned(),
                "stale-dept".to_owned(),
            ),
        ],
        rec,
    )
    .with_context(context)
}

#[test]
fn readiness_access_follows_user_company_switch() {
    let first_rec = Rec::new(200, ready_body());
    let first = readiness_port(
        first_rec.clone(),
        Context::new(
            "co1",
            "asg1",
            7,
            3,
            Some("bkk".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("first context"),
    );
    let second_rec = Rec::new(
        403,
        r#"{"error":{"code":"COMPANY_READINESS_ACCESS_REQUIRED","message":"No access"}}"#,
    );
    let second = readiness_port(
        second_rec.clone(),
        Context::new("co2", "asg2", 8, 4, Some("hkt".to_owned()), None)
            .expect("second context"),
    );
    assert_ne!(first.scope_stamp(), second.scope_stamp());
    let first_ready = run(first.get_readiness()).expect("first readiness");
    assert!(first_ready.company_sign_off);
    let first_result = Ok(first_ready);
    let first_probes = Probes {
        ready: Some(&first_result),
        ..Default::default()
    };
    assert_eq!(
        suite_grant(Section::Readiness, first_probes),
        Grant::Granted
    );
    assert!(suite_open(first_probes).contains(&Section::Readiness));
    let first_calls = first_rec.calls();
    assert_eq!(first_calls.len(), 1);
    assert_eq!(first_calls[0].0, "GET");
    assert_eq!(
        first_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/business-readiness"
    );
    assert_eq!(
        header(&first_calls[0].2, "x-erpx-context-company"),
        Some("co1")
    );
    assert_eq!(
        header(&first_calls[0].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    assert_eq!(
        header(&first_calls[0].2, "x-erpx-context-revision"),
        Some("7")
    );
    assert_eq!(
        header(&first_calls[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&first_calls[0].2, "x-erpx-workspace-branch"), None);
    assert_eq!(
        header(&first_calls[0].2, "x-erpx-workspace-department"),
        None
    );
    assert_eq!(header(&first_calls[0].2, "accept"), Some("application/json"));
    let second_ready = run(second.get_readiness());
    assert_eq!(second_ready, Err(ItError::Denied("No access".to_owned())));
    let second_probes = Probes {
        ready: Some(&second_ready),
        ..Default::default()
    };
    assert_eq!(
        suite_grant(Section::Readiness, second_probes),
        Grant::Denied
    );
    assert!(!suite_open(second_probes).contains(&Section::Readiness));
    let second_calls = second_rec.calls();
    assert_eq!(second_calls.len(), 1);
    assert_eq!(
        second_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/business-readiness"
    );
    assert_eq!(
        header(&second_calls[0].2, "x-erpx-context-company"),
        Some("co2")
    );
    assert_eq!(
        header(&second_calls[0].2, "x-erpx-context-assignment"),
        Some("asg2")
    );
    assert_eq!(
        header(&second_calls[0].2, "x-erpx-context-revision"),
        Some("8")
    );
    assert_eq!(
        header(&second_calls[0].2, "x-erpx-context-assignment-version"),
        Some("4")
    );
    assert_eq!(header(&second_calls[0].2, "x-erpx-workspace-branch"), None);
    assert_eq!(
        header(&second_calls[0].2, "x-erpx-workspace-department"),
        None
    );
}

#[test]
fn readiness_stays_visible_when_approval_source_incomplete() {
    let ready_port = http(Rec::new(200, ready_body()));
    let ready = Ok(run(ready_port.get_readiness()).expect("readiness"));
    let pending_probes = Probes {
        ready: Some(&ready),
        ..Default::default()
    };
    assert_eq!(
        suite_grant(Section::Approvals, pending_probes),
        Grant::Pending
    );
    assert_eq!(
        suite_grant(Section::Readiness, pending_probes),
        Grant::Granted
    );
    assert!(suite_open(pending_probes).contains(&Section::Readiness));
    assert!(!suite_open(pending_probes).contains(&Section::Approvals));
    let down_port = http(Rec::down("connection refused"));
    let approvals = run(down_port.list_approvals());
    assert_eq!(
        approvals,
        Err(ItError::Unavailable("connection refused".to_owned()))
    );
    let unknown_probes = Probes {
        approvals: Some(&approvals),
        ready: Some(&ready),
        ..Default::default()
    };
    assert_eq!(
        suite_grant(Section::Approvals, unknown_probes),
        Grant::Unknown
    );
    assert_eq!(
        suite_grant(Section::Readiness, unknown_probes),
        Grant::Granted
    );
    assert!(suite_open(unknown_probes).contains(&Section::Approvals));
    assert!(suite_open(unknown_probes).contains(&Section::Readiness));
    let denied_port = http(Rec::new(
        403,
        r#"{"error":{"code":"COMPANY_READINESS_ACCESS_REQUIRED","message":"No access"}}"#,
    ));
    let denied_ready = run(denied_port.get_readiness());
    assert_eq!(denied_ready, Err(ItError::Denied("No access".to_owned())));
    let denied_probes = Probes {
        ready: Some(&denied_ready),
        ..Default::default()
    };
    assert_eq!(
        suite_grant(Section::Readiness, denied_probes),
        Grant::Denied
    );
    assert_eq!(
        suite_grant(Section::Approvals, denied_probes),
        Grant::Pending
    );
    assert!(!suite_open(denied_probes).contains(&Section::Readiness));
}

#[test]
fn approvals_gateway_404_stays_visible_and_empty_queue_opens() {
    let bare_port = http(Rec::new(404, "Not Found\n"));
    let bare = run(bare_port.list_approvals());
    assert_eq!(
        bare,
        Err(ItError::Unavailable(
            "approval route is not available through the gateway; reload when the gateway route is active"
                .to_owned()
        ))
    );
    let bare_line = error_line(bare.as_ref().expect_err("bare 404"));
    assert_ne!(bare_line, "That record was not found.");
    assert!(retryable(bare.as_ref().expect_err("bare 404")));
    let bare_probes = Probes {
        approvals: Some(&bare),
        ..Default::default()
    };
    assert_eq!(suite_grant(Section::Approvals, bare_probes), Grant::Unknown);
    assert!(suite_open(bare_probes).contains(&Section::Approvals));
    let empty_port = http(Rec::new(
        200,
        r#"{"data":{"evaluatedAt":2000,"approvals":[]}}"#,
    ));
    let empty = run(empty_port.list_approvals()).expect("empty queue");
    assert!(empty.approvals.is_empty());
    let empty_result = Ok(empty);
    let empty_probes = Probes {
        approvals: Some(&empty_result),
        ..Default::default()
    };
    assert_eq!(
        suite_grant(Section::Approvals, empty_probes),
        Grant::Granted
    );
    assert!(suite_open(empty_probes).contains(&Section::Approvals));
}

#[test]
fn readiness_read_invalid_is_denied_and_closed() {
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"ORGANIZATION_BUSINESS_READINESS_READ_INVALID","message":"Use one bounded business-readiness read."}}"#,
    ));
    let ready = run(port.get_readiness());
    let denied =
        "Business readiness is not available for this access. Reopen IT with a Company workspace that can read readiness.".to_owned();
    assert_eq!(ready, Err(ItError::Denied(denied.clone())));
    assert_eq!(error_line(ready.as_ref().expect_err("read invalid")), denied);
    let probes = Probes {
        ready: Some(&ready),
        ..Default::default()
    };
    assert_eq!(suite_grant(Section::Readiness, probes), Grant::Denied);
    assert!(!suite_open(probes).contains(&Section::Readiness));
    assert!(!retryable(ready.as_ref().expect_err("read invalid")));
}

#[test]
fn mock_policies_preview_publish_round_trip() {
    let mut mock = Mock::sample();
    mock.gpo = Some(Ok(sample_gpo()));
    let overview = run(mock.list_gpo_overview()).expect("gpo overview");
    assert!(overview.can_manage);
    assert_eq!(overview.position_rules().len(), 1);
    assert_eq!(overview.tasks[0].position_name, "Operations Manager");
    let input = new_gpo_policy(
        &overview,
        "pos-1",
        "conn-1",
        "gpo-9",
        "grp-1",
        "ou-1",
        "Map the operations GPO",
    )
    .expect("policy input");
    assert_eq!(input.expected_version, 3);
    assert!(matches!(
        run(mock.preview_gpo_policy(&input)),
        Err(ItError::Invalid(_))
    ));
    mock.gpo_preview = Some(Ok(sample_gpo_preview()));
    let preview = run(mock.preview_gpo_policy(&input)).expect("gpo preview");
    assert_eq!(preview.token, GPO_TOKEN);
    assert_eq!(preview.changes.add, vec!["acct-1".to_owned()]);
    let key = gpo_publish_key(&input, &preview.token);
    assert!(matches!(
        run(mock.publish_gpo_policy(&input, &preview.token, &key)),
        Err(ItError::Invalid(_))
    ));
    mock.gpo_publish = Some(Ok(GpoReceipt {
        position_id: "pos-1".to_owned(),
        version: 4,
        revision: 3,
        queued: 1,
        awaiting_account_linkage: 0,
        directory_status: "pending".to_owned(),
        endpoint_status: "unconfirmed".to_owned(),
    }));
    let receipt = run(mock.publish_gpo_policy(&input, &preview.token, &key)).expect("gpo publish");
    assert_eq!(receipt.position_id, "pos-1");
    assert_eq!(receipt.version, 4);
    assert_eq!(receipt.queued, 1);
    assert_eq!(receipt.awaiting_account_linkage, 0);
    mock.gpo_publish = Some(Err(ItError::Unauthorized));
    assert_eq!(
        run(mock.publish_gpo_policy(&input, &preview.token, &key)),
        Err(ItError::Unauthorized)
    );
}

#[test]
fn mock_policies_task_policy_version_covers_nonlegacy_rule() {
    let mut overview = sample_gpo();
    overview.rules.push(GpoRule {
        id: "rule-9".to_owned(),
        target_kind: "position".to_owned(),
        target_id: "pos-2".to_owned(),
        target_name: "Support Lead".to_owned(),
        version: 7,
        revision: 1,
        connection_id: "conn-1".to_owned(),
        gpo_id: "gpo-2".to_owned(),
        user_filter_group_id: "grp-2".to_owned(),
        computer_target_ou_id: "ou-2".to_owned(),
        active: true,
        directory_status: "pending".to_owned(),
        legacy_position_id: String::new(),
    });
    overview.tasks.push(GpoTask {
        position_id: "pos-2".to_owned(),
        position_name: "Support Lead".to_owned(),
        version: 2,
        policy_version: 6,
        status: "pending".to_owned(),
        mapping_count: 1,
        verified_count: 0,
    });
    assert_eq!(gpo_expected_version(&overview, "pos-1"), Some(3));
    assert_eq!(gpo_expected_version(&overview, "pos-2"), Some(6));
    assert_eq!(gpo_expected_version(&overview, "pos-9"), None);
    assert!(new_gpo_policy(
        &overview,
        "pos-1",
        "conn-1",
        "gpo-9",
        "grp-1",
        "ou-1",
        "Map the operations GPO",
    )
    .is_some());
    assert_eq!(
        new_gpo_policy(
            &overview,
            "pos-2",
            "conn-1",
            "gpo-9",
            "grp-1",
            "ou-1",
            "Map the operations GPO",
        )
        .map(|input| input.expected_version),
        Some(6)
    );
}

#[test]
fn mock_policies_policy_version_covers_unmapped_and_never_mapped() {
    let mut overview = sample_gpo();
    overview.rules.push(GpoRule {
        id: "legacy-position:pos-2".to_owned(),
        target_kind: "position".to_owned(),
        target_id: "pos-2".to_owned(),
        target_name: "Support Lead".to_owned(),
        version: 9,
        revision: 1,
        connection_id: "conn-1".to_owned(),
        gpo_id: "gpo-2".to_owned(),
        user_filter_group_id: "grp-2".to_owned(),
        computer_target_ou_id: "ou-2".to_owned(),
        active: false,
        directory_status: "pending".to_owned(),
        legacy_position_id: "pos-2".to_owned(),
    });
    overview.tasks.push(GpoTask {
        position_id: "pos-2".to_owned(),
        position_name: "Support Lead".to_owned(),
        version: 2,
        policy_version: 4,
        status: "pending".to_owned(),
        mapping_count: 0,
        verified_count: 0,
    });
    overview.tasks.push(GpoTask {
        position_id: "pos-3".to_owned(),
        position_name: "Field Lead".to_owned(),
        version: 1,
        policy_version: 0,
        status: "pending".to_owned(),
        mapping_count: 0,
        verified_count: 0,
    });
    assert_eq!(gpo_expected_version(&overview, "pos-2"), Some(4));
    assert_eq!(gpo_expected_version(&overview, "pos-3"), Some(0));
    assert_eq!(
        new_gpo_policy(
            &overview,
            "pos-2",
            "conn-1",
            "gpo-9",
            "grp-1",
            "ou-1",
            "Map the operations GPO",
        )
        .map(|input| input.expected_version),
        Some(4)
    );
    assert_eq!(
        new_gpo_policy(
            &overview,
            "pos-3",
            "conn-1",
            "gpo-9",
            "grp-1",
            "ou-1",
            "Map the operations GPO",
        )
        .map(|input| input.expected_version),
        Some(0)
    );
    for rule_id in ["rule-dup-1", "rule-dup-2"] {
        overview.rules.push(GpoRule {
            id: rule_id.to_owned(),
            target_kind: "position".to_owned(),
            target_id: "pos-2".to_owned(),
            target_name: "Support Lead".to_owned(),
            version: 5,
            revision: 1,
            connection_id: "conn-1".to_owned(),
            gpo_id: "gpo-2".to_owned(),
            user_filter_group_id: "grp-2".to_owned(),
            computer_target_ou_id: "ou-2".to_owned(),
            active: true,
            directory_status: "pending".to_owned(),
            legacy_position_id: "pos-2".to_owned(),
        });
    }
    assert_eq!(gpo_expected_version(&overview, "pos-2"), None);
    assert!(new_gpo_policy(
        &overview,
        "pos-2",
        "conn-1",
        "gpo-9",
        "grp-1",
        "ou-1",
        "Map the operations GPO",
    )
    .is_none());
}

#[test]
fn policies_grant_opens_only_for_allowed_ready_and_unknown() {
    assert_eq!(policies_grant(None), Grant::Pending);
    let ready = Ok(sample_gpo());
    assert_eq!(policies_grant(Some(&ready)), Grant::Granted);
    for error in [
        ItError::Unauthorized,
        ItError::Denied("no".to_owned()),
        ItError::NotFound,
    ] {
        let denied = Err(error);
        assert_eq!(policies_grant(Some(&denied)), Grant::Denied);
        let probes = Probes {
            policies: Some(&denied),
            ..Default::default()
        };
        assert_eq!(suite_grant(Section::Policies, probes), Grant::Denied);
        assert!(!suite_open(probes).contains(&Section::Policies));
    }
    for error in [
        ItError::Unavailable("down".to_owned()),
        ItError::Invalid("bad".to_owned()),
        ItError::Conflict("changed".to_owned()),
        ItError::Uncertain("lost".to_owned()),
    ] {
        let unknown = Err(error);
        assert_eq!(policies_grant(Some(&unknown)), Grant::Unknown);
    }
    let probes = Probes {
        policies: Some(&ready),
        ..Default::default()
    };
    assert_eq!(suite_grant(Section::Policies, probes), Grant::Granted);
    assert!(suite_open(probes).contains(&Section::Policies));
}
