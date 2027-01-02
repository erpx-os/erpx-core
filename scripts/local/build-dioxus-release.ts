import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { constants, existsSync } from 'node:fs';
import { cp, mkdir, readFile, readdir, stat, writeFile } from 'node:fs/promises';
import { join, resolve, sep } from 'node:path';

const root = resolve(import.meta.dirname, '../..');
const bundlePaths = ['platform/ui', 'platform/client', 'apps/launcher', 'products'];
const variants = {
  dom: ['build', '--release', '-p', 'erpx-launcher', '--platform', 'web', '--renderer', 'web', '--no-default-features', '--features', 'web', '--base-path', '/dom/'],
  blitz: ['build', '--release', '-p', 'erpx-launcher', '--platform', 'web', '--base-path', '/blitz/'],
  macos: ['build', '--release', '-p', 'erpx-launcher', '--platform', 'macos', '--renderer', 'native'],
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
if (!['dom', 'blitz', 'macos', 'both'].includes(requested)) throw new Error(`UNKNOWN_DIOXUS_VARIANT:${requested}`);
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

const targetRoot = join(root, 'target');
const releaseRoot = join(targetRoot, 'dx/erpx-launcher/release');
const publicDir = join(releaseRoot, 'web/public');

type DxManifest = { cli_version?: string; assets?: Record<string, { absolute_source_path?: string; bundled_path?: string }[]> };
async function readManifest(platform: string, since: number) {
  const platformDir = join(releaseRoot, platform);
  const manifestPath = join(platformDir, '.manifest.json');
  const info = await stat(manifestPath).catch(() => { throw new Error(`DX_MANIFEST_MISSING:${platform}`); });
  if (info.mtimeMs < since) throw new Error(`DX_MANIFEST_STALE:${platform}`);
  const bytes = await readFile(manifestPath);
  const manifest = JSON.parse(bytes.toString('utf8')) as DxManifest;
  if (!manifest.cli_version || !dxVersion.includes(manifest.cli_version)) throw new Error(`DX_MANIFEST_CLI_MISMATCH:${platform}:${manifest.cli_version ?? 'none'}`);
  const bundled: string[] = [];
  for (const [source, entries] of Object.entries(manifest.assets ?? {})) {
    if (!source.startsWith(platformDir + sep)) throw new Error(`DX_MANIFEST_PLATFORM_MISMATCH:${platform}:${source}`);
    for (const entry of entries ?? []) {
      if (!entry.bundled_path || entry.absolute_source_path && !entry.absolute_source_path.startsWith(platformDir + sep)) throw new Error(`DX_MANIFEST_PLATFORM_MISMATCH:${platform}:${entry.absolute_source_path ?? 'none'}`);
      bundled.push(entry.bundled_path);
    }
  }
  if (!bundled.length) throw new Error(`DX_MANIFEST_EMPTY:${platform}`);
  return { manifest, bundled: [...new Set(bundled)].sort(), sha256: createHash('sha256').update(bytes).digest('hex') };
}
const environment = { ...process.env, CARGO_TARGET_DIR: targetRoot, SCCACHE_DIR: join(targetRoot, 'sccache'), CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS ?? '2' };

let bindValid = true;
for (const variant of selected) {
  const start = snapshot();
  if (start.bundleDirty.length) throw new Error(`BUNDLE_TREE_DIRTY_REFUSE_BUILD:${start.bundleDirty.join(',')}`);
  const since = Date.now();
  const child = Bun.spawn(['python3', join(root, 'scripts/local/workspace_build.py'), '--', 'dx', ...variants[variant]], { cwd: root, env: environment, stdout: 'inherit', stderr: 'inherit' });
  const exitCode = await child.exited;
  const end = snapshot();
  const valid = exitCode === 0 && start.head === end.head && !end.bundleDirty.length;
  if (exitCode !== 0) throw new Error(`DIOXUS_BUILD_FAILED:${variant}:${exitCode}`);
  const platform = variant === 'macos' ? 'macos' : 'web';
  const bound = await readManifest(platform, since);
  const destination = join(output, variant);
  let index = '';
  let primaryScripts: string[] = [];
  if (variant === 'macos') {
    const platformDir = join(releaseRoot, platform);
    const bundles = (await readdir(platformDir, { withFileTypes: true })).filter(entry => entry.isDirectory() && entry.name.endsWith('.app'));
    if (bundles.length !== 1) throw new Error(`DX_MACOS_BUNDLE_AMBIGUOUS:${bundles.map(entry => entry.name).sort().join(',') || 'none'}`);
    await mkdir(destination, { recursive: true, mode: 0o700 });
    await cp(join(platformDir, bundles[0].name), join(destination, bundles[0].name), { recursive: true, mode: constants.COPYFILE_FICLONE });
  } else {
    index = await readFile(join(publicDir, 'index.html'), 'utf8');
    primaryScripts = [...new Set([...index.matchAll(/(?:src|href)="([^"]+\.js)"/g)].map(match => match[1]))].sort();
    const expectedScripts = bound.bundled.filter(name => name.endsWith('.js')).map(name => `/${variant}/assets/${name}`).sort();
    if (JSON.stringify(primaryScripts) !== JSON.stringify(expectedScripts)) throw new Error(`DX_MANIFEST_INDEX_MISMATCH:${variant}`);
    await mkdir(join(destination, 'assets'), { recursive: true, mode: 0o700 });
    await cp(join(publicDir, 'index.html'), join(destination, 'index.html'), { mode: constants.COPYFILE_FICLONE });
    for (const name of bound.bundled) await cp(join(publicDir, 'assets', name), join(destination, 'assets', name), { mode: constants.COPYFILE_FICLONE });
  }
  const files: Record<string, string> = {};
  for (const entry of await readdir(destination, { recursive: true, withFileTypes: true })) {
    if (!entry.isFile()) continue;
    const file = join(entry.parentPath, entry.name);
    files[file.slice(destination.length + 1)] = createHash('sha256').update(await readFile(file)).digest('hex');
  }
  const receipt = {
    schema: platform === 'macos' ? 'erpx-dioxus-macos-release/v1' : 'erpx-dioxus-web-release/v1',
    variant,
    platform,
    basePath: platform === 'macos' ? null : `/${variant}/`,
    headStart: start.head,
    headEnd: end.head,
    bundleDirtyStart: start.bundleDirty,
    bundleDirtyEnd: end.bundleDirty,
    bindValid: valid,
    dxVersion,
    rustcVersion,
    cargoBuildJobs: environment.CARGO_BUILD_JOBS,
    acceptance: false,
    manifestSha256: bound.sha256,
    manifestCliVersion: bound.manifest.cli_version,
    bundledAssets: bound.bundled,
    indexSha256: platform === 'macos' ? null : createHash('sha256').update(index).digest('hex'),
    primaryScripts,
    files,
  };
  await writeFile(join(output, `receipt-${variant}.json`), JSON.stringify(receipt, null, 2) + '\n', { mode: 0o600, flag: 'wx' });
  console.log(JSON.stringify({ variant, output: destination, bindValid: valid, files: Object.keys(files).length, indexSha256: receipt.indexSha256 }));
  if (!valid) bindValid = false;
}
if (!bindValid) process.exit(3);
