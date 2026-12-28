use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_service_product_ui::port::{
    Agreement, AgreementAsset, AgreementNode, AgreementReceipt, AgreementReviewAction,
    AgreementWorkspace, Card, CardAct, CollabPage, CollabReceipt, CustomerConfirmation,
    CustomerCurrency, CustomerPreparation, CustomerReference, DispatchAction, DispatchRoster,
    Exception, ExceptionAction, ExceptionDetail, ExceptionPage, Fut, HttpServicePort,
    InitialCountAction, InitialCountAllocation, InitialCountAssignReceipt, InitialCountBranch,
    InitialCountDecision, InitialCountFlow, InitialCountFlowPerson, InitialCountFlowStep,
    InitialCountProduct, InitialCountReadiness, InitialCountReceipt, InitialCountRecord,
    InitialCountSelection, InitialCountWarehouse, InitialCountWorkspace, Job, JobDetail, JobPage,
    OpenContext, PartsAccount, PartsChart, PartsMapping, PartsReceipt, PartsSetup, Person,
    Policy, Relation, RequestReceipt, Reservation, SalesIdentity, ServiceError, ServicePort,
    Support, SupportDetail,
};
use erpx_service_product_ui::screens::{
    account_choices, actions_for, agreement_actions, agreement_assets, agreement_branches,
    agreement_create_open, agreement_currency_of, agreement_departments, agreement_draft_ok,
    agreement_minor_of, agreement_review_draft_ok, agreement_review_open, agreement_row,
    card_actions, card_row, card_source_href, CompleteDraft, CompleteSubmit, complete_replay_held,
    complete_submit_of, completion_draft_ok, completion_draft_survives_reload, completion_open,
    customer_create_open, customer_draft_ok,
    customer_terms_of,
    customer_unavailable_text, error_line, exception_actions_for, exception_rows,
    existing_draft_ok, initial_action_ok, initial_actions, initial_allocation_ok,
    initial_assign_ok, initial_assign_open, initial_attachment_ids, initial_lot_total,
    initial_prepare_ok, initial_prepare_open, initial_selection_reviewed, initial_unavailable_text,
    job_rows, minor_label, parts_configure_open, parts_confirm_open, parts_draft_ok,
    parts_unavailable_text, quantity_milli_of, record_link_of, RecordLink, relation_row,
    request_draft_ok, request_open,
    request_scheduled_of, reserve_draft_ok, reserve_open, retryable, scope_key, spare_choices,
    stamp, visit_replay_held, visit_submit_of, VisitDraft, VisitSubmit,
    warranty_bps_of,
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

struct Mock {
    jobs: Vec<Job>,
    exceptions: Vec<Exception>,
    people: Vec<Person>,
    policies: Vec<Policy>,
    supports: Vec<SupportDetail>,
    relations: Vec<Relation>,
    cards: Vec<Card>,
    preparation: CustomerPreparation,
    parts_setup: PartsSetup,
    initial_workspace: InitialCountWorkspace,
    initial_flow: InitialCountFlow,
    agreement_workspace: AgreementWorkspace,
    can_write: bool,
    can_review: bool,
    fail: Option<ServiceError>,
}

const CUSTOMER_CONTEXT_KEY: &str =
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn parts_accounts() -> Vec<PartsAccount> {
    [
        ("acc-rec", "1100", "Receivables", "asset", "receivable"),
        ("acc-pay", "2100", "Payables", "liability", "payable"),
        ("acc-rev", "4100", "Revenue", "revenue", "none"),
        ("acc-inv", "1200", "Inventory", "asset", "none"),
        ("acc-clr", "2200", "Receipt clearing", "liability", "none"),
        ("acc-cogs", "5100", "Cost of goods sold", "expense", "none"),
        ("acc-intax", "1300", "Input tax", "asset", "none"),
        ("acc-outtax", "2300", "Output tax", "liability", "none"),
        ("acc-cash", "1000", "Bank", "asset", "bank"),
    ]
    .iter()
    .map(|(id, code, name, category, control)| PartsAccount {
        id: (*id).to_owned(),
        chart_id: "chart1".to_owned(),
        code: (*code).to_owned(),
        name: (*name).to_owned(),
        category: (*category).to_owned(),
        currency: "THB".to_owned(),
        control_kind: (*control).to_owned(),
    })
    .collect()
}

fn parts_mapping_sample() -> PartsMapping {
    PartsMapping {
        chart_id: "chart1".to_owned(),
        currency: "THB".to_owned(),
        receivable_account_id: "acc-rec".to_owned(),
        payable_account_id: "acc-pay".to_owned(),
        revenue_account_id: "acc-rev".to_owned(),
        inventory_account_id: "acc-inv".to_owned(),
        clearing_account_id: "acc-clr".to_owned(),
        cogs_account_id: "acc-cogs".to_owned(),
        input_tax_account_id: "acc-intax".to_owned(),
        output_tax_account_id: "acc-outtax".to_owned(),
        cash_account_id: "acc-cash".to_owned(),
    }
}

fn parts_setup_unavailable() -> PartsSetup {
    PartsSetup {
        company_id: "co1".to_owned(),
        available: false,
        schema_available: false,
        configured: None,
        source_ready: false,
        version: None,
        can_configure: false,
        can_confirm_existing: false,
        context_key: None,
        configuration: None,
        charts: Vec::new(),
        accounts: Vec::new(),
        expected_sales_defaults: None,
        approved_sales_defaults: None,
        unavailable_reason: Some("authority-required".to_owned()),
    }
}

fn parts_setup_sample() -> PartsSetup {
    PartsSetup {
        company_id: "co1".to_owned(),
        available: true,
        schema_available: true,
        configured: Some(false),
        source_ready: false,
        version: Some(0),
        can_configure: true,
        can_confirm_existing: false,
        context_key: Some(CUSTOMER_CONTEXT_KEY.to_owned()),
        configuration: None,
        charts: vec![PartsChart {
            id: "chart1".to_owned(),
            name: "Main Chart".to_owned(),
            base_currency: "THB".to_owned(),
        }],
        accounts: parts_accounts(),
        expected_sales_defaults: None,
        approved_sales_defaults: None,
        unavailable_reason: None,
    }
}

fn initial_record_sample() -> InitialCountRecord {
    InitialCountRecord {
        id: "count-1".to_owned(),
        number: "CNT-1".to_owned(),
        status: "draft".to_owned(),
        version: 1,
        count_date: "2026-01-15".to_owned(),
        reason: "First physical count".to_owned(),
        warehouse_id: "wh1".to_owned(),
        warehouse_name: "Main Warehouse".to_owned(),
        product_id: "prod1".to_owned(),
        sku: "SKU-1".to_owned(),
        product_name: "Spare Part".to_owned(),
        unit: "pcs".to_owned(),
        tracking_mode: "none".to_owned(),
        counted_quantity: "12.500".to_owned(),
        counted_value: "12500".to_owned(),
        unit_cost: Some("10.00".to_owned()),
        lots: Vec::new(),
        journal_id: None,
        can_submit: true,
        can_approve: false,
        can_post: false,
        can_reject: false,
        can_cancel: true,
        decisions: vec![InitialCountDecision {
            action: "prepare".to_owned(),
            reason: None,
            actor_name: "Preparer One".to_owned(),
            created_at: 1_700_000_000_000,
        }],
    }
}

fn initial_count_products() -> Vec<InitialCountProduct> {
    vec![
        InitialCountProduct {
            id: "prod1".to_owned(),
            sku: "SKU-1".to_owned(),
            name: "Spare Part".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
        },
        InitialCountProduct {
            id: "prod2".to_owned(),
            sku: "SKU-2".to_owned(),
            name: "Lot Part".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "lot".to_owned(),
        },
    ]
}

fn initial_workspace_sample() -> InitialCountWorkspace {
    InitialCountWorkspace {
        company_id: "co1".to_owned(),
        available: true,
        currency: Some("THB".to_owned()),
        document_currency: Some("THB".to_owned()),
        context_key: Some(CUSTOMER_CONTEXT_KEY.to_owned()),
        unavailable_reason: None,
        can_prepare: true,
        can_create_warehouse: false,
        can_create_product: false,
        selection: InitialCountSelection {
            warehouse_id: Some("wh1".to_owned()),
            product_id: Some("prod1".to_owned()),
            count_date: Some("2026-01-15".to_owned()),
        },
        readiness: InitialCountReadiness {
            schema_available: true,
            posting_configured: true,
            variance_account_available: true,
            posting_period_available: true,
        },
        branches: vec![InitialCountBranch {
            id: "br1".to_owned(),
            name: "Bangkok".to_owned(),
        }],
        warehouses: vec![InitialCountWarehouse {
            id: "wh1".to_owned(),
            name: "Main Warehouse".to_owned(),
            branch_id: "br1".to_owned(),
        }],
        products: initial_count_products(),
        record: None,
    }
}

fn initial_workspace_unavailable() -> InitialCountWorkspace {
    InitialCountWorkspace {
        company_id: "co1".to_owned(),
        available: false,
        currency: None,
        document_currency: None,
        context_key: None,
        unavailable_reason: Some("stock-authority-required".to_owned()),
        can_prepare: false,
        can_create_warehouse: false,
        can_create_product: false,
        selection: InitialCountSelection {
            warehouse_id: None,
            product_id: None,
            count_date: None,
        },
        readiness: InitialCountReadiness {
            schema_available: false,
            posting_configured: false,
            variance_account_available: false,
            posting_period_available: false,
        },
        branches: Vec::new(),
        warehouses: Vec::new(),
        products: Vec::new(),
        record: None,
    }
}

fn initial_flow_sample() -> InitialCountFlow {
    let preparer = InitialCountFlowPerson {
        user_id: "prep1".to_owned(),
        name: "Preparer One".to_owned(),
        team_id: None,
        team_name: "Stock".to_owned(),
    };
    let reviewer = InitialCountFlowPerson {
        user_id: "rev1".to_owned(),
        name: "Reviewer One".to_owned(),
        team_id: None,
        team_name: "Stock".to_owned(),
    };
    InitialCountFlow {
        record_id: "count-1".to_owned(),
        record_version: 1,
        version: 0,
        defaults_revision: 0,
        state: "draft".to_owned(),
        steps: vec![
            InitialCountFlowStep {
                key: "draft".to_owned(),
                action: "Prepare count".to_owned(),
                role: "preparer".to_owned(),
                allowed_roles: vec!["stock-preparer".to_owned()],
                team_name: "Stock".to_owned(),
                primary: Some(preparer.clone()),
                candidates: vec![preparer],
                status: "current".to_owned(),
                blocker: None,
            },
            InitialCountFlowStep {
                key: "submitted".to_owned(),
                action: "Review count".to_owned(),
                role: "reviewer".to_owned(),
                allowed_roles: vec!["stock-reviewer".to_owned()],
                team_name: "Stock".to_owned(),
                primary: None,
                candidates: vec![reviewer],
                status: "upcoming".to_owned(),
                blocker: None,
            },
        ],
        current: None,
        next: None,
        can_act: true,
        can_manage: true,
        blocker: None,
        history: Vec::new(),
    }
}

fn agreement_sample(id: &str, status: &str, version: i64) -> Agreement {
    Agreement {
        id: id.to_owned(),
        title: "Annual compressor cover".to_owned(),
        status: status.to_owned(),
        version,
        customer_id: "party-existing".to_owned(),
        customer_name: "Existing Co".to_owned(),
        branch_id: "br1".to_owned(),
        department_id: None,
        asset_id: None,
        asset_code: None,
        start_date: "2026-01-01".to_owned(),
        end_date: "2026-12-31".to_owned(),
        currency: "THB".to_owned(),
        visit_rate_minor: 150_000,
        warranty_discount_bps: 500,
        can_review: true,
        can_activate: status == "draft",
        can_reject: status == "draft",
        can_retire: status == "active",
        can_request: status == "active",
    }
}

fn agreement_workspace_sample() -> AgreementWorkspace {
    AgreementWorkspace {
        workspace_key: "wk-agreements-1".to_owned(),
        can_create_agreement: true,
        can_use_asset_references: true,
        scope_branch_id: Some("br1".to_owned()),
        scope_department_id: None,
        agreements: vec![
            agreement_sample("agr-draft", "draft", 1),
            agreement_sample("agr-active", "active", 2),
            agreement_sample("agr-rejected", "rejected", 2),
        ],
        customers: vec![CustomerReference {
            id: "party-existing".to_owned(),
            code: String::new(),
            name: "Existing Co".to_owned(),
            currency: "THB".to_owned(),
        }],
        nodes: vec![
            AgreementNode {
                id: "br1".to_owned(),
                kind: "branch".to_owned(),
                display_name: "Bangkok".to_owned(),
                branch_id: "br1".to_owned(),
            },
            AgreementNode {
                id: "br2".to_owned(),
                kind: "branch".to_owned(),
                display_name: "Chiang Mai".to_owned(),
                branch_id: "br2".to_owned(),
            },
            AgreementNode {
                id: "dept1".to_owned(),
                kind: "department".to_owned(),
                display_name: "Field Team".to_owned(),
                branch_id: "br1".to_owned(),
            },
        ],
        assets: vec![AgreementAsset {
            id: "asset1".to_owned(),
            code: "CMP-1".to_owned(),
            name: "Compressor".to_owned(),
            version: 3,
            branch_id: "br1".to_owned(),
            department_id: None,
        }],
    }
}

impl Mock {
    fn sample() -> Self {
        Self {
            jobs: vec![
                Job {
                    id: "job1".to_owned(),
                    issue: "Compressor fault".to_owned(),
                    site: "Plant 2".to_owned(),
                    status: "open".to_owned(),
                    technician: "tech1".to_owned(),
                    scheduled_at: Some(1_700_003_600_000),
                    version: 3,
                    exception_reason: String::new(),
                    can_work: true,
                    can_release_billing: false,
                },
                Job {
                    id: "job2".to_owned(),
                    issue: String::new(),
                    site: "Depot".to_owned(),
                    status: "assigned".to_owned(),
                    technician: "tech2".to_owned(),
                    scheduled_at: None,
                    version: 1,
                    exception_reason: "late".to_owned(),
                    can_work: false,
                    can_release_billing: false,
                },
            ],
            exceptions: vec![Exception {
                id: "exc1".to_owned(),
                title: "Visit overdue".to_owned(),
                issue: "No visit recorded".to_owned(),
                status: "open".to_owned(),
                priority: "high".to_owned(),
                area: "field_service".to_owned(),
                source_id: "job1".to_owned(),
                version: 2,
                resolved_by: None,
            }],
            people: vec![Person {
                id: "tech1".to_owned(),
                name: "Tech One".to_owned(),
            }],
            policies: vec![Policy {
                id: "pol1".to_owned(),
                name: "Field response".to_owned(),
                area: "field".to_owned(),
                version: 2,
            }],
            supports: vec![SupportDetail {
                support: Support {
                    id: "t1".to_owned(),
                    title: "Gate locked".to_owned(),
                    issue: "Gate locked on arrival".to_owned(),
                    status: "open".to_owned(),
                    source_kind: "field_service".to_owned(),
                    version: 2,
                },
                managed_in_field_service: true,
                history: vec![serde_json::json!({"event": "opened"})],
            }],
            relations: vec![Relation {
                id: "rel1".to_owned(),
                source_type: "field_service_order".to_owned(),
                source_id: "job1".to_owned(),
                target_type: "support_ticket".to_owned(),
                target_id: "t1".to_owned(),
                relation: "related".to_owned(),
                status: "active".to_owned(),
                version: 1,
            }],
            cards: vec![Card {
                id: "card1".to_owned(),
                title: "Confirm site access".to_owned(),
                status: "open".to_owned(),
                source_id: "job1".to_owned(),
                source_title: "Compressor fault".to_owned(),
                source_href: "/field-service/job1".to_owned(),
                owner_id: "tech1".to_owned(),
                owner_name: Some("Tech One".to_owned()),
                owner_eligible: true,
                due_at: 1_800_000_000_000,
                version: 2,
                completion_evidence: None,
            }],
            preparation: CustomerPreparation {
                company_id: "co1".to_owned(),
                available: true,
                context_key: Some(CUSTOMER_CONTEXT_KEY.to_owned()),
                can_create: true,
                currencies: vec![
                    CustomerCurrency {
                        code: "THB".to_owned(),
                        name: "Thai baht".to_owned(),
                    },
                    CustomerCurrency {
                        code: "USD".to_owned(),
                        name: "US dollar".to_owned(),
                    },
                ],
                customers: vec![CustomerReference {
                    id: "party-existing".to_owned(),
                    code: "CO-EXIST".to_owned(),
                    name: "Existing Co".to_owned(),
                    currency: "THB".to_owned(),
                }],
                unavailable_reason: None,
            },
            parts_setup: parts_setup_sample(),
            initial_workspace: {
                let mut workspace = initial_workspace_sample();
                workspace.record = Some(initial_record_sample());
                workspace.can_prepare = false;
                workspace.context_key = None;
                workspace
            },
            initial_flow: initial_flow_sample(),
            agreement_workspace: agreement_workspace_sample(),
            can_write: true,
            can_review: true,
            fail: None,
        }
    }
}

impl ServicePort for Mock {
    fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage> {
        let page = JobPage {
            items: self.jobs.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_job<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Job>> {
        let found = self.jobs.iter().find(|job| job.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage> {
        let page = ExceptionPage {
            items: self.exceptions.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_exception<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Exception>> {
        let found = self.exceptions.iter().find(|exc| exc.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_job_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<JobDetail>> {
        let found = self.jobs.iter().find(|job| job.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found.map(|job| JobDetail {
                    job,
                    can_use_parts: true,
                    can_edit_visit_files: false,
                    parts: Vec::new(),
                    consumptions: Vec::new(),
                    history: Vec::new(),
                    stock: Vec::new(),
                    lots: Vec::new(),
                    billing: None,
                })),
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn complete_visit<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        _labor_minutes: i64,
        _evidence: &'a str,
        _customer_confirmation: &'a str,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Job> {
        let found = self.jobs.iter().find(|job| job.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match found {
                    Some(mut job) => {
                        job.status = "completed".to_owned();
                        job.version = expected_version + 1;
                        Ok(job)
                    }
                    None => Err(ServiceError::NotFound),
                },
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn reserve_part<'a>(
        &'a self,
        id: &'a str,
        _expected_version: i64,
        warehouse_id: &'a str,
        product_id: &'a str,
        quantity_milli: i64,
        expires_at: i64,
        _reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Reservation> {
        let reservation = Reservation {
            id: format!("field-part-{key}"),
            order_id: id.to_owned(),
            warehouse_id: warehouse_id.to_owned(),
            product_id: product_id.to_owned(),
            quantity_milli,
            consumed_milli: 0,
            released_milli: 0,
            expires_at,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(reservation),
            }
        })
    }

    fn dispatch_roster<'a>(&'a self) -> Fut<'a, DispatchRoster> {
        let roster = DispatchRoster {
            people: self.people.clone(),
            can_write: self.can_write,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(roster),
            }
        })
    }

    fn get_exception_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ExceptionDetail>> {
        let found = self.exceptions.iter().find(|exc| exc.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found.map(|exception| {
                    let source = serde_json::json!({
                        "kind": "field_service_order",
                        "id": exception.source_id,
                    });
                    ExceptionDetail {
                        exception,
                        owner_id: None,
                        policy_id: None,
                        actor_id: None,
                        can_write: false,
                        can_review: false,
                        history: Vec::new(),
                        source,
                    }
                })),
            }
        })
    }

    fn get_support<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SupportDetail>> {
        let found = self
            .supports
            .iter()
            .find(|detail| detail.support.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn open_context<'a>(&'a self) -> Fut<'a, OpenContext> {
        let ctx = OpenContext {
            policies: self.policies.clone(),
            people: self.people.clone(),
            can_write: self.can_write,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(ctx),
            }
        })
    }

    fn list_collaboration<'a>(&'a self) -> Fut<'a, CollabPage> {
        let page = CollabPage {
            relations: self.relations.clone(),
            cards: self.cards.clone(),
            people: self.people.clone(),
            can_write: self.can_write,
            can_review: self.can_review,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_relation<'a>(
        &'a self,
        source_type: &'a str,
        source_id: &'a str,
        target_type: &'a str,
        target_id: &'a str,
        relation: &'a str,
        _reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        let receipt = CollabReceipt {
            id: format!("record-relation-{key}"),
            version: 1,
            status: "active".to_owned(),
        };
        let _ = (source_type, source_id, target_type, target_id, relation);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn remove_relation<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        let receipt = CollabReceipt {
            id: id.to_owned(),
            version: expected_version + 1,
            status: "removed".to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_card<'a>(
        &'a self,
        _source_id: &'a str,
        _title: &'a str,
        _owner_id: &'a str,
        _due_at: i64,
        _reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        let receipt = CollabReceipt {
            id: format!("action-card-{key}"),
            version: 1,
            status: "open".to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn change_card<'a>(
        &'a self,
        id: &'a str,
        action: CardAct,
        expected_version: i64,
        _owner_id: Option<&'a str>,
        _due_at: Option<i64>,
        _evidence: Option<&'a str>,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        let receipt = CollabReceipt {
            id: id.to_owned(),
            version: expected_version + 1,
            status: action.receipt_status().to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn get_customer_preparation<'a>(&'a self) -> Fut<'a, CustomerPreparation> {
        let preparation = self.preparation.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(preparation),
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_customer<'a>(
        &'a self,
        _expected_version: i64,
        _context_key: &'a str,
        code: &'a str,
        name: &'a str,
        currency: &'a str,
        _tax_registration: Option<&'a str>,
        _payment_terms_days: i64,
        _credit_limit: &'a str,
        key: &'a str,
    ) -> Fut<'a, CustomerConfirmation> {
        let confirmation = CustomerConfirmation {
            command_id: key.to_owned(),
            company_id: "co1".to_owned(),
            id: format!("party-{key}"),
            status: "active".to_owned(),
            code: code.to_owned(),
            name: name.to_owned(),
            currency: currency.to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(confirmation),
            }
        })
    }

    fn get_parts_setup<'a>(&'a self) -> Fut<'a, PartsSetup> {
        let setup = self.parts_setup.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(setup),
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn configure_parts_setup<'a>(
        &'a self,
        _expected_version: i64,
        _context_key: &'a str,
        _mapping: &'a PartsMapping,
        _reason: &'a str,
        _expected_sales_defaults: Option<&'a SalesIdentity>,
        _key: &'a str,
    ) -> Fut<'a, PartsReceipt> {
        let receipt = PartsReceipt {
            id: self.parts_setup.company_id.clone(),
            status: "configured".to_owned(),
            version: 1,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn confirm_parts_setup<'a>(
        &'a self,
        _expected_version: i64,
        _context_key: &'a str,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, PartsReceipt> {
        let receipt = PartsReceipt {
            id: self.parts_setup.company_id.clone(),
            status: "confirmed-existing".to_owned(),
            version: 1,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn get_initial_count<'a>(
        &'a self,
        _warehouse_id: Option<&'a str>,
        _product_id: Option<&'a str>,
        _count_date: Option<&'a str>,
    ) -> Fut<'a, InitialCountWorkspace> {
        let workspace = self.initial_workspace.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(workspace),
            }
        })
    }

    fn get_initial_count_record<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, InitialCountWorkspace> {
        let workspace = match &self.initial_workspace.record {
            Some(record) if record.id == id => self.initial_workspace.clone(),
            _ => initial_workspace_unavailable(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(workspace),
            }
        })
    }

    fn get_initial_count_flow<'a>(&'a self, id: &'a str) -> Fut<'a, InitialCountFlow> {
        let flow = if self.initial_flow.record_id == id {
            Ok(self.initial_flow.clone())
        } else {
            Err(ServiceError::NotFound)
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => flow,
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_initial_count<'a>(
        &'a self,
        _expected_version: i64,
        _context_key: &'a str,
        _warehouse_id: &'a str,
        _product_id: &'a str,
        _count_date: &'a str,
        _reason: &'a str,
        _counted_quantity: &'a str,
        _unit_cost: Option<&'a str>,
        _allocations: &'a [InitialCountAllocation],
        key: &'a str,
    ) -> Fut<'a, InitialCountReceipt> {
        let receipt = InitialCountReceipt {
            id: format!("count-{key}"),
            status: "draft".to_owned(),
            version: 1,
            journal_id: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn initial_count_action<'a>(
        &'a self,
        id: &'a str,
        action: InitialCountAction,
        expected_version: i64,
        _reason: Option<&'a str>,
        _attachment_set_ids: &'a [String],
        _key: &'a str,
    ) -> Fut<'a, InitialCountReceipt> {
        let receipt = InitialCountReceipt {
            id: id.to_owned(),
            status: action.receipt_status().to_owned(),
            version: expected_version + 1,
            journal_id: if action == InitialCountAction::Post {
                Some("journal-1".to_owned())
            } else {
                None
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

    #[allow(clippy::too_many_arguments)]
    fn assign_initial_count<'a>(
        &'a self,
        id: &'a str,
        _step_key: &'a str,
        _user_id: &'a str,
        expected_version: i64,
        _record_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, InitialCountAssignReceipt> {
        let receipt = InitialCountAssignReceipt {
            id: id.to_owned(),
            version: if expected_version == 0 {
                2
            } else {
                expected_version + 1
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

    fn get_agreement_workspace<'a>(&'a self) -> Fut<'a, AgreementWorkspace> {
        let workspace = self.agreement_workspace.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(workspace),
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_agreement<'a>(
        &'a self,
        _branch_id: &'a str,
        _department_id: Option<&'a str>,
        _customer_id: &'a str,
        _asset_id: Option<&'a str>,
        _title: &'a str,
        _start_date: &'a str,
        _end_date: &'a str,
        _currency: &'a str,
        _visit_rate_minor: i64,
        _warranty_discount_bps: i64,
        key: &'a str,
    ) -> Fut<'a, AgreementReceipt> {
        let receipt = AgreementReceipt {
            id: format!("service-agreement-{key}"),
            status: "draft".to_owned(),
            version: 1,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn agreement_review<'a>(
        &'a self,
        id: &'a str,
        action: AgreementReviewAction,
        expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, AgreementReceipt> {
        let receipt = AgreementReceipt {
            id: id.to_owned(),
            status: action.receipt_status().to_owned(),
            version: expected_version + 1,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }
}

#[test]
fn mock_list_then_by_id_record() {
    let mock = Mock::sample();
    let page = run(mock.list_jobs()).expect("job page");
    let rows = job_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Compressor fault");
    assert_eq!(rows[0].sub, "Plant 2 · tech1");
    assert_eq!(rows[0].tag, "open");
    assert_eq!(rows[1].title, "");
    let found = run(mock.get_job("job1")).expect("job read");
    assert_eq!(found.map(|job| job.site), Some("Plant 2".to_owned()));
    let second = run(mock.get_job_detail("job2")).expect("job detail read");
    assert_eq!(second.map(|detail| detail.job.id), Some("job2".to_owned()));
    let absent = run(mock.get_job("gone")).expect("missing read");
    assert_eq!(absent, None);
    assert_eq!(
        run(mock.get_job_detail("gone")).expect("missing detail"),
        None
    );
}

#[test]
fn mock_exception_list_then_by_id_record() {
    let mock = Mock::sample();
    let page = run(mock.list_exceptions()).expect("exception page");
    let rows = exception_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Visit overdue");
    assert_eq!(rows[0].sub, "No visit recorded · field_service · open");
    assert_eq!(rows[0].tag, "high");
    let found = run(mock.get_exception("exc1")).expect("exception read");
    assert_eq!(found.map(|exc| exc.source_id), Some("job1".to_owned()));
    let detail = run(mock.get_exception_detail("exc1")).expect("exception detail read");
    assert_eq!(
        detail.map(|detail| detail.exception.id),
        Some("exc1".to_owned())
    );
    assert_eq!(run(mock.get_exception("nope")).expect("missing read"), None);
    assert_eq!(
        run(mock.get_exception_detail("nope")).expect("missing detail"),
        None
    );
}

#[test]
fn empty_pages_have_no_rows() {
    let jobs = JobPage { items: Vec::new() };
    let exceptions = ExceptionPage { items: Vec::new() };
    assert!(job_rows(&jobs).is_empty());
    assert!(exception_rows(&exceptions).is_empty());
    let mock = Mock {
        jobs: Vec::new(),
        exceptions: Vec::new(),
        people: Vec::new(),
        policies: Vec::new(),
        supports: Vec::new(),
        relations: Vec::new(),
        cards: Vec::new(),
        preparation: CustomerPreparation {
            company_id: "co1".to_owned(),
            available: false,
            context_key: None,
            can_create: false,
            currencies: Vec::new(),
            customers: Vec::new(),
            unavailable_reason: Some("authority-required".to_owned()),
        },
        parts_setup: parts_setup_unavailable(),
        agreement_workspace: agreement_workspace_sample(),
        initial_workspace: initial_workspace_unavailable(),
        initial_flow: initial_flow_sample(),
        can_write: false,
        can_review: false,
        fail: None,
    };
    assert_eq!(run(mock.get_job("x")).expect("missing read"), None);
    assert_eq!(run(mock.get_exception("x")).expect("missing read"), None);
    assert_eq!(run(mock.get_support("x")).expect("missing read"), None);
}

#[test]
fn stamp_formats_schedule() {
    assert_eq!(stamp(&Some(1_700_003_600_000)), "2023-11-14T23:13:20");
    assert_eq!(stamp(&None), "—");
    assert_eq!(stamp(&Some(0)), "—");
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&ServiceError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&ServiceError::Unauthorized));
    assert!(error_line(&ServiceError::Forbidden).contains("don't have permission"));
    assert!(!error_line(&ServiceError::Forbidden).contains("Sign-in required"));
    assert!(!retryable(&ServiceError::Forbidden));
    assert_eq!(
        error_line(&ServiceError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&ServiceError::NotFound));
    assert_eq!(
        error_line(&ServiceError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&ServiceError::Unavailable("down".to_owned())));
    assert!(!retryable(&ServiceError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(ServiceError::Unavailable("down".to_owned()));
    let err = run(mock.list_jobs()).expect_err("page must fail");
    assert_eq!(err, ServiceError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpServicePort<Rec> {
    HttpServicePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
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
fn http_list_jobs_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"agreements":[],"orders":[],"customers":[],"assets":[],"tickets":[],"people":[],"nodes":[],"referenceScope":{},"workspaceKey":"k","canWrite":true,"canCreateAgreement":false,"canCreateOrder":false,"canUseParts":false,"canUseAssetReferences":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_jobs()).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/workspace"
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
fn http_list_jobs_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"orders":[{"id":"job1","version":3,"status":"open","technician_id":"tech1","created_by":"u1","updated_at":1700000000000,"scheduled_at":1700003600000,"technician_eligible":1,"can_review":0,"can_work":1,"can_release_billing":0,"issue":"Compressor fault","site":"Plant 2","exception_reason":null}]},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_jobs()).expect("page");
    assert_eq!(page.items.len(), 1);
    let job = &page.items[0];
    assert_eq!(job.id, "job1");
    assert_eq!(job.issue, "Compressor fault");
    assert_eq!(job.site, "Plant 2");
    assert_eq!(job.status, "open");
    assert_eq!(job.technician, "tech1");
    assert_eq!(job.scheduled_at, Some(1_700_003_600_000));
    assert_eq!(job.version, 3);
    assert_eq!(job.exception_reason, "");
    assert!(job.can_work);
}

#[test]
fn http_list_jobs_can_work_defaults_fail_closed() {
    let rec = Rec::new(
        200,
        r#"{"data":{"orders":[{"id":"job1","version":3,"status":"open","technician_id":"tech1","issue":"No flag","site":"Plant 2","scheduled_at":null,"exception_reason":null},{"id":"job2","version":1,"status":"open","technician_id":"tech2","issue":"Zero flag","site":"Depot","scheduled_at":null,"exception_reason":null,"can_work":0}]},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_jobs()).expect("page");
    assert_eq!(page.items.len(), 2);
    assert!(!page.items[0].can_work);
    assert!(!page.items[1].can_work);
}

#[test]
fn http_list_jobs_can_release_billing_defaults_fail_closed() {
    let rec = Rec::new(
        200,
        r#"{"data":{"orders":[{"id":"job1","version":5,"status":"completed","technician_id":"tech1","issue":"No flag","site":"Plant 2","scheduled_at":null,"exception_reason":null},{"id":"job2","version":5,"status":"completed","technician_id":"tech2","issue":"Zero flag","site":"Depot","scheduled_at":null,"exception_reason":null,"can_release_billing":0},{"id":"job3","version":5,"status":"completed","technician_id":"tech3","issue":"One flag","site":"Yard","scheduled_at":null,"exception_reason":null,"can_release_billing":1},{"id":"job4","version":5,"status":"completed","technician_id":"tech4","issue":"Bool flag","site":"Port","scheduled_at":null,"exception_reason":null,"can_release_billing":true}]},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_jobs()).expect("page");
    assert_eq!(page.items.len(), 4);
    assert!(!page.items[0].can_release_billing);
    assert!(!page.items[1].can_release_billing);
    assert!(page.items[2].can_release_billing);
    assert!(page.items[3].can_release_billing);
}

#[test]
fn http_exception_detail_actor_and_resolver() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"awaiting_review","source_id":"job1","version":4,"owner_id":"user1","policy_id":"pol1","resolved_by":"user2"},"source":{"kind":"field_service_order","id":"job1"},"history":[],"canWrite":true,"canReview":true,"actorId":"user2"},"context":{}}"#,
    );
    let port = http(rec);
    let detail = run(port.get_exception_detail("exc1"))
        .expect("detail")
        .expect("some detail");
    assert_eq!(detail.actor_id.as_deref(), Some("user2"));
    assert_eq!(detail.exception.resolved_by.as_deref(), Some("user2"));
    assert_eq!(detail.owner_id.as_deref(), Some("user1"));
}

#[test]
fn http_list_exceptions_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"exceptions":[{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","source_id":"job1","version":2}],"actorId":"u1","canWrite":true,"canReview":false,"summary":{"active":1,"awaitingReview":0,"escalated":0,"overdue":0,"byArea":{}}},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_exceptions()).expect("page");
    assert_eq!(page.items.len(), 1);
    let exc = &page.items[0];
    assert_eq!(exc.title, "Visit overdue");
    assert_eq!(exc.priority, "high");
    assert_eq!(exc.source_id, "job1");
    assert_eq!(exc.version, 2);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations"
    );
}

#[test]
fn http_get_job_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"order":{"id":"job1","version":3,"status":"open","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"canUseParts":false,"billing":null},"context":{"companyId":"co1"}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_job("job1")).expect("job");
    let job = got.expect("some job");
    assert_eq!(job.issue, "Compressor fault");
    assert_eq!(job.technician, "tech1");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/orders/job1/detail"
    );
}

#[test]
fn http_get_exception_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","source_id":"job1","version":2,"owner_id":"user1","policy_id":"pol1"},"source":{"kind":"field_service_order","id":"job1"},"history":[],"canWrite":true,"canReview":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_exception("exc1")).expect("exception");
    let exc = got.expect("some exception");
    assert_eq!(exc.title, "Visit overdue");
    assert_eq!(exc.version, 2);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations/exc1"
    );
}

#[test]
fn http_unauthenticated_and_forbidden_map_to_errors() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_jobs()).expect_err("must be unauthorized");
    assert_eq!(err, ServiceError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_exception("exc1")).expect_err("must be forbidden");
    assert_eq!(err, ServiceError::Forbidden);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"FIELD_SERVICE_ORDER_NOT_FOUND","message":"Service order not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_job("job9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"OPERATIONS_EXCEPTION_NOT_FOUND","message":"Exception not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_exception("exc9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_exceptions()).expect_err("list 404 must fail");
    assert_eq!(err, ServiceError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_exceptions()).expect_err("must be unavailable");
    assert_eq!(
        err,
        ServiceError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"FIELD_SERVICE_READ_UNAVAILABLE","message":"The Service workspace could not be read."}}"#,
    ));
    let err = run(port.list_jobs()).expect_err("must be unavailable");
    assert_eq!(
        err,
        ServiceError::Unavailable("The Service workspace could not be read.".to_owned())
    );
}

#[test]
fn http_generic_404_detail_is_error_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_job("job9")).expect_err("generic 404 must fail"),
        ServiceError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"FIELD_SERVICE_ORDER_NOT_FOUND","message":"Service order not found in this scope."}}"#,
    ));
    assert_eq!(
        run(port.get_exception("exc9")).expect_err("foreign code must fail"),
        ServiceError::NotFound
    );
    let port = http(Rec::new(404, r#"{"error":{"message":"gone"}}"#));
    assert_eq!(
        run(port.get_exception("exc9")).expect_err("codeless 404 must fail"),
        ServiceError::NotFound
    );
}

#[test]
fn http_denied_and_invalid_details_stay_errors() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"denied"}}"#,
    ));
    assert_eq!(
        run(port.get_job("job1")).expect_err("denied job must fail"),
        ServiceError::Forbidden
    );
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"FIELD_SERVICE_WORKSPACE_DETAIL_INVALID","message":"bad request"}}"#,
    ));
    assert_eq!(
        run(port.get_exception("exc1")).expect_err("invalid exception must fail"),
        ServiceError::Invalid("bad request".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_job("job1")).expect_err("transport must fail"),
        ServiceError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.list_jobs()).expect_err("denied list must fail"),
        ServiceError::Forbidden
    );
}

#[test]
fn http_list_jobs_malformed_is_unavailable() {
    let job = r#"{"id":"job1","version":3,"status":"open","technician_id":"tech1","scheduled_at":1700003600000,"issue":"Compressor fault","site":"Plant 2","exception_reason":null}"#;
    let cases = [
        r#"{"data":{}}"#.to_owned(),
        r#"{"data":{"items":[]}}"#.to_owned(),
        r#"{"data":{"orders":{}}}"#.to_owned(),
        r#"{"data":[]}"#.to_owned(),
        format!(
            r#"{{"data":{{"orders":[{{"id":"job1","version":3,"state":"open","technician_id":"tech1","scheduled_at":1700003600000,"issue":"Compressor fault","site":"Plant 2","exception_reason":null}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"orders":[{{"id":"job1","version":3,"status":"open","technicianId":"tech1","scheduled_at":1700003600000,"issue":"Compressor fault","site":"Plant 2","exception_reason":null}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"orders":[{{"id":"job1","version":3,"status":"open","technician_id":"tech1","scheduledAt":1700003600000,"issue":"Compressor fault","site":"Plant 2","exception_reason":null}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"orders":[{{"id":"job1","version":3,"status":"open","technician_id":"tech1","scheduled_at":1700003600000,"issue":"Compressor fault","site":"Plant 2","exceptionReason":null}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"orders":[{{"id":"job1","version":"3","status":"open","technician_id":"tech1","scheduled_at":1700003600000,"issue":"Compressor fault","site":"Plant 2","exception_reason":null}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"orders":[{{"id":"","version":3,"status":"open","technician_id":"tech1","scheduled_at":1700003600000,"issue":"Compressor fault","site":"Plant 2","exception_reason":null}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"orders":[{{"id":"job1","version":3,"status":"open","technician_id":"tech1","scheduled_at":"soon","issue":"Compressor fault","site":"Plant 2","exception_reason":null}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"orders":[{job},{{"id":"job2","version":1,"status":"open","technician_id":"tech2","scheduled_at":null,"site":"Depot","exception_reason":null}}]}}}}"#
        ),
    ];
    for body in cases {
        let port = http(Rec::new(200, &body));
        let err = run(port.list_jobs()).expect_err("malformed job list must fail");
        assert!(
            matches!(err, ServiceError::Unavailable(_)),
            "{body} gave {err:?}"
        );
    }
}

#[test]
fn http_list_exceptions_malformed_is_unavailable() {
    let cases = [
        r#"{"data":{}}"#,
        r#"{"data":{"items":[]}}"#,
        r#"{"data":{"exceptions":{}}}"#,
        r#"{"data":{"exceptions":[{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","state":"open","source_id":"job1","version":2}]}}"#,
        r#"{"data":{"exceptions":[{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","sourceId":"job1","version":2}]}}"#,
        r#"{"data":{"exceptions":[{"id":"exc1","title":"","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","source_id":"job1","version":2}]}}"#,
        r#"{"data":{"exceptions":[{"id":"exc1","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","source_id":"job1","version":2}]}}"#,
        r#"{"data":{"exceptions":[{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","source_id":"job1"}]}}"#,
        r#"{"data":{"exceptions":[{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":7,"status":"open","source_id":"job1","version":2}]}}"#,
    ];
    for body in cases {
        let port = http(Rec::new(200, body));
        let err = run(port.list_exceptions()).expect_err("malformed exception list must fail");
        assert!(
            matches!(err, ServiceError::Unavailable(_)),
            "{body} gave {err:?}"
        );
    }
}

#[test]
fn http_get_job_malformed_is_unavailable() {
    let order = r#"{"id":"job1","version":3,"status":"open","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null}"#;
    let tail = r#""spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null"#;
    let cases = [
        r#"{"data":{}}"#.to_owned(),
        format!(
            r#"{{"data":{{"order":{{"id":"other","version":3,"status":"open","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null}},{tail}}}}}"#
        ),
        format!(
            r#"{{"data":{{"order":{order},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null}}}}"#
        ),
        format!(
            r#"{{"data":{{"order":{order},"spares":{{"stock":[]}},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null}}}}"#
        ),
        format!(
            r#"{{"data":{{"order":{order},"spares":{{"stock":[],"lots":[]}},"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null}}}}"#
        ),
        format!(
            r#"{{"data":{{"order":{order},"spares":{{"stock":[],"lots":[]}},"parts":[],"consumptions":[],"history":[],"billing":null}}}}"#
        ),
        format!(
            r#"{{"data":{{"order":{order},"spares":{{"stock":[],"lots":[]}},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":"none"}}}}"#
        ),
        format!(
            r#"{{"data":{{"order":{{"id":"job1","version":3,"status":"open","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000}},{tail}}}}}"#
        ),
    ];
    for body in cases {
        let port = http(Rec::new(200, &body));
        let err = run(port.get_job("job1")).expect_err("malformed job detail must fail");
        assert!(
            matches!(err, ServiceError::Unavailable(_)),
            "{body} gave {err:?}"
        );
    }
}

#[test]
fn http_get_exception_malformed_is_unavailable() {
    let row = r#"{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","source_id":"job1","version":2,"owner_id":"user1","policy_id":"pol1"}"#;
    let cases = [
        r#"{"data":{}}"#.to_owned(),
        format!(
            r#"{{"data":{{"row":{{"id":"other","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","source_id":"job1","version":2,"owner_id":"user1","policy_id":"pol1"}},"history":[],"source":{{"kind":"field_service_order","id":"job1"}},"canWrite":true,"canReview":false}}}}"#
        ),
        format!(
            r#"{{"data":{{"row":{row},"source":{{"kind":"field_service_order","id":"job1"}},"canWrite":true,"canReview":false}}}}"#
        ),
        format!(r#"{{"data":{{"row":{row},"history":[],"canWrite":true,"canReview":false}}}}"#),
        format!(
            r#"{{"data":{{"row":{row},"history":[],"source":{{"kind":"field_service_order","id":"job1"}},"canReview":false}}}}"#
        ),
        format!(
            r#"{{"data":{{"row":{row},"history":[],"source":{{"kind":"field_service_order","id":"job1"}},"canWrite":"yes","canReview":false}}}}"#
        ),
    ];
    for body in cases {
        let port = http(Rec::new(200, &body));
        let err =
            run(port.get_exception("exc1")).expect_err("malformed exception detail must fail");
        assert!(
            matches!(err, ServiceError::Unavailable(_)),
            "{body} gave {err:?}"
        );
    }
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpServicePort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_jobs()).expect_err("empty slug must fail");
    assert_eq!(
        err,
        ServiceError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_job("")).expect_err("empty id must fail");
    assert_eq!(err, ServiceError::Invalid("job id is required".to_owned()));
    let err = run(port.get_exception("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ServiceError::Invalid("exception id is required".to_owned())
    );
}

#[test]
fn mock_detail_roster_and_open_context_derive_from_records() {
    let mock = Mock::sample();
    let detail = run(mock.get_job_detail("job1"))
        .expect("job detail")
        .expect("some detail");
    assert_eq!(detail.job.id, "job1");
    assert_eq!(detail.job.version, 3);
    assert_eq!(
        run(mock.get_job_detail("gone")).expect("missing detail"),
        None
    );
    let exc = run(mock.get_exception_detail("exc1"))
        .expect("exception detail")
        .expect("some detail");
    assert_eq!(exc.exception.source_id, "job1");
    assert_eq!(exc.source["kind"], "field_service_order");
    assert_eq!(
        run(mock.get_exception_detail("gone")).expect("missing detail"),
        None
    );
    let roster = run(mock.dispatch_roster()).expect("roster");
    assert!(roster.can_write);
    assert_eq!(roster.people.len(), 1);
    assert_eq!(roster.people[0].name, "Tech One");
    let ctx = run(mock.open_context()).expect("open context");
    assert!(ctx.can_write);
    assert_eq!(ctx.policies.len(), 1);
    assert_eq!(ctx.policies[0].id, "pol1");
    assert_eq!(ctx.people.len(), 1);
}

#[test]
fn mock_reserve_part_uses_detail_stock_and_role_gate() {
    let mock = Mock::sample();
    let detail = run(mock.get_job_detail("job1"))
        .expect("job detail")
        .expect("some detail");
    assert!(detail.can_use_parts);
    assert!(reserve_open(&detail.job, detail.can_use_parts));
    let stock = vec![serde_json::json!({
        "warehouse_id": "wh1",
        "warehouse_name": "Main",
        "product_id": "p1",
        "sku": "VLV-1",
        "product_name": "Valve",
        "unit": "pcs",
        "tracking_mode": "none",
        "available_milli": 2500
    })];
    let choices = spare_choices(&stock);
    assert_eq!(choices.len(), 1);
    assert!(reserve_draft_ok(
        choices.first(),
        "2.5",
        "2030-01-01T09:00:00",
        "Needed for repair"
    ));
    let milli = quantity_milli_of("2.5").expect("milli");
    let reservation = run(mock.reserve_part(
        &detail.job.id,
        detail.job.version,
        &choices[0].warehouse_id,
        &choices[0].product_id,
        milli,
        1_800_000_000_000,
        "Needed for repair",
        "k1",
    ))
    .expect("reservation");
    assert_eq!(reservation.id, "field-part-k1");
    assert_eq!(reservation.order_id, "job1");
    assert_eq!(reservation.warehouse_id, "wh1");
    assert_eq!(reservation.product_id, "p1");
    assert_eq!(reservation.quantity_milli, 2500);
    assert_eq!(reservation.consumed_milli, 0);
    let mut denied = Mock::sample();
    denied.fail = Some(ServiceError::Forbidden);
    let err = run(denied.reserve_part(
        "job1",
        3,
        "wh1",
        "p1",
        1000,
        1_800_000_000_000,
        "Needed for repair",
        "k2",
    ))
    .expect_err("denied reserve");
    assert_eq!(err, ServiceError::Forbidden);
}

const JOB_DETAIL_FULL_BODY: &str = r#"{"data":{"order":{"id":"job1","version":4,"status":"in_visit","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[{"warehouse_id":"wh1","warehouse_name":"Main","product_id":"prod1","sku":"VLV-1","product_name":"Valve","unit":"pcs","tracking_mode":"none","available_milli":42000}],"lots":[{"lot_id":"lot1","warehouse_id":"wh1","product_id":"prod1","lot_code":"L7","serial_number":null,"quantity_milli":1000,"version":1,"expiry_date":null}]},"parts":[{"id":"part1","warehouse_id":"wh1","product_id":"prod1","sku":"GSK-1","product_name":"Gasket","quantity_milli":2000,"consumed_milli":500,"released_milli":250}],"consumptions":[{"id":"cons1","product_name":"Gasket","quantity_milli":2000,"currency":"THB","value_minor":1250,"journal_status":"posted","journal_id":"jrnl-1","invoice_id":"inv1"}],"history":[{"id":"hist1","action":"schedule","version":2,"reason":"Booked"}],"canEditVisitFiles":true,"canUseParts":true,"billing":{"id":"bill1","currency":"THB","amount_minor":1500,"status":"open","invoice_id":null}},"context":{"companyId":"co1"}}"#;

#[test]
fn http_get_job_detail_full_fidelity() {
    let rec = Rec::new(200, JOB_DETAIL_FULL_BODY);
    let port = http(rec.clone());
    let detail = run(port.get_job_detail("job1"))
        .expect("job detail")
        .expect("some detail");
    assert_eq!(detail.job.id, "job1");
    assert_eq!(detail.job.version, 4);
    assert_eq!(detail.job.status, "in_visit");
    assert!(detail.can_edit_visit_files);
    assert_eq!(detail.parts.len(), 1);
    assert_eq!(detail.parts[0]["product_name"], "Gasket");
    assert_eq!(detail.consumptions.len(), 1);
    assert_eq!(detail.consumptions[0]["invoice_id"], "inv1");
    assert_eq!(detail.history.len(), 1);
    assert_eq!(detail.history[0]["action"], "schedule");
    assert_eq!(detail.stock.len(), 1);
    assert_eq!(detail.stock[0]["available_milli"], 42000);
    assert_eq!(detail.lots.len(), 1);
    assert_eq!(detail.lots[0]["lot_code"], "L7");
    let billing = detail.billing.expect("billing");
    assert_eq!(billing["id"], "bill1");
    assert_eq!(billing["status"], "open");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/orders/job1/detail"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_job_detail_finance_read_gates_journal_and_invoice_hrefs() {
    let base = JOB_DETAIL_FULL_BODY.replace("\"invoice_id\":null", "\"invoice_id\":\"inv-1\"");
    let denied_body = base.replace(
        "\"context\":{\"companyId\":\"co1\"}",
        "\"context\":{\"companyId\":\"co1\",\"permissions\":[\"records.read\"]}",
    );
    let denied = run(http(Rec::new(200, &denied_body)).get_job_detail("job1"))
        .expect("denied detail")
        .expect("some detail");
    assert!(denied.consumptions[0].get("journal_id").is_none());
    assert!(
        erpx_service_product_ui::port::consumption_of(&denied.consumptions[0]).is_none()
    );
    let denied_billing = denied.billing.as_ref().expect("billing");
    assert!(denied_billing.get("invoice_id").is_none());
    assert!(erpx_service_product_ui::port::billing_of(denied_billing).is_none());
    let allowed_body = base.replace(
        "\"context\":{\"companyId\":\"co1\"}",
        "\"context\":{\"companyId\":\"co1\",\"permissions\":[\"records.read\",\"finance.read\"]}",
    );
    let allowed = run(http(Rec::new(200, &allowed_body)).get_job_detail("job1"))
        .expect("allowed detail")
        .expect("some detail");
    let cost = erpx_service_product_ui::port::consumption_of(&allowed.consumptions[0])
        .expect("consumption row");
    assert_eq!(cost.journal_href.as_deref(), Some("/finance/journals/jrnl-1"));
    let billing = erpx_service_product_ui::port::billing_of(
        allowed.billing.as_ref().expect("billing"),
    )
    .expect("billing row");
    assert_eq!(billing.invoice_href.as_deref(), Some("/finance/invoices/inv-1"));
}

#[test]
fn http_job_detail_scoped_request_and_stale_company_denied() {
    let rec = Rec::new(200, JOB_DETAIL_FULL_BODY);
    let detail = run(http(rec.clone()).get_job_detail("job1"))
        .expect("scoped detail read")
        .expect("some detail");
    assert_eq!(detail.job.id, "job1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/orders/job1/detail"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let stale = JOB_DETAIL_FULL_BODY.replace("\"companyId\":\"co1\"", "\"companyId\":\"co2\"");
    let err = run(http(Rec::new(200, &stale)).get_job_detail("job1"))
        .expect_err("foreign company detail must fail closed");
    assert_eq!(
        err,
        ServiceError::Unavailable("malformed job detail".to_owned())
    );
    let foreign = JOB_DETAIL_FULL_BODY.replace("\"id\":\"job1\"", "\"id\":\"job2\"");
    let err = run(http(Rec::new(200, &foreign)).get_job_detail("job1"))
        .expect_err("mismatched record detail must fail closed");
    assert_eq!(
        err,
        ServiceError::Unavailable("job id mismatch".to_owned())
    );
}

#[test]
fn http_get_exception_detail_full_fidelity() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"acknowledged","source_id":"job1","version":3,"owner_id":"user1","policy_id":"pol1"},"history":[{"id":"hist1","action":"acknowledge","version":2}],"source":{"kind":"field_service_order","id":"job1","title":"Compressor fault"},"canWrite":true,"canReview":true,"actorId":"user1"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let detail = run(port.get_exception_detail("exc1"))
        .expect("exception detail")
        .expect("some detail");
    assert_eq!(detail.exception.id, "exc1");
    assert_eq!(detail.exception.status, "acknowledged");
    assert_eq!(detail.exception.version, 3);
    assert_eq!(detail.owner_id.as_deref(), Some("user1"));
    assert_eq!(detail.policy_id.as_deref(), Some("pol1"));
    assert_eq!(detail.actor_id.as_deref(), Some("user1"));
    assert!(detail.can_write);
    assert!(detail.can_review);
    assert_eq!(detail.history.len(), 1);
    assert_eq!(detail.history[0]["action"], "acknowledge");
    assert_eq!(detail.source["title"], "Compressor fault");
    assert_eq!(detail.source["kind"], "field_service_order");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations/exc1"
    );
}

#[test]
fn http_dispatch_roster_from_workspace() {
    let rec = Rec::new(
        200,
        r#"{"data":{"people":[{"id":"tech1","name":"Tech One"},{"id":"user1","name":"User One"}],"canWrite":true},"context":{}}"#,
    );
    let port = http(rec.clone());
    let roster = run(port.dispatch_roster()).expect("roster");
    assert!(roster.can_write);
    assert_eq!(roster.people.len(), 2);
    assert_eq!(roster.people[0].id, "tech1");
    assert_eq!(roster.people[1].name, "User One");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/workspace"
    );
}

#[test]
fn http_open_context_filters_to_published_field_policies() {
    let rec = Rec::new(
        200,
        r#"{"data":{"exceptions":[],"policies":[{"id":"pol1","name":"Field response","area":"field","version":2,"status":"published","source_kinds_json":"[\"field_service_order\"]"},{"id":"pol2","name":"Draft rule","area":"field","version":1,"status":"draft","source_kinds_json":"[\"field_service_order\"]"}],"people":[{"id":"user1","name":"User One"}],"canWrite":true},"context":{}}"#,
    );
    let port = http(rec.clone());
    let ctx = run(port.open_context()).expect("open context");
    assert!(ctx.can_write);
    assert_eq!(ctx.policies.len(), 1);
    assert_eq!(ctx.policies[0].id, "pol1");
    assert_eq!(ctx.policies[0].version, 2);
    assert_eq!(ctx.people.len(), 1);
    assert_eq!(ctx.people[0].name, "User One");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations"
    );
}

#[test]
fn http_detail_reads_preserve_not_found_semantics() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"FIELD_SERVICE_ORDER_NOT_FOUND","message":"Service order not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_job_detail("job9")).expect("read"), None);
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"OPERATIONS_EXCEPTION_NOT_FOUND","message":"Exception not found in this scope."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_job_detail("exc9")).expect_err("foreign code must fail"),
        ServiceError::NotFound
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/orders/exc9/detail"
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"OPERATIONS_EXCEPTION_NOT_FOUND","message":"Exception not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_exception_detail("exc9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"FIELD_SERVICE_ORDER_NOT_FOUND","message":"Service order not found in this scope."}}"#,
    ));
    assert_eq!(
        run(port.get_exception_detail("job9")).expect_err("foreign code must fail"),
        ServiceError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_job_detail("job9")).expect_err("generic 404 must fail"),
        ServiceError::NotFound
    );
    let port = http(Rec::new(404, r#"{"error":{"message":"gone"}}"#));
    assert_eq!(
        run(port.get_exception_detail("exc9")).expect_err("codeless 404 must fail"),
        ServiceError::NotFound
    );
}

#[test]
fn http_detail_reads_map_transport_and_denied_errors() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_job_detail("job1")).expect_err("transport must fail"),
        ServiceError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/orders/job1/detail"
    );
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_exception_detail("exc1")).expect_err("transport must fail"),
        ServiceError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations/exc1"
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"denied"}}"#,
    ));
    assert_eq!(
        run(port.get_job_detail("job1")).expect_err("denied detail must fail"),
        ServiceError::Forbidden
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"OPERATIONS_READ_UNAVAILABLE","message":"The operations workspace could not be read."}}"#,
    ));
    assert_eq!(
        run(port.get_exception_detail("exc1")).expect_err("server error must fail"),
        ServiceError::Unavailable("The operations workspace could not be read.".to_owned())
    );
}

#[test]
fn http_workspace_reads_map_transport_denied_and_not_found() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert_eq!(
        run(port.dispatch_roster()).expect_err("transport must fail"),
        ServiceError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/workspace"
    );
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert_eq!(
        run(port.open_context()).expect_err("transport must fail"),
        ServiceError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations"
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.dispatch_roster()).expect_err("denied roster must fail"),
        ServiceError::Unauthorized
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.open_context()).expect_err("denied context must fail"),
        ServiceError::Unauthorized
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.dispatch_roster()).expect_err("missing workspace must fail"),
        ServiceError::NotFound
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"FIELD_SERVICE_READ_UNAVAILABLE","message":"The Service workspace could not be read."}}"#,
    ));
    assert_eq!(
        run(port.open_context()).expect_err("server error must fail"),
        ServiceError::Unavailable("The Service workspace could not be read.".to_owned())
    );
}

#[test]
fn http_open_context_malformed_is_unavailable() {
    let cases = [
        r#"{"data":{"people":[],"canWrite":true}}"#,
        r#"{"data":{"policies":[],"canWrite":true}}"#,
        r#"{"data":{"policies":[],"people":[]}}"#,
        r#"{"data":{"policies":[{"id":"pol1","name":"Field response","area":"field","version":2,"status":"published","source_kinds_json":"[\"invoice\"]"}],"people":[],"canWrite":true}}"#,
        r#"{"data":{"policies":[],"people":[{"id":"user1"}],"canWrite":true}}"#,
    ];
    for body in cases {
        let port = http(Rec::new(200, body));
        let err = run(port.open_context()).expect_err("malformed context must fail");
        assert!(
            matches!(err, ServiceError::Unavailable(_)),
            "{body} gave {err:?}"
        );
    }
}

#[test]
fn http_detail_empty_id_stays_local() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_job_detail("")).expect_err("empty job id must fail"),
        ServiceError::Invalid("job id is required".to_owned())
    );
    assert_eq!(
        run(port.get_exception_detail("")).expect_err("empty exception id must fail"),
        ServiceError::Invalid("exception id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[derive(Clone)]
struct Map {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    by: Arc<HashMap<String, (u16, String)>>,
    down: Arc<Option<String>>,
}

impl Map {
    fn new(pairs: &[(&str, u16, &str)]) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            by: Arc::new(
                pairs
                    .iter()
                    .map(|(url, status, body)| ((*url).to_owned(), (*status, (*body).to_owned())))
                    .collect(),
            ),
            down: Arc::new(None),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            by: Arc::new(HashMap::new()),
            down: Arc::new(Some(message.to_owned())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Map {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        if let Some(message) = self.down.as_ref() {
            return Err(message.clone());
        }
        match self.by.get(url) {
            Some((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            None => Ok(TransportResponse {
                status: 404,
                body: r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#.to_owned(),
            }),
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

fn http_map(map: Map) -> HttpServicePort<Map> {
    HttpServicePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        map,
    )
    .with_context(ctx())
}

fn api(suffix: &str) -> String {
    format!("http://127.0.0.1:4100/api/v1/holdings/acme/field-service{suffix}")
}

const JOB_DETAIL: &str = r#"{"data":{"order":{"id":"job1","version":3,"status":"open","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"canUseParts":false,"billing":null},"context":{"companyId":"co1"}}"#;
const JOB_LIST: &str = r#"{"data":{"orders":[{"id":"job-other","version":1,"status":"open","technician_id":"tech9","scheduled_at":null,"issue":"یخچال خراب","site":"Depot","exception_reason":null}]},"context":{}}"#;
const EXC_DETAIL: &str = r#"{"data":{"row":{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","source_id":"job1","version":2,"owner_id":"user1","policy_id":"pol1"},"history":[],"source":{"kind":"field_service_order","id":"job1"},"canWrite":true,"canReview":false},"context":{}}"#;
const EXC_LIST: &str = r#"{"data":{"exceptions":[{"id":"exc-other","title":"Other visit","issue":"Other issue","area":"field_service","priority":"normal","status":"open","source_id":"job9","version":1}],"actorId":"user1"},"context":{}}"#;

fn job_read(port: &HttpServicePort<Map>, detail: bool) -> Result<Option<String>, ServiceError> {
    if detail {
        run(port.get_job_detail("job1")).map(|found| found.map(|item| item.job.id))
    } else {
        run(port.get_job("job1")).map(|found| found.map(|item| item.id))
    }
}

fn exc_read(port: &HttpServicePort<Map>, detail: bool) -> Result<Option<String>, ServiceError> {
    if detail {
        run(port.get_exception_detail("exc1")).map(|found| found.map(|item| item.exception.id))
    } else {
        run(port.get_exception("exc1")).map(|found| found.map(|item| item.id))
    }
}

#[test]
fn http_by_id_job_detail_is_not_bounded_list() {
    let detail_url = api("/orders/job1/detail");
    let list_url = api("/workspace");
    let map = Map::new(&[
        (list_url.as_str(), 200, JOB_LIST),
        (detail_url.as_str(), 200, JOB_DETAIL),
    ]);
    let port = http_map(map.clone());
    let page = run(port.list_jobs()).expect("job page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "job-other");
    let detail = run(port.get_job_detail("job1"))
        .expect("job detail read")
        .expect("some detail");
    assert_eq!(detail.job.id, "job1");
    assert_eq!(detail.job.issue, "Compressor fault");
    let calls = map.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, list_url);
    assert_eq!(calls[1].0, "GET");
    assert_eq!(calls[1].1, detail_url);
    for detail in [true, false] {
        let solo = Map::new(&[(detail_url.as_str(), 200, JOB_DETAIL)]);
        let port = http_map(solo.clone());
        assert_eq!(
            job_read(&port, detail).expect("solo by-id read"),
            Some("job1".to_owned())
        );
        let calls = solo.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(calls[0].1, detail_url);
    }
}

#[test]
fn http_by_id_exception_detail_is_not_bounded_list() {
    let detail_url = api("/operations/exc1");
    let list_url = api("/operations");
    let map = Map::new(&[
        (list_url.as_str(), 200, EXC_LIST),
        (detail_url.as_str(), 200, EXC_DETAIL),
    ]);
    let port = http_map(map.clone());
    let page = run(port.list_exceptions()).expect("exception page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "exc-other");
    let detail = run(port.get_exception_detail("exc1"))
        .expect("exception detail read")
        .expect("some detail");
    assert_eq!(detail.exception.id, "exc1");
    assert_eq!(detail.owner_id.as_deref(), Some("user1"));
    assert_eq!(detail.policy_id.as_deref(), Some("pol1"));
    assert_eq!(detail.actor_id.as_deref(), Some("user1"));
    let calls = map.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].1, list_url);
    assert_eq!(calls[1].0, "GET");
    assert_eq!(calls[1].1, detail_url);
    assert_eq!(calls[2].0, "GET");
    assert_eq!(calls[2].1, list_url);
    for detail in [true, false] {
        let solo = Map::new(&[(detail_url.as_str(), 200, EXC_DETAIL)]);
        let port = http_map(solo.clone());
        assert_eq!(
            exc_read(&port, detail).expect("solo by-id read"),
            Some("exc1".to_owned())
        );
        let calls = solo.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(calls[0].1, detail_url);
        assert_eq!(calls[1].0, "GET");
        assert_eq!(calls[1].1, list_url);
    }
}

#[test]
fn http_by_id_reads_preserve_not_found_denied_and_transport() {
    let job_url = api("/orders/job1/detail");
    let job_not_found = r#"{"error":{"code":"FIELD_SERVICE_ORDER_NOT_FOUND","message":"Service order not found in this scope."}}"#;
    let exc_not_found = r#"{"error":{"code":"OPERATIONS_EXCEPTION_NOT_FOUND","message":"Exception not found in this scope."}}"#;
    let generic = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    let denied = r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#;
    for detail in [true, false] {
        let map = Map::new(&[(job_url.as_str(), 404, job_not_found)]);
        let port = http_map(map.clone());
        assert_eq!(job_read(&port, detail).expect("job not found read"), None);
        let calls = map.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, job_url);
        let map = Map::new(&[(job_url.as_str(), 404, generic)]);
        let port = http_map(map.clone());
        assert_eq!(
            job_read(&port, detail).expect_err("generic job 404 must fail"),
            ServiceError::NotFound
        );
        assert_eq!(map.calls().len(), 1);
        assert_eq!(map.calls()[0].1, job_url);
        let map = Map::new(&[(job_url.as_str(), 404, exc_not_found)]);
        let port = http_map(map.clone());
        assert_eq!(
            job_read(&port, detail).expect_err("foreign job code must fail"),
            ServiceError::NotFound
        );
        assert_eq!(map.calls().len(), 1);
        let map = Map::new(&[(job_url.as_str(), 403, denied)]);
        let port = http_map(map.clone());
        assert_eq!(
            job_read(&port, detail).expect_err("denied job read must fail"),
            ServiceError::Forbidden
        );
        assert_eq!(map.calls().len(), 1);
        assert_eq!(map.calls()[0].1, job_url);
        let map = Map::down("connection refused");
        let port = http_map(map.clone());
        assert_eq!(
            job_read(&port, detail).expect_err("transport job read must fail"),
            ServiceError::Unavailable("connection refused".to_owned())
        );
        let calls = map.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, job_url);
    }
    let exc_url = api("/operations/exc1");
    for detail in [true, false] {
        let map = Map::new(&[(exc_url.as_str(), 404, exc_not_found)]);
        let port = http_map(map.clone());
        assert_eq!(
            exc_read(&port, detail).expect("exception not found read"),
            None
        );
        let calls = map.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, exc_url);
        let map = Map::new(&[(exc_url.as_str(), 404, generic)]);
        let port = http_map(map.clone());
        assert_eq!(
            exc_read(&port, detail).expect_err("generic exception 404 must fail"),
            ServiceError::NotFound
        );
        assert_eq!(map.calls().len(), 1);
        assert_eq!(map.calls()[0].1, exc_url);
        let map = Map::new(&[(exc_url.as_str(), 404, job_not_found)]);
        let port = http_map(map.clone());
        assert_eq!(
            exc_read(&port, detail).expect_err("foreign exception code must fail"),
            ServiceError::NotFound
        );
        assert_eq!(map.calls().len(), 1);
        let map = Map::new(&[(exc_url.as_str(), 403, denied)]);
        let port = http_map(map.clone());
        assert_eq!(
            exc_read(&port, detail).expect_err("denied exception read must fail"),
            ServiceError::Forbidden
        );
        assert_eq!(map.calls().len(), 1);
        assert_eq!(map.calls()[0].1, exc_url);
        let map = Map::down("connection refused");
        let port = http_map(map.clone());
        assert_eq!(
            exc_read(&port, detail).expect_err("transport exception read must fail"),
            ServiceError::Unavailable("connection refused".to_owned())
        );
        let calls = map.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, exc_url);
    }
}

#[test]
fn http_get_exception_missing_owner_or_policy_is_unavailable() {
    let cases = [
        EXC_DETAIL.replace(",\"owner_id\":\"user1\"", ""),
        EXC_DETAIL.replace(",\"policy_id\":\"pol1\"", ""),
        EXC_DETAIL.replace("\"owner_id\":\"user1\"", "\"owner_id\":null"),
        EXC_DETAIL.replace("\"policy_id\":\"pol1\"", "\"policy_id\":null"),
        EXC_DETAIL.replace("\"owner_id\":\"user1\"", "\"owner_id\":\"\""),
        EXC_DETAIL.replace("\"policy_id\":\"pol1\"", "\"policy_id\":7"),
    ];
    for body in cases {
        let port = http(Rec::new(200, &body));
        let err = run(port.get_exception_detail("exc1"))
            .expect_err("malformed exception detail must fail");
        assert!(
            matches!(err, ServiceError::Unavailable(_)),
            "{body} gave {err:?}"
        );
        let port = http(Rec::new(200, &body));
        let err = run(port.get_exception("exc1")).expect_err("malformed exception must fail");
        assert!(
            matches!(err, ServiceError::Unavailable(_)),
            "{body} gave {err:?}"
        );
    }
}

#[derive(Clone)]
struct Seq {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
    replies: Arc<Mutex<Vec<(u16, String)>>>,
}

impl Seq {
    fn new(replies: &[(u16, &str)]) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(
                replies
                    .iter()
                    .map(|(status, body)| (*status, (*body).to_owned()))
                    .collect(),
            )),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
        self.log.lock().expect("log lock").clone()
    }

    fn next(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            method.to_owned(),
            url.to_owned(),
            headers.to_vec(),
            body.to_owned(),
        ));
        let mut queue = self.replies.lock().expect("replies lock");
        match queue.first() {
            Some((status, reply)) => {
                let out = TransportResponse {
                    status: *status,
                    body: reply.clone(),
                };
                queue.remove(0);
                Ok(out)
            }
            None => Err("no reply queued".to_owned()),
        }
    }
}

impl Transport for Seq {
    fn get(
        &self,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<TransportResponse, String> {
        self.next("GET", url, headers, "")
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.next("POST", url, headers, body)
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.next("PATCH", url, headers, body)
    }
}

#[test]
fn standalone_no_context_sends_no_context_headers() {
    let rec = Rec::new(
        200,
        r#"{"data":{"orders":[{"id":"job1","version":3,"status":"open","technician_id":"tech1","created_by":"u1","updated_at":1700000000000,"scheduled_at":1700003600000,"technician_eligible":1,"can_review":0,"can_work":1,"can_release_billing":0,"issue":"Compressor fault","site":"Plant 2","exception_reason":null}]},"context":{}}"#,
    );
    let port = HttpServicePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("cookie".to_owned(), "session=abc".to_owned()),
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale-co".to_owned(),
            ),
            (
                "x-erpx-context-assignment".to_owned(),
                "stale-asg".to_owned(),
            ),
            ("x-erpx-context-revision".to_owned(), "99".to_owned()),
            (
                "x-erpx-context-assignment-version".to_owned(),
                "99".to_owned(),
            ),
            (
                "x-erpx-workspace-branch".to_owned(),
                "stale-branch".to_owned(),
            ),
            (
                "x-erpx-workspace-department".to_owned(),
                "stale-dept".to_owned(),
            ),
        ],
        rec.clone(),
    );
    let page = run(port.list_jobs()).expect("page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].issue, "Compressor fault");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/workspace"
    );
    assert_eq!(header(&calls[0].2, "cookie"), Some("session=abc"));
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    for name in [
        "x-erpx-context-company",
        "x-erpx-context-assignment",
        "x-erpx-context-revision",
        "x-erpx-context-assignment-version",
        "x-erpx-workspace-branch",
        "x-erpx-workspace-department",
    ] {
        assert_eq!(
            header(&calls[0].2, name),
            None,
            "{name} must not be sent without a context"
        );
    }
}

#[test]
fn empty_slug_fails_closed_without_transport() {
    let rec = Rec::new(200, "{}");
    let port = HttpServicePort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    assert!(matches!(
        run(port.list_jobs()).expect_err("list must fail"),
        ServiceError::Invalid(_)
    ));
    assert!(matches!(
        run(port.get_job("job1")).expect_err("read must fail"),
        ServiceError::Invalid(_)
    ));
    assert!(matches!(
        run(port.visit_action(
            "job1",
            DispatchAction::Dispatch,
            1,
            None,
            None,
            "Ready now",
            "key-1",
        ))
        .expect_err("post must fail"),
        ServiceError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn context_department_without_branch_headers() {
    let rec = Rec::new(
        200,
        r#"{"data":{"agreements":[],"orders":[],"customers":[],"assets":[],"tickets":[],"people":[],"nodes":[],"referenceScope":{},"workspaceKey":"k","canWrite":true,"canCreateAgreement":false,"canCreateOrder":false,"canUseParts":false,"canUseAssetReferences":false},"context":{}}"#,
    );
    let context = Context::new(
        "co1",
        "asg1",
        7,
        3,
        None,
        Some("field_ops".to_owned()),
    )
    .expect("context");
    let port =
        HttpServicePort::new("http://127.0.0.1:4100", "acme", vec![], rec.clone())
            .with_context(context);
    let page = run(port.list_jobs()).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), Some("asg1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), None);
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-department"),
        Some("field_ops")
    );
}

#[test]
fn window_contexts_stay_independent() {
    let body = r#"{"data":{"agreements":[],"orders":[],"customers":[],"assets":[],"tickets":[],"people":[],"nodes":[],"referenceScope":{},"workspaceKey":"k","canWrite":true,"canCreateAgreement":false,"canCreateOrder":false,"canUseParts":false,"canUseAssetReferences":false},"context":{}}"#;
    let rec_a = Rec::new(200, body);
    let rec_b = Rec::new(200, body);
    let port_a = HttpServicePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![],
        rec_a.clone(),
    )
    .with_context(
        Context::new(
            "co-a",
            "asg-a",
            1,
            1,
            Some("bkk".to_owned()),
            None,
        )
        .expect("context a"),
    );
    let port_b = HttpServicePort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![],
        rec_b.clone(),
    )
    .with_context(
        Context::new(
            "co-b",
            "asg-b",
            2,
            5,
            Some("cnx".to_owned()),
            Some("field_ops".to_owned()),
        )
        .expect("context b"),
    );
    run(port_a.list_jobs()).expect("page a");
    run(port_b.list_jobs()).expect("page b");
    let calls_a = rec_a.calls();
    let calls_b = rec_b.calls();
    assert_eq!(calls_a.len(), 1);
    assert_eq!(calls_b.len(), 1);
    assert_eq!(
        calls_a[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/workspace"
    );
    assert_eq!(
        calls_b[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/field-service/workspace"
    );
    assert_eq!(header(&calls_a[0].2, "x-erpx-context-company"), Some("co-a"));
    assert_eq!(
        header(&calls_a[0].2, "x-erpx-workspace-branch"),
        Some("bkk")
    );
    assert_eq!(header(&calls_a[0].2, "x-erpx-workspace-department"), None);
    assert_eq!(header(&calls_b[0].2, "x-erpx-context-company"), Some("co-b"));
    assert_eq!(header(&calls_b[0].2, "x-erpx-context-revision"), Some("2"));
    assert_eq!(
        header(&calls_b[0].2, "x-erpx-context-assignment-version"),
        Some("5")
    );
    assert_eq!(
        header(&calls_b[0].2, "x-erpx-workspace-branch"),
        Some("cnx")
    );
    assert_eq!(
        header(&calls_b[0].2, "x-erpx-workspace-department"),
        Some("field_ops")
    );
}

#[test]
fn cross_window_invalid_authority_sends_zero_requests() {
    let body = r#"{"data":{"agreements":[],"orders":[],"customers":[],"assets":[],"tickets":[],"people":[],"nodes":[],"referenceScope":{},"workspaceKey":"k","canWrite":true,"canCreateAgreement":false,"canCreateOrder":false,"canUseParts":false,"canUseAssetReferences":false},"context":{}}"#;
    let rec_bad = Rec::new(200, body);
    assert!(
        Context::new(
            "co-b",
            "asg-b",
            1,
            1,
            Some("CNX".to_owned()),
            None,
        )
        .is_none(),
        "invalid branch slug must not build a window context"
    );
    let port_bad = HttpServicePort::new(
        "http://127.0.0.1:4100",
        "",
        vec![],
        rec_bad.clone(),
    )
    .with_context(
        Context::new(
            "co-b",
            "asg-b",
            1,
            1,
            Some("cnx".to_owned()),
            None,
        )
        .expect("context b"),
    );
    assert!(matches!(
        run(port_bad.list_jobs())
            .expect_err("invalid window must fail closed"),
        ServiceError::Invalid(_)
    ));
    assert!(rec_bad.calls().is_empty());
    let rec_ok = Rec::new(200, body);
    let port_ok = HttpServicePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
            (
                "x-erpx-workspace-branch".to_owned(),
                "stale-branch".to_owned(),
            ),
        ],
        rec_ok.clone(),
    )
    .with_context(
        Context::new(
            "co-a",
            "asg-dispatch",
            4,
            2,
            Some("bkk".to_owned()),
            Some("field_ops".to_owned()),
        )
        .expect("context a"),
    )
    .with_context_user("tech-a");
    run(port_ok.list_jobs()).expect("page a");
    assert!(rec_bad.calls().is_empty());
    let calls = rec_ok.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co-a"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg-dispatch")
    );
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-user"),
        Some("tech-a")
    );
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-branch"),
        Some("bkk")
    );
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-department"),
        Some("field_ops")
    );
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
    let list_body = r#"{"data":{"agreements":[],"orders":[],"customers":[],"assets":[],"tickets":[],"people":[],"nodes":[],"referenceScope":{},"workspaceKey":"k","canWrite":true,"canCreateAgreement":false,"canCreateOrder":false,"canUseParts":false,"canUseAssetReferences":false},"context":{}}"#;
    let post_body = r#"{"data":{"id":"job1","status":"dispatched","version":4},"context":{}}"#;
    let detail_body = r#"{"data":{"order":{"id":"job1","version":4,"status":"dispatched","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"canUseParts":false,"billing":null},"context":{"companyId":"co1"}}"#;
    let invalid: Vec<Option<String>> = vec![
        None,
        Some(String::new()),
        Some("bad\r\nuser".to_owned()),
        Some("bad\tuser".to_owned()),
        Some("usér".to_owned()),
        Some("a".repeat(257)),
    ];
    for replacement in &invalid {
        let rec = Rec::new(200, list_body);
        let mut port = HttpServicePort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale_headers(),
            rec.clone(),
        )
        .with_context(ctx());
        if let Some(user) = replacement {
            port = port.with_context_user(user.clone());
        }
        run(port.list_jobs()).expect("page");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
        let seq = Seq::new(&[(200, post_body), (200, detail_body)]);
        let mut port = HttpServicePort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale_headers(),
            seq.clone(),
        )
        .with_context(ctx());
        if let Some(user) = replacement {
            port = port.with_context_user(user.clone());
        }
        run(port.visit_action(
            "job1",
            DispatchAction::Dispatch,
            3,
            None,
            None,
            "Ready now",
            "key-stale-actor",
        ))
        .expect("job");
        let calls = seq.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
        assert_eq!(user_headers(&calls[1].2), Vec::<&str>::new());
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
        assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co1"));
    }
    let rec = Rec::new(200, list_body);
    let port = HttpServicePort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale_headers(),
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("fresh-user");
    run(port.list_jobs()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_headers(&calls[0].2), vec!["fresh-user"]);
    let seq = Seq::new(&[(200, post_body), (200, detail_body)]);
    let port = HttpServicePort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale_headers(),
        seq.clone(),
    )
    .with_context(ctx())
    .with_context_user("fresh-user");
    run(port.visit_action(
        "job1",
        DispatchAction::Dispatch,
        3,
        None,
        None,
        "Ready now",
        "key-fresh-actor",
    ))
    .expect("job");
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(user_headers(&calls[0].2), vec!["fresh-user"]);
    assert_eq!(user_headers(&calls[1].2), vec!["fresh-user"]);
}

#[test]
fn http_user_switch_invalid_then_valid_same_builder() {
    fn user_headers(headers: &[(String, String)]) -> Vec<&str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    let list_body = r#"{"data":{"agreements":[],"orders":[],"customers":[],"assets":[],"tickets":[],"people":[],"nodes":[],"referenceScope":{},"workspaceKey":"k","canWrite":true,"canCreateAgreement":false,"canCreateOrder":false,"canUseParts":false,"canUseAssetReferences":false},"context":{}}"#;
    let rec = Rec::new(200, list_body);
    let mut port = HttpServicePort::new("http://127.0.0.1:4100", "acme", vec![], rec.clone())
        .with_context(ctx())
        .with_context_user("actor-a")
        .with_context_user("bad\r\nuser");
    run(port.list_jobs()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
    assert!(
        !calls[0]
            .2
            .iter()
            .any(|(_, value)| value == "actor-a" || value == "bad\r\nuser")
    );
    port = port.with_context_user("actor-c");
    run(port.list_jobs()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(user_headers(&calls[1].2), vec!["actor-c"]);
    assert!(
        !calls[1]
            .2
            .iter()
            .any(|(_, value)| value == "actor-a")
    );
}

#[test]
fn post_carries_context_headers_and_idempotency_key() {
    let seq = Seq::new(&[
        (
            200,
            r#"{"data":{"id":"job1","status":"dispatched","version":4},"context":{}}"#,
        ),
        (
            200,
            r#"{"data":{"order":{"id":"job1","version":4,"status":"dispatched","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"canUseParts":false,"billing":null},"context":{"companyId":"co1"}}"#,
        ),
    ]);
    let context = Context::new(
        "co1",
        "asg1",
        7,
        3,
        Some("bkk".to_owned()),
        Some("field_ops".to_owned()),
    )
    .expect("context");
    let port = HttpServicePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("x-erpx-context-company".to_owned(), "stale".to_owned())],
        seq.clone(),
    )
    .with_context(context);
    let job = run(port.visit_action(
        "job1",
        DispatchAction::Dispatch,
        3,
        None,
        None,
        "Ready now",
        "key-9",
    ))
    .expect("job");
    assert_eq!(job.status, "dispatched");
    assert_eq!(job.version, 4);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), Some("asg1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-branch"),
        Some("bkk")
    );
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-department"),
        Some("field_ops")
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-9"));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/orders/job1/detail"
    );
}

fn job_with_status(status: &str) -> Job {
    Job {
        id: "job1".to_owned(),
        issue: "Compressor fault".to_owned(),
        site: "Plant 2".to_owned(),
        status: status.to_owned(),
        technician: "tech1".to_owned(),
        scheduled_at: None,
        version: 1,
        exception_reason: String::new(),
        can_work: true,
        can_release_billing: false,
    }
}

#[test]
fn role_gated_action_sets_follow_status_and_rights() {
    assert_eq!(
        actions_for(&job_with_status("open")),
        vec![DispatchAction::Schedule]
    );
    assert_eq!(
        actions_for(&job_with_status("scheduled")),
        vec![DispatchAction::Schedule, DispatchAction::Dispatch]
    );
    assert_eq!(
        actions_for(&job_with_status("dispatched")),
        vec![DispatchAction::Start]
    );
    assert!(actions_for(&job_with_status("in_visit")).is_empty());
    assert!(actions_for(&job_with_status("exception")).is_empty());
    let denied = exception_actions_for("awaiting_review", false, None, None, None);
    assert!(!denied.contains(&ExceptionAction::Approve));
    assert!(!denied.contains(&ExceptionAction::Reject));
    let allowed =
        exception_actions_for("awaiting_review", true, Some("u2"), Some("u1"), Some("u3"));
    assert!(allowed.contains(&ExceptionAction::Approve));
    assert!(allowed.contains(&ExceptionAction::Reject));
    let self_review =
        exception_actions_for("awaiting_review", true, Some("u1"), Some("u1"), None);
    assert!(!self_review.contains(&ExceptionAction::Approve));
    assert!(!self_review.contains(&ExceptionAction::Reject));
    let resolver_review = exception_actions_for(
        "awaiting_review",
        true,
        Some("u2"),
        Some("u1"),
        Some("u2"),
    );
    assert!(!resolver_review.contains(&ExceptionAction::Approve));
    assert!(!resolver_review.contains(&ExceptionAction::Reject));
    let stranger = exception_actions_for("open", true, Some("u2"), Some("u1"), None);
    assert!(!stranger.contains(&ExceptionAction::Acknowledge));
    let owner = exception_actions_for("open", true, Some("u1"), Some("u1"), None);
    assert!(owner.contains(&ExceptionAction::Acknowledge));
}

#[test]
fn exception_actions_fail_closed_without_proven_actor_or_independence() {
    assert!(exception_actions_for("open", false, None, Some("u1"), None).is_empty());
    assert!(exception_actions_for("open", true, None, Some("u1"), None).is_empty());
    assert!(exception_actions_for("resolved", true, None, Some("u1"), None).is_empty());
    let unknown_owner =
        exception_actions_for("awaiting_review", true, Some("u2"), None, Some("u3"));
    assert!(!unknown_owner.contains(&ExceptionAction::Approve));
    assert!(!unknown_owner.contains(&ExceptionAction::Reject));
    let unknown_resolver =
        exception_actions_for("awaiting_review", true, Some("u2"), Some("u1"), None);
    assert!(!unknown_resolver.contains(&ExceptionAction::Approve));
    assert!(!unknown_resolver.contains(&ExceptionAction::Reject));
    let proven = exception_actions_for("awaiting_review", true, Some("u2"), Some("u1"), Some("u3"));
    assert!(proven.contains(&ExceptionAction::Approve));
    assert!(proven.contains(&ExceptionAction::Reject));
}

#[test]
fn mock_support_read_then_missing() {
    let mock = Mock::sample();
    let found = run(mock.get_support("t1")).expect("support read");
    assert_eq!(
        found.map(|detail| detail.support.title),
        Some("Gate locked".to_owned())
    );
    let detail = run(mock.get_support("t1")).expect("support read");
    assert!(detail.is_some_and(|value| value.managed_in_field_service));
    assert_eq!(run(mock.get_support("nope")).expect("missing read"), None);
}

#[test]
fn http_support_request_shape_and_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"t1","company_id":"co1","source_kind":"field_service","title":"Gate locked","issue":"Gate locked on arrival","status":"open","version":2},"history":[{"event":"opened"}],"managedInFieldService":true,"canWork":false,"canManage":false,"canReport":false,"canConfirm":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let detail = run(port.get_support("t1"))
        .expect("support read")
        .expect("some support");
    assert_eq!(detail.support.issue, "Gate locked on arrival");
    assert_eq!(detail.support.version, 2);
    assert!(detail.managed_in_field_service);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/support/t1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_support_not_found_denied_and_foreign_company() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"SUPPORT_TICKET_NOT_FOUND","message":"Ticket not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_support("t9")).expect("missing read"), None);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"SUPPORT_SCOPE_REQUIRED","message":"Use the current Company."}}"#,
    ));
    assert_eq!(
        run(port.get_support("t9")).expect_err("denied read must fail"),
        ServiceError::Forbidden
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"row":{"id":"t1","company_id":"co2","source_kind":"general","title":"Gate locked","issue":"Gate locked","status":"open","version":1},"history":[],"managedInFieldService":false,"canWork":false,"canManage":false,"canReport":false,"canConfirm":false},"context":{}}"#,
    ));
    let err = run(port.get_support("t1")).expect_err("foreign company must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
}

#[derive(Clone)]
struct SeqB {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    replies: Arc<Mutex<std::collections::VecDeque<(u16, String)>>>,
}

impl SeqB {
    fn new(replies: &[(u16, &str)]) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(
                replies
                    .iter()
                    .map(|(status, body)| (*status, (*body).to_owned()))
                    .collect(),
            )),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }

    fn next(&self) -> TransportResponse {
        let found = self
            .replies
            .lock()
            .expect("reply lock")
            .pop_front()
            .unwrap_or((500, "{}".to_owned()));
        TransportResponse {
            status: found.0,
            body: found.1,
        }
    }
}

impl Transport for SeqB {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        Ok(self.next())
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
        Ok(self.next())
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used".to_owned())
    }
}

fn seq_http(seq: SeqB) -> HttpServicePort<SeqB> {
    HttpServicePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        seq,
    )
    .with_context(ctx())
}

const COLLAB_BODY: &str = r#"{"data":{"relations":[{"id":"rel1","company_id":"co1","source_type":"field_service_order","source_id":"job1","target_type":"support_ticket","target_id":"t1","relation":"related","status":"active","version":1}],"cards":[{"id":"card1","company_id":"co1","source_type":"field_service_order","source_id":"job1","source_title":"Compressor fault","source_href":"/field-service/job1","title":"Confirm site access","owner_id":"tech1","owner_name":"Tech One","owner_eligible":1,"due_at":1800000000000,"status":"open","completion_evidence":null,"version":2}],"people":[{"id":"tech1","name":"Tech One"}],"sourceTypes":["field_service_order","support_ticket"],"fieldOnlyRelations":true,"cardSourceTypes":["field_service_order"],"work":[],"canWrite":true,"canReview":false},"context":{}}"#;

#[test]
fn mock_collab_list_rows_and_role_gated_actions() {
    let mock = Mock::sample();
    let page = run(mock.list_collaboration()).expect("collab page");
    assert!(page.can_write);
    assert!(page.can_review);
    assert_eq!(page.relations.len(), 1);
    let rel = relation_row(&page.relations[0]);
    assert_eq!(rel.tag, "related");
    assert_eq!(rel.sub, "active · 1");
    assert_eq!(page.cards.len(), 1);
    let row = card_row(&page.cards[0]);
    assert_eq!(row.title, "Confirm site access");
    assert_eq!(row.tag, "open");
    assert_eq!(
        card_actions(&page.cards[0], page.can_write, page.can_review),
        vec![CardAct::Complete, CardAct::Reassign, CardAct::Cancel]
    );
    assert!(card_actions(&page.cards[0], false, true).is_empty());
    let mut denied = Mock::sample();
    denied.fail = Some(ServiceError::Forbidden);
    assert_eq!(
        run(denied.list_collaboration()).expect_err("denied list must fail"),
        ServiceError::Forbidden
    );
}

#[test]
fn mock_collab_mutations_return_key_bound_receipts() {
    let mock = Mock::sample();
    let linked = run(mock.create_relation(
        "field_service_order",
        "job1",
        "support_ticket",
        "t1",
        "related",
        "Linked for follow-up",
        "k1",
    ))
    .expect("link receipt");
    assert_eq!(linked.id, "record-relation-k1");
    assert_eq!(linked.version, 1);
    assert_eq!(linked.status, "active");
    let removed = run(mock.remove_relation("rel1", 1, "Duplicate link", "k2")).expect("unlink receipt");
    assert_eq!(removed.id, "rel1");
    assert_eq!(removed.version, 2);
    assert_eq!(removed.status, "removed");
    let created = run(mock.create_card(
        "job1",
        "Confirm site access",
        "tech1",
        1_800_000_000_000,
        "Site contact needed",
        "k3",
    ))
    .expect("card receipt");
    assert_eq!(created.id, "action-card-k3");
    assert_eq!(created.status, "open");
    let done = run(mock.change_card(
        "card1",
        CardAct::Complete,
        2,
        None,
        None,
        Some("Gate code shared"),
        "Access confirmed",
        "k4",
    ))
    .expect("complete receipt");
    assert_eq!(done.version, 3);
    assert_eq!(done.status, "completed");
    let mut denied = Mock::sample();
    denied.fail = Some(ServiceError::Forbidden);
    let err = run(denied.create_card(
        "job1",
        "Confirm site access",
        "tech1",
        1_800_000_000_000,
        "Site contact needed",
        "k5",
    ))
    .expect_err("denied create must fail");
    assert_eq!(err, ServiceError::Forbidden);
}

#[test]
fn http_collab_list_shape_and_parse() {
    let rec = Rec::new(200, COLLAB_BODY);
    let port = http(rec.clone());
    let page = run(port.list_collaboration()).expect("page");
    assert!(page.can_write);
    assert!(!page.can_review);
    assert_eq!(page.relations[0].target_id, "t1");
    assert_eq!(page.cards[0].owner_name.as_deref(), Some("Tech One"));
    assert!(page.cards[0].owner_eligible);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/collaboration"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let port = http(Rec::new(
        200,
        &COLLAB_BODY.replace("\"fieldOnlyRelations\":true", "\"fieldOnlyRelations\":false"),
    ));
    let err = run(port.list_collaboration()).expect_err("malformed workspace must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
}

#[test]
fn http_collab_create_relation_shape_and_conflict() {
    let receipt = r#"{"data":{"id":"record-relation-k1","version":1,"status":"active"},"context":{}}"#;
    let page = COLLAB_BODY.replace("\"id\":\"rel1\"", "\"id\":\"record-relation-k1\"");
    let seq = SeqB::new(&[(200, receipt), (200, &page)]);
    let port = seq_http(seq.clone());
    let got = run(port.create_relation(
        "field_service_order",
        "job1",
        "support_ticket",
        "t1",
        "related",
        "Linked for follow-up",
        "k1",
    ))
    .expect("receipt");
    assert_eq!(got.id, "record-relation-k1");
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.starts_with("POST {"));
    assert!(calls[0].0.contains("\"entity\":\"relation\""));
    assert!(calls[0].0.contains("\"sourceId\":\"job1\""));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/collaboration"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("k1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(calls[1].0, "GET");
    let seq = SeqB::new(&[(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    )]);
    let port = seq_http(seq);
    let err = run(port.create_relation(
        "field_service_order",
        "job1",
        "support_ticket",
        "t1",
        "related",
        "Linked for follow-up",
        "k2",
    ))
    .expect_err("denied link must fail");
    assert_eq!(err, ServiceError::Forbidden);
}

fn w_job(status: &str, version: i64) -> String {
    format!(
        r#"{{"data":{{"order":{{"id":"job1","version":{version},"status":"{status}","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null,"can_work":1,"can_release_billing":0}},"spares":{{"stock":[],"lots":[]}},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"canUseParts":true,"billing":null}},"context":{{"companyId":"co1"}}}}"#
    )
}

fn w_recovery_detail(status: &str, action: &str, actor: &str, reason: &str) -> String {
    format!(
        r#"{{"data":{{"order":{{"id":"job1","version":5,"status":"{status}","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null,"can_work":1,"can_release_billing":0}},"spares":{{"stock":[],"lots":[]}},"parts":[],"consumptions":[],"history":[{{"id":"evt1","version":5,"action":"{action}","actor_id":"{actor}","reason":"{reason}","status":"{status}","technician_id":"tech1","scheduled_at":1700003600000}}],"canEditVisitFiles":false,"canUseParts":true,"billing":null}},"context":{{"companyId":"co1"}}}}"#
    )
}

const W_EXC: &str = r#"{"data":{"row":{"id":"exc1","title":"Missed visit","issue":"No answer","status":"acknowledged","priority":"high","area":"field","source_id":"job1","version":4,"owner_id":"user1","policy_id":"pol1"},"history":[{"action":"acknowledge"}],"source":{"kind":"field_service_order","id":"job1","title":"Compressor fault","status":"open","version":3},"canWrite":true,"canReview":false,"actorId":"user1"},"context":{}}"#;
const W_ACK_EXC: (u16, &str) = (200, r#"{"data":{"id":"exc1","status":"acknowledged","version":4},"context":{}}"#);
const W_REOPEN_ACK: (u16, &str) = (200, r#"{"data":{"id":"exc1","status":"in_progress","version":6},"context":{}}"#);
const W_REOPEN_EXC: &str = r#"{"data":{"row":{"id":"exc1","title":"Missed visit","issue":"No answer","status":"in_progress","priority":"high","area":"field","source_id":"job1","version":6,"owner_id":"user1","policy_id":"pol1"},"history":[{"id":"operations-event-kexc-reopen-1","exception_id":"exc1","version":6,"action":"reopen","actor_id":"user1","reason":"Visit still blocked","status":"in_progress"}],"source":{"kind":"field_service_order","id":"job1","title":"Compressor fault","status":"open","version":3},"canWrite":true,"canReview":true,"actorId":"user1"},"context":{}}"#;

const W_OPEN: &str = r#"{"data":{"row":{"id":"operations-exception-k1","title":"Site locked","issue":"Gate locked on arrival","status":"open","priority":"high","area":"field","source_id":"job1","version":1,"owner_id":"user1","policy_id":"pol1"},"history":[],"source":{"kind":"field_service_order","id":"job1","title":"Compressor fault","status":"open","version":3},"canWrite":true,"canReview":false,"actorId":"user1"},"context":{}}"#;

const W_FORBIDDEN: (u16, &str) = (
    403,
    r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
);
const W_GONE_JOB: (u16, &str) = (
    404,
    r#"{"error":{"code":"FIELD_SERVICE_ORDER_NOT_FOUND","message":"Order not found"}}"#,
);
const W_GONE_EXC: (u16, &str) = (
    404,
    r#"{"error":{"code":"OPERATIONS_EXCEPTION_NOT_FOUND","message":"Exception not found"}}"#,
);
const W_ACK: (u16, &str) = (200, r#"{"data":{},"context":{}}"#);
const W_DISPATCHED: (u16, &str) = (
    200,
    r#"{"data":{"id":"job1","status":"dispatched","version":4},"context":{}}"#,
);
const W_SCHEDULED: (u16, &str) = (
    200,
    r#"{"data":{"id":"job1","status":"scheduled","version":4},"context":{}}"#,
);
const W_COMPLETED: (u16, &str) = (
    200,
    r#"{"data":{"id":"job1","status":"completed","version":5},"context":{}}"#,
);
const W_COMPLETE_VISIT: (u16, &str) = (
    200,
    r#"{"context":{"companyId":"co1"},"receipt":{"id":"job1","status":"completed","version":5},"order":{"id":"job1","status":"completed","version":5},"event":{"version":5,"action":"complete","actorId":"tech1","reason":"Work finished and tested","status":"completed","technicianId":"tech1","scheduledAt":1700003600000,"laborMinutes":90,"evidence":"Photo of repaired compressor","customerConfirmation":"Site manager confirmed by phone"}}"#,
);

fn w_rel(id: &str, version: i64) -> String {
    format!(
        r#"{{"id":"{id}","company_id":"co1","branch_id":null,"department_id":null,"source_type":"field_service_order","source_id":"job1","source_version":3,"target_type":"support_ticket","target_id":"t1","target_version":2,"relation":"related","status":"active","reason":"Linked for follow-up","created_by":"user1","removed_by":null,"removed_at":null,"version":{version},"created_at":1700000000000,"updated_at":1700000000000}}"#
    )
}

fn w_card(id: &str, status: &str, version: i64, evidence: Option<&str>) -> String {
    let evidence = match evidence {
        Some(text) => format!("\"{text}\""),
        None => "null".to_owned(),
    };
    format!(
        r#"{{"id":"{id}","company_id":"co1","branch_id":"bkk","department_id":null,"source_type":"field_service_order","source_id":"job1","source_version":3,"title":"Confirm site access","owner_id":"user1","owner_name":"User One","due_at":1800000000000,"status":"{status}","completion_evidence":{evidence},"created_by":"user2","version":{version},"created_at":1700000000000,"updated_at":1700000000000,"owner_eligible":1,"source_title":"Compressor fault","source_href":"/field-service/job1"}}"#
    )
}

fn w_page(rels: &str, cards: &str) -> String {
    format!(
        r#"{{"data":{{"relations":[{rels}],"cards":[{cards}],"people":[{{"id":"user1","name":"User One"}}],"sourceTypes":["field_service_order","support_ticket"],"fieldOnlyRelations":true,"cardSourceTypes":["field_service_order"],"work":[],"canWrite":true,"canReview":true}},"context":{{}}}}"#
    )
}

#[test]
fn http_visit_schedule_posts_then_rereads() {
    let seq = SeqB::new(&[W_SCHEDULED, (200, &w_job("scheduled", 4))]);
    let port = seq_http(seq.clone());
    let job = run(port.visit_action(
        "job1",
        DispatchAction::Schedule,
        3,
        Some("tech1"),
        Some(1_700_003_600_000),
        "Booked visit",
        "kw-sched-1",
    ))
    .expect("scheduled job");
    assert_eq!(job.status, "scheduled");
    assert_eq!(job.version, 4);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.starts_with("POST {"));
    assert!(calls[0].0.contains(r#""action":"schedule""#));
    assert!(calls[0].0.contains(r#""technicianId":"tech1""#));
    assert!(calls[0].0.contains(r#""scheduledAt":1700003600000"#));
    assert!(calls[0].0.contains(r#""expectedVersion":3"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kw-sched-1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/orders/job1/detail"
    );
}

#[test]
fn http_visit_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    let err = run(port.visit_action(
        "job1",
        DispatchAction::Schedule,
        3,
        None,
        Some(1_700_003_600_000),
        "Book it",
        "kw-val-1",
    ))
    .expect_err("schedule without technician must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    let err = run(port.visit_action(
        "job1",
        DispatchAction::Dispatch,
        3,
        None,
        None,
        "no",
        "kw-val-2",
    ))
    .expect_err("short reason must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    assert!(seq.calls().is_empty());
}

#[test]
fn http_visit_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = run(port.visit_action(
        "job1",
        DispatchAction::Start,
        3,
        None,
        None,
        "Begin work",
        "kw-forbid-1",
    ))
    .expect_err("denied visit must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST {"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kw-forbid-1"));
}

#[test]
fn http_visit_result_unknown_when_reread_missing() {
    let seq = SeqB::new(&[W_DISPATCHED, W_GONE_JOB]);
    let port = seq_http(seq.clone());
    let err = run(port.visit_action(
        "job1",
        DispatchAction::Dispatch,
        3,
        None,
        None,
        "Ready now",
        "kw-unknown-1",
    ))
    .expect_err("unverifiable save must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the updated job could not be re-read. Refresh the jobs list.".to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_visit_action_rejects_wrong_receipt_without_readback() {
    let seq = SeqB::new(&[(
        200,
        r#"{"data":{"id":"job2","status":"dispatched","version":4},"context":{}}"#,
    )]);
    let port = seq_http(seq.clone());
    let err = run(port.visit_action(
        "job1",
        DispatchAction::Dispatch,
        3,
        None,
        None,
        "Ready now",
        "kw-receipt-1",
    ))
    .expect_err("wrong record receipt must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the job receipt could not be verified. Refresh the jobs list.".to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 1);
}

#[test]
fn http_complete_visit_posts_then_rereads() {
    let seq = SeqB::new(&[W_COMPLETED, W_COMPLETE_VISIT, (200, &w_job("completed", 5))]);
    let port = seq_http(seq.clone());
    let job = run(port.complete_visit(
        "job1",
        4,
        90,
        "Photo of repaired compressor",
        "Site manager confirmed by phone",
        "Work finished and tested",
        "kcomplete-1",
    ))
    .expect("completed job");
    assert_eq!(job.status, "completed");
    assert_eq!(job.version, 5);
    let calls = seq.calls();
    assert_eq!(calls.len(), 3);
    assert!(calls[0].0.contains(r#""action":"complete""#));
    assert!(calls[0].0.contains(r#""laborMinutes":90"#));
    assert!(calls[0].0.contains(r#""expectedVersion":4"#));
    assert!(calls[0]
        .0
        .contains(r#""evidence":"Photo of repaired compressor""#));
    assert!(calls[0]
        .0
        .contains(r#""customerConfirmation":"Site manager confirmed by phone""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kcomplete-1"));
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/visits/kcomplete-1"
    );
    assert_eq!(calls[2].0, "GET");
    assert_eq!(
        calls[2].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/orders/job1/detail"
    );
}

#[test]
fn http_complete_visit_unverified_when_stored_evidence_differs() {
    let seq = SeqB::new(&[
        W_COMPLETED,
        (
            200,
            r#"{"context":{"companyId":"co1"},"receipt":{"id":"job1","status":"completed","version":5},"order":{"id":"job1","status":"completed","version":5},"event":{"version":5,"action":"complete","actorId":"tech1","reason":"Work finished and tested","status":"completed","technicianId":"tech1","scheduledAt":1700003600000,"laborMinutes":90,"evidence":"Different evidence captured","customerConfirmation":"Site manager confirmed by phone"}}"#,
        ),
    ]);
    let port = seq_http(seq.clone());
    let err = run(port.complete_visit(
        "job1",
        4,
        90,
        "Photo of repaired compressor",
        "Site manager confirmed by phone",
        "Work finished and tested",
        "kcomplete-evidence-1",
    ))
    .expect_err("stored evidence differs must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the visit completion receipt could not be verified. Refresh the job."
                .to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_complete_visit_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    let err = run(port.complete_visit(
        "job1",
        4,
        90,
        "no",
        "Site manager confirmed by phone",
        "Work finished and tested",
        "kcomplete-val-1",
    ))
    .expect_err("short evidence must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    let err = run(port.complete_visit(
        "job1",
        4,
        -1,
        "Photo of repaired compressor",
        "Site manager confirmed by phone",
        "Work finished and tested",
        "kcomplete-val-2",
    ))
    .expect_err("negative labor must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    assert!(seq.calls().is_empty());
}

#[test]
fn http_complete_visit_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = run(port.complete_visit(
        "job1",
        4,
        90,
        "Photo of repaired compressor",
        "Site manager confirmed by phone",
        "Work finished and tested",
        "kcomplete-forbid-1",
    ))
    .expect_err("denied completion must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"complete""#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("kcomplete-forbid-1")
    );
}

#[test]
fn http_complete_visit_result_unknown_when_reread_missing() {
    let seq = SeqB::new(&[W_COMPLETED, W_GONE_JOB]);
    let port = seq_http(seq.clone());
    let err = run(port.complete_visit(
        "job1",
        4,
        90,
        "Photo of repaired compressor",
        "Site manager confirmed by phone",
        "Work finished and tested",
        "kcomplete-unknown-1",
    ))
    .expect_err("unverifiable completion must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the updated job could not be re-read. Refresh the jobs list.".to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_complete_visit_rejects_partial_receipt_without_readback() {
    let seq = SeqB::new(&[(
        200,
        r#"{"data":{"id":"job1","version":5},"context":{}}"#,
    )]);
    let port = seq_http(seq.clone());
    let err = run(port.complete_visit(
        "job1",
        4,
        90,
        "Photo of repaired compressor",
        "Site manager confirmed by phone",
        "Work finished and tested",
        "kcomplete-receipt-1",
    ))
    .expect_err("partial receipt must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the job receipt could not be verified. Refresh the jobs list.".to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 1);
}

#[test]
fn http_resume_visit_posts_then_rereads() {
    let detail = w_recovery_detail("in_visit", "resume", "fresh-user", "Access restored");
    let seq = SeqB::new(&[(200, r#"{"data":{"id":"job1","status":"in_visit","version":5},"context":{}}"#), (200, &detail)]);
    let port = seq_http(seq.clone());
    let job = run(port.resume_visit("job1", 4, "Access restored", "kresume-1"))
        .expect("resumed job");
    assert_eq!(job.status, "in_visit");
    assert_eq!(job.version, 5);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.contains(r#""action":"resume""#));
    assert!(calls[0].0.contains(r#""expectedVersion":4"#));
    assert!(calls[0].0.contains(r#""reason":"Access restored""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kresume-1"));
    assert_eq!(calls[1].0, "GET");
}

#[test]
fn http_resume_visit_unverified_when_stored_actor_differs() {
    let detail = w_recovery_detail("in_visit", "resume", "tech2", "Access restored");
    let seq = SeqB::new(&[(200, r#"{"data":{"id":"job1","status":"in_visit","version":5},"context":{}}"#), (200, &detail)]);
    let port = seq_http(seq.clone()).with_context_user("tech1");
    let err = run(port.resume_visit("job1", 4, "Access restored", "kresume-actor-1"))
        .expect_err("stored actor mismatch must fail closed");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the updated job could not be re-read. Refresh the jobs list.".to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_resume_visit_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    let err = run(port.resume_visit("job1", 4, "no", "kresume-val-1"))
        .expect_err("short reason must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    let err = run(port.resume_visit("job1", 0, "Access restored", "kresume-val-2"))
        .expect_err("stale version must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    assert!(seq.calls().is_empty());
}

#[test]
fn http_resume_visit_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = run(port.resume_visit("job1", 4, "Access restored", "kresume-forbid-1"))
        .expect_err("denied resume must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"resume""#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("kresume-forbid-1")
    );
}

#[test]
fn http_resume_visit_result_unknown_when_reread_missing() {
    let seq = SeqB::new(&[(200, r#"{"data":{"id":"job1","status":"in_visit","version":5},"context":{}}"#), W_GONE_JOB]);
    let port = seq_http(seq.clone());
    let err = run(port.resume_visit("job1", 4, "Access restored", "kresume-unknown-1"))
        .expect_err("unverifiable resume must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the updated job could not be re-read. Refresh the jobs list.".to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_report_visit_exception_posts_then_rereads() {
    let detail = w_recovery_detail("exception", "exception", "fresh-user", "No access to plant room");
    let seq = SeqB::new(&[(200, r#"{"data":{"id":"job1","status":"exception","version":5},"context":{}}"#), (200, &detail)]);
    let port = seq_http(seq.clone());
    let job = run(port.report_visit_exception(
        "job1",
        4,
        "No access to plant room",
        "kvexc-1",
    ))
    .expect("exception job");
    assert_eq!(job.status, "exception");
    assert_eq!(job.version, 5);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.contains(r#""action":"exception""#));
    assert!(calls[0].0.contains(r#""expectedVersion":4"#));
    assert!(calls[0].0.contains(r#""reason":"No access to plant room""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kvexc-1"));
    assert_eq!(calls[1].0, "GET");
}

#[test]
fn http_report_visit_exception_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    let err = run(port.report_visit_exception("job1", 4, "no", "kvexc-val-1"))
        .expect_err("short reason must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    assert!(seq.calls().is_empty());
}

#[test]
fn http_report_visit_exception_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = run(port.report_visit_exception(
        "job1",
        4,
        "No access to plant room",
        "kvexc-forbid-1",
    ))
    .expect_err("denied exception report must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"exception""#));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kvexc-forbid-1"));
}

#[test]
fn http_report_visit_exception_result_unknown_when_reread_missing() {
    let seq = SeqB::new(&[(200, r#"{"data":{"id":"job1","status":"exception","version":5},"context":{}}"#), W_GONE_JOB]);
    let port = seq_http(seq.clone());
    let err = run(port.report_visit_exception(
        "job1",
        4,
        "No access to plant room",
        "kvexc-unknown-1",
    ))
    .expect_err("unverifiable exception report must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the updated job could not be re-read. Refresh the jobs list.".to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_release_billing_posts_then_rereads() {
    let detail = r#"{"data":{"order":{"id":"job1","version":6,"status":"billed","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null,"can_work":1,"can_release_billing":1},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[{"id":"event-complete-1","version":5,"action":"complete","status":"completed","actor_id":"tech1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Work finished and tested","details_json":"{\"laborMinutes\":90,\"evidence\":\"Photo of repaired compressor\",\"customerConfirmation\":\"Site manager confirmed by phone\"}"},{"id":"service-order-event-kbilling-1","version":6,"action":"release-billing","status":"billed","actor_id":"reviewer1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Evidence reviewed and priced"}],"canEditVisitFiles":false,"canUseParts":false,"billing":{"id":"field-billing-kbilling-1","order_id":"job1","currency":"THB","amount_minor":1500,"status":"released","source_order_version":6,"released_by":"reviewer1","reason":"Evidence reviewed and priced","invoice_id":null}},"context":{"companyId":"co1"}}"#;
    let seq = SeqB::new(&[(200, r#"{"data":{"id":"job1","status":"billed","version":6},"context":{}}"#), (200, detail)]);
    let port = seq_http(seq.clone());
    let receipt = run(port.release_billing(
        "job1",
        5,
        "Evidence reviewed and priced",
        "kbilling-1",
    ))
    .expect("billed job");
    assert_eq!(receipt.job.status, "billed");
    assert_eq!(receipt.job.version, 6);
    assert!(receipt.job.can_release_billing);
    assert_eq!(receipt.invoice_href, None);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.contains(r#""action":"release-billing""#));
    assert!(calls[0].0.contains(r#""expectedVersion":5"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kbilling-1"));
    assert_eq!(calls[1].0, "GET");
}

#[test]
fn http_release_billing_carries_invoice_href_when_finance_read() {
    let detail = r#"{"data":{"order":{"id":"job1","version":6,"status":"billed","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null,"can_work":1,"can_release_billing":1},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[{"id":"event-complete-1","version":5,"action":"complete","status":"completed","actor_id":"tech1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Work finished and tested","details_json":"{\"laborMinutes\":90,\"evidence\":\"Photo of repaired compressor\",\"customerConfirmation\":\"Site manager confirmed by phone\"}"},{"id":"service-order-event-kbilling-1","version":6,"action":"release-billing","status":"billed","actor_id":"reviewer1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Evidence reviewed and priced"}],"canEditVisitFiles":false,"canUseParts":false,"billing":{"id":"field-billing-kbilling-1","order_id":"job1","currency":"THB","amount_minor":1500,"status":"released","source_order_version":6,"released_by":"reviewer1","reason":"Evidence reviewed and priced","invoice_id":"field-invoice-kbilling-1"}},"context":{"companyId":"co1","permissions":["finance.read"]}}"#;
    let seq = SeqB::new(&[(200, r#"{"data":{"id":"job1","status":"billed","version":6},"context":{}}"#), (200, detail)]);
    let port = seq_http(seq.clone());
    let receipt = run(port.release_billing(
        "job1",
        5,
        "Evidence reviewed and priced",
        "kbilling-1",
    ))
    .expect("billed receipt");
    assert_eq!(receipt.job.status, "billed");
    assert_eq!(
        receipt.invoice_href.as_deref(),
        Some("/finance/invoices/field-invoice-kbilling-1")
    );
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_release_billing_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    let err = run(port.release_billing("job1", 5, "no", "kbilling-val-1"))
        .expect_err("short reason must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    assert!(seq.calls().is_empty());
}

#[test]
fn http_release_billing_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = run(port.release_billing(
        "job1",
        5,
        "Evidence reviewed and priced",
        "kbilling-forbid-1",
    ))
    .expect_err("denied billing release must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"release-billing""#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("kbilling-forbid-1")
    );
}

#[test]
fn http_release_billing_result_unknown_when_reread_missing() {
    let seq = SeqB::new(&[(200, r#"{"data":{"id":"job1","status":"billed","version":6},"context":{}}"#), W_GONE_JOB]);
    let port = seq_http(seq.clone());
    let err = run(port.release_billing(
        "job1",
        5,
        "Evidence reviewed and priced",
        "kbilling-unknown-1",
    ))
    .expect_err("unverifiable billing release must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the updated job could not be re-read. Refresh the jobs list.".to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_release_billing_unverified_when_invoice_differs_from_release() {
    let detail = r#"{"data":{"order":{"id":"job1","version":6,"status":"billed","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null,"can_work":1,"can_release_billing":1},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[{"id":"event-complete-1","version":5,"action":"complete","status":"completed","actor_id":"tech1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Work finished and tested","details_json":"{\"laborMinutes\":90,\"evidence\":\"Photo of repaired compressor\",\"customerConfirmation\":\"Site manager confirmed by phone\"}"},{"id":"service-order-event-kbilling-other-1","version":6,"action":"release-billing","status":"billed","actor_id":"reviewer1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Evidence reviewed and priced"}],"canEditVisitFiles":false,"canUseParts":false,"billing":{"id":"field-billing-kbilling-other-1","order_id":"job1","currency":"THB","amount_minor":1500,"status":"released","source_order_version":6,"released_by":"reviewer1","reason":"Evidence reviewed and priced","invoice_id":"field-invoice-other"}},"context":{"companyId":"co1","permissions":["finance.read"]}}"#;
    let seq = SeqB::new(&[(200, r#"{"data":{"id":"job1","status":"billed","version":6},"context":{}}"#), (200, detail)]);
    let port = seq_http(seq.clone());
    let err = run(port.release_billing(
        "job1",
        5,
        "Evidence reviewed and priced",
        "kbilling-other-1",
    ))
    .expect_err("invoice from another release must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the updated job could not be re-read. Refresh the jobs list.".to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_reserve_part_posts_verifies_and_reads_back() {
    let seq = SeqB::new(&[
        (
            200,
            r#"{"data":{"id":"job1","status":"open","version":4},"context":{}}"#,
        ),
        (
            200,
            r#"{"id":"field-part-k1","orderId":"job1","warehouseId":"wh1","productId":"p1","quantityMilli":2500,"consumedMilli":0,"releasedMilli":0,"expiresAt":1800000000000}"#,
        ),
        (200, &w_job("open", 4)),
    ]);
    let port = seq_http(seq.clone());
    let reservation = run(port.reserve_part(
        "job1",
        3,
        "wh1",
        "p1",
        2500,
        1_800_000_000_000,
        "Needed for repair",
        "k1",
    ))
    .expect("reservation");
    assert_eq!(reservation.id, "field-part-k1");
    assert_eq!(reservation.order_id, "job1");
    assert_eq!(reservation.warehouse_id, "wh1");
    assert_eq!(reservation.product_id, "p1");
    assert_eq!(reservation.quantity_milli, 2500);
    assert_eq!(reservation.expires_at, 1_800_000_000_000);
    let calls = seq.calls();
    assert_eq!(calls.len(), 3);
    assert!(calls[0].0.contains(r#""action":"reserve-part""#));
    assert!(calls[0].0.contains(r#""warehouseId":"wh1""#));
    assert!(calls[0].0.contains(r#""productId":"p1""#));
    assert!(calls[0].0.contains(r#""quantityMilli":2500"#));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("k1"));
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/job1/parts-reservations/field-part-k1"
    );
    assert_eq!(
        calls[2].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/orders/job1/detail"
    );
}

#[test]
fn http_reserve_part_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    let err = run(port.reserve_part(
        "job1",
        3,
        "",
        "p1",
        2500,
        1_800_000_000_000,
        "Needed for repair",
        "kreserve-val-1",
    ))
    .expect_err("missing warehouse must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    let err = run(port.reserve_part(
        "job1",
        3,
        "wh1",
        "p1",
        0,
        1_800_000_000_000,
        "Needed for repair",
        "kreserve-val-2",
    ))
    .expect_err("zero quantity must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    assert!(seq.calls().is_empty());
}

#[test]
fn http_reserve_part_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = run(port.reserve_part(
        "job1",
        3,
        "wh1",
        "p1",
        2500,
        1_800_000_000_000,
        "Needed for repair",
        "kreserve-forbid-1",
    ))
    .expect_err("denied reserve must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"reserve-part""#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("kreserve-forbid-1")
    );
}

#[test]
fn http_reserve_part_result_unknown_on_receipt_mismatch() {
    let seq = SeqB::new(&[(
        200,
        r#"{"data":{"id":"job1","status":"open","version":9},"context":{}}"#,
    )]);
    let port = seq_http(seq.clone());
    let err = run(port.reserve_part(
        "job1",
        3,
        "wh1",
        "p1",
        2500,
        1_800_000_000_000,
        "Needed for repair",
        "k1",
    ))
    .expect_err("mismatched receipt must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the reservation receipt could not be verified. Refresh the job."
                .to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 1);
}

#[test]
fn http_exception_action_posts_then_rereads() {
    let seq = SeqB::new(&[W_ACK_EXC, (200, W_EXC)]);
    let port = seq_http(seq.clone());
    let exc = run(port.exception_action(
        "exc1",
        ExceptionAction::Acknowledge,
        3,
        None,
        None,
        None,
        "Seen now",
        "kexcact-1",
    ))
    .expect("acknowledged exception");
    assert_eq!(exc.id, "exc1");
    assert_eq!(exc.status, "acknowledged");
    assert_eq!(exc.version, 4);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.contains(r#""action":"acknowledge""#));
    assert!(calls[0].0.contains(r#""expectedVersion":3"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations/exc1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kexcact-1"));
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations/exc1"
    );
}

#[test]
fn http_reopen_exception_posts_receipt_then_rereads() {
    let seq = SeqB::new(&[W_REOPEN_ACK, (200, W_REOPEN_EXC)]);
    let port = seq_http(seq.clone());
    let exc = run(port.exception_action(
        "exc1",
        ExceptionAction::Reopen,
        5,
        None,
        None,
        None,
        "Visit still blocked",
        "kexc-reopen-1",
    ))
    .expect("reopened exception");
    assert_eq!(exc.id, "exc1");
    assert_eq!(exc.status, "in_progress");
    assert_eq!(exc.version, 6);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.contains(r#""action":"reopen""#));
    assert!(calls[0].0.contains(r#""expectedVersion":5"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations/exc1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kexc-reopen-1"));
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations/exc1"
    );
}

#[test]
fn http_reopen_exception_wrong_receipt_holds_without_readback() {
    let seq = SeqB::new(&[(
        200,
        r#"{"data":{"id":"exc1","status":"closed","version":6},"context":{}}"#,
    )]);
    let port = seq_http(seq.clone());
    let err = run(port.exception_action(
        "exc1",
        ExceptionAction::Reopen,
        5,
        None,
        None,
        None,
        "Visit still blocked",
        "kexc-reopen-2",
    ))
    .expect_err("wrong receipt must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the exception receipt could not be verified. Refresh the exceptions list."
                .to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 1);
}

#[test]
fn http_exception_action_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    let err = run(port.exception_action(
        "exc1",
        ExceptionAction::Assign,
        3,
        None,
        None,
        None,
        "Take it",
        "kexcact-val-1",
    ))
    .expect_err("assign without owner must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    let err = run(port.exception_action(
        "exc1",
        ExceptionAction::Prioritize,
        3,
        None,
        None,
        Some("urgent"),
        "Raise it",
        "kexcact-val-2",
    ))
    .expect_err("bad priority must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    assert!(seq.calls().is_empty());
}

#[test]
fn http_exception_action_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = run(port.exception_action(
        "exc1",
        ExceptionAction::Start,
        3,
        None,
        None,
        None,
        "Begin work",
        "kexcact-forbid-1",
    ))
    .expect_err("denied exception action must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"start""#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("kexcact-forbid-1")
    );
}

#[test]
fn http_exception_action_result_unknown_when_reread_missing() {
    let seq = SeqB::new(&[W_ACK_EXC, W_GONE_EXC]);
    let port = seq_http(seq.clone());
    let err = run(port.exception_action(
        "exc1",
        ExceptionAction::Acknowledge,
        3,
        None,
        None,
        None,
        "Seen now",
        "kexcact-unknown-1",
    ))
    .expect_err("unverifiable exception action must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the updated exception could not be re-read. Refresh the exceptions list."
                .to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_acknowledge_exception_wrong_receipt_holds_without_readback() {
    let seq = SeqB::new(&[(
        200,
        r#"{"data":{"id":"exc1","status":"open","version":4},"context":{}}"#,
    )]);
    let port = seq_http(seq.clone());
    let err = run(port.exception_action(
        "exc1",
        ExceptionAction::Acknowledge,
        3,
        None,
        None,
        None,
        "Seen now",
        "kexcact-ack-wrong-1",
    ))
    .expect_err("wrong receipt must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the exception receipt could not be verified. Refresh the exceptions list."
                .to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 1);
}

#[test]
fn http_open_exception_posts_then_rereads() {
    let seq = SeqB::new(&[
        (
            200,
            r#"{"data":{"id":"operations-exception-k1","status":"open","version":1},"context":{}}"#,
        ),
        (200, W_OPEN),
    ]);
    let port = seq_http(seq.clone());
    let exc = run(port.open_exception(
        "job1",
        3,
        "pol1",
        2,
        "Site locked",
        "Gate locked on arrival",
        "high",
        "user1",
        "k1",
    ))
    .expect("opened exception");
    assert_eq!(exc.id, "operations-exception-k1");
    assert_eq!(exc.source_id, "job1");
    assert_eq!(exc.title, "Site locked");
    assert_eq!(exc.status, "open");
    assert_eq!(exc.version, 1);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.contains(r#""entity":"exception""#));
    assert!(calls[0].0.contains(r#""id":"job1""#));
    assert!(calls[0].0.contains(r#""policyId":"pol1""#));
    assert!(calls[0].0.contains(r#""ownerId":"user1""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("k1"));
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations/operations-exception-k1"
    );
}

#[test]
fn http_open_exception_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    let err = run(port.open_exception(
        "job1",
        3,
        "pol1",
        2,
        "no",
        "Gate locked on arrival",
        "high",
        "user1",
        "kopen-val-1",
    ))
    .expect_err("short title must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    let err = run(port.open_exception(
        "job1",
        3,
        "pol1",
        2,
        "Site locked",
        "Gate locked on arrival",
        "urgent",
        "user1",
        "kopen-val-2",
    ))
    .expect_err("bad priority must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    assert!(seq.calls().is_empty());
}

#[test]
fn http_open_exception_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = run(port.open_exception(
        "job1",
        3,
        "pol1",
        2,
        "Site locked",
        "Gate locked on arrival",
        "high",
        "user1",
        "kopen-forbid-1",
    ))
    .expect_err("denied open must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""entity":"exception""#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("kopen-forbid-1")
    );
}

#[test]
fn http_open_exception_unknown_receipt_holds_replay_lock() {
    use erpx_service_product_ui::screens::{open_receipt_matches, open_replay_held, OpenDraft};
    let seq = SeqB::new(&[(
        200,
        r#"{"data":{"id":"operations-exception-other","status":"open","version":1},"context":{}}"#,
    )]);
    let port = seq_http(seq.clone());
    let err = run(port.open_exception(
        "job1",
        3,
        "pol1",
        2,
        "Site locked",
        "Gate locked on arrival",
        "high",
        "user1",
        "k1",
    ))
    .expect_err("unbound receipt must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the exception receipt could not be verified. Refresh the exceptions list."
                .to_owned()
        )
    );
    assert_eq!(seq.calls().len(), 1);
    let draft = OpenDraft {
        job_id: "job1".to_owned(),
        source_version: 3,
        policy_id: "pol1".to_owned(),
        policy_version: 2,
        title: "Site locked".to_owned(),
        issue: "Gate locked on arrival".to_owned(),
        priority: "high".to_owned(),
        owner_id: "user1".to_owned(),
        key: "k1".to_owned(),
    };
    assert!(open_replay_held(Some(&draft), "job1", Some(&err)));
    assert!(retryable(&err));
    assert!(!open_replay_held(Some(&draft), "job2", Some(&err)));
    assert!(!open_replay_held(None, "job1", Some(&err)));
    assert!(!open_replay_held(
        Some(&draft),
        "job1",
        Some(&ServiceError::Conflict("changed".to_owned(), None))
    ));
    let mut good = Exception {
        id: "operations-exception-k1".to_owned(),
        title: "Site locked".to_owned(),
        issue: "Gate locked on arrival".to_owned(),
        status: "open".to_owned(),
        priority: "high".to_owned(),
        area: "field".to_owned(),
        source_id: "job1".to_owned(),
        version: 1,
        resolved_by: None,
    };
    assert!(open_receipt_matches(&draft, &good));
    good.id = "operations-exception-k2".to_owned();
    assert!(!open_receipt_matches(&draft, &good));
}

#[test]
fn http_create_relation_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    let err = run(port.create_relation(
        "field_service_order",
        "job1",
        "field_service_order",
        "job1",
        "related",
        "Link them",
        "krel-val-1",
    ))
    .expect_err("self link must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    let err = run(port.create_relation(
        "field_service_order",
        "job1",
        "support_ticket",
        "t1",
        "owns",
        "Link them",
        "krel-val-2",
    ))
    .expect_err("unknown relation must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    assert!(seq.calls().is_empty());
}

#[test]
fn http_create_relation_result_unknown_on_receipt_mismatch() {
    let seq = SeqB::new(&[(
        200,
        r#"{"data":{"id":"record-relation-other","version":1,"status":"active"},"context":{}}"#,
    )]);
    let port = seq_http(seq.clone());
    let err = run(port.create_relation(
        "field_service_order",
        "job1",
        "support_ticket",
        "t1",
        "related",
        "Linked for follow-up",
        "k1",
    ))
    .expect_err("foreign receipt must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the collaboration receipt could not be verified. Refresh the list."
                .to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 1);
}

#[test]
fn http_remove_relation_posts_and_rereads_absent() {
    let seq = SeqB::new(&[
        (
            200,
            r#"{"data":{"id":"rel1","version":2,"status":"removed"},"context":{}}"#,
        ),
        (200, &w_page("", "")),
    ]);
    let port = seq_http(seq.clone());
    let got = run(port.remove_relation("rel1", 1, "Duplicate link", "krm-1"))
        .expect("removed receipt");
    assert_eq!(got.id, "rel1");
    assert_eq!(got.version, 2);
    assert_eq!(got.status, "removed");
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.contains(r#""entity":"relation""#));
    assert!(calls[0].0.contains(r#""action":"remove""#));
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/collaboration"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("krm-1"));
    assert_eq!(calls[1].0, "GET");
}

#[test]
fn http_remove_relation_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    let err = run(port.remove_relation("rel1", 0, "Duplicate link", "krm-val-1"))
        .expect_err("stale version must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    let err = run(port.remove_relation("", 1, "Duplicate link", "krm-val-2"))
        .expect_err("empty id must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    assert!(seq.calls().is_empty());
}

#[test]
fn http_remove_relation_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = run(port.remove_relation("rel1", 1, "Duplicate link", "krm-forbid-1"))
        .expect_err("denied unlink must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"remove""#));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("krm-forbid-1"));
}

#[test]
fn http_remove_relation_result_unknown_when_still_present() {
    let seq = SeqB::new(&[
        (
            200,
            r#"{"data":{"id":"rel1","version":2,"status":"removed"},"context":{}}"#,
        ),
        (200, &w_page(&w_rel("rel1", 1), "")),
    ]);
    let port = seq_http(seq.clone());
    let err = run(port.remove_relation("rel1", 1, "Duplicate link", "krm-unknown-1"))
        .expect_err("still-present link must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the updated collaboration list could not be re-read. Refresh the list."
                .to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_create_card_posts_and_rereads() {
    let seq = SeqB::new(&[
        (
            200,
            r#"{"data":{"id":"action-card-k1","version":1,"status":"open"},"context":{}}"#,
        ),
        (200, &w_page("", &w_card("action-card-k1", "open", 1, None))),
    ]);
    let port = seq_http(seq.clone());
    let got = run(port.create_card(
        "job1",
        "Confirm site access",
        "user1",
        1_800_000_000_000,
        "Site contact needed",
        "k1",
    ))
    .expect("card receipt");
    assert_eq!(got.id, "action-card-k1");
    assert_eq!(got.version, 1);
    assert_eq!(got.status, "open");
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.contains(r#""sourceId":"job1""#));
    assert!(calls[0].0.contains(r#""title":"Confirm site access""#));
    assert!(calls[0].0.contains(r#""ownerId":"user1""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/collaboration"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("k1"));
    assert_eq!(calls[1].0, "GET");
}

#[test]
fn http_create_card_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    let err = run(port.create_card(
        "job1",
        "no",
        "user1",
        1_800_000_000_000,
        "Site contact needed",
        "kcard-val-1",
    ))
    .expect_err("short title must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    assert!(seq.calls().is_empty());
}

#[test]
fn http_create_card_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = run(port.create_card(
        "job1",
        "Confirm site access",
        "user1",
        1_800_000_000_000,
        "Site contact needed",
        "kcard-forbid-1",
    ))
    .expect_err("denied card create must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""title":"Confirm site access""#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("kcard-forbid-1")
    );
}

#[test]
fn http_create_card_result_unknown_on_receipt_mismatch() {
    let seq = SeqB::new(&[(
        200,
        r#"{"data":{"id":"action-card-other","version":1,"status":"open"},"context":{}}"#,
    )]);
    let port = seq_http(seq.clone());
    let err = run(port.create_card(
        "job1",
        "Confirm site access",
        "user1",
        1_800_000_000_000,
        "Site contact needed",
        "k1",
    ))
    .expect_err("foreign receipt must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the collaboration receipt could not be verified. Refresh the list."
                .to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 1);
}

#[test]
fn http_change_card_complete_posts_and_rereads() {
    let seq = SeqB::new(&[
        (
            200,
            r#"{"data":{"id":"card1","version":3,"status":"completed"},"context":{}}"#,
        ),
        (
            200,
            &w_page("", &w_card("card1", "completed", 3, Some("Gate code shared"))),
        ),
    ]);
    let port = seq_http(seq.clone());
    let got = run(port.change_card(
        "card1",
        CardAct::Complete,
        2,
        None,
        None,
        Some("Gate code shared"),
        "Access confirmed",
        "kchange-1",
    ))
    .expect("completed receipt");
    assert_eq!(got.id, "card1");
    assert_eq!(got.version, 3);
    assert_eq!(got.status, "completed");
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.contains(r#""action":"complete""#));
    assert!(calls[0].0.contains(r#""evidence":"Gate code shared""#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/collaboration"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kchange-1"));
    assert_eq!(calls[1].0, "GET");
}

#[test]
fn http_change_card_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    let err = run(port.change_card(
        "card1",
        CardAct::Complete,
        2,
        None,
        None,
        None,
        "Access confirmed",
        "kchange-val-1",
    ))
    .expect_err("missing evidence must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    let err = run(port.change_card(
        "card1",
        CardAct::Reassign,
        2,
        Some("user2"),
        None,
        None,
        "Owner away",
        "kchange-val-2",
    ))
    .expect_err("missing due time must fail");
    assert!(matches!(err, ServiceError::Invalid(_)));
    assert!(seq.calls().is_empty());
}

#[test]
fn http_change_card_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = run(port.change_card(
        "card1",
        CardAct::Complete,
        2,
        None,
        None,
        Some("Gate code shared"),
        "Access confirmed",
        "kchange-forbid-1",
    ))
    .expect_err("denied card change must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"complete""#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("kchange-forbid-1")
    );
}

#[test]
fn http_change_card_result_unknown_when_reread_stale() {
    let seq = SeqB::new(&[
        (
            200,
            r#"{"data":{"id":"card1","version":3,"status":"completed"},"context":{}}"#,
        ),
        (200, &w_page("", &w_card("card1", "open", 2, None))),
    ]);
    let port = seq_http(seq.clone());
    let err = run(port.change_card(
        "card1",
        CardAct::Complete,
        2,
        None,
        None,
        Some("Gate code shared"),
        "Access confirmed",
        "kchange-unknown-1",
    ))
    .expect_err("stale reread must fail");
    assert_eq!(
        err,
        ServiceError::Unavailable(
            "Saved, but the updated collaboration list could not be re-read. Refresh the list."
                .to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 2);
}

fn texts(mutations: &dioxus::dioxus_vdom::Mutations) -> Vec<String> {
    mutations
        .edits
        .iter()
        .filter_map(|edit| match edit {
            dioxus::dioxus_vdom::Mutation::CreateText { value }
            | dioxus::dioxus_vdom::Mutation::SetText { value } => Some(value.clone()),
            _ => None,
        })
        .collect()
}

fn rendered<P: Clone + 'static>(
    root: fn(P) -> dioxus::prelude::Element,
    props: P,
) -> (String, String) {
    let mut dom = dioxus::prelude::VirtualDom::new_with_props(root, props);
    let first = texts(&dom.rebuild_to_vec());
    let mut all = first.clone();
    for _ in 0..40 {
        dom.process_events();
        all.extend(texts(&dom.render_immediate_to_vec()));
    }
    (first.join("\n"), all.join("\n"))
}

fn has(text: &str, needle: &str) {
    assert!(text.contains(needle), "missing rendered text: {needle}");
}

#[derive(Clone)]
struct HomeProps {
    port: Arc<dyn ServicePort>,
    slug: String,
}

impl PartialEq for HomeProps {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.port, &other.port) && self.slug == other.slug
    }
}

fn home_root(props: HomeProps) -> dioxus::prelude::Element {
    erpx_service_product_ui::screens::ServiceHome(props.port, props.slug)
}

#[derive(Clone)]
struct ListProps {
    port: Arc<dyn ServicePort>,
    slug: String,
}

impl PartialEq for ListProps {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.port, &other.port) && self.slug == other.slug
    }
}

fn job_list_root(props: ListProps) -> dioxus::prelude::Element {
    erpx_service_product_ui::screens::JobList(props.port, props.slug)
}

fn exception_list_root(props: ListProps) -> dioxus::prelude::Element {
    erpx_service_product_ui::screens::ExceptionList(props.port, props.slug)
}

fn collab_root(props: ListProps) -> dioxus::prelude::Element {
    erpx_service_product_ui::screens::CollaborationList(props.port, props.slug)
}

fn customer_root(props: ListProps) -> dioxus::prelude::Element {
    erpx_service_product_ui::screens::CustomerPreparationScreen(props.port, props.slug)
}

fn parts_root(props: ListProps) -> dioxus::prelude::Element {
    erpx_service_product_ui::screens::PartsSetupScreen(props.port, props.slug)
}

fn initial_root(props: ListProps) -> dioxus::prelude::Element {
    erpx_service_product_ui::screens::InitialCountScreen(props.port, props.slug)
}

#[derive(Clone)]
struct RecordProps {
    port: Arc<dyn ServicePort>,
    slug: String,
    id: String,
}

impl PartialEq for RecordProps {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.port, &other.port) && self.slug == other.slug && self.id == other.id
    }
}

fn job_record_root(props: RecordProps) -> dioxus::prelude::Element {
    erpx_service_product_ui::screens::JobRecord(props.port, props.slug, props.id)
}

fn exception_record_root(props: RecordProps) -> dioxus::prelude::Element {
    erpx_service_product_ui::screens::ExceptionRecord(props.port, props.slug, props.id)
}

fn support_root(props: RecordProps) -> dioxus::prelude::Element {
    erpx_service_product_ui::screens::SupportRecord(props.port, props.slug, props.id)
}

fn initial_record_root(props: RecordProps) -> dioxus::prelude::Element {
    erpx_service_product_ui::screens::InitialCountRecordScreen(props.port, props.slug, props.id)
}

fn arc_port(mock: Mock) -> Arc<dyn ServicePort> {
    Arc::new(mock)
}

fn empty_mock() -> Mock {
    Mock {
        jobs: Vec::new(),
        exceptions: Vec::new(),
        people: Vec::new(),
        policies: Vec::new(),
        supports: Vec::new(),
        relations: Vec::new(),
        cards: Vec::new(),
        preparation: CustomerPreparation {
            company_id: "co1".to_owned(),
            available: false,
            context_key: None,
            can_create: false,
            currencies: Vec::new(),
            customers: Vec::new(),
            unavailable_reason: Some("authority-required".to_owned()),
        },
        parts_setup: parts_setup_unavailable(),
        agreement_workspace: {
            let mut workspace = agreement_workspace_sample();
            workspace.can_create_agreement = false;
            workspace.agreements.clear();
            workspace
        },
        initial_workspace: initial_workspace_unavailable(),
        initial_flow: InitialCountFlow {
            record_id: "count-1".to_owned(),
            record_version: 1,
            version: 0,
            defaults_revision: 0,
            state: "draft".to_owned(),
            steps: Vec::new(),
            current: None,
            next: None,
            can_act: false,
            can_manage: false,
            blocker: None,
            history: Vec::new(),
        },
        can_write: false,
        can_review: false,
        fail: None,
    }
}

fn list_props(port: Arc<dyn ServicePort>) -> ListProps {
    ListProps {
        port,
        slug: "acme".to_owned(),
    }
}

fn record_props(port: Arc<dyn ServicePort>, id: &str) -> RecordProps {
    RecordProps {
        port,
        slug: "acme".to_owned(),
        id: id.to_owned(),
    }
}

#[test]
fn rendered_home_tiles_from_fake_port() {
    let (first, all) = rendered(
        home_root,
        HomeProps {
            port: arc_port(Mock::sample()),
            slug: "acme".to_owned(),
        },
    );
    has(&first, "Loading");
    has(&all, "Service home");
    has(&all, "Service · acme");
    has(&all, "Jobs");
    has(&all, "Exceptions");
    has(&all, "Awaiting scheduling");
    has(&all, "Ready to dispatch");
    has(&all, "Dispatched");
    has(&all, "First page");
    has(&all, "2");
    has(&all, "1");
}

#[test]
fn rendered_job_list_rows_from_fake_port() {
    let (first, all) = rendered(job_list_root, list_props(arc_port(Mock::sample())));
    has(&first, "Loading…");
    has(&all, "Jobs");
    has(&all, "Compressor fault");
    has(&all, "Plant 2 · tech1");
    has(&all, "2 of 2 jobs");
    has(&all, "All (2)");
    has(&all, "Open (1)");
    has(&all, "Search jobs");
}

#[test]
fn rendered_job_list_empty_state() {
    let (_, all) = rendered(job_list_root, list_props(arc_port(empty_mock())));
    has(&all, "No jobs yet");
    has(&all, "New jobs will appear here as soon as they arrive.");
}

#[test]
fn rendered_job_list_unavailable_state() {
    let mut mock = Mock::sample();
    mock.fail = Some(ServiceError::Unavailable("down".to_owned()));
    let (_, all) = rendered(job_list_root, list_props(arc_port(mock)));
    has(&all, "down");
    has(&all, "Try again");
}

#[test]
fn rendered_job_list_unauthorized_state() {
    let mut mock = Mock::sample();
    mock.fail = Some(ServiceError::Unauthorized);
    let (_, all) = rendered(job_list_root, list_props(arc_port(mock)));
    has(&all, "Sign-in required");
    has(&all, "session has expired");
}

#[test]
fn rendered_job_record_detail_from_fake_port() {
    let (first, all) = rendered(
        job_record_root,
        record_props(arc_port(Mock::sample()), "job1"),
    );
    has(&first, "Job");
    has(&all, "Compressor fault");
    has(&all, "Plant 2");
    has(&all, "open");
    has(&all, "tech1");
    has(&all, "Parts (0)");
    has(&all, "No parts recorded yet.");
    has(&all, "Spare stock");
    has(&all, "No billing record yet.");
    has(&all, "Not editable");
}

#[test]
fn rendered_job_record_retains_completion_draft_after_denied_close() {
    let mut mock = Mock::sample();
    mock.jobs[0].status = "in_visit".to_owned();
    let job = mock.jobs[0].clone();
    assert!(completion_open(&job));
    let (_, all) = rendered(job_record_root, record_props(arc_port(mock), &job.id));
    has(&all, "Complete visit");
    has(&all, "Labor minutes");
    has(&all, "Evidence");
    has(&all, "Customer confirmation");
    let evidence = "Photo of repaired compressor";
    let confirmation = "Site manager confirmed by phone";
    let reason = "Work finished and tested";
    assert!(completion_draft_ok("90", evidence, confirmation, reason));
    let draft = CompleteDraft {
        id: job.id.clone(),
        expected_version: job.version,
        labor_minutes: 90,
        evidence: evidence.to_owned(),
        customer_confirmation: confirmation.to_owned(),
        reason: reason.to_owned(),
        key: "kcomplete-denied-1".to_owned(),
    };
    let mut denied = Mock::sample();
    denied.jobs[0].status = "in_visit".to_owned();
    denied.fail = Some(ServiceError::Forbidden);
    let err = run(denied.complete_visit(
        &draft.id,
        draft.expected_version,
        draft.labor_minutes,
        &draft.evidence,
        &draft.customer_confirmation,
        &draft.reason,
        &draft.key,
    ))
    .expect_err("denied close must fail");
    assert_eq!(err, ServiceError::Forbidden);
    assert!(completion_draft_survives_reload(&err));
    assert!(!complete_replay_held(Some(&draft), &job.id, Some(&err)));
    assert_eq!(
        complete_submit_of(Some(&draft), &job.id, Some(&err), false),
        CompleteSubmit::Fresh
    );
    let lost = ServiceError::Unavailable("saved but unread".to_owned());
    assert!(complete_replay_held(Some(&draft), &job.id, Some(&lost)));
    assert_eq!(
        complete_submit_of(Some(&draft), &job.id, Some(&lost), false),
        CompleteSubmit::Replay
    );
    assert!(!complete_replay_held(Some(&draft), "job2", Some(&lost)));
    assert_eq!(
        complete_submit_of(Some(&draft), "job2", Some(&lost), false),
        CompleteSubmit::Fresh
    );
    let mut reloaded = Mock::sample();
    reloaded.jobs[0].status = "in_visit".to_owned();
    let (_, all) = rendered(job_record_root, record_props(arc_port(reloaded), &job.id));
    has(&all, "Complete visit");
    has(&all, "Labor minutes");
}

#[test]
fn visit_retry_replays_held_draft_without_duplicate_or_permission_replay() {
    let job = Mock::sample().jobs[0].clone();
    let draft = VisitDraft {
        id: job.id.clone(),
        action: DispatchAction::Schedule,
        expected_version: job.version,
        technician_id: Some(job.technician.clone()),
        scheduled_at: job.scheduled_at,
        reason: "Customer confirmed the visit window".to_owned(),
        key: "kvisit-retry-1".to_owned(),
    };
    let lost = ServiceError::Unavailable("saved but unread".to_owned());
    assert!(visit_replay_held(Some(&draft), &job.id, Some(&lost)));
    assert_eq!(
        visit_submit_of(Some(&draft), &job.id, Some(&lost), false),
        VisitSubmit::Replay
    );
    assert_eq!(
        visit_submit_of(Some(&draft), &job.id, None, true),
        VisitSubmit::Pending
    );
    assert!(!visit_replay_held(
        Some(&draft),
        &job.id,
        Some(&ServiceError::Forbidden)
    ));
    assert_eq!(
        visit_submit_of(Some(&draft), &job.id, Some(&ServiceError::Forbidden), false),
        VisitSubmit::Fresh
    );
    assert_eq!(
        visit_submit_of(Some(&draft), "job2", Some(&lost), false),
        VisitSubmit::Fresh
    );
    assert_eq!(draft.id, job.id);
    assert_eq!(draft.key, "kvisit-retry-1");
    assert_eq!(draft.technician_id.as_deref(), Some(job.technician.as_str()));
    assert_eq!(draft.scheduled_at, job.scheduled_at);
}

#[test]
fn rendered_job_record_not_found() {
    let (_, all) = rendered(
        job_record_root,
        record_props(arc_port(Mock::sample()), "gone"),
    );
    has(&all, "Job not found");
    has(&all, "It may belong to another workspace, or it may no longer exist.");
}

#[test]
fn rendered_exception_list_rows_from_fake_port() {
    let (_, all) = rendered(
        exception_list_root,
        list_props(arc_port(Mock::sample())),
    );
    has(&all, "Exceptions");
    has(&all, "Visit overdue");
    has(&all, "No visit recorded · field_service · open");
    has(&all, "high");
}

#[test]
fn rendered_exception_list_empty_state() {
    let (_, all) = rendered(exception_list_root, list_props(arc_port(empty_mock())));
    has(&all, "No exceptions yet");
    has(&all, "New exceptions will appear here as soon as they arrive.");
}

#[test]
fn rendered_exception_record_detail_from_fake_port() {
    let (_, all) = rendered(
        exception_record_root,
        record_props(arc_port(Mock::sample()), "exc1"),
    );
    has(&all, "Exception");
    has(&all, "Visit overdue");
    has(&all, "No visit recorded");
    has(&all, "field_service");
    has(&all, "high");
    has(&all, "Source record");
    has(&all, "Write access");
    has(&all, "View only");
    has(&all, "Review access");
    has(&all, "Not allowed");
}

#[test]
fn rendered_exception_record_not_found() {
    let (_, all) = rendered(
        exception_record_root,
        record_props(arc_port(Mock::sample()), "gone"),
    );
    has(&all, "Exception not found");
}

#[test]
fn rendered_support_record_from_fake_port() {
    let (_, all) = rendered(
        support_root,
        record_props(arc_port(Mock::sample()), "t1"),
    );
    has(&all, "Support case");
    has(&all, "Gate locked");
    has(&all, "Gate locked on arrival");
    has(&all, "field_service");
    has(&all, "managed in Field Service");
    has(&all, "History (1)");
}

#[test]
fn rendered_support_record_not_found() {
    let (_, all) = rendered(
        support_root,
        record_props(arc_port(Mock::sample()), "gone"),
    );
    has(&all, "Support case not found");
}

#[test]
fn rendered_collaboration_rows_from_fake_port() {
    let (_, all) = rendered(collab_root, list_props(arc_port(Mock::sample())));
    has(&all, "Collaboration");
    has(&all, "field_service_order · job1 · related · support_ticket · t1");
    has(&all, "Confirm site access");
    has(&all, "Compressor fault · Tech One · open");
}

#[test]
fn rendered_collaboration_empty_state() {
    let (_, all) = rendered(collab_root, list_props(arc_port(empty_mock())));
    has(&all, "No links yet");
    has(&all, "No action cards yet");
}

const CUSTOMER_PREP_OK: &str = r#"{"data":{"companyId":"co1","available":true,"contextKey":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","canCreate":true,"currencies":[{"code":"THB","name":"Thai baht"},{"code":"USD","name":"US dollar"}],"customers":[{"id":"party-existing","code":"CO-EXIST","name":"Existing Co","currency":"THB"}],"unavailableReason":null},"context":{}}"#;

const CUSTOMER_PREP_UNAVAILABLE: &str = r#"{"data":{"companyId":"co1","available":false,"contextKey":null,"canCreate":false,"currencies":[],"customers":[],"unavailableReason":"authority-required"},"context":{}}"#;

const CUSTOMER_CREATE_OK: &str = r#"{"data":{"id":"party-cust1","kind":"customer","code":"CUST-1","name":"Acme Parts","currency":"THB","taxRegistration":"010555","paymentTermsDays":30,"creditLimit":"1000.50","creditLimitMinor":100050},"context":{}}"#;

const CUSTOMER_CONFIRM_OK: &str = r#"{"data":{"commandId":"kcust1","companyId":"co1","id":"party-cust1","kind":"customer","status":"active","code":"CUST-1","name":"Acme Parts","currency":"THB"},"context":{}}"#;

fn customer_create(
    port: &HttpServicePort<SeqB>,
    key: &str,
) -> Result<CustomerConfirmation, ServiceError> {
    run(port.create_customer(
        0,
        CUSTOMER_CONTEXT_KEY,
        "CUST-1",
        "Acme Parts",
        "THB",
        Some("010555"),
        30,
        "1000.50",
        key,
    ))
}

#[test]
fn http_get_customer_preparation_parse_and_unavailable_shape() {
    let url = api("/customer-preparation");
    let map = Map::new(&[(url.as_str(), 200, CUSTOMER_PREP_OK)]);
    let port = http_map(map.clone());
    let prep = run(port.get_customer_preparation()).expect("preparation");
    assert!(prep.available);
    assert!(prep.can_create);
    assert_eq!(prep.company_id, "co1");
    assert_eq!(prep.context_key.as_deref(), Some(CUSTOMER_CONTEXT_KEY));
    assert_eq!(prep.currencies.len(), 2);
    assert_eq!(prep.currencies[0].code, "THB");
    assert_eq!(prep.customers.len(), 1);
    assert_eq!(prep.customers[0].code, "CO-EXIST");
    assert_eq!(prep.unavailable_reason, None);
    let calls = map.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, url);
    let map = Map::new(&[(url.as_str(), 200, CUSTOMER_PREP_UNAVAILABLE)]);
    let port = http_map(map);
    let prep = run(port.get_customer_preparation()).expect("unavailable preparation");
    assert!(!prep.available);
    assert!(!prep.can_create);
    assert_eq!(prep.context_key, None);
    assert_eq!(
        prep.unavailable_reason.as_deref(),
        Some("authority-required")
    );
    assert!(prep.currencies.is_empty());
    assert!(prep.customers.is_empty());
}

#[test]
fn http_customer_preparation_malformed_foreign_and_denied_fail_closed() {
    let url = api("/customer-preparation");
    let foreign = CUSTOMER_PREP_OK.replace("\"co1\"", "\"other-co\"");
    let map = Map::new(&[(url.as_str(), 200, foreign.as_str())]);
    let port = http_map(map);
    let err = run(port.get_customer_preparation()).expect_err("foreign company must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    let malformed = r#"{"data":{"companyId":"co1","available":true,"contextKey":null,"canCreate":true,"currencies":[],"customers":[],"unavailableReason":"authority-required"},"context":{}}"#;
    let map = Map::new(&[(url.as_str(), 200, malformed)]);
    let port = http_map(map);
    let err = run(port.get_customer_preparation()).expect_err("malformed shape must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    let map = Map::new(&[(url.as_str(), 403, r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#)]);
    let port = http_map(map);
    let err = run(port.get_customer_preparation()).expect_err("denied read must fail");
    assert_eq!(err, ServiceError::Forbidden);
}

#[test]
fn http_create_customer_posts_then_confirms() {
    let seq = SeqB::new(&[(201, CUSTOMER_CREATE_OK), (200, CUSTOMER_CONFIRM_OK)]);
    let port = seq_http(seq.clone());
    let receipt = customer_create(&port, "kcust1").expect("customer receipt");
    assert_eq!(receipt.command_id, "kcust1");
    assert_eq!(receipt.company_id, "co1");
    assert_eq!(receipt.id, "party-cust1");
    assert_eq!(receipt.status, "active");
    assert_eq!(receipt.code, "CUST-1");
    assert_eq!(receipt.name, "Acme Parts");
    assert_eq!(receipt.currency, "THB");
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, api("/customer-preparation"));
    assert_eq!(calls[1].1, api("/customer-preparation/confirmations"));
    assert_eq!(calls[0].0, calls[1].0);
    for call in &calls {
        assert!(call.0.contains(r#""expectedVersion":0"#));
        assert!(call.0.contains(CUSTOMER_CONTEXT_KEY));
        assert!(call.0.contains(r#""kind":"customer""#));
        assert!(call.0.contains(r#""code":"CUST-1""#));
        assert!(call.0.contains(r#""taxRegistration":"010555""#));
        assert!(call.0.contains(r#""paymentTermsDays":30"#));
        assert!(call.0.contains(r#""creditLimit":"1000.50""#));
        assert_eq!(header(&call.2, "idempotency-key"), Some("kcust1"));
    }
}

#[test]
fn http_create_customer_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    for (version, context, terms, credit, code) in [
        (1, CUSTOMER_CONTEXT_KEY, 30, "1000.50", "CUST-1"),
        (0, "not-a-context-key", 30, "1000.50", "CUST-1"),
        (0, CUSTOMER_CONTEXT_KEY, 366, "1000.50", "CUST-1"),
        (0, CUSTOMER_CONTEXT_KEY, 30, "1.005", "CUST-1"),
        (0, CUSTOMER_CONTEXT_KEY, 30, "1000.50", ""),
    ] {
        let err = run(port.create_customer(
            version,
            context,
            code,
            "Acme Parts",
            "THB",
            Some("010555"),
            terms,
            credit,
            "kcust-val",
        ))
        .expect_err("invalid customer must fail locally");
        assert!(matches!(err, ServiceError::Invalid(_)), "{err:?}");
    }
    assert!(seq.calls().is_empty());
}

#[test]
fn http_create_customer_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = customer_create(&port, "kcust-forbid").expect_err("denied create must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, api("/customer-preparation"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kcust-forbid"));
}

#[test]
fn http_create_customer_replay_same_key_same_receipt() {
    let seq = SeqB::new(&[
        (201, CUSTOMER_CREATE_OK),
        (200, CUSTOMER_CONFIRM_OK),
        (200, CUSTOMER_CREATE_OK),
        (200, CUSTOMER_CONFIRM_OK),
    ]);
    let port = seq_http(seq.clone());
    let first = customer_create(&port, "kcust1").expect("first receipt");
    let second = customer_create(&port, "kcust1").expect("replay receipt");
    assert_eq!(first, second);
    assert_eq!(first.id, "party-cust1");
    let calls = seq.calls();
    assert_eq!(calls.len(), 4);
    assert!(calls
        .iter()
        .all(|call| header(&call.2, "idempotency-key") == Some("kcust1")));
    assert_eq!(calls[0].0, calls[2].0);
    assert_eq!(calls[1].0, calls[3].0);
}

#[test]
fn http_create_customer_result_unknown_on_create_receipt_mismatch() {
    let wrong = CUSTOMER_CREATE_OK.replace("100050", "999");
    let seq = SeqB::new(&[(201, wrong.as_str())]);
    let port = seq_http(seq.clone());
    let err = customer_create(&port, "kcust1").expect_err("mismatched receipt must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 1);
}

#[test]
fn http_create_customer_result_unknown_on_confirmation_mismatch() {
    let wrong = CUSTOMER_CONFIRM_OK.replace("\"kcust1\"", "\"other-key\"");
    let seq = SeqB::new(&[(201, CUSTOMER_CREATE_OK), (200, wrong.as_str())]);
    let port = seq_http(seq.clone());
    let err = customer_create(&port, "kcust1").expect_err("mismatched confirmation must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn mock_customer_preparation_gates_receipt_and_draft_rules() {
    let mock = Mock::sample();
    let prep = run(mock.get_customer_preparation()).expect("preparation");
    assert!(customer_create_open(&prep));
    assert!(customer_draft_ok(
        &prep, "CUST-9", "New Co", "THB", "", "30", "0"
    ));
    assert!(!customer_draft_ok(
        &prep, "CUST-9", "New Co", "EUR", "", "30", "0"
    ));
    assert!(!customer_draft_ok(
        &prep, "", "New Co", "THB", "", "30", "0"
    ));
    assert!(!customer_draft_ok(
        &prep, "CUST-9", "New Co", "THB", "", "366", "0"
    ));
    assert!(!customer_draft_ok(
        &prep, "CUST-9", "New Co", "THB", "", "30", "1.005"
    ));
    assert_eq!(customer_terms_of("30"), Some(30));
    assert_eq!(customer_terms_of(" 365 "), Some(365));
    assert_eq!(customer_terms_of("-1"), None);
    let mut denied = prep.clone();
    denied.can_create = false;
    assert!(!customer_create_open(&denied));
    let mut unavailable = prep.clone();
    unavailable.available = false;
    unavailable.context_key = None;
    assert!(!customer_create_open(&unavailable));
    assert_eq!(
        customer_unavailable_text(Some("purchase-required")),
        customer_unavailable_text(Some("purchase-required"))
    );
    assert_ne!(
        customer_unavailable_text(Some("purchase-required")),
        customer_unavailable_text(Some("authority-required"))
    );
    let receipt = run(mock.create_customer(
        0,
        CUSTOMER_CONTEXT_KEY,
        "CUST-9",
        "New Co",
        "THB",
        None,
        30,
        "0",
        "kmock-cust",
    ))
    .expect("mock receipt");
    assert_eq!(receipt.command_id, "kmock-cust");
    assert_eq!(receipt.id, "party-kmock-cust");
    assert_eq!(receipt.status, "active");
    assert_eq!(receipt.code, "CUST-9");
}

#[test]
fn rendered_customer_preparation_form_from_fake_port() {
    let (_, all) = rendered(
        customer_root,
        list_props(arc_port(Mock::sample())),
    );
    has(&all, "Service customers");
    has(&all, "Prepare a customer before drafting a service agreement");
    has(&all, "CO-EXIST · Existing Co · THB");
    has(&all, "Customer code");
    has(&all, "Currency");
    has(&all, "Prepare customer");
}

#[test]
fn rendered_customer_preparation_view_only_without_create_right() {
    let (_, all) = rendered(customer_root, list_props(arc_port(empty_mock())));
    has(&all, "Service customers");
    has(&all, "View only");
    has(&all, "Ask a current Company Finance preparer");
}

const PARTS_ACCOUNTS_JSON: &str = r#"[{"id":"acc-rec","chartId":"chart1","code":"1100","name":"Receivables","category":"asset","currency":"THB","controlKind":"receivable"},{"id":"acc-pay","chartId":"chart1","code":"2100","name":"Payables","category":"liability","currency":"THB","controlKind":"payable"},{"id":"acc-rev","chartId":"chart1","code":"4100","name":"Revenue","category":"revenue","currency":"THB","controlKind":"none"},{"id":"acc-inv","chartId":"chart1","code":"1200","name":"Inventory","category":"asset","currency":"THB","controlKind":"none"},{"id":"acc-clr","chartId":"chart1","code":"2200","name":"Receipt clearing","category":"liability","currency":"THB","controlKind":"none"},{"id":"acc-cogs","chartId":"chart1","code":"5100","name":"Cost of goods sold","category":"expense","currency":"THB","controlKind":"none"},{"id":"acc-intax","chartId":"chart1","code":"1300","name":"Input tax","category":"asset","currency":"THB","controlKind":"none"},{"id":"acc-outtax","chartId":"chart1","code":"2300","name":"Output tax","category":"liability","currency":"THB","controlKind":"none"},{"id":"acc-cash","chartId":"chart1","code":"1000","name":"Bank","category":"asset","currency":"THB","controlKind":"bank"}]"#;

const PARTS_SETUP_OK: &str = r#"{"data":{"companyId":"co1","available":true,"schemaAvailable":true,"configured":false,"sourceReady":false,"version":0,"canConfigure":true,"canConfirmExisting":false,"contextKey":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","configuration":null,"charts":[{"id":"chart1","name":"Main Chart","baseCurrency":"THB"}],"accounts":XXX_ACCOUNTS,"expectedSalesDefaults":null,"approvedSalesDefaults":null,"unavailableReason":null},"context":{}}"#;

const PARTS_SETUP_SAVED: &str = r#"{"data":{"companyId":"co1","available":true,"schemaAvailable":true,"configured":true,"sourceReady":true,"version":1,"canConfigure":false,"canConfirmExisting":false,"contextKey":null,"configuration":{"chartId":"chart1","currency":"THB","receivableAccountId":"acc-rec","payableAccountId":"acc-pay","revenueAccountId":"acc-rev","inventoryAccountId":"acc-inv","clearingAccountId":"acc-clr","cogsAccountId":"acc-cogs","inputTaxAccountId":"acc-intax","outputTaxAccountId":"acc-outtax","cashAccountId":"acc-cash"},"charts":[{"id":"chart1","name":"Main Chart","baseCurrency":"THB"}],"accounts":XXX_ACCOUNTS,"expectedSalesDefaults":null,"approvedSalesDefaults":null,"unavailableReason":null},"context":{}}"#;

const PARTS_SETUP_UNAVAILABLE: &str = r#"{"data":{"companyId":"co1","available":false,"schemaAvailable":false,"configured":null,"sourceReady":false,"version":null,"canConfigure":false,"canConfirmExisting":false,"contextKey":null,"configuration":null,"charts":[],"accounts":[],"expectedSalesDefaults":null,"approvedSalesDefaults":null,"unavailableReason":"purchase-required"},"context":{}}"#;

const PARTS_RECEIPT_OK: &str =
    r#"{"data":{"id":"co1","status":"configured","version":1},"context":{}}"#;

const PARTS_RECEIPT_EXISTING: &str =
    r#"{"data":{"id":"co1","status":"confirmed-existing","version":1},"context":{}}"#;

fn parts_json(template: &str) -> String {
    template.replace("XXX_ACCOUNTS", PARTS_ACCOUNTS_JSON)
}

fn parts_configure(
    port: &HttpServicePort<SeqB>,
    key: &str,
) -> Result<PartsReceipt, ServiceError> {
    run(port.configure_parts_setup(
        0,
        CUSTOMER_CONTEXT_KEY,
        &parts_mapping_sample(),
        "Initial parts mapping",
        None,
        key,
    ))
}

#[test]
fn http_get_parts_setup_parse_and_unavailable_shape() {
    let url = api("/parts-setup");
    let body = parts_json(PARTS_SETUP_OK);
    let map = Map::new(&[(url.as_str(), 200, body.as_str())]);
    let port = http_map(map.clone());
    let setup = run(port.get_parts_setup()).expect("parts setup");
    assert!(setup.available);
    assert!(setup.can_configure);
    assert_eq!(setup.company_id, "co1");
    assert_eq!(setup.configured, Some(false));
    assert_eq!(setup.version, Some(0));
    assert_eq!(setup.context_key.as_deref(), Some(CUSTOMER_CONTEXT_KEY));
    assert_eq!(setup.charts.len(), 1);
    assert_eq!(setup.charts[0].base_currency, "THB");
    assert_eq!(setup.accounts.len(), 9);
    assert_eq!(setup.accounts[0].code, "1100");
    assert_eq!(setup.configuration, None);
    assert_eq!(setup.expected_sales_defaults, None);
    let calls = map.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, url);
    let map = Map::new(&[(url.as_str(), 200, PARTS_SETUP_UNAVAILABLE)]);
    let port = http_map(map);
    let setup = run(port.get_parts_setup()).expect("unavailable setup");
    assert!(!setup.available);
    assert!(!setup.can_configure);
    assert_eq!(setup.configured, None);
    assert_eq!(setup.context_key, None);
    assert_eq!(
        setup.unavailable_reason.as_deref(),
        Some("purchase-required")
    );
    assert!(setup.charts.is_empty());
    assert!(setup.accounts.is_empty());
}

#[test]
fn http_parts_setup_malformed_foreign_and_denied_fail_closed() {
    let url = api("/parts-setup");
    let foreign = parts_json(PARTS_SETUP_OK).replace("\"co1\"", "\"other-co\"");
    let map = Map::new(&[(url.as_str(), 200, foreign.as_str())]);
    let port = http_map(map);
    let err = run(port.get_parts_setup()).expect_err("foreign company must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    let no_context =
        parts_json(PARTS_SETUP_OK).replace(CUSTOMER_CONTEXT_KEY, "not-a-context-key");
    let map = Map::new(&[(url.as_str(), 200, no_context.as_str())]);
    let port = http_map(map);
    let err = run(port.get_parts_setup()).expect_err("bad context key must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    let map = Map::new(&[(
        url.as_str(),
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    )]);
    let port = http_map(map);
    let err = run(port.get_parts_setup()).expect_err("denied read must fail");
    assert_eq!(err, ServiceError::Forbidden);
}

#[test]
fn http_configure_parts_setup_posts_verifies_and_reads_back() {
    let saved = parts_json(PARTS_SETUP_SAVED);
    let seq = SeqB::new(&[(200, PARTS_RECEIPT_OK), (200, saved.as_str())]);
    let port = seq_http(seq.clone());
    let receipt = parts_configure(&port, "kparts1").expect("parts receipt");
    assert_eq!(receipt.id, "co1");
    assert_eq!(receipt.status, "configured");
    assert_eq!(receipt.version, 1);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, api("/parts-setup"));
    assert_eq!(calls[1].1, api("/parts-setup"));
    assert!(calls[0].0.starts_with("POST"));
    assert_eq!(calls[1].0, "GET");
    for needle in [
        r#""expectedVersion":0"#,
        CUSTOMER_CONTEXT_KEY,
        r#""chartId":"chart1""#,
        r#""currency":"THB""#,
        r#""receivableAccountId":"acc-rec""#,
        r#""payableAccountId":"acc-pay""#,
        r#""revenueAccountId":"acc-rev""#,
        r#""inventoryAccountId":"acc-inv""#,
        r#""clearingAccountId":"acc-clr""#,
        r#""cogsAccountId":"acc-cogs""#,
        r#""inputTaxAccountId":"acc-intax""#,
        r#""outputTaxAccountId":"acc-outtax""#,
        r#""cashAccountId":"acc-cash""#,
        r#""reason":"Initial parts mapping""#,
        r#""expectedSalesDefaults":null"#,
    ] {
        assert!(calls[0].0.contains(needle), "missing {needle} in {}", calls[0].0);
    }
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kparts1"));
}

#[test]
fn http_configure_parts_setup_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    let mapping = parts_mapping_sample();
    let mut short_currency = mapping.clone();
    short_currency.currency = "TH".to_owned();
    let mut missing_account = mapping.clone();
    missing_account.receivable_account_id = String::new();
    let sales = SalesIdentity {
        id: String::new(),
        version: 1,
    };
    for err in [
        run(port.configure_parts_setup(1, CUSTOMER_CONTEXT_KEY, &mapping, "Initial parts mapping", None, "kparts-val")),
        run(port.configure_parts_setup(0, "short", &mapping, "Initial parts mapping", None, "kparts-val")),
        run(port.configure_parts_setup(0, CUSTOMER_CONTEXT_KEY, &short_currency, "Initial parts mapping", None, "kparts-val")),
        run(port.configure_parts_setup(0, CUSTOMER_CONTEXT_KEY, &missing_account, "Initial parts mapping", None, "kparts-val")),
        run(port.configure_parts_setup(0, CUSTOMER_CONTEXT_KEY, &mapping, "ab", None, "kparts-val")),
        run(port.configure_parts_setup(0, CUSTOMER_CONTEXT_KEY, &mapping, "Initial parts mapping", Some(&sales), "kparts-val")),
        run(port.configure_parts_setup(0, CUSTOMER_CONTEXT_KEY, &mapping, "Initial parts mapping", None, "  ")),
    ] {
        let err = err.expect_err("invalid parts setup must fail locally");
        assert!(matches!(err, ServiceError::Invalid(_)), "{err:?}");
    }
    assert!(seq.calls().is_empty());
}

#[test]
fn http_configure_parts_setup_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = parts_configure(&port, "kparts-forbid").expect_err("denied configure must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, api("/parts-setup"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("kparts-forbid")
    );
}

#[test]
fn http_configure_parts_setup_replay_same_key_same_receipt() {
    let saved = parts_json(PARTS_SETUP_SAVED);
    let seq = SeqB::new(&[
        (200, PARTS_RECEIPT_OK),
        (200, saved.as_str()),
        (200, PARTS_RECEIPT_OK),
        (200, saved.as_str()),
    ]);
    let port = seq_http(seq.clone());
    let first = parts_configure(&port, "kparts1").expect("first receipt");
    let second = parts_configure(&port, "kparts1").expect("replay receipt");
    assert_eq!(first, second);
    assert_eq!(first.id, "co1");
    let calls = seq.calls();
    assert_eq!(calls.len(), 4);
    assert!(calls
        .iter()
        .filter(|call| call.0.starts_with("POST"))
        .all(|call| header(&call.2, "idempotency-key") == Some("kparts1")));
    assert_eq!(calls[0].0, calls[2].0);
}

#[test]
fn http_configure_parts_setup_result_unknown_on_receipt_mismatch() {
    let wrong_status = PARTS_RECEIPT_OK.replace("configured", "confirmed-existing");
    let seq = SeqB::new(&[(200, wrong_status.as_str())]);
    let port = seq_http(seq.clone());
    let err = parts_configure(&port, "kparts1").expect_err("wrong status must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 1);
    let saved = parts_json(PARTS_SETUP_SAVED);
    let foreign = PARTS_RECEIPT_OK.replace("\"co1\"", "\"other-co\"");
    let seq = SeqB::new(&[(200, foreign.as_str()), (200, saved.as_str())]);
    let port = seq_http(seq.clone());
    let err = parts_configure(&port, "kparts1").expect_err("foreign receipt must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_configure_parts_setup_result_unknown_on_reread_mismatch() {
    let saved = parts_json(PARTS_SETUP_SAVED).replace("acc-cash", "acc-inv");
    let seq = SeqB::new(&[(200, PARTS_RECEIPT_OK), (200, saved.as_str())]);
    let port = seq_http(seq.clone());
    let err = parts_configure(&port, "kparts1").expect_err("reread mismatch must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_confirm_parts_setup_posts_and_reads_back() {
    let saved = parts_json(PARTS_SETUP_SAVED);
    let seq = SeqB::new(&[(200, PARTS_RECEIPT_EXISTING), (200, saved.as_str())]);
    let port = seq_http(seq.clone());
    let receipt = run(port.confirm_parts_setup(
        0,
        CUSTOMER_CONTEXT_KEY,
        "Confirm existing mapping",
        "kparts-exist",
    ))
    .expect("confirm receipt");
    assert_eq!(receipt.id, "co1");
    assert_eq!(receipt.status, "confirmed-existing");
    assert_eq!(receipt.version, 1);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, api("/parts-setup/existing"));
    assert_eq!(calls[1].1, api("/parts-setup"));
    assert!(calls[0].0.contains(r#""expectedVersion":0"#));
    assert!(calls[0].0.contains(r#""reason":"Confirm existing mapping""#));
    assert!(!calls[0].0.contains("chartId"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("kparts-exist")
    );
}

#[test]
fn http_confirm_parts_setup_validation_and_forbidden() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    let err = run(port.confirm_parts_setup(
        0,
        CUSTOMER_CONTEXT_KEY,
        "ab",
        "kparts-exist",
    ))
    .expect_err("short reason must fail locally");
    assert!(matches!(err, ServiceError::Invalid(_)));
    assert!(seq.calls().is_empty());
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = run(port.confirm_parts_setup(
        0,
        CUSTOMER_CONTEXT_KEY,
        "Confirm existing mapping",
        "kparts-exist",
    ))
    .expect_err("denied confirm must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, api("/parts-setup/existing"));
}

#[test]
fn mock_parts_setup_gates_and_draft_rules() {
    let mock = Mock::sample();
    let setup = run(mock.get_parts_setup()).expect("parts setup");
    assert!(parts_configure_open(&setup));
    assert!(!parts_confirm_open(&setup));
    let good = parts_mapping_sample()
        .account_ids()
        .iter()
        .map(|id| (*id).to_owned())
        .collect::<Vec<String>>();
    assert!(parts_draft_ok(&setup, "chart1", "THB", &good, "Initial mapping"));
    assert!(!parts_draft_ok(&setup, "chart1", "TH", &good, "Initial mapping"));
    assert!(!parts_draft_ok(&setup, "chart1", "THB", &good, "ab"));
    let mut wrong_role = good.clone();
    wrong_role[0] = "acc-rev".to_owned();
    assert!(!parts_draft_ok(
        &setup,
        "chart1",
        "THB",
        &wrong_role,
        "Initial mapping"
    ));
    assert_eq!(
        account_choices(&setup, "chart1", "THB", "asset", "receivable").len(),
        1
    );
    assert_eq!(
        account_choices(&setup, "chart1", "THB", "asset", "none").len(),
        2
    );
    assert!(existing_draft_ok("Confirm mapping"));
    assert!(!existing_draft_ok("ab"));
    let mut confirm = setup.clone();
    confirm.configured = Some(true);
    confirm.source_ready = false;
    confirm.version = Some(1);
    confirm.can_configure = false;
    confirm.can_confirm_existing = true;
    confirm.configuration = Some(parts_mapping_sample());
    assert!(parts_confirm_open(&confirm));
    assert!(!parts_configure_open(&confirm));
    assert_eq!(
        parts_unavailable_text(Some("schema-required")),
        "Service parts preparation is not ready. Contact your administrator to finish setup."
    );
    assert_ne!(
        parts_unavailable_text(Some("purchase-required")),
        parts_unavailable_text(Some("authority-required"))
    );
    let receipt = run(mock.configure_parts_setup(
        0,
        CUSTOMER_CONTEXT_KEY,
        &parts_mapping_sample(),
        "Initial mapping",
        None,
        "kmock-parts",
    ))
    .expect("mock configure receipt");
    assert_eq!(receipt.id, "co1");
    assert_eq!(receipt.status, "configured");
    assert_eq!(receipt.version, 1);
    let receipt = run(mock.confirm_parts_setup(
        0,
        CUSTOMER_CONTEXT_KEY,
        "Confirm mapping",
        "kmock-parts2",
    ))
    .expect("mock confirm receipt");
    assert_eq!(receipt.status, "confirmed-existing");
}

#[test]
fn rendered_parts_setup_form_from_fake_port() {
    let (_, all) = rendered(parts_root, list_props(arc_port(Mock::sample())));
    has(&all, "Service parts accounts");
    has(&all, "Prepare Service parts accounts before the first parts reservation");
    has(&all, "Main Chart");
    has(&all, "Actual chart");
    has(&all, "Document currency");
    has(&all, "Receivables");
    has(&all, "Save parts mapping");
}

#[test]
fn rendered_parts_setup_saved_mapping_view_only() {
    let mut mock = Mock::sample();
    mock.parts_setup.configured = Some(true);
    mock.parts_setup.source_ready = true;
    mock.parts_setup.version = Some(1);
    mock.parts_setup.can_configure = false;
    mock.parts_setup.configuration = Some(parts_mapping_sample());
    let (_, all) = rendered(parts_root, list_props(arc_port(mock)));
    has(&all, "Service parts accounts");
    has(&all, "Saved mapping · read-only");
    has(&all, "Receivables: Receivables");
    assert!(!all.contains("Save parts mapping"));
}

#[test]
fn rendered_parts_setup_confirm_existing_form() {
    let mut mock = Mock::sample();
    mock.parts_setup.configured = Some(true);
    mock.parts_setup.source_ready = false;
    mock.parts_setup.version = Some(1);
    mock.parts_setup.can_configure = false;
    mock.parts_setup.can_confirm_existing = true;
    mock.parts_setup.configuration = Some(parts_mapping_sample());
    let (_, all) = rendered(parts_root, list_props(arc_port(mock)));
    has(&all, "Saved mapping · read-only");
    has(&all, "Confirm existing mapping");
    has(&all, "Reviewed reason");
}

#[test]
fn rendered_parts_setup_unavailable_state() {
    let (_, all) = rendered(parts_root, list_props(arc_port(empty_mock())));
    has(&all, "Service parts accounts");
    has(&all, "View only");
    has(&all, "Company Finance administrator");
}

const INITIAL_PRODUCTS_JSON: &str = r#"[{"id":"prod1","sku":"SKU-1","name":"Spare Part","unit":"pcs","trackingMode":"none"},{"id":"prod2","sku":"SKU-2","name":"Lot Part","unit":"pcs","trackingMode":"lot"}]"#;

const INITIAL_SELECTION_OK: &str = r#"{"data":{"companyId":"co1","available":true,"currency":"THB","documentCurrency":"THB","contextKey":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","unavailableReason":null,"canPrepare":true,"canCreateWarehouse":false,"canCreateProduct":false,"selection":{"warehouseId":"wh1","productId":"prod1","countDate":"2026-01-15"},"readiness":{"schemaAvailable":true,"postingConfigured":true,"varianceAccountAvailable":true,"postingPeriodAvailable":true},"branches":[{"id":"br1","name":"Bangkok"}],"warehouses":[{"id":"wh1","name":"Main Warehouse","branchId":"br1"}],"products":XXX_PRODUCTS,"record":null},"context":{}}"#;

const INITIAL_RECORD_JSON: &str = r#"{"sourceKind":"service-initial-physical-stock-count","id":"count-kcount1","number":"CNT-1","status":"draft","version":1,"countDate":"2026-01-15","reason":"First physical count","warehouseId":"wh1","warehouseName":"Main Warehouse","productId":"prod1","sku":"SKU-1","productName":"Spare Part","unit":"pcs","trackingMode":"none","countedQuantity":"12.500","countedValue":"12500","unitCost":"10.00","lots":[],"journalId":null,"canSubmit":true,"canApprove":false,"canPost":false,"canReject":false,"canCancel":true,"decisions":[]}"#;

const INITIAL_FLOW_STEP: &str = r#"{"key":"draft","action":"Prepare count","role":"preparer","allowedRoles":["stock-preparer"],"teamName":"Stock","primary":{"userId":"prep1","name":"Preparer One","teamId":null,"teamName":"Stock"},"candidates":[{"userId":"prep1","name":"Preparer One","teamId":null,"teamName":"Stock"}],"status":"current","blocker":null}"#;

const INITIAL_FLOW_STEP2: &str = r#"{"key":"submitted","action":"Review count","role":"reviewer","allowedRoles":["stock-reviewer"],"teamName":"Stock","primary":null,"candidates":[{"userId":"rev1","name":"Reviewer One","teamId":null,"teamName":"Stock"}],"status":"upcoming","blocker":null}"#;

const INITIAL_FLOW_STEP2_ASSIGNED: &str = r#"{"key":"submitted","action":"Review count","role":"reviewer","allowedRoles":["stock-reviewer"],"teamName":"Stock","primary":{"userId":"rev1","name":"Reviewer One","teamId":null,"teamName":"Stock"},"candidates":[{"userId":"rev1","name":"Reviewer One","teamId":null,"teamName":"Stock"}],"status":"upcoming","blocker":null}"#;

fn initial_json(template: &str) -> String {
    template.replace("XXX_PRODUCTS", INITIAL_PRODUCTS_JSON)
}

fn initial_record_body(record: &str) -> String {
    let workspace = format!(
        r#"{{"companyId":"co1","available":true,"currency":"THB","documentCurrency":"THB","contextKey":null,"unavailableReason":null,"canPrepare":false,"canCreateWarehouse":false,"canCreateProduct":false,"selection":{{"warehouseId":"wh1","productId":"prod1","countDate":"2026-01-15"}},"readiness":{{"schemaAvailable":true,"postingConfigured":true,"varianceAccountAvailable":true,"postingPeriodAvailable":true}},"branches":[{{"id":"br1","name":"Bangkok"}}],"warehouses":[{{"id":"wh1","name":"Main Warehouse","branchId":"br1"}}],"products":XXX_PRODUCTS,"record":{record}}}"#,
        record = record
    );
    format!(
        r#"{{"data":{},"context":{{}}}}"#,
        workspace.replace("XXX_PRODUCTS", INITIAL_PRODUCTS_JSON)
    )
}

fn initial_flow_assigned_body(version: i64) -> String {
    initial_flow_body(version)
        .replace(INITIAL_FLOW_STEP2, INITIAL_FLOW_STEP2_ASSIGNED)
        .replace(
            r#""history":[]"#,
            r#""history":[{"action":"assign","actorName":"Manager One","at":1735689600000,"reason":"Assign reviewer → Reviewer One","step":"submitted"}]"#,
        )
}

fn initial_flow_body(version: i64) -> String {
    format!(
        r#"{{"data":{{"kind":"stock_count","recordId":"count-kcount1","recordVersion":1,"version":{version},"defaultsRevision":0,"state":"draft","steps":[{STEP},{STEP2}],"current":{STEP},"next":null,"canAct":true,"canManage":true,"blocker":null,"history":[]}},"context":{{}}}}"#,
        STEP = INITIAL_FLOW_STEP,
        STEP2 = INITIAL_FLOW_STEP2
    )
}

const INITIAL_CREATE_RECEIPT: &str =
    r#"{"data":{"id":"count-kcount1","status":"draft","version":1},"context":{}}"#;

const INITIAL_APPROVE_RECEIPT: &str =
    r#"{"data":{"id":"count-kcount1","status":"approved","version":2,"journalId":null},"context":{}}"#;

const INITIAL_ASSIGN_RECEIPT: &str =
    r#"{"data":{"id":"count-kcount1","version":2},"context":{}}"#;

fn initial_create(
    port: &HttpServicePort<SeqB>,
    key: &str,
) -> Result<InitialCountReceipt, ServiceError> {
    run(port.create_initial_count(
        0,
        CUSTOMER_CONTEXT_KEY,
        "wh1",
        "prod1",
        "2026-01-15",
        "First physical count",
        "12.500",
        Some("10.00"),
        &[],
        key,
    ))
}

#[test]
fn http_get_initial_count_selection_parse_and_query() {
    let url = api("/initial-physical-stock?warehouseId=wh1&productId=prod1&countDate=2026-01-15");
    let body = initial_json(INITIAL_SELECTION_OK);
    let map = Map::new(&[(url.as_str(), 200, body.as_str())]);
    let port = http_map(map.clone());
    let workspace = run(port.get_initial_count(
        Some("wh1"),
        Some("prod1"),
        Some("2026-01-15"),
    ))
    .expect("initial selection");
    assert!(workspace.available);
    assert!(workspace.can_prepare);
    assert_eq!(workspace.company_id, "co1");
    assert_eq!(workspace.context_key.as_deref(), Some(CUSTOMER_CONTEXT_KEY));
    assert_eq!(workspace.currency.as_deref(), Some("THB"));
    assert_eq!(workspace.selection.warehouse_id.as_deref(), Some("wh1"));
    assert_eq!(workspace.selection.product_id.as_deref(), Some("prod1"));
    assert_eq!(workspace.selection.count_date.as_deref(), Some("2026-01-15"));
    assert!(workspace.readiness.posting_configured);
    assert!(workspace.readiness.variance_account_available);
    assert_eq!(workspace.branches.len(), 1);
    assert_eq!(workspace.warehouses.len(), 1);
    assert_eq!(workspace.warehouses[0].branch_id, "br1");
    assert_eq!(workspace.products.len(), 2);
    assert_eq!(workspace.products[1].tracking_mode, "lot");
    assert_eq!(workspace.record, None);
    let calls = map.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, url);
}

#[test]
fn http_get_initial_count_record_and_flow_parse() {
    let record_url = api("/initial-physical-stock/count-kcount1");
    let body = initial_record_body(INITIAL_RECORD_JSON);
    let map = Map::new(&[(record_url.as_str(), 200, body.as_str())]);
    let port = http_map(map.clone());
    let workspace = run(port.get_initial_count_record("count-kcount1")).expect("record");
    let record = workspace.record.expect("count record");
    assert_eq!(record.id, "count-kcount1");
    assert_eq!(record.number, "CNT-1");
    assert_eq!(record.status, "draft");
    assert_eq!(record.version, 1);
    assert_eq!(record.warehouse_name, "Main Warehouse");
    assert_eq!(record.counted_quantity, "12.500");
    assert_eq!(record.counted_value, "12500");
    assert_eq!(record.unit_cost.as_deref(), Some("10.00"));
    assert!(record.can_submit);
    assert!(!record.can_approve);
    assert!(record.can_cancel);
    assert_eq!(record.journal_id, None);
    let calls = map.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, record_url);
    let flow_url = api("/initial-physical-stock/count-kcount1/flow");
    let flow_body = initial_flow_body(0);
    let map = Map::new(&[(flow_url.as_str(), 200, flow_body.as_str())]);
    let port = http_map(map);
    let flow = run(port.get_initial_count_flow("count-kcount1")).expect("flow");
    assert_eq!(flow.record_id, "count-kcount1");
    assert_eq!(flow.record_version, 1);
    assert_eq!(flow.version, 0);
    assert_eq!(flow.state, "draft");
    assert_eq!(flow.steps.len(), 2);
    assert_eq!(flow.steps[0].key, "draft");
    assert_eq!(flow.steps[0].primary.as_ref().map(|p| p.user_id.as_str()), Some("prep1"));
    assert_eq!(flow.steps[1].candidates[0].user_id, "rev1");
    assert!(flow.can_manage);
    assert_eq!(flow.current.as_ref().map(|s| s.key.as_str()), Some("draft"));
}

#[test]
fn http_initial_count_malformed_foreign_and_denied_fail_closed() {
    let selection_url = api("/initial-physical-stock");
    let foreign = initial_json(INITIAL_SELECTION_OK).replace("\"co1\"", "\"other-co\"");
    let map = Map::new(&[(selection_url.as_str(), 200, foreign.as_str())]);
    let port = http_map(map);
    let err = run(port.get_initial_count(None, None, None)).expect_err("foreign company must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    let bad_context = initial_json(INITIAL_SELECTION_OK).replace(CUSTOMER_CONTEXT_KEY, "short");
    let map = Map::new(&[(selection_url.as_str(), 200, bad_context.as_str())]);
    let port = http_map(map);
    let err = run(port.get_initial_count(None, None, None)).expect_err("bad context must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    let map = Map::new(&[(
        selection_url.as_str(),
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    )]);
    let port = http_map(map);
    let err = run(port.get_initial_count(None, None, None)).expect_err("denied read must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let record_url = api("/initial-physical-stock/count-kcount1");
    let other = initial_record_body(&INITIAL_RECORD_JSON.replace("count-kcount1", "count-other"));
    let map = Map::new(&[(record_url.as_str(), 200, other.as_str())]);
    let port = http_map(map);
    let err = run(port.get_initial_count_record("count-kcount1")).expect_err("wrong record must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    let flow_url = api("/initial-physical-stock/count-kcount1/flow");
    let wrong_flow = initial_flow_body(0).replace("count-kcount1", "count-other");
    let map = Map::new(&[(flow_url.as_str(), 200, wrong_flow.as_str())]);
    let port = http_map(map);
    let err = run(port.get_initial_count_flow("count-kcount1")).expect_err("wrong flow must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
}

#[test]
fn http_create_initial_count_posts_verifies_and_reads_back() {
    let saved = initial_record_body(INITIAL_RECORD_JSON);
    let seq = SeqB::new(&[(201, INITIAL_CREATE_RECEIPT), (200, saved.as_str())]);
    let port = seq_http(seq.clone());
    let receipt = initial_create(&port, "kcount1").expect("create receipt");
    assert_eq!(receipt.id, "count-kcount1");
    assert_eq!(receipt.status, "draft");
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.journal_id, None);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, api("/initial-physical-stock"));
    assert_eq!(calls[1].1, api("/initial-physical-stock/count-kcount1"));
    assert!(calls[0].0.starts_with("POST"));
    assert_eq!(calls[1].0, "GET");
    for needle in [
        r#""expectedVersion":0"#,
        CUSTOMER_CONTEXT_KEY,
        r#""warehouseId":"wh1""#,
        r#""countDate":"2026-01-15""#,
        r#""reason":"First physical count""#,
        r#""productId":"prod1""#,
        r#""countedQuantity":"12.500""#,
        r#""unitCost":"10.00""#,
        r#""allocations":[]"#,
    ] {
        assert!(calls[0].0.contains(needle), "missing {needle} in {}", calls[0].0);
    }
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kcount1"));
}

#[test]
fn http_create_initial_count_with_lot_allocation_posts_and_reads_back() {
    let saved_record = INITIAL_RECORD_JSON
        .replace("\"productId\":\"prod1\"", "\"productId\":\"prod2\"")
        .replace("\"reason\":\"First physical count\"", "\"reason\":\"Lot physical count\"");
    let saved = initial_record_body(&saved_record);
    let seq = SeqB::new(&[(201, INITIAL_CREATE_RECEIPT), (200, saved.as_str())]);
    let port = seq_http(seq.clone());
    let allocations = vec![InitialCountAllocation {
        lot_id: None,
        lot_code: Some("LOT-1".to_owned()),
        serial_number: None,
        manufactured_date: Some("2026-01-01".to_owned()),
        expiry_date: Some("2027-01-01".to_owned()),
        counted_quantity: "5".to_owned(),
        unit_cost: Some("2.50".to_owned()),
    }];
    let receipt = run(port.create_initial_count(
        0,
        CUSTOMER_CONTEXT_KEY,
        "wh1",
        "prod2",
        "2026-01-15",
        "Lot physical count",
        "5",
        None,
        &allocations,
        "kcount1",
    ))
    .expect("lot create receipt");
    assert_eq!(receipt.id, "count-kcount1");
    assert_eq!(receipt.status, "draft");
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    for needle in [
        r#""productId":"prod2""#,
        r#""lotCode":"LOT-1""#,
        r#""manufacturedDate":"2026-01-01""#,
        r#""expiryDate":"2027-01-01""#,
        r#""countedQuantity":"5""#,
        r#""unitCost":"2.50""#,
    ] {
        assert!(calls[0].0.contains(needle), "missing {needle} in {}", calls[0].0);
    }
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kcount1"));
}

#[test]
fn http_create_initial_count_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    let base = |port: &HttpServicePort<SeqB>,
                version: i64,
                context: &str,
                date: &str,
                reason: &str,
                quantity: &str,
                cost: Option<&str>,
                allocations: &[InitialCountAllocation],
                key: &str| {
        run(port.create_initial_count(
            version, context, "wh1", "prod1", date, reason, quantity, cost, allocations, key,
        ))
    };
    let mut with_lot_id = vec![InitialCountAllocation {
        lot_id: Some("lot-old".to_owned()),
        lot_code: Some("LOT-1".to_owned()),
        serial_number: None,
        manufactured_date: None,
        expiry_date: None,
        counted_quantity: "5".to_owned(),
        unit_cost: Some("2.50".to_owned()),
    }];
    let mut bad_expiry = with_lot_id.clone();
    bad_expiry[0].lot_id = None;
    bad_expiry[0].expiry_date = Some("2027-02-30".to_owned());
    with_lot_id[0].unit_cost = Some("2.50".to_owned());
    for err in [
        base(&port, 1, CUSTOMER_CONTEXT_KEY, "2026-01-15", "First physical count", "12.500", Some("10.00"), &[], "kcount-val"),
        base(&port, 0, "short", "2026-01-15", "First physical count", "12.500", Some("10.00"), &[], "kcount-val"),
        base(&port, 0, CUSTOMER_CONTEXT_KEY, "2026-02-30", "First physical count", "12.500", Some("10.00"), &[], "kcount-val"),
        base(&port, 0, CUSTOMER_CONTEXT_KEY, "2026-01-15", "abc", "12.500", Some("10.00"), &[], "kcount-val"),
        base(&port, 0, CUSTOMER_CONTEXT_KEY, "2026-01-15", "First physical count", "1.0001", Some("10.00"), &[], "kcount-val"),
        base(&port, 0, CUSTOMER_CONTEXT_KEY, "2026-01-15", "First physical count", "12.500", Some("10.005"), &[], "kcount-val"),
        base(&port, 0, CUSTOMER_CONTEXT_KEY, "2026-01-15", "First physical count", "5", None, &with_lot_id, "kcount-val"),
        base(&port, 0, CUSTOMER_CONTEXT_KEY, "2026-01-15", "First physical count", "5", None, &bad_expiry, "kcount-val"),
        base(&port, 0, CUSTOMER_CONTEXT_KEY, "2026-01-15", "First physical count", "12.500", Some("10.00"), &[], "  "),
    ] {
        let err = err.expect_err("invalid create must fail locally");
        assert!(matches!(err, ServiceError::Invalid(_)), "{err:?}");
    }
    assert!(seq.calls().is_empty());
}

#[test]
fn http_create_initial_count_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = initial_create(&port, "kcount-forbid").expect_err("denied create must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, api("/initial-physical-stock"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kcount-forbid"));
}

#[test]
fn http_create_initial_count_replay_same_key_same_receipt() {
    let saved = initial_record_body(INITIAL_RECORD_JSON);
    let seq = SeqB::new(&[
        (201, INITIAL_CREATE_RECEIPT),
        (200, saved.as_str()),
        (200, INITIAL_CREATE_RECEIPT),
        (200, saved.as_str()),
    ]);
    let port = seq_http(seq.clone());
    let first = initial_create(&port, "kcount1").expect("first receipt");
    let second = initial_create(&port, "kcount1").expect("replay receipt");
    assert_eq!(first, second);
    assert_eq!(first.id, "count-kcount1");
    let calls = seq.calls();
    assert_eq!(calls.len(), 4);
    assert!(calls
        .iter()
        .filter(|call| call.0.starts_with("POST"))
        .all(|call| header(&call.2, "idempotency-key") == Some("kcount1")));
    assert_eq!(calls[0].0, calls[2].0);
    assert_eq!(calls[1].1, calls[3].1);
}

#[test]
fn http_create_initial_count_result_unknown_on_receipt_mismatch() {
    let wrong = INITIAL_CREATE_RECEIPT.replace("count-kcount1", "count-other");
    let seq = SeqB::new(&[(201, wrong.as_str())]);
    let port = seq_http(seq.clone());
    let err = initial_create(&port, "kcount1").expect_err("wrong receipt must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 1);
}

#[test]
fn http_create_initial_count_result_unknown_on_reread_mismatch() {
    let wrong_record = INITIAL_RECORD_JSON.replace("First physical count", "Other reason here");
    let saved = initial_record_body(&wrong_record);
    let seq = SeqB::new(&[(201, INITIAL_CREATE_RECEIPT), (200, saved.as_str())]);
    let port = seq_http(seq.clone());
    let err = initial_create(&port, "kcount1").expect_err("reread mismatch must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 2);
}

fn initial_approved_record() -> String {
    INITIAL_RECORD_JSON
        .replace("\"status\":\"draft\"", "\"status\":\"approved\"")
        .replace("\"version\":1", "\"version\":2")
}

fn initial_approve(
    port: &HttpServicePort<SeqB>,
    key: &str,
) -> Result<InitialCountReceipt, ServiceError> {
    run(port.initial_count_action(
        "count-kcount1",
        InitialCountAction::Approve,
        1,
        Some("Count reviewed and approved"),
        &[],
        key,
    ))
}

#[test]
fn http_initial_count_action_posts_verifies_and_reads_back() {
    let saved = initial_record_body(&initial_approved_record());
    let seq = SeqB::new(&[(200, INITIAL_APPROVE_RECEIPT), (200, saved.as_str())]);
    let port = seq_http(seq.clone());
    let receipt = initial_approve(&port, "kapprove1").expect("approve receipt");
    assert_eq!(receipt.id, "count-kcount1");
    assert_eq!(receipt.status, "approved");
    assert_eq!(receipt.version, 2);
    assert_eq!(receipt.journal_id, None);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, api("/initial-physical-stock/count-kcount1/approve"));
    assert_eq!(calls[1].1, api("/initial-physical-stock/count-kcount1"));
    assert!(calls[0].0.starts_with("POST"));
    assert_eq!(calls[1].0, "GET");
    for needle in [
        r#""expectedVersion":1"#,
        r#""attachmentSetIds":[]"#,
        r#""reason":"Count reviewed and approved""#,
    ] {
        assert!(calls[0].0.contains(needle), "missing {needle} in {}", calls[0].0);
    }
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kapprove1"));
}

#[test]
fn http_initial_count_action_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    let many = vec!["set1".to_owned(); 11];
    let some_ids = vec!["set1".to_owned()];
    for err in [
        run(port.initial_count_action("count-kcount1", InitialCountAction::Approve, 0, Some("Count reviewed and approved"), &[], "kact-val")),
        run(port.initial_count_action("count-kcount1", InitialCountAction::Approve, 1, None, &[], "kact-val")),
        run(port.initial_count_action("count-kcount1", InitialCountAction::Approve, 1, Some("ab"), &[], "kact-val")),
        run(port.initial_count_action("count-kcount1", InitialCountAction::Submit, 1, Some("Submit with reason"), &[], "kact-val")),
        run(port.initial_count_action("count-kcount1", InitialCountAction::Submit, 1, None, &many, "kact-val")),
        run(port.initial_count_action("count-kcount1", InitialCountAction::Approve, 1, Some("Count reviewed and approved"), &some_ids, "kact-val")),
        run(port.initial_count_action("count-kcount1", InitialCountAction::Approve, 1, Some("Count reviewed and approved"), &[], "  ")),
        run(port.initial_count_action("", InitialCountAction::Approve, 1, Some("Count reviewed and approved"), &[], "kact-val")),
    ] {
        let err = err.expect_err("invalid action must fail locally");
        assert!(matches!(err, ServiceError::Invalid(_)), "{err:?}");
    }
    assert!(seq.calls().is_empty());
}

#[test]
fn http_initial_count_action_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = initial_approve(&port, "kapprove-forbid").expect_err("denied action must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, api("/initial-physical-stock/count-kcount1/approve"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kapprove-forbid"));
}

#[test]
fn http_initial_count_action_replay_same_key_same_receipt() {
    let saved = initial_record_body(&initial_approved_record());
    let seq = SeqB::new(&[
        (200, INITIAL_APPROVE_RECEIPT),
        (200, saved.as_str()),
        (200, INITIAL_APPROVE_RECEIPT),
        (200, saved.as_str()),
    ]);
    let port = seq_http(seq.clone());
    let first = initial_approve(&port, "kapprove1").expect("first receipt");
    let second = initial_approve(&port, "kapprove1").expect("replay receipt");
    assert_eq!(first, second);
    assert_eq!(first.version, 2);
    let calls = seq.calls();
    assert_eq!(calls.len(), 4);
    assert!(calls
        .iter()
        .filter(|call| call.0.starts_with("POST"))
        .all(|call| header(&call.2, "idempotency-key") == Some("kapprove1")));
    assert_eq!(calls[0].0, calls[2].0);
}

#[test]
fn http_initial_count_action_result_unknown_on_receipt_mismatch() {
    let wrong = INITIAL_APPROVE_RECEIPT.replace("approved", "posted");
    let seq = SeqB::new(&[(200, wrong.as_str())]);
    let port = seq_http(seq.clone());
    let err = initial_approve(&port, "kapprove1").expect_err("wrong receipt must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 1);
}

#[test]
fn http_initial_count_action_result_unknown_on_reread_mismatch() {
    let saved = initial_record_body(INITIAL_RECORD_JSON);
    let seq = SeqB::new(&[(200, INITIAL_APPROVE_RECEIPT), (200, saved.as_str())]);
    let port = seq_http(seq.clone());
    let err = initial_approve(&port, "kapprove1").expect_err("reread mismatch must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 2);
}

fn initial_assign(
    port: &HttpServicePort<SeqB>,
    key: &str,
) -> Result<erpx_service_product_ui::port::InitialCountAssignReceipt, ServiceError> {
    run(port.assign_initial_count(
        "count-kcount1",
        "submitted",
        "rev1",
        0,
        1,
        "Assign reviewer",
        key,
    ))
}

#[test]
fn http_assign_initial_count_posts_verifies_and_reads_back() {
    let saved = initial_flow_assigned_body(2);
    let seq = SeqB::new(&[(200, INITIAL_ASSIGN_RECEIPT), (200, saved.as_str())]);
    let port = seq_http(seq.clone());
    let receipt = initial_assign(&port, "kassign1").expect("assign receipt");
    assert_eq!(receipt.id, "count-kcount1");
    assert_eq!(receipt.version, 2);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, api("/initial-physical-stock/count-kcount1/flow"));
    assert_eq!(calls[1].1, api("/initial-physical-stock/count-kcount1/flow"));
    assert!(calls[0].0.starts_with("POST"));
    assert_eq!(calls[1].0, "GET");
    for needle in [
        r#""stepKey":"submitted""#,
        r#""userId":"rev1""#,
        r#""expectedVersion":0"#,
        r#""recordVersion":1"#,
        r#""reason":"Assign reviewer""#,
        r#""saveDefault":false"#,
    ] {
        assert!(calls[0].0.contains(needle), "missing {needle} in {}", calls[0].0);
    }
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kassign1"));
}

#[test]
fn http_assign_initial_count_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    for err in [
        run(port.assign_initial_count("count-kcount1", "submitted", "rev1", 0, 0, "Assign reviewer", "kassign-val")),
        run(port.assign_initial_count("count-kcount1", "submitted", "rev1", 0, 1, "ab", "kassign-val")),
        run(port.assign_initial_count("count-kcount1", "submitted", "", 0, 1, "Assign reviewer", "kassign-val")),
        run(port.assign_initial_count("count-kcount1", "", "rev1", 0, 1, "Assign reviewer", "kassign-val")),
        run(port.assign_initial_count("count-kcount1", "submitted", "rev1", -1, 1, "Assign reviewer", "kassign-val")),
        run(port.assign_initial_count("count-kcount1", "submitted", "rev1", 0, 1, "Assign reviewer", "  ")),
    ] {
        let err = err.expect_err("invalid assign must fail locally");
        assert!(matches!(err, ServiceError::Invalid(_)), "{err:?}");
    }
    assert!(seq.calls().is_empty());
}

#[test]
fn http_assign_initial_count_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    let err = initial_assign(&port, "kassign-forbid").expect_err("denied assign must fail");
    assert_eq!(err, ServiceError::Forbidden);
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, api("/initial-physical-stock/count-kcount1/flow"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("kassign-forbid"));
}

#[test]
fn http_assign_initial_count_replay_same_key_same_receipt() {
    let saved = initial_flow_assigned_body(2);
    let seq = SeqB::new(&[
        (200, INITIAL_ASSIGN_RECEIPT),
        (200, saved.as_str()),
        (200, INITIAL_ASSIGN_RECEIPT),
        (200, saved.as_str()),
    ]);
    let port = seq_http(seq.clone());
    let first = initial_assign(&port, "kassign1").expect("first receipt");
    let second = initial_assign(&port, "kassign1").expect("replay receipt");
    assert_eq!(first, second);
    assert_eq!(first.version, 2);
    let calls = seq.calls();
    assert_eq!(calls.len(), 4);
    assert!(calls
        .iter()
        .filter(|call| call.0.starts_with("POST"))
        .all(|call| header(&call.2, "idempotency-key") == Some("kassign1")));
    assert_eq!(calls[0].0, calls[2].0);
}

#[test]
fn http_assign_initial_count_result_unknown_on_reread_mismatch() {
    let saved = initial_flow_body(0);
    let seq = SeqB::new(&[(200, INITIAL_ASSIGN_RECEIPT), (200, saved.as_str())]);
    let port = seq_http(seq.clone());
    let err = initial_assign(&port, "kassign1").expect_err("reread mismatch must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_assign_initial_count_result_unknown_when_step_primary_differs() {
    let saved = initial_flow_body(2);
    let seq = SeqB::new(&[(200, INITIAL_ASSIGN_RECEIPT), (200, saved.as_str())]);
    let port = seq_http(seq.clone());
    let err = initial_assign(&port, "kassign1").expect_err("unassigned step must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_assign_initial_count_result_unknown_when_record_version_differs() {
    let saved = initial_flow_assigned_body(2).replace(
        r#""recordVersion":1"#,
        r#""recordVersion":2"#,
    );
    let seq = SeqB::new(&[(200, INITIAL_ASSIGN_RECEIPT), (200, saved.as_str())]);
    let port = seq_http(seq.clone());
    let err = initial_assign(&port, "kassign1").expect_err("record version mismatch must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_assign_initial_count_result_unknown_when_assign_event_differs() {
    let saved = initial_flow_assigned_body(2).replace(
        r#""reason":"Assign reviewer → Reviewer One""#,
        r#""reason":"Assign reviewer""#,
    );
    let seq = SeqB::new(&[(200, INITIAL_ASSIGN_RECEIPT), (200, saved.as_str())]);
    let port = seq_http(seq.clone());
    let err = initial_assign(&port, "kassign1").expect_err("assign event mismatch must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn mock_initial_count_gates_receipts_and_draft_rules() {
    let mock = Mock::sample();
    let mut workspace = initial_workspace_sample();
    assert!(initial_selection_reviewed(&workspace, "wh1", "prod1", "2026-01-15"));
    assert!(!initial_selection_reviewed(&workspace, "wh1", "prod1", "2026-01-16"));
    assert!(initial_prepare_open(&workspace, "wh1", "prod1", "2026-01-15"));
    assert!(!initial_prepare_open(&workspace, "wh1", "prod2", "2026-01-15"));
    assert!(initial_prepare_ok(
        &workspace, "wh1", "prod1", "2026-01-15", "First physical count", "12.500", "10.00", &[]
    ));
    assert!(!initial_prepare_ok(
        &workspace, "wh1", "prod1", "2026-01-15", "abc", "12.500", "10.00", &[]
    ));
    assert!(!initial_prepare_ok(
        &workspace, "wh1", "prod1", "2026-01-15", "First physical count", "1.0001", "10.00", &[]
    ));
    let lot = InitialCountAllocation {
        lot_id: None,
        lot_code: Some("LOT-1".to_owned()),
        serial_number: None,
        manufactured_date: Some("2026-01-01".to_owned()),
        expiry_date: Some("2027-01-01".to_owned()),
        counted_quantity: "5".to_owned(),
        unit_cost: Some("2.50".to_owned()),
    };
    let lot2 = InitialCountAllocation {
        counted_quantity: "7.500".to_owned(),
        ..lot.clone()
    };
    assert!(initial_allocation_ok(&lot, "lot"));
    assert!(!initial_allocation_ok(
        &InitialCountAllocation {
            lot_id: Some("lot-old".to_owned()),
            ..lot.clone()
        },
        "lot"
    ));
    assert!(!initial_allocation_ok(&lot, "serial"));
    assert_eq!(
        initial_lot_total(&[lot.clone(), lot2.clone()]).as_deref(),
        Some("12.500")
    );
    workspace.selection.product_id = Some("prod2".to_owned());
    assert!(initial_prepare_ok(
        &workspace,
        "wh1",
        "prod2",
        "2026-01-15",
        "Lot physical count",
        "12.500",
        "",
        &[lot.clone(), lot2.clone()]
    ));
    assert!(!initial_prepare_ok(
        &workspace,
        "wh1",
        "prod2",
        "2026-01-15",
        "Lot physical count",
        "6",
        "",
        &[lot.clone()]
    ));
    let record = initial_record_sample();
    assert_eq!(
        initial_actions(&record),
        vec![InitialCountAction::Submit, InitialCountAction::Cancel]
    );
    assert!(initial_action_ok(
        &record,
        InitialCountAction::Submit,
        "",
        &["set-1".to_owned()]
    ));
    assert!(!initial_action_ok(
        &record,
        InitialCountAction::Submit,
        "A reason",
        &[]
    ));
    assert!(!initial_action_ok(
        &record,
        InitialCountAction::Approve,
        "Count reviewed and approved",
        &[]
    ));
    assert!(initial_action_ok(
        &record,
        InitialCountAction::Cancel,
        "Cancel this count",
        &[]
    ));
    assert_eq!(
        initial_attachment_ids(" set-1, set-2 ,, ").len(),
        2
    );
    let flow = initial_flow_sample();
    assert!(initial_assign_open(&flow));
    assert!(initial_assign_ok(&flow, "submitted", "rev1", "Assign reviewer"));
    assert!(!initial_assign_ok(&flow, "submitted", "prep1", "Assign reviewer"));
    assert!(!initial_assign_ok(&flow, "draft", "rev1", "Assign reviewer"));
    assert!(!initial_assign_ok(&flow, "submitted", "rev1", "ab"));
    assert_ne!(
        initial_unavailable_text(Some("prior-stock-history")),
        initial_unavailable_text(Some("stock-authority-required"))
    );
    assert_eq!(
        initial_unavailable_text(Some("schema-required")),
        "Initial physical-count preparation is not ready. An authorized administrator must finish the reviewed setup first. Existing records are retained."
    );
    let receipt = run(mock.create_initial_count(
        0,
        CUSTOMER_CONTEXT_KEY,
        "wh1",
        "prod1",
        "2026-01-15",
        "First physical count",
        "12.500",
        Some("10.00"),
        &[],
        "kmock-count",
    ))
    .expect("mock create receipt");
    assert_eq!(receipt.id, "count-kmock-count");
    assert_eq!(receipt.status, "draft");
    assert_eq!(receipt.version, 1);
    let receipt = run(mock.initial_count_action(
        "count-1",
        InitialCountAction::Post,
        3,
        Some("Post this count"),
        &[],
        "kmock-post",
    ))
    .expect("mock post receipt");
    assert_eq!(receipt.status, "posted");
    assert_eq!(receipt.version, 4);
    assert_eq!(receipt.journal_id.as_deref(), Some("journal-1"));
    let receipt = run(mock.assign_initial_count(
        "count-1",
        "submitted",
        "rev1",
        0,
        1,
        "Assign reviewer",
        "kmock-assign",
    ))
    .expect("mock assign receipt");
    assert_eq!(receipt.id, "count-1");
    assert_eq!(receipt.version, 2);
    let _ = workspace.record.is_none();
}

#[test]
fn rendered_initial_count_form_from_fake_port() {
    let mut mock = Mock::sample();
    mock.initial_workspace.record = None;
    mock.initial_workspace.can_prepare = true;
    mock.initial_workspace.context_key = Some(CUSTOMER_CONTEXT_KEY.to_owned());
    let (_, all) = rendered(initial_root, list_props(arc_port(mock)));
    has(&all, "Service initial physical stock count");
    has(&all, "Actual warehouse");
    has(&all, "Main Warehouse");
    has(&all, "Stock item");
    has(&all, "SKU-1 · Spare Part");
    has(&all, "Review warehouse, item, accounts and current period");
    has(&all, "Physical-count evidence and reason");
    has(&all, "Record counted quantity and verified cost");
}

#[test]
fn rendered_initial_count_view_only_without_prepare_right() {
    let (_, all) = rendered(initial_root, list_props(arc_port(empty_mock())));
    has(&all, "Service initial physical stock count");
    has(&all, "View only");
    has(&all, "Stock assignment");
    assert!(!all.contains("Record counted quantity and verified cost"));
}

#[test]
fn rendered_initial_count_record_detail_actions_and_flow() {
    let (_, all) = rendered(
        initial_record_root,
        record_props(arc_port(Mock::sample()), "count-1"),
    );
    has(&all, "CNT-1 · draft");
    has(&all, "Main Warehouse · SKU-1 · Spare Part");
    has(&all, "12.500 pcs");
    has(&all, "Submit for independent review");
    has(&all, "Attached evidence set ids");
    has(&all, "Original workflow responsibility");
    has(&all, "Prepare count");
    has(&all, "Assign this count only");
    has(&all, "Assignment reason");
}

#[test]
fn rendered_initial_count_record_view_only_without_actions() {
    let mut mock = Mock::sample();
    if let Some(record) = &mut mock.initial_workspace.record {
        record.can_submit = false;
        record.can_approve = false;
        record.can_post = false;
        record.can_reject = false;
        record.can_cancel = false;
    }
    mock.initial_flow.can_manage = false;
    let (_, all) = rendered(
        initial_record_root,
        record_props(arc_port(mock), "count-1"),
    );
    has(&all, "CNT-1 · draft");
    has(&all, "No further step is available for this count in your role.");
    assert!(!all.contains("Assign this count only"));
    assert!(!all.contains("Submit for independent review"));
}

fn agreement_workspace_denied() -> AgreementWorkspace {
    let mut workspace = agreement_workspace_sample();
    workspace.can_create_agreement = false;
    workspace
}

#[test]
fn mock_agreement_workspace_rows_and_role_gates() {
    let mock = Mock::sample();
    let workspace = run(mock.get_agreement_workspace()).expect("agreement workspace");
    assert!(agreement_create_open(&workspace));
    assert_eq!(workspace.workspace_key, "wk-agreements-1");
    assert_eq!(agreement_currency_of(&workspace, "party-existing"), "THB");
    assert_eq!(agreement_currency_of(&workspace, "missing"), "");
    assert_eq!(agreement_branches(&workspace).len(), 2);
    assert_eq!(agreement_departments(&workspace, "br1").len(), 1);
    assert!(agreement_departments(&workspace, "br2").is_empty());
    assert_eq!(agreement_assets(&workspace, "br1").len(), 1);
    assert!(agreement_assets(&workspace, "br2").is_empty());
    let draft = &workspace.agreements[0];
    let row = agreement_row(draft);
    assert_eq!(row.title, "Annual compressor cover");
    assert_eq!(row.tag, "draft");
    assert_eq!(
        agreement_actions(draft),
        vec![
            AgreementReviewAction::Activate,
            AgreementReviewAction::Reject
        ]
    );
    assert!(agreement_review_open(draft));
    let active = &workspace.agreements[1];
    assert_eq!(
        agreement_actions(active),
        vec![AgreementReviewAction::Retire]
    );
    let rejected = &workspace.agreements[2];
    assert!(agreement_actions(rejected).is_empty());
    assert!(!agreement_review_open(rejected));
    assert!(!agreement_create_open(&agreement_workspace_denied()));
    assert_eq!(minor_label(150_000), "1500.00");
    assert_eq!(minor_label(5), "0.05");
    assert_eq!(AgreementReviewAction::Activate.receipt_status(), "active");
    assert_eq!(AgreementReviewAction::Reject.receipt_status(), "rejected");
    assert_eq!(AgreementReviewAction::Retire.expected_status(), "active");
    let mut denied = Mock::sample();
    denied.fail = Some(ServiceError::Forbidden);
    assert_eq!(
        run(denied.get_agreement_workspace()).expect_err("denied workspace must fail"),
        ServiceError::Forbidden
    );
}

#[test]
fn mock_agreement_create_and_review_receipts() {
    let mock = Mock::sample();
    let created = run(mock.create_agreement(
        "br1",
        None,
        "party-existing",
        None,
        "Annual compressor cover",
        "2026-01-01",
        "2026-12-31",
        "THB",
        150_000,
        500,
        "kag1",
    ))
    .expect("agreement receipt");
    assert_eq!(created.id, "service-agreement-kag1");
    assert_eq!(created.status, "draft");
    assert_eq!(created.version, 1);
    let reviewed = run(mock.agreement_review(
        "agr-draft",
        AgreementReviewAction::Activate,
        1,
        "Terms reviewed",
        "krev1",
    ))
    .expect("review receipt");
    assert_eq!(reviewed.id, "agr-draft");
    assert_eq!(reviewed.status, "active");
    assert_eq!(reviewed.version, 2);
    let mut denied = Mock::sample();
    denied.fail = Some(ServiceError::Forbidden);
    assert_eq!(
        run(denied.agreement_review(
            "agr-draft",
            AgreementReviewAction::Reject,
            1,
            "Terms reviewed",
            "krev2",
        ))
        .expect_err("denied review must fail"),
        ServiceError::Forbidden
    );
}

#[test]
fn agreement_draft_validation_matrix() {
    let workspace = agreement_workspace_sample();
    let good = |title: &str,
                start: &str,
                end: &str,
                rate: &str,
                warranty: &str| {
        agreement_draft_ok(
            &workspace,
            "br1",
            "dept1",
            "party-existing",
            "asset1",
            title,
            start,
            end,
            rate,
            warranty,
        )
    };
    assert!(good("Annual compressor cover", "2026-01-01", "2026-12-31", "1500.00", "5"));
    assert!(good("Annual compressor cover", "2024-02-29", "2024-02-29", "0", "100"));
    assert!(!good("Sh", "2026-01-01", "2026-12-31", "1500.00", "5"));
    assert!(!good(
        &"a".repeat(161),
        "2026-01-01",
        "2026-12-31",
        "1500.00",
        "5"
    ));
    assert!(!good("Annual compressor cover", "2026-12-31", "2026-01-01", "1", "5"));
    assert!(!good("Annual compressor cover", "2026-02-29", "2026-12-31", "1", "5"));
    assert!(!good("Annual compressor cover", "2026-01-01", "2026-12-31", "-1", "5"));
    assert!(!good("Annual compressor cover", "2026-01-01", "2026-12-31", "12.345", "5"));
    assert!(!good("Annual compressor cover", "2026-01-01", "2026-12-31", "1", "100.01"));
    assert!(!good("Annual compressor cover", "2026-01-01", "2026-12-31", "1", "-1"));
    assert!(!agreement_draft_ok(
        &workspace, "brX", "", "party-existing", "", "Annual cover", "2026-01-01",
        "2026-12-31", "1", "0"
    ));
    assert!(!agreement_draft_ok(
        &workspace, "br2", "dept1", "party-existing", "", "Annual cover", "2026-01-01",
        "2026-12-31", "1", "0"
    ));
    assert!(!agreement_draft_ok(
        &workspace, "br1", "", "party-missing", "", "Annual cover", "2026-01-01",
        "2026-12-31", "1", "0"
    ));
    assert!(!agreement_draft_ok(
        &workspace, "br1", "", "party-existing", "asset-missing", "Annual cover",
        "2026-01-01", "2026-12-31", "1", "0"
    ));
    let mut scoped = agreement_workspace_sample();
    scoped.scope_department_id = Some("dept1".to_owned());
    assert!(!agreement_draft_ok(
        &scoped, "br1", "", "party-existing", "", "Annual cover", "2026-01-01",
        "2026-12-31", "1", "0"
    ));
    assert!(agreement_draft_ok(
        &scoped, "br1", "dept1", "party-existing", "", "Annual cover", "2026-01-01",
        "2026-12-31", "1", "0"
    ));
    let mut no_assets = agreement_workspace_sample();
    no_assets.can_use_asset_references = false;
    assert!(!agreement_draft_ok(
        &no_assets, "br1", "dept1", "party-existing", "asset1", "Annual cover",
        "2026-01-01", "2026-12-31", "1", "0"
    ));
    assert_eq!(agreement_minor_of("1500.00"), Some(150_000));
    assert_eq!(agreement_minor_of("0.05"), Some(5));
    assert_eq!(agreement_minor_of("-1"), None);
    assert_eq!(warranty_bps_of("5"), Some(500));
    assert_eq!(warranty_bps_of("12.5"), Some(1250));
    assert_eq!(warranty_bps_of("100"), Some(10_000));
    assert_eq!(warranty_bps_of("100.01"), None);
    assert!(agreement_review_draft_ok("Terms reviewed"));
    assert!(!agreement_review_draft_ok("no"));
    assert!(!agreement_review_draft_ok(&"a".repeat(3001)));
}

const AGREEMENT_WORKSPACE_OK: &str = r#"{"data":{"agreements":[{"id":"agr-draft","title":"Annual compressor cover","status":"draft","version":1,"customer_id":"party-existing","customer_name":"Existing Co","branch_id":"br1","department_id":null,"asset_id":null,"asset_code":null,"start_date":"2026-01-01","end_date":"2026-12-31","currency":"THB","visit_rate_minor":150000,"warranty_discount_bps":500,"can_review":1,"can_activate":1,"can_reject":0,"can_retire":0,"can_request":0}],"orders":[],"customers":[{"id":"party-existing","name":"Existing Co","currency":"THB"}],"assets":[{"id":"asset1","code":"CMP-1","name":"Compressor","version":3,"branch_id":"br1","department_id":null}],"tickets":[],"people":[],"nodes":[{"id":"br1","kind":"branch","display_name":"Bangkok","branch_id":"br1"},{"id":"dept1","kind":"department","display_name":"Field Team","branch_id":"br1"}],"referenceScope":{"branchId":"br1","departmentId":null},"workspaceKey":"wk1","canWrite":true,"canCreateAgreement":true,"canCreateOrder":true,"canUseParts":true,"canUseAssetReferences":true},"context":{"companyId":"co1","assignmentId":"asg1","assignmentVersion":3,"revision":7,"branchSlug":"bkk","branchId":"br1","departmentId":null,"departmentSlug":null,"userId":"user1","holdingId":"holding1","role":"worker","assignmentScopeKind":"branch","modules":["field_service"],"permissions":["records.read"],"expiresAt":1800000000000}}"#;

#[test]
fn http_agreement_workspace_parse_and_malformed() {
    let map = Map::new(&[(
        &api("/workspace"),
        200,
        AGREEMENT_WORKSPACE_OK,
    )]);
    let port = http_map(map.clone());
    let workspace = run(port.get_agreement_workspace()).expect("agreement workspace");
    assert!(workspace.can_create_agreement);
    assert!(workspace.can_use_asset_references);
    assert_eq!(workspace.workspace_key, "wk1");
    assert_eq!(workspace.scope_branch_id.as_deref(), Some("br1"));
    assert_eq!(workspace.agreements.len(), 1);
    assert!(workspace.agreements[0].can_activate);
    assert!(!workspace.agreements[0].can_reject);
    assert_eq!(workspace.customers[0].currency, "THB");
    assert_eq!(workspace.nodes.len(), 2);
    assert_eq!(workspace.assets[0].code, "CMP-1");
    assert_eq!(map.calls().len(), 1);
    assert_eq!(map.calls()[0].0, "GET");
    let missing_flags = AGREEMENT_WORKSPACE_OK.replace(r#""canCreateAgreement":true,"#, "");
    assert!(!missing_flags.contains("canCreateAgreement"));
    let port = http_map(Map::new(&[(&api("/workspace"), 200, missing_flags.as_str())]));
    let err = run(port.get_agreement_workspace()).expect_err("missing flag must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    let bad_status = AGREEMENT_WORKSPACE_OK.replace(r#""status":"draft""#, r#""status":"paused""#);
    let port = http_map(Map::new(&[(&api("/workspace"), 200, bad_status.as_str())]));
    let err = run(port.get_agreement_workspace()).expect_err("bad status must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    let denied = http_map(Map::new(&[(&api("/workspace"), 403, r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#)]));
    assert_eq!(
        run(denied.get_agreement_workspace()).expect_err("denied workspace must fail"),
        ServiceError::Forbidden
    );
}

#[test]
fn http_agreement_workspace_stale_envelope_fails_closed() {
    let matching = AGREEMENT_WORKSPACE_OK.to_owned();
    let rec = Rec::new(200, &matching);
    let workspace =
        run(http(rec.clone()).get_agreement_workspace()).expect("matching workspace");
    assert_eq!(workspace.scope_branch_id.as_deref(), Some("br1"));
    assert_eq!(workspace.scope_department_id, None);
    assert_eq!(rec.calls().len(), 1);
    for stale in [
        matching.replace(r#""companyId":"co1""#, r#""companyId":"co2""#),
        matching.replace(r#""assignmentId":"asg1""#, r#""assignmentId":"asg2""#),
        matching.replace(r#""revision":7"#, r#""revision":8"#),
        matching.replace(r#""branchSlug":"bkk""#, r#""branchSlug":"hn""#),
        matching.replace(
            r#""departmentSlug":null"#,
            r#""departmentSlug":"field""#,
        ),
        matching.replace(
            r#""branchSlug":"bkk","branchId":"br1""#,
            r#""branchSlug":"bkk","branchId":"br2""#,
        ),
        matching.replace(
            r#""branchSlug":"bkk","branchId":"br1","departmentId":null"#,
            r#""branchSlug":"bkk","branchId":"br1","departmentId":"dept1""#,
        ),
    ] {
        let rec = Rec::new(200, &stale);
        assert_eq!(
            run(http(rec.clone()).get_agreement_workspace())
                .expect_err("stale envelope must fail"),
            ServiceError::Unavailable("malformed agreement workspace".to_owned())
        );
        assert_eq!(rec.calls().len(), 1);
    }
}

const AGREEMENT_CREATE_OK: &str =
    r#"{"data":{"id":"service-agreement-kag1","status":"draft","version":1},"context":{}}"#;
const AGREEMENT_CREATE_READ_OK: &str = r#"{"context":{"companyId":"co1"},"receipt":{"id":"service-agreement-kag1","status":"draft","version":1},"agreement":{"id":"service-agreement-kag1","status":"draft","version":1},"event":{"version":1,"action":"create","actorId":"user1","reason":"Agreement drafted for independent review","status":"draft"},"money":{"transactionDate":"2026-01-01","currency":"THB","currencyScale":2,"amountUnits":"150000","usdUnits":"4300","fxRateId":null,"usedLatestFallback":false}}"#;
const AGREEMENT_REVIEW_OK: &str =
    r#"{"data":{"id":"agr-draft","status":"active","version":2},"context":{}}"#;
const AGREEMENT_REVIEW_READ_OK: &str = r#"{"context":{"companyId":"co1"},"receipt":{"id":"agr-draft","status":"active","version":2},"agreement":{"id":"agr-draft","status":"active","version":2},"event":{"version":2,"action":"activate","actorId":"user2","reason":"Terms reviewed","status":"active"}}"#;

fn agreement_create(
    port: &HttpServicePort<SeqB>,
    key: &str,
) -> Result<AgreementReceipt, ServiceError> {
    run(port.create_agreement(
        "br1",
        None,
        "party-existing",
        None,
        "Annual compressor cover",
        "2026-01-01",
        "2026-12-31",
        "THB",
        150_000,
        500,
        key,
    ))
}

fn agreement_review_call(
    port: &HttpServicePort<SeqB>,
    key: &str,
) -> Result<AgreementReceipt, ServiceError> {
    run(port.agreement_review(
        "agr-draft",
        AgreementReviewAction::Activate,
        1,
        "Terms reviewed",
        key,
    ))
}

#[test]
fn http_create_agreement_posts_verifies_and_reads_back() {
    let seq = SeqB::new(&[(200, AGREEMENT_CREATE_OK), (200, AGREEMENT_CREATE_READ_OK)]);
    let port = seq_http(seq.clone());
    let receipt = agreement_create(&port, "kag1").expect("agreement receipt");
    assert_eq!(receipt.id, "service-agreement-kag1");
    assert_eq!(receipt.status, "draft");
    assert_eq!(receipt.version, 1);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""entity":"agreement""#));
    assert!(calls[0].0.contains(r#""branchId":"br1""#));
    assert!(calls[0].0.contains(r#""departmentId":null"#));
    assert!(calls[0].0.contains(r#""customerId":"party-existing""#));
    assert!(calls[0].0.contains(r#""assetId":null"#));
    assert!(calls[0].0.contains(r#""visitRateMinor":150000"#));
    assert!(calls[0].0.contains(r#""warrantyDiscountBps":500"#));
    assert!(calls[0].1.ends_with("/field-service"));
    assert!(calls[0]
        .2
        .iter()
        .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "kag1"));
    assert_eq!(calls[1].0, "GET");
    assert!(calls[1].1.ends_with("/field-service/agreements/creates/kag1"));
}

#[test]
fn http_create_agreement_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    for (title, start, end, currency, rate, warranty, key) in [
        ("Annual compressor cover", "2026-01-01", "2026-12-31", "THB", 150_000, 500, ""),
        ("Sh", "2026-01-01", "2026-12-31", "THB", 150_000, 500, "kag1"),
        ("Annual compressor cover", "2026-12-31", "2026-01-01", "THB", 150_000, 500, "kag1"),
        ("Annual compressor cover", "2026-02-29", "2026-12-31", "THB", 150_000, 500, "kag1"),
        ("Annual compressor cover", "2026-01-01", "2026-12-31", "TH", 150_000, 500, "kag1"),
        ("Annual compressor cover", "2026-01-01", "2026-12-31", "THB", -1, 500, "kag1"),
        ("Annual compressor cover", "2026-01-01", "2026-12-31", "THB", 150_000, 10_001, "kag1"),
    ] {
        let err = run(port.create_agreement(
            "br1", None, "party-existing", None, title, start, end, currency, rate, warranty,
            key,
        ))
        .expect_err("invalid agreement must fail locally");
        assert!(matches!(err, ServiceError::Invalid(_)), "{err:?}");
    }
    let err = run(port.create_agreement(
        "", None, "party-existing", None, "Annual compressor cover", "2026-01-01",
        "2026-12-31", "THB", 150_000, 500, "kag1",
    ))
    .expect_err("missing branch must fail locally");
    assert!(matches!(err, ServiceError::Invalid(_)));
    assert!(seq.calls().is_empty());
}

#[test]
fn http_create_agreement_forbidden_stops_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    assert_eq!(
        agreement_create(&port, "kag-forbid").expect_err("denied create must fail"),
        ServiceError::Forbidden
    );
    assert_eq!(seq.calls().len(), 1);
    assert!(seq.calls()[0].0.starts_with("POST "));
}

#[test]
fn http_create_agreement_replay_same_key_same_receipt() {
    let seq = SeqB::new(&[
        (200, AGREEMENT_CREATE_OK),
        (200, AGREEMENT_CREATE_READ_OK),
        (200, AGREEMENT_CREATE_OK),
        (200, AGREEMENT_CREATE_READ_OK),
    ]);
    let port = seq_http(seq.clone());
    let first = agreement_create(&port, "kag1").expect("first agreement receipt");
    let second = agreement_create(&port, "kag1").expect("replayed agreement receipt");
    assert_eq!(first, second);
    assert_eq!(seq.calls().len(), 4);
    for call in seq.calls().iter().filter(|call| call.0.starts_with("POST ")) {
        assert!(call
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "kag1"));
    }
}

#[test]
fn http_create_agreement_result_unknown_on_mismatch() {
    let wrong_post = r#"{"data":{"id":"service-agreement-other","status":"draft","version":1},"context":{}}"#;
    let seq = SeqB::new(&[(200, wrong_post)]);
    let port = seq_http(seq.clone());
    let err = agreement_create(&port, "kag1").expect_err("mismatched receipt must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 1);
    let wrong_money = AGREEMENT_CREATE_READ_OK.replace("150000", "999");
    let seq = SeqB::new(&[(200, AGREEMENT_CREATE_OK), (200, wrong_money.as_str())]);
    let port = seq_http(seq.clone());
    let err = agreement_create(&port, "kag1").expect_err("mismatched readback must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 2);
    let wrong_event = AGREEMENT_CREATE_READ_OK.replace("independent review", "no review");
    let seq = SeqB::new(&[(200, AGREEMENT_CREATE_OK), (200, wrong_event.as_str())]);
    let port = seq_http(seq.clone());
    assert!(matches!(
        agreement_create(&port, "kag1").expect_err("mismatched event must fail"),
        ServiceError::Unavailable(_)
    ));
    let missing = SeqB::new(&[
        (200, AGREEMENT_CREATE_OK),
        (404, r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#),
    ]);
    let port = seq_http(missing);
    assert!(matches!(
        agreement_create(&port, "kag1").expect_err("missing readback must fail"),
        ServiceError::Unavailable(_)
    ));
}

#[test]
fn http_agreement_review_posts_verifies_and_reads_back() {
    let seq = SeqB::new(&[(200, AGREEMENT_REVIEW_OK), (200, AGREEMENT_REVIEW_READ_OK)]);
    let port = seq_http(seq.clone());
    let receipt = agreement_review_call(&port, "krev1").expect("review receipt");
    assert_eq!(receipt.id, "agr-draft");
    assert_eq!(receipt.status, "active");
    assert_eq!(receipt.version, 2);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.contains(r#""entity":"agreement""#));
    assert!(calls[0].0.contains(r#""id":"agr-draft""#));
    assert!(calls[0].0.contains(r#""action":"activate""#));
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    assert!(calls[0].0.contains(r#""reason":"Terms reviewed""#));
    assert!(calls[0].1.ends_with("/field-service"));
    assert!(calls[0]
        .2
        .iter()
        .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "krev1"));
    assert_eq!(calls[1].0, "GET");
    assert!(calls[1].1.ends_with("/field-service/agreements/reviews/krev1"));
}

#[test]
fn http_agreement_review_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    for (id, version, reason, key) in [
        ("", 1, "Terms reviewed", "krev1"),
        ("agr-draft", 0, "Terms reviewed", "krev1"),
        ("agr-draft", 1, "no", "krev1"),
        ("agr-draft", 1, "Terms reviewed", ""),
    ] {
        let err = run(port.agreement_review(
            id,
            AgreementReviewAction::Activate,
            version,
            reason,
            key,
        ))
        .expect_err("invalid review must fail locally");
        assert!(matches!(err, ServiceError::Invalid(_)), "{err:?}");
    }
    assert!(seq.calls().is_empty());
}

#[test]
fn http_agreement_review_forbidden_and_conflict_stop_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    assert_eq!(
        agreement_review_call(&port, "krev-forbid").expect_err("denied review must fail"),
        ServiceError::Forbidden
    );
    assert_eq!(seq.calls().len(), 1);
    let conflict = (409, r#"{"error":{"code":"CONFLICT","message":"The record changed"}}"#);
    let seq = SeqB::new(&[conflict]);
    let port = seq_http(seq.clone());
    let err = agreement_review_call(&port, "krev-conflict").expect_err("stale review must fail");
    assert!(matches!(err, ServiceError::Conflict(..)));
    assert_eq!(seq.calls().len(), 1);
}

#[test]
fn http_agreement_review_replay_same_key_same_receipt() {
    let seq = SeqB::new(&[
        (200, AGREEMENT_REVIEW_OK),
        (200, AGREEMENT_REVIEW_READ_OK),
        (200, AGREEMENT_REVIEW_OK),
        (200, AGREEMENT_REVIEW_READ_OK),
    ]);
    let port = seq_http(seq.clone());
    let first = agreement_review_call(&port, "krev1").expect("first review receipt");
    let second = agreement_review_call(&port, "krev1").expect("replayed review receipt");
    assert_eq!(first, second);
    assert_eq!(seq.calls().len(), 4);
}

#[test]
fn http_agreement_review_result_unknown_on_mismatch() {
    let wrong_post = r#"{"data":{"id":"agr-draft","status":"active","version":3},"context":{}}"#;
    let seq = SeqB::new(&[(200, wrong_post)]);
    let port = seq_http(seq.clone());
    let err = agreement_review_call(&port, "krev1").expect_err("mismatched receipt must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 1);
    let wrong_event = AGREEMENT_REVIEW_READ_OK.replace(r#""action":"activate""#, r#""action":"reject""#);
    let seq = SeqB::new(&[(200, AGREEMENT_REVIEW_OK), (200, wrong_event.as_str())]);
    let port = seq_http(seq.clone());
    let err = agreement_review_call(&port, "krev1").expect_err("mismatched readback must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 2);
    let wrong_company = AGREEMENT_REVIEW_READ_OK.replace("co1", "co2");
    let seq = SeqB::new(&[(200, AGREEMENT_REVIEW_OK), (200, wrong_company.as_str())]);
    let port = seq_http(seq.clone());
    assert!(matches!(
        agreement_review_call(&port, "krev1").expect_err("foreign readback must fail"),
        ServiceError::Unavailable(_)
    ));
}

const REQUEST_CREATE_OK: &str =
    r#"{"data":{"id":"service-order-kreq1","ticketId":"ticket-kreq1","version":1,"status":"open"},"context":{}}"#;
const REQUEST_CREATE_READ_OK: &str = r#"{"context":{"companyId":"co1"},"receipt":{"id":"service-order-kreq1","ticketId":"ticket-kreq1","version":1,"status":"open"},"order":{"id":"service-order-kreq1","ticketId":"ticket-kreq1","agreementId":"agr-active","agreementVersion":2,"customerId":"party-existing","status":"open","version":1},"ticket":{"id":"ticket-kreq1","status":"new","version":1},"event":{"actorId":"user1","status":"open","version":1,"issue":"Compressor fault","site":"Plant 2","technicianId":"tech1","scheduledAt":null}}"#;
const REQUEST_SCHEDULED_OK: &str =
    r#"{"data":{"id":"service-order-kreq2","ticketId":"ticket-kreq2","version":1,"status":"scheduled"},"context":{}}"#;
const REQUEST_SCHEDULED_READ_OK: &str = r#"{"context":{"companyId":"co1"},"receipt":{"id":"service-order-kreq2","ticketId":"ticket-kreq2","version":1,"status":"scheduled"},"order":{"id":"service-order-kreq2","ticketId":"ticket-kreq2","agreementId":"agr-active","agreementVersion":2,"customerId":"party-existing","status":"scheduled","version":1},"ticket":{"id":"ticket-kreq2","status":"new","version":1},"event":{"actorId":"user1","status":"scheduled","version":1,"issue":"Compressor fault","site":"Plant 2","technicianId":"tech1","scheduledAt":1700003600000}}"#;

fn request_call(
    port: &HttpServicePort<SeqB>,
    key: &str,
) -> Result<RequestReceipt, ServiceError> {
    run(port.create_request(
        "agr-active",
        2,
        "Compressor fault visit",
        "Compressor fault",
        "Plant 2",
        "tech1",
        None,
        key,
    ))
}

#[test]
fn http_create_request_posts_verifies_and_reads_back() {
    let seq = SeqB::new(&[(200, REQUEST_CREATE_OK), (200, REQUEST_CREATE_READ_OK)]);
    let port = seq_http(seq.clone());
    let receipt = request_call(&port, "kreq1").expect("request receipt");
    assert_eq!(receipt.id, "service-order-kreq1");
    assert_eq!(receipt.ticket_id, "ticket-kreq1");
    assert_eq!(receipt.status, "open");
    assert_eq!(receipt.version, 1);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""entity":"request""#));
    assert!(calls[0].0.contains(r#""agreementId":"agr-active""#));
    assert!(calls[0].0.contains(r#""agreementVersion":2"#));
    assert!(calls[0].0.contains(r#""title":"Compressor fault visit""#));
    assert!(calls[0].0.contains(r#""issue":"Compressor fault""#));
    assert!(calls[0].0.contains(r#""site":"Plant 2""#));
    assert!(calls[0].0.contains(r#""technicianId":"tech1""#));
    assert!(!calls[0].0.contains("scheduledAt"));
    assert!(calls[0].1.ends_with("/field-service"));
    assert!(calls[0]
        .2
        .iter()
        .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "kreq1"));
    assert_eq!(calls[1].0, "GET");
    assert!(calls[1].1.ends_with("/field-service/requests/kreq1"));
}

#[test]
fn http_create_request_scheduled_posts_and_reads_back() {
    let seq = SeqB::new(&[
        (200, REQUEST_SCHEDULED_OK),
        (200, REQUEST_SCHEDULED_READ_OK),
    ]);
    let port = seq_http(seq.clone());
    let receipt = run(port.create_request(
        "agr-active",
        2,
        "Compressor fault visit",
        "Compressor fault",
        "Plant 2",
        "tech1",
        Some(1_700_003_600_000),
        "kreq2",
    ))
    .expect("scheduled request receipt");
    assert_eq!(receipt.status, "scheduled");
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.contains(r#""scheduledAt":1700003600000"#));
    assert!(calls[1].1.ends_with("/field-service/requests/kreq2"));
}

#[test]
fn http_create_request_validation_skips_network() {
    let seq = SeqB::new(&[]);
    let port = seq_http(seq.clone());
    for (agreement, version, title, issue, site, technician, scheduled, key) in [
        ("agr-active", 2, "Compressor fault visit", "Compressor fault", "Plant 2", "tech1", None, ""),
        ("", 2, "Compressor fault visit", "Compressor fault", "Plant 2", "tech1", None, "kreq1"),
        ("agr-active", 0, "Compressor fault visit", "Compressor fault", "Plant 2", "tech1", None, "kreq1"),
        ("agr-active", 2, "Sh", "Compressor fault", "Plant 2", "tech1", None, "kreq1"),
        ("agr-active", 2, "Compressor fault visit", "no", "Plant 2", "tech1", None, "kreq1"),
        ("agr-active", 2, "Compressor fault visit", "Compressor fault", "x", "tech1", None, "kreq1"),
        ("agr-active", 2, "Compressor fault visit", "Compressor fault", "Plant 2", "", None, "kreq1"),
        ("agr-active", 2, "Compressor fault visit", "Compressor fault", "Plant 2", "tech1", Some(0), "kreq1"),
    ] {
        let err = run(port.create_request(
            agreement, version, title, issue, site, technician, scheduled, key,
        ))
        .expect_err("invalid request must fail locally");
        assert!(matches!(err, ServiceError::Invalid(_)), "{err:?}");
    }
    assert!(seq.calls().is_empty());
}

#[test]
fn http_create_request_forbidden_and_conflict_stop_after_post() {
    let seq = SeqB::new(&[W_FORBIDDEN]);
    let port = seq_http(seq.clone());
    assert_eq!(
        request_call(&port, "kreq-forbid").expect_err("denied request must fail"),
        ServiceError::Forbidden
    );
    assert_eq!(seq.calls().len(), 1);
    let conflict = (409, r#"{"error":{"code":"CONFLICT","message":"The record changed"}}"#);
    let seq = SeqB::new(&[conflict]);
    let port = seq_http(seq.clone());
    let err = request_call(&port, "kreq-conflict").expect_err("stale agreement must fail");
    assert!(matches!(err, ServiceError::Conflict(..)));
    assert_eq!(seq.calls().len(), 1);
}

#[test]
fn http_create_request_replay_same_key_same_receipt() {
    let seq = SeqB::new(&[
        (200, REQUEST_CREATE_OK),
        (200, REQUEST_CREATE_READ_OK),
        (200, REQUEST_CREATE_OK),
        (200, REQUEST_CREATE_READ_OK),
    ]);
    let port = seq_http(seq.clone());
    let first = request_call(&port, "kreq1").expect("first request receipt");
    let second = request_call(&port, "kreq1").expect("replayed request receipt");
    assert_eq!(first, second);
    assert_eq!(seq.calls().len(), 4);
    for call in seq.calls().iter().filter(|call| call.0.starts_with("POST ")) {
        assert!(call
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "kreq1"));
    }
}

#[test]
fn http_create_request_result_unknown_on_mismatch() {
    let wrong_post = r#"{"data":{"id":"service-order-kreq1","ticketId":"ticket-other","version":1,"status":"open"},"context":{}}"#;
    let seq = SeqB::new(&[(200, wrong_post)]);
    let port = seq_http(seq.clone());
    let err = request_call(&port, "kreq1").expect_err("mismatched ticket must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 1);
    let wrong_event = REQUEST_CREATE_READ_OK.replace("Compressor fault", "Wrong fault");
    let seq = SeqB::new(&[(200, REQUEST_CREATE_OK), (200, wrong_event.as_str())]);
    let port = seq_http(seq.clone());
    let err = request_call(&port, "kreq1").expect_err("mismatched readback must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
    assert_eq!(seq.calls().len(), 2);
    let wrong_company = REQUEST_CREATE_READ_OK.replace("co1", "co2");
    let seq = SeqB::new(&[(200, REQUEST_CREATE_OK), (200, wrong_company.as_str())]);
    let port = seq_http(seq.clone());
    assert!(matches!(
        request_call(&port, "kreq1").expect_err("foreign readback must fail"),
        ServiceError::Unavailable(_)
    ));
    let missing = SeqB::new(&[
        (200, REQUEST_CREATE_OK),
        (404, r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#),
    ]);
    let port = seq_http(missing);
    assert!(matches!(
        request_call(&port, "kreq1").expect_err("missing readback must fail"),
        ServiceError::Unavailable(_)
    ));
}

#[test]
fn request_draft_gates_on_can_request_and_text() {
    let workspace = agreement_workspace_sample();
    let active = workspace
        .agreements
        .iter()
        .find(|row| row.id == "agr-active")
        .expect("active agreement");
    let draft = workspace
        .agreements
        .iter()
        .find(|row| row.id == "agr-draft")
        .expect("draft agreement");
    assert!(request_open(active));
    assert!(!request_open(draft));
    assert!(request_draft_ok(
        &workspace,
        "agr-active",
        "tech1",
        "Compressor fault visit",
        "Compressor fault",
        "Plant 2",
        ""
    ));
    assert!(request_draft_ok(
        &workspace,
        "agr-active",
        "tech1",
        "Compressor fault visit",
        "Compressor fault",
        "Plant 2",
        "2026-01-02T03:04"
    ));
    assert!(!request_draft_ok(
        &workspace,
        "agr-draft",
        "tech1",
        "Compressor fault visit",
        "Compressor fault",
        "Plant 2",
        ""
    ));
    assert!(!request_draft_ok(
        &workspace,
        "agr-active",
        "",
        "Compressor fault visit",
        "Compressor fault",
        "Plant 2",
        ""
    ));
    assert!(!request_draft_ok(
        &workspace,
        "agr-active",
        "tech1",
        "Sh",
        "Compressor fault",
        "Plant 2",
        ""
    ));
    assert!(!request_draft_ok(
        &workspace,
        "agr-active",
        "tech1",
        "Compressor fault visit",
        "Compressor fault",
        "Plant 2",
        "2026-13-02T03:04"
    ));
    assert_eq!(request_scheduled_of(""), Some(None));
    assert!(request_scheduled_of("2026-01-02T03:04")
        .is_some_and(|value| value.is_some_and(|ms| ms > 0)));
    assert_eq!(request_scheduled_of("not-a-time"), None);
}

#[test]
fn scope_key_restores_same_window_only() {
    let port = arc_port(Mock::sample());
    let foreign = arc_port(Mock::sample());
    let home = scope_key("acme", &port);
    assert_eq!(scope_key("acme", &port.clone()), home);
    assert_ne!(scope_key("northstar", &port), home);
    assert_ne!(scope_key("acme", &foreign), home);
}

#[test]
fn card_source_href_rejects_backslash_bare_and_trims_padding() {
    let base = Mock::sample().cards[0].clone();
    let mut backslash = base.clone();
    backslash.source_href = "/field-service/job\\1".to_owned();
    assert_eq!(card_source_href(&backslash), None);
    let mut bare = base.clone();
    bare.source_href = "/field-service".to_owned();
    assert_eq!(card_source_href(&bare), None);
    let mut padded = base;
    padded.source_href = "  /field-service/job1  ".to_owned();
    assert_eq!(card_source_href(&padded), Some("/field-service/job1"));
}

#[test]
fn collab_wire_href_identity_gates_card_source_link() {
    let encoded = COLLAB_BODY.replace(
        "\"source_id\":\"job1\",\"source_title\":\"Compressor fault\",\"source_href\":\"/field-service/job1\"",
        "\"source_id\":\"job/1\",\"source_title\":\"Compressor fault\",\"source_href\":\"/field-service/job%2F1\"",
    );
    let page = run(http(Rec::new(200, &encoded)).list_collaboration()).expect("page");
    assert_eq!(page.cards[0].source_id, "job/1");
    assert_eq!(
        card_source_href(&page.cards[0]),
        Some("/field-service/job%2F1")
    );
    let foreign = COLLAB_BODY.replace(
        "\"source_href\":\"/field-service/job1\"",
        "\"source_href\":\"/field-service/job2\"",
    );
    let err = run(http(Rec::new(200, &foreign)).list_collaboration())
        .expect_err("foreign href must fail closed");
    assert!(matches!(err, ServiceError::Unavailable(_)));
}

#[test]
fn http_collab_foreign_company_rows_fail_closed() {
    let page = run(http(Rec::new(200, COLLAB_BODY)).list_collaboration()).expect("own-workspace page");
    assert_eq!(page.cards.len(), 1);
    assert_eq!(
        card_actions(&page.cards[0], page.can_write, page.can_review),
        vec![CardAct::Complete]
    );
    let stale = COLLAB_BODY.replace("\"company_id\":\"co1\"", "\"company_id\":\"co2\"");
    let err = run(http(Rec::new(200, &stale)).list_collaboration())
        .expect_err("foreign-workspace rows must fail closed");
    assert_eq!(
        err,
        ServiceError::Unavailable("malformed collaboration workspace".to_owned())
    );
    let unscoped = COLLAB_BODY.replace("\"id\":\"card1\",\"company_id\":\"co1\",", "\"id\":\"card1\",");
    let err = run(http(Rec::new(200, &unscoped)).list_collaboration())
        .expect_err("rows without a company must fail closed");
    assert_eq!(
        err,
        ServiceError::Unavailable("malformed collaboration workspace".to_owned())
    );
}

#[test]
fn record_alias_maps_at_record_to_regular_job() {
    let job = Some(RecordLink::Job {
        id: "job1".to_owned(),
        section: "overview",
    });
    assert_eq!(
        record_link_of("/holdings/acme/services/field-service/job1", "acme"),
        job
    );
    assert_eq!(
        record_link_of("/holdings/acme/@record/services/field-service/job1", "acme"),
        job
    );
    assert_eq!(
        record_link_of(
            "/holdings/acme/services/field-service/job1/overview",
            "acme"
        ),
        job
    );
    assert_eq!(
        record_link_of(
            "/holdings/acme/@record/services/field-service/job1/overview",
            "acme"
        ),
        job
    );
    for href in [
        "/holdings/acme/services/field-service/settings/initial-stock",
        "/holdings/acme/@record/services/field-service/settings/initial-stock",
        "/holdings/acme/services/field-service/settings/initial-stock/count-1",
        "/holdings/acme/@record/services/field-service/settings/initial-stock/count-1",
        "/holdings/acme/services/field-service/settings/parts",
        "/holdings/acme/@record/services/field-service/settings/parts",
    ] {
        assert_eq!(record_link_of(href, "acme"), None, "settings href {href}");
    }
}

#[derive(Clone)]
struct SectionProps {
    port: Arc<dyn ServicePort>,
    slug: String,
    id: String,
    section: String,
}

impl PartialEq for SectionProps {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.port, &other.port)
            && self.slug == other.slug
            && self.id == other.id
            && self.section == other.section
    }
}

fn job_section_root(props: SectionProps) -> dioxus::prelude::Element {
    erpx_service_product_ui::screens::JobRecordSection(
        props.port,
        props.slug,
        props.id,
        props.section,
    )
}

fn section_props(port: Arc<dyn ServicePort>, id: &str, section: &str) -> SectionProps {
    SectionProps {
        port,
        slug: "acme".to_owned(),
        id: id.to_owned(),
        section: section.to_owned(),
    }
}

#[test]
fn record_section_overview_visible_and_unknown_not_found() {
    let (_, all) = rendered(
        job_section_root,
        section_props(arc_port(Mock::sample()), "job1", "overview"),
    );
    has(&all, "Compressor fault");
    has(&all, "Plant 2");
    assert!(!all.contains("Job not found"));
    let (_, all) = rendered(
        job_section_root,
        section_props(arc_port(Mock::sample()), "job1", "parts"),
    );
    has(&all, "Job not found");
    assert!(!all.contains("Compressor fault"));
}

#[test]
fn record_forbidden_falls_back_without_identity() {
    let mut denied = Mock::sample();
    denied.fail = Some(ServiceError::Forbidden);
    let (_, all) = rendered(
        job_section_root,
        section_props(arc_port(denied), "job1", "overview"),
    );
    has(&all, "No permission");
    has(&all, "don't have permission");
    assert!(!all.contains("Compressor fault"));
    let mut denied = Mock::sample();
    denied.fail = Some(ServiceError::Forbidden);
    let (_, all) = rendered(initial_record_root, record_props(arc_port(denied), "count-1"));
    has(&all, "No permission");
    has(&all, "don't have permission");
    assert!(!all.contains("CNT-1"));
}

#[test]
fn record_navigation_shows_only_current_identity() {
    let (_, all) = rendered(
        job_record_root,
        record_props(arc_port(Mock::sample()), "job2"),
    );
    has(&all, "Depot");
    has(&all, "tech2");
    assert!(!all.contains("Compressor fault"));
    let (_, all) = rendered(
        job_section_root,
        section_props(arc_port(Mock::sample()), "gone", "overview"),
    );
    has(&all, "Job not found");
    assert!(!all.contains("Compressor fault"));
    assert!(!all.contains("Depot"));
    let (_, all) = rendered(
        initial_record_root,
        record_props(arc_port(Mock::sample()), "gone"),
    );
    has(&all, "View only");
    assert!(!all.contains("CNT-1"));
}

#[test]
fn settings_parts_at_record_alias_is_regular_setup_not_job() {
    let regular = record_link_of("/holdings/acme/services/field-service/settings/parts", "acme");
    let at_record =
        record_link_of("/holdings/acme/@record/services/field-service/settings/parts", "acme");
    assert_eq!(regular, None);
    assert_eq!(at_record, regular);
    assert_eq!(
        record_link_of(
            "/holdings/acme/@record/services/field-service/settings/parts?tab=x",
            "acme"
        ),
        None
    );
    assert_eq!(
        record_link_of("/holdings/acme/@record/services/field-service/settings/parts", "other"),
        None
    );
    let mut mock = Mock::sample();
    mock.parts_setup.charts[0].name = "Second Chart".to_owned();
    let (_, all) = rendered(parts_root, list_props(arc_port(mock)));
    has(&all, "Service parts accounts");
    has(&all, "Second Chart");
    has(&all, "Save parts mapping");
    assert!(!all.contains("Main Chart"));
    assert!(!all.contains("Job not found"));
}

#[test]
fn settings_parts_forbidden_and_navigation_show_no_stale_setup() {
    let (_, all) = rendered(parts_root, list_props(arc_port(Mock::sample())));
    has(&all, "Main Chart");
    let (_, all) = rendered(parts_root, list_props(arc_port(empty_mock())));
    has(&all, "Service parts accounts");
    has(&all, "View only");
    assert!(!all.contains("Main Chart"));
    assert!(!all.contains("Save parts mapping"));
    let mut denied = Mock::sample();
    denied.fail = Some(ServiceError::Forbidden);
    let (_, all) = rendered(parts_root, list_props(arc_port(denied)));
    has(&all, "No permission");
    has(&all, "don't have permission");
    assert!(!all.contains("Main Chart"));
    assert!(!all.contains("Save parts mapping"));
    assert!(!all.contains("Second Chart"));
}
