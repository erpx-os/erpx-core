use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_projects_product_ui::port::{
    AssignTask, AttachmentLink, AttachmentSet, AttachmentSetPage, BindAttachment, BindReceipt,
    BytesTransport, CompleteAttachmentUpload, CompleteReceipt, CostAllocation, CostAllocationPage,
    CostSource, CostSourcePage, CreateAttachmentSet, CreateCost, CreateCostReceipt,
    CreateMilestone, DecideCost, DecideHandoff, DecideWorkLog, Fut, GraphActual, GraphEdge,
    GraphPackage, GraphTask, GraphTotals, HandoffPage, HandoffReceipt, HandoffView,
    HttpProjectsPort, LinkActual, Milestone, MilestonePage, PrepareHandoff, Project, ProjectGraph,
    ProjectTask, ProjectTaskDetail, ProjectPage, ProjectTaskPage, ProjectsError, ProjectsPort,
    ReserveAttachmentFile, ReserveReceipt,
    ReviseMilestone, ReviseProjectTask, SaveProject, SaveWorkLog, StructureReceipt,
    TaskCreationDepartmentOption, TaskCreationLevelOption, TaskCreationOptions,
    TaskCreationPersonOption, TaskCreationWorkspace, TransitionMilestone, TransitionProjectTask,
    UnassignTask,
    UploadStatus, Wbs, WorkLog,
    WorkLogPage, WorkerAccount, WorkerAccountsPage, WorkerPeoplePage, WorkerPersonOption,
    WorkerPersonRef, WorkerStartupView, filter_projects, handoff_next_state, save_command_key,
};
use erpx_projects_product_ui::screens::{
    ActualOption, EDIT_ASSIGNEE_PLACEHOLDER, Opened, Pick, ProjectRecordLink, UploadFile,
    actual_label, actual_options, assignee_allowed, assignee_ids, assignee_options,
    assign_task_draft, assign_task_key, attachment_set_rows, bind_attachment_draft,
    bind_attachment_key, complete_upload_draft, cost_source_rows, create_cost_draft,
    create_cost_key, create_set_draft, create_set_key, day_text, decide_handoff_draft,
    decide_handoff_key, default_record_section, edit_assignee_chosen, edit_assignee_seed,
    error_line, find_actual, find_attachment_set,
    find_cost_source, find_handoff, find_milestone, find_project, find_graph_package,
    find_worker_account, find_worker_person, first_project_id, graph_actual_row, graph_cost_line,
    graph_edge_label, graph_edge_rows, graph_package_rows, graph_task_row, graph_totals_line,
    graph_visible_actuals, handoff_actions, handoff_label, handoff_rows, link_actual_draft,
    link_actual_key, milestone_rows, open_project, outcome_unknown, pick_attachment_set,
    pick_cost_source,
    pick_graph_package, pick_handoff, pick_milestone, pick_project, pick_record_section,
    pick_worker_account, pick_worker_person, prepare_handoff_draft, prepare_handoff_key,
    project_href, project_link, project_link_of, project_record_link, project_record_visible,
    project_rows, record_denied, record_href, record_link_href, record_link_of,
    record_section_href, record_sections, reserve_file_draft, reserve_file_key, retryable,
    revise_cost_draft, revise_cost_key, set_bindable, transition_task_draft_with_evidence,
    transition_task_key, unassign_task_draft, unassign_task_key, update_task_draft,
    update_task_key,
    upload_file_ok, upload_media_type, upload_status_row, wbs_milestone_sub, worker_denied,
    worker_searches_visible, worker_view_matches, section_fail_visible, task_create_allowed,
    task_create_denied_reason, tasks_visible,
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
    posting: Arc<Option<(u16, String)>>,
    post_fail: Arc<Option<String>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
            posting: Arc::new(None),
            post_fail: Arc::new(None),
        }
    }

    fn posting(status: u16, body: &str, post_status: u16, post_body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
            posting: Arc::new(Some((post_status, post_body.to_owned()))),
            post_fail: Arc::new(None),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
            posting: Arc::new(None),
            post_fail: Arc::new(None),
        }
    }

    fn post_down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((200, "{}".to_owned()))),
            posting: Arc::new(None),
            post_fail: Arc::new(Some(message.to_owned())),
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
        if let Some(message) = self.post_fail.as_ref() {
            return Err(message.clone());
        }
        match self.posting.as_ref() {
            Some((status, reply_body)) => Ok(TransportResponse {
                status: *status,
                body: reply_body.clone(),
            }),
            None => Err("post is not used by reads".to_owned()),
        }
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

fn sample_project(id: &str, title: &str) -> Project {
    Project {
        id: id.to_owned(),
        title: title.to_owned(),
        description: "Site build".to_owned(),
        owner: "user-1".to_owned(),
        state: "active".to_owned(),
        version: 2,
        updated_at: 1_768_435_200_000,
    }
}

fn sample_milestone(id: &str, title: &str) -> Milestone {
    Milestone {
        id: id.to_owned(),
        project_id: "project-1".to_owned(),
        title: title.to_owned(),
        description: "Pour slab".to_owned(),
        state: "planned".to_owned(),
        due_at: 1_768_435_200_000,
        owner: "Ada".to_owned(),
        owner_user_id: "user-1".to_owned(),
        version: 1,
        overdue: false,
        parent_milestone_id: None,
        ordinal_position: 1,
        depends_on_ids: vec!["ms-0".to_owned()],
        depends_on: vec!["Site prep".to_owned()],
        blocked_by: Vec::new(),
    }
}

fn sample_source() -> CostSource {
    CostSource {
        source_line_id: "line-1".to_owned(),
        journal_id: "journal-1".to_owned(),
        journal_number: "JV-7".to_owned(),
        entry_date: "2026-01-10".to_owned(),
        currency: "THB".to_owned(),
        account_id: "acct-1".to_owned(),
        account_code: "5100".to_owned(),
        account_name: "Site costs".to_owned(),
        description: "Materials".to_owned(),
        debit_minor: "15000".to_owned(),
        remaining_minor: "9000".to_owned(),
        debit: "150".to_owned(),
        remaining: "90".to_owned(),
    }
}

fn sample_handoff(id: &str, status: &str) -> HandoffView {
    HandoffView {
        id: id.to_owned(),
        project_id: "project-1".to_owned(),
        source_project_version: 5,
        recipient_id: "user-2".to_owned(),
        status: status.to_owned(),
        version: 1,
        snapshot_sha256: "a".repeat(64),
        evidence: "All fictional work is ready for acceptance.".to_owned(),
        prepared_by: "user-1".to_owned(),
        prepared_at: 1_768_435_200_000,
        decided_by: String::new(),
        decided_at: None,
        decision_reason: String::new(),
        approved_minutes: 125,
        can_read_costs: true,
        is_project_owner: true,
        is_recipient: false,
        is_preparer: true,
    }
}


fn sample_attachment_link(id: &str, state: &str) -> AttachmentLink {
    AttachmentLink {
        id: id.to_owned(),
        source_id: Some("source-1".to_owned()),
        filename: "site-photo.pdf".to_owned(),
        media_type: "application/pdf".to_owned(),
        bytes: Some(1234),
        source_state: Some("available".to_owned()),
        link_state: state.to_owned(),
        caption: None,
        preview_available: true,
        created_at: 1_768_435_200_000,
        expires_at: 1_769_299_200_000,
        bound_at: None,
    }
}

fn sample_attachment_set(id: &str, state: &str, expected: i64) -> AttachmentSet {
    let mut links = vec![
        sample_attachment_link("link-1", "draft"),
        sample_attachment_link("link-2", "draft"),
    ];
    links[1].source_id = None;
    links[1].filename = "scan.png".to_owned();
    AttachmentSet {
        id: id.to_owned(),
        target_type: "project".to_owned(),
        target_id: "project-1".to_owned(),
        component_kind: "record".to_owned(),
        component_ref: None,
        purpose_key: "handoff".to_owned(),
        expected_target_version: expected,
        policy_version: 3,
        classification: "internal".to_owned(),
        required_count: 1,
        max_files: 10,
        state: state.to_owned(),
        created_at: 1_768_435_200_000,
        updated_at: 1_768_435_200_000,
        links,
    }
}

fn sample_log(id: &str, state: &str, version: i64) -> WorkLog {
    WorkLog {
        id: id.to_owned(),
        project_id: "project-1".to_owned(),
        user_id: "user-2".to_owned(),
        work_date: "2026-01-14".to_owned(),
        minutes: 480,
        state: state.to_owned(),
        version,
        reviewed_by: "user-1".to_owned(),
        rejection_reason: String::new(),
        created_at: 1_768_435_200_000,
        updated_at: 1_768_435_200_000,
        is_actor: false,
        can_review: true,
    }
}

fn sample_alloc(id: &str, state: &str, version: i64) -> CostAllocation {
    CostAllocation {
        id: id.to_owned(),
        project_id: "project-1".to_owned(),
        journal_line_id: "line-1".to_owned(),
        amount: "150.00".to_owned(),
        currency: "THB".to_owned(),
        journal_status: "posted".to_owned(),
        state: state.to_owned(),
        version,
        created_by: "user-2".to_owned(),
        approved_by: "user-1".to_owned(),
        rejection_reason: String::new(),
        entry_date: "2026-01-10".to_owned(),
        journal_number: "JV-7".to_owned(),
        account_code: "5100".to_owned(),
        account_name: "Site costs".to_owned(),
        can_review: true,
        is_creator: false,
    }
}

fn sample_graph_task(id: &str, title: &str, milestone_id: Option<&str>) -> GraphTask {
    GraphTask {
        id: id.to_owned(),
        title: title.to_owned(),
        state: "ready".to_owned(),
        version: 2,
        assignee_user_id: "user-1".to_owned(),
        milestone_id: milestone_id.map(str::to_owned),
        binding_version: milestone_id.map(|_| 3),
    }
}

fn sample_graph(project: Project) -> ProjectGraph {
    let bound = sample_graph_task("task-1", "Pour slab", Some("ms-1"));
    let unbound = sample_graph_task("task-2", "Order steel", None);
    ProjectGraph {
        packages: vec![GraphPackage {
            milestone: sample_milestone("ms-1", "Foundation"),
            wbs: "1".to_owned(),
            depth: 0,
            tasks: vec![bound.clone()],
            approved_minutes: 125,
            cost_by_currency: vec![("THB".to_owned(), 7501)],
        }],
        tasks: vec![bound, unbound.clone()],
        actuals: vec![
            GraphActual {
                id: "ga-1".to_owned(),
                milestone_id: "ms-1".to_owned(),
                source_kind: "work_log".to_owned(),
                source_id: "log-1".to_owned(),
                source_version: 2,
                minutes: Some(125),
                amount_minor: None,
                currency: None,
                user_id: Some("user-1".to_owned()),
                current_source_version: 2,
                source_state: "approved".to_owned(),
                journal_status: None,
                journal_id: None,
            },
            GraphActual {
                id: "ga-2".to_owned(),
                milestone_id: "ms-1".to_owned(),
                source_kind: "cost_allocation".to_owned(),
                source_id: "alloc-1".to_owned(),
                source_version: 3,
                minutes: None,
                amount_minor: Some(7501),
                currency: Some("THB".to_owned()),
                user_id: Some("user-2".to_owned()),
                current_source_version: 3,
                source_state: "approved".to_owned(),
                journal_status: Some("posted".to_owned()),
                journal_id: Some("journal-1".to_owned()),
            },
        ],
        edges: vec![
            GraphEdge {
                from: "ms-1".to_owned(),
                to: "task-1".to_owned(),
                kind: "task".to_owned(),
            },
            GraphEdge {
                from: "ms-0".to_owned(),
                to: "ms-1".to_owned(),
                kind: "requires".to_owned(),
            },
        ],
        unassigned_tasks: vec![unbound],
        can_read_costs: true,
        is_project_owner: true,
        totals: GraphTotals {
            approved_minutes: 125,
            cost_by_currency: vec![("THB".to_owned(), 7501)],
        },
        project,
    }
}

struct Mock {
    projects: Vec<Project>,
    milestones: Vec<Milestone>,
    sources: Vec<CostSource>,
    handoffs: Vec<HandoffView>,
    logs: Vec<WorkLog>,
    allocs: Vec<CostAllocation>,
    sets: Vec<AttachmentSet>,
    fail: Option<ProjectsError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            projects: vec![
                sample_project("project-1", "Alpha"),
                sample_project("project-2", "Beta"),
            ],
            milestones: vec![sample_milestone("ms-1", "Foundation")],
            sources: vec![sample_source()],
            handoffs: vec![sample_handoff("handoff-1", "pending")],
            logs: vec![
                sample_log("log-1", "approved", 2),
                sample_log("log-2", "submitted", 1),
            ],
            allocs: vec![
                sample_alloc("alloc-1", "approved", 3),
                sample_alloc("alloc-2", "draft", 1),
            ],
            sets: vec![sample_attachment_set("set-1", "draft", 4)],
            fail: None,
        }
    }
}

impl ProjectsPort for Mock {
    fn list_projects<'a>(&'a self) -> Fut<'a, ProjectPage> {
        let page = ProjectPage {
            items: self.projects.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_project<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Project>> {
        let found = self.projects.iter().find(|pro| pro.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_milestones<'a>(&'a self, project_id: &'a str) -> Fut<'a, MilestonePage> {
        let items = if project_id == "project-1" {
            self.milestones.clone()
        } else {
            Vec::new()
        };
        let page = MilestonePage { items };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn list_cost_sources<'a>(&'a self, project_id: &'a str) -> Fut<'a, CostSourcePage> {
        let items = if project_id == "project-1" {
            self.sources.clone()
        } else {
            Vec::new()
        };
        let page = CostSourcePage { items };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn create_cost_allocation<'a>(
        &'a self,
        input: &'a CreateCost,
    ) -> Fut<'a, CreateCostReceipt> {
        let receipt = match (&input.expected_id, input.expected_version) {
            (Some(id), Some(version)) => CreateCostReceipt {
                id: id.clone(),
                version: version + 1,
                state: "draft".to_owned(),
            },
            _ => CreateCostReceipt {
                id: format!("project-cost-{}", input.key),
                version: 1,
                state: "draft".to_owned(),
            },
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn list_handoffs<'a>(&'a self, project_id: &'a str) -> Fut<'a, HandoffPage> {
        let items = if project_id == "project-1" {
            self.handoffs.clone()
        } else {
            Vec::new()
        };
        let page = HandoffPage { items };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn prepare_handoff<'a>(&'a self, input: &'a PrepareHandoff) -> Fut<'a, HandoffReceipt> {
        let receipt = HandoffReceipt {
            id: input.project_id.clone(),
            version: input.expected_version + 1,
            state: "handoff_pending".to_owned(),
            handoff_id: format!("project-handoff-{}", input.key),
            snapshot_sha256: "a".repeat(64),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn decide_handoff<'a>(&'a self, input: &'a DecideHandoff) -> Fut<'a, HandoffReceipt> {
        let receipt = HandoffReceipt {
            id: input.project_id.clone(),
            version: input.expected_version + 1,
            state: handoff_next_state(&input.action)
                .unwrap_or_default()
                .to_owned(),
            handoff_id: input.handoff_id.clone(),
            snapshot_sha256: "a".repeat(64),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }


    fn list_attachment_sets<'a>(
        &'a self,
        project_id: &'a str,
    ) -> Fut<'a, AttachmentSetPage> {
        let items = if project_id == "project-1" {
            self.sets.clone()
        } else {
            Vec::new()
        };
        let page = AttachmentSetPage { items };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn bind_attachment<'a>(&'a self, input: &'a BindAttachment) -> Fut<'a, BindReceipt> {
        let receipt = BindReceipt {
            id: "source-1".to_owned(),
            version: input.expected_target_version + 1,
            status: "bound".to_owned(),
            owner_version: input.expected_target_version + 1,
            attachment_set_id: input.set_id.clone(),
            attachment_link_id: "link-1".to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn create_attachment_set<'a>(
        &'a self,
        input: &'a CreateAttachmentSet,
    ) -> Fut<'a, AttachmentSet> {
        let set = AttachmentSet {
            id: "set-new".to_owned(),
            target_type: input.target_type.clone(),
            target_id: input.target_id.clone(),
            component_kind: input.component_kind.clone(),
            component_ref: input.component_ref.clone(),
            purpose_key: input.purpose_key.clone(),
            expected_target_version: input.expected_target_version,
            policy_version: 3,
            classification: "internal".to_owned(),
            required_count: 1,
            max_files: 10,
            state: "draft".to_owned(),
            created_at: 1_768_435_200_000,
            updated_at: 1_768_435_200_000,
            links: Vec::new(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(set),
            }
        })
    }

    fn reserve_attachment_file<'a>(
        &'a self,
        input: &'a ReserveAttachmentFile,
    ) -> Fut<'a, ReserveReceipt> {
        let upload_id = format!("upload-{}", input.key);
        let receipt = ReserveReceipt {
            upload_url: format!(
                "/api/v1/holdings/acme/project-attachments/uploads/{upload_id}/content"
            ),
            upload_id,
            link_id: "link-new".to_owned(),
            expires_at: 1_769_299_200_000,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn complete_attachment_upload<'a>(
        &'a self,
        input: &'a CompleteAttachmentUpload,
    ) -> Fut<'a, CompleteReceipt> {
        let receipt = CompleteReceipt {
            upload_id: input.upload_id.clone(),
            link_id: "link-new".to_owned(),
            set_id: "set-1".to_owned(),
            source_id: "source-new".to_owned(),
            state: "quarantined".to_owned(),
            status: "scan_pending".to_owned(),
            scan_attempts: 1,
            replay: false,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn get_attachment_upload_status<'a>(
        &'a self,
        upload_id: &'a str,
    ) -> Fut<'a, UploadStatus> {
        let status = UploadStatus {
            upload_id: upload_id.to_owned(),
            link_id: "link-new".to_owned(),
            set_id: "set-1".to_owned(),
            source_id: Some("source-new".to_owned()),
            source_state: Some("available".to_owned()),
            link_state: "draft".to_owned(),
            status: "available".to_owned(),
            scan_attempts: 2,
            bindable: true,
            scanned_at: Some(1_768_435_200_000),
            expires_at: 1_769_299_200_000,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(status),
            }
        })
    }

    fn list_work_logs<'a>(&'a self, project_id: &'a str) -> Fut<'a, WorkLogPage> {
        let items = if project_id == "project-1" {
            self.logs.clone()
        } else {
            Vec::new()
        };
        let page = WorkLogPage { items };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn list_cost_allocations<'a>(
        &'a self,
        project_id: &'a str,
    ) -> Fut<'a, CostAllocationPage> {
        let items = if project_id == "project-1" {
            self.allocs.clone()
        } else {
            Vec::new()
        };
        let page = CostAllocationPage { items };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn assign_task<'a>(&'a self, input: &'a AssignTask) -> Fut<'a, StructureReceipt> {
        let receipt = StructureReceipt {
            id: input.project_id.clone(),
            version: input.expected_version + 1,
            status: "active".to_owned(),
            task_id: Some(input.task_id.clone()),
            binding_version: Some(input.binding_version + 1),
            actual_id: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn unassign_task<'a>(&'a self, input: &'a UnassignTask) -> Fut<'a, StructureReceipt> {
        let receipt = StructureReceipt {
            id: input.project_id.clone(),
            version: input.expected_version + 1,
            status: "active".to_owned(),
            task_id: Some(input.task_id.clone()),
            binding_version: Some(0),
            actual_id: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn link_actual<'a>(&'a self, input: &'a LinkActual) -> Fut<'a, StructureReceipt> {
        let receipt = StructureReceipt {
            id: input.project_id.clone(),
            version: input.expected_version + 1,
            status: "active".to_owned(),
            task_id: None,
            binding_version: None,
            actual_id: Some(format!("project-package-actual-{}", input.key)),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn get_wbs<'a>(&'a self, project_id: &'a str) -> Fut<'a, Option<Wbs>> {
        let found = self
            .projects
            .iter()
            .find(|pro| pro.id == project_id)
            .map(|project| Wbs {
                project: project.clone(),
                milestones: self.milestones.clone(),
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_project_graph<'a>(&'a self, project_id: &'a str) -> Fut<'a, Option<ProjectGraph>> {
        let found = self
            .projects
            .iter()
            .find(|pro| pro.id == project_id)
            .map(|project| sample_graph(project.clone()));
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }
}

#[test]
fn mock_project_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_projects()).expect("project page");
    let rows = project_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Alpha");
    assert_eq!(rows[0].sub, "active · user-1");
    assert_eq!(pick_project(&page, "project-2"), Pick::Show("project-2".to_owned()));
    assert_eq!(
        pick_project(&page, "gone"),
        Pick::Missing("gone".to_owned())
    );
    assert_eq!(first_project_id(&page).as_deref(), Some("project-1"));
    let found = run(mock.get_project("project-2")).expect("project read");
    assert_eq!(found.map(|pro| pro.title), Some("Beta".to_owned()));
    let absent = run(mock.get_project("gone")).expect("missing read");
    assert_eq!(absent, None);
    assert!(find_project(&page, "project-1").is_some());
}

#[test]
fn mock_milestone_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_milestones("project-1")).expect("milestone page");
    let rows = milestone_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Foundation");
    assert_eq!(rows[0].sub, "planned · Ada · 2026-01-15");
    assert_eq!(pick_milestone(&page, "ms-1"), Pick::Show("ms-1".to_owned()));
    assert_eq!(pick_milestone(&page, "nope"), Pick::Missing("nope".to_owned()));
    assert!(find_milestone(&page, "ms-1").is_some());
    let wbs = run(mock.get_wbs("project-1"))
        .expect("wbs read")
        .expect("some wbs");
    assert_eq!(wbs.project.title, "Alpha");
    assert_eq!(wbs.milestones.len(), 1);
    assert_eq!(wbs.milestones[0].depends_on, vec!["Site prep".to_owned()]);
    let absent = run(mock.get_wbs("gone")).expect("missing wbs");
    assert_eq!(absent, None);
}

#[test]
fn empty_pages_have_no_rows() {
    let projects = ProjectPage { items: Vec::new() };
    let milestones = MilestonePage { items: Vec::new() };
    assert!(project_rows(&projects).is_empty());
    assert!(milestone_rows(&milestones).is_empty());
    assert_eq!(first_project_id(&projects), None);
    assert_eq!(pick_project(&projects, "x"), Pick::Missing("x".to_owned()));
    assert_eq!(pick_milestone(&milestones, "x"), Pick::Missing("x".to_owned()));
}

#[test]
fn day_text_formats_dates() {
    assert_eq!(day_text(1_768_435_200_000), "2026-01-15");
    assert_eq!(day_text(1_709_164_800_000), "2024-02-29");
    assert_eq!(day_text(1_798_675_200_000), "2026-12-31");
    assert_eq!(day_text(0), "—");
    assert_eq!(day_text(-1), "—");
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&ProjectsError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&ProjectsError::Unauthorized));
    assert_eq!(
        error_line(&ProjectsError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&ProjectsError::NotFound));
    assert_eq!(
        error_line(&ProjectsError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&ProjectsError::Unavailable("down".to_owned())));
    assert!(!retryable(&ProjectsError::Invalid("bad".to_owned())));
}

#[test]
fn mock_search_filter_matches_port_page() {
    let mock = Mock::sample();
    let page = run(mock.search_projects("alp")).expect("search page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].title, "Alpha");
    let page = run(mock.search_projects("  BETA ")).expect("search page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "project-2");
    let page = run(mock.search_projects("site build")).expect("search page");
    assert_eq!(page.items.len(), 2);
    let page = run(mock.search_projects("user-1")).expect("search page");
    assert_eq!(page.items.len(), 2);
    let page = run(mock.search_projects("")).expect("search page");
    assert_eq!(page.items.len(), 2);
    let err = run(mock.search_projects("a\nb")).expect_err("control search must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Review the project search.".to_owned())
    );
    let all = run(mock.list_projects()).expect("list page");
    assert_eq!(filter_projects(&all.items, "alp").len(), 1);
    assert!(filter_projects(&all.items, "zzz").is_empty());
}

#[test]
fn mock_search_filter_no_match_is_empty_page() {
    let mock = Mock::sample();
    let page = run(mock.search_projects("zzz")).expect("search page");
    assert!(page.items.is_empty());
}

#[test]
fn mock_search_filter_denied_never_empty_page() {
    let mut mock = Mock::sample();
    mock.fail = Some(ProjectsError::Forbidden("No access".to_owned()));
    let err = run(mock.search_projects("alp")).expect_err("denied search must fail");
    assert_eq!(err, ProjectsError::Forbidden("No access".to_owned()));
    mock.fail = Some(ProjectsError::Unauthorized);
    let err = run(mock.search_projects("alp")).expect_err("unauthorized search must fail");
    assert_eq!(err, ProjectsError::Unauthorized);
}

#[test]
fn mock_open_project_link_found_missing_denied() {
    let mock = Mock::sample();
    let link = project_link("acme", "project-2").expect("link");
    match run(open_project(&mock, &link)) {
        Opened::Show(project) => assert_eq!(project.title, "Beta"),
        other => panic!("expected show, got {other:?}"),
    }
    let gone = project_link("acme", "gone").expect("link");
    assert_eq!(
        run(open_project(&mock, &gone)),
        Opened::Missing("gone".to_owned())
    );
    let mut denied = Mock::sample();
    denied.fail = Some(ProjectsError::Forbidden("No access".to_owned()));
    assert_eq!(
        run(open_project(&denied, &link)),
        Opened::Denied(ProjectsError::Forbidden("No access".to_owned()))
    );
    assert_eq!(project_link("acme", ""), None);
    assert_eq!(project_link("", "project-1"), None);
    assert_eq!(project_link("ac/me", "project-1"), None);
}

#[test]
fn project_link_href_round_trip_and_rejects_junk() {
    let link = project_link("acme", "project-1").expect("link");
    let href = project_href(&link);
    assert_eq!(href, "/holdings/acme/projects-routines/projects/project-1");
    assert_eq!(project_link_of(&href), Some(link));
    let escaped = project_link("acme", "a/b").expect("link");
    let href = project_href(&escaped);
    assert_eq!(href, "/holdings/acme/projects-routines/projects/a%2Fb");
    assert_eq!(project_link_of(&href), Some(escaped));
    for bad in [
        "/holdings/acme/projects-routines/projects/project-1?view=all",
        "/holdings/acme/projects-routines/projects/project-1/",
        "/holdings/acme/projects-routines/projects/",
        "/holdings/acme/projects-routines/projects/project-1/extra",
        "/holdings/acme/projects/project-1",
        "holdings/acme/projects-routines/projects/project-1",
        "/holdings/acme/projects-routines/projects/%zz",
        "/holdings//projects-routines/projects/project-1",
    ] {
        assert_eq!(project_link_of(bad), None, "{bad}");
    }
}

#[test]
fn record_href_opens_only_the_loaded_matching_project() {
    let mut mock = Mock::sample();
    mock.projects.push(sample_project("a/b", "Slash"));
    let loaded: Result<Option<Project>, ProjectsError> =
        Ok(Some(sample_project("project-1", "Alpha")));
    let href = record_href("acme", "project-1", Some(&loaded)).expect("matching record href");
    let link = project_link_of(&href).expect("href restores a typed link");
    assert_eq!(link, project_link("acme", "project-1").expect("link"));
    match run(open_project(&mock, &link)) {
        Opened::Show(project) => assert_eq!(project.title, "Alpha"),
        other => panic!("expected show, got {other:?}"),
    }
    let slash_loaded: Result<Option<Project>, ProjectsError> =
        Ok(Some(sample_project("a/b", "Slash")));
    let slash_href = record_href("acme", "a/b", Some(&slash_loaded)).expect("slash id href");
    assert_eq!(
        slash_href,
        "/holdings/acme/projects-routines/projects/a%2Fb"
    );
    let slash_link = project_link_of(&slash_href).expect("slash href restores");
    match run(open_project(&mock, &slash_link)) {
        Opened::Show(project) => assert_eq!(project.title, "Slash"),
        other => panic!("expected show, got {other:?}"),
    }
    assert_eq!(record_href("acme", "project-2", Some(&loaded)), None);
    assert_eq!(record_href("acme", "gone", Some(&loaded)), None);
    let missing: Result<Option<Project>, ProjectsError> = Ok(None);
    assert_eq!(record_href("acme", "project-1", Some(&missing)), None);
    let denied: Result<Option<Project>, ProjectsError> =
        Err(ProjectsError::Forbidden("No access".to_owned()));
    assert_eq!(record_href("acme", "project-1", Some(&denied)), None);
    assert_eq!(record_href("acme", "project-1", None), None);
    assert_eq!(record_href("a/b", "project-1", Some(&loaded)), None);
    assert_eq!(record_href("", "project-1", Some(&loaded)), None);
}

#[test]
fn record_section_link_keeps_project_identity_across_navigation() {
    let mock = Mock::sample();
    let loaded_one: Result<Option<Project>, ProjectsError> =
        Ok(Some(sample_project("project-1", "Alpha")));
    let href = record_section_href("acme", "project-1", "tasks", Some(&loaded_one))
        .expect("matching section href");
    let link = record_link_of(&href).expect("section href restores a typed link");
    assert_eq!(link.slug, "acme");
    assert_eq!(link.id, "project-1");
    assert_eq!(link.section, "tasks");
    let project = project_link(&link.slug, &link.id).expect("project link");
    match run(open_project(&mock, &project)) {
        Opened::Show(found) => assert_eq!(found.title, "Alpha"),
        other => panic!("expected show, got {other:?}"),
    }
    assert_eq!(
        record_section_href("acme", "project-2", "tasks", Some(&loaded_one)),
        None
    );
    assert_eq!(record_href("acme", "project-2", Some(&loaded_one)), None);
    let loaded_two: Result<Option<Project>, ProjectsError> =
        Ok(Some(sample_project("project-2", "Beta")));
    let href_two = record_section_href("acme", "project-2", "tasks", Some(&loaded_two))
        .expect("navigated section href");
    let link_two = record_link_of(&href_two).expect("navigated link");
    assert_eq!(link_two.id, "project-2");
    assert_ne!(link_two, link);
    let project_two = project_link(&link_two.slug, &link_two.id).expect("project two link");
    match run(open_project(&mock, &project_two)) {
        Opened::Show(found) => assert_eq!(found.title, "Beta"),
        other => panic!("expected show, got {other:?}"),
    }
}

#[test]
fn record_sections_visible_only_for_matching_loaded_record() {
    let loaded: Result<Option<Project>, ProjectsError> =
        Ok(Some(sample_project("project-1", "Alpha")));
    let missing: Result<Option<Project>, ProjectsError> = Ok(None);
    for section in record_sections() {
        assert_eq!(
            pick_record_section(section),
            Pick::Show(section.to_owned())
        );
        let link = project_record_link("acme", "project-1", section)
            .expect("supported record section");
        assert_eq!(record_link_of(&record_link_href(&link)), Some(link));
        assert!(
            record_section_href("acme", "project-1", section, Some(&loaded)).is_some(),
            "section {section} must be visible for the loaded record"
        );
        assert_eq!(
            record_section_href("acme", "project-1", section, Some(&missing)),
            None
        );
        assert_eq!(record_section_href("acme", "project-1", section, None), None);
    }
    assert_eq!(default_record_section(), "overview");
    assert_eq!(
        pick_record_section(""),
        Pick::Show(default_record_section().to_owned())
    );
    assert_eq!(
        pick_record_section("bogus"),
        Pick::Missing("bogus".to_owned())
    );
    assert_eq!(
        pick_record_section("Tasks"),
        Pick::Missing("Tasks".to_owned())
    );
    assert_eq!(
        record_link_of("/holdings/acme/projects-routines/projects/project-1"),
        Some(ProjectRecordLink {
            slug: "acme".to_owned(),
            id: "project-1".to_owned(),
            section: default_record_section(),
        })
    );
    assert_eq!(
        record_link_of("/holdings/acme/projects-routines/projects/project-1/bogus"),
        None
    );
}

#[test]
fn record_forbidden_fallback_never_exposes_detail_or_section() {
    let mut mock = Mock::sample();
    mock.fail = Some(ProjectsError::Forbidden("No access".to_owned()));
    let denied: Result<Option<Project>, ProjectsError> =
        Err(ProjectsError::Forbidden("No access".to_owned()));
    assert!(record_denied(&ProjectsError::Forbidden("No access".to_owned())));
    assert!(record_denied(&ProjectsError::NotFound));
    assert!(!record_denied(&ProjectsError::Unauthorized));
    assert!(!record_denied(&ProjectsError::Unavailable("down".to_owned())));
    assert!(!project_record_visible("project-1", Some(&denied)));
    assert_eq!(record_href("acme", "project-1", Some(&denied)), None);
    assert_eq!(
        record_section_href("acme", "project-1", "tasks", Some(&denied)),
        None
    );
    let link = project_link("acme", "project-1").expect("link");
    assert_eq!(
        run(open_project(&mock, &link)),
        Opened::Denied(ProjectsError::Forbidden("No access".to_owned()))
    );
}

fn worker_view(person: Option<WorkerPersonRef>, readiness: &str) -> WorkerStartupView {
    WorkerStartupView {
        company_id: "co1".to_owned(),
        available: true,
        schema_available: true,
        context_key: None,
        account: None,
        person,
        engagement: None,
        placement: None,
        readiness: readiness.to_owned(),
        can_prepare: false,
        can_link: false,
        can_preview_placement: false,
        can_submit_placement: false,
        can_cancel_placement: false,
        branches: Vec::new(),
        departments: Vec::new(),
        levels: Vec::new(),
        positions: Vec::new(),
        managers: Vec::new(),
    }
}

#[test]
fn worker_person_identity_rejects_stale_person_after_navigation() {
    let alice = WorkerPersonRef {
        id: "person-1".to_owned(),
        legal_name: "Ada".to_owned(),
        version: 1,
    };
    let view = worker_view(Some(alice), "ready");
    assert!(worker_view_matches(&view, None, Some("person-1")));
    assert!(!worker_view_matches(&view, None, Some("person-2")));
    assert!(worker_view_matches(&view, None, None));
    let pending = worker_view(None, "person-required");
    assert!(worker_view_matches(&pending, None, Some("person-9")));
    let ready_none = worker_view(None, "ready");
    assert!(!worker_view_matches(&ready_none, None, Some("person-9")));
}

#[test]
fn worker_settings_searches_visible_only_when_available_and_not_denied() {
    let ok: Result<WorkerStartupView, ProjectsError> = Ok(worker_view(None, "ready"));
    assert!(worker_searches_visible(Some(&ok)));
    assert!(!worker_denied(Some(&ok)));
    let denied: Result<WorkerStartupView, ProjectsError> =
        Err(ProjectsError::Forbidden("No access".to_owned()));
    assert!(worker_denied(Some(&denied)));
    assert!(!worker_searches_visible(Some(&denied)));
    let mut unavailable_view = worker_view(None, "schema-required");
    unavailable_view.available = false;
    let unavailable: Result<WorkerStartupView, ProjectsError> = Ok(unavailable_view);
    assert!(!worker_searches_visible(Some(&unavailable)));
    assert!(!worker_searches_visible(None));
    let people = WorkerPeoplePage {
        company_id: "co1".to_owned(),
        items: vec![
            WorkerPersonOption {
                id: "person-1".to_owned(),
                legal_name: "Ada".to_owned(),
                version: 1,
                engagement_id: "eng-1".to_owned(),
                engagement_version: 2,
            },
            WorkerPersonOption {
                id: "person-2".to_owned(),
                legal_name: "Ben".to_owned(),
                version: 1,
                engagement_id: "eng-2".to_owned(),
                engagement_version: 1,
            },
        ],
    };
    assert_eq!(
        pick_worker_person(&people, "person-2"),
        Pick::Show("person-2".to_owned())
    );
    assert_eq!(
        pick_worker_person(&people, "person-9"),
        Pick::Missing("person-9".to_owned())
    );
    assert_eq!(
        find_worker_person(&people, "person-1").map(|person| person.legal_name.as_str()),
        Some("Ada")
    );
    let accounts = WorkerAccountsPage {
        company_id: "co1".to_owned(),
        items: vec![WorkerAccount {
            id: "acct-1".to_owned(),
            name: "Ada".to_owned(),
            email: "ada@example.com".to_owned(),
        }],
    };
    assert_eq!(
        pick_worker_account(&accounts, "acct-1"),
        Pick::Show("acct-1".to_owned())
    );
    assert_eq!(
        pick_worker_account(&accounts, "gone"),
        Pick::Missing("gone".to_owned())
    );
    assert_eq!(
        find_worker_account(&accounts, "acct-1").map(|account| account.email.as_str()),
        Some("ada@example.com")
    );
}

#[test]
fn project_link_of_preserves_slug_identity_and_decodes_once() {
    let spaced = project_link("ac me", "project-1").expect("link");
    let href = project_href(&spaced);
    assert_eq!(
        href,
        "/holdings/ac%20me/projects-routines/projects/project-1"
    );
    assert_eq!(project_link_of(&href), Some(spaced));
    let foreign = project_link("other", "project-1").expect("link");
    let restored = project_link_of(&project_href(&foreign)).expect("foreign href parses");
    assert_eq!(restored.slug, "other");
    assert_ne!(
        restored,
        project_link("acme", "project-1").expect("link")
    );
    assert_eq!(
        project_link_of("/holdings/a%2Fb/projects-routines/projects/project-1"),
        None
    );
    assert_eq!(
        project_link_of("/holdings/acme/projects-routines/projects/project-1#record"),
        None
    );
    assert_eq!(
        project_link_of("/holdings/acme/projects-routines/projects/%FF"),
        None
    );
    assert_eq!(
        project_link_of("/holdings/acme/projects-routines/projects/%252F"),
        project_link("acme", "%2F")
    );
    assert_eq!(project_link("a\nb", "project-1"), None);
    assert_eq!(project_link("acme", "a\tb"), None);
}

#[test]
fn http_search_projects_uses_plain_list_url_and_filters() {
    let beta = PROJ
        .replace("\"project-1\"", "\"project-2\"")
        .replace("\"Alpha\"", "\"Beta\"");
    let body = format!(r#"{{"data":[{PROJ},{beta}]}}"#);
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.search_projects("alp")).expect("search page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].title, "Alpha");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects"
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PACKAGE_REQUIRED","message":"No access"}}"#,
    ));
    let err = run(port.search_projects("alp")).expect_err("denied search must fail");
    assert_eq!(err, ProjectsError::Forbidden("No access".to_owned()));
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.search_projects("alp")).expect_err("unauthorized search must fail");
    assert_eq!(err, ProjectsError::Unauthorized);
}

#[test]
fn http_open_project_link_denied_is_never_missing() {
    let link = project_link("acme", "project-1").expect("link");
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PACKAGE_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(open_project(&port, &link)),
        Opened::Denied(ProjectsError::Forbidden("No access".to_owned()))
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
    ));
    assert_eq!(
        run(open_project(&port, &link)),
        Opened::Missing("project-1".to_owned())
    );
    let port = http(Rec::new(200, &format!(r#"{{"data":{PROJ}}}"#)));
    match run(open_project(&port, &link)) {
        Opened::Show(project) => assert_eq!(project.title, "Alpha"),
        other => panic!("expected show, got {other:?}"),
    }
}

struct Stale;

impl ProjectsPort for Stale {
    fn list_projects<'a>(&'a self) -> Fut<'a, ProjectPage> {
        Box::pin(async move {
            Ok(ProjectPage {
                items: Vec::new(),
            })
        })
    }

    fn get_project<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Project>> {
        let stale = sample_project("project-1", "Alpha");
        Box::pin(async move { Ok(Some(stale)) })
    }

    fn list_milestones<'a>(&'a self, _project_id: &'a str) -> Fut<'a, MilestonePage> {
        Box::pin(async move {
            Ok(MilestonePage {
                items: Vec::new(),
            })
        })
    }

    fn get_wbs<'a>(&'a self, _project_id: &'a str) -> Fut<'a, Option<Wbs>> {
        Box::pin(async move { Ok(None) })
    }
}

#[test]
fn open_project_never_shows_mismatched_detail_after_selecting_another_project() {
    let mock = Mock::sample();
    let page = run(mock.list_projects()).expect("project page");
    assert_eq!(
        pick_project(&page, "project-2"),
        Pick::Show("project-2".to_owned())
    );
    let link = project_link("acme", "project-2").expect("link");
    assert_eq!(
        run(open_project(&Stale, &link)),
        Opened::Denied(bad_project())
    );
    let rec = Rec::new(200, &format!(r#"{{"data":{PROJ}}}"#));
    let port = http(rec.clone());
    assert_eq!(
        run(open_project(&port, &link)),
        Opened::Denied(bad_project())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-2"
    );
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(ProjectsError::Unavailable("down".to_owned()));
    let err = run(mock.list_projects()).expect_err("page must fail");
    assert_eq!(err, ProjectsError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpProjectsPort<Rec> {
    HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-user".to_owned(), "user-1".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        transport,
    )
    .with_context(ctx())
    .with_context_user("user-1")
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

#[test]
fn http_list_projects_request_shape() {
    let rec = Rec::new(200, r#"{"data":[]}"#);
    let port = http(rec.clone());
    let page = run(port.list_projects()).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects"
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
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("user-1"));
}

#[test]
fn http_context_user_stamp_reaches_list_get_and_save_post_once() {
    fn user_headers(headers: &[(String, String)]) -> Vec<&str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    let rec = Rec::new(200, r#"{"data":[]}"#);
    let port = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    run(port.list_projects()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_headers(&calls[0].2), vec!["u-1"]);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let input = SaveProject {
        id: None,
        title: "Alpha build".to_owned(),
        description: "Site build".to_owned(),
        member_user_ids: vec!["user-1".to_owned()],
        expected_version: 0,
    };
    let key = save_command_key(&input);
    let body = format!("{{\"data\":{{\"id\":\"project-{key}\",\"version\":1}}}}");
    let rec = Rec::posting(200, "{}", 200, &body);
    let port = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    run(port.save_project(&input)).expect("receipt");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert_eq!(user_headers(&calls[0].2), vec!["u-1"]);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let rec = Rec::new(200, r#"{"data":[]}"#);
    let port = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("");
    run(port.list_projects()).expect("page");
    let calls = rec.calls();
    assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
}

#[test]
fn http_mixed_case_stale_actor_never_sent_without_valid_user() {
    fn user_headers(headers: &[(String, String)]) -> Vec<&str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    fn stale_headers() -> Vec<(String, String)> {
        vec![
            ("X-ErPx-CoNtExT-UsEr".to_owned(), "stale-user".to_owned()),
            ("x-erpx-context-USER".to_owned(), "second-stale".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ]
    }
    fn save_input() -> SaveProject {
        SaveProject {
            id: None,
            title: "Alpha build".to_owned(),
            description: "Site build".to_owned(),
            member_user_ids: vec!["user-1".to_owned()],
            expected_version: 0,
        }
    }
    let invalid: Vec<Option<String>> = vec![
        None,
        Some(String::new()),
        Some("bad\r\nuser".to_owned()),
        Some("bad\tuser".to_owned()),
        Some("usér".to_owned()),
        Some("a".repeat(257)),
    ];
    for replacement in &invalid {
        let rec = Rec::new(200, r#"{"data":[]}"#);
        let mut port = HttpProjectsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale_headers(),
            rec.clone(),
        )
        .with_context(ctx());
        if let Some(user) = replacement {
            port = port.with_context_user(user.clone());
        }
        run(port.list_projects()).expect("page");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
        let input = save_input();
        let key = save_command_key(&input);
        let body = format!("{{\"data\":{{\"id\":\"project-{key}\",\"version\":1}}}}");
        let rec = Rec::posting(200, "{}", 200, &body);
        let mut port = HttpProjectsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale_headers(),
            rec.clone(),
        )
        .with_context(ctx());
        if let Some(user) = replacement {
            port = port.with_context_user(user.clone());
        }
        run(port.save_project(&input)).expect("receipt");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    }
    let rec = Rec::new(200, r#"{"data":[]}"#);
    let port = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale_headers(),
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("fresh-user");
    run(port.list_projects()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_headers(&calls[0].2), vec!["fresh-user"]);
    let input = save_input();
    let key = save_command_key(&input);
    let body = format!("{{\"data\":{{\"id\":\"project-{key}\",\"version\":1}}}}");
    let rec = Rec::posting(200, "{}", 200, &body);
    let port = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale_headers(),
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("fresh-user");
    run(port.save_project(&input)).expect("receipt");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_headers(&calls[0].2), vec!["fresh-user"]);
}

#[test]
fn http_list_projects_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000}]}"#,
    );
    let port = http(rec);
    let page = run(port.list_projects()).expect("page");
    assert_eq!(page.items.len(), 1);
    let pro = &page.items[0];
    assert_eq!(pro.id, "project-1");
    assert_eq!(pro.title, "Alpha");
    assert_eq!(pro.owner, "user-1");
    assert_eq!(pro.state, "active");
    assert_eq!(pro.version, 2);
    assert_eq!(pro.updated_at, 1_768_435_200_000);
}

#[test]
fn http_get_project_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_project("project-1")).expect("project");
    let pro = got.expect("some project");
    assert_eq!(pro.title, "Alpha");
    assert_eq!(pro.description, "Site build");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1"
    );
}

#[test]
fn http_get_project_by_id_only_never_lists() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_project("project-1")).expect("project");
    assert_eq!(got.expect("some project").title, "Alpha");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1"
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"a/b","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_project("a/b")).expect("project");
    assert_eq!(got.expect("some project").id, "a/b");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/a%2Fb"
    );
}

#[test]
fn http_get_project_denied_transport_generic_404_never_none() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PACKAGE_REQUIRED","message":"This Project work requires its purchased capability or retained history."}}"#,
    ));
    let err = run(port.get_project("project-1")).expect_err("denied detail must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "This Project work requires its purchased capability or retained history."
                .to_owned()
        )
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_project("project-1")).expect_err("transport detail must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_project("project-1")).expect_err("generic 404 detail must fail");
    assert_eq!(err, ProjectsError::Unavailable("Not found.".to_owned()));
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"PROJECT_READ_UNAVAILABLE","message":"The current projects could not be read."}}"#,
    ));
    let err = run(port.get_project("project-1")).expect_err("server error detail must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("The current projects could not be read.".to_owned())
    );
}

#[test]
fn http_list_milestones_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"ms-1","company_id":"co1","project_id":"project-1","parent_milestone_id":null,"ordinal_position":1,"title":"Foundation","description":"Pour slab","due_at":1768435200000,"owner_user_id":"user-1","owner_name":"Ada","state":"planned","is_overdue":false,"version":1,"created_by":"user-1","completed_at":null,"created_at":1768435200000,"updated_at":1768435200000,"depends_on_ids":["ms-0"],"depends_on_titles":["Site prep"],"blocked_by_titles":[],"blocked_by_count":0}]}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_milestones("project-1")).expect("page");
    assert_eq!(page.items.len(), 1);
    let ms = &page.items[0];
    assert_eq!(ms.title, "Foundation");
    assert_eq!(ms.owner, "Ada");
    assert_eq!(ms.state, "planned");
    assert_eq!(ms.due_at, 1_768_435_200_000);
    assert!(!ms.overdue);
    assert_eq!(ms.depends_on, vec!["Site prep".to_owned()]);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/milestones"
    );
}

#[test]
fn http_get_wbs_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"project":{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000},"milestones":[{"id":"ms-1","company_id":"co1","project_id":"project-1","parent_milestone_id":null,"ordinal_position":1,"title":"Foundation","description":"Pour slab","due_at":1768435200000,"owner_user_id":"user-1","owner_name":"Ada","state":"planned","is_overdue":true,"version":1,"created_by":"user-1","completed_at":null,"created_at":1768435200000,"updated_at":1768435200000,"depends_on_ids":[],"depends_on_titles":[],"blocked_by_titles":[],"blocked_by_count":0}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_wbs("project-1")).expect("wbs");
    let wbs = got.expect("some wbs");
    assert_eq!(wbs.project.title, "Alpha");
    assert_eq!(wbs.milestones.len(), 1);
    assert!(wbs.milestones[0].overdue);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/wbs"
    );
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_projects()).expect_err("must be unauthorized");
    assert_eq!(err, ProjectsError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_wbs("project-1")).expect_err("must be forbidden");
    assert_eq!(err, ProjectsError::Forbidden("No access".to_owned()));
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
    ));
    assert_eq!(run(port.get_project("gone")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
    ));
    assert_eq!(run(port.get_wbs("gone")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
    ));
    let err = run(port.list_milestones("gone")).expect_err("absent parent must fail");
    assert_eq!(err, ProjectsError::NotFound);
}

#[test]
fn http_generic_not_found_is_unavailable() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_project("gone")).expect_err("generic 404 must fail");
    assert_eq!(err, ProjectsError::Unavailable("Not found.".to_owned()));
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_wbs("gone")).expect_err("generic 404 must fail");
    assert_eq!(err, ProjectsError::Unavailable("Not found.".to_owned()));
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_projects()).expect_err("list 404 must fail");
    assert_eq!(err, ProjectsError::Unavailable("gone".to_owned()));
    let port = http(Rec::new(404, r#"{"error":{"message":"gone"}}"#));
    let err = run(port.get_project("gone")).expect_err("codeless 404 must fail");
    assert_eq!(err, ProjectsError::Unavailable("gone".to_owned()));
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_milestones("project-1")).expect_err("must be unavailable");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"PROJECT_READ_UNAVAILABLE","message":"The current projects could not be read."}}"#,
    ));
    let err = run(port.list_projects()).expect_err("must be unavailable");
    assert_eq!(
        err,
        ProjectsError::Unavailable("The current projects could not be read.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpProjectsPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_projects()).expect_err("empty slug must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_project("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("project id is required".to_owned())
    );
    let err = run(port.list_milestones("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("project id is required".to_owned())
    );
    let err = run(port.get_wbs("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("project id is required".to_owned())
    );
}

const PROJ: &str = r#"{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000}"#;
const MS: &str = r#"{"id":"ms-1","company_id":"co1","project_id":"project-1","parent_milestone_id":null,"ordinal_position":1,"title":"Foundation","description":"Pour slab","due_at":1768435200000,"owner_user_id":"user-1","owner_name":"Ada","state":"planned","is_overdue":false,"version":1,"created_by":"user-1","completed_at":null,"created_at":1768435200000,"updated_at":1768435200000,"depends_on_ids":["ms-0"],"depends_on_titles":["Site prep"],"blocked_by_titles":[],"blocked_by_count":0}"#;

fn bad_project() -> ProjectsError {
    ProjectsError::Unavailable("malformed project row in projects response".to_owned())
}

fn bad_milestone() -> ProjectsError {
    ProjectsError::Unavailable("malformed milestone row in projects response".to_owned())
}

#[test]
fn http_malformed_project_rows_are_unavailable() {
    let cases: Vec<String> = vec![
        format!(r#"{{"data":[{}]}}"#, PROJ.replace(r#""title":"Alpha","#, "")),
        format!(r#"{{"data":[{}]}}"#, PROJ.replace(r#""version":2,"#, "")),
        format!(
            r#"{{"data":[{}]}}"#,
            PROJ.replace(r#""version":2"#, r#""version":0"#)
        ),
        format!(
            r#"{{"data":[{}]}}"#,
            PROJ.replace(r#""lifecycle_status":"active""#, r#""lifecycle_status":"archived""#)
        ),
        format!(
            r#"{{"data":[{}]}}"#,
            PROJ.replace(r#""updated_at":1768435200000"#, r#""updated_at":"soon""#)
        ),
        r#"{"data":[{"id":"project-9","name":"Alpha","status":"active","owner":"user-1","version":2,"updatedAt":1768435200000}]}"#
            .to_owned(),
        format!(r#"{{"data":[{PROJ},{{"title":"NoId"}}]}}"#),
    ];
    for body in cases {
        let err = run(http(Rec::new(200, &body)).list_projects()).expect_err("must fail");
        assert_eq!(err, bad_project(), "{body}");
    }
    for body in [
        format!(r#"{{"data":{{"items":[{PROJ}]}}}}"#),
        r#"{"data":null}"#.to_owned(),
        r#"{"data":"gone"}"#.to_owned(),
    ] {
        let err = run(http(Rec::new(200, &body)).list_projects()).expect_err("must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable("malformed project list in projects response".to_owned()),
            "{body}"
        );
    }
}

#[test]
fn http_malformed_milestone_rows_are_unavailable() {
    let cases: Vec<String> = vec![
        format!(r#"{{"data":[{}]}}"#, MS.replace(r#""is_overdue":false,"#, "")),
        format!(
            r#"{{"data":[{}]}}"#,
            MS.replace(r#""depends_on_titles":["Site prep"],"#, "")
        ),
        format!(
            r#"{{"data":[{}]}}"#,
            MS.replace(r#""depends_on_titles":["Site prep"]"#, r#""depends_on_titles":[7]"#)
        ),
        format!(
            r#"{{"data":[{}]}}"#,
            MS.replace(r#""state":"planned""#, r#""state":"open""#)
        ),
        format!(r#"{{"data":[{}]}}"#, MS.replace(r#""owner_name":"Ada","#, "")),
        format!(
            r#"{{"data":[{}]}}"#,
            MS.replace(r#""project_id":"project-1""#, r#""project_id":"project-2""#)
        ),
        format!(r#"{{"data":[{MS},{{"title":"NoId"}}]}}"#),
    ];
    for body in cases {
        let err = run(http(Rec::new(200, &body)).list_milestones("project-1"))
            .expect_err("must fail");
        assert_eq!(err, bad_milestone(), "{body}");
    }
}

#[test]
fn http_list_milestones_scoped_request_and_foreign_company_denied() {
    let rec = Rec::new(200, &format!(r#"{{"data":[{MS}]}}"#));
    let port = http(rec.clone());
    let page = run(port.list_milestones("project-1")).expect("owned page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "ms-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/milestones"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), Some("asg1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("user-1"));
    for row in [
        MS.replace(r#""company_id":"co1""#, r#""company_id":"co2""#),
        MS.replace(r#""company_id":"co1","#, ""),
    ] {
        let body = format!(r#"{{"data":[{row}]}}"#);
        let err = run(http(Rec::new(200, &body)).list_milestones("project-1"))
            .expect_err("foreign or company-less milestone must fail");
        assert_eq!(err, bad_milestone(), "{body}");
    }
}

#[test]
fn http_stale_envelope_context_is_denied_not_empty_page() {
    let stale =
        ProjectsError::Unavailable("stale work context in projects response".to_owned());
    for body in [
        r#"{"data":[],"context":{"companyId":"co2","assignmentId":"asg1","assignmentVersion":3,"revision":7,"branchSlug":"bkk","userId":"user-1"}}"#,
        r#"{"data":[],"context":{"companyId":"co1","assignmentId":"asg1","assignmentVersion":3,"revision":8,"branchSlug":"bkk","userId":"user-1"}}"#,
        r#"{"data":[],"context":{"companyId":"co1","assignmentId":"asg1","assignmentVersion":3,"revision":7,"branchSlug":null,"userId":"user-1"}}"#,
        r#"{"data":[],"context":{"companyId":"co1","assignmentId":"asg1","assignmentVersion":3,"revision":7,"branchSlug":"bkk","userId":"user-2"}}"#,
    ] {
        assert_eq!(
            run(http(Rec::new(200, body)).list_projects()).expect_err("stale envelope"),
            stale,
            "{body}"
        );
    }
    let bad =
        ProjectsError::Unavailable("malformed context in projects response".to_owned());
    assert_eq!(
        run(http(Rec::new(200, r#"{"data":[],"context":"stale"}"#)).list_projects())
            .expect_err("malformed envelope"),
        bad
    );
    let owned = r#"{"data":[],"context":{"companyId":"co1","assignmentId":"asg1","assignmentVersion":3,"revision":7,"branchSlug":"bkk","userId":"user-1"}}"#;
    assert!(
        run(http(Rec::new(200, owned)).list_projects())
            .expect("owned envelope")
            .items
            .is_empty()
    );
}

#[test]
fn http_milestone_owner_name_null_is_empty_owner() {
    let body = format!(
        r#"{{"data":[{}]}}"#,
        MS.replace(r#""owner_name":"Ada""#, r#""owner_name":null"#)
    );
    let page = run(http(Rec::new(200, &body)).list_milestones("project-1")).expect("page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].owner, "");
}

#[test]
fn http_get_project_malformed_detail_is_unavailable() {
    let body = format!(r#"{{"data":{}}}"#, PROJ.replace(r#""title":"Alpha","#, ""));
    let err = run(http(Rec::new(200, &body)).get_project("project-1")).expect_err("must fail");
    assert_eq!(err, bad_project());
    let body = format!(r#"{{"data":{PROJ}}}"#);
    let err = run(http(Rec::new(200, &body)).get_project("project-2")).expect_err("must fail");
    assert_eq!(err, bad_project());
    let body = r#"{"data":{"project":{"id":"project-1"}}}"#.to_owned();
    let err = run(http(Rec::new(200, &body)).get_project("project-1")).expect_err("must fail");
    assert_eq!(err, bad_project());
}

#[test]
fn http_get_wbs_malformed_detail_is_unavailable() {
    let bad_wbs = ProjectsError::Unavailable("malformed wbs row in projects response".to_owned());
    let cases: Vec<(String, ProjectsError)> = vec![
        (format!(r#"{{"data":{{"project":{PROJ}}}}}"#), bad_wbs.clone()),
        (r#"{"data":{"milestones":[]}}"#.to_owned(), bad_wbs.clone()),
        (
            format!(r#"{{"data":{{"project":{PROJ},"milestones":"none"}}}}"#),
            bad_wbs,
        ),
        (
            format!(
                r#"{{"data":{{"project":{},"milestones":[{MS}]}}}}"#,
                PROJ.replace(r#""id":"project-1""#, r#""id":"project-9""#)
            ),
            bad_project(),
        ),
        (
            format!(
                r#"{{"data":{{"project":{PROJ},"milestones":[{}]}}}}"#,
                MS.replace(r#""project_id":"project-1""#, r#""project_id":"project-2""#)
            ),
            bad_milestone(),
        ),
    ];
    for (body, want) in cases {
        let err = run(http(Rec::new(200, &body)).get_wbs("project-1")).expect_err("must fail");
        assert_eq!(err, want, "{body}");
    }
}

#[test]
fn http_denied_and_transport_never_empty_or_none() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PACKAGE_REQUIRED","message":"This Project work requires its purchased capability or retained history."}}"#,
    ));
    let err = run(port.list_projects()).expect_err("denied list must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "This Project work requires its purchased capability or retained history."
                .to_owned()
        )
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_project("project-1")).expect_err("transport must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_wbs("project-1")).expect_err("transport must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"PROJECT_WBS_SOURCE_INVALID","message":"The current project work structure is invalid."}}"#,
    ));
    let err = run(port.get_wbs("project-1")).expect_err("server error must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("The current project work structure is invalid.".to_owned())
    );
}

fn assert_ctx(headers: &[(String, String)], company: &str, branch: Option<&str>) {
    assert_eq!(header(headers, "x-erpx-context-company"), Some(company));
    assert_eq!(header(headers, "x-erpx-workspace-branch"), branch);
}

#[test]
fn http_context_headers_on_every_read() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000}}"#,
    );
    let port = http(rec.clone());
    assert!(run(port.get_project("project-1"))
        .expect("project")
        .is_some());
    assert_ctx(&rec.calls()[0].2, "co1", Some("bkk"));
    assert_eq!(header(&rec.calls()[0].2, "x-erpx-context-assignment"), Some("asg1"));
    assert_eq!(header(&rec.calls()[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&rec.calls()[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&rec.calls()[0].2, "x-erpx-workspace-department"), None);
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"ms-1","company_id":"co1","project_id":"project-1","parent_milestone_id":null,"ordinal_position":1,"title":"Foundation","description":"Pour slab","due_at":1768435200000,"owner_user_id":"user-1","owner_name":"Ada","state":"planned","is_overdue":false,"version":1,"created_by":"user-1","completed_at":null,"created_at":1768435200000,"updated_at":1768435200000,"depends_on_ids":[],"depends_on_titles":[],"blocked_by_titles":[],"blocked_by_count":0}]}"#,
    );
    let port = http(rec.clone());
    assert_eq!(run(port.list_milestones("project-1")).expect("page").items.len(), 1);
    assert_ctx(&rec.calls()[0].2, "co1", Some("bkk"));
    let rec = Rec::new(
        200,
        r#"{"data":{"project":{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000},"milestones":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    assert!(run(port.get_wbs("project-1")).expect("wbs").is_some());
    assert_ctx(&rec.calls()[0].2, "co1", Some("bkk"));
    let rec = Rec::new(200, r#"{"data":[{"user_id":"user-1"}]}"#);
    let port = http(rec.clone());
    assert_eq!(run(port.list_members("project-1")).expect("page").items.len(), 1);
    assert_ctx(&rec.calls()[0].2, "co1", Some("bkk"));
}

#[test]
fn http_second_window_context_never_leaks_first_window() {
    let rec_a = Rec::new(200, r#"{"data":[]}"#);
    let port_a = http(rec_a.clone());
    let rec_b = Rec::new(200, r#"{"data":[]}"#);
    let port_b = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("x-erpx-workspace-branch".to_owned(), "bkk".to_owned())],
        rec_b.clone(),
    )
    .with_context(
        Context::new("co2", "asg9", 11, 5, None, Some("ops".to_owned()))
            .expect("context"),
    );
    assert!(run(port_b.list_projects()).expect("page").items.is_empty());
    let sent_b = &rec_b.calls()[0].2;
    assert_ctx(sent_b, "co2", None);
    assert_eq!(header(sent_b, "x-erpx-context-assignment"), Some("asg9"));
    assert_eq!(header(sent_b, "x-erpx-context-revision"), Some("11"));
    assert_eq!(
        header(sent_b, "x-erpx-workspace-department"),
        Some("ops")
    );
    assert!(run(port_a.list_projects()).expect("page").items.is_empty());
    assert_ctx(&rec_a.calls()[0].2, "co1", Some("bkk"));
    assert_eq!(header(&rec_a.calls()[0].2, "x-erpx-workspace-department"), None);
}

#[test]
fn http_window_switch_on_shared_transport_uses_selected_context() {
    fn vals<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
        headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect()
    }

    fn check(
        headers: &[(String, String)],
        company: &str,
        assignment: &str,
        revision: &str,
        version: &str,
        branch: Option<&str>,
        department: Option<&str>,
        user: &str,
    ) {
        for (name, want) in [
            ("x-erpx-context-company", Some(company)),
            ("x-erpx-context-assignment", Some(assignment)),
            ("x-erpx-context-revision", Some(revision)),
            ("x-erpx-context-assignment-version", Some(version)),
            ("x-erpx-workspace-branch", branch),
            ("x-erpx-workspace-department", department),
        ] {
            assert_eq!(
                vals(headers, name),
                want.map(|value| vec![value]).unwrap_or_default(),
                "{name}"
            );
        }
        assert_eq!(vals(headers, "x-erpx-context-user"), vec![user]);
    }

    let rec = Rec::new(200, r#"{"data":[]}"#);
    let captured = vec![
        ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
        ("x-erpx-context-company".to_owned(), "co1".to_owned()),
        ("x-erpx-context-assignment".to_owned(), "asg1".to_owned()),
        ("x-erpx-context-revision".to_owned(), "7".to_owned()),
        (
            "x-erpx-context-assignment-version".to_owned(),
            "3".to_owned(),
        ),
        ("x-erpx-workspace-branch".to_owned(), "bkk".to_owned()),
        (
            "x-erpx-workspace-department".to_owned(),
            "stale".to_owned(),
        ),
        ("x-erpx-context-user".to_owned(), "user-1".to_owned()),
    ];
    let port_a = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        captured.clone(),
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("user-1");
    assert!(run(port_a.list_projects()).expect("page").items.is_empty());
    let port_b = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        captured.clone(),
        rec.clone(),
    )
    .with_context(
        Context::new("co2", "asg9", 11, 5, None, Some("ops".to_owned())).expect("context"),
    )
    .with_context_user("user-2");
    assert!(run(port_b.list_projects()).expect("page").items.is_empty());
    let port_a2 = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        captured,
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("user-1");
    assert!(run(port_a2.list_projects()).expect("page").items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    for call in &calls {
        assert_eq!(
            call.1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/projects"
        );
    }
    check(
        &calls[0].2, "co1", "asg1", "7", "3", Some("bkk"), None, "user-1",
    );
    check(
        &calls[1].2, "co2", "asg9", "11", "5", None, Some("ops"), "user-2",
    );
    check(
        &calls[2].2, "co1", "asg1", "7", "3", Some("bkk"), None, "user-1",
    );
}

#[test]
fn http_invalid_switched_window_makes_no_request() {
    fn switched(rec: Rec, context: Option<Context>) -> Option<HttpProjectsPort<Rec>> {
        context.map(|context| {
            HttpProjectsPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![
                    ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                    ("x-erpx-context-company".to_owned(), "stale".to_owned()),
                    ("x-erpx-context-user".to_owned(), "user-1".to_owned()),
                    ("x-erpx-workspace-branch".to_owned(), "bkk".to_owned()),
                ],
                rec,
            )
            .with_context(context)
            .with_context_user("user-2")
        })
    }

    fn scope(
        headers: &[(String, String)],
        company: &str,
        assignment: &str,
        revision: &str,
        version: &str,
        branch: Option<&str>,
        department: Option<&str>,
        user: &str,
    ) {
        for (name, want) in [
            ("x-erpx-context-company", Some(company)),
            ("x-erpx-context-assignment", Some(assignment)),
            ("x-erpx-context-revision", Some(revision)),
            ("x-erpx-context-assignment-version", Some(version)),
            ("x-erpx-workspace-branch", branch),
            ("x-erpx-workspace-department", department),
            ("x-erpx-context-user", Some(user)),
        ] {
            let sent: Vec<&str> = headers
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect();
            assert_eq!(
                sent,
                want.map(|value| vec![value]).unwrap_or_default(),
                "{name}"
            );
        }
    }

    let rec = Rec::new(200, r#"{"data":[]}"#);
    let port_a = http(rec.clone());
    assert!(run(port_a.list_projects()).expect("page").items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects"
    );
    scope(&calls[0].2, "co1", "asg1", "7", "3", Some("bkk"), None, "user-1");
    for invalid in [
        Context::new("co2", "asg9", 11, 0, None, Some("ops".to_owned())),
        Context::new("", "asg9", 11, 5, None, Some("ops".to_owned())),
        Context::new("co2", "", 11, 5, None, Some("ops".to_owned())),
        Context::new(
            "co2",
            "asg9",
            9_007_199_254_740_992,
            5,
            None,
            Some("ops".to_owned()),
        ),
        Context::new("co2", "asg9", 11, 5, Some("Bangkok".to_owned()), None),
        Context::new(
            "co2",
            "asg9",
            11,
            5,
            None,
            Some("pay roll".to_owned()),
        ),
    ] {
        assert!(switched(rec.clone(), invalid).is_none());
        assert_eq!(rec.calls().len(), 1);
    }
    scope(
        &rec.calls()[0].2,
        "co1", "asg1", "7", "3", Some("bkk"), None, "user-1",
    );
    let port_b = switched(
        rec.clone(),
        Context::new("co2", "asg9", 11, 5, None, Some("ops".to_owned())),
    )
    .expect("valid switched context builds a port");
    assert!(run(port_b.list_projects()).expect("page").items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    for call in &calls {
        assert_eq!(call.0, "GET");
        assert_eq!(
            call.1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/projects"
        );
    }
    scope(&calls[0].2, "co1", "asg1", "7", "3", Some("bkk"), None, "user-1");
    scope(
        &calls[1].2,
        "co2", "asg9", "11", "5", None, Some("ops"), "user-2",
    );
    assert!(switched(
        rec.clone(),
        Context::new("co2", "asg9", 11, 0, None, Some("ops".to_owned())),
    )
    .is_none());
    assert_eq!(rec.calls().len(), 2);
    scope(
        &rec.calls()[1].2,
        "co2", "asg9", "11", "5", None, Some("ops"), "user-2",
    );
}

#[test]
fn http_without_context_sends_no_context_headers() {
    let rec = Rec::new(200, r#"{"data":[]}"#);
    let port = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ("x-erpx-context-revision".to_owned(), "7".to_owned()),
            ("x-erpx-workspace-branch".to_owned(), "bkk".to_owned()),
        ],
        rec.clone(),
    );
    assert!(run(port.list_projects()).expect("page").items.is_empty());
    let sent = &rec.calls()[0].2;
    assert_eq!(header(sent, "x-erpx-context-company"), None);
    assert_eq!(header(sent, "x-erpx-context-assignment"), None);
    assert_eq!(header(sent, "x-erpx-context-revision"), None);
    assert_eq!(header(sent, "x-erpx-context-assignment-version"), None);
    assert_eq!(header(sent, "x-erpx-workspace-branch"), None);
    assert_eq!(header(sent, "host"), Some("acme.jesadakorn.com"));
}

#[test]
fn http_stale_authority_headers_never_sent_and_auth_kept() {
    fn vals<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
        headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    fn stale_headers() -> Vec<(String, String)> {
        [
            ("host", "acme.jesadakorn.com"),
            ("authorization", "Bearer kept"),
            ("x-custom", "kept"),
            ("x-erpx-context-company", "stale-co"),
            ("x-erpx-context-assignment", "stale-asg"),
            ("x-erpx-context-revision", "1"),
            ("x-erpx-context-assignment-version", "1"),
            ("x-erpx-workspace-branch", "stale-branch"),
            ("x-erpx-workspace-department", "stale-dept"),
            ("X-ERPX-CONTEXT-USER", "stale-user"),
            ("X-ERPX-CONTEXT-ROLE", "stale-role"),
            ("x-erpx-context-roles", "stale-roles"),
            ("x-erpx-context-module", "stale-mod"),
            ("x-erpx-context-destination", "stale-dest"),
            ("x-erpx-context-proof", "stale-proof"),
            ("x-erpx-requested-company", "stale-req"),
        ]
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
    }
    const STALE: [&str; 6] = [
        "x-erpx-context-role",
        "x-erpx-context-roles",
        "x-erpx-context-module",
        "x-erpx-context-destination",
        "x-erpx-context-proof",
        "x-erpx-requested-company",
    ];
    let rec = Rec::new(200, r#"{"data":[]}"#);
    let port = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale_headers(),
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("user-1");
    assert!(run(port.list_projects()).expect("page").items.is_empty());
    let calls = rec.calls();
    let sent = &calls[0].2;
    assert_eq!(vals(sent, "x-erpx-context-company"), vec!["co1"]);
    assert_eq!(vals(sent, "x-erpx-context-assignment"), vec!["asg1"]);
    assert_eq!(vals(sent, "x-erpx-context-revision"), vec!["7"]);
    assert_eq!(vals(sent, "x-erpx-context-assignment-version"), vec!["3"]);
    assert_eq!(vals(sent, "x-erpx-workspace-branch"), vec!["bkk"]);
    assert_eq!(vals(sent, "x-erpx-workspace-department"), Vec::<&str>::new());
    assert_eq!(vals(sent, "x-erpx-context-user"), vec!["user-1"]);
    for name in STALE {
        assert_eq!(vals(sent, name), Vec::<&str>::new(), "{name}");
    }
    assert_eq!(vals(sent, "authorization"), vec!["Bearer kept"]);
    assert_eq!(vals(sent, "x-custom"), vec!["kept"]);
    assert_eq!(vals(sent, "host"), vec!["acme.jesadakorn.com"]);
    assert_eq!(vals(sent, "accept"), vec!["application/json"]);
    let rec = Rec::new(200, r#"{"data":[]}"#);
    let port = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale_headers(),
        rec.clone(),
    );
    assert!(run(port.list_projects()).expect("page").items.is_empty());
    let calls = rec.calls();
    let sent = &calls[0].2;
    for name in [
        "x-erpx-context-company",
        "x-erpx-context-assignment",
        "x-erpx-context-revision",
        "x-erpx-context-assignment-version",
        "x-erpx-workspace-branch",
        "x-erpx-workspace-department",
        "x-erpx-context-user",
    ] {
        assert_eq!(vals(sent, name), Vec::<&str>::new(), "{name}");
    }
    for name in STALE {
        assert_eq!(vals(sent, name), Vec::<&str>::new(), "{name}");
    }
    assert_eq!(vals(sent, "authorization"), vec!["Bearer kept"]);
    assert_eq!(vals(sent, "x-custom"), vec!["kept"]);
    assert_eq!(vals(sent, "accept"), vec!["application/json"]);
}

#[test]
fn http_save_post_sends_context_and_idempotency_once() {
    let input = SaveProject {
        id: None,
        title: "Alpha build".to_owned(),
        description: "Site build".to_owned(),
        member_user_ids: vec!["user-1".to_owned()],
        expected_version: 0,
    };
    let key = save_command_key(&input);
    let body = format!("{{\"data\":{{\"id\":\"project-{key}\",\"version\":1}}}}");
    let rec = Rec::posting(200, "{}", 200, &body);
    let port: HttpProjectsPort<Rec> = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("content-type".to_owned(), "text/plain".to_owned()),
            ("idempotency-key".to_owned(), "stale".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx());
    let receipt = run(port.save_project(&input)).expect("receipt");
    assert_eq!(receipt.id, format!("project-{key}"));
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains("Alpha build"));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    let content_types = calls[0]
        .2
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .count();
    assert_eq!(content_types, 1);
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let keys = calls[0]
        .2
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
        .count();
    assert_eq!(keys, 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
}

const LOG_JSON: &str = r#"{"id":"log-1","project_id":"project-1","user_id":"user-2","work_date":"2026-01-14","minutes":480,"state":"submitted","version":1,"reviewed_by":null,"rejection_reason":"","created_at":1768435200000,"updated_at":1768435200000,"is_actor":false,"can_review":true}"#;
const COST_JSON: &str = r#"{"id":"alloc-1","project_id":"project-1","journal_line_id":"line-1","amount_minor":"15000","amount":"150.00","state":"draft","version":1,"created_by":"user-2","approved_by":null,"rejection_reason":"","created_at":1768435200000,"updated_at":1768435200000,"journal_id":"journal-1","journal_number":"JV-7","entry_date":"2026-01-10","currency":"THB","journal_status":"posted","account_code":"5100","account_name":"Site costs","can_review":true,"is_creator":false}"#;

#[test]
fn http_list_work_logs_parse_page_and_context() {
    let body = format!(r#"{{"data":[{LOG_JSON}]}}"#);
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_work_logs("project-1")).expect("log page");
    assert_eq!(page.items.len(), 1);
    let found = &page.items[0];
    assert_eq!(found.id, "log-1");
    assert_eq!(found.work_date, "2026-01-14");
    assert_eq!(found.minutes, 480);
    assert!(found.can_review);
    assert!(!found.is_actor);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/work-logs"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    let err = run(http(Rec::new(
        404,
        r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
    ))
    .list_work_logs("gone"))
    .expect_err("absent project must fail");
    assert_eq!(err, ProjectsError::NotFound);
}

#[test]
fn http_list_cost_allocations_parse_and_finance_gate() {
    let body = format!(r#"{{"data":[{COST_JSON}]}}"#);
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_cost_allocations("project-1")).expect("cost page");
    assert_eq!(page.items.len(), 1);
    let found = &page.items[0];
    assert_eq!(found.amount, "150.00");
    assert_eq!(found.state, "draft");
    assert_eq!(found.currency, "THB");
    assert_eq!(found.journal_number, "JV-7");
    assert!(found.can_review);
    assert!(!found.is_creator);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/cost-allocations"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"The finance permission is required for project cost actuals."}}"#,
    ));
    let err = run(port.list_cost_allocations("project-1")).expect_err("finance gate must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "The finance permission is required for project cost actuals.".to_owned()
        )
    );
    let bad = format!(
        r#"{{"data":[{}]}}"#,
        COST_JSON.replace(r#""amount_minor":"15000""#, r#""amount_minor":15000"#)
    );
    let err = run(http(Rec::new(200, &bad)).list_cost_allocations("project-1"))
        .expect_err("numeric minor must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed cost allocation row in projects response".to_owned()
        )
    );
}

#[test]
fn http_decide_cost_posts_and_reads_receipt() {
    let input = DecideCost {
        project_id: "project-1".to_owned(),
        allocation_id: "alloc-1".to_owned(),
        action: "reject".to_owned(),
        expected_version: 1,
        reason: "  Amount does not match the journal  ".to_owned(),
        key: "proj-cost-decide-0123456789abcdef0123456789abcdef-v1".to_owned(),
    };
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"alloc-1","version":2,"state":"rejected"}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.decide_cost(&input)).expect("decision");
    assert_eq!(receipt.id, "alloc-1");
    assert_eq!(receipt.version, 2);
    assert_eq!(receipt.state, "rejected");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""action":"reject""#));
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    assert!(
        calls[0].0.contains(r#""reason":"Amount does not match the journal""#)
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/cost-allocations/alloc-1/decision"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("proj-cost-decide-0123456789abcdef0123456789abcdef-v1")
    );
    let port = http(Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"alloc-1","version":2,"state":"approved"}}"#,
    ));
    let err = run(port.decide_cost(&input)).expect_err("wrong state must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed cost decision row in projects response".to_owned()
        )
    );
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = input.clone();
    bad.reason = " no ".to_owned();
    let err = run(port.decide_cost(&bad)).expect_err("short reason must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter a reason of 3 to 2000 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn mock_cost_source_list_then_allocate_and_revise() {
    let mock = Mock::sample();
    let page = run(mock.list_cost_sources("project-1")).expect("source page");
    let rows = cost_source_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "90 · THB");
    assert_eq!(rows[0].sub, "JV-7 · 2026-01-10 · 5100");
    assert_eq!(
        pick_cost_source(&page, "line-1"),
        Pick::Show("line-1".to_owned())
    );
    assert_eq!(
        pick_cost_source(&page, "gone"),
        Pick::Missing("gone".to_owned())
    );
    let found = find_cost_source(&page, "line-1").expect("picked source");
    let key = create_cost_key("0123456789abcdef0123456789abcdef");
    let draft = create_cost_draft("project-1", found, "90", &key).expect("draft");
    let receipt = run(mock.create_cost_allocation(&draft)).expect("create receipt");
    assert_eq!(receipt.id, format!("project-cost-{key}"));
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.state, "draft");
    let own = CostAllocation {
        id: "alloc-1".to_owned(),
        project_id: "project-1".to_owned(),
        journal_line_id: "line-1".to_owned(),
        amount: "150.00".to_owned(),
        currency: "THB".to_owned(),
        journal_status: "posted".to_owned(),
        state: "rejected".to_owned(),
        version: 2,
        created_by: "user-1".to_owned(),
        approved_by: String::new(),
        rejection_reason: "Amount does not match the journal".to_owned(),
        entry_date: "2026-01-10".to_owned(),
        journal_number: "JV-7".to_owned(),
        account_code: "5100".to_owned(),
        account_name: "Site costs".to_owned(),
        can_review: false,
        is_creator: true,
    };
    let revise_key = revise_cost_key("0123456789abcdef0123456789abcdef", 2);
    let revise = revise_cost_draft("project-1", &own, "45.50", &revise_key).expect("revise");
    let revised = run(mock.create_cost_allocation(&revise)).expect("revise receipt");
    assert_eq!(revised.id, "alloc-1");
    assert_eq!(revised.version, 3);
    assert_eq!(revised.state, "draft");
    let mut down = Mock::sample();
    down.fail = Some(ProjectsError::Unavailable("down".to_owned()));
    let err = run(down.create_cost_allocation(&draft)).expect_err("create must fail");
    assert_eq!(err, ProjectsError::Unavailable("down".to_owned()));
    let err = run(down.list_cost_sources("project-1")).expect_err("list must fail");
    assert_eq!(err, ProjectsError::Unavailable("down".to_owned()));
}

#[test]
fn http_list_cost_sources_down_never_empty() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_cost_sources("project-1")).expect_err("transport must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"PROJECT_ACTUALS_LANE27_UNAVAILABLE","message":"The native Projects actuals service is unavailable."}}"#,
    ));
    let err = run(port.list_cost_sources("project-1")).expect_err("server error must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("The native Projects actuals service is unavailable.".to_owned())
    );
}

#[test]
fn http_create_cost_sends_context_and_idempotency_once() {
    let input = CreateCost {
        project_id: "project-1".to_owned(),
        source_line_id: "line-1".to_owned(),
        amount: "90".to_owned(),
        expected_version: None,
        expected_id: None,
        key: "proj-cost-new-0123456789abcdef0123456789abcdef".to_owned(),
    };
    let body = format!(
        "{{\"data\":{{\"id\":\"project-cost-{}\",\"version\":1,\"state\":\"draft\"}}}}",
        input.key
    );
    let rec = Rec::posting(200, "{}", 200, &body);
    let port: HttpProjectsPort<Rec> = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("content-type".to_owned(), "text/plain".to_owned()),
            ("idempotency-key".to_owned(), "stale".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx());
    let receipt = run(port.create_cost_allocation(&input)).expect("receipt");
    assert_eq!(receipt.id, format!("project-cost-{}", input.key));
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.state, "draft");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""projectId":"project-1""#));
    assert!(calls[0].0.contains(r#""sourceLineId":"line-1""#));
    assert!(calls[0].0.contains(r#""amount":"90""#));
    assert!(!calls[0].0.contains("expectedVersion"));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/cost-allocations"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    let keys = calls[0]
        .2
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
        .count();
    assert_eq!(keys, 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

fn upd_save() -> SaveProject {
    SaveProject {
        id: Some("project-1".to_owned()),
        title: "  Alpha site  ".to_owned(),
        description: "  Pour slab  ".to_owned(),
        member_user_ids: vec!["user-1".to_owned(), "user-2".to_owned()],
        expected_version: 2,
    }
}

fn trans() -> TransitionMilestone {
    TransitionMilestone {
        project_id: "project-1".to_owned(),
        milestone_id: "milestone-1".to_owned(),
        action: "start".to_owned(),
        expected_version: 2,
        reason: "  Kick off foundation  ".to_owned(),
        key: "mile-trans-0123456789abcdef0123456789abcdef-v2".to_owned(),
    }
}

fn new_ms() -> CreateMilestone {
    CreateMilestone {
        project_id: "project-1".to_owned(),
        title: "  Pour slab  ".to_owned(),
        description: "  Ground floor  ".to_owned(),
        due_at: "2026-03-01T00:00:00Z".to_owned(),
        owner_user_id: "user-2".to_owned(),
        reason: "  Scope confirmed  ".to_owned(),
        key: "mile-new-0123456789abcdef0123456789abcdef".to_owned(),
    }
}

fn rev_ms() -> ReviseMilestone {
    ReviseMilestone {
        project_id: "project-1".to_owned(),
        milestone_id: "milestone-1".to_owned(),
        title: "  Pour slab  ".to_owned(),
        description: "  Ground floor  ".to_owned(),
        due_at: "2026-03-01T00:00:00Z".to_owned(),
        owner_user_id: "user-2".to_owned(),
        expected_version: 2,
        reason: "  Scope confirmed  ".to_owned(),
        key: "mile-revise-0123456789abcdef0123456789abcdef-v2".to_owned(),
    }
}

fn save_log() -> SaveWorkLog {
    SaveWorkLog {
        project_id: "project-1".to_owned(),
        work_date: "2026-01-14".to_owned(),
        minutes: 480,
        expected_version: None,
        expected_id: None,
        key: "proj-time-0123456789abcdef0123456789abcdef".to_owned(),
    }
}

fn decide_log() -> DecideWorkLog {
    DecideWorkLog {
        project_id: "project-1".to_owned(),
        log_id: "log-1".to_owned(),
        action: "approve".to_owned(),
        expected_version: 1,
        reason: "  Reviewed against site diary  ".to_owned(),
        key: "proj-time-decide-0123456789abcdef0123456789abcdef-v1".to_owned(),
    }
}

fn decide_cost_w() -> DecideCost {
    DecideCost {
        project_id: "project-1".to_owned(),
        allocation_id: "alloc-1".to_owned(),
        action: "approve".to_owned(),
        expected_version: 1,
        reason: "  Checked against posted journal  ".to_owned(),
        key: "proj-cost-decide-0123456789abcdef0123456789abcdef-v1".to_owned(),
    }
}

fn create_cost_w() -> CreateCost {
    CreateCost {
        project_id: "project-1".to_owned(),
        source_line_id: "line-1".to_owned(),
        amount: "90".to_owned(),
        expected_version: None,
        expected_id: None,
        key: "proj-cost-new-0123456789abcdef0123456789abcdef".to_owned(),
    }
}

#[test]
fn http_save_update_posts_and_reads_receipt() {
    let input = upd_save();
    let key = save_command_key(&input);
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"project-1","version":3}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.save_project(&input)).expect("update receipt");
    assert_eq!(receipt.id, "project-1");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""title":"Alpha site""#));
    assert!(calls[0].0.contains(r#""description":"Pour slab""#));
    assert!(calls[0].0.contains(r#""memberUserIds":["user-1","user-2"]"#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
}

#[test]
fn http_save_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = upd_save();
    bad.title = " x ".to_owned();
    let err = run(port.save_project(&bad)).expect_err("short title must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter a title of 2 to 200 characters.".to_owned())
    );
    let mut bad = upd_save();
    bad.expected_version = 0;
    let err = run(port.save_project(&bad)).expect_err("stale version must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the project and try again.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_save_forbidden_and_conflict_never_succeed() {
    let input = upd_save();
    let key = save_command_key(&input);
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"Only owner"}}"#,
    );
    let err = run(http(rec.clone()).save_project(&input)).expect_err("denied must fail");
    assert_eq!(err, ProjectsError::Forbidden("Only owner".to_owned()));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert!(!retryable(&err));
    let rec = Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_SOURCE_CHANGED","message":"Reload it"}}"#,
    );
    let err = run(http(rec).save_project(&input)).expect_err("conflict must fail");
    assert_eq!(err, ProjectsError::Conflict("Reload it".to_owned()));
}

#[test]
fn http_save_result_unknown_retries_with_same_key() {
    let input = upd_save();
    let key = save_command_key(&input);
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).save_project(&input)).expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection dropped mid-write".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"project-1","version":3}}"#,
    );
    let receipt = run(http(rec.clone()).save_project(&input)).expect("retry receipt");
    assert_eq!(receipt.id, "project-1");
    assert_eq!(receipt.version, 3);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"project-2","version":3}}"#,
    ))
    .save_project(&input))
    .expect_err("wrong receipt id must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("malformed save row in projects response".to_owned())
    );
    for body in [
        r#"{"data":{"id":"project-1","version":2}}"#,
        r#"{"data":{"id":"project-1","version":4}}"#,
    ] {
        let err = run(http(Rec::posting(200, "{}", 200, body)).save_project(&input))
            .expect_err("stale or future receipt version must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable("malformed save row in projects response".to_owned())
        );
    }
}

#[test]
fn http_transition_posts_and_reads_receipt() {
    let input = trans();
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"milestone-1","version":3,"state":"in_progress"}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.transition_milestone(&input)).expect("transition receipt");
    assert_eq!(receipt.id, "milestone-1");
    assert_eq!(receipt.version, 3);
    assert_eq!(receipt.state, "in_progress");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""action":"start""#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""reason":"Kick off foundation""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/milestones/milestone-1/transition"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_transition_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = trans();
    bad.reason = " x ".to_owned();
    let err = run(port.transition_milestone(&bad)).expect_err("short reason must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter a reason of 3 to 2000 characters.".to_owned())
    );
    let mut bad = trans();
    bad.action = "pause".to_owned();
    let err = run(port.transition_milestone(&bad)).expect_err("bad action must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Choose a supported milestone transition.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_transition_forbidden_conflict_and_missing_never_succeed() {
    let input = trans();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"Only owner"}}"#,
    );
    let err = run(http(rec.clone()).transition_milestone(&input)).expect_err("denied must fail");
    assert_eq!(err, ProjectsError::Forbidden("Only owner".to_owned()));
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_MILESTONE_CHANGED","message":"Reload it"}}"#,
    ))
    .transition_milestone(&input))
    .expect_err("conflict must fail");
    assert_eq!(err, ProjectsError::Conflict("Reload it".to_owned()));
    let err = run(http(Rec::posting(
        200,
        "{}",
        404,
        r#"{"error":{"code":"PROJECT_MILESTONE_NOT_FOUND","message":"Gone"}}"#,
    ))
    .transition_milestone(&input))
    .expect_err("missing must fail");
    assert_eq!(err, ProjectsError::NotFound);
}

#[test]
fn http_transition_result_unknown_retries_with_same_key() {
    let input = trans();
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).transition_milestone(&input))
        .expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "connection dropped mid-write; milestone transition outcome unknown; retry with the same idempotency key"
                .to_owned()
        )
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"milestone-1","version":3,"state":"in_progress"}}"#,
    );
    let receipt = run(http(rec.clone()).transition_milestone(&input)).expect("retry receipt");
    assert_eq!(receipt.state, "in_progress");
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"milestone-1","version":3,"state":"completed"}}"#,
    ))
    .transition_milestone(&input))
    .expect_err("wrong receipt state must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed milestone transition row in projects response".to_owned()
        )
    );
}

#[test]
fn http_create_milestone_posts_and_reads_receipt() {
    let input = new_ms();
    let want_id = format!("milestone-{}", input.key);
    let body = format!(r#"{{"data":{{"id":"{want_id}","version":1}}}}"#);
    let rec = Rec::posting(200, "{}", 200, &body);
    let port = http(rec.clone());
    let receipt = run(port.create_milestone(&input)).expect("create receipt");
    assert_eq!(receipt.id, want_id);
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""title":"Pour slab""#));
    assert!(calls[0].0.contains(r#""description":"Ground floor""#));
    assert!(calls[0].0.contains(r#""dueAt":"2026-03-01T00:00:00Z""#));
    assert!(calls[0].0.contains(r#""ownerUserId":"user-2""#));
    assert!(calls[0].0.contains(r#""reason":"Scope confirmed""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/milestones"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_create_milestone_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = new_ms();
    bad.due_at = "2026-02-30T00:00:00Z".to_owned();
    let err = run(port.create_milestone(&bad)).expect_err("bad due must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter a valid due date.".to_owned())
    );
    let mut bad = new_ms();
    bad.title = " x ".to_owned();
    let err = run(port.create_milestone(&bad)).expect_err("short title must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter a title of 2 to 200 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_milestone_forbidden_conflict_and_missing_never_succeed() {
    let input = new_ms();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"Only owner"}}"#,
    );
    let err = run(http(rec.clone()).create_milestone(&input)).expect_err("denied must fail");
    assert_eq!(err, ProjectsError::Forbidden("Only owner".to_owned()));
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_SOURCE_CHANGED","message":"Reload it"}}"#,
    ))
    .create_milestone(&input))
    .expect_err("conflict must fail");
    assert_eq!(err, ProjectsError::Conflict("Reload it".to_owned()));
    let err = run(http(Rec::posting(
        200,
        "{}",
        404,
        r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Gone"}}"#,
    ))
    .create_milestone(&input))
    .expect_err("missing must fail");
    assert_eq!(err, ProjectsError::NotFound);
}

#[test]
fn http_create_milestone_result_unknown_retries_with_same_key() {
    let input = new_ms();
    let want_id = format!("milestone-{}", input.key);
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).create_milestone(&input))
        .expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection dropped mid-write".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let body = format!(r#"{{"data":{{"id":"{want_id}","version":1}}}}"#);
    let rec = Rec::posting(200, "{}", 200, &body);
    let receipt = run(http(rec.clone()).create_milestone(&input)).expect("retry receipt");
    assert_eq!(receipt.id, want_id);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"milestone-other","version":1}}"#,
    ))
    .create_milestone(&input))
    .expect_err("wrong receipt id must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed milestone create row in projects response".to_owned()
        )
    );
}

#[test]
fn http_revise_milestone_posts_and_reads_receipt() {
    let input = rev_ms();
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"milestone-1","version":3}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.revise_milestone(&input)).expect("revise receipt");
    assert_eq!(receipt.id, "milestone-1");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""title":"Pour slab""#));
    assert!(calls[0].0.contains(r#""dueAt":"2026-03-01T00:00:00Z""#));
    assert!(calls[0].0.contains(r#""ownerUserId":"user-2""#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""reason":"Scope confirmed""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/milestones/milestone-1"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_revise_milestone_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = rev_ms();
    bad.expected_version = 0;
    let err = run(port.revise_milestone(&bad)).expect_err("bad version must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the milestone and try again.".to_owned())
    );
    let mut bad = rev_ms();
    bad.key = "short".to_owned();
    let err = run(port.revise_milestone(&bad)).expect_err("bad key must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the milestone and try again.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_revise_milestone_forbidden_conflict_and_missing_never_succeed() {
    let input = rev_ms();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"Only owner"}}"#,
    );
    let err = run(http(rec.clone()).revise_milestone(&input)).expect_err("denied must fail");
    assert_eq!(err, ProjectsError::Forbidden("Only owner".to_owned()));
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_MILESTONE_CHANGED","message":"Reload it"}}"#,
    ))
    .revise_milestone(&input))
    .expect_err("conflict must fail");
    assert_eq!(err, ProjectsError::Conflict("Reload it".to_owned()));
    let err = run(http(Rec::posting(
        200,
        "{}",
        404,
        r#"{"error":{"code":"PROJECT_MILESTONE_NOT_FOUND","message":"Gone"}}"#,
    ))
    .revise_milestone(&input))
    .expect_err("missing must fail");
    assert_eq!(err, ProjectsError::NotFound);
}

#[test]
fn http_revise_milestone_result_unknown_retries_with_same_key() {
    let input = rev_ms();
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).revise_milestone(&input))
        .expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection dropped mid-write".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"milestone-1","version":3}}"#,
    );
    let receipt = run(http(rec.clone()).revise_milestone(&input)).expect("retry receipt");
    assert_eq!(receipt.version, 3);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"milestone-1","version":3,"state":"in_progress"}}"#,
    ))
    .revise_milestone(&input))
    .expect_err("stateful receipt must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed milestone revise row in projects response".to_owned()
        )
    );
}

#[test]
fn http_save_work_log_posts_new_and_revise_receipts() {
    let input = save_log();
    let want_id = format!("project-time-{}", input.key);
    let body = format!(
        r#"{{"data":{{"id":"{want_id}","version":1,"state":"submitted"}}}}"#
    );
    let rec = Rec::posting(200, "{}", 200, &body);
    let port = http(rec.clone());
    let receipt = run(port.save_work_log(&input)).expect("new log receipt");
    assert_eq!(receipt.id, want_id);
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.state, "submitted");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""workDate":"2026-01-14""#));
    assert!(calls[0].0.contains(r#""minutes":480"#));
    assert!(!calls[0].0.contains("expectedVersion"));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/work-logs"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let mut revise = save_log();
    revise.expected_id = Some("log-9".to_owned());
    revise.expected_version = Some(2);
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"log-9","version":3,"state":"submitted"}}"#,
    );
    let receipt = run(http(rec.clone()).save_work_log(&revise)).expect("revise receipt");
    assert_eq!(receipt.id, "log-9");
    assert_eq!(receipt.version, 3);
    assert_eq!(receipt.state, "submitted");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(revise.key.as_str())
    );
}

#[test]
fn http_save_work_log_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = save_log();
    bad.minutes = 0;
    let err = run(port.save_work_log(&bad)).expect_err("bad minutes must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter minutes between 1 and 1440.".to_owned())
    );
    let mut bad = save_log();
    bad.work_date = "2026-02-30".to_owned();
    let err = run(port.save_work_log(&bad)).expect_err("bad date must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter a valid work date.".to_owned())
    );
    let mut bad = save_log();
    bad.expected_id = Some("log-9".to_owned());
    let err = run(port.save_work_log(&bad)).expect_err("half revision must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the time entry and try again.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_save_work_log_forbidden_and_conflict_never_succeed() {
    let input = save_log();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECT_TIME_WRITE_FORBIDDEN","message":"Only active project members can log time."}}"#,
    );
    let err = run(http(rec.clone()).save_work_log(&input)).expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden("Only active project members can log time.".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_TIME_CHANGED","message":"This time entry changed. Reload and try again."}}"#,
    ))
    .save_work_log(&input))
    .expect_err("conflict must fail");
    assert_eq!(
        err,
        ProjectsError::Conflict(
            "This time entry changed. Reload and try again.".to_owned()
        )
    );
}

#[test]
fn http_save_work_log_result_unknown_retries_with_same_key() {
    let input = save_log();
    let want_id = format!("project-time-{}", input.key);
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).save_work_log(&input))
        .expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection dropped mid-write".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let body = format!(
        r#"{{"data":{{"id":"{want_id}","version":1,"state":"submitted"}}}}"#
    );
    let rec = Rec::posting(200, "{}", 200, &body);
    let receipt = run(http(rec.clone()).save_work_log(&input)).expect("retry receipt");
    assert_eq!(receipt.id, want_id);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let bad = format!(
        r#"{{"data":{{"id":"{want_id}","version":1,"state":"approved"}}}}"#
    );
    let err = run(http(Rec::posting(200, "{}", 200, &bad)).save_work_log(&input))
        .expect_err("wrong receipt state must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed work log save row in projects response".to_owned()
        )
    );
}

#[test]
fn http_decide_work_log_posts_and_reads_receipt() {
    let input = decide_log();
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"log-1","version":2,"state":"approved"}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.decide_work_log(&input)).expect("decision receipt");
    assert_eq!(receipt.id, "log-1");
    assert_eq!(receipt.version, 2);
    assert_eq!(receipt.state, "approved");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""action":"approve""#));
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    assert!(calls[0].0.contains(r#""reason":"Reviewed against site diary""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/work-logs/log-1/decision"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_decide_work_log_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = decide_log();
    bad.action = "cancel".to_owned();
    let err = run(port.decide_work_log(&bad)).expect_err("bad action must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Choose approve or reject.".to_owned())
    );
    let mut bad = decide_log();
    bad.reason = " no ".to_owned();
    let err = run(port.decide_work_log(&bad)).expect_err("short reason must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter a reason of 3 to 2000 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_decide_work_log_forbidden_and_conflict_never_succeed() {
    let input = decide_log();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECT_TIME_REVIEW_FORBIDDEN","message":"Only the project owner can review time entries."}}"#,
    );
    let err = run(http(rec.clone()).decide_work_log(&input)).expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "Only the project owner can review time entries.".to_owned()
        )
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_TIME_CHANGED","message":"This time entry changed. Reload and try again."}}"#,
    ))
    .decide_work_log(&input))
    .expect_err("conflict must fail");
    assert_eq!(
        err,
        ProjectsError::Conflict(
            "This time entry changed. Reload and try again.".to_owned()
        )
    );
}

#[test]
fn http_decide_work_log_result_unknown_retries_with_same_key() {
    let input = decide_log();
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).decide_work_log(&input))
        .expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection dropped mid-write".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"log-1","version":2,"state":"approved"}}"#,
    );
    let receipt = run(http(rec.clone()).decide_work_log(&input)).expect("retry receipt");
    assert_eq!(receipt.state, "approved");
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"log-1","version":2,"state":"rejected"}}"#,
    ))
    .decide_work_log(&input))
    .expect_err("wrong receipt state must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed work log decision row in projects response".to_owned()
        )
    );
}

#[test]
fn http_decide_cost_forbidden_and_conflict_never_succeed() {
    let input = decide_cost_w();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"The finance permission is required to approve project costs."}}"#,
    );
    let err = run(http(rec.clone()).decide_cost(&input)).expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "The finance permission is required to approve project costs.".to_owned()
        )
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/cost-allocations/alloc-1/decision"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_COST_REVIEW_STALE","message":"This allocation changed. Reload and try again."}}"#,
    ))
    .decide_cost(&input))
    .expect_err("conflict must fail");
    assert_eq!(
        err,
        ProjectsError::Conflict(
            "This allocation changed. Reload and try again.".to_owned()
        )
    );
}

#[test]
fn http_decide_cost_validates_action_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = decide_cost_w();
    bad.action = "hold".to_owned();
    let err = run(port.decide_cost(&bad)).expect_err("bad action must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Choose approve or reject.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_decide_cost_result_unknown_retries_with_same_key() {
    let input = decide_cost_w();
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).decide_cost(&input)).expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection dropped mid-write".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"alloc-1","version":2,"state":"approved"}}"#,
    );
    let receipt = run(http(rec.clone()).decide_cost(&input)).expect("retry receipt");
    assert_eq!(receipt.id, "alloc-1");
    assert_eq!(receipt.state, "approved");
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_create_cost_revise_posts_and_reads_receipt() {
    let mut input = create_cost_w();
    input.amount = "45.50".to_owned();
    input.expected_id = Some("alloc-1".to_owned());
    input.expected_version = Some(2);
    input.key = "proj-cost-revise-0123456789abcdef0123456789abcdef-v2".to_owned();
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"alloc-1","version":3,"state":"draft"}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.create_cost_allocation(&input)).expect("revise receipt");
    assert_eq!(receipt.id, "alloc-1");
    assert_eq!(receipt.version, 3);
    assert_eq!(receipt.state, "draft");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""projectId":"project-1""#));
    assert!(calls[0].0.contains(r#""sourceLineId":"line-1""#));
    assert!(calls[0].0.contains(r#""amount":"45.50""#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/cost-allocations"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_create_cost_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = create_cost_w();
    bad.amount = "0".to_owned();
    let err = run(port.create_cost_allocation(&bad)).expect_err("zero amount must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid(
            "Enter an amount greater than zero with up to two decimals.".to_owned()
        )
    );
    let mut bad = create_cost_w();
    bad.expected_id = Some("alloc-1".to_owned());
    let err = run(port.create_cost_allocation(&bad)).expect_err("half revision must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the cost allocation and try again.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_cost_forbidden_and_conflict_never_succeed() {
    let input = create_cost_w();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"The finance permission is required to allocate project costs."}}"#,
    );
    let err = run(http(rec.clone()).create_cost_allocation(&input))
        .expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "The finance permission is required to allocate project costs.".to_owned()
        )
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_COST_ALLOCATION_STALE","message":"This expense line changed. Reload and try again."}}"#,
    ))
    .create_cost_allocation(&input))
    .expect_err("conflict must fail");
    assert_eq!(
        err,
        ProjectsError::Conflict(
            "This expense line changed. Reload and try again.".to_owned()
        )
    );
}

#[test]
fn http_create_cost_result_unknown_retries_with_same_key() {
    let input = create_cost_w();
    let want_id = format!("project-cost-{}", input.key);
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).create_cost_allocation(&input))
        .expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection dropped mid-write".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let body = format!(
        r#"{{"data":{{"id":"{want_id}","version":1,"state":"draft"}}}}"#
    );
    let rec = Rec::posting(200, "{}", 200, &body);
    let receipt = run(http(rec.clone()).create_cost_allocation(&input)).expect("retry receipt");
    assert_eq!(receipt.id, want_id);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let bad = format!(
        r#"{{"data":{{"id":"{want_id}","version":1,"state":"approved"}}}}"#
    );
    let err = run(http(Rec::posting(200, "{}", 200, &bad)).create_cost_allocation(&input))
        .expect_err("wrong receipt state must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed cost allocation create row in projects response".to_owned()
        )
    );
}

fn prepare_w() -> PrepareHandoff {
    PrepareHandoff {
        project_id: "project-1".to_owned(),
        expected_version: 5,
        recipient_id: "user-2".to_owned(),
        evidence: "All fictional work is ready for acceptance.".to_owned(),
        reason: "Send for independent acceptance.".to_owned(),
        key: "proj-handoff-key-1".to_owned(),
    }
}

fn decide_w() -> DecideHandoff {
    DecideHandoff {
        project_id: "project-1".to_owned(),
        handoff_id: "handoff-1".to_owned(),
        handoff_version: 1,
        expected_version: 6,
        action: "accept-handoff".to_owned(),
        reason: "Snapshot reviewed and accepted.".to_owned(),
        key: "proj-handoff-decide-key-1".to_owned(),
    }
}

fn handoff_body(want_handoff: &str, state: &str, version: i64) -> String {
    format!(
        r#"{{"data":{{"id":"project-1","version":{version},"status":"{state}","handoffId":"{want_handoff}","snapshotSha256":"{}"}}}}"#,
        "a".repeat(64)
    )
}

#[test]
fn mock_handoff_list_pick_actions_and_prepare_decide() {
    let mock = Mock::sample();
    let page = run(mock.list_handoffs("project-1")).expect("handoff page");
    let rows = handoff_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "pending");
    assert_eq!(pick_handoff(&page, "handoff-1"), Pick::Show("handoff-1".to_owned()));
    assert_eq!(pick_handoff(&page, "gone"), Pick::Missing("gone".to_owned()));
    assert!(find_handoff(&page, "handoff-1").is_some());
    let view = find_handoff(&page, "handoff-1").expect("view");
    assert_eq!(handoff_actions(view, Some("handoff_pending")), vec!["cancel-handoff"]);
    let mut recipient = view.clone();
    recipient.is_project_owner = false;
    recipient.is_preparer = false;
    recipient.is_recipient = true;
    assert_eq!(
        handoff_actions(&recipient, Some("handoff_pending")),
        vec!["accept-handoff", "reject-handoff"]
    );
    assert_eq!(handoff_label("accept-handoff"), "Accept");
    let mut accepted = sample_handoff("handoff-2", "accepted");
    accepted.is_project_owner = false;
    accepted.is_preparer = false;
    accepted.is_recipient = true;
    assert_eq!(handoff_actions(&accepted, Some("completed")), vec!["reopen"]);
    assert!(handoff_actions(&sample_handoff("handoff-2", "accepted"), Some("completed")).is_empty());
    assert!(handoff_actions(&sample_handoff("handoff-3", "cancelled"), Some("completed")).is_empty());
    let receipt = run(mock.prepare_handoff(&prepare_w())).expect("prepare receipt");
    assert_eq!(receipt.handoff_id, "project-handoff-proj-handoff-key-1");
    assert_eq!(receipt.state, "handoff_pending");
    assert_eq!(receipt.version, 6);
    let decided = run(mock.decide_handoff(&decide_w())).expect("decide receipt");
    assert_eq!(decided.state, "completed");
    assert_eq!(decided.version, 7);
}

#[test]
fn handoff_drafts_build_and_reject_locally() {
    let mut pending = sample_handoff("handoff-1", "pending");
    pending.is_project_owner = false;
    pending.is_preparer = false;
    pending.is_recipient = true;
    let pkey = prepare_handoff_key("0123456789abcdef0123456789abcdef");
    assert_eq!(pkey, "proj-handoff-0123456789abcdef0123456789abcdef");
    let draft = prepare_handoff_draft(
        "project-1",
        5,
        "user-2",
        "All fictional work is ready.",
        "Send for acceptance",
        &pkey,
    )
    .expect("prepare draft");
    assert_eq!(draft.expected_version, 5);
    assert_eq!(draft.recipient_id, "user-2");
    assert_eq!(
        prepare_handoff_draft("project-1", 5, "", "Evidence retained", "Send now", &pkey)
            .expect_err("missing recipient"),
        "Choose a recipient from the project members."
    );
    assert_eq!(
        prepare_handoff_draft("project-1", 5, "user-2", " x ", "Send now", &pkey)
            .expect_err("short evidence"),
        "Enter evidence of 3 to 10000 characters."
    );
    assert_eq!(
        prepare_handoff_draft("project-1", 0, "user-2", "Evidence retained", "Send now", &pkey)
            .expect_err("bad version"),
        "Reload the project and try again."
    );
    let dkey = decide_handoff_key("0123456789abcdef0123456789abcdef", 1);
    assert_eq!(dkey, "proj-handoff-decide-0123456789abcdef0123456789abcdef-v1");
    let mut preparer = pending.clone();
    preparer.is_project_owner = true;
    preparer.is_preparer = true;
    preparer.is_recipient = false;
    assert_eq!(
        decide_handoff_draft(
            "project-1",
            6,
            &preparer,
            Some("handoff_pending"),
            "accept-handoff",
            "Snapshot reviewed",
            &dkey
        )
        .expect_err("preparer cannot accept"),
        "Choose an action available for this handoff."
    );
    let cancel = decide_handoff_draft(
        "project-1",
        6,
        &preparer,
        Some("handoff_pending"),
        "cancel-handoff",
        "Snapshot reviewed",
        &dkey,
    )
    .expect("cancel draft");
    assert_eq!(cancel.action, "cancel-handoff");
    let decide = decide_handoff_draft(
        "project-1",
        6,
        &pending,
        Some("handoff_pending"),
        "accept-handoff",
        "Snapshot reviewed",
        &dkey,
    )
    .expect("decide draft");
    assert_eq!(decide.handoff_id, "handoff-1");
    assert_eq!(decide.handoff_version, 1);
    assert_eq!(decide.expected_version, 6);
    assert_eq!(
        decide_handoff_draft("project-1", 6, &pending, Some("handoff_pending"), "reopen", "Snapshot reviewed", &dkey)
            .expect_err("reopen pending must fail"),
        "Choose an action available for this handoff."
    );
    let mut accepted = sample_handoff("handoff-1", "accepted");
    accepted.is_project_owner = false;
    accepted.is_preparer = false;
    accepted.is_recipient = true;
    assert_eq!(
        decide_handoff_draft(
            "project-1",
            6,
            &accepted,
            Some("completed"),
            "accept-handoff",
            "Snapshot reviewed",
            &dkey
        )
        .expect_err("accept accepted must fail"),
        "Choose an action available for this handoff."
    );
    assert_eq!(
        decide_handoff_draft("project-1", 6, &pending, Some("handoff_pending"), "accept-handoff", " x ", &dkey)
            .expect_err("short reason"),
        "Enter a reason of 3 to 2000 characters."
    );
}

#[test]
fn http_list_handoffs_parse_page_and_context() {
    let sha = "a".repeat(64);
    let body = format!(
        r#"{{"data":[{{"id":"handoff-1","company_id":"co1","project_id":"project-1","source_project_version":5,"recipient_id":"user-2","status":"pending","version":1,"snapshot_sha256":"{sha}","evidence":"All fictional work is ready for acceptance.","prepared_by":"user-1","prepared_at":1768435200000,"decided_by":null,"decided_at":null,"decision_reason":null,"snapshot":{{"project":{{"id":"project-1"}},"packages":[{{"id":"m-root"}}],"actuals":[],"canReadCosts":true,"isProjectOwner":true,"isRecipient":false,"isPreparer":true,"totals":{{"approvedMinutes":125,"costByCurrency":{{"THB":"7501"}}}}}}}}]}}"#
    );
    let rec = Rec::new(200, &body);
    let page = run(http(rec.clone()).list_handoffs("project-1")).expect("handoff page");
    assert_eq!(page.items.len(), 1);
    let view = &page.items[0];
    assert_eq!(view.status, "pending");
    assert_eq!(view.version, 1);
    assert_eq!(view.approved_minutes, 125);
    assert_eq!(view.decided_at, None);
    assert!(view.can_read_costs && view.is_project_owner);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/handoffs"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("user-1"));
}

#[test]
fn http_list_handoffs_malformed_and_forbidden_never_empty() {
    let bad = r#"{"data":[{"id":"handoff-1","company_id":"co1","project_id":"project-1","source_project_version":5,"recipient_id":"user-2","status":"pending","version":1,"snapshot_sha256":"short","evidence":"Evidence retained here.","prepared_by":"user-1","prepared_at":1768435200000,"decided_by":null,"decided_at":null,"decision_reason":null,"snapshot":{"packages":[],"actuals":[],"canReadCosts":true,"isProjectOwner":true,"totals":{"approvedMinutes":125,"costByCurrency":{}}}}]}"#;
    let err = run(http(Rec::new(200, bad)).list_handoffs("project-1"))
        .expect_err("bad sha must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("malformed handoff row in projects response".to_owned())
    );
    let err = run(http(Rec::new(
        403,
        r#"{"error":{"code":"PROJECTS_FORBIDDEN","message":"This project is not open to you."}}"#,
    ))
    .list_handoffs("project-1"))
    .expect_err("forbidden must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden("This project is not open to you.".to_owned())
    );
    let err = run(http(Rec::down("connection refused")).list_handoffs("project-1"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_prepare_handoff_posts_and_reads_receipt() {
    let input = prepare_w();
    let body = handoff_body("project-handoff-proj-handoff-key-1", "handoff_pending", 6);
    let rec = Rec::posting(200, "{}", 200, &body);
    let receipt = run(http(rec.clone()).prepare_handoff(&input)).expect("prepare receipt");
    assert_eq!(receipt.id, "project-1");
    assert_eq!(receipt.version, 6);
    assert_eq!(receipt.state, "handoff_pending");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""action":"prepare-handoff""#));
    assert!(calls[0].0.contains(r#""expectedVersion":5"#));
    assert!(calls[0].0.contains(r#""recipientId":"user-2""#));
    assert!(calls[0].0.contains("evidence"));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/structure"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_prepare_handoff_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = prepare_w();
    bad.evidence = " x ".to_owned();
    let err = run(port.prepare_handoff(&bad)).expect_err("short evidence must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter evidence of 3 to 10000 characters.".to_owned())
    );
    let mut bad = prepare_w();
    bad.recipient_id = String::new();
    let err = run(port.prepare_handoff(&bad)).expect_err("missing recipient must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Choose a recipient from the project members.".to_owned())
    );
    let mut bad = prepare_w();
    bad.expected_version = 0;
    let err = run(port.prepare_handoff(&bad)).expect_err("bad version must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the project and try again.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_prepare_handoff_forbidden_conflict_and_replay_same_key() {
    let input = prepare_w();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECT_HANDOFF_OWNER_REQUIRED","message":"Only the project owner can prepare a handoff."}}"#,
    );
    let err = run(http(rec.clone()).prepare_handoff(&input)).expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden("Only the project owner can prepare a handoff.".to_owned())
    );
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_STRUCTURE_CHANGED","message":"This project changed. Reload and try again."}}"#,
    ))
    .prepare_handoff(&input))
    .expect_err("conflict must fail");
    assert_eq!(
        err,
        ProjectsError::Conflict("This project changed. Reload and try again.".to_owned())
    );
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).prepare_handoff(&input)).expect_err("lost reply must fail");
    assert!(retryable(&err));
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let body = handoff_body("project-handoff-proj-handoff-key-1", "handoff_pending", 6);
    let rec = Rec::posting(200, "{}", 200, &body);
    let receipt = run(http(rec.clone()).prepare_handoff(&input)).expect("retry receipt");
    assert_eq!(receipt.handoff_id, "project-handoff-proj-handoff-key-1");
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_decide_handoff_posts_and_reads_receipt() {
    let input = decide_w();
    let body = handoff_body("handoff-1", "completed", 7);
    let rec = Rec::posting(200, "{}", 200, &body);
    let receipt = run(http(rec.clone()).decide_handoff(&input)).expect("decide receipt");
    assert_eq!(receipt.state, "completed");
    assert_eq!(receipt.version, 7);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"accept-handoff""#));
    assert!(calls[0].0.contains(r#""expectedVersion":6"#));
    assert!(calls[0].0.contains(r#""handoffId":"handoff-1""#));
    assert!(calls[0].0.contains(r#""handoffVersion":1"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/structure"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

struct HandoffTrip {
    prepared: Arc<Mutex<bool>>,
    accepted: Arc<Mutex<bool>>,
    calls: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
}

impl HandoffTrip {
    fn new() -> Self {
        Self {
            prepared: Arc::new(Mutex::new(false)),
            accepted: Arc::new(Mutex::new(false)),
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn row(status: &str, version: i64, decided_by: &str, decided_at: &str, reason: &str) -> String {
        let sha = "a".repeat(64);
        format!(
            r#"{{"id":"project-handoff-proj-handoff-key-1","company_id":"co1","project_id":"project-1","source_project_version":5,"recipient_id":"user-2","status":"{status}","version":{version},"snapshot_sha256":"{sha}","evidence":"All fictional work is ready for acceptance.","prepared_by":"user-1","prepared_at":1768435200000,"decided_by":{decided_by},"decided_at":{decided_at},"decision_reason":{reason},"snapshot":{{"project":{{"id":"project-1"}},"packages":[{{"id":"m-root"}}],"actuals":[],"canReadCosts":true,"isProjectOwner":false,"isRecipient":true,"isPreparer":false,"totals":{{"approvedMinutes":125,"costByCurrency":{{"THB":"7501"}}}}}}}}"#
        )
    }
}

impl Transport for HandoffTrip {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.calls.lock().expect("trip lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        if !url.contains("/handoffs") {
            return Err("unexpected get".to_owned());
        }
        let body = if *self.accepted.lock().expect("trip lock") {
            format!(
                r#"{{"data":[{}]}}"#,
                Self::row("accepted", 2, r#""user-2""#, "1768435200000", r#""Snapshot reviewed and accepted.""#)
            )
        } else if *self.prepared.lock().expect("trip lock") {
            format!(r#"{{"data":[{}]}}"#, Self::row("pending", 1, "null", "null", "null"))
        } else {
            r#"{"data":[]}"#.to_owned()
        };
        Ok(TransportResponse { status: 200, body })
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.calls.lock().expect("trip lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        if body.contains(r#""action":"prepare-handoff""#) {
            *self.prepared.lock().expect("trip lock") = true;
            return Ok(TransportResponse {
                status: 200,
                body: handoff_body("project-handoff-proj-handoff-key-1", "handoff_pending", 6),
            });
        }
        if body.contains(r#""action":"accept-handoff""#)
            && body.contains(r#""handoffId":"project-handoff-proj-handoff-key-1""#)
            && body.contains(r#""handoffVersion":1"#)
        {
            *self.accepted.lock().expect("trip lock") = true;
            return Ok(TransportResponse {
                status: 200,
                body: handoff_body("project-handoff-proj-handoff-key-1", "completed", 7),
            });
        }
        Err("unexpected post".to_owned())
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by handoffs".to_owned())
    }
}

#[test]
fn http_handoff_prepare_accept_reopens_from_list_round_trip() {
    let trip = HandoffTrip::new();
    let calls = trip.calls.clone();
    let port = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-user".to_owned(), "user-1".to_owned()),
        ],
        trip,
    )
    .with_context(ctx())
    .with_context_user("user-1");
    let prepared = run(port.prepare_handoff(&prepare_w())).expect("prepare receipt");
    assert_eq!(prepared.id, "project-1");
    assert_eq!(prepared.state, "handoff_pending");
    assert_eq!(prepared.version, 6);
    assert_eq!(prepared.handoff_id, "project-handoff-proj-handoff-key-1");
    let pending_page = run(port.list_handoffs("project-1")).expect("pending handoffs");
    assert_eq!(pending_page.items.len(), 1);
    let pending = &pending_page.items[0];
    assert_eq!(pending.id, prepared.handoff_id);
    assert_eq!(pending.status, "pending");
    assert_eq!(pending.version, 1);
    assert!(!pending.is_project_owner);
    assert!(pending.is_recipient);
    assert!(!pending.is_preparer);
    assert_eq!(handoff_actions(pending, Some("handoff_pending")), vec!["accept-handoff", "reject-handoff"]);
    let dkey = decide_handoff_key("0123456789abcdef0123456789abcdef", pending.version);
    let decide = decide_handoff_draft(
        "project-1",
        prepared.version,
        pending,
        Some("handoff_pending"),
        "accept-handoff",
        "Snapshot reviewed and accepted.",
        &dkey,
    )
    .expect("decide draft");
    assert_eq!(decide.handoff_id, prepared.handoff_id);
    assert_eq!(decide.handoff_version, 1);
    assert_eq!(decide.expected_version, 6);
    let decided = run(port.decide_handoff(&decide)).expect("decide receipt");
    assert_eq!(decided.state, "completed");
    assert_eq!(decided.version, 7);
    assert_eq!(decided.handoff_id, prepared.handoff_id);
    let reopened = run(port.list_handoffs("project-1")).expect("reopened handoffs");
    assert_eq!(reopened.items.len(), 1);
    let found = find_handoff(&reopened, &prepared.handoff_id).expect("persisted handoff");
    assert_eq!(found.status, "accepted");
    assert_eq!(found.version, 2);
    assert_eq!(found.decided_by, "user-2");
    assert_eq!(found.decided_at, Some(1_768_435_200_000));
    assert_eq!(handoff_actions(found, Some("completed")), vec!["reopen"]);
    assert_eq!(handoff_label("reopen"), "Reopen");
    assert_eq!(
        pick_handoff(&reopened, &prepared.handoff_id),
        Pick::Show(prepared.handoff_id.clone())
    );
    let calls = calls.lock().expect("trip lock").clone();
    assert_eq!(calls.len(), 4);
    assert!(calls[0].0.contains(r#""action":"prepare-handoff""#));
    assert!(calls[0].0.contains(r#""recipientId":"user-2""#));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("proj-handoff-key-1"));
    assert_eq!(calls[1].0, "GET");
    assert!(calls[1].1.ends_with("/projects/project-1/handoffs"));
    assert!(calls[2].0.contains(r#""action":"accept-handoff""#));
    assert!(calls[2].0.contains(r#""handoffId":"project-handoff-proj-handoff-key-1""#));
    assert_eq!(header(&calls[2].2, "idempotency-key"), Some(dkey.as_str()));
    assert_eq!(calls[3].0, "GET");
    assert!(calls[3].1.ends_with("/projects/project-1/handoffs"));
}

#[test]
fn http_decide_handoff_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = decide_w();
    bad.action = "approve".to_owned();
    let err = run(port.decide_handoff(&bad)).expect_err("bad action must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Choose an action available for this handoff.".to_owned())
    );
    let mut bad = decide_w();
    bad.action = "prepare-handoff".to_owned();
    let err = run(port.decide_handoff(&bad)).expect_err("prepare via decide must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Choose an action available for this handoff.".to_owned())
    );
    let mut bad = decide_w();
    bad.reason = " no ".to_owned();
    let err = run(port.decide_handoff(&bad)).expect_err("short reason must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter a reason of 3 to 2000 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_decide_handoff_forbidden_conflict_and_replay_same_key() {
    let input = decide_w();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECT_HANDOFF_RECIPIENT_REQUIRED","message":"Only the named recipient can decide this handoff."}}"#,
    );
    let err = run(http(rec.clone()).decide_handoff(&input)).expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "Only the named recipient can decide this handoff.".to_owned()
        )
    );
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_HANDOFF_CHANGED","message":"This handoff changed. Reload and try again."}}"#,
    ))
    .decide_handoff(&input))
    .expect_err("conflict must fail");
    assert_eq!(
        err,
        ProjectsError::Conflict("This handoff changed. Reload and try again.".to_owned())
    );
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).decide_handoff(&input)).expect_err("lost reply must fail");
    assert!(retryable(&err));
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let body = handoff_body("handoff-1", "completed", 7);
    let rec = Rec::posting(200, "{}", 200, &body);
    let receipt = run(http(rec.clone()).decide_handoff(&input)).expect("retry receipt");
    assert_eq!(receipt.state, "completed");
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let bad = handoff_body("handoff-1", "active", 7);
    let err = run(http(Rec::posting(200, "{}", 200, &bad)).decide_handoff(&input))
        .expect_err("wrong receipt state must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("malformed handoff row in projects response".to_owned())
    );
}

fn assign_w() -> AssignTask {
    AssignTask {
        project_id: "project-1".to_owned(),
        expected_version: 5,
        task_id: "task-1".to_owned(),
        task_version: 2,
        milestone_id: "ms-1".to_owned(),
        milestone_version: 1,
        binding_version: 0,
        reason: "Assign the prepared task.".to_owned(),
        key: "proj-structure-assign-key-1".to_owned(),
    }
}

fn unassign_w() -> UnassignTask {
    UnassignTask {
        project_id: "project-1".to_owned(),
        expected_version: 6,
        task_id: "task-1".to_owned(),
        task_version: 2,
        binding_version: 1,
        reason: "Remove the finished task.".to_owned(),
        key: "proj-structure-unassign-key-1".to_owned(),
    }
}

fn link_w() -> LinkActual {
    LinkActual {
        project_id: "project-1".to_owned(),
        expected_version: 7,
        milestone_id: "ms-1".to_owned(),
        milestone_version: 1,
        source_kind: "work_log".to_owned(),
        source_id: "log-1".to_owned(),
        source_version: 2,
        reason: "Link the approved time.".to_owned(),
        key: "proj-structure-link-key-1".to_owned(),
    }
}

fn structure_keys_once(headers: &[(String, String)], key: &str) {
    let found: Vec<&(String, String)> = headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
        .collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].1, key);
}

#[test]
fn mock_structure_assign_unassign_link_and_sources() {
    let mock = Mock::sample();
    let logs = run(mock.list_work_logs("project-1")).expect("work log page");
    let allocs = run(mock.list_cost_allocations("project-1")).expect("cost page");
    let options = actual_options(&logs, &allocs);
    assert_eq!(
        options,
        vec![
            ActualOption {
                kind: "work_log",
                id: "log-1".to_owned(),
                version: 2,
            },
            ActualOption {
                kind: "cost_allocation",
                id: "alloc-1".to_owned(),
                version: 3,
            },
        ]
    );
    assert!(find_actual(&options, "work_log", "log-1").is_some());
    assert!(find_actual(&options, "work_log", "log-2").is_none());
    assert!(find_actual(&options, "cost_allocation", "alloc-2").is_none());
    assert_eq!(actual_label("work_log"), "Work log");
    assert_eq!(actual_label("cost_allocation"), "Cost allocation");
    let assigned = run(mock.assign_task(&assign_w())).expect("assign receipt");
    assert_eq!(assigned.id, "project-1");
    assert_eq!(assigned.version, 6);
    assert_eq!(assigned.status, "active");
    assert_eq!(assigned.task_id.as_deref(), Some("task-1"));
    assert_eq!(assigned.binding_version, Some(1));
    assert_eq!(assigned.actual_id, None);
    let removed = run(mock.unassign_task(&unassign_w())).expect("unassign receipt");
    assert_eq!(removed.version, 7);
    assert_eq!(removed.binding_version, Some(0));
    let linked = run(mock.link_actual(&link_w())).expect("link receipt");
    assert_eq!(linked.version, 8);
    assert_eq!(
        linked.actual_id.as_deref(),
        Some("project-package-actual-proj-structure-link-key-1")
    );
    assert_eq!(linked.task_id, None);
    let denied = Mock {
        fail: Some(ProjectsError::Forbidden(
            "The project owner manages work structure and handoff.".to_owned(),
        )),
        ..Mock::sample()
    };
    assert_eq!(
        run(denied.assign_task(&assign_w())).expect_err("denied assign must fail"),
        ProjectsError::Forbidden(
            "The project owner manages work structure and handoff.".to_owned()
        )
    );
}

#[test]
fn structure_drafts_build_and_reject_locally() {
    let milestone = sample_milestone("ms-1", "Foundation");
    let akey = assign_task_key("0123456789abcdef0123456789abcdef");
    assert_eq!(
        akey,
        "proj-structure-assign-0123456789abcdef0123456789abcdef"
    );
    let assign = assign_task_draft(
        "project-1",
        5,
        &milestone,
        "task-1",
        "2",
        "0",
        "Assign the prepared task.",
        &akey,
    )
    .expect("assign draft");
    assert_eq!(assign.milestone_id, "ms-1");
    assert_eq!(assign.milestone_version, 1);
    assert_eq!(assign.task_version, 2);
    assert_eq!(assign.binding_version, 0);
    assert_eq!(
        assign_task_draft(
            "project-1",
            5,
            &milestone,
            "",
            "2",
            "0",
            "Assign the prepared task.",
            &akey
        )
        .expect_err("missing task"),
        "Choose a task to assign."
    );
    assert_eq!(
        assign_task_draft(
            "project-1",
            5,
            &milestone,
            "task-1",
            "0",
            "0",
            "Assign the prepared task.",
            &akey
        )
        .expect_err("bad task version"),
        "Enter a task version of 1 or more."
    );
    assert_eq!(
        assign_task_draft(
            "project-1",
            5,
            &milestone,
            "task-1",
            "2",
            "-1",
            "Assign the prepared task.",
            &akey
        )
        .expect_err("bad binding version"),
        "Enter a binding version of 0 or more."
    );
    assert_eq!(
        assign_task_draft(
            "project-1",
            0,
            &milestone,
            "task-1",
            "2",
            "0",
            "Assign the prepared task.",
            &akey
        )
        .expect_err("bad project version"),
        "Reload the work breakdown and try again."
    );
    let ukey = unassign_task_key("0123456789abcdef0123456789abcdef");
    assert_eq!(
        ukey,
        "proj-structure-unassign-0123456789abcdef0123456789abcdef"
    );
    let unassign = unassign_task_draft(
        "project-1",
        6,
        &milestone,
        "task-1",
        "2",
        "1",
        "Remove the finished task.",
        &ukey,
    )
    .expect("unassign draft");
    assert_eq!(unassign.binding_version, 1);
    assert_eq!(
        unassign_task_draft(
            "project-1",
            6,
            &milestone,
            "task-1",
            "2",
            "0",
            "Remove the finished task.",
            &ukey
        )
        .expect_err("zero binding must fail"),
        "Enter a binding version of 1 or more."
    );
    let source = ActualOption {
        kind: "work_log",
        id: "log-1".to_owned(),
        version: 2,
    };
    let lkey = link_actual_key("0123456789abcdef0123456789abcdef");
    assert_eq!(
        lkey,
        "proj-structure-link-0123456789abcdef0123456789abcdef"
    );
    let link = link_actual_draft(
        "project-1",
        7,
        &milestone,
        &source,
        "Link the approved time.",
        &lkey,
    )
    .expect("link draft");
    assert_eq!(link.source_kind, "work_log");
    assert_eq!(link.source_id, "log-1");
    assert_eq!(link.source_version, 2);
    assert_eq!(
        link_actual_draft(
            "project-1",
            7,
            &milestone,
            &ActualOption {
                kind: "journal",
                id: "line-1".to_owned(),
                version: 1,
            },
            "Link the approved time.",
            &lkey
        )
        .expect_err("bad kind must fail"),
        "Choose an approved project time or cost source."
    );
    assert_eq!(
        link_actual_draft(
            "project-1",
            7,
            &milestone,
            &source,
            " no ",
            &lkey
        )
        .expect_err("short reason must fail"),
        "Enter a reason of 3 to 2000 characters."
    );
}

fn bind_w() -> BindAttachment {
    BindAttachment {
        set_id: "set-1".to_owned(),
        expected_target_version: 4,
        key: "proj-attach-bind-key-1".to_owned(),
    }
}

fn attach_page_body() -> String {
    r#"{"data":[{"id":"set-1","targetType":"project","targetId":"project-1","componentKind":"record","componentRef":null,"purposeKey":"handoff","expectedTargetVersion":4,"policyVersion":3,"classification":"internal","requiredCount":1,"maxFiles":10,"state":"draft","createdAt":1768435200000,"updatedAt":1768435200000,"links":[{"id":"link-1","sourceId":"source-1","filename":"site-photo.pdf","mediaType":"application/pdf","bytes":1234,"sourceState":"available","linkState":"draft","caption":null,"previewAvailable":true,"createdAt":1768435200000,"expiresAt":1769299200000,"boundAt":null},{"id":"link-2","sourceId":null,"filename":"scan.png","mediaType":"image/png","bytes":null,"sourceState":null,"linkState":"draft","caption":"Front scan","previewAvailable":false,"createdAt":1768435200000,"expiresAt":1769299200000,"boundAt":null}]}]}"#.to_owned()
}

fn bind_body(version: i64, status: &str) -> String {
    format!(
        r#"{{"data":{{"id":"source-1","version":{version},"status":"{status}","ownerVersion":{version},"attachmentSetId":"set-1","attachmentLinkId":"link-1","setId":"set-1","manifest":[{{"linkId":"link-1","sourceId":"source-1","purposeKey":"handoff","checksumSha256":"{}","mediaType":"application/pdf","bytes":1234}}]}}}}"#,
        "b".repeat(64)
    )
}

#[test]
fn mock_attachment_sets_pick_bindable_and_bind() {
    let mock = Mock::sample();
    let page = run(mock.list_attachment_sets("project-1")).expect("attachment page");
    let rows = attachment_set_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "draft");
    assert_eq!(
        pick_attachment_set(&page, "set-1"),
        Pick::Show("set-1".to_owned())
    );
    assert_eq!(
        pick_attachment_set(&page, "gone"),
        Pick::Missing("gone".to_owned())
    );
    let set = find_attachment_set(&page, "set-1").expect("set view");
    assert_eq!(set.links.len(), 2);
    assert_eq!(set.links[0].source_id.as_deref(), Some("source-1"));
    assert_eq!(set.links[1].source_id, None);
    assert!(set_bindable(set));
    let bound = sample_attachment_set("set-2", "bound", 5);
    assert!(!set_bindable(&bound));
    let receipt = run(mock.bind_attachment(&bind_w())).expect("bind receipt");
    assert_eq!(receipt.status, "bound");
    assert_eq!(receipt.version, 5);
    assert_eq!(receipt.attachment_set_id, "set-1");
    assert_eq!(receipt.attachment_link_id, "link-1");
    let empty = run(mock.list_attachment_sets("project-9")).expect("empty page");
    assert!(empty.items.is_empty());
    let mut denied = Mock::sample();
    denied.fail = Some(ProjectsError::Forbidden("No file access.".to_owned()));
    assert_eq!(
        run(denied.list_attachment_sets("project-1")).expect_err("denied list must fail"),
        ProjectsError::Forbidden("No file access.".to_owned())
    );
}

#[test]
fn bind_attachment_draft_builds_and_rejects_locally() {
    let draft_set = sample_attachment_set("set-1", "draft", 4);
    let key = bind_attachment_key("0123456789abcdef0123456789abcdef");
    assert_eq!(key, "proj-attach-bind-0123456789abcdef0123456789abcdef");
    let draft = bind_attachment_draft(&draft_set, &key).expect("bind draft");
    assert_eq!(draft.set_id, "set-1");
    assert_eq!(draft.expected_target_version, 4);
    assert_eq!(draft.key, key);
    let bound = sample_attachment_set("set-2", "bound", 5);
    assert_eq!(
        bind_attachment_draft(&bound, &key).expect_err("bound set must fail"),
        "Reload the attachment sets and try again."
    );
    assert_eq!(
        bind_attachment_draft(&draft_set, "short").expect_err("short key must fail"),
        "Reload the attachment sets and try again."
    );
}

#[test]
fn http_list_attachment_sets_parse_page_and_context() {
    let rec = Rec::new(200, &attach_page_body());
    let page = run(http(rec.clone()).list_attachment_sets("project-1"))
        .expect("attachment page");
    assert_eq!(page.items.len(), 1);
    let set = &page.items[0];
    assert_eq!(set.state, "draft");
    assert_eq!(set.expected_target_version, 4);
    assert_eq!(set.purpose_key, "handoff");
    assert_eq!(set.links.len(), 2);
    assert_eq!(set.links[0].filename, "site-photo.pdf");
    assert_eq!(set.links[0].bytes, Some(1234));
    assert_eq!(set.links[1].bytes, None);
    assert_eq!(set.links[1].caption.as_deref(), Some("Front scan"));
    assert!(!set.links[1].preview_available);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/attachment-sets"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    let empty = run(http(Rec::new(200, r#"{"data":[]}"#)).list_attachment_sets("project-1"))
        .expect("empty page");
    assert!(empty.items.is_empty());
}

#[test]
fn http_list_attachment_sets_malformed_and_forbidden_never_empty() {
    let bad_state = attach_page_body().replace(r#""state":"draft""#, r#""state":"lost""#);
    let err = run(http(Rec::new(200, &bad_state)).list_attachment_sets("project-1"))
        .expect_err("bad state must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed attachment set row in projects response".to_owned()
        )
    );
    let wrong_target = attach_page_body().replace("project-1", "project-9");
    let err = run(http(Rec::new(200, &wrong_target)).list_attachment_sets("project-1"))
        .expect_err("wrong target must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed attachment set row in projects response".to_owned()
        )
    );
    let err = run(http(Rec::new(
        403,
        r#"{"error":{"code":"PROJECTS_FORBIDDEN","message":"This project is not open to you."}}"#,
    ))
    .list_attachment_sets("project-1"))
    .expect_err("forbidden must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden("This project is not open to you.".to_owned())
    );
    let err = run(http(Rec::down("connection refused")).list_attachment_sets("project-1"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_bind_attachment_posts_and_reads_receipt() {
    let input = bind_w();
    let rec = Rec::posting(200, "{}", 200, &bind_body(5, "bound"));
    let receipt = run(http(rec.clone()).bind_attachment(&input)).expect("bind receipt");
    assert_eq!(receipt.id, "source-1");
    assert_eq!(receipt.version, 5);
    assert_eq!(receipt.owner_version, 5);
    assert_eq!(receipt.status, "bound");
    assert_eq!(receipt.attachment_set_id, "set-1");
    assert_eq!(receipt.attachment_link_id, "link-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""expectedTargetVersion":4"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/project-attachments/set-1/bind"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_bind_attachment_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = bind_w();
    bad.set_id = String::new();
    let err = run(port.bind_attachment(&bad)).expect_err("missing set must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the attachment sets and try again.".to_owned())
    );
    let mut bad = bind_w();
    bad.expected_target_version = 0;
    let err = run(port.bind_attachment(&bad)).expect_err("bad version must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the attachment sets and try again.".to_owned())
    );
    let mut bad = bind_w();
    bad.key = "short".to_owned();
    let err = run(port.bind_attachment(&bad)).expect_err("short key must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the attachment sets and try again.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_bind_attachment_forbidden_conflict_and_replay_same_key() {
    let input = bind_w();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECTS_FORBIDDEN","message":"Only a project member with file access can bind this set."}}"#,
    );
    let err = run(http(rec.clone()).bind_attachment(&input)).expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "Only a project member with file access can bind this set.".to_owned()
        )
    );
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"ATTACHMENT_SET_CHANGED","message":"The original file binding changed. Refresh before retrying."}}"#,
    ))
    .bind_attachment(&input))
    .expect_err("conflict must fail");
    assert_eq!(
        err,
        ProjectsError::Conflict(
            "The original file binding changed. Refresh before retrying.".to_owned()
        )
    );
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).bind_attachment(&input)).expect_err("lost reply must fail");
    assert!(retryable(&err));
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let rec = Rec::posting(200, "{}", 200, &bind_body(5, "bound"));
    let receipt = run(http(rec.clone()).bind_attachment(&input)).expect("retry receipt");
    assert_eq!(receipt.status, "bound");
    assert_eq!(receipt.version, 5);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(200, "{}", 200, &bind_body(9, "bound")))
        .bind_attachment(&input))
    .expect_err("wrong receipt version must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed attachment bind row in projects response".to_owned()
        )
    );
    let err = run(http(Rec::posting(200, "{}", 200, &bind_body(5, "draft")))
        .bind_attachment(&input))
    .expect_err("wrong receipt status must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed attachment bind row in projects response".to_owned()
        )
    );
}

#[derive(Clone)]
struct BytesRec {
    log: Arc<Mutex<Vec<(String, Vec<(String, String)>, Vec<u8>)>>>,
    reply: Arc<(u16, String)>,
}

impl BytesRec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new((status, body.to_owned())),
        }
    }

    fn calls(&self) -> Vec<(String, Vec<(String, String)>, Vec<u8>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl BytesTransport for BytesRec {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            url.to_owned(),
            headers.to_vec(),
            body.to_vec(),
        ));
        let (status, reply) = self.reply.as_ref();
        Ok(TransportResponse {
            status: *status,
            body: reply.clone(),
        })
    }
}

fn sample_upload_file() -> UploadFile {
    UploadFile {
        name: "site-photo.pdf".to_owned(),
        media_type: "application/pdf".to_owned(),
        bytes: Arc::new(vec![1, 2, 3, 4]),
    }
}

fn stage_set_w() -> CreateAttachmentSet {
    CreateAttachmentSet {
        target_type: "project".to_owned(),
        target_id: "project-1".to_owned(),
        component_kind: "record".to_owned(),
        component_ref: None,
        purpose_key: "handoff".to_owned(),
        expected_target_version: 2,
        key: "proj-attach-create-key-1".to_owned(),
    }
}

fn stage_set_body() -> String {
    r#"{"data":{"id":"set-new","targetType":"project","targetId":"project-1","componentKind":"record","componentRef":null,"purposeKey":"handoff","expectedTargetVersion":2,"policyVersion":3,"classification":"internal","requiredCount":1,"maxFiles":10,"state":"draft","createdAt":1768435200000,"updatedAt":1768435200000,"links":[]}}"#.to_owned()
}

fn stage_reserve_body() -> String {
    r#"{"data":{"uploadIntentId":"upload-9","attachmentLinkId":"link-9","uploadUrl":"/api/v1/holdings/acme/project-attachments/uploads/upload-9/content","expiresAt":1769299200000}}"#.to_owned()
}

fn stage_complete_body(replay: bool) -> String {
    format!(
        r#"{{"data":{{"uploadIntentId":"upload-9","attachmentLinkId":"link-9","attachmentSetId":"set-1","sourceId":"source-9","state":"quarantined","status":"scan_pending","scan":{{"attempts":1,"lastResult":null,"lastError":null,"signature":null,"definitionUpdatedAt":null,"scannedAt":null}},"replay":{replay}}}}}"#
    )
}

fn stage_status_body() -> String {
    r#"{"data":{"uploadIntentId":"upload-9","attachmentLinkId":"link-9","attachmentSetId":"set-1","sourceId":"source-9","sourceState":"available","linkState":"draft","status":"available","scan":{"attempts":2,"lastResult":"OK","lastError":null,"signature":"sig-1","definitionUpdatedAt":1768435200000,"scannedAt":1768435200000},"bindable":true,"scannedAt":1768435200000,"expiresAt":1769299200000}}"#.to_owned()
}

#[test]
fn mock_stage_flow_create_reserve_complete_status() {
    let mock = Mock::sample();
    let project = sample_project("project-1", "Alpha");
    let create_key = create_set_key("0123456789abcdef0123456789abcdef");
    assert_eq!(
        create_key,
        "proj-attach-create-0123456789abcdef0123456789abcdef"
    );
    let create = create_set_draft(&project, "handoff", " tender ", &create_key)
        .expect("create draft");
    assert_eq!(create.target_type, "project");
    assert_eq!(create.target_id, "project-1");
    assert_eq!(create.component_kind, "record");
    assert_eq!(create.component_ref.as_deref(), Some("tender"));
    assert_eq!(create.expected_target_version, 2);
    let set = run(mock.create_attachment_set(&create)).expect("created set");
    assert_eq!(set.id, "set-new");
    assert_eq!(set.state, "draft");
    assert_eq!(set.purpose_key, "handoff");
    assert!(set_bindable(&set));
    let existing = sample_attachment_set("set-1", "draft", 4);
    let file = sample_upload_file();
    let reserve_key = reserve_file_key("0123456789abcdef0123456789abcdef");
    let reserve = reserve_file_draft(&existing, &file, " Front scan ", &reserve_key)
        .expect("reserve draft");
    assert_eq!(reserve.set_id, "set-1");
    assert_eq!(reserve.filename, "site-photo.pdf");
    assert_eq!(reserve.bytes, 4);
    assert_eq!(reserve.caption.as_deref(), Some("Front scan"));
    let reservation = run(mock.reserve_attachment_file(&reserve)).expect("reserve receipt");
    assert_eq!(reservation.link_id, "link-new");
    assert!(reservation.upload_id.starts_with("upload-proj-attach-reserve-"));
    let complete = complete_upload_draft(&reservation, &file).expect("complete draft");
    assert_eq!(complete.upload_id, reservation.upload_id);
    assert_eq!(complete.bytes, vec![1, 2, 3, 4]);
    let done = run(mock.complete_attachment_upload(&complete)).expect("complete receipt");
    assert_eq!(done.status, "scan_pending");
    assert!(!done.replay);
    let status = run(mock.get_attachment_upload_status(&done.upload_id)).expect("status");
    assert!(status.bindable);
    let row = upload_status_row(&status);
    assert_eq!(row.title, "available");
    assert!(row.sub.contains("Ready to bind"));
    let mut denied = Mock::sample();
    denied.fail = Some(ProjectsError::Forbidden("No file access.".to_owned()));
    assert_eq!(
        run(denied.create_attachment_set(&create)).expect_err("denied create must fail"),
        ProjectsError::Forbidden("No file access.".to_owned())
    );
    assert_eq!(
        run(denied.reserve_attachment_file(&reserve)).expect_err("denied reserve must fail"),
        ProjectsError::Forbidden("No file access.".to_owned())
    );
}

#[test]
fn stage_drafts_reject_locally() {
    let project = sample_project("project-1", "Alpha");
    let key = create_set_key("0123456789abcdef0123456789abcdef");
    assert_eq!(
        create_set_draft(&project, "everything", "", &key).expect_err("bad purpose must fail"),
        "Choose a file purpose."
    );
    let mut stale = sample_project("project-1", "Alpha");
    stale.version = 0;
    assert_eq!(
        create_set_draft(&stale, "handoff", "", &key).expect_err("bad version must fail"),
        "Reload the project and try again."
    );
    assert_eq!(
        create_set_draft(&project, "handoff", &"x".repeat(181), &key)
            .expect_err("long context must fail"),
        "Review the file context."
    );
    let draft_set = sample_attachment_set("set-1", "draft", 4);
    let bound = sample_attachment_set("set-2", "bound", 5);
    let rkey = reserve_file_key("0123456789abcdef0123456789abcdef");
    let file = sample_upload_file();
    assert_eq!(
        reserve_file_draft(&bound, &file, "", &rkey).expect_err("bound set must fail"),
        "Reload the attachment sets and try again."
    );
    let mut wrong_media = sample_upload_file();
    wrong_media.media_type = "application/octet-stream".to_owned();
    assert!(!upload_file_ok(&wrong_media));
    assert_eq!(
        reserve_file_draft(&draft_set, &wrong_media, "", &rkey)
            .expect_err("wrong media must fail"),
        "Select a PDF or image between 1 byte and 10 MB."
    );
    let empty = UploadFile {
        bytes: Arc::new(Vec::new()),
        ..sample_upload_file()
    };
    assert!(!upload_file_ok(&empty));
    let reservation = ReserveReceipt {
        upload_id: String::new(),
        link_id: "link-9".to_owned(),
        upload_url: String::new(),
        expires_at: 1,
    };
    assert_eq!(
        complete_upload_draft(&reservation, &file).expect_err("missing upload must fail"),
        "Reload the upload and try again."
    );
}

#[test]
fn upload_media_type_and_file_rules() {
    assert_eq!(
        upload_media_type("photo.JPG", None).as_deref(),
        Some("image/jpeg")
    );
    assert_eq!(
        upload_media_type("notes.bin", Some("application/pdf")).as_deref(),
        Some("application/pdf")
    );
    assert_eq!(
        upload_media_type("scan.png", None).as_deref(),
        Some("image/png")
    );
    assert_eq!(
        upload_media_type("photo.webp", None).as_deref(),
        Some("image/webp")
    );
    assert_eq!(
        upload_media_type("report.pdf", None).as_deref(),
        Some("application/pdf")
    );
    assert_eq!(upload_media_type("archive.rar", None), None);
    assert_eq!(
        upload_media_type("photo.HEIC", None).as_deref(),
        Some("image/heic")
    );
    assert_eq!(
        upload_media_type("photo.heif", None).as_deref(),
        Some("image/heif")
    );
    assert_eq!(
        upload_media_type("photo.bin", Some("image/heif")).as_deref(),
        Some("image/heif")
    );
    assert_eq!(upload_media_type("sheet.xlsx", None), None);
    assert_eq!(upload_media_type("notes.txt", None), None);
    assert_eq!(upload_media_type("animation.gif", None), None);
    assert_eq!(upload_media_type("archive.zip", Some("application/zip")), None);
    assert_eq!(
        upload_media_type("report.docx", Some("application/msword")),
        None
    );
    assert!(upload_file_ok(&sample_upload_file()));
    let mut renamed = sample_upload_file();
    renamed.name = "photo.png".to_owned();
    renamed.media_type = "application/octet-stream".to_owned();
    assert!(!upload_file_ok(&renamed));
}

#[test]
fn http_create_attachment_set_posts_and_reads_receipt() {
    let input = stage_set_w();
    let rec = Rec::posting(200, "{}", 201, &stage_set_body());
    let set = run(http(rec.clone()).create_attachment_set(&input)).expect("created set");
    assert_eq!(set.id, "set-new");
    assert_eq!(set.state, "draft");
    assert_eq!(set.expected_target_version, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""targetType":"project""#));
    assert!(calls[0].0.contains(r#""expectedTargetVersion":2"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/project-attachments/attachment-sets"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_create_attachment_set_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 201, "{}");
    let port = http(rec.clone());
    let mut bad = stage_set_w();
    bad.purpose_key = "everything".to_owned();
    let err = run(port.create_attachment_set(&bad)).expect_err("bad purpose must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the project and try again.".to_owned())
    );
    let mut bad = stage_set_w();
    bad.component_kind = "folder".to_owned();
    let err = run(port.create_attachment_set(&bad)).expect_err("bad kind must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the project and try again.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_attachment_set_forbidden_and_malformed_never_succeed() {
    let input = stage_set_w();
    let err = run(http(Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECTS_FORBIDDEN","message":"Only a project member with file access can create file sets."}}"#,
    ))
    .create_attachment_set(&input))
    .expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "Only a project member with file access can create file sets.".to_owned()
        )
    );
    let wrong = stage_set_body().replace("project-1", "project-9");
    let err = run(http(Rec::posting(200, "{}", 201, &wrong)).create_attachment_set(&input))
        .expect_err("wrong target must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed attachment set row in projects response".to_owned()
        )
    );
}

#[test]
fn http_reserve_attachment_file_posts_and_replay_same_key() {
    let file = sample_upload_file();
    let set = sample_attachment_set("set-1", "draft", 4);
    let input = reserve_file_draft(
        &set,
        &file,
        "",
        &reserve_file_key("0123456789abcdef0123456789abcdef"),
    )
    .expect("reserve draft");
    let rec = Rec::posting(200, "{}", 201, &stage_reserve_body());
    let first = run(http(rec.clone()).reserve_attachment_file(&input)).expect("reserve receipt");
    assert_eq!(first.upload_id, "upload-9");
    assert_eq!(first.link_id, "link-9");
    assert_eq!(first.expires_at, 1_769_299_200_000);
    let second = run(http(rec.clone()).reserve_attachment_file(&input)).expect("replay receipt");
    assert_eq!(second, first);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/project-attachments/attachment-sets/set-1/files"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    assert_eq!(
        header(&calls[1].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_reserve_attachment_file_validates_and_forbidden() {
    let set = sample_attachment_set("set-1", "draft", 4);
    let rec = Rec::posting(200, "{}", 201, "{}");
    let port = http(rec.clone());
    let mut bad = reserve_file_draft(&set, &sample_upload_file(), "", "proj-attach-reserve-key-1")
        .expect("reserve draft");
    bad.bytes = 0;
    let err = run(port.reserve_attachment_file(&bad)).expect_err("empty file must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the file set and try again.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let good = reserve_file_draft(&set, &sample_upload_file(), "", "proj-attach-reserve-key-1")
        .expect("reserve draft");
    let err = run(http(Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECTS_FORBIDDEN","message":"Only the file set creator can stage files."}}"#,
    ))
    .reserve_attachment_file(&good))
    .expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "Only the file set creator can stage files.".to_owned()
        )
    );
}

#[test]
fn http_complete_attachment_upload_puts_bytes_and_replay() {
    let input = CompleteAttachmentUpload {
        upload_id: "upload-9".to_owned(),
        media_type: "application/pdf".to_owned(),
        bytes: vec![1, 2, 3, 4],
    };
    let bytes = BytesRec::new(202, &stage_complete_body(false));
    let port = http(Rec::new(200, "{}")).with_upload_transport(Arc::new(bytes.clone()));
    let receipt = run(port.complete_attachment_upload(&input)).expect("complete receipt");
    assert_eq!(receipt.upload_id, "upload-9");
    assert_eq!(receipt.link_id, "link-9");
    assert_eq!(receipt.set_id, "set-1");
    assert_eq!(receipt.source_id, "source-9");
    assert_eq!(receipt.status, "scan_pending");
    assert!(!receipt.replay);
    let calls = bytes.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].0,
        "http://127.0.0.1:4100/api/v1/holdings/acme/project-attachments/uploads/upload-9/content"
    );
    assert_eq!(calls[0].2, vec![1, 2, 3, 4]);
    assert_eq!(
        header(&calls[0].1, "content-type"),
        Some("application/pdf")
    );
    assert_ctx(&calls[0].1, "co1", Some("bkk"));
    let replay_bytes = BytesRec::new(202, &stage_complete_body(true));
    let replay_port = http(Rec::new(200, "{}")).with_upload_transport(Arc::new(replay_bytes));
    let replayed = run(replay_port.complete_attachment_upload(&input)).expect("replay receipt");
    assert!(replayed.replay);
    assert_eq!(replayed.source_id, "source-9");
}

#[test]
fn http_complete_attachment_upload_no_transport_fails_closed() {
    let input = CompleteAttachmentUpload {
        upload_id: "upload-9".to_owned(),
        media_type: "application/pdf".to_owned(),
        bytes: vec![1, 2, 3, 4],
    };
    let rec = Rec::new(202, &stage_complete_body(false));
    let err = run(http(rec.clone()).complete_attachment_upload(&input))
        .expect_err("missing transport must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("attachment upload is unavailable".to_owned())
    );
    assert!(rec.calls().is_empty());
    let bytes = BytesRec::new(202, &stage_complete_body(false));
    let port = http(Rec::new(200, "{}")).with_upload_transport(Arc::new(bytes.clone()));
    let empty = CompleteAttachmentUpload {
        bytes: Vec::new(),
        ..input
    };
    let err = run(port.complete_attachment_upload(&empty)).expect_err("empty bytes must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the upload and try again.".to_owned())
    );
    assert!(bytes.calls().is_empty());
}

#[test]
fn http_attachment_upload_status_reads_and_denied() {
    let rec = Rec::new(200, &stage_status_body());
    let status = run(http(rec.clone()).get_attachment_upload_status("upload-9"))
        .expect("upload status");
    assert_eq!(status.upload_id, "upload-9");
    assert_eq!(status.set_id, "set-1");
    assert_eq!(status.source_id.as_deref(), Some("source-9"));
    assert_eq!(status.status, "available");
    assert!(status.bindable);
    assert_eq!(status.link_state, "draft");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/project-attachments/uploads/upload-9/status"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    let err = run(http(Rec::new(
        403,
        r#"{"error":{"code":"PROJECTS_FORBIDDEN","message":"This upload is not open to you."}}"#,
    ))
    .get_attachment_upload_status("upload-9"))
    .expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden("This upload is not open to you.".to_owned())
    );
    let bad = stage_status_body().replace(r#""bindable":true"#, r#""bindable":"yes""#);
    let err = run(http(Rec::new(200, &bad)).get_attachment_upload_status("upload-9"))
        .expect_err("malformed bindable must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed attachment upload status row in projects response".to_owned()
        )
    );
}

#[test]
fn http_assign_task_posts_and_reads_receipt() {
    let input = assign_w();
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"project-1","version":6,"status":"active","taskId":"task-1","bindingVersion":1},"context":{}}"#,
    );
    let receipt = run(http(rec.clone()).assign_task(&input)).expect("assign receipt");
    assert_eq!(receipt.id, "project-1");
    assert_eq!(receipt.version, 6);
    assert_eq!(receipt.status, "active");
    assert_eq!(receipt.task_id.as_deref(), Some("task-1"));
    assert_eq!(receipt.binding_version, Some(1));
    assert_eq!(receipt.actual_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""action":"assign-task""#));
    assert!(calls[0].0.contains(r#""expectedVersion":5"#));
    assert!(calls[0].0.contains(r#""taskId":"task-1""#));
    assert!(calls[0].0.contains(r#""taskVersion":2"#));
    assert!(calls[0].0.contains(r#""milestoneId":"ms-1""#));
    assert!(calls[0].0.contains(r#""milestoneVersion":1"#));
    assert!(calls[0].0.contains(r#""bindingVersion":0"#));
    assert!(calls[0].0.contains(r#""reason":"Assign the prepared task.""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/structure"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    structure_keys_once(&calls[0].2, &input.key);
}

#[test]
fn http_assign_task_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = assign_w();
    bad.task_version = 0;
    let err = run(port.assign_task(&bad)).expect_err("bad task version must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid(
            "Review the selected task, work package, source and versions.".to_owned()
        )
    );
    let mut bad = assign_w();
    bad.binding_version = -1;
    let err = run(port.assign_task(&bad)).expect_err("bad binding must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid(
            "Review the selected task, work package, source and versions.".to_owned()
        )
    );
    let mut bad = assign_w();
    bad.task_id = String::new();
    let err = run(port.assign_task(&bad)).expect_err("missing task must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid(
            "Review the selected task, work package, source and versions.".to_owned()
        )
    );
    let mut bad = assign_w();
    bad.reason = " no ".to_owned();
    let err = run(port.assign_task(&bad)).expect_err("short reason must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter a reason of 3 to 2000 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_assign_task_forbidden_conflict_and_replay_same_key() {
    let input = assign_w();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"The project owner manages work structure and handoff."}}"#,
    );
    let err = run(http(rec.clone()).assign_task(&input)).expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "The project owner manages work structure and handoff.".to_owned()
        )
    );
    structure_keys_once(&rec.calls()[0].2, &input.key);
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"CONFLICT","message":"The project changed. Reload its current structure before continuing."}}"#,
    ))
    .assign_task(&input))
    .expect_err("conflict must fail");
    assert_eq!(
        err,
        ProjectsError::Conflict(
            "The project changed. Reload its current structure before continuing.".to_owned()
        )
    );
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).assign_task(&input)).expect_err("lost reply must fail");
    assert!(retryable(&err));
    structure_keys_once(&rec.calls()[0].2, &input.key);
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"project-1","version":6,"status":"active","taskId":"task-1","bindingVersion":1},"context":{}}"#,
    );
    let receipt = run(http(rec.clone()).assign_task(&input)).expect("replay receipt");
    assert_eq!(receipt.binding_version, Some(1));
    structure_keys_once(&rec.calls()[0].2, &input.key);
    let bad = r#"{"data":{"id":"project-1","version":6,"status":"active","taskId":"task-1","bindingVersion":2},"context":{}}"#;
    let err = run(http(Rec::posting(200, "{}", 200, bad)).assign_task(&input))
        .expect_err("wrong binding receipt must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("malformed structure row in projects response".to_owned())
    );
}

#[test]
fn http_unassign_task_posts_and_reads_receipt() {
    let input = unassign_w();
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"project-1","version":7,"status":"active","taskId":"task-1","bindingVersion":0},"context":{}}"#,
    );
    let receipt = run(http(rec.clone()).unassign_task(&input)).expect("unassign receipt");
    assert_eq!(receipt.version, 7);
    assert_eq!(receipt.task_id.as_deref(), Some("task-1"));
    assert_eq!(receipt.binding_version, Some(0));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"unassign-task""#));
    assert!(calls[0].0.contains(r#""expectedVersion":6"#));
    assert!(calls[0].0.contains(r#""taskId":"task-1""#));
    assert!(calls[0].0.contains(r#""bindingVersion":1"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/structure"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    structure_keys_once(&calls[0].2, &input.key);
}

#[test]
fn http_unassign_task_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = unassign_w();
    bad.binding_version = 0;
    let err = run(port.unassign_task(&bad)).expect_err("zero binding must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid(
            "Review the selected task, work package, source and versions.".to_owned()
        )
    );
    let mut bad = unassign_w();
    bad.expected_version = 0;
    let err = run(port.unassign_task(&bad)).expect_err("bad version must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid(
            "Review the selected task, work package, source and versions.".to_owned()
        )
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_unassign_task_forbidden_conflict_and_replay_same_key() {
    let input = unassign_w();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"The project owner manages work structure and handoff."}}"#,
    );
    let err = run(http(rec.clone()).unassign_task(&input)).expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "The project owner manages work structure and handoff.".to_owned()
        )
    );
    structure_keys_once(&rec.calls()[0].2, &input.key);
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"CONFLICT","message":"The project changed. Reload its current structure before continuing."}}"#,
    ))
    .unassign_task(&input))
    .expect_err("conflict must fail");
    assert_eq!(
        err,
        ProjectsError::Conflict(
            "The project changed. Reload its current structure before continuing.".to_owned()
        )
    );
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).unassign_task(&input)).expect_err("lost reply must fail");
    assert!(retryable(&err));
    structure_keys_once(&rec.calls()[0].2, &input.key);
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"project-1","version":7,"status":"active","taskId":"task-1","bindingVersion":0},"context":{}}"#,
    );
    let receipt = run(http(rec.clone()).unassign_task(&input)).expect("replay receipt");
    assert_eq!(receipt.binding_version, Some(0));
    structure_keys_once(&rec.calls()[0].2, &input.key);
    let bad = r#"{"data":{"id":"project-1","version":7,"status":"handoff_pending","taskId":"task-1","bindingVersion":0},"context":{}}"#;
    let err = run(http(Rec::posting(200, "{}", 200, bad)).unassign_task(&input))
        .expect_err("wrong receipt status must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("malformed structure row in projects response".to_owned())
    );
}

#[test]
fn http_link_actual_posts_and_reads_receipt() {
    let input = link_w();
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"project-1","version":8,"status":"active","actualId":"project-package-actual-proj-structure-link-key-1"},"context":{}}"#,
    );
    let receipt = run(http(rec.clone()).link_actual(&input)).expect("link receipt");
    assert_eq!(receipt.version, 8);
    assert_eq!(receipt.status, "active");
    assert_eq!(
        receipt.actual_id.as_deref(),
        Some("project-package-actual-proj-structure-link-key-1")
    );
    assert_eq!(receipt.task_id, None);
    assert_eq!(receipt.binding_version, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"link-actual""#));
    assert!(calls[0].0.contains(r#""expectedVersion":7"#));
    assert!(calls[0].0.contains(r#""milestoneId":"ms-1""#));
    assert!(calls[0].0.contains(r#""milestoneVersion":1"#));
    assert!(calls[0].0.contains(r#""sourceKind":"work_log""#));
    assert!(calls[0].0.contains(r#""sourceId":"log-1""#));
    assert!(calls[0].0.contains(r#""sourceVersion":2"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/structure"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    structure_keys_once(&calls[0].2, &input.key);
}

#[test]
fn http_link_actual_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = link_w();
    bad.source_kind = "journal".to_owned();
    let err = run(port.link_actual(&bad)).expect_err("bad kind must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid(
            "Choose an approved project time or cost source.".to_owned()
        )
    );
    let mut bad = link_w();
    bad.source_version = 0;
    let err = run(port.link_actual(&bad)).expect_err("bad source version must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid(
            "Review the selected task, work package, source and versions.".to_owned()
        )
    );
    let mut bad = link_w();
    bad.source_id = String::new();
    let err = run(port.link_actual(&bad)).expect_err("missing source must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid(
            "Review the selected task, work package, source and versions.".to_owned()
        )
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_link_actual_forbidden_conflict_and_replay_same_key() {
    let mut input = link_w();
    input.source_kind = "cost_allocation".to_owned();
    input.source_id = "alloc-1".to_owned();
    input.source_version = 3;
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"The finance.write permission is required for project cost actuals."}}"#,
    );
    let err = run(http(rec.clone()).link_actual(&input)).expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "The finance.write permission is required for project cost actuals.".to_owned()
        )
    );
    structure_keys_once(&rec.calls()[0].2, &input.key);
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_TIME_SOURCE_CHANGED","message":"Choose the current independently approved project time."}}"#,
    ))
    .link_actual(&link_w()))
    .expect_err("conflict must fail");
    assert_eq!(
        err,
        ProjectsError::Conflict(
            "Choose the current independently approved project time.".to_owned()
        )
    );
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).link_actual(&link_w())).expect_err("lost reply must fail");
    assert!(retryable(&err));
    structure_keys_once(&rec.calls()[0].2, &link_w().key);
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"project-1","version":8,"status":"active","actualId":"project-package-actual-proj-structure-link-key-1"},"context":{}}"#,
    );
    let receipt = run(http(rec.clone()).link_actual(&link_w())).expect("replay receipt");
    assert_eq!(
        receipt.actual_id.as_deref(),
        Some("project-package-actual-proj-structure-link-key-1")
    );
    structure_keys_once(&rec.calls()[0].2, &link_w().key);
    let bad = r#"{"data":{"id":"project-1","version":8,"status":"active","actualId":"project-package-actual-other"},"context":{}}"#;
    let err = run(http(Rec::posting(200, "{}", 200, bad)).link_actual(&link_w()))
        .expect_err("wrong actual receipt must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("malformed structure row in projects response".to_owned())
    );
}

fn revise_w() -> ReviseProjectTask {
    ReviseProjectTask {
        task_id: "task-1".to_owned(),
        project_id: "project-1".to_owned(),
        title: "Pour slab level two".to_owned(),
        description: "Site build".to_owned(),
        assignee_user_id: "user-2".to_owned(),
        due_at: Some("2026-01-20T00:00:00Z".to_owned()),
        start_approvers: Vec::new(),
        completion_approvers: Vec::new(),
        expected_version: 3,
        reason: String::new(),
        key: "proj-task-revise-nonce1234-v3".to_owned(),
    }
}

fn transition_w() -> TransitionProjectTask {
    TransitionProjectTask {
        task_id: "task-1".to_owned(),
        action: "complete".to_owned(),
        expected_version: 3,
        note: "Done".to_owned(),
        attachment_set_id: None,
        from_state: "in_progress".to_owned(),
        has_start_approvers: false,
        has_completion_approvers: false,
        key: "proj-task-move-nonce1234-v3".to_owned(),
    }
}

#[test]
fn http_revise_and_transition_reject_duplicate_receipt_keys() {
    let receipt = run(http(Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"task-1","state":"ready","version":4}}"#,
    ))
    .revise_project_task(&revise_w()))
    .expect("revise receipt");
    assert_eq!(receipt.id, "task-1");
    assert_eq!(receipt.state, "ready");
    assert_eq!(receipt.version, 4);
    let err = run(http(Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"task-1","state":"in_progress","state":"ready","version":4}}"#,
    ))
    .revise_project_task(&revise_w()))
    .expect_err("duplicate revise state must fail");
    assert_eq!(err, ProjectsError::Unavailable("duplicate key".to_owned()));
    let receipt = run(http(Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"task-1","state":"completed","version":4}}"#,
    ))
    .transition_project_task(&transition_w()))
    .expect("transition receipt");
    assert_eq!(receipt.id, "task-1");
    assert_eq!(receipt.state, "completed");
    assert_eq!(receipt.version, 4);
    let err = run(http(Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"task-2","id":"task-1","state":"completed","version":4}}"#,
    ))
    .transition_project_task(&transition_w()))
    .expect_err("duplicate completion id must fail");
    assert_eq!(err, ProjectsError::Unavailable("duplicate key".to_owned()));
}

fn task_detail_w(permitted: &[&str]) -> ProjectTaskDetail {
    let can_edit = permitted.iter().any(|seen| *seen == "edit")
        || permitted.iter().any(|seen| *seen == "revise");
    ProjectTaskDetail {
        task: ProjectTask {
            id: "task-1".to_owned(),
            title: "Pour slab".to_owned(),
            description: "Site build".to_owned(),
            creator_user_id: "user-1".to_owned(),
            assignee_user_id: "user-2".to_owned(),
            due_at: None,
            project_id: Some("project-1".to_owned()),
            state: "in_progress".to_owned(),
            version: 3,
            created_at: 1,
            updated_at: 1,
        },
        permitted_actions: permitted.iter().map(|seen| seen.to_string()).collect(),
        blocked_reason: None,
        can_decide: false,
        approval_state: "not_required".to_owned(),
        approval_phase: None,
        approval_blocked_reason: None,
        approval_steps: Vec::new(),
        has_start_approvers: false,
        has_completion_approvers: false,
        start_approvers: Vec::new(),
        completion_approvers: Vec::new(),
        active_delegation: None,
        options: if can_edit {
            TaskCreationOptions {
                people: vec![
                    TaskCreationPersonOption {
                        user_id: "user-1".to_owned(),
                        legal_name: "Ada Lovelace".to_owned(),
                        department_id: Some("dept-eng".to_owned()),
                        level_id: Some("level-senior".to_owned()),
                        level_name: None,
                    },
                    TaskCreationPersonOption {
                        user_id: "user-2".to_owned(),
                        legal_name: "Grace Hopper".to_owned(),
                        department_id: None,
                        level_id: None,
                        level_name: Some("Lead".to_owned()),
                    },
                    TaskCreationPersonOption {
                        user_id: "user-3".to_owned(),
                        legal_name: "Outside Staff".to_owned(),
                        department_id: Some("dept-eng".to_owned()),
                        level_id: None,
                        level_name: None,
                    },
                ],
                levels: vec![TaskCreationLevelOption {
                    id: "level-senior".to_owned(),
                    name: "Senior".to_owned(),
                    rank: 3,
                }],
                departments: vec![TaskCreationDepartmentOption {
                    id: "dept-eng".to_owned(),
                    display_name: "Engineering".to_owned(),
                }],
            }
        } else {
            TaskCreationOptions::default()
        },
    }
}

#[test]
fn http_task_transition_result_unknown_retries_with_same_key() {
    let detail = task_detail_w(&["complete", "cancel"]);
    let mut set = sample_attachment_set("set-1", "draft", 4);
    set.links[1].source_id = Some("source-2".to_owned());
    let key = transition_task_key("nonce1234", 3);
    let draft = transition_task_draft_with_evidence(&detail, "complete", "Done", Some(&set), &key)
        .expect("transition draft");
    assert_eq!(draft.action, "complete");
    assert_eq!(draft.attachment_set_id.as_deref(), Some("set-1"));
    let down = Rec::post_down("connection dropped mid-write");
    let err = run(http(down.clone()).transition_project_task(&draft))
        .expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection dropped mid-write".to_owned())
    );
    assert!(outcome_unknown(&err));
    let first = down.calls();
    assert_eq!(first.len(), 1);
    assert_eq!(
        header(&first[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"task-1","state":"completed","version":4}}"#,
    );
    let receipt = run(http(rec.clone()).transition_project_task(&draft)).expect("retry receipt");
    assert_eq!(receipt.id, "task-1");
    assert_eq!(receipt.state, "completed");
    assert_eq!(receipt.version, 4);
    let retry_calls = rec.calls();
    assert_eq!(retry_calls.len(), 1);
    assert_eq!(retry_calls[0].0, first[0].0);
    assert_eq!(
        header(&retry_calls[0].2, "idempotency-key"),
        Some(key.as_str())
    );
}

#[test]
fn task_detail_options_scope_edit_revise_and_nonmember_staff() {
    let edit = task_detail_w(&["edit"]);
    assert!(!edit.options.is_empty());
    let roster = assignee_options(&edit.options);
    assert_eq!(assignee_ids(&roster), vec!["user-1", "user-2", "user-3"]);
    assert_eq!(roster[0].label, "Ada Lovelace · Engineering · Senior");
    assert_eq!(roster[1].label, "Grace Hopper · Lead");
    assert_eq!(roster[2].label, "Outside Staff · Engineering");
    assert!(assignee_allowed(&roster, "user-3"));
    assert!(!assignee_allowed(&roster, "user-9"));
    let ids = assignee_ids(&roster);
    assert_eq!(edit_assignee_seed(&ids, "user-2"), "user-2");
    assert_eq!(edit_assignee_seed(&ids, "user-9"), "");
    assert!(edit_assignee_chosen(&ids, "user-3"));
    assert!(!edit_assignee_chosen(&ids, ""));
    let draft = update_task_draft(
        &edit,
        "Pour slab level two",
        "Site build",
        "user-3",
        "",
        "",
        "",
        &update_task_key("nonce1234", 3),
    )
    .expect("nonmember active staff assignee draft");
    assert_eq!(draft.assignee_user_id, "user-3");
    assert_eq!(draft.task_id, "task-1");
    assert_eq!(draft.project_id, "project-1");
    assert_eq!(draft.expected_version, 3);
    let err = update_task_draft(
        &edit,
        "Pour slab level two",
        "Site build",
        "",
        "",
        "",
        "",
        &update_task_key("nonce1234", 3),
    )
    .expect_err("edit without a chosen assignee must fail");
    assert_eq!(err, EDIT_ASSIGNEE_PLACEHOLDER);
    let revise = task_detail_w(&["revise"]);
    assert_eq!(revise.options, edit.options);
    let denied = task_detail_w(&["complete", "cancel"]);
    assert!(denied.options.is_empty());
    assert!(assignee_options(&denied.options).is_empty());
    assert_eq!(edit_assignee_seed(&[], "user-2"), "");
    assert!(!edit_assignee_chosen(&[], "user-2"));
    let err = update_task_draft(
        &denied,
        "Pour slab level two",
        "Site build",
        "user-3",
        "",
        "",
        "",
        &update_task_key("nonce1234", 3),
    )
    .expect_err("unauthorized edit must fail");
    assert_eq!(err, "This task cannot be edited from here.".to_owned());
}

fn graph_body() -> String {
    let task1 = r#"{"id":"task-1","title":"Pour slab","state":"ready","version":2,"assignee_user_id":"user-1","milestone_id":"ms-1","binding_version":3}"#;
    let task2 = r#"{"id":"task-2","title":"Order steel","state":"draft","version":1,"assignee_user_id":"user-2","milestone_id":null,"binding_version":null}"#;
    format!(
        r#"{{"data":{{"project":{{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000}},"packages":[{{"id":"ms-1","company_id":"co1","project_id":"project-1","parent_milestone_id":null,"ordinal_position":1,"title":"Foundation","description":"Pour slab","due_at":1768435200000,"owner_user_id":"user-1","owner_name":"Ada","state":"planned","is_overdue":true,"version":1,"created_by":"user-1","completed_at":null,"created_at":1768435200000,"updated_at":1768435200000,"depends_on_ids":["ms-0"],"depends_on_titles":["Site prep"],"blocked_by_titles":[],"blocked_by_count":0,"wbs":"1","depth":0,"tasks":[{task1}],"approvedMinutes":125,"costByCurrency":{{"THB":"7501"}}}}],"tasks":[{task1},{task2}],"actuals":[{{"id":"ga-1","milestone_id":"ms-1","source_kind":"work_log","source_id":"log-1","source_version":2,"minutes":125,"amount_minor":null,"currency":null,"user_id":"user-1","current_source_version":2,"source_state":"approved","journal_status":null,"journal_id":null}},{{"id":"ga-2","milestone_id":"ms-1","source_kind":"cost_allocation","source_id":"alloc-1","source_version":3,"minutes":null,"amount_minor":7501,"currency":"THB","user_id":"user-2","current_source_version":3,"source_state":"approved","journal_status":"posted","journal_id":"journal-1"}}],"edges":[{{"from":"ms-1","to":"task-1","kind":"task"}}],"unassignedTasks":[{task2}],"canReadCosts":true,"isProjectOwner":true,"totals":{{"approvedMinutes":125,"costByCurrency":{{"THB":"7501"}}}}}},"context":{{}}}}"#
    )
}

#[test]
fn mock_graph_populated_rows_totals_and_cost_gate() {
    let mock = Mock::sample();
    let graph = run(mock.get_project_graph("project-1"))
        .expect("graph read")
        .expect("some graph");
    let rows = graph_package_rows(&graph);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "1 Foundation");
    assert_eq!(rows[0].sub, "planned · Ada · 2026-01-15 · 1 tasks");
    assert_eq!(
        pick_graph_package(&graph, "ms-1"),
        Pick::Show("ms-1".to_owned())
    );
    assert_eq!(pick_graph_package(&graph, "gone"), Pick::Missing("gone".to_owned()));
    assert!(find_graph_package(&graph, "ms-1").is_some());
    assert_eq!(graph_task_row(&graph.tasks[1]).title, "Order steel");
    assert_eq!(graph.unassigned_tasks[0].id, "task-2");
    assert_eq!(graph_totals_line(&graph), "125 approved minutes · THB 7501");
    assert_eq!(graph_cost_line(&graph.totals.cost_by_currency), "THB 7501");
    assert_eq!(graph_visible_actuals(&graph).len(), 2);
    assert_eq!(graph_actual_row(&graph.actuals[0]).sub, "125 minutes · approved");
    assert_eq!(graph_actual_row(&graph.actuals[1]).sub, "THB · 7501 · approved");
    let edges = graph_edge_rows(&graph);
    assert_eq!(edges[0].title, "Foundation includes task Pour slab");
    assert_eq!(edges[0].sub, "task");
    assert_eq!(graph_edge_label("requires"), "requires");
    assert_eq!(wbs_milestone_sub(&graph.packages[0].milestone), "planned · Ada · 2026-01-15");
    let absent = run(mock.get_project_graph("gone")).expect("missing graph");
    assert_eq!(absent, None);
    let mut denied = graph.clone();
    denied.can_read_costs = false;
    assert_eq!(graph_totals_line(&denied), "125 approved minutes");
    let visible = graph_visible_actuals(&denied);
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].source_kind, "work_log");
}

#[test]
fn mock_graph_denied_never_empty_or_missing() {
    let mut mock = Mock::sample();
    mock.fail = Some(ProjectsError::Forbidden("No access".to_owned()));
    let err = run(mock.get_project_graph("project-1")).expect_err("denied graph must fail");
    assert_eq!(err, ProjectsError::Forbidden("No access".to_owned()));
}

#[test]
fn http_get_project_graph_parse_and_context() {
    let rec = Rec::new(200, &graph_body());
    let port = http(rec.clone());
    let graph = run(port.get_project_graph("project-1"))
        .expect("graph")
        .expect("some graph");
    assert_eq!(graph.project.title, "Alpha");
    assert_eq!(graph.packages[0].milestone.depends_on, vec!["Site prep".to_owned()]);
    assert!(graph.packages[0].milestone.overdue);
    assert_eq!(graph.tasks.len(), 2);
    assert_eq!(graph.actuals[1].currency.as_deref(), Some("THB"));
    assert_eq!(graph.totals.cost_by_currency, vec![("THB".to_owned(), 7501)]);
    assert!(graph.is_project_owner);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/graph"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(calls[0].0, "GET");
}

#[test]
fn http_get_project_graph_validation_never_yields_graph() {
    let bad_totals = graph_body().replace(
        r#""totals":{"approvedMinutes":125"#,
        r#""totals":{"approvedMinutes":999"#,
    );
    let err = run(http(Rec::new(200, &bad_totals)).get_project_graph("project-1"))
        .expect_err("totals mismatch must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("malformed project graph row in projects response".to_owned())
    );
    let bad_edge = graph_body().replace(r#""kind":"task""#, r#""kind":"blocks""#);
    let err = run(http(Rec::new(200, &bad_edge)).get_project_graph("project-1"))
        .expect_err("unknown edge kind must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("malformed project graph row in projects response".to_owned())
    );
    let bad_cost = graph_body().replace(r#""THB":"7501""#, r#""thb":"7501""#);
    let err = run(http(Rec::new(200, &bad_cost)).get_project_graph("project-1"))
        .expect_err("lowercase currency must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("malformed project graph row in projects response".to_owned())
    );
    let rec = Rec::new(200, &graph_body());
    let err = run(http(rec.clone()).get_project_graph("")).expect_err("empty id must fail");
    assert_eq!(err, ProjectsError::Invalid("project id is required".to_owned()));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_get_project_graph_forbidden_and_missing_never_empty() {
    let err = run(http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ))
    .get_project_graph("project-1"))
    .expect_err("forbidden must fail");
    assert_eq!(err, ProjectsError::Forbidden("No access".to_owned()));
    let missing = run(http(Rec::new(
        404,
        r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
    ))
    .get_project_graph("gone"))
    .expect("specific missing read");
    assert_eq!(missing, None);
    let err = run(http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ))
    .get_project_graph("gone"))
    .expect_err("generic 404 must fail");
    assert_eq!(err, ProjectsError::Unavailable("Not found.".to_owned()));
    let err = run(http(Rec::down("connection refused")).get_project_graph("project-1"))
        .expect_err("transport down must fail");
    assert_eq!(err, ProjectsError::Unavailable("connection refused".to_owned()));
}

#[test]
fn task_creation_hidden_for_denied_and_stale_project() {
    let template = r#"{"data":{"project":{"id":"ID","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000},"can_create":CAN,"reason":REASON,"options":{"people":[],"levels":[],"departments":[]}}}"#;
    let body = |id: &str, can_create: bool, reason: &str| {
        template
            .replace("ID", id)
            .replace("CAN", &can_create.to_string())
            .replace("REASON", reason)
    };
    let empty_page: Result<ProjectTaskPage, ProjectsError> =
        Ok(ProjectTaskPage { items: Vec::new() });
    let denied_record: Result<Option<Project>, ProjectsError> =
        Err(ProjectsError::Forbidden("No access".to_owned()));
    assert!(!tasks_visible(
        "project-1",
        Some(&denied_record),
        Some(&empty_page)
    ));
    let stale_record: Result<Option<Project>, ProjectsError> =
        Ok(Some(sample_project("project-2", "Beta")));
    assert!(!tasks_visible(
        "project-1",
        Some(&stale_record),
        Some(&empty_page)
    ));
    let denied: Result<TaskCreationWorkspace, ProjectsError> = run(
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        ))
        .get_project_task_creation_workspace("project-1"),
    );
    assert_eq!(
        denied,
        Err(ProjectsError::Forbidden("No access".to_owned()))
    );
    assert!(!task_create_allowed(Some(&denied)));
    assert_eq!(task_create_denied_reason(Some(&denied)), None);
    assert!(!section_fail_visible(Some(&denied)));
    let missing: Result<TaskCreationWorkspace, ProjectsError> = run(
        http(Rec::new(
            404,
            r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
        ))
        .get_project_task_creation_workspace("gone"),
    );
    assert_eq!(missing, Err(ProjectsError::NotFound));
    assert!(!task_create_allowed(Some(&missing)));
    assert!(!section_fail_visible(Some(&missing)));
    let refused: Result<TaskCreationWorkspace, ProjectsError> = run(
        http(Rec::new(
            200,
            &body("project-1", false, r#""New tasks are unavailable.""#),
        ))
        .get_project_task_creation_workspace("project-1"),
    );
    let refused_ok = refused.expect("refused workspace");
    assert!(!refused_ok.can_create);
    assert_eq!(refused_ok.project.id, "project-1");
    let refused: Result<TaskCreationWorkspace, ProjectsError> = Ok(refused_ok);
    assert!(!task_create_allowed(Some(&refused)));
    assert_eq!(
        task_create_denied_reason(Some(&refused)).as_deref(),
        Some("New tasks are unavailable.")
    );
    let stale: Result<TaskCreationWorkspace, ProjectsError> = run(
        http(Rec::new(200, &body("project-2", true, "null")))
            .get_project_task_creation_workspace("project-1"),
    );
    assert_eq!(
        stale,
        Err(ProjectsError::Unavailable(
            "malformed project row in projects response".to_owned()
        ))
    );
    assert!(!task_create_allowed(Some(&stale)));
    assert!(section_fail_visible(Some(&stale)));
    let rec = Rec::new(200, &body("project-1", true, "null"));
    let allowed_ok = run(http(rec.clone()).get_project_task_creation_workspace("project-1"))
        .expect("allowed workspace");
    assert!(allowed_ok.can_create);
    assert_eq!(allowed_ok.project.id, "project-1");
    let allowed: Result<TaskCreationWorkspace, ProjectsError> = Ok(allowed_ok);
    assert!(task_create_allowed(Some(&allowed)));
    assert_eq!(task_create_denied_reason(Some(&allowed)), None);
    let ok_record: Result<Option<Project>, ProjectsError> =
        Ok(Some(sample_project("project-1", "Alpha")));
    assert!(tasks_visible(
        "project-1",
        Some(&ok_record),
        Some(&empty_page)
    ));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/task-creation"
    );
}
