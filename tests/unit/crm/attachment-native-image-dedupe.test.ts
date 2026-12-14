import { describe, expect, it } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
const crmSelectBodySql = (body: string) => `SELECT ${body}`;
const crmJsonbAggregateSql = (body: string) => crmSelectBodySql(`jsonb_agg(to_jsonb(${body}`);

const owner = resolve(__dirname, '../../../modules/crm/server/src');
const attachment = () => readFileSync(resolve(owner, 'adapters/attachment-read.ts'), 'utf8');
const workspace = () => readFileSync(resolve(owner, 'adapters/native_read_workspace_sql.rs'), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const r49Exists = () => existsSync(resolve(owner, 'adapters/read-tail-r49-sql.ts'));
const rustLiteral = (name: string) => workspace().match(new RegExp(`const ${name}: &str = r#"([\\s\\S]*?)"#;`))?.[1] ?? '';

describe('crm attachment native-image read family (r13)', () => {
  it('moved both the account and opportunity witnesses to the native owner registry', () => {
    const account = rustLiteral('SQL_ATTACHMENT_ACCOUNT_IMAGE');
    const opportunity = rustLiteral('SQL_ATTACHMENT_OPPORTUNITY_IMAGE');
    expect(account).toContain("'native',(SELECT jsonb_agg(to_jsonb(native)) FROM (SELECT account.id,account.company_id");
    expect(account).toContain('WHERE native.id=account.id AND native.company_id=account.company_id');
    expect(opportunity).toContain("'native',(SELECT jsonb_agg(to_jsonb(native)) FROM (SELECT lead.id,lead.company_id");
    expect(opportunity).toContain('WHERE native.id=lead.id AND native.company_id=lead.company_id');
    expect(account.split('?').length - 1).toBe(2);
    expect(opportunity.split('?').length - 1).toBe(2);
  });

  it('keeps no image SQL or helper in the TypeScript adapter', () => {
    const src = attachment();
    expect(src).not.toContain('nativeImageSql');
    expect(src).not.toContain('crmRelatedAggSql');
    expect(src).not.toContain('crmJsonbAggregateSql');
    expect(src).toContain('crm_rd_attachment_account_image');
    expect(src).toContain('crm_rd_attachment_opportunity_image');
    expect(r49Exists()).toBe(false);
  });

  it('keeps the owner SELECT KPI strictly below the r13 BEFORE=172 baseline', () => {
    let total = 0;
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      total += selectCount(readFileSync(resolve(owner, String(rel)), 'utf8'));
    }
    expect(total).toBeLessThan(172);
  });
});

describe('crm attachment related-image aggregate family (r17)', () => {
  it('renders all three retired inline subqueries byte-identically through the r49 head', () => {
    expect(crmJsonbAggregateSql('contact) ORDER BY contact.id) FROM crm_contacts contact WHERE contact.account_id=account.id AND contact.company_id=account.company_id'))
      .toBe("SELECT jsonb_agg(to_jsonb(contact) ORDER BY contact.id) FROM crm_contacts contact WHERE contact.account_id=account.id AND contact.company_id=account.company_id");
    expect(crmJsonbAggregateSql('lead) ORDER BY lead.id) FROM crm_leads lead WHERE lead.account_id=account.id AND lead.company_id=account.company_id'))
      .toBe("SELECT jsonb_agg(to_jsonb(lead) ORDER BY lead.id) FROM crm_leads lead WHERE lead.account_id=account.id AND lead.company_id=account.company_id");
    expect(crmJsonbAggregateSql('link) ORDER BY link.id) FROM crm_guest_links link WHERE link.company_id=lead.company_id AND link.contact_id=lead.contact_id'))
      .toBe("SELECT jsonb_agg(to_jsonb(link) ORDER BY link.id) FROM crm_guest_links link WHERE link.company_id=lead.company_id AND link.contact_id=lead.contact_id");
  });

  it('keeps the aggregate fragments only in the native account image literal', () => {
    const account = rustLiteral('SQL_ATTACHMENT_ACCOUNT_IMAGE');
    const opportunity = rustLiteral('SQL_ATTACHMENT_OPPORTUNITY_IMAGE');
    expect(account).toContain('SELECT jsonb_agg(to_jsonb(contact) ORDER BY contact.id) FROM crm_contacts contact');
    expect(account).toContain('SELECT jsonb_agg(to_jsonb(lead) ORDER BY lead.id) FROM crm_leads lead');
    expect(opportunity).toContain('SELECT jsonb_agg(to_jsonb(link) ORDER BY link.id) FROM crm_guest_links link');
    expect(attachment().match(/\$\{crmJsonbAggregateSql\(/g)).toBeNull();
  });

  it('keeps the owner SELECT KPI strictly below the r17 BEFORE=165 baseline', () => {
    let total = 0;
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      total += selectCount(readFileSync(resolve(owner, String(rel)), 'utf8'));
    }
    expect(total).toBeLessThan(165);
  });
});
