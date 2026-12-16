import { execFileSync } from 'node:child_process';
import { lstatSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, renameSync, rmdirSync, rmSync, statfsSync, unlinkSync, writeFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { appDefinition, appDefinitions } from '@erpx/platform-contracts/apps';
import { hasPortListener } from './port-listeners';

function directoryExists(directory: string): boolean {
  const stat = lstatSync(directory, { throwIfNoEntry: false });
  if (!stat) return false;
  if (!stat.isDirectory() || realpathSync(directory) !== directory) throw new Error('Unsafe cache path: ' + directory);
  return true;
}

function allocatedKiB(directories: string[]): Map<string, number> {
  if (directories.length === 0) return new Map();
  const output = execFileSync('du', ['-sk', '-P', ...directories], { encoding: 'utf8' });
  return new Map(output.trimEnd().split('\n').map(line => {
    const separator = line.indexOf('\t');
    return [line.slice(separator + 1), Number(line.slice(0, separator))];
  }));
}

function gibibytes(kibibytes: number) {
  return (kibibytes / 1024 ** 2).toFixed(2) + ' GiB';
}

function printSizes(root: string, sizes: Map<string, number>) {
  for (const [directory, size] of [...sizes].sort((a, b) => b[1] - a[1])) {
    console.log(`  ${gibibytes(size)}  ${relative(root, directory)}`);
  }
}

function report(root: string) {
  const filesystem = statfsSync(root, { bigint: true });
  console.log(`Disk available  ${gibibytes(Number(filesystem.bavail * filesystem.bsize) / 1024)}`);

  const target = join(root, 'target');
  const debug = join(target, 'debug');
  const incremental = join(debug, 'incremental');
  const scratch = join(root, '.scratch/dev');
  const legacyTargets = directoryExists(scratch) ? readdirSync(scratch, { withFileTypes: true })
    .filter(entry => entry.isDirectory() && /^(?:target-.+|.+-target)$/.test(entry.name))
    .map(entry => join(scratch, entry.name))
    .filter(directory => lstatSync(join(directory, 'CACHEDIR.TAG'), { throwIfNoEntry: false })?.isFile()) : [];
  const rustTargets = [target, ...legacyTargets].filter(directoryExists);

  console.log('Rust');
  printSizes(root, allocatedKiB(rustTargets));
  if (directoryExists(incremental)) {
    // Count all other entries first so du attributes shared inodes to them.
    const siblings = readdirSync(target).filter(name => name !== 'debug').map(name => join(target, name));
    const debugSiblings = readdirSync(debug).filter(name => name !== 'incremental').map(name => join(debug, name));
    const incrementalSize = allocatedKiB([...siblings, ...debugSiblings, incremental]).get(incremental)!;
    console.log(`  ${gibibytes(incrementalSize)}  target/debug/incremental (excluding hard links elsewhere in target)`);
  }

  console.log('Next.js');
  const appDirectories = appDefinitions.map(app => app.directory);
  const nextSizes = allocatedKiB(appDirectories.map(directory => join(root, directory, '.next')).filter(directoryExists));
  printSizes(root, nextSizes);
  console.log(`  ${gibibytes([...nextSizes.values()].reduce((total, size) => total + size, 0))}  Next.js total`);
}

function assertNextIdle(root: string, app: ReturnType<typeof appDefinition>) {
  if (hasPortListener(3100)) throw new Error('Stop the ERPX development gateway before applying cache pruning.');
  if (hasPortListener(app.port)) throw new Error(`App ${app.id} has a listener on port ${app.port}.`);

  const appDirectory = join(root, app.directory);
  const processes = execFileSync('ps', ['-ax', '-o', 'pid=', '-o', 'command='], { encoding: 'utf8' });
  for (const line of processes.split('\n')) {
    const process = /^\s*(\d+)\s+(.*\bnext(?:\s+(?:dev|build|start|typegen)\b|-server\b).*)$/.exec(line);
    if (!process) continue;
    const [, pid, command] = process;
    let cwd: string | undefined;
    try {
      cwd = execFileSync('lsof', ['-a', '-p', pid, '-d', 'cwd', '-Fn'],
        { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).split('\n')
        .find(field => field.startsWith('n'))?.slice(1);
    } catch (error) {
      if ((error as { status?: number }).status !== 1) throw error;
    }
    if (command.includes(appDirectory) || cwd === appDirectory || cwd?.startsWith(appDirectory + '/') ||
        (cwd === root && command.includes(app.directory))) {
      throw new Error(`Next.js process ${pid} is using app ${app.id}.`);
    }
  }
}

function prune(root: string, args: string[]) {
  const [selection, ...options] = args;
  if (!selection?.startsWith('--next=') || options.length > 1 || options.some(arg => arg !== '--apply')) {
    throw new Error('Usage: bun run cache:prune --next=<app> [--apply]');
  }
  const app = appDefinition(selection.slice('--next='.length));
  const cache = join(root, app.directory, '.next');
  if (!directoryExists(cache)) {
    console.log(`No cache at ${relative(root, cache)}.`);
    return;
  }
  if (options.length === 0) {
    const size = allocatedKiB([cache]).get(cache)!;
    console.log(`Would remove ${relative(root, cache)} (${gibibytes(size)}). Add --apply to remove it.`);
    return;
  }

  const scratch = join(root, '.scratch/dev');
  mkdirSync(scratch, { recursive: true, mode: 0o700 });
  directoryExists(scratch);
  const lock = join(scratch, 'gateway-start.lock');
  try {
    writeFileSync(lock, String(process.pid), { flag: 'wx', mode: 0o600 });
  } catch (error) {
    if ((error as { code?: string }).code !== 'EEXIST') throw error;
    throw new Error('Development startup lock exists. Stop the ERPX gateway before applying cache pruning.');
  }
  try {
    assertNextIdle(root, app);
    if (!directoryExists(cache)) {
      console.log(`No cache at ${relative(root, cache)}.`);
      return;
    }
    const discarded = mkdtempSync(join(scratch, 'next-prune-'));
    try {
      renameSync(cache, join(discarded, '.next'));
    } catch (error) {
      rmdirSync(discarded);
      throw error;
    }
    rmSync(discarded, { recursive: true });
    console.log(`Removed ${relative(root, cache)}.`);
  } finally {
    unlinkSync(lock);
  }
}

if (import.meta.main) {
  const root = realpathSync(join(import.meta.dirname, '../..'));
  const [command, ...args] = process.argv.slice(2).filter(arg => arg !== '--');
  try {
    if (command === 'report' && args.length === 0) report(root);
    else if (command === 'prune') prune(root, args);
    else throw new Error('Usage: bun run cache:report or bun run cache:prune --next=<app> [--apply]');
  } catch (error) {
    console.error(error instanceof Error ? error.message : 'Build cache command failed.');
    process.exitCode = 1;
  }
}
