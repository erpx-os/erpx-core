// Native-seeded Planning fixture sources (test-only).
// Production code must never import this module. See tests/support/planning/index.ts.
// The prepare/guard/read statements below reproduce the exact rows and
// predicates the Rust Planning owner persists (modules/planning/server/src/
// adapters/scenario.rs, resources.rs and capacity.rs), proven by
// tests/integration/planning/rust-planning-command-postgres.test.rs. The
// resource application/domain logic mirrors the retired TypeScript owner
// modules inlined here; only the owner-row seeding lives here.
import "server-only";

import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import {holdingResources} from "../../../../platform/runtime/server/src/public/runtime";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";

import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {nativeWorkflowCommit,replayCommand} from "@erpx/workflow-server/public/commands";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import type {PlanningContext} from "@erpx/planning-server/public/capacity";
import {BusinessRuleError,type Clock} from '@erpx/platform-shared-server/index';
import {hasModuleAccess} from '@erpx/platform-catalogue/module-access';
import {z} from 'zod';
import {nativeOrgGuard} from '../../../../modules/organization/server/src/adapters/native-organization-owner-write';
import {withManufacturingPurchasedCommand} from "@erpx/manufacturing-server/public/purchases";
import {planningResourceSources as owner1} from '@erpx/commerce-server/public/planning-resource-sources';

const scalars = (max: number) => (value: string) => [...value].length <= max;
export const resourceSchema = z.object({
  expectedVersion: z.number().int().positive().optional(), branchId: z.string().min(1),
  code: z.string().trim().min(2).refine(scalars(64)), name: z.string().trim().min(2).refine(scalars(160)),
  dailyMinutes: z.number().int().min(1).max(1440),
  workWeekdays: z.array(z.number().int().min(0).max(6)).min(1).max(7).default([1, 2, 3, 4, 5]),
  status: z.enum(["active", "archived"]).default("active"),
});
export const calendarSchema = z.object({
  expectedVersion: z.number().int().nonnegative(), resourceVersion: z.number().int().positive(),
  workDate: z.string().date(), availableMinutes: z.number().int().min(0).max(1440),
  reason: z.string().trim().min(3).refine(scalars(3000)),
});

interface PlanningResourceRepository<Effect>{guardBranch(key:string,value:"branch",branchId:string,companyId:string):Effect;
guardResourceVersion(key:string,value:"resource",id:string,companyId:string,branchId:string,expectedVersion:number):Effect;
guardNoActiveAllocation(key:string,value:"active-resource-allocation",id:string):Effect;
prepareResourceRevision(code:string,name:string,dailyMinutes:number,value:string,status:"active" | "archived",now:number,id:string):Effect;
prepareResource(resourceId:string,companyId:string,branchId:string,code:string,name:string,dailyMinutes:number,value:string,status:"active" | "archived",userId:string,now:number,now2:number):Effect;
lockResource(id:string):Effect;
guardActiveResourceVersion(key:string,value:"resource",id:string,companyId:string,resourceVersion:number,branchId:string | null,branchId2:string | null):Effect;
guardCalendarVersion(key:string,value:"calendar-version",id:string,workDate:string,expectedVersion:number):Effect;
guardReleasedCapacity(key:string,value:"released-capacity",id:string,workDate:string,availableMinutes:number):Effect;
prepareCalendar(id:string,workDate:string,availableMinutes:number,reason:string,userId:string,now:number):Effect;
lockSourceOrder(id:string):Effect;
guardSourceOrderVersion(key:string,value:string,id:string,companyId:string,version:number):Effect;
lockAllocatedResource(resourceId:string):Effect;
guardAllocatedResourceVersion(key:string,value:string,resourceId:string,companyId:string,resourceVersion:number):Effect;
guardAllocatedCalendarVersion(key:string,value:string,resourceId:string,workDate:string,calendarVersion:number):Effect;}
interface OwnerCommands<Effect>{replay<Result=Record<string,unknown>>(actor:WorkContext,key:string,operation:string,id:string,input:unknown):Promise<Result|null>;commit<Result>(actor:WorkContext,key:string,operation:string,input:unknown,id:string,version:number,result:Result,effects:Effect[],scope?:Pick<WorkContext,'companyId'|'branchId'|'departmentId'>):Promise<Result>;}
interface PlanningResourcePorts<Effect>{repository:PlanningResourceRepository<Effect>;commands:OwnerCommands<Effect>;clock:Clock;requirePermission(actor:WorkContext,permission:string):WorkContext;}
function createPlanningResourceApplication<Effect>(ports:PlanningResourcePorts<Effect>){const r=ports.repository;function access(a: WorkContext) {
  ports.requirePermission(a, "records.write");
  ports.requirePermission(a, "records.review");
  if (!hasModuleAccess(a.modules, "planning") || a.departmentId || a.beta)
    throw new BusinessRuleError(403, "PLANNING_RESOURCE_SCOPE", "Choose a Company or Branch planning reviewer to configure resources.");
}
async function saveProductionResource(a: WorkContext, id: string | null, raw: unknown, key: string) {
  access(a);
  const i = resourceSchema.parse(raw), resourceId = id ?? `production-resource-${key}`,
    op = id ? "planning.resource.update" : "planning.resource.create", prior = await ports.commands.replay( a, key, op, resourceId, i);
  if (prior) return prior;
  if (a.branchId && i.branchId !== a.branchId) throw new BusinessRuleError(403, "PLANNING_RESOURCE_SCOPE", "Configure resources only in the current branch.");
  const now = ports.clock.now(), weekdays = [...new Set(i.workWeekdays)].sort(), steps: Effect[] = [
    r.guardBranch(key,"branch",i.branchId,a.companyId),
  ];
  if (id) {
    if (!i.expectedVersion) throw new BusinessRuleError(422, "VERSION_REQUIRED", "Use the current resource version.");
    steps.push(
      r.guardResourceVersion(key,"resource",id,a.companyId,i.branchId,i.expectedVersion),
      r.guardNoActiveAllocation(key,"active-resource-allocation",id),
      r.prepareResourceRevision(i.code,i.name,i.dailyMinutes,JSON.stringify(weekdays),i.status,now,id),
    );
  } else steps.push(r.prepareResource(resourceId,a.companyId,i.branchId,i.code,i.name,i.dailyMinutes,JSON.stringify(weekdays),i.status,a.userId,now,now));
  return ports.commands.commit( a, key, op, i, resourceId, (i.expectedVersion ?? 0) + 1, { id: resourceId, version: (i.expectedVersion ?? 0) + 1, status: i.status }, steps);
}
async function saveProductionResourceCalendar(a: WorkContext, id: string, raw: unknown, key: string) {
  access(a);
  const i = calendarSchema.parse(raw), op = "planning.resource.calendar",
    prior = await ports.commands.replay( a, key, op, id, i);
  if (prior) return prior;
  return ports.commands.commit( a, key, op, i, id, i.expectedVersion + 1, { id, workDate: i.workDate, version: i.expectedVersion + 1 }, [
    r.lockResource(id),
    r.guardActiveResourceVersion(key,"resource",id,a.companyId,i.resourceVersion,a.branchId,a.branchId),
    r.guardCalendarVersion(key,"calendar-version",id,i.workDate,i.expectedVersion),
    r.guardReleasedCapacity(key,"released-capacity",id,i.workDate,i.availableMinutes),
    r.prepareCalendar(id,i.workDate,i.availableMinutes,i.reason,a.userId,ports.clock.now()),
  ]);
}
function planningContextGuards( a: WorkContext, key: string, context: PlanningContext): Effect[] {
  const guards: Effect[] = [];
  for (const [n, source] of [context.demandSource, ...(context.incomingSupply ?? [])].filter((x): x is NonNullable<typeof x> => Boolean(x)).entries()) {
    guards.push(r.lockSourceOrder(source.id),
      r.guardSourceOrderVersion(key,`planning-source-${n}`,source.id,a.companyId,source.version));
  }
  for (const [n, allocation] of (context.allocations ?? []).entries()) {
    guards.push(r.lockAllocatedResource(allocation.resourceId),
      r.guardAllocatedResourceVersion(key,`planning-resource-${n}`,allocation.resourceId,a.companyId,allocation.resourceVersion),
      r.guardAllocatedCalendarVersion(key,`planning-calendar-${n}`,allocation.resourceId,allocation.workDate,allocation.calendarVersion));
  }
  return guards;
}return {saveProductionResource,saveProductionResourceCalendar,planningContextGuards};}

async function inward<T>(action:()=>Promise<T>){try{return await action();}catch(error){if(error instanceof ApiError)throw new BusinessRuleError(error.status,error.code,error.message);throw error;}}
async function exposed<T>(action:()=>Promise<T>){try{return await action();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
function application(db:SqlDatabase){const repository:PlanningResourceRepository<SqlStatement>={guardResourceVersion(key:string,value:"resource",id:string,companyId:string,branchId:string,expectedVersion:number){return assertion(db, key, value, "EXISTS(SELECT 1 FROM production_resources WHERE id=? AND company_id=? AND branch_id=? AND version=?)", [id, companyId, branchId, expectedVersion]);},
guardNoActiveAllocation(key:string,value:"active-resource-allocation",id:string){return assertion(db, key, value, "NOT EXISTS(SELECT 1 FROM planning_resource_allocations WHERE resource_id=? AND released_at IS NULL)", [id]);},
prepareResourceRevision(code:string,name:string,dailyMinutes:number,value:string,status:"active" | "archived",now:number,id:string){return db.prepare("UPDATE production_resources SET code=?,name=?,daily_minutes=?,work_weekdays_json=?,status=?,version=version+1,updated_at=? WHERE id=?")
        .bind(code, name, dailyMinutes, value, status, now, id);},
prepareResource(resourceId:string,companyId:string,branchId:string,code:string,name:string,dailyMinutes:number,value:string,status:"active" | "archived",userId:string,now:number,now2:number){return db.prepare(`INSERT INTO production_resources(id,company_id,branch_id,code,name,daily_minutes,work_weekdays_json,status,version,created_by,created_at,updated_at)
    VALUES(?,?,?,?,?,?,?,?,1,?,?,?)`).bind(resourceId, companyId, branchId, code, name, dailyMinutes, value, status, userId, now, now2);},
lockResource(id:string){return db.prepare("SELECT id FROM production_resources WHERE id=? FOR UPDATE").bind(id);},
guardActiveResourceVersion(key:string,value:"resource",id:string,companyId:string,resourceVersion:number,branchId:string | null,branchId2:string | null){return assertion(db, key, value, "EXISTS(SELECT 1 FROM production_resources WHERE id=? AND company_id=? AND status='active' AND version=? AND (?::text IS NULL OR branch_id=?))", [id, companyId, resourceVersion, branchId, branchId2]);},
guardCalendarVersion(key:string,value:"calendar-version",id:string,workDate:string,expectedVersion:number){return assertion(db, key, value, "COALESCE((SELECT version FROM production_resource_calendar WHERE resource_id=? AND work_date=?),0)=?", [id, workDate, expectedVersion]);},
guardReleasedCapacity(key:string,value:"released-capacity",id:string,workDate:string,availableMinutes:number){return assertion(db, key, value, "COALESCE((SELECT sum(minutes) FROM planning_resource_allocations WHERE resource_id=? AND work_date=? AND released_at IS NULL),0)<=?", [id, workDate, availableMinutes]);},
prepareCalendar(id:string,workDate:string,availableMinutes:number,reason:string,userId:string,now:number){return db.prepare(`INSERT INTO production_resource_calendar(resource_id,work_date,available_minutes,reason,version,updated_by,updated_at)
      VALUES(?,?,?,?,1,?,?) ON CONFLICT(resource_id,work_date) DO UPDATE SET available_minutes=excluded.available_minutes,reason=excluded.reason,version=production_resource_calendar.version+1,updated_by=excluded.updated_by,updated_at=excluded.updated_at`)
      .bind(id, workDate, availableMinutes, reason, userId, now);},
lockAllocatedResource(resourceId:string){return db.prepare("SELECT id FROM production_resources WHERE id=? FOR UPDATE").bind(resourceId);},
guardAllocatedResourceVersion(key:string,value:string,resourceId:string,companyId:string,resourceVersion:number){return assertion(db, key, value, "EXISTS(SELECT 1 FROM production_resources WHERE id=? AND company_id=? AND version=? AND status='active')", [resourceId, companyId, resourceVersion]);},
guardAllocatedCalendarVersion(key:string,value:string,resourceId:string,workDate:string,calendarVersion:number){return assertion(db, key, value, "COALESCE((SELECT version FROM production_resource_calendar WHERE resource_id=? AND work_date=?),0)=?", [resourceId, workDate, calendarVersion]);},guardBranch(key:string,value:"branch",branchId:string,companyId:string){return nativeOrgGuard('planning_resource_branch_guard',key,value,[branchId,companyId],db,companyId);},...owner1(db)};return createPlanningResourceApplication({repository,clock:{now:()=>Date.now()},requirePermission:(...args)=>{try{return requirePermission(...args);}catch(error){if(error instanceof ApiError)throw new BusinessRuleError(error.status,error.code,error.message);throw error;}},commands:{replay:(...args)=>inward(()=>replayCommand(db,...args)),commit:async(...args)=>{try{return await inward(()=>nativeWorkflowCommit(db,...args));}catch(error){const code=(error as {code?:unknown})?.code;if(code==='23514'||/constraint|UNIQUE/i.test(String(error))){const conflict=new BusinessRuleError(409,'CONFLICT','The record changed, a reference is unavailable, or this value already exists. Refresh and review again.');conflict.cause=error;throw conflict;}throw error;}}}});}
export async function saveProductionResource(a: WorkContext,id: string | null,raw: unknown,key: string){const {write:db}=await holdingResources(a.holdingId);const i=resourceSchema.parse(raw);return withManufacturingPurchasedCommand(db,a,{key,operation:id?"planning.resource.update":"planning.resource.create",target:{kind:"resource",id:id??`production-resource-${key}`},purpose:id&&i.status==="archived"?"settle-existing":"new-work",permission:"records.review",module:"planning",existing:Boolean(id)},tx=>exposed(()=>application(tx).saveProductionResource(a,id,i,key)));}
export async function saveProductionResourceCalendar(a: WorkContext,id: string,raw: unknown,key: string){const {write:db}=await holdingResources(a.holdingId);const i=calendarSchema.parse(raw);return withManufacturingPurchasedCommand(db,a,{key,operation:"planning.resource.calendar",target:{kind:"resource",id},purpose:"new-work",permission:"records.review",module:"planning",existing:true},tx=>exposed(()=>application(tx).saveProductionResourceCalendar(a,id,i,key)));}
export function planningContextGuards(db: SqlDatabase,a: WorkContext,key: string,context: PlanningContext){return application(db).planningContextGuards(a,key,context);}
