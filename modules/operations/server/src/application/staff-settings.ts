import type { StaffActor } from "@erpx/operations-server/public/staff-policy";
import type { companyAuthority } from "@erpx/operations-server/public/staff-policy";
import type { staffPeople } from "@erpx/operations-server/public/staff-policy";
import type { Clock } from '@erpx/platform-shared-server/index';

type Tail<Value extends unknown[]> = Value extends [unknown, ...infer Rest] ? Rest : never;
type PortResult<Value, Effect> = Value extends Promise<infer Result> ? Promise<PortResult<Result, Effect>> : Value extends { bind(...args: never[]): unknown; run(): unknown } ? Effect : Value extends (...args: never[]) => unknown ? Value : Value extends readonly unknown[] ? { [Index in keyof Value]: PortResult<Value[Index], Effect> } : Value extends object ? { [Key in keyof Value]: PortResult<Value[Key], Effect> } : Value;

export interface StaffSettingsRepository<Effect> {
  readListLevelsEffect(companyId: string): Promise<{ results: ({
    id: string;
    company_id: string;
    code: string;
    name: string;
    rank: number;
    level_number: number | null;
    active: number;
    version: number;
  })[] }>;
  readStaffSettingsLevelspeopledepartmentscanManage(companyId: string): Promise<{ results: ({
    id: string;
    display_name: string;
    branch_id: string | null;
    person_id: string | null;
    version: number | null;
    head_name: string;
  })[] }>;
  guard8(key: string, value: "level-active", levelId: string, companyId: string): Effect;
  stageLevelChangeStatementsEffect(value: string, engagementId: string, previous: string | null, levelId: string, userId: string, reason: string, key: string, now: number, companyId: string): Promise<Effect> | Effect;
}

interface StaffSettingsPorts<Effect> {
  repository: StaffSettingsRepository<Effect>;
  clock: Clock;
  staffPeople(...args: Tail<Parameters<typeof staffPeople>>): PortResult<ReturnType<typeof staffPeople>, Effect>;
  companyAuthority(...args: Tail<Parameters<typeof companyAuthority>>): PortResult<ReturnType<typeof companyAuthority>, Effect>;
}

export function createStaffSettingsApplication<Effect>(ports: StaffSettingsPorts<Effect>) {
  const r = ports.repository;
  async function listLevels(companyId: string) {
    return (
      await r.readListLevelsEffect(companyId)
    ).results;
  }
  async function staffSettings(actor: StaffActor) {
    const [levels, people, departments, canManage] = await Promise.all([
      listLevels(actor.companyId),
      ports.staffPeople(actor.companyId),
      r.readStaffSettingsLevelspeopledepartmentscanManage(actor.companyId),
      ports.companyAuthority(actor),
    ]);
    return { levels, people, departments: departments.results, canManage };
  }
  async function levelChangeStatements(
    key: string,
    actor: StaffActor,
    engagementId: string,
    levelId: string,
    previous: string | null,
    reason: string,
  ) {
    return [
      r.guard8(key, "level-active", levelId, actor.companyId),
      ...(levelId === previous
        ? []
        : [
            await r.stageLevelChangeStatementsEffect(`level-history-${key}`, engagementId, previous, levelId, actor.userId, reason, key, ports.clock.now(), actor.companyId),
          ]),
    ];
  }
  return { listLevels, staffSettings, levelChangeStatements };
}
