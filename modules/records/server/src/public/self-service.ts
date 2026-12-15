export interface SelfServiceNextShift {
  name: string;
  local_date: string;
  start_time: string;
  end_time: string;
  timezone: string;
  [key: string]: unknown;
}

export interface SelfServiceSummary {
  asOf: number;
  companyId: string;
  actions: unknown[];
  rosterRequired: boolean;
  staffSetupRequired: boolean;
  setupBlockers: string[];
  unavailableSources: string[];
  nextShift: SelfServiceNextShift | null;
  attention: unknown[] | null;
  recentRequests: unknown[] | null;
  leave: unknown | null;
}

export interface SelfServiceSeed {
  data: SelfServiceSummary;
  workCount: number | null;
}
