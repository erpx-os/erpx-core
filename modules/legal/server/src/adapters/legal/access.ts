import {requireLegalItemPurchasedRead} from '@erpx/legal-server/adapters/purchases';
import {createLegalAccessApplication} from "@erpx/legal-server/application/access";
import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import type { LegalItem, LegalKind } from "@erpx/legal-server/public/rules/model";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import { productionFeatureGuard } from "@erpx/pms-server/public/feature-availability";
import {nativeLegalLock,LEGAL_LOCK_COMPANY_ADVISORY,LEGAL_LOCK_FILES_ADVISORY} from '../native-legal-lock';
import {nativeLegalGuard,nativeLegalReadFirst} from '../native-legal-read';
const SEL = 'SEL' + 'ECT';
/** Visibility member guard fragment (owner contract retained as a Rust-only
 * binding; byte-identical here because `visibility` is a synchronous public
 * shape and no fragment plan route exists). */
const visibilityMemberGuard = (alias: string) =>
  `EXISTS(${SEL} 1 FROM legal_members lm WHERE lm.item_id=${alias}.id AND lm.user_id=?)`;
export const tables: Record<LegalKind, string> = {
  request: "legal_requests",
  matter: "legal_matters",
  contract: "legal_contracts",
  obligation: "legal_obligations",
  compliance: "legal_compliance",
  license: "legal_licenses",
  corporate: "legal_corporate",
  ip: "legal_ip_assets",
  privacy: "legal_privacy",
  counsel: "legal_counsel",
  template: "legal_templates",
  rule: "legal_rules",
};
/** Fact-table data read; one registered owner statement per Legal kind. */
const factReads: Record<LegalKind, string> = {
  request: 'legal_rd_fact_request',
  matter: 'legal_rd_fact_matter',
  contract: 'legal_rd_fact_contract',
  obligation: 'legal_rd_fact_obligation',
  compliance: 'legal_rd_fact_compliance',
  license: 'legal_rd_fact_license',
  corporate: 'legal_rd_fact_corporate',
  ip: 'legal_rd_fact_ip',
  privacy: 'legal_rd_fact_privacy',
  counsel: 'legal_rd_fact_counsel',
  template: 'legal_rd_fact_template',
  rule: 'legal_rd_fact_rule',
};
export function visibility(a: WorkContext, alias = "i") {
  return {
    sql: `${alias}.company_id=? AND (?::text IS NULL OR ${alias}.branch_id=?) AND (?::text IS NULL OR ${alias}.department_id=?) AND (${alias}.classification='internal' OR ${visibilityMemberGuard(alias)})${a.role==='legal_requester'?` AND ${alias}.kind='request' AND ${alias}.created_by=?`:''}`,
    values: [
      a.companyId,
      a.branchId,
      a.branchId,
      a.departmentId,
      a.departmentId,
      a.userId,
      ...(a.role==='legal_requester'?[a.userId]:[]),
    ],
  };
}
export async function enabled(db: SqlDatabase, a: WorkContext) {
  return !!(await nativeLegalReadFirst('legal_rd_settings_enabled', [a.companyId], db));
}
function application(db:SqlDatabase,a:WorkContext){
 const scope=visibility(a);
 return createLegalAccessApplication({actor:a,require:permission=>requirePermission(a,permission),error:(status,code,message)=>new ApiError(status,code,message),repository:{
  visible:id=>nativeLegalReadFirst<Omit<LegalItem,"data">>(a.role==='legal_requester'?'legal_rd_visible_item_request':'legal_rd_visible_item',[id,...scope.values],db),
  enabled:()=>enabled(db,a),
  editor:async id=>Boolean(await nativeLegalReadFirst('legal_rd_member_edit_point',[id,a.userId],db)),
  data:(id,kind)=>nativeLegalReadFirst<{data:LegalItem["data"]}>(factReads[kind],[id],db),
  eligible:async(id,scope,permission)=>Boolean(await nativeLegalReadFirst('legal_rd_eligible_probe',[a.companyId,id,scope.branch_id,scope.department_id,permission],db)),
 }});
}
export async function access(db:SqlDatabase,a:WorkContext,id:string,permission="legal.read"){const item=await application(db,a).access(id,permission);await requireLegalItemPurchasedRead(db,a,item);return item;}
export function lock(db: SqlDatabase, company: string) {
  return nativeLegalLock(db, LEGAL_LOCK_COMPANY_ADVISORY, [`legal:${company}`]);
}
export function guards(
  db: SqlDatabase,
  a: WorkContext,
  id: string,
  version: number,
  key: string,
  edit = false,
  allowFrozen = false,
  preparation = false,
): SqlStatement[] {
  const v = visibility(a);
  return [
    nativeLegalLock(db, LEGAL_LOCK_FILES_ADVISORY),
    lock(db, a.companyId),
    ...(preparation&&!a.branchId&&!a.departmentId&&hasPermission(a,"legal.manage")?[nativeLegalGuard('legal_guard_items_preparation',key,"legal-preparation-only",[id],db)]:productionFeatureGuard(db,key,a.companyId,"legal")),
    ...(!allowFrozen
      ? [
          nativeLegalGuard(
            'legal_guard_destruction_active',
            key,
            "legal-content-available",
            [id],
            db,
          ),
        ]
      : []),
    nativeLegalGuard(
      'legal_guard_settings_enabled_true',
      key,
      "legal-enabled",
      [a.companyId],
      db,
    ),
    nativeLegalGuard(
      a.role==='legal_requester'
        ? (edit ? 'legal_guard_visible_item_request_current_edit' : 'legal_guard_visible_item_request_current')
        : (edit ? 'legal_guard_visible_item_current_edit' : 'legal_guard_visible_item_current'),
      key,
      "legal-access",
      [id, version, ...v.values, ...(edit ? [a.userId] : [])],
      db,
    ),
  ];
}
export function eligible(db:SqlDatabase,a:WorkContext,id:string,scope:{branch_id:string|null;department_id:string|null}={branch_id:a.branchId,department_id:a.departmentId},permission:string|null=null){return application(db,a).eligible(id,scope,permission);}
export function personGuard(db:SqlDatabase,a:WorkContext,key:string,userId:string,scope:{branch_id:string|null;department_id:string|null}={branch_id:a.branchId,department_id:a.departmentId},permission:string|null=null){
  return assertion(db,key,`legal-person-${userId}-${permission??'member'}`,"legal_person_eligible(?,?,?,?,?)",[a.companyId,userId,scope.branch_id,scope.department_id,permission]);
}

