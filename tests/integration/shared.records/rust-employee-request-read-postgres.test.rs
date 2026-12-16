//! Native Records employee-request LIST/DETAIL reads on a disposable Holding
//! database with current Account/IAM authority and real owner facts.
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;

use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_platform_composition::records::RecordsConfiguration;
use erpx_platform_composition::records::records_read::RecordsReadService;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use serde_json::json;
use std::sync::Arc;

#[derive(Clone)]
struct TestClock(Arc<review::account::fixture::MutableClock>);

impl Clock for TestClock {
    fn now(&self) -> erpx_platform_shared_server::public::TimestampMillis {
        self.0.now()
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        other => panic!("expected an owner business failure, got {other:?}"),
    }
}

async fn setup(
    system: review::account::System,
) -> (review::Prepared, RecordsReadService<TestClock>) {
    let p = review::setup_without_finance_references(system).await;
    let pool = &p.system.holdings[0];
    sqlx::query("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_records_writer','Synthetic Records writer',false,1,'active') ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
    sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_records_writer',1,'[\"records.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
    sqlx::query("UPDATE assignments SET role='custom_records_writer',modules_json='[\"support\"]',valid_from=0,valid_until=4102444800000,revoked_at=NULL WHERE user_id IN ('fixture-a','fixture-b') AND company_id='company'").execute(pool.raw()).await.unwrap();
    sqlx::query("INSERT INTO service_teams(id,company_id,name,active,version,configuration_json,created_by,created_at,updated_at) VALUES('team-1','company','IT',1,1,'{}','fixture-a',0,0)").execute(pool.raw()).await.unwrap();
    sqlx::query("INSERT INTO service_team_members(company_id,team_id,user_id,responsibility) VALUES('company','team-1','fixture-a','lead')").execute(pool.raw()).await.unwrap();
    let clock = Arc::new(TestClock(p.system.scenario.clock.clone()));
    let service = RecordsReadService::new(
        p.authorizer.clone(),
        RecordsConfiguration::new(
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
        ),
        clock,
    );
    (p, service)
}

fn seed(
    id: &str,
    state: &str,
    requester: &str,
    team: Option<&str>,
    assignee: Option<&str>,
) -> String {
    "INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,team_id,assignee_user_id,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES('{id}','company','service','it','Native read','Need help','Office','normal','[{\"description\":\"Access\",\"quantity\":\"1\",\"unit\":\"each\",\"estimatedCost\":\"\"}]','','{state}',{team},{assignee},'{requester}','{requester}',1,1,0,0)"
        .replace("{id}", id)
        .replace("{state}", state)
        .replace("{requester}", requester)
        .replace("{team}", team.map(|value| format!("'{value}'")).as_deref().unwrap_or("NULL"))
        .replace("{assignee}", assignee.map(|value| format!("'{value}'")).as_deref().unwrap_or("NULL"))
}

#[tokio::test]
async fn reads_own_draft_and_queued_detail_plus_visible_list() {
    review::account::with_system(|system| async move {
        let (p, service) = setup(system).await;
        let pool = &p.system.holdings[0];
        for sql in [
            seed("request-own-draft", "draft", "fixture-a", None, None),
            seed(
                "request-own-queued",
                "queued",
                "fixture-a",
                Some("team-1"),
                Some("fixture-a"),
            ),
            seed("request-foreign", "draft", "fixture-b", None, None),
        ] {
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .execute(pool.raw())
                .await
                .unwrap();
        }
        let maker = service
            .detail(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                "request-own-draft".to_owned(),
            )
            .await
            .unwrap();
        assert_eq!(maker.context["companyId"], "company");
        let data = maker.data;
        assert_eq!(data["request"]["id"], "request-own-draft");
        assert_eq!(data["request"]["version"], 1);
        assert_eq!(data["request"]["state"], "draft");
        assert_eq!(data["items"].as_array().unwrap().len(), 1);
        assert_eq!(data["relationship"]["own"], true);
        assert_eq!(data["responsibleQueue"], "Requester");
        let actions = data["actions"].as_array().unwrap();
        for action in ["edit", "submit", "cancel"] {
            assert!(
                actions.iter().any(|value| value == action),
                "missing {action}"
            );
        }
        let queued = service
            .detail(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                "request-own-queued".to_owned(),
            )
            .await
            .unwrap();
        let queued = queued.data;
        assert_eq!(queued["request"]["state"], "queued");
        assert_eq!(queued["relationship"]["assigned"], true);
        assert_eq!(queued["relationship"]["team"], true);
        let actions = queued["actions"].as_array().unwrap();
        assert!(actions.iter().any(|value| value == "start"));
        assert!(
            queued["handlers"]
                .as_array()
                .unwrap()
                .iter()
                .any(|handler| handler["user_id"] == "fixture-a")
        );
        let list = service
            .list("acme.example.test", p.maker.clone(), {
                let selection = p.maker_selection.clone();
                move || Ok(selection)
            })
            .await
            .unwrap();
        let ids: Vec<&str> = list
            .data
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        assert!(ids.contains(&"request-own-draft"));
        assert!(ids.contains(&"request-own-queued"));
        assert!(!ids.contains(&"request-foreign"));
        assert_eq!(ids.len(), 2);
    })
    .await;
}

#[tokio::test]
async fn denies_outsider_and_out_of_scope_workspace() {
    review::account::with_system(|system| async move {
        let (p, service) = setup(system).await;
        let pool = &p.system.holdings[0];
        for sql in [
            seed("request-own-draft", "draft", "fixture-a", None, None),
            seed("request-foreign", "draft", "fixture-b", None, None),
        ] {
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .execute(pool.raw())
                .await
                .unwrap();
        }
        let denied = service
            .detail(
                "acme.example.test",
                p.reviewer.clone(),
                {
                    let selection = p.reviewer_selection.clone();
                    move || Ok(selection)
                },
                "request-own-draft".to_owned(),
            )
            .await
            .unwrap_err();
        let denied = business(denied);
        assert_eq!(denied.code, "REQUEST_NOT_FOUND");
        assert_eq!(denied.kind, FailureKind::NotFound);
        let own_denied = service
            .detail(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = HoldingWorkspaceRequest {
                        company_id: CompanyId::new("foreign").unwrap(),
                        ..p.maker_selection.clone()
                    };
                    move || Ok(selection)
                },
                "request-own-draft".to_owned(),
            )
            .await
            .unwrap_err();
        let own_denied = business(own_denied);
        assert_eq!(own_denied.code, "RECORDS_SCOPE_REQUIRED");
        assert_eq!(own_denied.kind, FailureKind::Forbidden);
        let reviewer = service
            .list("acme.example.test", p.reviewer.clone(), {
                let selection = p.reviewer_selection.clone();
                move || Ok(selection)
            })
            .await
            .unwrap();
        let ids: Vec<&str> = reviewer
            .data
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, vec!["request-foreign"]);
        assert!(!json!(ids).to_string().contains("request-own-draft"));
    })
    .await;
}
