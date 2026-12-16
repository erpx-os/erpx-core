/** Closed beta_policy point-read projection union. The statement bytes live
 * only in the mounted native `/manage/command-plan` registry. */
type BetaPolicyPointProjection = '*' | 'member_limit' | 'branch_limit';

/** Closed projection-to-kind map. No other projection can reach the native
 * reader; an unregistered kind fails closed in both the transport and Rust. */
export const betaPolicyPointKind: Readonly<Record<BetaPolicyPointProjection, string>> = {
  '*': 'manage_rd_beta_policy_point_all',
  member_limit: 'manage_rd_beta_policy_point_member_limit',
  branch_limit: 'manage_rd_beta_policy_point_branch_limit',
};
