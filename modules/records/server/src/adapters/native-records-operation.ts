import {withExpenseWorkspaceRecordRead} from '@erpx/people-payroll-server/public/record-purchases';
import {benefitSourceReadScope} from "@erpx/benefits-server/public/record-purchases";
import {workforceSourceReadScope} from "@erpx/people-payroll-server/public/workforce-record-purchases";
import {followupSourceReadScope} from "@erpx/sales-server/public/followup-purchases";
import {crmSourceReadScope} from "@erpx/crm-server/public/record-purchases";
import {marketingSourceReadScope} from "@erpx/marketing-server/public/record-purchases";
import {legalSourceReadScope} from "@erpx/legal-server/public/record-purchases";
import {talentPackageEnforcementMode,readPurchasedAccesses,manufacturingPackageEnforcementMode,readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {landedCostSourceReadScope} from "@erpx/inventory-server/public/landed-cost-record-purchases";
import {assetSourceReadScope} from "@erpx/assets-server/public/record-purchases";
import {learningSourceReadScope} from "@erpx/learning-server/public/record-purchases";
import {qualitySourceReadScope} from "@erpx/quality-server/public/record-purchases";
import {projectSourceReadScope} from "@erpx/projects-server/public/record-purchases";
import {transferSourceReadScope} from "@erpx/inventory-server/public/transfer-record-purchases";
import {procurementSourceReadScope} from "@erpx/procurement-server/public/record-purchases";
import {countSourceReadScope} from "@erpx/inventory-server/public/count-record-purchases";
import {peopleSourceReadScope,payrollSourceReadScope} from "@erpx/people-payroll-server/public/record-purchases";
import {commerceSourceReadScope} from "@erpx/commerce-server/public/record-purchases";
import {requireFinanceWorkspaceHistory,financeWorkspaceSearchScope} from "@erpx/finance-server/public/document-purchases";
import { RecordsIdentityAccessOwnedFacts } from '@erpx/identity-access-server/public/records-records-owned-facts';
import { hasModuleAccess } from "@erpx/platform-catalogue/module-access";
import { hasPermission } from "@erpx/platform-contracts/permissions";
const talentCaps = ["recruit.positions", "recruit.candidates", "recruit.applications", "recruit.offers"] as const;
/** Mode-preserving Records-surface Talent scope: disabled/shadow answers stay
 * caller-side (shadow keeps the purchased-access telemetry read); enforced
 * delegates the fragment to the Rust plan route. Mirrors the retired
 * Talent records-surface scope exactly. */
async function talentScope(database: SqlDatabase, actor: WorkContext) {
    const mode = await talentPackageEnforcementMode();
    if (mode !== "enforced") { if (mode === "shadow") await readPurchasedAccesses(database, mode, actor.companyId, talentCaps); return { where: "TRUE", args: [] as (string | number | null)[] }; }
    const permitted = hasModuleAccess(actor.modules, "talent") && hasPermission(actor, "records.read") && hasPermission(actor, "records.review");
    return nativeRecordsTalentSourceFragment(permitted ? 'records_frag_talent_source_records' : 'records_frag_talent_source_records_unpermitted', [actor.companyId, actor.branchId, actor.departmentId, actor.assignmentId, actor.userId, actor.role, actor.assignmentId, actor.userId, actor.role], actor.companyId);
}
/** Mode-preserving Records-surface Manufacturing scope: disabled/shadow answers stay
 * caller-side (shadow keeps the purchased-access telemetry read); enforced
 * delegates the fragment to the Rust plan route. Mirrors the retired
 * Manufacturing records-surface scope exactly (8 enforced binds). */
async function manufacturingScope(database: SqlDatabase, actor: WorkContext) {
    const mode = await manufacturingPackageEnforcementMode();
    if (mode !== "enforced") { if (mode === "shadow") await readPurchasedAccess(database, mode, { companyId: actor.companyId, capability: "manufacturing.execution" }); return { where: "TRUE", args: [] as (string | number | null)[] }; }
    return nativeRecordsManufacturingSourceFragment('records_frag_manufacturing_source_records', [actor.departmentId, actor.branchId, actor.branchId, actor.assignmentId, actor.userId, actor.role, actor.assignmentId, JSON.stringify(actor.modules)], actor.companyId);
}
/** Records-surface Field partition scope: the fragment delegates to the
 * Rust plan route (partition wrapper around the owner-fixed scope probe,
 * no binds), exactly as the retired Field `serviceSourceReadScope`
 * rendered it. Database and surface stay ignored by the retained
 * semantics; the plan route resolves the holding from the company. */
async function fieldServiceSourceReadScope(_database: SqlDatabase, actor: WorkContext, _surface: "records") {
    void _database; void _surface;
    return nativeRecordsFieldServiceSourceFragment('records_frag_field_service_source_records', [], actor.companyId);
}
import type { RecordScopeSelection } from "@erpx/records-server/domain/records";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";
import { runtimeEnv } from "../../../../../platform/runtime/server/src/public/runtime";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources as nativeHoldingResources } from '../../../../../platform/runtime/server/src/public/runtime';
import { policyRead as nativePolicyRead, policyNow as nativePolicyNow } from '@erpx/identity-access-server/public/iam-read-snapshot';
import { ApiError as NativeApiError } from '@erpx/platform-runtime-server/public/http';
import { type RecordRow } from '@erpx/records-server/domain/records';
import { createRecordsApplication, type RecordsRepository } from '@erpx/records-server/application/records';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { RecordsIdentityAccessFacts } from '@erpx/identity-access-server/public/records-records-facts';
import { nativeRecordsFragmentReadAll, nativeRecordsReadFirst, nativeRecordsTalentSourceFragment, nativeRecordsManufacturingSourceFragment, nativeRecordsFieldServiceSourceFragment } from './native-records-read';
function application(provided?: SqlDatabase,actor?:WorkContext) {
    let database = provided!;
    let control: SqlDatabase;
    const repository: RecordsRepository = {
        async readGetRecordRow(moduleId: string, id: string, args: string[], selection: RecordScopeSelection) {
            if(moduleId==="finance"&&actor)await requireFinanceWorkspaceHistory(database,actor);
            const kind=selection.departmentId?'records_rd_workspace_record_department':selection.branchId?'records_rd_workspace_record_branch':'records_rd_workspace_record_company';
            return nativeRecordsReadFirst<RecordRow>(kind,[moduleId,id,...args],selection.companyId,database,undefined,actor?{userId:actor.userId,assignmentId:actor.assignmentId,assignmentVersion:actor.authority?.assignmentVersion??actor.iam?.queuedAssignmentVersion??null,authorityRevision:actor.authority?.revision??null,role:actor.role,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId,modules:actor.modules,permissions:actor.iam?.permissions??[]}:undefined);
        },
        async readSearchReferencesResult(args: string[], modules: string[], term: string, term2: string, selection: RecordScopeSelection, placeholders: string) {
            return withExpenseWorkspaceRecordRead(database,actor,async database=>{
            const basePeople=actor?await peopleSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},purchase=actor?await financeWorkspaceSearchScope(database,actor):{clock:"",where:"TRUE",args:[]},commerce=actor?await commerceSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},payroll=actor?await payrollSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},count=actor?await countSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},procurement=actor?await procurementSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},transfer=actor?await transferSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},projects=actor?await projectSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},quality=actor?await qualitySourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},learning=actor?await learningSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},assets=actor?await assetSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},landedCost=actor?await landedCostSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},manufacturing=actor?await manufacturingScope(database,actor):{where:"TRUE",args:[]},talent=actor?await talentScope(database,actor):{where:"TRUE",args:[]},legal=actor?await legalSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},crm=actor?await crmSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},marketing=actor?await marketingSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},followups=actor?await followupSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},workforce=actor?await workforceSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},benefits=actor?await benefitSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]},fieldService=actor?await fieldServiceSourceReadScope(database,actor,"records"):{where:"TRUE",args:[]};
            const frags=[purchase,commerce,payroll,basePeople,count,procurement,transfer,projects,quality,learning,assets,landedCost,manufacturing,talent,legal,crm,marketing,followups,workforce,benefits,fieldService],fragment=frags.map(f=>f.where).join(' AND ');
            const kind=actor?(selection.departmentId?'records_rd_workspace_search_clock_department':selection.branchId?'records_rd_workspace_search_clock_branch':'records_rd_workspace_search_clock_company'):(selection.departmentId?'records_rd_workspace_search_noclock_department':selection.branchId?'records_rd_workspace_search_noclock_branch':'records_rd_workspace_search_noclock_company');return nativeRecordsFragmentReadAll(kind,[...args,...frags.flatMap(f=>f.args),...modules,term,term2],fragment,selection.companyId,database,modules.length);

            });
        },
        readSearchReferencesPeople(...args) { return RecordsIdentityAccessOwnedFacts(control).readSearchReferencesPeople(...args); },
        readSearchReferencesAssignment(...args) { return RecordsIdentityAccessFacts(database).readSearchReferencesAssignment(...args); },
    };
    return createRecordsApplication<SqlStatement>({ repository, clock: { now: Date.now }, prepare: async (holding) => {
            if (!provided)
                database = (await nativeHoldingResources(holding)).write;
        }, production: process.env.NODE_ENV === 'production', batch: (effects: SqlStatement[]) => database.batch(effects), policyRead: (key, read) => nativePolicyRead(database, key, read), policyNow: nativePolicyNow, prepareControl: async () => { control = (await runtimeEnv()).CONTROL_DB; }, requirePermission: (actor, permission) => fromNativeSync(() => requirePermission(actor, permission)) });
}
async function invoke<Result>(run: () => Promise<Result>) {
    try {
        return await run();
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new NativeApiError(error.status, error.code, error.message);
        throw error;
    }
}
export async function getRecord(actor: WorkContext, moduleId: string, id: string, provided?: SqlDatabase) { return invoke(() => application(provided,actor).getRecord(actor, moduleId, id)); }
export async function searchReferences(actor: WorkContext, query: string) { return invoke(() => application(undefined,actor).searchReferences(actor, query)); }
function fromNativeSync<Result>(run: () => Result) {
    try {
        return run();
    }
    catch (error) {
        if (error instanceof NativeApiError)
            throw new BusinessRuleError(error.status, error.code, error.message);
        throw error;
    }
}
