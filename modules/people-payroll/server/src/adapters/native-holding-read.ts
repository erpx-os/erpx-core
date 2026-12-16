import "server-only";
import { request, type IncomingMessage } from "node:http";
import { z } from "zod";
import { allowedPrivateLoopbackPort } from "@erpx/platform-contracts/private-loopback";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";

type HoldingRead = {
  resource: string;
  endpoint: string | undefined;
  query?: URLSearchParams;
  maxBytes?: number;
  unavailable: () => ApiError;
};

const errorEnvelope = z.strictObject({
  error: z.strictObject({
    code: z.string().regex(/^[A-Z0-9_]{1,120}$/),
    message: z.string().min(1).max(500),
  }),
});

function nativeBase({ endpoint, unavailable }: HoldingRead): URL {
  const production = process.env.NODE_ENV === "production";
  const raw = endpoint ?? (production ? undefined : process.env.ERPX_DEV_NATIVE_API);
  if (!raw) throw unavailable();

  let base: URL;
  try { base = new URL(raw); }
  catch { throw unavailable(); }
  if (base.protocol !== "http:" || !["127.0.0.1", "[::1]"].includes(base.hostname)
    || !allowedPrivateLoopbackPort(Number(base.port), production && endpoint !== undefined)
    || base.username || base.password || base.pathname !== "/" || base.search || base.hash)
    throw unavailable();
  return base;
}

async function readJson(response: IncomingMessage, { maxBytes = Infinity, unavailable }: HoldingRead): Promise<unknown> {
  if (response.headers["content-type"]?.split(";")[0]?.trim() !== "application/json"
    || Number(response.headers["content-length"]) > maxBytes) {
    response.destroy();
    throw unavailable();
  }
  const chunks: Buffer[] = [];
  let bytes = 0;
  for await (const chunk of response) {
    bytes += chunk.length;
    if (bytes > maxBytes) throw unavailable();
    chunks.push(chunk);
  }
  return JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(Buffer.concat(chunks)));
}

function readResponse(url: URL, headers: Record<string, string>, options: HoldingRead): Promise<{ status: number; body: unknown }> {
  return new Promise((resolve, reject) => {
    const upstream = request(url, { method: "GET", headers, signal: AbortSignal.timeout(5000) }, response => {
      const status = response.statusCode ?? 503;
      void readJson(response, options).then(body => resolve({ status, body }), reject);
    });
    upstream.once("error", reject);
    upstream.end();
  });
}

/** Forward the original product session and the selected role already resolved for this page. */
export async function readNativeHoldingJson(
  actor: WorkContext, incoming: Pick<Headers, "get">, options: HoldingRead,
): Promise<unknown> {
  const host = incoming.get("host");
  const cookie = incoming.get("cookie");
  const authority = actor.authority;
  const { unavailable } = options;
  if (!host || !/^[a-z\d][a-z\d.-]{0,252}(?::\d{1,5})?$/i.test(host)
    || !cookie || Buffer.byteLength(cookie) > 8192 || !authority)
    throw unavailable();

  const scope = actor.scope;
  const headers: Record<string, string> = {
    host, cookie, accept: "application/json", "cache-control": "no-cache",
    "x-erpx-context-company": actor.companyId,
    "x-erpx-context-assignment": actor.assignmentId,
    "x-erpx-context-revision": String(authority.revision),
    "x-erpx-context-assignment-version": String(authority.assignmentVersion),
  };
  if (scope.kind !== "holding" && scope.branchSlug) headers["x-erpx-workspace-branch"] = scope.branchSlug;
  if (scope.kind === "department") headers["x-erpx-workspace-department"] = scope.departmentSlug;
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/${options.resource}`, nativeBase(options));
  url.search = options.query?.toString() ?? "";

  let response: Awaited<ReturnType<typeof readResponse>>;
  try { response = await readResponse(url, headers, options); }
  catch { throw unavailable(); }
  if (response.status >= 400 && response.status < 600) {
    const rejected = errorEnvelope.safeParse(response.body);
    if (rejected.success) throw new ApiError(response.status, rejected.data.error.code, rejected.data.error.message);
  }
  if (response.status !== 200) throw unavailable();
  return response.body;
}
