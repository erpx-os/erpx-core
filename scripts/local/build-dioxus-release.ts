import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { constants, existsSync } from 'node:fs';
import { cp, mkdir, readFile, readdir, writeFile } from 'node:fs/promises';
import { join, resolve, sep } from 'node:path';

const root = resolve(import.meta.dirname, '../..');
const bundlePaths = ['platform/ui', 'platform/client', 'apps/launcher', 'products'];
const variants = {
  dom: ['build', '--release', '-p', 'erpx-launcher', '--platform', 'web', '--renderer', 'web', '--no-default-features', '--features', 'web', '--base-path', '/dom/'],
  blitz: ['build', '--release', '-p', 'erpx-launcher', '--platform', 'web', '--base-path', '/blitz/'],
} as const;
type Variant = keyof typeof variants;

const git = (...args: string[]) => execFileSync('git', args, { cwd: root, encoding: 'utf8' }).trim();
function snapshot() {
  return {
    head: git('rev-parse', 'HEAD'),
    bundleDirty: git('status', '--porcelain', '--', ...bundlePaths).split('\n').filter(Boolean),
  };
}
function toolchainVersion(command: string, args: string[]) {
  const child = Bun.spawnSync([command, ...args]);
  if (child.exitCode !== 0) throw new Error(`TOOLCHAIN_PROBE_FAILED:${command}`);
  return new TextDecoder().decode(child.stdout).trim();
}

const args = process.argv.slice(2);
const requested = args[0] ?? 'both';
if (!['dom', 'blitz', 'both'].includes(requested)) throw new Error(`UNKNOWN_DIOXUS_VARIANT:${requested}`);
if (args.length > 2) throw new Error('UNKNOWN_DIOXUS_RELEASE_ARGUMENT');
const selected: Variant[] = requested === 'both' ? ['dom', 'blitz'] : [requested as Variant];

const dxVersion = toolchainVersion('dx', ['--version']);
if (!dxVersion.includes('0.8.0-alpha.4')) throw new Error(`DX_PIN_MISMATCH:${dxVersion}`);
const rustcVersion = toolchainVersion('rustc', ['--version']);
if (!rustcVersion.includes('1.99.1')) throw new Error(`RUSTC_PIN_MISMATCH:${rustcVersion}`);

const headStart = snapshot().head;
const scratchRoot = join(root, '.scratch') + sep;
const output = resolve(args[1] ?? join(root, '.scratch/dev/dioxus-release', `${requested}-${headStart.slice(0, 12)}`));
if (!output.startsWith(scratchRoot)) throw new Error('OUTPUT_MUST_BE_LANE_SCRATCH');
if (existsSync(output) && (await readdir(output)).length) throw new Error('OUTPUT_NOT_EMPTY');
await mkdir(output, { recursive: true, mode: 0o700 });

const targetRoot = process.env.CARGO_TARGET_DIR ? resolve(process.env.CARGO_TARGET_DIR) : join(root, 'target');
const publicDir = join(targetRoot, 'dx/erpx-launcher/release/web/public');
const environment = { ...process.env, CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS ?? '2' };

let bindValid = true;
for (const variant of selected) {
  const start = snapshot();
  if (start.bundleDirty.length) throw new Error(`BUNDLE_TREE_DIRTY_REFUSE_BUILD:${start.bundleDirty.join(',')}`);
  const child = Bun.spawn(['dx', ...variants[variant]], { cwd: root, env: environment, stdout: 'inherit', stderr: 'inherit' });
  const exitCode = await child.exited;
  const end = snapshot();
  const valid = exitCode === 0 && start.head === end.head && !end.bundleDirty.length;
  if (exitCode !== 0) throw new Error(`DIOXUS_BUILD_FAILED:${variant}:${exitCode}`);
  const destination = join(output, variant);
  await cp(publicDir, destination, { recursive: true, mode: constants.COPYFILE_FICLONE });
  const files: Record<string, string> = {};
  for (const entry of await readdir(destination, { recursive: true, withFileTypes: true })) {
    if (!entry.isFile()) continue;
    const file = join(entry.parentPath, entry.name);
    files[file.slice(destination.length + 1)] = createHash('sha256').update(await readFile(file)).digest('hex');
  }
  const index = await readFile(join(destination, 'index.html'), 'utf8');
  const receipt = {
    schema: 'erpx-dioxus-web-release/v1',
    variant,
    basePath: `/${variant}/`,
    headStart: start.head,
    headEnd: end.head,
    bundleDirtyStart: start.bundleDirty,
    bundleDirtyEnd: end.bundleDirty,
    bindValid: valid,
    dxVersion,
    rustcVersion,
    cargoBuildJobs: environment.CARGO_BUILD_JOBS,
    acceptance: false,
    indexSha256: createHash('sha256').update(index).digest('hex'),
    primaryScripts: [...index.matchAll(/(?:src|href)="([^"]+\.js)"/g)].map(match => match[1]).sort(),
    files,
  };
  await writeFile(join(output, `receipt-${variant}.json`), JSON.stringify(receipt, null, 2) + '\n', { mode: 0o600, flag: 'wx' });
  console.log(JSON.stringify({ variant, output: destination, bindValid: valid, files: Object.keys(files).length, indexSha256: receipt.indexSha256 }));
  if (!valid) bindValid = false;
}
if (!bindValid) process.exit(3);
