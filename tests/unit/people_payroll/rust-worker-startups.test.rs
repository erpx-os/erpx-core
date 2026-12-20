use erpx_people_payroll_server::public::native_r3_learning_worker_startup as learn;
use erpx_people_payroll_server::public::native_r3_project_worker_startup as proj;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

fn hex_key() -> String {
    "0123456789abcdef".repeat(4)
}

fn profile() -> Value {
    json!({
        "legalName": "Ada Lovelace",
        "email": "ada@example.com",
        "countryCode": "TH",
        "branchId": "br-1",
        "jobTitle": "Engineer",
        "workerType": "employee",
        "employmentType": "salaried",
        "startDate": "2026-01-05",
        "currency": "THB"
    })
}

fn create_body() -> Value {
    json!({
        "mode": "create",
        "accountId": "acct-1",
        "expectedVersion": 0,
        "contextKey": hex_key(),
        "input": profile()
    })
}

fn link_body() -> Value {
    json!({
        "mode": "link",
        "accountId": "acct-1",
        "personId": "person-1",
        "expectedVersion": 2,
        "expectedEngagementVersion": 3,
        "contextKey": hex_key(),
        "reason": "Link the prepared worker"
    })
}

fn placement_body(token: bool) -> Value {
    let mut body = json!({
        "positionId": "pos-1",
        "managerPersonId": null,
        "effectiveAt": 1798761600000_i64,
        "timezone": "Asia/Bangkok",
        "reason": "Start the placement",
        "expectedVersion": 0,
        "contextKey": hex_key()
    });
    if token {
        body["token"] = json!(hex_key());
    }
    body
}

struct FakeProject {
    seen: Arc<Mutex<Vec<String>>>,
}

impl proj::WorkerStartupEnginePort for FakeProject {
    fn workspace<'a>(
        &'a self,
        actor: &'a proj::WorkerStartupActor,
        selection: &'a proj::WorkerStartupSelection,
    ) -> proj::WorkerStartupFuture<'a, Value> {
        let seen = self.seen.clone();
        let company = actor.company_id.clone();
        let account = selection.account_id.clone();
        let person = selection.person_id.clone();
        Box::pin(async move {
            seen.lock().unwrap().push("workspace".to_owned());
            Ok(json!({
                "companyId": company,
                "accountId": account,
                "personId": person
            }))
        })
    }

    fn accounts<'a>(
        &'a self,
        actor: &'a proj::WorkerStartupActor,
        query: &'a str,
    ) -> proj::WorkerStartupFuture<'a, Value> {
        let seen = self.seen.clone();
        let company = actor.company_id.clone();
        let query = query.to_owned();
        Box::pin(async move {
            seen.lock().unwrap().push("accounts".to_owned());
            Ok(json!({"companyId": company, "accounts": [], "query": query}))
        })
    }

    fn prepare<'a>(
        &'a self,
        _actor: &'a proj::WorkerStartupActor,
        body: &'a Value,
        key: &'a str,
    ) -> proj::WorkerStartupFuture<'a, Value> {
        let seen = self.seen.clone();
        let mode = body
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("-")
            .to_owned();
        let key = key.to_owned();
        Box::pin(async move {
            seen.lock().unwrap().push(format!("prepare:{mode}:{key}"));
            Ok(json!({"id": format!("person-{key}"), "version": 1}))
        })
    }

    fn preview<'a>(
        &'a self,
        _actor: &'a proj::WorkerStartupActor,
        person_id: &'a str,
        _body: &'a Value,
    ) -> proj::WorkerStartupFuture<'a, Value> {
        let seen = self.seen.clone();
        let person = person_id.to_owned();
        Box::pin(async move {
            seen.lock().unwrap().push(format!("preview:{person}"));
            Ok(json!({"token": hex_key(), "ready": true, "blockers": []}))
        })
    }

    fn submit<'a>(
        &'a self,
        _actor: &'a proj::WorkerStartupActor,
        person_id: &'a str,
        _body: &'a Value,
        key: &'a str,
    ) -> proj::WorkerStartupFuture<'a, Value> {
        let seen = self.seen.clone();
        let person = person_id.to_owned();
        let key = key.to_owned();
        Box::pin(async move {
            seen.lock().unwrap().push(format!("submit:{person}:{key}"));
            Ok(json!({"id": format!("lifecycle-{key}"), "version": 1, "status": "scheduled"}))
        })
    }

    fn cancel<'a>(
        &'a self,
        _actor: &'a proj::WorkerStartupActor,
        person_id: &'a str,
        case_id: &'a str,
        _body: &'a Value,
        key: &'a str,
    ) -> proj::WorkerStartupFuture<'a, Value> {
        let seen = self.seen.clone();
        let person = person_id.to_owned();
        let case = case_id.to_owned();
        let key = key.to_owned();
        Box::pin(async move {
            seen.lock()
                .unwrap()
                .push(format!("cancel:{person}:{case}:{key}"));
            Ok(json!({"id": case, "status": "cancelled"}))
        })
    }
}

struct FakeProjectWrites;

impl proj::WorkerStartupStorePort for FakeProjectWrites {
    fn execute<'a>(
        &'a self,
        _statement: &'a str,
        _binds: &'a [Value],
    ) -> proj::WorkerStartupFuture<'a, u64> {
        Box::pin(async move { Ok(1) })
    }
}

struct HeaderProjectAuthority;

impl proj::WorkerStartupAuthority for HeaderProjectAuthority {
    fn authorize<'a>(
        &'a self,
        request: &'a proj::WorkerStartupAuthorityRequest,
    ) -> proj::WorkerStartupFuture<'a, proj::WorkerStartupActor> {
        let headers = request.headers.clone();
        Box::pin(async move {
            use erpx_platform_runtime_server::public::http_support::HeaderName;
            let one = |name: &'static str| {
                let mut values = headers.get_all(HeaderName::from_static(name)).iter();
                let first = values.next();
                if values.next().is_some() {
                    return Err(BusinessError::invalid("VALIDATION_FAILED", "Duplicate header."));
                }
                match first {
                    Some(value) => value
                        .to_str()
                        .map_err(|_| BusinessError::invalid("VALIDATION_FAILED", "Invalid header.")),
                    None => Err(BusinessError::invalid(
                        "VALIDATION_FAILED",
                        "Missing context header.",
                    )),
                }
            };
            let required = |name: &'static str| {
                one(name).and_then(|value| {
                    if proj::valid_id(value) {
                        Ok(value.to_owned())
                    } else {
                        Err(BusinessError::invalid(
                            "VALIDATION_FAILED",
                            "Missing context header.",
                        ))
                    }
                })
            };
            let permissions: Vec<String> = one("x-erpx-context-permissions")
                .map(|raw| {
                    raw.split(',')
                        .map(|p| p.trim().to_owned())
                        .filter(|p| !p.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            Ok(proj::WorkerStartupActor {
                company_id: required("x-erpx-context-company")?,
                user_id: required("x-erpx-context-user")?,
                assignment_id: required("x-erpx-context-assignment")?,
                iam: json!({"permissions": permissions.clone()}),
                permissions,
                role: String::new(),
                branch_id: None,
                department_id: None,
                authority: None,
                assignment_scope_kind: String::new(),
                assignment_scope_node_id: None,
            })
        })
    }
}

struct FakeLearn {
    seen: Arc<Mutex<Vec<String>>>,
}

impl learn::LearningWorkerStartupEnginePort for FakeLearn {
    fn workspace<'a>(
        &'a self,
        actor: &'a learn::LearningWorkerStartupActor,
        selection: &'a learn::LearningWorkerStartupSelection,
    ) -> learn::LearningWorkerStartupFuture<'a, Value> {
        let seen = self.seen.clone();
        let company = actor.company_id.clone();
        let account = selection.account_id.clone();
        Box::pin(async move {
            seen.lock().unwrap().push("workspace".to_owned());
            Ok(json!({"companyId": company, "accountId": account}))
        })
    }

    fn accounts<'a>(
        &'a self,
        actor: &'a learn::LearningWorkerStartupActor,
        query: &'a str,
    ) -> learn::LearningWorkerStartupFuture<'a, Value> {
        let seen = self.seen.clone();
        let company = actor.company_id.clone();
        let query = query.to_owned();
        Box::pin(async move {
            seen.lock().unwrap().push("accounts".to_owned());
            Ok(json!({"companyId": company, "accounts": [], "query": query}))
        })
    }

    fn prepare<'a>(
        &'a self,
        _actor: &'a learn::LearningWorkerStartupActor,
        _body: &'a Value,
        key: &'a str,
    ) -> learn::LearningWorkerStartupFuture<'a, Value> {
        let seen = self.seen.clone();
        let key = key.to_owned();
        Box::pin(async move {
            seen.lock().unwrap().push(format!("prepare:{key}"));
            Ok(json!({"id": format!("person-{key}"), "version": 1}))
        })
    }

    fn preview<'a>(
        &'a self,
        _actor: &'a learn::LearningWorkerStartupActor,
        person_id: &'a str,
        _body: &'a Value,
    ) -> learn::LearningWorkerStartupFuture<'a, Value> {
        let seen = self.seen.clone();
        let person = person_id.to_owned();
        Box::pin(async move {
            seen.lock().unwrap().push(format!("preview:{person}"));
            Ok(json!({"token": hex_key(), "ready": true, "blockers": []}))
        })
    }

    fn submit<'a>(
        &'a self,
        _actor: &'a learn::LearningWorkerStartupActor,
        person_id: &'a str,
        _body: &'a Value,
        key: &'a str,
    ) -> learn::LearningWorkerStartupFuture<'a, Value> {
        let seen = self.seen.clone();
        let person = person_id.to_owned();
        let key = key.to_owned();
        Box::pin(async move {
            seen.lock().unwrap().push(format!("submit:{person}:{key}"));
            Ok(json!({"id": format!("lifecycle-{key}"), "version": 1, "status": "scheduled"}))
        })
    }

    fn cancel<'a>(
        &'a self,
        _actor: &'a learn::LearningWorkerStartupActor,
        _person_id: &'a str,
        case_id: &'a str,
        _body: &'a Value,
        _key: &'a str,
    ) -> learn::LearningWorkerStartupFuture<'a, Value> {
        let seen = self.seen.clone();
        let case = case_id.to_owned();
        Box::pin(async move {
            seen.lock().unwrap().push(format!("cancel:{case}"));
            Ok(json!({"id": case, "status": "cancelled"}))
        })
    }
}

struct FakeLearnWrites;

impl learn::LearningWorkerStartupStorePort for FakeLearnWrites {
    fn execute<'a>(
        &'a self,
        _statement: &'a str,
        _binds: &'a [Value],
    ) -> learn::LearningWorkerStartupFuture<'a, u64> {
        Box::pin(async move { Ok(1) })
    }
}

struct HeaderLearnAuthority;

impl learn::LearningWorkerStartupAuthority for HeaderLearnAuthority {
    fn authorize<'a>(
        &'a self,
        request: &'a learn::LearningWorkerStartupAuthorityRequest,
    ) -> learn::LearningWorkerStartupFuture<'a, learn::LearningWorkerStartupActor> {
        let headers = request.headers.clone();
        Box::pin(async move {
            use erpx_platform_runtime_server::public::http_support::HeaderName;
            let one = |name: &'static str| {
                let mut values = headers
                    .get_all(HeaderName::from_static(name))
                    .iter();
                let first = values.next();
                if values.next().is_some() {
                    return Err(BusinessError::invalid("VALIDATION_FAILED", "Duplicate header."));
                }
                match first {
                    Some(value) => value
                        .to_str()
                        .map_err(|_| BusinessError::invalid("VALIDATION_FAILED", "Invalid header.")),
                    None => Err(BusinessError::invalid(
                        "VALIDATION_FAILED",
                        "Missing context header.",
                    )),
                }
            };
            let required = |name: &'static str| {
                one(name).and_then(|value| {
                    if learn::valid_id(value) {
                        Ok(value.to_owned())
                    } else {
                        Err(BusinessError::invalid(
                            "VALIDATION_FAILED",
                            "Missing context header.",
                        ))
                    }
                })
            };
            let permissions: Vec<String> = one("x-erpx-context-permissions")
                .map(|raw| {
                    raw.split(',')
                        .map(|p| p.trim().to_owned())
                        .filter(|p| !p.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            Ok(learn::LearningWorkerStartupActor {
                company_id: required("x-erpx-context-company")?,
                user_id: required("x-erpx-context-user")?,
                assignment_id: required("x-erpx-context-assignment")?,
                iam: json!({"permissions": permissions.clone()}),
                permissions,
                role: String::new(),
                branch_id: None,
                department_id: None,
                authority: None,
                assignment_scope_kind: String::new(),
                assignment_scope_node_id: None,
            })
        })
    }
}

fn project_ports(seen: Arc<Mutex<Vec<String>>>) -> Arc<proj::WorkerStartupPorts> {
    Arc::new(proj::WorkerStartupPorts {
        engine: Arc::new(FakeProject { seen }),
        writes: Arc::new(FakeProjectWrites),
    })
}

fn learn_ports(seen: Arc<Mutex<Vec<String>>>) -> Arc<learn::LearningWorkerStartupPorts> {
    Arc::new(learn::LearningWorkerStartupPorts {
        engine: Arc::new(FakeLearn { seen }),
        writes: Arc::new(FakeLearnWrites),
    })
}

fn project_target() -> proj::WorkerStartupTarget {
    proj::WorkerStartupTarget {
        host: "acme.test".to_owned(),
        holding_slug: "acme".to_owned(),
        origin: "https://acme.test".to_owned(),
    }
}

fn learn_target() -> learn::LearningWorkerStartupTarget {
    learn::LearningWorkerStartupTarget {
        host: "acme.test".to_owned(),
        holding_slug: "acme".to_owned(),
        origin: "https://acme.test".to_owned(),
    }
}

#[test]
fn ids_keys_slugs_and_origins_enforce_their_bounds_on_both_twins() {
    for (id_ok, slug_ok) in [
        (proj::valid_id("person-1"), learn::valid_id("person-1")),
        (proj::valid_id("a:b_c.d-9"), learn::valid_id("a:b_c.d-9")),
        (proj::valid_id(""), learn::valid_id("")),
        (proj::valid_id("bad id"), learn::valid_id("bad id")),
        (proj::valid_id("bad/id"), learn::valid_id("bad/id")),
        (proj::valid_id("bad'id"), learn::valid_id("bad'id")),
        (proj::valid_id("café"), learn::valid_id("café")),
    ] {
        assert_eq!(id_ok, slug_ok);
    }
    assert!(proj::valid_id("person-1"));
    assert!(learn::valid_id("person-1"));
    assert!(!proj::valid_id(""));
    assert!(!proj::valid_id("bad id"));
    assert!(!proj::valid_id("bad/id"));
    assert!(proj::valid_id(&"x".repeat(proj::MAX_ID)));
    assert!(!proj::valid_id(&"x".repeat(proj::MAX_ID + 1)));
    assert!(learn::valid_id(&"x".repeat(learn::MAX_ID)));
    assert!(!learn::valid_id(&"x".repeat(learn::MAX_ID + 1)));
    assert!(proj::valid_context_key(&hex_key()));
    assert!(!proj::valid_context_key(&hex_key()[..63]));
    assert!(!proj::valid_context_key(&format!("{}a", hex_key())));
    assert!(!proj::valid_context_key(&"A".repeat(64)));
    assert!(!proj::valid_context_key(&"g".repeat(64)));
    assert!(!learn::valid_context_key(&"Z".repeat(64)));
    assert!(proj::valid_slug("acme-co_1"));
    assert!(learn::valid_slug("acme-co_1"));
    assert!(!proj::valid_slug("Acme"));
    assert!(!proj::valid_slug(""));
    assert!(!proj::valid_slug("acme.test"));
    assert!(!proj::valid_slug(&"a".repeat(129)));
    assert!(proj::valid_slug(&"a".repeat(128)));
    assert!(proj::valid_origin("https://acme.test"));
    assert!(!proj::valid_origin("http://acme.test"));
    assert!(!proj::valid_origin("https://acme.test/"));
    assert!(!proj::valid_origin("https://acme.test/app"));
    assert!(!proj::valid_origin("https://user@acme.test"));
    assert!(!proj::valid_origin("https://"));
    assert!(!learn::valid_origin("https://acme.test/extra"));
    assert!(learn::valid_origin("https://acme.test"));
}

#[test]
fn profile_gates_accept_a_minimal_profile_and_reject_each_bad_field() {
    assert!(proj::valid_profile(&profile()));
    assert!(learn::valid_profile(&profile()));
    let mut p = profile();
    p["departmentId"] = json!(null);
    p["managerPersonId"] = json!(null);
    p["preferredName"] = json!("");
    p["workEmail"] = json!("");
    p["reason"] = json!("Hire Ada");
    assert!(proj::valid_profile(&p));
    assert!(learn::valid_profile(&p));
    let cases: Vec<Value> = vec![
        json!({"legalName": " A "}),
        json!({"email": "ada.example.com"}),
        json!({"email": "ada@@example.com"}),
        json!({"email": "ada@example"}),
        json!({"email": "ada@.example.com"}),
        json!({"email": "ada@example.com."}),
        json!({"email": "ada lovelace@example.com"}),
        json!({"countryCode": "th"}),
        json!({"countryCode": "THA"}),
        json!({"countryCode": "T1"}),
        json!({"branchId": "bad id"}),
        json!({"jobTitle": " x "}),
        json!({"workerType": "contractor"}),
        json!({"employmentType": "full-time"}),
        json!({"startDate": "2026-13-01"}),
        json!({"startDate": "2026-01-00"}),
        json!({"startDate": "2026-01-32"}),
        json!({"startDate": "2026/01/05"}),
        json!({"currency": "thb"}),
        json!({"currency": "XXX"}),
        json!({"departmentId": 7}),
        json!({"managerPersonId": "bad id"}),
        json!({"workEmail": "not-an-email"}),
        json!({"acceptRecommendedPay": true}),
        json!({"acceptRecommendedLeave": true}),
        json!({"acceptRecommendedPay": "false"}),
        json!({"linkedMemberUserId": "acct-1"}),
        json!({"reason": " ab "}),
        json!({"reason": 5}),
        json!({"surprise": true}),
    ];
    for patch in cases {
        let mut p = profile();
        for (key, value) in patch.as_object().unwrap() {
            p[key] = value.clone();
        }
        assert!(!proj::valid_profile(&p), "{patch}");
        assert!(!learn::valid_profile(&p), "{patch}");
    }
    for key in ["legalName", "email", "branchId", "jobTitle", "startDate"] {
        let mut p = profile();
        p.as_object_mut().unwrap().remove(key);
        assert!(!proj::valid_profile(&p), "missing {key}");
    }
    assert!(!proj::valid_profile(&json!([])));
    assert!(!learn::valid_profile(&json!("x")));
}

#[test]
fn prepare_union_rejects_wrong_mode_versions_keys_and_reasons() {
    assert!(proj::valid_prepare(&create_body()));
    assert!(learn::valid_prepare(&create_body()));
    assert!(proj::valid_prepare(&link_body()));
    assert!(learn::valid_prepare(&link_body()));
    let mut bad_creates: Vec<Value> = Vec::new();
    let mut b = create_body();
    b["mode"] = json!("replace");
    bad_creates.push(b);
    let mut b = create_body();
    b.as_object_mut().unwrap().remove("mode");
    bad_creates.push(b);
    let mut b = create_body();
    b["expectedVersion"] = json!(1);
    bad_creates.push(b);
    let mut b = create_body();
    b["expectedVersion"] = json!(-1);
    bad_creates.push(b);
    let mut b = create_body();
    b["expectedVersion"] = json!(0.5);
    bad_creates.push(b);
    let mut b = create_body();
    b["accountId"] = json!("bad id");
    bad_creates.push(b);
    let mut b = create_body();
    b["contextKey"] = json!("ABCDEF");
    bad_creates.push(b);
    let mut b = create_body();
    b["input"] = json!({"legalName": "Ada"});
    bad_creates.push(b);
    let mut b = create_body();
    b["personId"] = json!("person-1");
    bad_creates.push(b);
    let mut b = create_body();
    b.as_object_mut().unwrap().remove("input");
    bad_creates.push(b);
    for bad in bad_creates {
        assert!(!proj::valid_prepare(&bad), "{bad}");
        assert!(!learn::valid_prepare(&bad), "{bad}");
    }
    let mut b = link_body();
    b["reason"] = json!("  abc  ");
    assert!(proj::valid_prepare(&b));
    let mut bad_links: Vec<Value> = Vec::new();
    let mut b = link_body();
    b["expectedVersion"] = json!(0);
    bad_links.push(b);
    let mut b = link_body();
    b["expectedEngagementVersion"] = json!(0);
    bad_links.push(b);
    let mut b = link_body();
    b["expectedEngagementVersion"] = json!(-2);
    bad_links.push(b);
    let mut b = link_body();
    b["reason"] = json!("  ab  ");
    bad_links.push(b);
    let mut b = link_body();
    b["personId"] = json!("");
    bad_links.push(b);
    let mut b = link_body();
    b.as_object_mut().unwrap().remove("personId");
    bad_links.push(b);
    let mut b = link_body();
    b["input"] = json!(profile());
    bad_links.push(b);
    for bad in bad_links {
        assert!(!proj::valid_prepare(&bad), "{bad}");
        assert!(!learn::valid_prepare(&bad), "{bad}");
    }
    assert!(!proj::valid_prepare(&json!([])));
    assert!(!learn::valid_prepare(&json!(null)));
}

#[test]
fn placement_and_cancel_gates_pin_token_version_and_shape() {
    assert!(proj::valid_placement(&placement_body(false), false));
    assert!(learn::valid_placement(&placement_body(false), false));
    assert!(proj::valid_placement(&placement_body(true), true));
    assert!(learn::valid_placement(&placement_body(true), true));
    let mut b = placement_body(false);
    b.as_object_mut().unwrap().remove("managerPersonId");
    assert!(proj::valid_placement(&b, false));
    let mut b = placement_body(false);
    b["timezone"] = json!("t".repeat(80));
    assert!(proj::valid_placement(&b, false));
    let mut bad_previews: Vec<Value> = Vec::new();
    let mut b = placement_body(false);
    b["token"] = json!(hex_key());
    bad_previews.push(b);
    let mut b = placement_body(false);
    b["effectiveAt"] = json!(0);
    bad_previews.push(b);
    let mut b = placement_body(false);
    b["effectiveAt"] = json!(-5);
    bad_previews.push(b);
    let mut b = placement_body(false);
    b["effectiveAt"] = json!("1798761600000");
    bad_previews.push(b);
    let mut b = placement_body(false);
    b["expectedVersion"] = json!(1);
    bad_previews.push(b);
    let mut b = placement_body(false);
    b["positionId"] = json!(null);
    bad_previews.push(b);
    let mut b = placement_body(false);
    b["managerPersonId"] = json!(9);
    bad_previews.push(b);
    let mut b = placement_body(false);
    b["reason"] = json!("no");
    bad_previews.push(b);
    let mut b = placement_body(false);
    b["timezone"] = json!("");
    bad_previews.push(b);
    let mut b = placement_body(false);
    b["timezone"] = json!("t".repeat(81));
    bad_previews.push(b);
    let mut b = placement_body(false);
    b["timezone"] = json!(7);
    bad_previews.push(b);
    let mut b = placement_body(false);
    b["contextKey"] = json!("short");
    bad_previews.push(b);
    let mut b = placement_body(false);
    b["extra"] = json!(true);
    bad_previews.push(b);
    for bad in &bad_previews {
        assert!(!proj::valid_placement(bad, false), "{bad}");
        assert!(!learn::valid_placement(bad, false), "{bad}");
    }
    for bad in bad_previews.iter().skip(1) {
        assert!(!learn::valid_placement(bad, true), "{bad}");
    }
    assert!(!proj::valid_placement(&placement_body(false), true));
    let mut b = placement_body(true);
    b["token"] = json!("A".repeat(64));
    assert!(!proj::valid_placement(&b, true));
    assert!(proj::valid_cancel(&json!({"expectedVersion": 1})));
    assert!(learn::valid_cancel(&json!({"expectedVersion": 9})));
    for bad in [
        json!({"expectedVersion": 0}),
        json!({"expectedVersion": -1}),
        json!({"expectedVersion": 1.5}),
        json!({"expectedVersion": "1"}),
        json!({"expectedVersion": 1, "extra": 2}),
        json!({}),
        json!([]),
        json!(null),
    ] {
        assert!(!proj::valid_cancel(&bad), "{bad}");
        assert!(!learn::valid_cancel(&bad), "{bad}");
    }
}

#[test]
fn error_constructors_keep_their_kinds_and_twin_codes_distinct() {
    assert_eq!(
        proj::invalid("X_CODE", "bad").kind,
        FailureKind::InvalidInput
    );
    assert_eq!(proj::invalid("X_CODE", "bad").code, "X_CODE");
    assert_eq!(proj::not_found().kind, FailureKind::NotFound);
    assert_eq!(learn::not_found().kind, FailureKind::NotFound);
    assert_eq!(proj::origin_forbidden().kind, FailureKind::Forbidden);
    assert_eq!(learn::origin_forbidden().kind, FailureKind::Forbidden);
    assert_eq!(proj::unavailable().kind, FailureKind::Unavailable);
    assert_eq!(learn::unavailable().kind, FailureKind::Unavailable);
    assert_eq!(
        proj::configuration_invalid().kind,
        FailureKind::InvalidInput
    );
    assert_eq!(
        learn::configuration_invalid().kind,
        FailureKind::InvalidInput
    );
    assert_eq!(proj::source_changed().kind, FailureKind::Conflict);
    assert_eq!(proj::context_changed().kind, FailureKind::Conflict);
    assert_eq!(learn::source_changed().kind, FailureKind::Conflict);
    assert_ne!(proj::unavailable().code, learn::unavailable().code);
    assert_ne!(
        proj::configuration_invalid().code,
        learn::configuration_invalid().code
    );
    assert_ne!(proj::source_changed().code, learn::source_changed().code);
    assert_ne!(proj::context_changed().code, learn::context_changed().code);
    assert_ne!(proj::source_changed().code, proj::context_changed().code);
    let custom: BusinessError = proj::conflict("CUSTOM_CONFLICT", "moved");
    assert_eq!(custom.kind, FailureKind::Conflict);
    assert_eq!(custom.code, "CUSTOM_CONFLICT");
    let custom: BusinessError = learn::conflict("CUSTOM_CONFLICT", "moved");
    assert_eq!(custom.code, "CUSTOM_CONFLICT");
}

#[test]
fn consumer_policy_and_purpose_labels_are_fixed_and_distinct() {
    let learn_policy = learn::ws_policy(learn::WsConsumer::Learn);
    let project_policy = learn::ws_policy(learn::WsConsumer::Projects);
    assert_eq!(learn_policy.startup_kind, "learning-worker-startup");
    assert_eq!(project_policy.startup_kind, "project-worker-startup");
    assert_ne!(learn_policy.placement_table, project_policy.placement_table);
    assert_ne!(learn_policy.startup_marker, project_policy.startup_marker);
    assert_ne!(
        learn_policy.placement_marker,
        project_policy.placement_marker
    );
    assert_ne!(learn_policy.error_prefix, project_policy.error_prefix);
    assert_eq!(learn_policy.error_prefix, "LEARNING_WORKER_");
    assert_eq!(project_policy.error_prefix, "PROJECT_WORKER_");
    assert!(learn_policy.capabilities.contains(&"learn.assignments"));
    assert!(project_policy.capabilities.contains(&"projects.wbs"));
    assert!(!project_policy.capabilities.contains(&"learn.assignments"));
    assert_eq!(learn::WsPurpose::History.as_str(), "history");
    assert_eq!(learn::WsPurpose::NewWork.as_str(), "new-work");
    assert_eq!(learn::WsPurpose::SettleExisting.as_str(), "settle-existing");
    assert_ne!(
        learn::WsPurpose::History.as_str(),
        learn::WsPurpose::NewWork.as_str()
    );
    assert_eq!(proj::WorkerStartupSelection::default().account_id, None);
    assert_eq!(proj::WorkerStartupSelection::default().person_id, None);
    assert_eq!(
        learn::LearningWorkerStartupSelection::default().account_id,
        None
    );
}

#[test]
fn router_configuration_rejects_empty_duplicate_and_bad_targets() {
    let seen = || Arc::new(Mutex::new(Vec::new()));
    match proj::router(vec![]) {
        Err(error) => {
            assert_eq!(error.kind, FailureKind::InvalidInput);
            assert_eq!(error.code, proj::configuration_invalid().code);
        }
        Ok(_) => panic!("empty project targets must fail"),
    }
    match learn::router(vec![]) {
        Err(error) => assert_eq!(error.code, learn::configuration_invalid().code),
        Ok(_) => panic!("empty learning targets must fail"),
    }
    assert!(proj::router(vec![(project_target(), project_ports(seen()))]).is_ok());
    assert!(
        proj::router(vec![
            (project_target(), project_ports(seen())),
            (project_target(), project_ports(seen())),
        ])
        .is_err()
    );
    assert!(
        learn::router(vec![
            (learn_target(), learn_ports(seen())),
            (learn_target(), learn_ports(seen())),
        ])
        .is_err()
    );
    let mut bad = project_target();
    bad.holding_slug = "ACME".to_owned();
    assert!(proj::router(vec![(bad, project_ports(seen()))]).is_err());
    let mut bad = project_target();
    bad.origin = "http://acme.test".to_owned();
    assert!(proj::router(vec![(bad, project_ports(seen()))]).is_err());
    let mut bad = learn_target();
    bad.host = String::new();
    assert!(learn::router(vec![(bad, learn_ports(seen()))]).is_err());
    let mut bad = learn_target();
    bad.origin = "https://acme.test/".to_owned();
    assert!(learn::router(vec![(bad, learn_ports(seen()))]).is_err());
    let mut other = learn_target();
    other.holding_slug = "northstar".to_owned();
    assert!(
        learn::router(vec![
            (learn_target(), learn_ports(seen())),
            (other, learn_ports(seen())),
        ])
        .is_ok()
    );
}

async fn call(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let text = String::from_utf8_lossy(&bytes).to_owned();
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .unwrap();
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
    (status, serde_json::from_str(body).unwrap_or(Value::Null))
}

fn ctx_headers() -> String {
    "Host: acme.test\r\nx-erpx-context-company: co-1\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nx-erpx-context-permissions: people.hr\r\n".to_owned()
}

fn get_req(path: &str) -> String {
    format!(
        "GET {path} HTTP/1.1\r\n{}Connection: close\r\n\r\n",
        ctx_headers()
    )
}

fn post_req(path: &str, body: &Value, extra: &str) -> String {
    let raw = body.to_string();
    format!(
        "POST {path} HTTP/1.1\r\n{}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n{raw}",
        ctx_headers(),
        raw.len()
    )
}

#[tokio::test]
async fn project_router_dispatch_guards_origin_key_body_and_literals() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = proj::router_with_authority(vec![(
        project_target(),
        project_ports(seen.clone()),
        Arc::new(HeaderProjectAuthority) as Arc<dyn proj::WorkerStartupAuthority>,
    )])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
    });
    let base = "/api/v1/holdings/acme/people/project-worker-startup";
    let (code, body) = call(addr, get_req(&format!("{base}?accountId=acct-1"))).await;
    assert_eq!(code, 200);
    assert_eq!(body["data"]["companyId"], json!("co-1"));
    assert_eq!(body["data"]["accountId"], json!("acct-1"));
    assert_eq!(body["data"]["personId"], Value::Null);
    let (code, body) = call(addr, get_req(&format!("{base}?accountId=a&accountId=b"))).await;
    assert_eq!(code, 422);
    assert_eq!(body["error"]["code"], json!("VALIDATION_FAILED"));
    let (code, body) = call(addr, get_req(&format!("{base}?unknown=x"))).await;
    assert_eq!(code, 422);
    let no_ctx = format!("GET {base} HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\n\r\n");
    let (code, _) = call(addr, no_ctx).await;
    assert_eq!(code, 422);
    let wrong_host = get_req(base).replace("acme.test", "other.test");
    let (code, body) = call(addr, wrong_host).await;
    assert_eq!(code, 404);
    assert_eq!(body["error"]["code"], json!("NOT_FOUND"));
    let prepared_before = seen.lock().unwrap().len();
    let (code, body) = call(
        addr,
        post_req(&format!("{base}/prepare"), &create_body(), ""),
    )
    .await;
    assert_eq!(code, 422);
    assert_eq!(body["error"]["code"], json!("COMMAND_KEY_REQUIRED"));
    let (code, body) = call(
        addr,
        post_req(
            &format!("{base}/prepare"),
            &create_body(),
            "Origin: https://evil.test\r\nIdempotency-Key: k1\r\n",
        ),
    )
    .await;
    assert_eq!(code, 403);
    assert_eq!(body["error"]["code"], json!("ORIGIN_FORBIDDEN"));
    let mut bad = create_body();
    bad["expectedVersion"] = json!(1);
    let (code, body) = call(
        addr,
        post_req(
            &format!("{base}/prepare"),
            &bad,
            "Idempotency-Key: k1\r\nOrigin: https://acme.test\r\n",
        ),
    )
    .await;
    assert_eq!(code, 422);
    assert_eq!(body["error"]["code"], json!("VALIDATION_FAILED"));
    assert_eq!(seen.lock().unwrap().len(), prepared_before);
    let (code, body) = call(
        addr,
        post_req(
            &format!("{base}/prepare"),
            &create_body(),
            "Idempotency-Key: k1\r\nOrigin: https://acme.test\r\n",
        ),
    )
    .await;
    assert_eq!(code, 201);
    assert_eq!(body["data"]["id"], json!("person-k1"));
    let (code, _) = call(
        addr,
        post_req(
            &format!("{base}/prepare?x=1"),
            &create_body(),
            "Idempotency-Key: k1\r\n",
        ),
    )
    .await;
    assert_eq!(code, 404);
    let (code, body) = call(
        addr,
        post_req(
            &format!("{base}/person-1/placement/preview"),
            &placement_body(false),
            "",
        ),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(body["data"]["ready"], json!(true));
    let (code, _) = call(
        addr,
        post_req(
            &format!("{base}/person-1/placement/submit"),
            &placement_body(true),
            "",
        ),
    )
    .await;
    assert_eq!(code, 422);
    let (code, _) = call(
        addr,
        post_req(
            &format!("{base}/person-1/placement/submit"),
            &placement_body(false),
            "Idempotency-Key: k2\r\n",
        ),
    )
    .await;
    assert_eq!(code, 422);
    let (code, body) = call(
        addr,
        post_req(
            &format!("{base}/person-1/placement/submit"),
            &placement_body(true),
            "Idempotency-Key: k2\r\n",
        ),
    )
    .await;
    assert_eq!(code, 201);
    assert_eq!(body["data"]["id"], json!("lifecycle-k2"));
    let (code, _) = call(
        addr,
        post_req(
            &format!("{base}/accounts/placement/preview"),
            &placement_body(false),
            "",
        ),
    )
    .await;
    assert_eq!(code, 404);
    let (code, _) = call(
        addr,
        post_req(
            &format!("{base}/person-1/placements/lifecycle-k2/cancel"),
            &json!({"expectedVersion": 0}),
            "Idempotency-Key: k3\r\n",
        ),
    )
    .await;
    assert_eq!(code, 422);
    let (code, body) = call(
        addr,
        post_req(
            &format!("{base}/person-1/placements/lifecycle-k2/cancel"),
            &json!({"expectedVersion": 1}),
            "Idempotency-Key: k3\r\n",
        ),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(body["data"]["status"], json!("cancelled"));
    let (code, _) = call(addr, post_req(base, &json!({}), "Idempotency-Key: k0\r\n")).await;
    assert_eq!(code, 404);
    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().any(|v| v == "workspace"));
    assert!(seen.iter().any(|v| v == "prepare:create:k1"));
    assert!(seen.iter().any(|v| v == "preview:person-1"));
    assert!(seen.iter().any(|v| v == "submit:person-1:k2"));
    assert!(seen.iter().any(|v| v == "cancel:person-1:lifecycle-k2:k3"));
    assert_eq!(seen.iter().filter(|v| v.starts_with("prepare:")).count(), 1);
    let _ = server.abort();
}

#[tokio::test]
async fn learning_router_dispatch_keeps_preview_keyless_and_guards_writes() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = learn::router_with_authority(vec![(
        learn_target(),
        learn_ports(seen.clone()),
        Arc::new(HeaderLearnAuthority) as Arc<dyn learn::LearningWorkerStartupAuthority>,
    )])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
    });
    let base = "/api/v1/holdings/acme/people/learning-worker-startup";
    let (code, body) = call(addr, get_req(&format!("{base}?personId=person-1"))).await;
    assert_eq!(code, 200);
    assert_eq!(body["data"]["companyId"], json!("co-1"));
    assert_eq!(body["data"]["accountId"], Value::Null);
    let (code, body) = call(addr, get_req(&format!("{base}/accounts?query=%20Ada%20"))).await;
    assert_eq!(code, 200);
    assert_eq!(body["data"]["query"], json!("Ada"));
    let (code, _) = call(addr, get_req(&format!("{base}/accounts?query=x&query=y"))).await;
    assert_eq!(code, 422);
    let (code, body) = call(addr, post_req(&format!("{base}/prepare"), &link_body(), "")).await;
    assert_eq!(code, 422);
    assert_eq!(body["error"]["code"], json!("COMMAND_KEY_REQUIRED"));
    let (code, body) = call(
        addr,
        post_req(
            &format!("{base}/prepare"),
            &link_body(),
            "Origin: https://evil.test\r\nIdempotency-Key: k9\r\n",
        ),
    )
    .await;
    assert_eq!(code, 403);
    assert_eq!(body["error"]["code"], json!("ORIGIN_FORBIDDEN"));
    let (code, body) = call(
        addr,
        post_req(
            &format!("{base}/prepare"),
            &link_body(),
            "Idempotency-Key: k9\r\nOrigin: https://acme.test\r\n",
        ),
    )
    .await;
    assert_eq!(code, 201);
    assert_eq!(body["data"]["id"], json!("person-k9"));
    let (code, body) = call(
        addr,
        post_req(
            &format!("{base}/person-1/placement/preview"),
            &placement_body(false),
            "",
        ),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(body["data"]["ready"], json!(true));
    let (code, _) = call(
        addr,
        post_req(
            &format!("{base}/prepare/placement/preview"),
            &placement_body(false),
            "",
        ),
    )
    .await;
    assert_eq!(code, 404);
    let (code, _) = call(
        addr,
        post_req(
            &format!("{base}/person-1/placements/lifecycle-k9/cancel"),
            &json!({"expectedVersion": 1, "extra": 2}),
            "Idempotency-Key: k10\r\n",
        ),
    )
    .await;
    assert_eq!(code, 422);
    let (code, body) = call(
        addr,
        post_req(
            &format!("{base}/person-1/placements/lifecycle-k9/cancel"),
            &json!({"expectedVersion": 1}),
            "Idempotency-Key: k10\r\n",
        ),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(body["data"]["status"], json!("cancelled"));
    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().any(|v| v == "workspace"));
    assert!(seen.iter().any(|v| v == "prepare:k9"));
    assert!(seen.iter().any(|v| v == "preview:person-1"));
    assert!(seen.iter().any(|v| v == "cancel:lifecycle-k9"));
    assert_eq!(seen.iter().filter(|v| v.starts_with("prepare:")).count(), 1);
    assert_eq!(seen.iter().filter(|v| v.starts_with("cancel:")).count(), 1);
    let _ = server.abort();
}
