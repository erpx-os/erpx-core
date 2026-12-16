import { execFile } from 'node:child_process';
import { isAbsolute } from 'node:path';
import { promisify } from 'node:util';
import { runtimeResourcePath } from "@erpx/platform-runtime-server/adapters/runtime/resources";

const execDispatch = promisify(execFile);

class NativeLegalMutationError extends Error {
  readonly code: string;
  constructor(code: string) {
    super(code);
    this.name = 'NativeLegalMutationError';
    this.code = code;
  }
}

/**
 * Fail-closed native client for the runtime-mutation assertion
 * (`legal_rd_runtime_mutation` dispatch kind). The Rust serializable unit
 * owns the Files advisory lock, pending-owner probes and Legal-hold probes;
 * this transport only supplies the reviewed private dispatch configuration
 * and passes the native business code through unchanged. A missing or
 * relative configuration, a transport failure, or a malformed reply refuses
 * the mutation: there is no TypeScript assertion fallback.
 */
export async function assertNativeLegalRuntimeMutation(holdingId: string, keys: string[]): Promise<void> {
  if (!holdingId || holdingId.length > 200 || !Array.isArray(keys) ||
      keys.some(key => typeof key !== 'string' || !key || key.length > 4096 || /[,\r\n\0]/.test(key)))
    throw new NativeLegalMutationError('LEGAL_RUNTIME_MUTATION_INVALID');
  const bin = process.env.ERPX_LEGAL_DESTRUCTION_DISPATCH_BIN ?? runtimeResourcePath("bin/erpx-server");
  const config = process.env.ERPX_LEGAL_DESTRUCTION_RUNTIME_CONFIG;
  if (!isAbsolute(bin) || !config || !isAbsolute(config))
    throw new NativeLegalMutationError('LEGAL_RUNTIME_MUTATION_DISPATCH_UNAVAILABLE');
  let stdout: string;
  try {
    ({ stdout } = await execDispatch(bin, ["legal-destruction-dispatch", "--once", "--runtime-config", config, "--kind", "legal_rd_runtime_mutation", "--company", "", "--item", "", "--destruction", "", "--keys", keys.join(","), "--holding", holdingId], { timeout: 30000, maxBuffer: 4 * 1024 * 1024 }));
  } catch (error) {
    const code = String((error as { stderr?: unknown })?.stderr ?? "").trim().split(/\s+/).pop();
    throw new NativeLegalMutationError(code && /^[A-Z][A-Z0-9_]+$/.test(code) ? code : 'LEGAL_RUNTIME_MUTATION_DISPATCH_FAILED');
  }
  let value: { holdings?: { holdingId?: unknown; result?: { asserted?: unknown } }[] };
  try { value = JSON.parse(stdout); } catch { throw new NativeLegalMutationError('LEGAL_RUNTIME_MUTATION_DISPATCH_FAILED'); }
  const holding = value.holdings?.[0];
  if (!holding || value.holdings?.length !== 1 || holding.holdingId !== holdingId || holding.result?.asserted !== true)
    throw new NativeLegalMutationError('LEGAL_RUNTIME_MUTATION_DISPATCH_FAILED');
}
