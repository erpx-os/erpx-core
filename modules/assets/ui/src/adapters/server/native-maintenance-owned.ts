import 'server-only';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type {
  MaintenanceDetailView,
  MaintenanceWorkspaceView,
  PreventivePlanDetailView,
  PreventivePlanListView,
} from '../../lib/maintenance-view';
import {
  nativeMaintenanceDetail,
  nativeMaintenanceFailure,
  nativeMaintenancePlanDetail,
  nativeMaintenancePlans,
  nativeMaintenanceWorkspace,
} from './native-maintenance-page';
import { NativeMaintenanceError } from './native-maintenance';

function ownedFailure(error: unknown): never {
  if (error instanceof NativeMaintenanceError && error.status === 503 &&
      (error.code === 'PACKAGE_ENFORCEMENT_CONFIGURATION' || error.code === 'PACKAGE_ENFORCEMENT_ENVIRONMENT')) {
    throw new ApiError(error.status, error.code, error.message);
  }
  const failure = nativeMaintenanceFailure(error);
  if (failure) throw new ApiError(failure.status, failure.code, failure.message);
  throw error;
}

export async function ownedMaintenanceWorkspace(actor: WorkContext, holdingSlug: string) {
  try {
    return await nativeMaintenanceWorkspace(actor, holdingSlug) as MaintenanceWorkspaceView | undefined;
  } catch (error) {
    ownedFailure(error);
  }
}

export async function ownedMaintenanceDetail(actor: WorkContext, holdingSlug: string, id: string) {
  try {
    return await nativeMaintenanceDetail(actor, holdingSlug, id) as MaintenanceDetailView | undefined;
  } catch (error) {
    ownedFailure(error);
  }
}

export async function ownedMaintenancePlans(actor: WorkContext, holdingSlug: string) {
  try {
    return await nativeMaintenancePlans(actor, holdingSlug) as PreventivePlanListView | undefined;
  } catch (error) {
    ownedFailure(error);
  }
}

export async function ownedMaintenancePlanDetail(actor: WorkContext, holdingSlug: string, id: string) {
  try {
    return await nativeMaintenancePlanDetail(actor, holdingSlug, id) as PreventivePlanDetailView | undefined;
  } catch (error) {
    ownedFailure(error);
  }
}
