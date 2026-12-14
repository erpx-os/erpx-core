import {financeCapabilityPredicate,nativeFinanceReadFirst,nativeFinanceFragmentReadFirst} from './native-finance-read';
import { engineeringVerificationPredicate } from "@erpx/platform-administration-server/public/engineering-verification";
import "server-only";
import { readPurchasedAccesses } from "@erpx/commercial-server/public/purchase-command-boundary";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { financeReferenceCapabilities, financePurchaseControls, requireFinanceCurrentAuthority } from "@erpx/finance-server/adapters/purchase-boundary";
import { taxIdentityWorkspace } from "@erpx/finance-server/adapters/finance-tax-identities";
import { withholdingWorkspace } from "@erpx/finance-server/adapters/finance-withholding";
import { withholdingMonthlyWorkspace } from "@erpx/finance-server/adapters/finance-withholding-remittance";
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import type {FinanceProductPresentationOptions} from "@erpx/finance-server/adapters/record-presentation";
import type {FinancePurchaseControls} from "@erpx/finance-server/domain/purchase-controls";

type LegalSetupScope = Pick<WorkContext, "holdingId" | "companyId" | "branchId" | "departmentId" | "userId" | "assignmentId" | "role"> & { assignmentVersion: number };

/** The included foundation exposes legal setup, never the full Finance product.
 * The normal role service still owns selection, release and session checks. */
export async function financeProductLegalSetupEntry(scope: LegalSetupScope) {
  if (scope.branchId || scope.departmentId || !Number.isSafeInteger(scope.assignmentVersion) || scope.assignmentVersion<1) return null;
  const database = (await holdingResources(scope.holdingId)).write;
  const access = await readPurchasedAccesses(database, "enforced", scope.companyId, financeReferenceCapabilities());
  const permitted = Object.entries(access).filter(([,value])=>value.history);if(!permitted.length)return null;
  const scheduled=scheduledFeaturePredicate("legal_setup_scope.company_id","finance");
  const fragments=await Promise.all(permitted.map(([capability])=>financeCapabilityPredicate("legal_setup_scope.company_id",capability,"history","legal_setup_clock.now_ms")));
  // Prod arms admit only the exact scheduled shapes frozen or
  // planner-reconstructed by the fragment channel: unbuilt (FALSE accepted
  // in both CASE branches), built (release-<64hex> stamp literal, strictly
  // rebuilt by the planner from the artifact version), and
  // engineering-context (strictly rebuilt from parsed run/fingerprint/
  // manifest/identity fields). Any other render (nonstandard artifact
  // stamp or renderer drift) selects no template: the empty kind is
  // rejected by the planner fail-closed (422-class invalid) before any
  // statement executes, never defaulting to a wrong template.
  const production=process.env.NODE_ENV==="production",engineering=production?engineeringVerificationPredicate("engineering_subject.company_id"):"FALSE";
  const kind=scheduled==="TRUE"?'finance_rd_legal_setup_entry'
    :production&&engineering==="FALSE"&&scheduled.startsWith("EXISTS(")&&scheduled.includes("FROM company_feature_rollouts f WHERE f.company_id=legal_setup_scope.company_id AND f.module_id='finance'")&&scheduled.endsWith("AND FALSE)) END))")?'finance_rd_legal_setup_entry_prod'
    :production&&engineering==="FALSE"&&scheduled.startsWith("EXISTS(")&&scheduled.includes("FROM company_feature_rollouts f WHERE f.company_id=legal_setup_scope.company_id AND f.module_id='finance'")&&scheduled.endsWith("END))")&&/release\.software_version='release-[0-9a-f]{64}'/.test(scheduled)?'finance_rd_legal_setup_entry_prod_built'
    :production&&engineering!=="FALSE"&&scheduled.includes("FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='finance'")?'finance_rd_legal_setup_entry_prod_eng':"";
  const current=await nativeFinanceFragmentReadFirst<Record<string,unknown>>(kind,fragments,[scope.companyId,scope.branchId,scope.departmentId,scope.assignmentId,scope.userId,scope.role,scope.assignmentId,scope.assignmentVersion],database,kind==='finance_rd_legal_setup_entry_prod_built'||kind==='finance_rd_legal_setup_entry_prod_eng'?scheduled:undefined);
  return current ? { revision: permitted[0][1].revision } : null;
}

async function strictLegalSetupScope(actor:WorkContext,captured?:LegalSetupScope):Promise<LegalSetupScope>{
 const database=(await holdingResources(actor.holdingId)).write;await requireFinanceCurrentAuthority(database,actor,`finance-legal-product:${crypto.randomUUID()}`);
 const version=captured?.assignmentVersion??actor.authority?.assignmentVersion??actor.iam?.queuedAssignmentVersion??await nativeFinanceReadFirst<number>('finance_rd_assignment_version',[actor.assignmentId,actor.userId,actor.companyId,actor.role],database);
 const scope=captured??{...actor,assignmentVersion:version??0};if(!await financeProductLegalSetupEntry(scope))throw new ApiError(403,"PACKAGE_REQUIRED","An authorized accounting product or included foundation is required for Company legal setup.");return scope;
}

/** This page must remain usable by included posting foundations. Do not read
 * supplier withholding, bank or monthly tax data merely to show legal setup. */
export async function financeLegalSetupWorkspace(actor: WorkContext,options:FinanceProductPresentationOptions={}) {
  const configurationCapabilities = financeReferenceCapabilities();
  const strictScope=options.strictProduct?await strictLegalSetupScope(actor):null;
  const strictPurchases:FinancePurchaseControls|undefined=strictScope?Object.fromEntries(Object.entries(await readPurchasedAccesses((await holdingResources(actor.holdingId)).write,"enforced",actor.companyId,[...new Set([...configurationCapabilities,"finance.tax"])])).map(([capability,value])=>[capability,{newWork:value.newWork,settleExisting:value.settleExisting,history:value.history,revision:value.revision}])):undefined;
  const [identities, purchases] = await Promise.all([
    taxIdentityWorkspace(actor),
    strictPurchases??financePurchaseControls(actor, [...new Set([...configurationCapabilities, "finance.tax"])]),
  ]);
  const sourceOnly = purchases !== undefined && !purchases["finance.accounting"].history;
  const tax = !purchases || purchases["finance.tax"].history
    ? await Promise.all([withholdingWorkspace(actor), withholdingMonthlyWorkspace(actor)]).then(([withholding, monthly]) => ({ withholding, monthly }))
    : null;
  // Omit an unavailable GL control from the included-only provider. It should
  // describe legal setup, rather than advise the user to purchase general GL.
  const identityPurchases = sourceOnly && purchases
    ? Object.fromEntries(Object.entries(purchases).filter(([capability]) => capability !== "finance.accounting"))
    : purchases;
  if(strictScope)await strictLegalSetupScope(actor,strictScope);
  return { identities, tax, sourceOnly, purchases: identityPurchases, configurationCapabilities };
}
