import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, it } from "vitest";
import { supportCommandPurchase } from "@erpx/support-server/domain/package-commands";

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const ticketRust = readFileSync(resolve(srcRoot, 'domain/ticket.rs'), 'utf8');
const incidentRust = readFileSync(resolve(srcRoot, 'domain/incident.rs'), 'utf8');

const supportActions = ["start", "wait-customer", "resume", "resolve", "reject-resolution", "reopen", "cancel", "reassign", "triage", "confirm-general", "confirm", "edit-report", "withdraw-report", "add-information"];
const incidentActions = ["start", "update", "reject", "close", "reopen", "cancel", "mitigate", "reassign", "unlink", "link"];

it("requires an explicit package classification for every current owner command schema", () => {
  for (const action of supportActions) expect(ticketRust).toContain(`"${action}"`);
  for (const action of incidentActions) expect(incidentRust).toContain(`"${action}"`);
  const commands = ["support.create", "support.incident.create", "support.session.request", "support.session.approve", "support.session.reject", "support.session.revoke", "support.session.issue-capability", "support.session.revoke-capability", "support.sla.create", "support.sla.approve", "support.sla.retire", "support.sla.attach", "support.sla.acknowledge", "support.evidence.bind", "support.evidence.revoke"];
  for (const value of supportActions) commands.push(`support.${value}`);
  for (const value of incidentActions) commands.push(`support.incident.${value}`);
  for (const operation of commands) expect(() => supportCommandPurchase(operation)).not.toThrow();
  expect(() => supportCommandPurchase("support.future-command")).toThrow("SUPPORT_PACKAGE_COMMAND_REQUIRED");
});

it("keeps access expansion and reopening as new work while allowing existing obligation settlement", () => {
  for (const operation of ["support.create", "support.reopen", "support.incident.create", "support.incident.reopen", "support.session.request", "support.session.approve", "support.session.issue-capability", "support.sla.create", "support.sla.approve", "support.sla.attach"])
    expect(supportCommandPurchase(operation).purpose).toBe("new-work");
  for (const operation of ["support.confirm-general", "support.cancel", "support.incident.close", "support.session.reject", "support.session.revoke", "support.session.revoke-capability", "support.sla.retire", "support.sla.acknowledge", "support.evidence.revoke"])
    expect(supportCommandPurchase(operation).purpose).toBe("settle-existing");
  expect(supportCommandPurchase("support.session.issue-capability").capability).toBe("support.tickets");
  expect(supportCommandPurchase("support.evidence.bind").capability).toBe("support.evidence");
});
