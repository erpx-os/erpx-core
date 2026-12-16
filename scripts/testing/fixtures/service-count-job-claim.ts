/** Actual TypeScript outbox claimant against a verified disposable Holding. */
import {createInterface} from 'node:readline';
const lines=createInterface({input:process.stdin,crlfDelay:Infinity})[Symbol.asyncIterator]();
const input=await lines.next();if(input.done)throw Error('RACE_REQUEST_REQUIRED');
const {database}=JSON.parse(input.value) as {database:string};
const token=/^erpx_dev_rust_([a-f0-9]{32})$/.exec(database)?.[1];if(!token)throw Error('OWNED_TEST_DATABASE_REQUIRED');
const admin=process.env.ERPX_TEST_ADMIN_URL;if(!admin)throw Error('TEST_ADMIN_REQUIRED');
const url=new URL(admin);if(!['postgresql:','postgres:'].includes(url.protocol)||url.hostname!=='127.0.0.1'||url.port!=='5432'||url.username!=='erpx_test_admin'||url.pathname!=='/postgres')throw Error('LOCAL_TEST_ADMIN_REQUIRED');url.pathname=`/${database}`;
Bun.plugin({name:'job-claim-test-server-only',setup(build){build.module('server-only',()=>({exports:{},loader:'object'}));}});
const {PostgresDatabase}=await import('@erpx/platform-runtime-server/adapters/runtime/postgres');
const {runtimeJobEffects}=await import('@erpx/workflow-server/public/runtime-job-effects');
// Inventory service-count predicate retired to its native owner
// (modules/inventory/server/src/public/service_count_outbox_quarantine.sql);
// keep this verbatim copy in lockstep with that .sql.
const serviceCountOutboxQuarantine="(\n  (e.aggregate_type='inventory_count' AND e.event_type LIKE 'inventory.count.%'\n   OR e.aggregate_type='flow_assign' AND e.event_type='flow.assign')\n  AND (\n    EXISTS (SELECT 1 FROM inventory_service_initial_physical_sources s WHERE s.count_id=e.aggregate_id)\n    OR EXISTS (SELECT 1 FROM command_receipts r WHERE r.operation='inventory.count.create' AND r.record_id=e.aggregate_id\n      AND (r.result_json IS NULL OR jsonb_typeof(r.result_json::jsonb)<>'object' OR jsonb_exists(r.result_json::jsonb,'_serviceInitialPhysicalStockCount')))\n  )\n  AND NOT (\n    e.aggregate_type='flow_assign'\n    AND (SELECT count(*) FROM flow_events all_events WHERE all_events.command_id=e.command_id)=1\n    AND EXISTS (SELECT 1 FROM flow_events fe JOIN command_receipts fr ON fr.command_id=fe.command_id\n      WHERE fe.command_id=e.command_id AND fe.record_id=e.aggregate_id AND fe.record_version=e.aggregate_version AND e.payload_json::jsonb->>'id'=e.aggregate_id AND e.payload_json::jsonb->'version'=to_jsonb(e.aggregate_version) AND fe.action='assign'\n        AND fe.kind IN ('expense','leave','staff_task','request','transfer','order','invoice','journal','payroll','record')\n        AND fe.company_id=e.payload_json::jsonb->>'companyId' AND fe.actor_user_id=fr.actor_id\n        AND fr.operation='flow.assign' AND fr.record_id=e.aggregate_id\n        AND (CASE WHEN fr.authority_json IS JSON OBJECT THEN fr.authority_json::jsonb ELSE '{}'::jsonb END)->>'companyId'=fe.company_id)\n  )\n)\n";
const owner=new PostgresDatabase({connectionString:url.href,max:1});
try {
 const lease=await owner.prepare("SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease FROM pg_database WHERE datname=?").bind(database).first<{owner:string;lease:string|null}>();
 if(lease?.owner!=='erpx_test_admin'||lease.lease!==`erpx-rust-test:${token}`)throw Error('OWNED_TEST_LEASE_REQUIRED');
 process.stdout.write('READY\n');const go=await lines.next();if(go.done||go.value!=='GO')throw Error('RACE_START_REQUIRED');
 const event=await runtimeJobEffects(owner,serviceCountOutboxQuarantine).claim('typescript-fixture',1_090_000,1_000_000,1_000_000);
 process.stdout.write(JSON.stringify({id:event?.id??null}));
} finally {await owner.pool.end();}
