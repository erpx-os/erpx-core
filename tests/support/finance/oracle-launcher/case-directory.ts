/** Own a fresh, private oracle case directory. This helper does not start or
 * stop PostgreSQL. It only removes a verified empty case; a running cluster
 * requires a separately reviewed supervisor and explicit shutdown proof. */
import { constants } from "node:fs";
import { lstat, mkdir, open, readdir, realpath, rmdir, unlink } from "node:fs/promises";
import { join, resolve } from "node:path";
import { randomBytes } from "node:crypto";

const noncePattern = /^[a-f0-9]{24}$/;
const markerName = ".finance-oracle-owner";

export class OracleCaseDirectory {
  readonly path: string;
  #run: string;
  #proof: string;
  #dev: number;
  #ino: number;

  private constructor(path: string, run: string, proof: string, dev: number, ino: number) {
    this.path = path; this.#run = run; this.#proof = proof; this.#dev = dev; this.#ino = ino;
  }

  static async create(scratchRoot: string, run: string): Promise<OracleCaseDirectory> {
    const root = resolve(scratchRoot);
    const allowedRoot = await realpath(join(process.cwd(), ".scratch/dev"));
    if (!(root === allowedRoot || root.startsWith(`${allowedRoot}/`)) || !noncePattern.test(run) || await realpath(root) !== root) throw new Error("FINANCE_ORACLE_ROOT_INVALID");
    const rootStat = await lstat(root);
    if (!rootStat.isDirectory() || rootStat.isSymbolicLink() || rootStat.uid !== process.getuid?.()) throw new Error("FINANCE_ORACLE_ROOT_INVALID");
    const path = join(root, `finance-oracle-${run}`);
    await mkdir(path, {mode: 0o700});
    const info = await lstat(path);
    const proof = randomBytes(32).toString("hex");
    try {
      const marker = await open(join(path, markerName), constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL | constants.O_NOFOLLOW, 0o600);
      try { await marker.writeFile(JSON.stringify({run, proof}), "utf8"); } finally { await marker.close(); }
      return new OracleCaseDirectory(path, run, proof, info.dev, info.ino);
    } catch (error) {
      // Never remove a case after an ambiguous create. An operator may inspect it.
      throw error;
    }
  }

  async verify(): Promise<void> {
    const info = await lstat(this.path);
    const markerPath = join(this.path, markerName);
    const marker = await lstat(markerPath);
    if (!info.isDirectory() || info.isSymbolicLink() || info.dev !== this.#dev || info.ino !== this.#ino ||
        info.uid !== process.getuid?.() || (info.mode & 0o077) !== 0 ||
        !marker.isFile() || marker.isSymbolicLink() || marker.uid !== process.getuid?.() || (marker.mode & 0o077) !== 0 ||
        await realpath(this.path) !== this.path) throw new Error("FINANCE_ORACLE_CASE_IDENTITY_CHANGED");
    const handle = await open(markerPath, constants.O_RDONLY | constants.O_NOFOLLOW);
    try {
      const opened = await handle.stat();
      if (!opened.isFile() || opened.dev !== marker.dev || opened.ino !== marker.ino || opened.size > 512) throw new Error("FINANCE_ORACLE_CASE_IDENTITY_CHANGED");
      const value = JSON.parse(await handle.readFile("utf8")) as {run?: unknown; proof?: unknown};
      if (value.run !== this.#run || value.proof !== this.#proof) throw new Error("FINANCE_ORACLE_CASE_IDENTITY_CHANGED");
    } finally { await handle.close(); }
  }

  /** Never recursively removes a case or touches a running process/database. */
  async removeEmpty(): Promise<void> {
    await this.verify();
    const entries = await readdir(this.path);
    if (entries.length !== 1 || entries[0] !== markerName) throw new Error("FINANCE_ORACLE_CASE_NOT_EMPTY");
    await unlink(join(this.path, markerName));
    await rmdir(this.path);
  }

  toJSON(): never { throw new Error("FINANCE_ORACLE_CASE_SERIALIZATION_FORBIDDEN"); }
}
