import 'server-only';
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativePmsExecuteCommand} from "./native-pms-command-ledger";
import { companyReleaseStatus } from "@erpx/platform-administration-server/public/release-acceptance";
import { authorityGuard } from "@erpx/operations-server/public/staff-policy";
import { isolatedEngineeringVerification } from "@erpx/platform-administration-server/public/engineering-verification";
import { createPmsRollout, type PmsRolloutRepository, type PmsRolloutRow } from "@erpx/pms-server/application/hospitality-rollout";
import { productionAccepted } from "@erpx/pms-server/public/hospitality-evidence";
import { nativePmsOwnerWrite } from "@erpx/pms-ui/public/native-pms";
import { nativePmsGuard, nativePmsReadAll, nativePmsReadFirst, PMS_RD_ROLLOUT_ACTIVE, PMS_RD_ROLLOUT_ENABLED, PMS_RD_ROLLOUT_ENABLED_MODULES } from "./native-pms-read";
type Readiness = Record<string, boolean>;
async function setupReadiness(db: SqlDatabase, companyId: string): Promise<Readiness> {
    const posFacts = pmsRolloutPosFacts(db), financeFacts = pmsRolloutFinanceFacts(db), commerceFacts = pmsRolloutCommerceFacts(db), organizationFacts = pmsRolloutOrganizationFacts(db), legalFacts = pmsRolloutLegalFacts(db);
    const [pos, pms, finance, inventory, organization, commerce, legal] = await Promise.all([
        posFacts.pos(companyId),
        nativePmsReadFirst<Record<string, unknown>>('pms_rd_rollout_setup_ready', [companyId], db),
        financeFacts.finance(companyId),
        commerceFacts.inventory(companyId),
        organizationFacts.organization(companyId),
        commerceFacts.commerce(companyId),
        legalFacts.legal(companyId),
    ]);
    return { pos: Boolean(pos), pms: Boolean(pms), finance: Boolean(finance), inventory: Boolean(inventory),
        organization: Boolean(organization), procurement: Boolean(commerce), sales: Boolean(commerce), legal: Boolean(legal) };
}
/** Keep a queued result from becoming visible if rollout changes during provider inference. */

/** SQL predicate for company-scoped scheduled reads and writes. Expressions are code-owned, never user input. */


function repository(write: SqlDatabase): PmsRolloutRepository {
    return {
        rollouts: companyId => nativePmsReadAll<PmsRolloutRow>('pms_rd_rollout_list', [companyId], write).then(rows => rows.results),
        readiness: companyId => setupReadiness(write, companyId), release: (companyId, id, scope) => companyReleaseStatus(write, companyId, id, scope), engineering: companyId => isolatedEngineeringVerification(write, companyId),
        replay: (actor, key, commandId, input) => replayCommand(write, actor, key, 'feature.rollout.change', commandId, input),
        commit: async (actor, key, input, commandId, nextVersion, now, release, scope) => {
            return nativePmsExecuteCommand(write, actor, key, 'feature.rollout.change', input, commandId, nextVersion, { id: input.moduleId, state: input.state, version: nextVersion }, [
                nativePmsOwnerWrite(actor.companyId, 'pms_w001', [actor.companyId, input.moduleId, input.state, nextVersion, input.reason, actor.userId, now], undefined, undefined, undefined, { userId: actor.userId, assignmentId: actor.assignmentId, authority: { revision: actor.authority?.revision ?? 0, assignmentVersion: actor.authority?.assignmentVersion ?? 0 } }),
                authorityGuard(write, key, actor, 'organization.manage'),
                ...pmsRolloutReleaseGuards(write, key, actor, release, scope),
                nativePmsGuard('pms_guard_rollout_version', key, 'feature-rollout-version', [actor.companyId, input.moduleId, input.expectedVersion]),
            ]);
        },
        enabled: (companyId, modules) => nativePmsReadAll<{
            module_id: string;
        }>(modules ? PMS_RD_ROLLOUT_ENABLED_MODULES : PMS_RD_ROLLOUT_ENABLED, modules ? [companyId, ...modules] : [companyId], write).then(rows => rows.results),
        active: (companyId, moduleId) => nativePmsReadFirst(PMS_RD_ROLLOUT_ACTIVE, [companyId, moduleId], write)
    };
}
const application = createPmsRollout({ repository: async (actor) => repository((await holdingResources(actor.holdingId)).write), clock: { now: () => Date.now() }, require: requirePermission, error: (status, code, message) => new ApiError(status, code, message), environment: () => process.env.NODE_ENV, deployment: () => process.env.ERPX_ENVIRONMENT, inventoryAccepted: productionAccepted });
export const companyFeatureCatalogue = application.companyFeatureCatalogue;
export const changeCompanyFeatureRollout = application.changeCompanyFeatureRollout;



import { pmsRolloutPosFacts } from "@erpx/pos-server/public/pms-rollout-facts";
import { pmsRolloutFinanceFacts } from "@erpx/finance-server/public/pms-rollout-facts";
import { pmsRolloutCommerceFacts } from "@erpx/commerce-server/public/pms-rollout-facts";
import { pmsRolloutOrganizationFacts } from "@erpx/organization-server/public/pms-rollout-facts";
import { pmsRolloutLegalFacts } from "@erpx/legal-server/public/pms-rollout-facts";
import { pmsRolloutReleaseGuards } from "@erpx/platform-administration-server/public/pms-rollout-guards";
