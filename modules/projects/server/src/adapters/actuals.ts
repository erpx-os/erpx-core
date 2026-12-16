import 'server-only';
import { headers } from 'next/headers';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {
    nativeProjectCostSources,
    readSelectedProjectCostAllocations,
    readSelectedProjectWorkLogs,
} from './native-lane-27/client';

export async function listProjectWorkLogs(_db: SqlDatabase, actor: WorkContext, projectId: string) {
    return readSelectedProjectWorkLogs(actor, projectId, await headers());
}

export async function listProjectCostAllocations(actor: WorkContext, projectId: string) {
    return readSelectedProjectCostAllocations(actor, projectId, await headers());
}

export async function listProjectCostSources(actor: WorkContext, projectId: string) {
    return nativeProjectCostSources(actor, projectId);
}
