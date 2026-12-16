import 'server-only';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import type { PoolClient, QueryResult } from 'pg';
import type { PostgresDatabase } from '@erpx/platform-runtime-server/public/runtime/postgres';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { IamActor } from '@erpx/identity-access-server/domain/iam-actor';
import { assertCompanyScope } from '@erpx/identity-access-server/adapters/iam-context';
import { createHash } from 'node:crypto';
import { validateObjectTarget } from '@erpx/identity-access-server/public/directory-provider';
import { createDirectoryOperations, type OperationTransaction } from '@erpx/identity-access-server/application/directory-operations';
import type { ConnectionRow } from '@erpx/identity-access-server/domain/directories';
import type { IdentityLinkFact, LifecycleFact, PositionFact, State } from '@erpx/identity-access-server/domain/directory-operations';
import type { DirectoryChangeInput } from '@erpx/identity-access-ui/lib/directory-operations';
import { executeNativeAll, executeNativeQuery } from '@erpx/platform-runtime-server/public/native-plan';
import {planIdentityControlRead} from './native-control-read-plan';

const exec = promisify(execFile);

function readOnly(): never {
  throw new ApiError(
    503,
    'NATIVE_DIRECTORY_OPERATION_REQUIRED',
    'Directory operation writes use the native command service.',
  );
}

/**
 * Read-only Directory preview engine retained for the People Payroll
 * provisioning transaction, which must evaluate the exact directory impact
 * inside its own unit. Every writer is native; the port stubs below are
 * unreachable from `prepareDirectoryPreview`.
 */
function operationTx(c: PoolClient): OperationTransaction {
  const tx: OperationTransaction = {
    connection: async ({ id, actor }) => {
      const plan = await planIdentityControlRead('pc_directory_preview_connection', [id, actor.companyId]);
      return (await executeNativeQuery<QueryResult<ConnectionRow>>(c, plan)).rows[0] ?? null;
    },
    recordInventory: readOnly,
    lockState: async ({ row }) => {
      const plan = await planIdentityControlRead('pc_directory_state_lock', [row.id]);
      return (await executeNativeQuery<QueryResult<State>>(c, plan)).rows[0] ?? null;
    },
    ownedAttribute: readOnly,
    configureState: readOnly,
    state: async ({ row }) => {
      const plan = await planIdentityControlRead('pc_directory_state', [row.id]);
      return (await executeNativeQuery<QueryResult<State>>(c, plan)).rows[0] ?? null;
    },
    identityLinks: async ({ row, ids }) => {
      const plan = await planIdentityControlRead('pc_directory_identity_links', [row.config.authority, JSON.stringify(ids)]);
      return (await executeNativeQuery<QueryResult<IdentityLinkFact>>(c, plan)).rows;
    },
    lifecycle: async ({ action, actor, observedNow }) => {
      const plan = await planIdentityControlRead('pc_directory_preview_lifecycle', [action.caseId, actor.companyId, observedNow]);
      return (await executeNativeQuery<QueryResult<LifecycleFact>>(c, plan)).rows[0] ?? null;
    },
    verifiedLifecycleAccount: async ({ row, action, actor, lifecycle }) => {
      const plan = await planIdentityControlRead('pc_directory_preview_verified_account', [row.id, action.objectId, actor.companyId, lifecycle.person_id]);
      return (await executeNativeQuery<QueryResult<Record<string, unknown>>>(c, plan)).rowCount;
    },
    relatedConnections: async ({ row }) => {
      const plan = await planIdentityControlRead('pc_directory_preview_related_connections', [row.config.authority]);
      return (await executeNativeQuery<QueryResult<{ id: string; company_id: string }>>(c, plan)).rows;
    },
    affectedPositions: async ({ relatedConnections, ids }) => {
      const plan = await planIdentityControlRead('pc_directory_affected_positions', [JSON.stringify(relatedConnections.map((r) => r.id)), JSON.stringify(ids)]);
      return (await executeNativeQuery<QueryResult<PositionFact>>(c, plan)).rows;
    },
    companyNames: async ({ companyIds }) => {
      const plan = await planIdentityControlRead('pc_directory_company_names', [JSON.stringify(companyIds)]);
      return (await executeNativeQuery<QueryResult<{ id: string; name: string }>>(c, plan)).rows;
    },
    protectedAccount: async ({ i, observedNow, actor }) => {
      const plan = await planIdentityControlRead('pc_directory_preview_protected_account', [i.user_id, i.company_id, observedNow, actor.userId]);
      return (await executeNativeQuery<QueryResult<{ protected: boolean; self: boolean }>>(c, plan)).rows[0] ?? null;
    },
    affectedPeople: async ({ identities, positionRows }) => {
      const plan = await planIdentityControlRead('pc_directory_affected_people', [
        JSON.stringify(identities.map((i) => i.user_id).filter(Boolean)),
        JSON.stringify(positionRows.map((p) => p.id)),
      ]);
      return (await executeNativeQuery<QueryResult<{ legal_name: string }>>(c, plan)).rows;
    },
    previewMembershipClaims: async ({ row, action }) => {
      const plan = await planIdentityControlRead('pc_directory_membership_claims', [row.id, action.objectId, JSON.stringify(action.memberIds)]);
      return (await executeNativeQuery<QueryResult<{ member_id: string; source_id: string }>>(c, plan)).rows;
    },
    directCompanyAuthority: readOnly,
    insertOperation: readOnly,
    lockPendingOperation: readOnly,
    beneficiaryIsReviewer: readOnly,
    reviewCompanyAuthority: readOnly,
    decideOperation: readOnly,
    resumeOperation: readOnly,
    resumeProvisioning: readOnly,
    cancelOperation: readOnly,
    cancelReview: readOnly,
    executableOperation: readOnly,
    provisioning: readOnly,
    currentPlacement: readOnly,
    stateForExecution: readOnly,
    executionAuthority: readOnly,
    currentDirectAuthority: readOnly,
    approvedReview: readOnly,
    currentReviewAuthority: readOnly,
    markRunning: readOnly,
    membershipSources: readOnly,
    provisioningSources: readOnly,
    completeOperation: readOnly,
    completionProvisioning: readOnly,
    recordPackageSource: readOnly,
    recordDirectSource: readOnly,
    recordVerificationAudit: readOnly,
    recordVerificationEvent: readOnly,
    failOperation: readOnly,
    recordCompletedStep: readOnly,
    finalize: async (run) => run(),
  };
  return tx;
}

function service() {
  return createDirectoryOperations({
    error: (...args) => new ApiError(...args),
    now: Date.now,
    id: () => {
      throw new ApiError(503, 'NATIVE_DIRECTORY_OPERATION_REQUIRED', 'Native identifiers are owned by the Rust service.');
    },
    hash: (value) => createHash('sha256').update(JSON.stringify(value)).digest('hex'),
    failureCode: (error) => (error instanceof ApiError ? error.code : 'DIRECTORY_UNAVAILABLE'),
    companyScope: assertCompanyScope,
    authorize: () => {},
    fresh: async () => {},
    inventory: readOnly,
    validateTarget: validateObjectTarget,
    apply: readOnly,
    command: readOnly,
    snapshot: readOnly,
    review: readOnly,
    withConnectionLock: readOnly,
    automationConnections: async () => [],
    automationJobs: async () => [],
    lifecycleCases: async () => [],
    dueOperations: async () => [],
  });
}

/**
 * Evaluate the exact directory impact inside the caller's transaction. This is
 * a read-only oracle for People Payroll provisioning; every command is native.
 */
export function prepareDirectoryPreview(
  c: PoolClient,
  actor: IamActor,
  input: DirectoryChangeInput,
) {
  return service().prepareDirectoryPreview(operationTx(c), actor, input);
}

/**
 * Run one bounded native Directory operation cycle for every Company that owns
 * directory work in this Holding database. The native worker owns the advisory
 * lock, provider effect and verification; this transport only names the
 * database manifest and Company.
 */
export async function drainDirectoryOperations(db: PostgresDatabase): Promise<void> {
  const binary = process.env.ERPX_NATIVE_SERVER_BIN;
  const manifest = process.env.ERPX_DATABASE_MANIFEST;
  if (!binary || !manifest)
    throw Object.assign(
      new Error('The native directory-operation worker is not configured.'),
      { code: 'NATIVE_DIRECTORY_OPERATION_WORKER_REQUIRED' },
    );
  const plan = await planIdentityControlRead('pc_directory_preview_companies', []);
  const companies = await executeNativeAll<{ company_id: string }>(db, plan);
  for (const row of companies.results ?? []) {
    if (!row.company_id) continue;
    let stdout: string;
    try {
      ({ stdout } = await exec(
        binary,
        [
          'directory-operation-worker',
          '--once',
          '--database-manifest',
          manifest,
          '--company',
          row.company_id,
        ],
        { timeout: 120_000, maxBuffer: 2 * 1024 * 1024, env: process.env, windowsHide: true },
      ));
    } catch {
      throw Object.assign(
        new Error('The native directory-operation worker did not complete.'),
        { code: 'NATIVE_DIRECTORY_OPERATION_WORKER_FAILED' },
      );
    }
    try {
      JSON.parse(stdout);
    } catch {
      throw Object.assign(
        new Error('The native directory-operation worker response is invalid.'),
        { code: 'NATIVE_DIRECTORY_OPERATION_WORKER_RESPONSE_INVALID' },
      );
    }
  }
}
