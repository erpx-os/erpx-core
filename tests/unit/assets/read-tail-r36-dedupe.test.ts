import {describe,it,expect,vi} from 'vitest';
import {existsSync,readFileSync,readdirSync} from 'node:fs';
import {resolve} from 'node:path';

vi.mock('server-only',()=>({}));

const srcRoot=resolve(__dirname,'../../../modules/assets/server/src');
const src=(p:string)=>readFileSync(resolve(srcRoot,p),'utf8');
const ownerSelectCount=()=>{
 let selects=0;
 const walk=(dir:string)=>{
  for(const entry of readdirSync(dir,{withFileTypes:true})){
   const path=resolve(dir,entry.name);
   if(entry.isDirectory())walk(path);
   else if(entry.name.endsWith('.ts')&&entry.name!=='native-assets-read.ts')selects+=(readFileSync(path,'utf8').match(/SELECT/g)??[]).length;
  }
 };
 walk(srcRoot);
 return selects;
};

// Generated from the pre-retirement TS composition probe; do not hand-edit.
const EXPECTED: Record<string, string> = {
 "full-inbox-denied": "(e.source_type NOT IN ('asset','maintenance_work','maintenance_plan') OR (e.source_type='asset' AND EXISTS(SELECT 1 FROM operational_assets asset_native_asset WHERE asset_native_asset.id=e.source_id AND asset_native_asset.company_id=e.company_id AND FALSE)) OR (e.source_type='maintenance_work' AND EXISTS(SELECT 1 FROM maintenance_work_orders asset_native_maintenance_work WHERE asset_native_maintenance_work.id=e.source_id AND asset_native_maintenance_work.company_id=e.company_id AND FALSE)) OR (e.source_type='maintenance_plan' AND EXISTS(SELECT 1 FROM maintenance_preventive_plans asset_native_maintenance_plan WHERE asset_native_maintenance_plan.id=e.source_id AND asset_native_maintenance_plan.company_id=e.company_id AND FALSE)))",
 "full-inbox-visible": "(e.source_type NOT IN ('asset','maintenance_work','maintenance_plan') OR (e.source_type='asset' AND EXISTS(SELECT 1 FROM operational_assets asset_native_asset WHERE asset_native_asset.id=e.source_id AND asset_native_asset.company_id=e.company_id AND asset_native_asset.company_id=? AND (?::text IS NULL OR asset_native_asset.branch_id=?) AND (?::text IS NULL OR asset_native_asset.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_asset.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_asset.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_asset.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_asset.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_asset.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))))) OR (e.source_type='maintenance_work' AND EXISTS(SELECT 1 FROM maintenance_work_orders asset_native_maintenance_work WHERE asset_native_maintenance_work.id=e.source_id AND asset_native_maintenance_work.company_id=e.company_id AND asset_native_maintenance_work.company_id=? AND (?::text IS NULL OR asset_native_maintenance_work.branch_id=?) AND (?::text IS NULL OR asset_native_maintenance_work.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_maintenance_work.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_maintenance_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_maintenance_work.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_work.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_work.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))))) OR (e.source_type='maintenance_plan' AND EXISTS(SELECT 1 FROM maintenance_preventive_plans asset_native_maintenance_plan WHERE asset_native_maintenance_plan.id=e.source_id AND asset_native_maintenance_plan.company_id=e.company_id AND asset_native_maintenance_plan.company_id=? AND (?::text IS NULL OR asset_native_maintenance_plan.branch_id=?) AND (?::text IS NULL OR asset_native_maintenance_plan.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_maintenance_plan.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_maintenance_plan.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_maintenance_plan.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_plan.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_plan.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets-preventive' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_plan.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_plan.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='assets' AND parent.package_version IN (1))))))))",
 "full-records-denied": "(NOT((module_id='assets' AND EXISTS(SELECT 1 FROM operational_assets actual_asset_source WHERE actual_asset_source.id=workspace_records.id)) OR (module_id='maintenance' AND EXISTS(SELECT 1 FROM maintenance_work_orders actual_asset_source WHERE actual_asset_source.id=workspace_records.id)) OR (module_id='maintenance' AND EXISTS(SELECT 1 FROM maintenance_preventive_plans actual_asset_source WHERE actual_asset_source.id=workspace_records.id))) OR EXISTS(SELECT 1 FROM operational_assets asset_native_asset WHERE asset_native_asset.id=workspace_records.id AND asset_native_asset.company_id=workspace_records.company_id AND FALSE) OR EXISTS(SELECT 1 FROM maintenance_work_orders asset_native_maintenance_work WHERE asset_native_maintenance_work.id=workspace_records.id AND asset_native_maintenance_work.company_id=workspace_records.company_id AND FALSE) OR EXISTS(SELECT 1 FROM maintenance_preventive_plans asset_native_maintenance_plan WHERE asset_native_maintenance_plan.id=workspace_records.id AND asset_native_maintenance_plan.company_id=workspace_records.company_id AND FALSE))",
 "full-records-visible": "(NOT((module_id='assets' AND EXISTS(SELECT 1 FROM operational_assets actual_asset_source WHERE actual_asset_source.id=workspace_records.id)) OR (module_id='maintenance' AND EXISTS(SELECT 1 FROM maintenance_work_orders actual_asset_source WHERE actual_asset_source.id=workspace_records.id)) OR (module_id='maintenance' AND EXISTS(SELECT 1 FROM maintenance_preventive_plans actual_asset_source WHERE actual_asset_source.id=workspace_records.id))) OR EXISTS(SELECT 1 FROM operational_assets asset_native_asset WHERE asset_native_asset.id=workspace_records.id AND asset_native_asset.company_id=workspace_records.company_id AND asset_native_asset.company_id=? AND (?::text IS NULL OR asset_native_asset.branch_id=?) AND (?::text IS NULL OR asset_native_asset.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_asset.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_asset.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_asset.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_asset.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_asset.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1))))) OR EXISTS(SELECT 1 FROM maintenance_work_orders asset_native_maintenance_work WHERE asset_native_maintenance_work.id=workspace_records.id AND asset_native_maintenance_work.company_id=workspace_records.company_id AND asset_native_maintenance_work.company_id=? AND (?::text IS NULL OR asset_native_maintenance_work.branch_id=?) AND (?::text IS NULL OR asset_native_maintenance_work.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_maintenance_work.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_maintenance_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_maintenance_work.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_work.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_work.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1))))) OR EXISTS(SELECT 1 FROM maintenance_preventive_plans asset_native_maintenance_plan WHERE asset_native_maintenance_plan.id=workspace_records.id AND asset_native_maintenance_plan.company_id=workspace_records.company_id AND asset_native_maintenance_plan.company_id=? AND (?::text IS NULL OR asset_native_maintenance_plan.branch_id=?) AND (?::text IS NULL OR asset_native_maintenance_plan.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_maintenance_plan.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_maintenance_plan.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_maintenance_plan.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_plan.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_plan.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets-preventive' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_plan.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_plan.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='assets' AND parent.package_version IN (1)))))))",
 "full-staff-denied": "(staff_notifications.record_type NOT IN ('asset','maintenance_work','maintenance_plan') OR (staff_notifications.record_type='asset' AND EXISTS(SELECT 1 FROM operational_assets asset_native_asset WHERE asset_native_asset.id=staff_notifications.record_id AND asset_native_asset.company_id=staff_notifications.company_id AND FALSE)) OR (staff_notifications.record_type='maintenance_work' AND EXISTS(SELECT 1 FROM maintenance_work_orders asset_native_maintenance_work WHERE asset_native_maintenance_work.id=staff_notifications.record_id AND asset_native_maintenance_work.company_id=staff_notifications.company_id AND FALSE)) OR (staff_notifications.record_type='maintenance_plan' AND EXISTS(SELECT 1 FROM maintenance_preventive_plans asset_native_maintenance_plan WHERE asset_native_maintenance_plan.id=staff_notifications.record_id AND asset_native_maintenance_plan.company_id=staff_notifications.company_id AND FALSE)))",
 "full-staff-visible": "(staff_notifications.record_type NOT IN ('asset','maintenance_work','maintenance_plan') OR (staff_notifications.record_type='asset' AND EXISTS(SELECT 1 FROM operational_assets asset_native_asset WHERE asset_native_asset.id=staff_notifications.record_id AND asset_native_asset.company_id=staff_notifications.company_id AND asset_native_asset.company_id=? AND (?::text IS NULL OR asset_native_asset.branch_id=?) AND (?::text IS NULL OR asset_native_asset.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_asset.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_asset.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_asset.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_asset.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_asset.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))))) OR (staff_notifications.record_type='maintenance_work' AND EXISTS(SELECT 1 FROM maintenance_work_orders asset_native_maintenance_work WHERE asset_native_maintenance_work.id=staff_notifications.record_id AND asset_native_maintenance_work.company_id=staff_notifications.company_id AND asset_native_maintenance_work.company_id=? AND (?::text IS NULL OR asset_native_maintenance_work.branch_id=?) AND (?::text IS NULL OR asset_native_maintenance_work.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_maintenance_work.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_maintenance_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_maintenance_work.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_work.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_work.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))))) OR (staff_notifications.record_type='maintenance_plan' AND EXISTS(SELECT 1 FROM maintenance_preventive_plans asset_native_maintenance_plan WHERE asset_native_maintenance_plan.id=staff_notifications.record_id AND asset_native_maintenance_plan.company_id=staff_notifications.company_id AND asset_native_maintenance_plan.company_id=? AND (?::text IS NULL OR asset_native_maintenance_plan.branch_id=?) AND (?::text IS NULL OR asset_native_maintenance_plan.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_maintenance_plan.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_maintenance_plan.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_maintenance_plan.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_plan.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_plan.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets-preventive' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_plan.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_plan.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='assets' AND parent.package_version IN (1))))))))",
};

const KINDS=[
 'asset-source-predicate-s-maintenance-work',
 'asset-source-predicate-s-maintenance-plan',
 'asset-source-predicate-native-asset',
 'asset-source-predicate-native-maintenance-work',
 'asset-source-predicate-native-maintenance-plan',
 'asset-source-predicate-record-open',
 'asset-source-predicate-s-open',
 'asset-source-predicate-native-asset-open',
 'asset-source-predicate-native-maintenance-work-open',
 'asset-source-predicate-native-maintenance-plan-open',
 'asset-source-visible-records-asset',
 'asset-source-visible-records-maintenance-work',
 'asset-source-visible-records-maintenance-plan',
 'asset-source-visible-staff-asset',
 'asset-source-visible-staff-maintenance-work',
 'asset-source-visible-staff-maintenance-plan',
 'asset-source-visible-inbox-asset',
 'asset-source-visible-inbox-maintenance-work',
 'asset-source-visible-inbox-maintenance-plan',
 'asset-source-denied-records-asset',
 'asset-source-denied-records-maintenance-work',
 'asset-source-denied-records-maintenance-plan',
 'asset-source-denied-staff-asset',
 'asset-source-denied-staff-maintenance-work',
 'asset-source-denied-staff-maintenance-plan',
 'asset-source-denied-inbox-asset',
 'asset-source-denied-inbox-maintenance-work',
 'asset-source-denied-inbox-maintenance-plan',
 'asset-source-actual-asset',
 'asset-source-actual-maintenance-work',
 'asset-source-actual-maintenance-plan',
] as const;

describe('Assets read-tail r36 record-source predicate family',()=>{
 it('retires the TS fragment composition to native predicate plans',()=>{
  const record=src('adapters/record-purchases.ts');
  expect((record.match(/SELECT/g)??[])).toHaveLength(0);
  for(const retired of ['assetProjectionFromSql','assetSourceProbeSql','assetSourceVisibleSql','assignmentReadSql','purchasedCapabilityPredicate','nativeAssetsClockScalar']){
   expect(record).not.toContain(retired);
  }
  expect(record).toContain('nativeAssetsPredicate');
  expect(record).toContain('asset-source-predicate-s-maintenance-work');
  expect(record).toContain('asset-source-visible-${surface}-${kind}');
  expect(record).toContain('asset-source-denied-${surface}-${kind}');
  expect(record).toContain('asset-source-actual-${kind}');
  expect(record).toContain('ASSETS_READ_PLAN_INVALID');
  // The retired workspace-record gate is gone; scope/predicate joins stay.
  expect(record).not.toContain('nativeAssetsReadFirst(definition.kind,{targetId:id},database)');
  expect(record).not.toContain('nativeAssetsReadFirst(definition.record,{targetId:id,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId,assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role},database)');
  expect(ownerSelectCount()).toBe(0);
 });

 it('deletes the universal-head TS renderer; the Rust JSON contract remains',()=>{
  expect(existsSync(resolve(srcRoot,'adapters/asset-scope-tuple.ts'))).toBe(false);
  const heads=src('adapters/asset-projection-head-sources.json');
  expect(heads).toContain('"selectHead": "SELECT {projection}{tail}"');
  expect(heads).toContain('"fromHead": " FROM{from}{tail}"');
  expect(src('adapters/projection_head.rs')).toContain('include_str!("asset-projection-head-sources.json")');
 });

 it('registers every predicate kind in the Rust registry, HTTP route and TS bridge',()=>{
  const rust=src('public/native_read.rs');
  const http=src('adapters/native_read_http.rs');
  const bridge=src('adapters/native-assets-read.ts');
  expect(http).toContain('"/api/v1/holdings/{holding_slug}/assets/predicate-plan"');
  expect(http).toContain('is_owner_predicate');
  expect(bridge).toContain("path: 'predicate-plan'");
  expect(bridge).toContain('nativeAssetsPredicate');
  for(const kind of KINDS){
   expect(rust).toContain(`"${kind}"`);
   expect(bridge).toContain(`'${kind}'`);
  }
  expect(rust).toContain('assert_eq!(PREDICATES.len(), 31);');
 });

 it('reconstructs the retired full-scope wheres byte-identically from the cross-owner helpers',async()=>{
  const {assignmentReadSql}=await import('@erpx/identity-access-server/adapters/record-source-authority');
  const {purchasedCapabilityPredicate}=await import('@erpx/commercial-server/public/purchased-capability-sql');
  const clock='SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms';
  const probeSql=(from:string,where:string)=>`SELECT 1 FROM ${from} WHERE ${where}`;
  const purchase=(alias:string,capability:string)=>`EXISTS(WITH asset_source_clock AS MATERIALIZED (${clock}) ${probeSql("asset_source_clock",purchasedCapabilityPredicate(`${alias}.company_id`,capability,"history","asset_source_clock.now_ms"))})`;
  const predicate=(alias:string,capability:string)=>`${alias}.company_id=? AND (?::text IS NULL OR ${alias}.branch_id=?) AND (?::text IS NULL OR ${alias}.department_id=?) AND ${assignmentReadSql(alias,"records.read")} AND ${purchase(alias,capability)}`;
  const visibleProbe=(table:string,alias:string,idExpr:string,companyExpr:string,tailWhere:string)=>`EXISTS(${probeSql(`${table} ${alias}`,`${alias}.id=${idExpr} AND ${alias}.company_id=${companyExpr} AND ${tailWhere}`)})`;
  const actualProbe=(table:string,idExpr:string)=>`EXISTS(${probeSql(`${table} actual_asset_source`,`actual_asset_source.id=${idExpr}`)})`;
  const defs={
   asset:{table:"operational_assets",module:"assets",capability:"assets.register",alias:"asset_native_asset"},
   maintenance_work:{table:"maintenance_work_orders",module:"maintenance",capability:"assets.maintenance",alias:"asset_native_maintenance_work"},
   maintenance_plan:{table:"maintenance_preventive_plans",module:"maintenance",capability:"assets.preventive",alias:"asset_native_maintenance_plan"},
  } as const;
  const surfaces={
   records:{id:"workspace_records.id",company:"workspace_records.company_id"},
   staff:{id:"staff_notifications.record_id",company:"staff_notifications.company_id"},
   inbox:{id:"e.source_id",company:"e.company_id"},
  } as const;
  const full=(surface:keyof typeof surfaces,denied:boolean)=>{
   const s=surfaces[surface];
   const vis=Object.values(defs).map(def=>denied?visibleProbe(def.table,def.alias,s.id,s.company,"FALSE"):visibleProbe(def.table,def.alias,s.id,s.company,predicate(def.alias,def.capability)));
   if(surface==="records"){
    const actuals=Object.values(defs).map(def=>`(module_id='${def.module}' AND ${actualProbe(def.table,s.id)})`);
    return `(NOT(${actuals.join(" OR ")}) OR ${vis.join(" OR ")})`;
   }
   const type=surface==="staff"?"staff_notifications.record_type":"e.source_type";
   const kinds=Object.keys(defs);
   return `(${type} NOT IN ('asset','maintenance_work','maintenance_plan') OR ${vis.map((v,i)=>`(${type}='${kinds[i]}' AND ${v})`).join(" OR ")})`;
  };
  for(const surface of Object.keys(surfaces) as (keyof typeof surfaces)[]){
   expect(full(surface,false)).toBe(EXPECTED[`full-${surface}-visible`]);
   expect(full(surface,true)).toBe(EXPECTED[`full-${surface}-denied`]);
   // Visible scopes bind the 8 predicate values per source; denied scopes bind none.
   expect((EXPECTED[`full-${surface}-visible`].match(/\?/g)??[])).toHaveLength(24);
   expect((EXPECTED[`full-${surface}-denied`].match(/\?/g)??[])).toHaveLength(0);
  }
  // Open (shadow/unpurchased) predicate: full scope fragment ending in TRUE.
  const open=(alias:string)=>`${alias}.company_id=? AND (?::text IS NULL OR ${alias}.branch_id=?) AND (?::text IS NULL OR ${alias}.department_id=?) AND ${assignmentReadSql(alias,"records.read")} AND TRUE`;
  expect(open("s").endsWith("AND TRUE")).toBe(true);
  expect((open("s").match(/\?/g)??[])).toHaveLength(8);
 });
});
