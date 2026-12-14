/** Shared query heads for the r34 identity_access read-tail families. Each
 * helper owns one statement token and pins the fixed projection/table/predicates;
 * a closed-union discriminator selects the exact pre-dedupe head so every
 * rendered statement stays byte-identical and every bind stays in place. No
 * lock, write, session authority, native kind or earlier-round helper changes. */

/** Retired in lane 142: workflowRoleNodeProbeSql and iamServiceNodeSubquerySql
 * lost all production call sites; their heads live in the native control
 * read-plan registry (control_read_plan.rs). Only iamMemberVersionProbeSql
 * below remains live. tests/unit/identity_access/read-tail-r34-dedupe.test.ts
 * holds the byte oracles. */

/** Exact pre-dedupe head shape of each iam_members identity-version probe. Only
 * the server-owned company/user expressions for the interpolated shapes are
 * passed in; all predicate text is selected from this closed union. */
type IamMemberVersionProbeShape = 'cast' | 'plain' | 'grant' | 'interp' | 'report';
import {identitySourceSql} from './native-control-read-plan';

export const iamMemberVersionProbeSql = async (
  shape: IamMemberVersionProbeShape,
  company: string = '',
  user: string = '',
): Promise<string> => {
  switch (shape) {
    case 'cast': return identitySourceSql('pc_tail_r34_member_version_cast');
    case 'plain': return identitySourceSql('pc_tail_r34_member_version_plain');
    case 'grant': return identitySourceSql('pc_tail_r34_member_version_grant');
    case 'report': return identitySourceSql('pc_tail_r34_member_version_report');
    case 'interp': return `${await identitySourceSql('pc_tail_r34_member_version_interp_head')}${company} AND m.user_id=${user}`;
  }
};
