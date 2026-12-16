import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativePlatformLock } from "./native-platform-lock";
import { nativeReleaseGuard } from "./native-release-guard";
import artifact from "@erpx/platform-catalogue/release-artifact.json";
import type { PmsRolloutRelease } from "@erpx/pms-server/public/rollout-contracts";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { productionScope, legalProductionScope } from "@erpx/platform-catalogue/production-scope";
export function pmsRolloutReleaseGuards(db: SqlDatabase, key: string, actor: WorkContext, release: PmsRolloutRelease | null, scope: typeof productionScope.version | typeof legalProductionScope.version) {
    return release?.release ? [
        nativePlatformLock(db,scope===legalProductionScope.version?"pl_lock_legal_release_revision_share":"pl_lock_release_revision_share",[actor.companyId]),
        nativePlatformLock(db,"pl_lock_release_acceptance_share",[release.release.id]),
        nativeReleaseGuard(db, key, 'feature-release', scope===legalProductionScope.version?'pl_guard_pms_legal_feature_release':'pl_guard_pms_feature_release', [release.release.id, actor.companyId, release.release.version, scope, artifact.softwareVersion]),
        nativeReleaseGuard(db, key, 'feature-release-reviewers', scope===legalProductionScope.version?'pl_guard_pms_legal_feature_reviewers':'pl_guard_pms_feature_reviewers', [actor.companyId]),
    ] : [];
}
