import type {GpoRule,GpoRuleTarget} from "@erpx/organization-ui/lib/gpo-rules";
export type GpoRuleRow = {
  id: string; company_id: string; target_kind: GpoRuleTarget["kind"]; target_id: string;
  version: number; revision: number; connection_id: string; gpo_id: string;
  user_filter_group_id: string; computer_target_ou_id: string; active: boolean;
  directory_config_status: GpoRule["directoryStatus"]; directory_config_error: string | null;
  legacy_position_id: string | null; target_name: string;
};
export type EffectiveRuleRow = GpoRuleRow & { position_id: string };

