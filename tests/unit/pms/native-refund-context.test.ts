import { describe, it, expect } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const fromHere = (relative: string) => fileURLToPath(new URL(relative, import.meta.url));

describe('retired native PMS refund-context reader', () => {
  it('stays deleted: no TS context module or package export, config key lives on the command transport', () => {
    expect(existsSync(fromHere('../../../modules/pms/server/src/adapters/native-refund-context.ts'))).toBe(false);
    const packageJson = readFileSync(fromHere('../../../modules/pms/server/package.json'), 'utf8');
    expect(packageJson).not.toContain('native-refund-context');
    const command = readFileSync(
      fromHere('../../../modules/pms/server/src/adapters/native-refund-command.ts'),
      'utf8',
    );
    expect(command).toContain(
      "export const REFUND_CONTEXT_CONFIG_KEY = 'ERPX_NATIVE_PMS_REFUND_CONTEXT_CONFIG'",
    );
  });
});
