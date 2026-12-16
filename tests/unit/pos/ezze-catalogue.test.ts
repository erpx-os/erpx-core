import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

type Choice = { id: string; name: string; priceMinor: number; productSku?: string; maximumQuantity?: number };
type OptionGroup = { id: string; minSelections: number; maxSelections: number; choices: Choice[] };
type MenuItem = {
  sku: string;
  name: string;
  category: string;
  priceMinor: number | null;
  sourcePage: number;
  optionGroups?: OptionGroup[];
  availability?: { endsAtLocal?: string; requiresScheduleConfirmation?: boolean };
};
const catalogue = JSON.parse(readFileSync(resolve(__dirname, '../../../fixtures/pos/ezze-catalogue.json'), 'utf8')) as {
  currency: string;
  timezone: string;
  sources: Record<string, string>;
  items: MenuItem[];
  images: { id: string; path: string; sourceUrl: string; sha256: string }[];
  unresolved: { sku?: string; field?: string; reason: string }[];
  policies: { mandatoryGratuityBps: number; mandatoryGratuityMinimumGuests: number; specialRollDays: Record<string, string[]> };
};
const find = (category: string, name: string) => {
  const item = catalogue.items.find(row => row.category === category && row.name === name);
  if (!item) throw new Error(`Missing menu item ${category} / ${name}`);
  return item;
};

describe('Ezze public menu fixture', () => {
  it('retains source provenance and distinct portions across all four menu pages', () => {
    expect(catalogue.currency).toBe('USD');
    expect(catalogue.timezone).toBe('America/Los_Angeles');
    expect(catalogue.items).toHaveLength(369);
    expect(new Set(catalogue.items.map(row => row.sku)).size).toBe(catalogue.items.length);
    expect(new Set(catalogue.items.map(row => row.sourcePage))).toEqual(new Set([1, 2, 3, 4]));
    for (const item of catalogue.items) {
      expect(catalogue.sources[String(item.sourcePage)]).toMatch(/^https:\/\/ezzesushi\.com\/img\/menu\/menu_[1-4]\.jpg$/);
      expect(item.sku).toMatch(/^EZZE-[A-Z0-9-]+$/);
      if (item.priceMinor === null) {
        expect(catalogue.unresolved.some(issue => issue.sku === item.sku)).toBe(true);
      } else {
        expect(Number.isSafeInteger(item.priceMinor)).toBe(true);
        expect(item.priceMinor).toBeGreaterThan(0);
      }
    }
    expect(find('Appetizers', 'Baked Mussels (4 pcs)').priceMinor).toBe(950);
    expect(find('Happy Hour', 'Baked Mussels (6 pcs)').priceMinor).toBe(895);
  });

  it('retains verified source images and valid option constraints', () => {
    expect(catalogue.images).toHaveLength(7);
    expect(new Set(catalogue.images.map(image => image.id)).size).toBe(7);
    for (const image of catalogue.images) {
      expect(image.path).toMatch(/^fixtures\/pos\/images\/ezze-[a-z-]+\.jpg$/);
      expect(image.sourceUrl).toMatch(/^https:\/\/ezzesushi\.com\/img\//);
      const bytes = readFileSync(resolve(__dirname, '../../..', image.path));
      expect(createHash('sha256').update(bytes).digest('hex')).toBe(image.sha256);
    }
    for (const item of catalogue.items) {
      for (const group of item.optionGroups ?? []) {
        expect(Number.isSafeInteger(group.minSelections)).toBe(true);
        expect(group.minSelections).toBeGreaterThanOrEqual(0);
        expect(group.maxSelections).toBeGreaterThanOrEqual(group.minSelections);
        expect(new Set(group.choices.map(choice => choice.id)).size).toBe(group.choices.length);
        for (const choice of group.choices) {
          expect(Number.isSafeInteger(choice.priceMinor)).toBe(true);
          expect(choice.priceMinor).toBeGreaterThanOrEqual(0);
        }
      }
    }
  });

  it('prices Poke extras in cents and requires its base, fish and sauce selections', () => {
    const poke = find('Poke', 'Poke Ezze');
    const groups = poke.optionGroups!;
    for (const id of ['base', 'fish', 'sauce']) {
      expect(groups.find(group => group.id === id)).toMatchObject({ minSelections: 1, maxSelections: 1 });
    }
    const extra = groups.find(group => group.id === 'extra-fish')!.choices.find(choice => choice.id === 'extra-tuna')!;
    const mango = groups.find(group => group.id === 'toppings')!.choices.find(choice => choice.id === 'mango')!;
    expect(poke.priceMinor! + extra.priceMinor + mango.priceMinor).toBe(2095);
    expect(groups.find(group => group.id === 'base')!.choices.find(choice => choice.id === 'mix-salad')!.priceMinor).toBe(200);
  });

  it('links lunch choices to actual classic menu products and preserves selection quantities', () => {
    for (const [name, counts] of [['Set A', [2]], ['Set B', [3]], ['Set C', [1, 2]]] as const) {
      const lunch = find('Lunch', name);
      expect(lunch.availability?.endsAtLocal).toBe('15:00');
      expect(lunch.optionGroups!.map(group => group.minSelections)).toEqual(counts);
      expect(lunch.optionGroups!.map(group => group.maxSelections)).toEqual(counts);
      for (const group of lunch.optionGroups!) {
        expect(group.choices).toHaveLength(25);
        for (const choice of group.choices) {
          expect(catalogue.items.some(item => item.sku === choice.productSku)).toBe(true);
          expect(choice.maximumQuantity).toBe(group.maxSelections);
        }
      }
    }
  });

  it('keeps unconfirmed schedules and prices explicit while retaining printed policies', () => {
    expect(find('Appetizers', 'Fried Calamari').priceMinor).toBeNull();
    expect(catalogue.unresolved.some(issue => issue.field === 'happyHourSchedule')).toBe(true);
    for (const item of catalogue.items.filter(item => item.category.startsWith('Happy Hour'))) {
      expect(item.availability?.requiresScheduleConfirmation).toBe(true);
    }
    expect(catalogue.policies.mandatoryGratuityBps).toBe(1800);
    expect(catalogue.policies.mandatoryGratuityMinimumGuests).toBe(6);
    for (const names of Object.values(catalogue.policies.specialRollDays)) {
      for (const name of names) expect(find('Special Rolls', name)).toBeDefined();
    }
  });
});
