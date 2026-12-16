// Shared fail-closed classification for the native Legal portal ports:
// typed 5xx and native-plan/taxonomy plain errors are owner-port failures;
// business denials keep their product handling.
const PORT = /TRANSACTION_REQUIRED|UNAVAILABLE|FILES_REQUIRED|REPOSITORY_MISMATCH|UPLOAD_CONTEXT_REQUIRED|SESSION_PREFERENCE_(?:CONFIG(?:URATION)?_INVALID|FAILED)|READ_PLAN_INVALID|LOCK_PLAN_INVALID|CONFIG(?:URATION)?_INVALID/;
const FILE_UNAVAILABLE = "FILE_UNAVAILABLE";
export function unavailable(
  code = "LEGAL_PORTAL_NATIVE_UNAVAILABLE",
  message = "The native Legal portal service is unavailable.",
) {
  return Response.json(
    { error: { code, message } },
    { status: 503, headers: { "Cache-Control": "private, no-store" } },
  );
}
export function portFailure(e: unknown) {
  const x = e as { code?: unknown; status?: unknown };
  const text = `${typeof x?.code === "string" ? x.code.slice(0, 128) : ""} ${e instanceof Error ? e.message.slice(0, 8192) : ""}`;
  const s = typeof x?.status === "number" ? x.status : undefined;
  return (s !== undefined && Number.isFinite(s) && s >= 500) || (s === undefined && PORT.test(text));
}
// Shared route wrapper: every owner-port 5xx and portFailure throw
// normalizes to unavailable(); on503/onError may keep an audited denial.
export function bind<C>(
  handler: (req: Request, ctx: C) => Promise<Response>,
  opts: {
    on503?: (res: Response) => Promise<Response | null>;
    onError?: (e: unknown) => Response | null;
  } = {},
): (req: Request, ctx: C) => Promise<Response> {
  return async (req, ctx) => {
    try {
      const res = await handler(req, ctx);
      if (res.status >= 500) {
        const alt = res.status === 503 ? await opts.on503?.(res) : null;
        if (alt) return alt;
        void res.body?.cancel().catch(() => undefined);
        return unavailable();
      }
      return res;
    } catch (e) {
      const alt = opts.onError?.(e);
      if (alt) return alt;
      if (portFailure(e)) return unavailable();
      throw e;
    }
  };
}
// FILE_UNAVAILABLE is the audited Files denial (denied access event committed
// by the owner read): keep its precise fixed-message 503, never echo the body.
// Bounded direct read (no clone: cancelling a tee branch can stall in Node);
// one 5s deadline races every read and caps the probe at 8192 bytes.
async function audited(res: Response) {
  const reader = res.body?.getReader();
  if (!reader) return false;
  let t: ReturnType<typeof setTimeout> | undefined;
  const deadline = new Promise<never>((_, rej) => { t = setTimeout(() => rej(new Error("audited body timeout")), 5000); });
  try {
    const dec = new TextDecoder(); let text = ""; let n = 0;
    for (;;) {
      const { done, value } = await Promise.race([reader.read(), deadline]);
      if (done) break;
      if ((n += value.byteLength) > 8192) return false;
      text += dec.decode(value, { stream: true });
    }
    return (JSON.parse(text + dec.decode()) as { error?: { code?: unknown } })?.error?.code === FILE_UNAVAILABLE;
  } catch { return false; }
  finally {
    if (t) clearTimeout(t);
    void reader.cancel().catch(() => undefined);
    try { reader.releaseLock(); } catch { void 0; }
  }
}
const denied = () => unavailable(FILE_UNAVAILABLE, "The private file is temporarily unavailable.");
export const fileBind = <C>(handler: (req: Request, ctx: C) => Promise<Response>) =>
  bind(handler, {
    on503: async (res) => ((await audited(res)) ? denied() : null),
    onError: (e) => ((e as { code?: unknown })?.code === FILE_UNAVAILABLE ? denied() : null),
  });
