import { accessSync, constants } from "node:fs";
import { copyFile, mkdir } from "node:fs/promises";
import { resolve } from "node:path";
import { pinnedNode } from "./app-task";
import { scannerChildEnvironment } from "./scanner-environment";

// Use the production Node HTTPS implementation, including verified DNS pinning.
const node = pinnedNode();
const root = resolve(import.meta.dirname, "../..");
const manifest = resolve(process.env.ERPX_JOBS_DATABASE_MANIFEST ?? ".runtime/local-test/config/databases-jobs.json");
const candidates = [
  process.env.ERPX_NATIVE_SERVER_BIN,
  resolve("target/debug/erpx-server"),
  "/run/erpx-native/bin/erpx-server",
].filter((value): value is string => Boolean(value));
const native = candidates.find(value => { try { accessSync(value, constants.X_OK); return true; } catch { return false; } });
if (!native) throw new Error("DEV_JOBS_NATIVE_BINARY_REQUIRED");
const outdir = resolve(".scratch/dev/worker");
await mkdir(outdir, { recursive: true });
const bundle = await Bun.build({
  entrypoints: [resolve("scripts/local/jobs.ts")], outdir,
  target: "node", format: "esm", conditions: ["react-server"],
  external: ["pg"], naming: "jobs.mjs",
  // Match Next's server-layer alias: its public navigation entry includes the
  // client AppRouterContext, which cannot initialize with react-server React.
  plugins: [{
    name: "next-server-navigation",
    setup(build) {
      build.onResolve({ filter: /^next\/navigation$/ }, () => ({
        path: resolve("node_modules/next/dist/client/components/navigation.react-server.js"),
      }));
    },
  }],
});
if (!bundle.success) throw new Error("DEV_JOBS_BUILD_FAILED");
// native-command-assertion-sql.json was retired by workflow fam4 (5f12933edc):
// assertions plan natively now, so no contract file travels with the bundle.
const child = Bun.spawn([node, resolve(outdir, "jobs.mjs")], {
  stdout: "inherit", stderr: "inherit", stdin: "ignore",
  env: {
    ...scannerChildEnvironment(root, process.env),
    ERPX_PROCESS_ROLE: "jobs",
    ERPX_DATABASE_MANIFEST: manifest,
    ERPX_NATIVE_SERVER_BIN: native,
  },
});
for (const signal of ["SIGINT", "SIGTERM"] as const)
  process.on(signal, () => child.kill(signal));
process.exitCode = await child.exited;
