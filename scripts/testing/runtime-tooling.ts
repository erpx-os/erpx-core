import { existsSync } from "node:fs";
import { join, resolve } from "node:path";
import { scannerEnvironment } from "../local/scanner-environment";

export function pinnedBunBinary(root: string, environment: NodeJS.ProcessEnv = process.env) {
  const local = join(root, ".runtime/bun-1.4.3/bun-darwin-aarch64/bun");
  return environment.ERPX_BUN_BIN ?? (existsSync(local) ? local : "bun");
}

export function pinnedNodeBinary(root: string, environment: NodeJS.ProcessEnv = process.env) {
  return resolve(environment.ERPX_NODE_BIN ?? join(root, ".runtime/node/node-v26.11.1-darwin-arm64/bin/node"));
}

export function attachmentToolEnvironment(root: string, environment: NodeJS.ProcessEnv = process.env) {
  return {
    ...scannerEnvironment(root, environment),
    ERPX_HEIF_CONVERT: environment.ERPX_HEIF_CONVERT ?? "/opt/homebrew/opt/libheif/bin/heif-convert",
    ERPX_HEIF_ENC: environment.ERPX_HEIF_ENC ?? "/opt/homebrew/opt/libheif/bin/heif-enc",
    ERPX_PDFTOPPM_BIN: environment.ERPX_PDFTOPPM_BIN ?? "/opt/homebrew/bin/pdftoppm",
    ERPX_FILES_PREVIEW_BIN:
      environment.ERPX_FILES_PREVIEW_BIN ?? join(root, "target/debug/erpx-render-preview"),
  };
}
