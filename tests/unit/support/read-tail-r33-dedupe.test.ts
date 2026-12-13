import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

/**
 * Support read-tail r33 verify-at-HEAD proof (worker R8W206).
 * No `read-tail-r33*` TypeScript source ever landed (ledger task
 * `retire.support.read-tail-r33` was blocked 2026-11-24 with AST evidence
 * before any r33 file existed; the catalogue registers r32 then r34).
 * At HEAD the owner executes no SQL from TypeScript: the only SELECT
 * tokens left in the support server TS glob are one doc-comment
 * word and one error-code identifier in `adapters/native-support-read.ts`.
 * Reads, guards and locks execute from the native Rust registry.
 */

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const src = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');

function tsFiles(dir: string): string[] {
    const out: string[] = [];
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) out.push(...tsFiles(path));
        else if (entry.name.endsWith('.ts')) out.push(path);
    }
    return out;
}

const files = tsFiles(srcRoot);
const texts = files.map((f) => readFileSync(f, 'utf8'));
const count = (re: RegExp) => texts.reduce((n, t) => n + (t.match(re) ?? []).length, 0);

describe('Support read-tail r33 verify-at-HEAD proof', () => {
    test('no r33 TypeScript source exists in the owner', () => {
        expect(files.filter((f) => /read-tail-r33/.test(f))).toEqual([]);
        expect(files.length).toBeGreaterThan(0);
    });

    test('owner census is exact: 2 substrings, 1 word, 1 file, both non-executable', () => {
        expect(count(/SELECT/g)).toBe(2);
        expect(count(/\bSELECT\b/g)).toBe(1);
        expect(count(/SELECT /g)).toBe(1);
        const bridge = src('adapters/native-support-read.ts');
        // Doc-comment word at native-support-read.ts:411 and the
        // SUPPORT_EVENT_HISTORY_SELECTOR_INVALID identifier at :427.
        expect(bridge).toContain('`support_incident_events` SELECT and returns');
        expect(bridge).toContain("'SUPPORT_EVENT_HISTORY_SELECTOR_INVALID'");
        const withSelect = files.filter((f, i) => /SELECT/.test(texts[i]!));
        expect(withSelect.map((f) => f.slice(srcRoot.length + 1))).toEqual(['adapters/native-support-read.ts']);
    });

    test('no executable SQL surface remains in TypeScript', () => {
        expect(count(/\.prepare\(/g)).toBe(0);
        expect(count(/\.query\(/g)).toBe(0);
        expect(count(/LOCK TABLE/g)).toBe(0);
        expect(count(/pg_advisory_xact_lock/g)).toBe(0);
        // The sole executeCommand hit is a comment negation.
        expect(src('adapters/native-support-command.ts')).toContain('no TypeScript `executeCommand` fallback');
    });

    test('native registry owns the reads the TS bridge delegates to', () => {
        const registry = src('adapters/native_support_read_sql.rs');
        expect(registry).toContain('const STATEMENTS: &[NativeSupportReadStatement] = &[');
        expect(registry).toContain('assert_eq!(STATEMENTS.len(), 72);');
        expect(src('adapters/native-support-read.ts')).toContain('const BIND_COUNTS: Readonly<Record<string, number>> = {');
    });
});
