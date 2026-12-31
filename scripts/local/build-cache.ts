import { spawnSync } from 'node:child_process';
import { execFileSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { closeSync, fstatSync, linkSync, lstatSync, mkdirSync, mkdtempSync, openSync, readFileSync, realpathSync, renameSync, rmdirSync, rmSync, statSync, unlinkSync, writeFileSync } from 'node:fs';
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

function python() {
  for (const exe of ['/usr/bin/python3', '/opt/homebrew/bin/python3', '/usr/local/bin/python3']) {
    if (statSync(exe, { throwIfNoEntry: false })?.isFile()) return exe;
  }
  throw new Error('Trusted python3 is unavailable.');
}

function assertQueueLock(root: string) {
  const raw = process.env.ERPX_CACHE_LOCK_FD;
  if (raw === undefined || !/^\d+$/.test(raw)) throw new Error('Queue lock fd is missing.');
  const fd = Number(raw);
  if (fd < 3) throw new Error('Queue lock fd is missing.');
  const lock = join(root, 'target', '.workspace-build.lock');
  const listed = lstatSync(lock, { throwIfNoEntry: false });
  if (!listed?.isFile() || listed.isSymbolicLink()) throw new Error('Queue lock file is missing.');
  const pathFd = openSync(lock, 'r');
  try {
    const viaFd = fstatSync(fd);
    const viaPath = fstatSync(pathFd);
    if (!viaFd.isFile() || viaFd.dev !== viaPath.dev || viaFd.ino !== viaPath.ino) throw new Error('Queue lock fd does not match the workspace lock.');
  } finally {
    closeSync(pathFd);
  }
  const script = [
    'import fcntl, os, sys',
    'lock, fd = sys.argv[1], int(sys.argv[2])',
    'a = os.fstat(fd)',
    'probe = os.open(lock, os.O_RDWR)',
    'try:',
    '    b = os.fstat(probe)',
    '    if (a.st_dev, a.st_ino) != (b.st_dev, b.st_ino): sys.exit(5)',
    '    try: fcntl.flock(probe, fcntl.LOCK_EX | fcntl.LOCK_NB)',
    '    except OSError: pass',
    '    else: sys.exit(3)',
    'finally: os.close(probe)',
    'try: fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)',
    'except OSError: sys.exit(4)',
  ].join('\n');
  const stdio: Array<'ignore' | 'pipe' | number> = Array.from({ length: fd + 1 }, (): 'ignore' | 'pipe' | number => 'ignore');
  stdio[1] = 'pipe';
  stdio[2] = 'pipe';
  stdio[fd] = fd;
  const checked = spawnSync(python(), ['-c', script, lock, String(fd)], { cwd: root, timeout: 5000, maxBuffer: 4096, stdio });
  if (checked.error || checked.status !== 0) throw new Error('Queue lock fd is not held under flock by the workspace queue.');
}

function runFixed(root: string, argv: string[]) {
  const result = spawnSync(argv[0], argv.slice(1), { cwd: root, stdio: 'inherit' });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`Command failed (${result.status ?? 'signal'}): ${argv.join(' ')}`);
}

function forwardCache(root: string, mode: string, scope: string, apply: boolean) {
  runFixed(root, [python(), join(root, 'scripts/local/workspace_build.py'), '--cache', mode, scope, ...(apply ? ['--apply'] : [])]);
}

function dispatchNext(root: string, id: string, apply: boolean) {
  runFixed(root, [python(), join(root, 'scripts/local/workspace_build.py'), '--cache', 'next-prune', id, ...(apply ? ['--apply'] : [])]);
}

function asideVerified(lock: string, token: string) {
  const aside = `${lock}.aside-${process.pid}-${randomBytes(8).toString('hex')}`;
  try {
    renameSync(lock, aside);
  } catch {
    return false;
  }
  let held = '';
  try {
    held = readFileSync(aside, 'utf8');
  } catch { }
  if (held === token) {
    try { unlinkSync(aside); } catch { }
    return true;
  }
  try {
    linkSync(aside, lock);
    unlinkSync(aside);
  } catch { }
  return false;
}

function acquireStartLock(lock: string): string {
  const token = `${process.pid}:${randomBytes(8).toString('hex')}`;
  for (let attempt = 0; attempt < 2; attempt++) {
    try {
      writeFileSync(lock, token, { flag: 'wx', mode: 0o600 });
      return token;
    } catch (error) {
      if ((error as { code?: string }).code !== 'EEXIST') throw error;
      if (attempt === 1) break;
      let owner = '';
      try { owner = readFileSync(lock, 'utf8'); } catch { break; }
      const pid = Number(owner.split(':')[0]);
      let alive = false;
      if (Number.isInteger(pid) && pid > 0) {
        try { process.kill(pid, 0); alive = true; } catch (killError) {
          if ((killError as { code?: string }).code !== 'ESRCH') alive = true;
        }
      }
      if (alive || !Number.isInteger(pid)) break;
      if (!asideVerified(lock, owner)) break;
    }
  }
  throw new Error('Development startup lock exists. Stop the ERPX gateway before applying cache pruning.');
}

function releaseStartLock(lock: string, token: string) {
  try {
    if (readFileSync(lock, 'utf8') === token) asideVerified(lock, token);
  } catch { }
}

function ensureScratch(root: string) {
  let dir = root;
  for (const name of ['.scratch', 'dev']) {
    dir = join(dir, name);
    if (!lstatSync(dir, { throwIfNoEntry: false })) {
      try {
        mkdirSync(dir, { mode: 0o700 });
      } catch (error) {
        if ((error as { code?: string }).code !== 'EEXIST') throw error;
      }
    }
    if (!directoryExists(dir)) throw new Error('Unsafe cache path: ' + dir);
  }
  return dir;
}

function pruneNext(root: string, id: string, apply: boolean) {
  const app = appDefinition(id);
  const cache = join(root, app.directory, '.next');
  if (!directoryExists(cache)) {
    console.log(`No cache at ${relative(root, cache)}.`);
    return;
  }
  if (!apply) {
    const size = allocatedKiB([cache]).get(cache)!;
    console.log(`Would remove ${relative(root, cache)} (${gibibytes(size)}). Add --apply to remove it.`);
    return;
  }

  const scratch = ensureScratch(root);
  const lock = join(scratch, 'gateway-start.lock');
  const token = acquireStartLock(lock);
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
    releaseStartLock(lock, token);
  }
}

if (import.meta.main) {
  const root = realpathSync(join(import.meta.dirname, '../..'));
  const [command, ...args] = process.argv.slice(2);
  const usage = 'Usage: bun run cache:report [--rust|--scratch|--all] or bun run cache:prune (--next=<app>|--rust|--scratch|--all) [--apply]';
  const scopes = ['--rust', '--scratch', '--all'];
  try {
    if (command === 'report' && (args.length === 0 || (args.length === 1 && scopes.includes(args[0])))) forwardCache(root, 'report', args[0] ?? '--all', false);
    else if (command === 'prune' && args.length >= 1 && args.length <= 2 && args.filter(arg => arg === '--apply').length <= 1 && args.filter(arg => scopes.includes(arg)).length === 1 && args.every(arg => scopes.includes(arg) || arg === '--apply')) {
      const scope = args.find(arg => scopes.includes(arg))!;
      const apply = args.includes('--apply');
      forwardCache(root, 'prune', scope, apply);
      if (scope === '--all') for (const app of appDefinitions) dispatchNext(root, app.id, apply);
    } else if (command === 'prune' && args.length >= 1 && args.length <= 2 && args[0].startsWith('--next=') && (args.length === 1 || args[1] === '--apply')) {
      const id = args[0].slice('--next='.length);
      const apply = args.length === 2;
      if (apply) dispatchNext(root, appDefinition(id).id, true);
      else pruneNext(root, id, false);
    } else if (command === '__next-locked' && args.length >= 1 && args.length <= 2 && (args.length === 1 || args[1] === '--apply')) {
      assertQueueLock(root);
      pruneNext(root, args[0], args.length === 2);
    } else throw new Error(usage);
  } catch (error) {
    console.error(error instanceof Error ? error.message : 'Build cache command failed.');
    process.exitCode = 1;
  }
}
