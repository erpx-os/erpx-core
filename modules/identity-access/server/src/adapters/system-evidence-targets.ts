import "server-only";
import type { PoolClient } from "pg";
import type { SystemEvidenceTarget } from "@erpx/platform-administration-server/public/system-evidence-contract";
import { executeNativeQuery } from "@erpx/platform-runtime-server/public/native-plan";
import { planIdentityControlRead } from "./native-control-read-plan";
const lockKinds = { iam_review: 'pc_system_evidence_lock_iam_review', iam_migration: 'pc_system_evidence_lock_iam_migration', people_provision_operation: 'pc_system_evidence_lock_people_provision_operation' } as const;
const updateKinds = { iam_review: 'pc_system_evidence_update_iam_review', iam_migration: 'pc_system_evidence_update_iam_migration', people_provision_operation: 'pc_system_evidence_update_people_provision_operation' } as const;
export async function lockSystemEvidenceTarget(client: PoolClient, target: SystemEvidenceTarget, id: string, companyId: string) { return (await executeNativeQuery<{ rows: { version: number; status: string }[] }>(client, await planIdentityControlRead(lockKinds[target], [id, companyId]))).rows[0] ?? null; }
export async function advanceSystemEvidenceTarget(client: PoolClient, target: SystemEvidenceTarget, id: string, companyId: string, now?: number) { await executeNativeQuery(client, await planIdentityControlRead(updateKinds[target], target === "people_provision_operation" ? [id, companyId, now] : [id, companyId])); }
