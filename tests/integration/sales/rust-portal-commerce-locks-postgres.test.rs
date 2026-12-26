//! Owner-local fence only; no purchase, Portal, or global lock authority.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_runtime_server::public::postgres::{
    MigrationTrack, load_migrations, migrate_database,
};
use erpx_sales_server::public::portal_commerce_locks::lock_portal_sales_sources;
use sqlx::Connection;
#[tokio::test]
async fn fence_waits_for_real_writer_before_snapshot() {
    fixture::with_database(4,|pool|async move{
 let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");let files=load_migrations(root,MigrationTrack::HoldingWrite).await.unwrap();migrate_database(&pool,MigrationTrack::HoldingWrite,&files).await.unwrap();
 sqlx::query("INSERT INTO sales_price_lists(id,company_id,name,currency,valid_from,valid_until,status,version,created_by,created_at,updated_at,prepared_by) VALUES('source','company','Original','THB','2026-01-01','2026-12-31','draft',1,'user',0,0,'user')").execute(pool.raw()).await.unwrap();
 let mut c=pool.raw().acquire().await.unwrap();assert!(lock_portal_sales_sources(&mut c).await.is_err());drop(c);
 let mut writer=pool.raw().begin().await.unwrap();let wp:i32=sqlx::query_scalar("SELECT pg_backend_pid()").fetch_one(&mut *writer).await.unwrap();sqlx::query("UPDATE sales_price_lists SET name='Committed' WHERE id='source'").execute(&mut *writer).await.unwrap();
 let other=pool.clone();let (send,recv)=tokio::sync::oneshot::channel();let reader=tokio::spawn(async move{let mut c=other.raw().acquire().await.unwrap();let pid:i32=sqlx::query_scalar("SELECT pg_backend_pid()").fetch_one(&mut *c).await.unwrap();send.send(pid).unwrap();let mut tx=c.begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE").await.unwrap();lock_portal_sales_sources(&mut tx).await.unwrap();let n:i64=sqlx::query_scalar("SELECT count(*) FROM pg_locks WHERE pid=pg_backend_pid() AND granted AND mode='ShareLock' AND relation=ANY(ARRAY['sales_price_lists'::regclass,'sales_price_list_items'::regclass])").fetch_one(&mut *tx).await.unwrap();assert_eq!(n,2);let value:String=sqlx::query_scalar("SELECT name FROM sales_price_lists WHERE id='source'").fetch_one(&mut *tx).await.unwrap();tx.rollback().await.unwrap();value});
 let pid=recv.await.unwrap();let mut blocked=false;for _ in 0..200{blocked=sqlx::query_scalar("SELECT $1=ANY(pg_blocking_pids($2))").bind(wp).bind(pid).fetch_one(pool.raw()).await.unwrap();if blocked{break;}tokio::time::sleep(std::time::Duration::from_millis(10)).await;}assert!(blocked,"owner fence must wait for writer");writer.commit().await.unwrap();assert_eq!(tokio::time::timeout(std::time::Duration::from_secs(5),reader).await.unwrap().unwrap(),"Committed");
}).await;
}
#[tokio::test]
async fn foreign_company_writer_cannot_bypass_fence_or_claim_same_id() {
    fixture::with_database(4,|pool|async move{
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files=load_migrations(root,MigrationTrack::HoldingWrite).await.unwrap();
        migrate_database(&pool,MigrationTrack::HoldingWrite,&files).await.unwrap();
        sqlx::query("INSERT INTO sales_price_lists(id,company_id,name,currency,valid_from,valid_until,status,version,created_by,created_at,updated_at,prepared_by) VALUES('source','company','Original','THB','2026-01-01','2026-12-31','draft',1,'user',0,0,'user'),('foreign','other-company','ForeignOriginal','THB','2026-01-01','2026-12-31','draft',1,'user',0,0,'user')").execute(pool.raw()).await.unwrap();
        let claimed=sqlx::query("INSERT INTO sales_price_lists(id,company_id,name,currency,valid_from,valid_until,status,version,created_by,created_at,updated_at,prepared_by) VALUES('source','other-company','Claimed','THB','2026-01-01','2026-12-31','draft',1,'user',0,0,'user')").execute(pool.raw()).await;
        assert!(claimed.is_err(),"foreign company must not claim existing price list id");
        let row:(String,String,i64)=sqlx::query_as("SELECT company_id,name,version FROM sales_price_lists WHERE id='source'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(row,("company".to_owned(),"Original".to_owned(),1));
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM sales_price_lists").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(count,2);
        let mut writer=pool.raw().begin().await.unwrap();
        let wp:i32=sqlx::query_scalar("SELECT pg_backend_pid()").fetch_one(&mut *writer).await.unwrap();
        sqlx::query("UPDATE sales_price_lists SET name='ForeignCommitted' WHERE id='foreign' AND company_id='other-company'").execute(&mut *writer).await.unwrap();
        let other=pool.clone();
        let (send,recv)=tokio::sync::oneshot::channel();
        let reader=tokio::spawn(async move{
            let mut c=other.raw().acquire().await.unwrap();
            let pid:i32=sqlx::query_scalar("SELECT pg_backend_pid()").fetch_one(&mut *c).await.unwrap();
            send.send(pid).unwrap();
            let mut tx=c.begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE").await.unwrap();
            lock_portal_sales_sources(&mut tx).await.unwrap();
            let ids:Vec<String>=sqlx::query_scalar("SELECT id FROM sales_price_lists WHERE company_id='company' ORDER BY id").fetch_all(&mut *tx).await.unwrap();
            let foreign_name:String=sqlx::query_scalar("SELECT name FROM sales_price_lists WHERE id='foreign' AND company_id='other-company'").fetch_one(&mut *tx).await.unwrap();
            tx.rollback().await.unwrap();
            (ids,foreign_name)
        });
        let pid=recv.await.unwrap();
        let mut blocked=false;
        for _ in 0..200{blocked=sqlx::query_scalar("SELECT $1=ANY(pg_blocking_pids($2))").bind(wp).bind(pid).fetch_one(pool.raw()).await.unwrap();if blocked{break;}tokio::time::sleep(std::time::Duration::from_millis(10)).await;}
        assert!(blocked,"sales fence must wait for foreign-company writer");
        writer.commit().await.unwrap();
        let (ids,foreign_name)=tokio::time::timeout(std::time::Duration::from_secs(5),reader).await.unwrap().unwrap();
        assert_eq!(ids,vec!["source".to_owned()]);
        assert_eq!(foreign_name,"ForeignCommitted");
    }).await;
}
