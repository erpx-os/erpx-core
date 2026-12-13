import { nativeOwnerWrite } from './native-owner-write';
import {nativeAgentGuard,nativeAgentReadAll,nativeAgentReadFirst} from './native-agent-read';
import 'server-only';
import { aiGatewayBootstrapSources } from '@erpx/manage-erpx-server/public/ai-gateway-sources';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import type { StaffActor } from '@erpx/operations-server/public/staff-policy';
import { companyAuthority } from '@erpx/operations-server/public/staff-policy';
import type { BetaEnvironment } from '@erpx/manage-erpx-server/public/beta-config';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import {
  openAiKey,
  type AiEndpoint,
} from '@erpx/agent-server/adapters/ai-transport';
import {
  isThaiHotelAiMockEnabled,
  thaiHotelAiMockId,
} from '@erpx/platform-runtime-server/public/simulation-only-adapters';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import type {
  AiConnectionView,
  AiProviderOverview,
  AiProviderSnapshot,
  Connection,
  Revision,
  Selection,
} from '@erpx/agent-server/domain/providers';
import type { AiEndpoint as CoreEndpoint } from '@erpx/agent-server/domain/transport';

const roles = ['holding_owner', 'it_admin'];

async function exposed<T>(action: () => Promise<T>): Promise<T> {
  try {
    return await action();
  } catch (error) {
    if (error instanceof BusinessRuleError)
      throw new ApiError(error.status, error.code, error.message);
    throw error;
  }
}
function exposedSync<T>(action: () => T): T {
  try {
    return action();
  } catch (error) {
    if (error instanceof BusinessRuleError)
      throw new ApiError(error.status, error.code, error.message);
    throw error;
  }
}
function nativeEndpoint(db: SqlDatabase, endpoint: CoreEndpoint): AiEndpoint {
  const { gateway, ...rest } = endpoint;
  return gateway ? { ...rest, gateway: { ...gateway, db } } : rest;
}
async function requireAiAdmin(db: SqlDatabase, actor: StaffActor) {
  if (!(await companyAuthority(db, actor, roles)))
    throw new BusinessRuleError(
      403,
      'AI_ADMIN_REQUIRED',
      'A company owner or IT administrator is required.',
    );
}
async function connection(db: SqlDatabase, companyId: string, id: string) {
  const row = await nativeAgentReadFirst<Connection>('ag_rd_ai_connection', [id, companyId], db);
  if (!row)
    throw new BusinessRuleError(
      404,
      'AI_CONNECTION_NOT_FOUND',
      'AI connection not found in this company.',
    );
  return row;
}
async function revision(
  db: SqlDatabase,
  row: Connection,
  active = false,
) {
  const result = await nativeAgentReadFirst<Revision>('ag_rd_ai_connection_revision', [row.id, active ? row.active_revision : row.draft_revision], db);
  if (!result)
    throw new BusinessRuleError(
      409,
      'AI_REVISION_UNAVAILABLE',
      'This connection has no usable configuration revision.',
    );
  return result;
}
async function currentSelection(db: SqlDatabase, companyId: string) {
  return nativeAgentReadFirst<Selection>('ag_rd_ai_company_settings', [companyId], db);
}
/**
 * Full retained Administration overview read. The feature-admin route reads
 * this payload from the native owner; in-process presentation and workspace
 * assistant callers retain the same shape here.
 */
export async function aiProviderOverview(
  db: SqlDatabase,
  actor: StaffActor,
  env: BetaEnvironment,
): Promise<AiProviderOverview> {
  return exposed(async () => {
    await requireAiAdmin(db, actor);
    const rows = (await nativeAgentReadAll<Connection>('ag_rd_ai_connections', [actor.companyId], db)).results;
    const connections: AiConnectionView[] = [];
    for (const row of rows) {
      const rev = await revision(db, row);
      const { credential_json, ...safe } = rev;
      const active = row.active_revision ? await revision(db, row, true) : null;
      connections.push({
        ...row,
        ...safe,
        hasKey: !!credential_json,
        active: active
          ? {
              base_url: active.base_url,
              text_protocol: active.text_protocol,
              image_protocol: active.image_protocol,
              text_model: active.text_model,
              image_model: active.image_model,
            }
          : null,
      });
    }
    const selection = (await currentSelection(db, actor.companyId)) ?? {
      company_id: actor.companyId,
      version: 0,
      mode: process.env.NODE_ENV === 'production' ? 'disabled' : 'deployment',
      text_connection_id: null,
      image_connection_id: null,
      image_mode: 'default',
      home_ai_name: 'AI',
    };
    const usage = (await nativeAgentReadAll<AiProviderOverview['usage'][number]>('ag_rd_ai_provider_usage', [actor.companyId, Date.now() - 30 * 86400000], db)).results;
    return {
      connections,
      selection,
      deploymentAvailable: Boolean(env.AI_BASE_URL && env.AI_MODEL && env.AI_API_KEY),
      keyStorageReady: Boolean(env.AI_CREDENTIAL_KEYS),
      usage,
    };
  });
}
async function gatewayEndpoint(
  db: SqlDatabase,
  companyId: string,
  target: CoreEndpoint,
  connectionId: string | null,
  holdingId?: string,
): Promise<CoreEndpoint> {
  const holding = await aiGatewayBootstrapSources(db).binding();
  if (holding && holdingId && holding.holding_id !== holdingId)
    throw new BusinessRuleError(
      403,
      'AI_GATEWAY_SCOPE',
      'The AI billing scope does not match this Holding.',
    );
  const scopedHoldingId = holdingId ?? holding?.holding_id;
  if (!scopedHoldingId)
    throw new BusinessRuleError(
      503,
      'AI_GATEWAY_SCOPE',
      "The Holding's AI billing scope is unavailable.",
    );
  return {
    ...target,
    gateway: {
      holdingId: scopedHoldingId,
      companyId,
      branchId: null,
      connectionId,
      fundingSource: connectionId ? 'byok' : 'erpx',
      feature: '',
      requestId: '',
    },
  };
}
async function endpoint(
  env: BetaEnvironment,
  companyId: string,
  row: Connection,
  rev: Revision,
  kind: 'text' | 'image',
): Promise<CoreEndpoint> {
  if (rev.auth_mode === 'bearer' && !rev.credential_json)
    throw new BusinessRuleError(
      422,
      'AI_KEY_REQUIRED',
      'Enter an API key before testing this Bearer connection.',
    );
  return {
    baseUrl: rev.base_url,
    protocol: kind === 'image' ? rev.image_protocol : rev.text_protocol,
    apiKey:
      rev.auth_mode === 'bearer' && rev.credential_json
        ? await openAiKey(env, companyId, row.id, rev.credential_json)
        : null,
    model: kind === 'image' ? (rev.image_model ?? rev.text_model) : rev.text_model,
  };
}
export async function resolveAiProvider(
  db: SqlDatabase,
  companyId: string,
  env: BetaEnvironment,
  kind: 'text' | 'image',
  holdingSlug?: string,
  holdingId?: string,
) {
  const result = await exposed(async () => {
    const settings = await currentSelection(db, companyId);
    if (isThaiHotelAiMockEnabled(holdingSlug)) {
      if (
        settings?.mode === 'disabled' ||
        (kind === 'image' && settings?.image_mode === 'disabled')
      )
        throw new BusinessRuleError(
          503,
          'AI_DISABLED',
          'AI is disabled for this capability. Continue manually.',
        );
      return {
        endpoint: {
          baseUrl: 'simulation://thai-hotel-v1',
          model: thaiHotelAiMockId,
          apiKey: null,
        },
        snapshot: {
          companyId,
          connectionId: null,
          revision: 1,
          settingsVersion: settings?.version ?? 0,
          model: thaiHotelAiMockId,
          kind,
          deploymentDigest: `simulation:${thaiHotelAiMockId}`,
        } satisfies AiProviderSnapshot,
      };
    }
    if (
      process.env.NODE_ENV === 'production' &&
      (!settings || settings.mode === 'disabled')
    )
      throw new BusinessRuleError(
        503,
        'AI_PILOT_OPT_IN_REQUIRED',
        'AI is not enabled for this company. Continue manually or ask an administrator to enable a provider.',
      );
    if (
      settings?.mode === 'disabled' ||
      (kind === 'image' && settings?.image_mode === 'disabled')
    )
      throw new BusinessRuleError(
        503,
        'AI_DISABLED',
        'AI is disabled for this capability. Continue manually.',
      );
    if (!settings || settings.mode === 'deployment') {
      if (!env.AI_BASE_URL || !env.AI_MODEL || !env.AI_API_KEY)
        throw new BusinessRuleError(
          503,
          'AI_UNAVAILABLE',
          'No AI connection is configured. Continue manually or ask an owner or IT administrator to configure AI providers.',
        );
      if (kind === 'image')
        throw new BusinessRuleError(
          503,
          'AI_IMAGE_TEST_REQUIRED',
          'Configure and test an image model in AI providers to read documents.',
        );
      return {
        endpoint: await gatewayEndpoint(
          db,
          companyId,
          {
            baseUrl: env.AI_BASE_URL,
            model: env.AI_MODEL,
            apiKey: env.AI_API_KEY,
          },
          null,
          holdingId,
        ),
        snapshot: {
          companyId,
          connectionId: null,
          revision: 0,
          settingsVersion: settings?.version ?? 0,
          model: env.AI_MODEL,
          kind,
          deploymentDigest: await sha256(
            `${env.AI_BASE_URL}:${env.AI_MODEL}:${env.AI_API_KEY}`,
          ),
        } satisfies AiProviderSnapshot,
      };
    }
    const id =
      kind === 'image' && settings.image_mode === 'custom'
        ? settings.image_connection_id
        : settings.text_connection_id;
    if (!id)
      throw new BusinessRuleError(
        503,
        'AI_UNAVAILABLE',
        'Choose an AI connection in Administration.',
      );
    const row = await connection(db, companyId, id);
    const rev = await revision(db, row, true);
    if (
      row.disabled ||
      !rev.text_verified ||
      (kind === 'image' && !rev.image_verified)
    )
      throw new BusinessRuleError(
        503,
        'AI_CAPABILITY_UNAVAILABLE',
        'The selected connection is disabled or has not passed the required capability test.',
      );
    const target = await endpoint(env, companyId, row, rev, kind);
    return {
      endpoint: await gatewayEndpoint(db, companyId, target, id, holdingId),
      snapshot: {
        companyId,
        connectionId: id,
        revision: rev.revision,
        settingsVersion: settings.version,
        model: target.model,
        kind,
      } satisfies AiProviderSnapshot,
    };
  });
  return { ...result, endpoint: nativeEndpoint(db, result.endpoint) };
}
export function aiSnapshotGuard(
  db: SqlDatabase,
  key: string,
  snapshot: AiProviderSnapshot,
  label = 'ai-provider-revision',
) {
  return exposedSync(() => {
    const simulationSnapshot =
      snapshot.deploymentDigest?.startsWith('simulation:') ?? false;
    const kind = snapshot.connectionId
      ? 'ag_guard_ai_snapshot_byok'
      : simulationSnapshot
        ? 'ag_guard_ai_snapshot_settings'
        : 'ag_guard_ai_snapshot_deployment';
    const values = [
      snapshot.companyId,
      snapshot.settingsVersion,
      ...(snapshot.connectionId
        ? [snapshot.connectionId, snapshot.companyId, snapshot.revision, snapshot.kind]
        : simulationSnapshot
          ? []
          : [snapshot.companyId]),
    ];
    return nativeAgentGuard(kind, key, label, values, db, snapshot.companyId);
  });
}
export async function aiUsageStatement(
  db: SqlDatabase,
  id: string,
  snapshot: AiProviderSnapshot,
  feature: string,
  status: 'succeeded' | 'failed',
  inputTokens = 0,
  outputTokens = 0,
  branchId: string | null = null,
) {
  const fundingSource = snapshot.deploymentDigest?.startsWith('simulation:')
    ? 'simulation'
    : snapshot.connectionId
      ? 'byok'
      : snapshot.deploymentDigest
        ? 'erpx'
        : 'unknown';
  return nativeOwnerWrite('ag_provider_usage_insert',[
    id,snapshot.companyId,snapshot.connectionId,snapshot.revision,snapshot.model,feature,status,
    inputTokens,outputTokens,Date.now(),branchId,fundingSource,
  ],`ag-usage:${id}`,{companyId:snapshot.companyId},db);
}

