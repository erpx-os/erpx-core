//! Actual Holding PostgreSQL direct/group conversations with an explicit owner
//! receipt/audit/outbox harness. Membership below is a synthetic composition port.
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_collaboration_server::public::messaging_native::*;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};

const NOW: i64 = 1_700_000_000_000;
type Error = PgTransactionError<BusinessError>;

#[tokio::test]
async fn messaging_people_identity_sources_match_assignment_and_control_facts() {
    use erpx_identity_access_server::public::messaging_people::{active_assignment_users, control_account_names};
    fixture::with_database(2, |pool| async move {
        let mut c = pool.raw().acquire().await.unwrap();
        sqlx::raw_sql("CREATE TEMP TABLE assignments(company_id text,user_id text,revoked_at bigint,valid_from bigint,valid_until bigint); CREATE TEMP TABLE \"user\"(id text,name text,email text); INSERT INTO assignments VALUES ('c','u1',NULL,10,21),('c','u1',NULL,0,30),('c','u2',NULL,10,20),('c','u3',10,0,30),('other','u4',NULL,0,30),('c','missing',NULL,0,30),('c','orphan',NULL,0,30); INSERT INTO \"user\" VALUES ('u1','Zulu','z@example.test'),('missing','Alpha','a@example.test'),('u4','Other','o@example.test');")
            .execute(&mut *c).await.unwrap();
        let company = CompanyId::new("c").unwrap();
        let mut ids = active_assignment_users(&mut c, &company, 10, 20).await.unwrap();
        ids.sort();
        assert_eq!(ids, ["missing", "orphan", "u1"]);
        let names = control_account_names(&mut c, &ids).await.unwrap();
        assert_eq!(names.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["missing", "u1"]);
        assert_eq!(names[0].email, "a@example.test");
        assert!(control_account_names(&mut c, &[]).await.unwrap().is_empty());
    }).await;
}

/// Native-seeded picker SQL (`fetch_active_people`): the retained read returns
/// active Company accounts ordered by resolved name, and a team-filtered read
/// only returns members of a team the viewer can see (team member for a plain
/// team, current Company-node member for an organization-managed team).
#[tokio::test]
async fn messaging_people_picker_reads_active_accounts_and_team_visibility() {
    use erpx_collaboration_server::public::messaging_people::{
        fetch_active_people, project_people,
    };
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut c = pool.raw().acquire().await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
             VALUES ('company-node','company','company','Company',NULL,'company',NULL,'active'); \
             INSERT INTO hr_people(id,user_id,company_id,legal_name,preferred_name,email,country_code,status,created_by,created_at,updated_at,merged_into_id) VALUES \
               ('p-viewer','viewer','company','Viewer Legal','','viewer@example.test','US','active','system',0,0,NULL), \
               ('p-ada','u-ada','company','Zulu Legal','Ada','ada@example.test','US','active','system',0,0,NULL), \
               ('p-bob','u-bob','company','Bob',NULL,NULL,'US','active','system',0,0,NULL), \
               ('p-mem','u-mem','company','Member',NULL,'mem@example.test','US','active','system',0,0,NULL), \
               ('p-out','u-out','company','Outsider',NULL,'out@example.test','US','active','system',0,0,NULL), \
               ('p-inactive','u-inactive','company','Inactive',NULL,'in@example.test','US','inactive','system',0,0,NULL), \
               ('p-merged','u-merged','company','Merged',NULL,'mg@example.test','US','active','system',0,0,'p-ada'), \
               ('p-nouser',NULL,'company','No User',NULL,'nu@example.test','US','active','system',0,0,NULL), \
               ('p-revoked','u-revoked','company','Revoked',NULL,'rv@example.test','US','active','system',0,0,NULL), \
               ('p-expired','u-expired','company','Expired',NULL,'ex@example.test','US','active','system',0,0,NULL), \
               ('p-other','u-other','other','Other',NULL,'ot@example.test','US','active','system',0,0,NULL); \
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,revoked_at) VALUES \
               ('a-viewer','viewer','employee','{}','company',0,9999999999999,NULL), \
               ('a-ada','u-ada','employee','{}','company',0,9999999999999,NULL), \
               ('a-bob','u-bob','employee','{}','company',0,9999999999999,NULL), \
               ('a-mem','u-mem','employee','{}','company',0,9999999999999,NULL), \
               ('a-out','u-out','employee','{}','company',0,9999999999999,NULL), \
               ('a-inactive','u-inactive','employee','{}','company',0,9999999999999,NULL), \
               ('a-merged','u-merged','employee','{}','company',0,9999999999999,NULL), \
               ('a-revoked','u-revoked','employee','{}','company',0,9999999999999,1), \
               ('a-expired','u-expired','employee','{}','company',0,10,NULL), \
               ('a-other','u-other','employee','{}','other',0,9999999999999,NULL); \
             INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,currency,job_title,version,created_by,created_at,updated_at) \
               VALUES ('eng-viewer','p-viewer','company','employee','salaried','active','2000-01-01','USD','Dev',1,'system',0,0); \
             INSERT INTO messaging_teams(id,company_id,name,owner_id,created_at,organization_managed) VALUES \
               ('team-plain','company','Plain Team','viewer',0,false), \
               ('team-managed','company','Managed Team','viewer',0,true); \
             INSERT INTO messaging_team_members(team_id,user_id) VALUES \
               ('team-plain','viewer'),('team-plain','u-mem'),('team-managed','u-mem');",
        )
        .execute(&mut *c)
        .await
        .unwrap();

        let all = fetch_active_people(&mut c, "company", NOW, "viewer", None)
            .await
            .unwrap();
        let ids: Vec<&str> = all.iter().map(|r| r.user_id.as_str()).collect();
        assert_eq!(ids, ["u-ada", "u-bob", "u-mem", "u-out", "viewer"]);
        assert_eq!(all[0].name, "Ada");
        assert_eq!(all[1].name, "Bob");
        assert_eq!(all[1].email, "");
        assert_eq!(all[4].name, "Viewer Legal");

        let filtered = project_people(all, Some("ADA"), None).unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, "u-ada");

        let plain = fetch_active_people(&mut c, "company", NOW, "viewer", Some("team-plain"))
            .await
            .unwrap();
        let plain_ids: Vec<&str> = plain.iter().map(|r| r.user_id.as_str()).collect();
        assert_eq!(plain_ids, ["u-mem", "viewer"]);

        let plain_outsider =
            fetch_active_people(&mut c, "company", NOW, "u-out", Some("team-plain"))
                .await
                .unwrap();
        assert!(plain_outsider.is_empty());

        let managed =
            fetch_active_people(&mut c, "company", NOW, "viewer", Some("team-managed"))
                .await
                .unwrap();
        let managed_ids: Vec<&str> = managed.iter().map(|r| r.user_id.as_str()).collect();
        assert_eq!(managed_ids, ["u-mem"]);

        let managed_outsider =
            fetch_active_people(&mut c, "company", NOW, "u-out", Some("team-managed"))
                .await
                .unwrap();
        assert!(managed_outsider.is_empty());
    })
    .await;
}

#[tokio::test]
async fn staff_task_post_audience_preserves_selected_pms_assignment() {
    use erpx_collaboration_server::public::staff_facts::staff_task_post_audience_assignments;
    use erpx_platform_shared_server::public::{AssignmentId, RecordId, TimestampMillis, UserId};

    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut transaction = pool.raw().begin().await.unwrap();
        sqlx::raw_sql(
            r#"
            INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
            VALUES ('company','company','company','Company',NULL,'company',NULL,'active'),
                   ('east','branch','east','East','company','company',NULL,'active'),
                   ('west','branch','west','West','company','company',NULL,'active'),
                   ('other','company','other','Other Company',NULL,'other',NULL,'active'),
                   ('east-dept','department','east-dept','East Department','east','company','east','active');
            INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,revoked_at,scope_kind,scope_node_id)
            VALUES ('east-branch','viewer','employee','{}','company',0,9999999999999,NULL,'branch','east'),
                   ('east-department','viewer','employee','{}','company',0,9999999999999,NULL,'department','east-dept'),
                   ('west-branch','viewer','employee','{}','company',0,9999999999999,NULL,'branch','west'),
                   ('revoked-holding','viewer','employee','{}','company',0,9999999999999,1,'holding',NULL),
                   ('expired-holding','viewer','employee','{}','company',0,1700000000000,NULL,'holding',NULL),
                   ('other-holding','viewer','employee','{}','other',0,9999999999999,NULL,'holding',NULL);
            INSERT INTO messaging_teams(id,company_id,name,owner_id,created_at)
            VALUES ('team-in','company','Direct Team','author',0), ('team-out','company','Other Team','author',0);
            INSERT INTO messaging_team_members(team_id,user_id) VALUES ('team-in','viewer');
            INSERT INTO staff_projects(id,company_id,title,owner_user_id,created_at,updated_at)
            VALUES ('project-in','company','Project','author',0,0), ('project-out','other','Other Project','viewer',0,0);
            INSERT INTO staff_project_members(project_id,user_id,added_by,created_at)
            VALUES ('project-in','viewer','author',0);
            INSERT INTO social_posts(id,author_id,author_name,company_id,branch_id,department_id,body,state,audience_kind,audience_id,created_at,updated_at)
            VALUES ('company-post','author','Author','company',NULL,NULL,'Company','published','company',NULL,0,0),
                   ('east-post','author','Author','company','east',NULL,'Branch','published','branch',NULL,0,0),
                   ('department-post','author','Author','company','east','east-dept','Department','published','department',NULL,0,0),
                   ('pms-east-post','author','Author','company','east',NULL,'PMS','published','branch',NULL,0,0),
                   ('team-in-post','author','Author','company','east',NULL,'Team','published','team','team-in',0,0),
                   ('team-out-post','author','Author','company','east',NULL,'Other Team','published','team','team-out',0,0),
                   ('project-in-post','author','Author','company','east',NULL,'Project','published','project','project-in',0,0),
                   ('project-out-post','author','Author','company','east',NULL,'Foreign Project','published','project','project-out',0,0),
                   ('archived-post','author','Author','company','east',NULL,'Archived','archived','branch',NULL,0,0);
            INSERT INTO social_post_sources(post_id,ordinal,source_kind,source_id)
            VALUES ('pms-east-post',0,'pms_record','pms-source'), ('company-post',0,'staff_project','project-in');
            "#,
        )
        .execute(&mut *transaction)
        .await
        .unwrap();

        let user = UserId::new("viewer").unwrap();
        let now = TimestampMillis::new(NOW);
        for (company, post, selected, expected) in [
            ("company", "company-post", "west-branch", &["east-branch", "east-department", "west-branch"][..]),
            ("company", "east-post", "west-branch", &["east-branch", "east-department"][..]),
            ("company", "department-post", "east-branch", &["east-department"][..]),
            ("company", "pms-east-post", "east-branch", &["east-branch"][..]),
            ("company", "pms-east-post", "east-department", &["east-department"][..]),
            ("company", "pms-east-post", "west-branch", &[][..]),
            ("company", "pms-east-post", "other-holding", &[][..]),
            ("company", "pms-east-post", "revoked-holding", &[][..]),
            ("company", "team-in-post", "west-branch", &["east-branch", "east-department"][..]),
            ("company", "team-out-post", "east-branch", &[][..]),
            ("company", "project-in-post", "west-branch", &["east-branch", "east-department"][..]),
            ("company", "project-out-post", "east-branch", &[][..]),
            ("company", "archived-post", "east-branch", &[][..]),
            ("other", "east-post", "other-holding", &[][..]),
        ] {
            let company_id = CompanyId::new(company).unwrap();
            let post_id = RecordId::new(post).unwrap();
            let assignment = AssignmentId::new(selected).unwrap();
            assert_eq!(
                staff_task_post_audience_assignments(
                    &mut transaction, &company_id, &user, &assignment, &post_id, now,
                )
                .await
                .unwrap(),
                expected,
                "company {company}, post {post}, selected assignment {selected}"
            );
        }
        transaction.rollback().await.unwrap();
    })
    .await;
}

fn operation(change: &Change) -> &'static str {
    match change {
        Change::CreateRoom { .. } => "messaging.room.create",
        Change::SendMessage { .. } => "messaging.send",
        Change::MarkRead { .. } => "messaging.read",
        Change::ManageRoom { .. } => "messaging.manage",
    }
}
fn record_id(key: &str, change: &Change) -> String {
    match change {
        Change::CreateRoom { .. } => format!("room-{key}"),
        Change::SendMessage { room_id, .. } => room_id.clone(),
        Change::MarkRead { room_id, .. } => room_id.clone(),
        Change::ManageRoom { room_id, .. } => room_id.clone(),
    }
}
fn fingerprint(change: &Change) -> String {
    format!("{change:?}")
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "MESSAGING_SOURCE_CHANGED",
        "Synthetic current source changed.",
    )
    .into()
}
fn decode(raw: &str) -> Result<Receipt, Error> {
    let value: Value = serde_json::from_str(raw).map_err(|_| changed())?;
    let status = match value["status"].as_str() {
        Some("created") => "created",
        Some("sent") => "sent",
        Some("read") => "read",
        _ => return Err(changed()),
    };
    Ok(Receipt {
        id: value["id"].as_str().ok_or_else(changed)?.into(),
        version: value["version"].as_i64().ok_or_else(changed)?,
        status,
        seq: value["seq"].as_i64().ok_or_else(changed)?,
    })
}

async fn membership(c: &mut PgConnection, user: &str, company: &str) -> Result<String, Error> {
    let row = sqlx::query_scalar::<_, String>(
        "SELECT display_name FROM messaging_test_members WHERE company_id=$1 AND user_id=$2",
    )
    .bind(company)
    .bind(user)
    .fetch_optional(&mut *c)
    .await?;
    row.ok_or_else(|| {
        BusinessError::new(
            FailureKind::Forbidden,
            "MEMBERSHIP_REQUIRED",
            "Current company membership is required.",
        )
        .into()
    })
}
fn actor(user: &str, company: &str) -> MessagingActor {
    MessagingActor {
        user_id: user.into(),
        display_name: format!("{user} name"),
        company_id: company.into(),
    }
}

struct Harness<'a> {
    c: &'a mut PgConnection,
    user: String,
    company: String,
    key: CommandKey,
    operation: String,
    record_id: String,
    fingerprint: String,
    retained: Option<CurrentMessagingEffects>,
    tamper: bool,
}
impl Harness<'_> {
    async fn receipt(&mut self) -> Result<Option<Receipt>, Error> {
        let row = sqlx::query(
            "SELECT operation,actor_id,record_id,request_hash,result_json FROM command_receipts WHERE command_id=$1 FOR SHARE",
        )
        .bind(self.key.as_str())
        .fetch_optional(&mut *self.c)
        .await?;
        let Some(row) = row else { return Ok(None) };
        if row.try_get::<String, _>(0)? != self.operation
            || row.try_get::<String, _>(1)? != self.user
            || row.try_get::<String, _>(2)? != self.record_id
            || row.try_get::<String, _>(3)? != self.fingerprint
        {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "IDEMPOTENCY_CONFLICT",
                "This command key belongs to another request.",
            )
            .into());
        }
        decode(&row.try_get::<String, _>(4)?).map(Some)
    }
    async fn write(&mut self, receipt: &Receipt) -> Result<(), Error> {
        sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)",
        )
        .bind(self.key.as_str())
        .bind(&self.operation)
        .bind(&self.user)
        .bind(&self.fingerprint)
        .bind(&self.record_id)
        .bind(serde_json::to_string(receipt).map_err(|_| changed())?)
        .bind(NOW)
        .execute(&mut *self.c)
        .await?;
        sqlx::query(
            "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at) VALUES($1,$2,$3,$4,$5,'messaging_room',$6,$7,'messaging',$8)",
        )
        .bind(format!("audit-{}", self.key.as_str()))
        .bind(self.key.as_str())
        .bind(&self.user)
        .bind(format!("{}-assignment", self.user))
        .bind(&self.operation)
        .bind(&self.record_id)
        .bind(receipt.version)
        .bind(NOW)
        .execute(&mut *self.c)
        .await?;
        sqlx::query(
            "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,'messaging_room',$4,$5,$6,$7)",
        )
        .bind(format!("outbox-{}", self.key.as_str()))
        .bind(self.key.as_str())
        .bind(format!("{}.changed", self.operation))
        .bind(&self.record_id)
        .bind(receipt.version)
        .bind(serde_json::to_string(receipt).map_err(|_| changed())?)
        .bind(NOW)
        .execute(&mut *self.c)
        .await?;
        Ok(())
    }
}
impl MessagingUnit for Harness<'_> {
    type Error = Error;
    async fn authorize(&mut self, _: Access) -> Result<MessagingActor, Error> {
        let display_name = membership(self.c, &self.user, &self.company).await?;
        Ok(MessagingActor {
            user_id: self.user.clone(),
            display_name,
            company_id: self.company.clone(),
        })
    }
    async fn replay(&mut self, _: &Change) -> Result<Option<Receipt>, Error> {
        self.receipt().await
    }
    async fn room(&mut self, id: &str) -> Result<Option<RoomSnapshot>, Error> {
        read_room(self.c, &CompanyId::new(self.company.clone())?, id).await
    }
    async fn is_company_member(&mut self, user_id: &str) -> Result<bool, Error> {
        Ok(sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM messaging_test_members WHERE company_id=$1 AND user_id=$2)",
        )
        .bind(&self.company)
        .bind(user_id)
        .fetch_one(&mut *self.c)
        .await?)
    }
    async fn direct_room_id(&mut self, members: &[String]) -> Result<String, Error> {
        Ok(format!("dm-{}", members.join("-")))
    }
    async fn apply(
        &mut self,
        actor: &MessagingActor,
        key: &CommandKey,
        plan: OwnerPlan,
    ) -> Result<Receipt, Error> {
        let receipt = apply_plan(self.c, actor, key, &plan, NOW).await?;
        self.retained = Some(retain_effects(self.c, &plan, &receipt).await?);
        self.write(&receipt).await?;
        Ok(receipt)
    }
    async fn flush_deferred(&mut self) -> Result<(), Error> {
        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *self.c)
            .await?;
        Ok(())
    }
    async fn require_unit_current(&mut self) -> Result<(), Error> {
        membership(self.c, &self.user, &self.company).await?;
        if let Some(retained) = &self.retained {
            retained.require_current(self.c).await?;
        }
        if self.receipt().await?.is_none() || self.tamper {
            return Err(changed());
        }
        Ok(())
    }
}

async fn run(
    pool: &DatabasePool,
    user: &str,
    company: &str,
    key: &str,
    change: Change,
    tamper: bool,
) -> Result<Receipt, Error> {
    let key = CommandKey::new(key)?;
    let operation = operation(&change).to_owned();
    let record_id = record_id(key.as_str(), &change);
    let fingerprint = fingerprint(&change);
    let user = user.to_owned();
    let company = company.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |c| {
            let key = key.clone();
            let change = change.clone();
            let user = user.clone();
            let company = company.clone();
            let operation = operation.clone();
            let record_id = record_id.clone();
            let fingerprint = fingerprint.clone();
            Box::pin(async move {
                lock_messaging_sources(c).await?;
                let mut harness = Harness {
                    c,
                    user,
                    company,
                    key: key.clone(),
                    operation,
                    record_id,
                    fingerprint,
                    retained: None,
                    tamper,
                };
                execute(&mut harness, &key, change).await
            })
        })
        .await
}

async fn setup(pool: &DatabasePool) {
    let files = load_migrations(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres"),
        MigrationTrack::HoldingWrite,
    )
    .await
    .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE messaging_test_members(company_id text NOT NULL,user_id text NOT NULL,display_name text NOT NULL,PRIMARY KEY(company_id,user_id));
         INSERT INTO messaging_test_members VALUES
           ('company','author','Author'),('company','person-1','Person One'),('company','person-2','Person Two'),
           ('other','other-author','Other Author');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn messaging_attachment_source_tracks_scoped_link_and_related_message() {
    use erpx_collaboration_server::public::messaging_attachment_source::{
        lock_messaging_attachment_owner_sources, read_messaging_attachment_source,
    };
    use erpx_platform_shared_server::public::RecordId;
    use sqlx::Connection;

    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut transaction = connection.begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *transaction)
            .await
            .unwrap();
        lock_messaging_attachment_owner_sources(&mut transaction)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision)
             VALUES ('company','company','company','Company',NULL,'company',NULL,'active',1);
             INSERT INTO messaging_teams(id,company_id,name,owner_id,created_at)
             VALUES ('team','company','Team','author',0);
             INSERT INTO messaging_team_members(team_id,user_id) VALUES ('team','author');
             INSERT INTO messaging_rooms(id,company_id,kind,name,owner_id,team_id,private,version,last_seq,created_at)
             VALUES ('room','company','channel','Channel','author','team',true,5,2,0);
             INSERT INTO messaging_room_members(room_id,user_id) VALUES ('room','author');
             INSERT INTO messaging_messages(id,room_id,seq,sender_id,sender_name,body,created_at)
             VALUES ('selected-message','room',1,'author','Author','Selected',0),
                    ('unrelated-message','room',2,'author','Author','Unrelated',0);
             INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at)
             VALUES ('upload','messaging_room','room','message_attachment','selected.pdf','application/pdf',5,'staging','ready','author',4102444800000,0,0);
             INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at)
             VALUES ('source','upload','messaging_room','room','message_attachment','selected-key',1,'selected.pdf','application/pdf',5,repeat('a',64),'author',0,'company','application/pdf','available',1,1);
             INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at)
             VALUES ('set','company','messaging_room','room','message','selected-file','message_attachment',5,1,'confidential','[]',0,10,'draft','author',0,0);
             INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at)
             VALUES ('link','set','source','draft','author',0,4102444800000);
             INSERT INTO messaging_files(id,room_id,message_id,created_by,original_name,media_type,bytes,object_key,checksum,created_at,attachment_set_id,attachment_link_id,attachment_source_id)
             VALUES ('selected-file','room','selected-message','author','selected.pdf','application/pdf',5,'selected-key',repeat('a',64),0,'set','link','source'),
                    ('unrelated-file','room','unrelated-message','author','unrelated.pdf','application/pdf',5,'unrelated-key',repeat('b',64),0,NULL,NULL,NULL);",
        )
        .execute(&mut *transaction)
        .await
        .unwrap();

        let company = CompanyId::new("company").unwrap();
        let foreign = CompanyId::new("other").unwrap();
        let room = RecordId::new("room").unwrap();
        let link = RecordId::new("link").unwrap();
        let missing = RecordId::new("missing").unwrap();
        let original = read_messaging_attachment_source(&mut transaction, &company, &room, &link)
            .await
            .unwrap()
            .expect("selected source");
        assert!(
            read_messaging_attachment_source(&mut transaction, &foreign, &room, &link)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            read_messaging_attachment_source(&mut transaction, &company, &missing, &link)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            read_messaging_attachment_source(&mut transaction, &company, &room, &missing)
                .await
                .unwrap()
                .is_some_and(|image| image != original),
            "the exact room remains observable without the requested link evidence"
        );

        sqlx::raw_sql(
            "UPDATE messaging_files SET original_name='changed.pdf' WHERE id='unrelated-file';
             UPDATE messaging_messages SET body='Changed elsewhere' WHERE id='unrelated-message';",
        )
        .execute(&mut *transaction)
        .await
        .unwrap();
        assert!(
            read_messaging_attachment_source(&mut transaction, &company, &room, &link)
                .await
                .unwrap()
                .is_some_and(|image| image == original),
            "unrelated file and message do not change selected evidence"
        );

        let mut previous = original;
        for mutation in [
            "UPDATE messaging_messages SET body='Changed evidence' WHERE id='selected-message'",
            "UPDATE messaging_files SET original_name='renamed.pdf' WHERE id='selected-file'",
            "INSERT INTO messaging_room_members(room_id,user_id) VALUES ('room','person-1')",
            "INSERT INTO messaging_team_members(team_id,user_id) VALUES ('team','person-2')",
            "UPDATE messaging_rooms SET version=version+1,last_seq=last_seq+1 WHERE id='room'",
        ] {
            sqlx::query(mutation)
                .execute(&mut *transaction)
                .await
                .unwrap();
            let updated = read_messaging_attachment_source(&mut transaction, &company, &room, &link)
                .await
                .unwrap()
                .expect("updated source");
            assert!(updated != previous, "source did not observe {mutation}");
            previous = updated;
        }
        transaction.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn messaging_attachment_room_policy_requires_active_assignment_and_room_membership() {
    use erpx_collaboration_server::public::messaging_attachment_source::may_read_messaging_attachment_room;
    use erpx_platform_shared_server::public::{RecordId, UserId};
    use sqlx::Connection;

    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut transaction = connection.begin().await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,revoked_at)
             VALUES ('assign-both','both','employee','{}','company',0,9999999999999,NULL),
                    ('assign-room','room-only','employee','{}','company',0,9999999999999,NULL),
                    ('assign-team','team-only','employee','{}','company',0,9999999999999,NULL),
                    ('assign-revoked','revoked','employee','{}','company',0,9999999999999,1),
                    ('assign-foreign','foreign','employee','{}','other',0,9999999999999,NULL);
             INSERT INTO messaging_teams(id,company_id,name,owner_id,created_at)
             VALUES ('team','company','Team','both',0);
             INSERT INTO messaging_rooms(id,company_id,kind,name,owner_id,team_id,private,created_at)
             VALUES ('group','company','group','Group','both',NULL,true,0),
                    ('public-channel','company','channel','Public','both','team',false,0),
                    ('private-channel','company','channel','Private','both','team',true,0);
             INSERT INTO messaging_team_members(team_id,user_id)
             VALUES ('team','both'),('team','team-only'),('team','revoked'),('team','foreign');
             INSERT INTO messaging_room_members(room_id,user_id)
             VALUES ('group','both'),('group','room-only'),('group','revoked'),
                    ('private-channel','both'),('private-channel','room-only'),
                    ('private-channel','revoked'),('private-channel','foreign');",
        )
        .execute(&mut *transaction)
        .await
        .unwrap();

        let company = CompanyId::new("company").unwrap();
        for (room, user, expected) in [
            ("group", "both", true),
            ("group", "room-only", true),
            ("group", "team-only", false),
            ("group", "revoked", false),
            ("public-channel", "team-only", true),
            ("public-channel", "room-only", false),
            ("public-channel", "revoked", false),
            ("private-channel", "both", true),
            ("private-channel", "team-only", false),
            ("private-channel", "room-only", false),
            ("private-channel", "foreign", false),
            ("private-channel", "revoked", false),
            ("missing", "both", false),
        ] {
            let room_id = RecordId::new(room).unwrap();
            let user_id = UserId::new(user).unwrap();
            assert_eq!(
                may_read_messaging_attachment_room(&mut transaction, &company, &room_id, &user_id)
                    .await
                    .unwrap(),
                expected,
                "room {room}, user {user}"
            );
        }
        transaction.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn direct_thread_messages_reads_replay_and_company_isolation() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let room = run(
            &pool,
            "author",
            "company",
            "messaging-room-0001",
            Change::CreateRoom {
                kind: RoomKind::Direct,
                name: "ignored".into(),
                members: vec!["person-1".into()],
            },
            false,
        )
        .await
        .unwrap();
        assert_eq!(room.status, "created");
        assert_eq!(room.id, "dm-author-person-1");
        let send = run(
            &pool,
            "author",
            "company",
            "messaging-message-0001",
            Change::SendMessage {
                room_id: room.id.clone(),
                body: "  hello  ".into(),
            },
            false,
        )
        .await
        .unwrap();
        assert_eq!((send.status, send.seq), ("sent", 1));
        let replay = run(
            &pool,
            "author",
            "company",
            "messaging-message-0001",
            Change::SendMessage {
                room_id: room.id.clone(),
                body: "  hello  ".into(),
            },
            false,
        )
        .await
        .unwrap();
        assert_eq!(replay, send);
        let counts: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM messaging_rooms),(SELECT count(*) FROM messaging_room_members),(SELECT count(*) FROM messaging_messages),(SELECT count(*) FROM command_receipts)",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(counts, (1, 2, 1, 2));

        let mut tx = pool.raw().begin().await.unwrap();
        let history = read_history(
            &mut tx,
            &actor("person-1", "company"),
            &room.id,
            None,
            None,
            30,
        )
        .await
        .unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].body, "hello");
        assert_eq!(history[0].seq, 1);
        tx.rollback().await.unwrap();

        let mut tx = pool.raw().begin().await.unwrap();
        let overview = read_overview(&mut tx, &actor("person-1", "company"))
            .await
            .unwrap();
        assert_eq!(overview.len(), 1);
        assert_eq!(overview[0].unread, 1);
        assert_eq!(overview[0].team_id, None);
        assert_eq!(overview[0].private, false);
        assert_eq!(overview[0].preview.as_deref(), Some("hello"));
        assert_eq!(overview[0].updated_at, overview[0].last_message_at);
        assert!(overview[0].updated_at.is_some());
        tx.rollback().await.unwrap();
        run(
            &pool,
            "person-1",
            "company",
            "messaging-read-0001",
            Change::MarkRead {
                room_id: room.id.clone(),
                seq: 1,
            },
            false,
        )
        .await
        .unwrap();
        let mut tx = pool.raw().begin().await.unwrap();
        let overview = read_overview(&mut tx, &actor("person-1", "company"))
            .await
            .unwrap();
        assert_eq!(overview[0].unread, 0);
        tx.rollback().await.unwrap();
        let own = run(
            &pool,
            "person-1",
            "company",
            "messaging-message-own",
            Change::SendMessage {
                room_id: room.id.clone(),
                body: "my own message".into(),
            },
            false,
        )
        .await
        .unwrap();
        assert_eq!((own.status, own.seq), ("sent", 2));
        let mut tx = pool.raw().begin().await.unwrap();
        let overview = read_overview(&mut tx, &actor("person-1", "company"))
            .await
            .unwrap();
        assert_eq!(overview[0].unread, 0, "own messages never count as unread");
        tx.rollback().await.unwrap();
        let mut tx = pool.raw().begin().await.unwrap();
        assert!(
            read_history(
                &mut tx,
                &actor("other-author", "other"),
                &room.id,
                None,
                None,
                30,
            )
            .await
            .is_err()
        );
        tx.rollback().await.unwrap();
        let denied = run(
            &pool,
            "person-2",
            "company",
            "messaging-message-0002",
            Change::SendMessage {
                room_id: room.id.clone(),
                body: "not a member".into(),
            },
            false,
        )
        .await
        .unwrap_err();
        assert!(matches!(denied, PgTransactionError::Business(e) if e.code == "ROOM_MEMBER_REQUIRED"));
        let messages: i64 = sqlx::query_scalar("SELECT count(*) FROM messaging_messages")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(messages, 2);
    })
    .await;
}

#[tokio::test]
async fn group_thread_order_tamper_rollback_and_participant_authority() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let room = run(
            &pool,
            "author",
            "company",
            "messaging-room-0101",
            Change::CreateRoom {
                kind: RoomKind::Group,
                name: "  Operations  ".into(),
                members: vec!["person-1".into(), "person-2".into()],
            },
            false,
        )
        .await
        .unwrap();
        assert_eq!(room.id, "room-messaging-room-0101");
        for (key, body) in [("messaging-message-0101", "one"), ("messaging-message-0102", "two")] {
            run(
                &pool,
                "author",
                "company",
                key,
                Change::SendMessage {
                    room_id: room.id.clone(),
                    body: body.into(),
                },
                false,
            )
            .await
            .unwrap();
        }
        let mut tx = pool.raw().begin().await.unwrap();
        let history = read_history(
            &mut tx,
            &actor("person-2", "company"),
            &room.id,
            None,
            None,
            30,
        )
        .await
        .unwrap();
        assert_eq!(
            history.iter().map(|row| row.body.as_str()).collect::<Vec<_>>(),
            vec!["one", "two"]
        );
        let after = read_history(
            &mut tx,
            &actor("person-2", "company"),
            &room.id,
            None,
            Some(HistoryCursor { seq: 1 }),
            30,
        )
        .await
        .unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].body, "two");
        assert!(
            read_history(
                &mut tx,
                &actor("other-author", "other"),
                &room.id,
                None,
                None,
                30,
            )
            .await
            .is_err()
        );
        tx.rollback().await.unwrap();

        let refused = run(
            &pool,
            "author",
            "company",
            "messaging-room-0102",
            Change::CreateRoom {
                kind: RoomKind::Group,
                name: "External".into(),
                members: vec!["outsider".into()],
            },
            false,
        )
        .await
        .unwrap_err();
        assert!(matches!(refused, PgTransactionError::Business(e) if e.code == "MESSAGING_MEMBER_REQUIRED"));
        let before: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM messaging_messages),(SELECT count(*) FROM command_receipts)",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        let tampered = run(
            &pool,
            "author",
            "company",
            "messaging-message-0103",
            Change::SendMessage {
                room_id: room.id.clone(),
                body: "tampered".into(),
            },
            true,
        )
        .await;
        assert!(matches!(tampered, Err(PgTransactionError::Business(e)) if e.code == "MESSAGING_SOURCE_CHANGED"));
        let after: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM messaging_messages),(SELECT count(*) FROM command_receipts)",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(before, after);
    })
    .await;
}

#[tokio::test]
async fn overview_includes_organization_channel_for_node_members_only() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut c = pool.raw().acquire().await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES \
             ('company','company','company','Company',NULL,'company',NULL,'active'), \
             ('node-1','company','announcements','Announcements',NULL,'company',NULL,'active'), \
             ('node-2','company','suspended','Suspended',NULL,'company',NULL,'suspended'); \
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES \
             ('person-org','org-user','company','Org User','TH','seed',1,1), \
             ('person-rev','revoked-user','company','Revoked User','TH','seed',1,1); \
             INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES \
             ('eng-org','person-org','company','employee','salaried','active','2020-01-01','Member','THB','seed',1,1), \
             ('eng-rev','person-rev','company','employee','salaried','active','2020-01-01','Member','THB','seed',1,1); \
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','employee','Employee',true,1,'active') \
             ON CONFLICT(company_id,id) DO UPDATE SET published_revision=excluded.published_revision,status='active'; \
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','employee',1,'[\"iam.self\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0) \
             ON CONFLICT(company_id,role_id,revision) DO NOTHING; \
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,revoked_at) VALUES \
             ('assign-org','org-user','employee','{}','company',0,9999999999999,NULL), \
             ('assign-rev','revoked-user','employee','{}','company',0,9999999999999,1); \
             INSERT INTO messaging_teams(id,company_id,name,owner_id,created_at) VALUES ('team-org','company','Org','org-user',1700000000000); \
             INSERT INTO messaging_rooms(id,company_id,kind,name,owner_id,team_id,private,version,last_seq,created_at,organization_node_id) VALUES \
             ('room-org','company','channel','Announcements','org-user','team-org',false,1,0,1700000000000,'node-1'), \
             ('room-suspended','company','channel','Suspended','org-user','team-org',false,1,0,1700000000000,'node-2'); \
             INSERT INTO messaging_room_members(room_id,user_id) VALUES ('room-org','revoked-user'),('room-suspended','org-user'); \
             INSERT INTO messaging_team_members(team_id,user_id) VALUES ('team-org','revoked-user'),('team-org','org-user');",
        )
        .execute(&mut *c)
        .await
        .unwrap();
        let mut tx = pool.raw().begin().await.unwrap();
        let overview = read_overview(&mut tx, &actor("org-user", "company"))
            .await
            .unwrap();
        assert_eq!(overview.len(), 1);
        assert_eq!(overview[0].id, "room-org");
        assert_eq!(overview[0].organization_node_id.as_deref(), Some("node-1"));
        assert_eq!(overview[0].members, ["org-user"]);
        assert_eq!(overview[0].private, false);
        assert_eq!(overview[0].preview, None);
        assert_eq!(overview[0].updated_at, Some(1700000000000));
        // The command snapshot derives the same current node audience, not
        // the stale explicit rows: the node member passes the member gate
        // (send/read) while the revoked-assignment user does not.
        let company = CompanyId::new("company").unwrap();
        let snapshot = read_room(&mut tx, &company, "room-org")
            .await
            .unwrap()
            .expect("org room snapshot");
        assert_eq!(snapshot.members, ["org-user"]);
        require_member(&actor("org-user", "company"), &snapshot).unwrap();
        assert!(require_member(&actor("revoked-user", "company"), &snapshot).is_err());
        let suspended = read_room(&mut tx, &company, "room-suspended")
            .await
            .unwrap()
            .expect("suspended room snapshot");
        assert!(suspended.members.is_empty(), "suspended node has no current audience");
        assert!(require_member(&actor("org-user", "company"), &suspended).is_err());
        tx.rollback().await.unwrap();
        let mut tx = pool.raw().begin().await.unwrap();
        let hidden = read_overview(&mut tx, &actor("person-2", "company"))
            .await
            .unwrap();
        assert!(hidden.is_empty());
        tx.rollback().await.unwrap();
        let mut tx = pool.raw().begin().await.unwrap();
        let revoked = read_overview(&mut tx, &actor("revoked-user", "company"))
            .await
            .unwrap();
        assert!(revoked.is_empty());
        assert!(read_history(&mut tx, &actor("revoked-user", "company"), "room-org", None, None, 50).await.is_err());
        tx.rollback().await.unwrap();
    })
    .await;
}
