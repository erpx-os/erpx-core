#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_people_payroll_server::public::native_r3_people_access::{
    AccessPorts, AccessTarget, router,
};
use erpx_platform_composition::people_access_data::PeopleAccessData;
use erpx_platform_runtime_server::public::http_support::{Router, serve};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn app(p: &review::Prepared) -> Router {
    router(vec![(
        AccessTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
        },
        Arc::new(AccessPorts {
            data: Arc::new(PeopleAccessData::bind(
                p.system.holdings[0].clone(),
                p.system.control.clone(),
            )),
        }),
    )])
    .unwrap()
}

async fn seed(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('branch','branch','branch','Bangkok branch','company','company',NULL,'active',1),\
         ('other-branch','branch','other-branch','Other branch','company','company',NULL,'active',1),\
         ('foreign','company','foreign','Foreign',NULL,'foreign',NULL,'active',1),\
         ('foreign-branch','branch','foreign-branch','Foreign branch','foreign','foreign',NULL,'active',1);\
         INSERT INTO hr_pay_groups(id,company_id,name,country_code,currency,frequency,timezone,created_by,created_at,updated_at) VALUES \
         ('group','company','Monthly','TH','THB','monthly','Asia/Bangkok','user',0,0),\
         ('foreign-group','foreign','Foreign monthly','US','USD','monthly','UTC','user',0,0);\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,preferred_name,email,country_code,status,version,created_by,created_at,updated_at,merged_into_id) VALUES \
         ('person-actor','fixture-a','company','Ada Synthetic','Ada','ada@example.test','TH','active',1,'user',0,0,NULL),\
         ('person-target','fixture-b','company','Target Person','Target','target@example.test','TH','active',1,'user',0,0,NULL),\
         ('person-two',NULL,'company','Second Person','Second',NULL,'TH','active',1,'user',0,0,NULL),\
         ('foreign-person',NULL,'foreign','Foreign Person','Foreign',NULL,'US','active',1,'user',0,0,NULL);\
         INSERT INTO hr_engagements(id,person_id,company_id,branch_id,worker_type,employment_type,status,start_date,job_title,currency,pay_group_id,created_by,created_at,updated_at) VALUES \
         ('engagement-actor','person-actor','company','branch','employee','salaried','active','2026-01-01','Engineer','THB','group','user',0,0),\
         ('engagement-target','person-target','company','branch','employee','salaried','active','2026-01-01','Engineer','THB','group','user',0,0),\
         ('engagement-two','person-two','company','other-branch','employee','salaried','active','2026-01-01','Engineer','THB','group','user',0,0),\
         ('foreign-engagement','foreign-person','foreign','foreign-branch','employee','salaried','active','2026-01-01','Foreign','USD','foreign-group','user',0,0);\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
         ('*','it_admin','IT administrator',true,99,'active'),\
         ('*','holding_owner','Holding owner',true,1,'active'),\
         ('*','employee','Employee',true,1,'active') \
         ON CONFLICT(company_id,id) DO UPDATE SET published_revision=excluded.published_revision,status='active';\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
         ('*','it_admin',99,'[\"iam.read\",\"iam.manage\"]','[\"iam.read\",\"iam.manage\"]','[\"holding\",\"branch\",\"department\"]','system',0),\
         ('*','holding_owner',1,'[\"iam.read\",\"iam.manage\"]','[\"iam.read\",\"iam.manage\"]','[\"holding\"]','system',0),\
         ('*','employee',1,'[\"iam.self\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0) \
         ON CONFLICT(company_id,role_id,revision) DO NOTHING;\
         INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
         ('company','fixture-a','local:fixture-a',NULL,'active','local',2),\
         ('company','fixture-b','local:fixture-b',NULL,'active','local',1),\
         ('company','owner','local:owner',NULL,'active','local',1),\
         ('company','branchmgr','local:branchmgr',NULL,'active','local',1),\
         ('company','revokeduser','local:revokeduser',NULL,'active','local',1),\
         ('foreign','foreign','local:foreign',NULL,'active','local',1);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
         ('assignment-target','fixture-b','employee','[]','company',NULL,0,2000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
         ('assignment-branch','fixture-b','employee','[]','company','branch',0,2000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL),\
         ('assignment-foreign','foreign','it_admin','[]','foreign',NULL,0,2000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL)",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") VALUES \
         ('owner','Owner User','owner@example.test',1,100,100),\
         ('branchmgr','Branch Manager','branchmgr@example.test',1,100,100),\
         ('revokeduser','Revoked User','revokeduser@example.test',1,100,100),\
         ('foreign','Foreign User','foreign@example.test',1,100,100)",
    )
    .execute(p.system.control.raw())
    .await
    .unwrap();
}

fn req(path: &str, company: &str, user: &str, assignment: &str, permissions: &str) -> String {
    format!(
        "GET {path} HTTP/1.1\r\nhost: acme.example.test\r\nx-erpx-context-company: {company}\r\nx-erpx-context-user: {user}\r\nx-erpx-context-assignment: {assignment}\r\nx-erpx-context-permissions: {permissions}\r\nconnection: close\r\n\r\n"
    )
}

async fn call(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let text = String::from_utf8_lossy(&bytes).to_string();
    let status: u16 = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .unwrap();
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
    (
        status,
        serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
    )
}

async fn get(
    addr: std::net::SocketAddr,
    path: &str,
    company: &str,
    user: &str,
    assignment: &str,
    permissions: &str,
) -> (u16, serde_json::Value) {
    call(addr, req(path, company, user, assignment, permissions)).await
}

fn ids(page: &serde_json::Value) -> Vec<String> {
    page["data"]["items"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row["id"].as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn it_live_round_trip_entries_detail_denied_and_foreign() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed(&p).await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let pool = p.system.holdings[0].clone();
        let server = tokio::spawn(async move {
            let _ = serve(listener, app(&p)).await;
        });
        let base = "/api/v1/holdings/acme/people/access";
        let (status, page) = get(
            addr,
            &format!("{base}/entries"),
            "company",
            "fixture-a",
            "finance-fixture-a",
            "iam.read",
        )
        .await;
        assert_eq!(status, 200, "{page}");
        let seen = ids(&page);
        for id in [
            "person:person-actor",
            "person:person-target",
            "person:person-two",
        ] {
            assert!(seen.iter().any(|v| v == id), "missing {id} in {seen:?}");
        }
        assert!(!seen.iter().any(|v| v.contains("foreign")), "{seen:?}");
        assert_eq!(page["data"]["total"].as_i64().unwrap(), seen.len() as i64);
        assert_eq!(page["data"]["nextCursor"], serde_json::Value::Null);
        let target = page["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "person:person-target")
            .unwrap();
        assert_eq!(target["kind"], "person");
        assert_eq!(target["label"], "Target Person");
        assert_eq!(target["email"], "target@example.test");
        assert_eq!(target["userId"], "fixture-b");
        assert_eq!(target["personId"], "person-target");
        assert_eq!(target["status"], "active");

        let (status, detail) = get(
            addr,
            &format!("{base}/objects/person:person-target"),
            "company",
            "fixture-a",
            "finance-fixture-a",
            "iam.read",
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["entry"]["id"], "person:person-target");
        assert_eq!(detail["data"]["entry"]["label"], "Target Person");
        assert_eq!(detail["data"]["entry"]["userId"], "fixture-b");
        let assignments = detail["data"]["assignments"].as_array().unwrap();
        assert!(assignments.len() >= 2, "{detail}");
        let picked = assignments
            .iter()
            .find(|row| row["id"] == "assignment-target")
            .unwrap();
        assert_eq!(picked["user_id"], "fixture-b");
        assert_eq!(picked["role"], "employee");
        assert_eq!(picked["scope_kind"], "holding");
        assert_eq!(picked["version"], 1);
        assert_eq!(picked["active"], true);
        assert!(
            assignments
                .iter()
                .any(|row| row["id"] == "assignment-branch"),
            "{detail}"
        );
        assert!(detail["data"]["linked"].as_array().unwrap().is_empty());

        let (status, searched) = get(
            addr,
            &format!("{base}/entries?q=target"),
            "company",
            "fixture-a",
            "finance-fixture-a",
            "iam.read",
        )
        .await;
        assert_eq!(status, 200, "{searched}");
        assert_eq!(ids(&searched), ["person:person-target"]);

        sqlx::query(
            "UPDATE hr_people SET legal_name='Target Person Renamed' WHERE id='person-target'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let (status, renamed) = get(
            addr,
            &format!("{base}/objects/person:person-target"),
            "company",
            "fixture-a",
            "finance-fixture-a",
            "iam.read",
        )
        .await;
        assert_eq!(status, 200, "{renamed}");
        assert_eq!(renamed["data"]["entry"]["label"], "Target Person Renamed");
        assert_eq!(
            renamed["data"]["assignments"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            assignments
                .iter()
                .map(|row| row["id"].as_str().unwrap())
                .collect::<Vec<_>>()
        );

        let (status, denied) = get(
            addr,
            &format!("{base}/entries"),
            "company",
            "fixture-a",
            "finance-fixture-a",
            "people.read",
        )
        .await;
        assert_eq!(status, 403, "{denied}");
        assert_eq!(denied["error"]["code"], "PERMISSION_REQUIRED");

        let (status, denied) = get(
            addr,
            &format!("{base}/objects/person:person-target"),
            "company",
            "fixture-a",
            "finance-fixture-a",
            "people.read",
        )
        .await;
        assert_eq!(status, 403, "{denied}");
        assert_eq!(denied["error"]["code"], "PERMISSION_REQUIRED");

        let (status, missing) = get(
            addr,
            &format!("{base}/objects/person:missing"),
            "company",
            "fixture-a",
            "finance-fixture-a",
            "iam.read",
        )
        .await;
        assert_eq!(status, 404, "{missing}");
        assert_eq!(missing["error"]["code"], "ACCESS_OBJECT_NOT_FOUND");

        let (status, foreign) = get(
            addr,
            &format!("{base}/entries"),
            "foreign",
            "foreign",
            "assignment-foreign",
            "iam.read",
        )
        .await;
        assert_eq!(status, 200, "{foreign}");
        assert_eq!(ids(&foreign), ["person:foreign-person"]);

        let (status, crossed) = get(
            addr,
            &format!("{base}/objects/person:person-target"),
            "foreign",
            "foreign",
            "assignment-foreign",
            "iam.read",
        )
        .await;
        assert_eq!(status, 404, "{crossed}");
        assert_eq!(crossed["error"]["code"], "ACCESS_OBJECT_NOT_FOUND");

        let (status, reverse) = get(
            addr,
            &format!("{base}/objects/person:foreign-person"),
            "company",
            "fixture-a",
            "finance-fixture-a",
            "iam.read",
        )
        .await;
        assert_eq!(status, 404, "{reverse}");
        assert_eq!(reverse["error"]["code"], "ACCESS_OBJECT_NOT_FOUND");

        let (status, searched) = get(
            addr,
            &format!("{base}/entries?q=foreign"),
            "company",
            "fixture-a",
            "finance-fixture-a",
            "iam.read",
        )
        .await;
        assert_eq!(status, 200, "{searched}");
        assert!(ids(&searched).is_empty(), "{searched}");
        assert_eq!(searched["data"]["total"].as_i64().unwrap(), 0);

        let (status, compared) = get(
            addr,
            &format!("{base}/compare?assignment=assignment-foreign"),
            "company",
            "fixture-a",
            "finance-fixture-a",
            "iam.read",
        )
        .await;
        assert_eq!(status, 404, "{compared}");
        assert_eq!(compared["error"]["code"], "ACCESS_OBJECT_NOT_FOUND");

        let (status, foreign_detail) = get(
            addr,
            &format!("{base}/objects/person:foreign-person"),
            "foreign",
            "foreign",
            "assignment-foreign",
            "iam.read",
        )
        .await;
        assert_eq!(status, 200, "{foreign_detail}");
        assert_eq!(foreign_detail["data"]["entry"]["label"], "Foreign Person");

        let (status, reread) = get(
            addr,
            &format!("{base}/objects/person:person-target"),
            "company",
            "fixture-a",
            "finance-fixture-a",
            "iam.read",
        )
        .await;
        assert_eq!(status, 200, "{reread}");
        assert_eq!(reread["data"]["entry"]["label"], "Target Person Renamed");
        assert_eq!(
            reread["data"]["assignments"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            assignments
                .iter()
                .map(|row| row["id"].as_str().unwrap())
                .collect::<Vec<_>>()
        );

        let (status, wrong) = get(
            addr,
            "/api/v1/holdings/other/people/access/entries",
            "company",
            "fixture-a",
            "finance-fixture-a",
            "iam.read",
        )
        .await;
        assert_eq!(status, 404, "{wrong}");

        server.abort();
    })
    .await;
}
