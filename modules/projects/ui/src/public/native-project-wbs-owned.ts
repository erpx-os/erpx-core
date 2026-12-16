import 'server-only';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import {
  nativeProjectWbs,
  nativeProjectsAvailable,
  nativeProjectsFailure,
  nativeProjectsPageContext,
  type NativeProjectWbs,
} from './native-project-wbs-page';

/** The owner handoff-view read shares the same fail-closed Projects transport
 * and is reached through this existing package export. */
export { ownedProjectHandoffs, type NativeProjectHandoffView } from './native-project-handoffs';

function ownedFailure(error: unknown): never {
  const failure = nativeProjectsFailure(error);
  if (failure) throw new ApiError(failure.status, failure.code, failure.message);
  throw error;
}

function unavailable(): never {
  throw new ApiError(
    503,
    'NATIVE_PROJECTS_UNAVAILABLE',
    'The native Projects service is unavailable.',
  );
}

export async function ownedProjectWbs(
  actor: WorkContext,
  holdingSlug: string,
  projectId: string,
): Promise<NativeProjectWbs | undefined> {
  if (!nativeProjectsAvailable()) return undefined;
  try {
    const data = await nativeProjectWbs(
      nativeProjectsPageContext(actor),
      holdingSlug,
      projectId,
    );
    if (!data) unavailable();
    return data;
  } catch (error) {
    ownedFailure(error);
  }
}
