import { AsyncLocalStorage } from "node:async_hooks";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { fixtureNativeSession } from "./expense-fixture";

type Holder = Record<string, unknown>;
const holder = globalThis as Holder;
const als = (holder.__erpxNativeSessionAls ??= new AsyncLocalStorage<Headers>()) as AsyncLocalStorage<Headers>;

function fail(message: string): never {
  const error = new Error(message) as Error & { status: number; code: string };
  error.status = 409;
  error.code = "NATIVE_SESSION_ACTOR_MISMATCH";
  throw error;
}

export async function richSessionActor(actor: WorkContext): Promise<{ actor: WorkContext; headers: Headers }> {
  if (!actor?.userId || !actor.companyId || !actor.holdingId || !actor.assignmentId) {
    fail("The selected native session actor is incomplete.");
  }
  const session = await fixtureNativeSession(actor);
  if (session.assignmentId !== actor.assignmentId) {
    fail("The minted native session assignment does not match the selected actor.");
  }
  if (!session.host) fail("The minted native session host is unavailable.");
  return {
    headers: new Headers({ host: session.host, cookie: session.cookie }),
    actor: {
      ...actor,
      authority: {
        sessionId: session.sessionId ?? actor.authority?.sessionId,
        revision: session.revision,
        assignmentVersion: session.assignmentVersion,
      },
    } as unknown as WorkContext,
  };
}

export function withSessionActor<F extends (...args: any[]) => unknown>(fn: F, actorIndex = 0): F {
  return (async (...args: any[]) => {
    const { actor, headers } = await richSessionActor(args[actorIndex] as WorkContext);
    args[actorIndex] = actor;
    return als.run(headers, () => fn(...args));
  }) as F;
}
