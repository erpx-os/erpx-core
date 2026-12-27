import 'server-only';
import { currentSession } from '@erpx/identity-access-server/public/authorization';
import type {
  NativeMaintenanceReadInput,
} from './native-maintenance';
import type {
  NativeMaintenanceDetail,
  NativeMaintenancePlan,
  NativeMaintenancePlanDetail,
  NativeMaintenanceWorkspace,
} from '../../lib/maintenance-view';

export function createNextNativeMaintenanceReader(
  read: (
    incoming: Pick<Headers, 'get'>,
    input: NativeMaintenanceReadInput,
    signal?: AbortSignal,
  ) => Promise<NativeMaintenanceWorkspace>,
) {
  return async (input: NativeMaintenanceReadInput, signal?: AbortSignal) =>
    read((await currentSession()).requestHeaders, input, signal);
}

export function createNextNativeMaintenanceDetailReader(
  detail: (
    incoming: Pick<Headers, 'get'>,
    input: NativeMaintenanceReadInput & { id: string },
    signal?: AbortSignal,
  ) => Promise<NativeMaintenanceDetail>,
) {
  return async (input: NativeMaintenanceReadInput & { id: string }, signal?: AbortSignal) =>
    detail((await currentSession()).requestHeaders, input, signal);
}

export function createNextNativeMaintenancePlanReader(
  plans: (
    incoming: Pick<Headers, 'get'>,
    input: NativeMaintenanceReadInput,
    signal?: AbortSignal,
  ) => Promise<NativeMaintenancePlan[]>,
) {
  return async (input: NativeMaintenanceReadInput, signal?: AbortSignal) =>
    plans((await currentSession()).requestHeaders, input, signal);
}

export function createNextNativeMaintenancePlanDetailReader(
  detail: (
    incoming: Pick<Headers, 'get'>,
    input: NativeMaintenanceReadInput & { id: string },
    signal?: AbortSignal,
  ) => Promise<NativeMaintenancePlanDetail>,
) {
  return async (input: NativeMaintenanceReadInput & { id: string }, signal?: AbortSignal) =>
    detail((await currentSession()).requestHeaders, input, signal);
}
