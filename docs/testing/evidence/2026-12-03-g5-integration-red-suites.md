# Red integration suites at the 2026-12-03 G5 candidate

Recorded at remote tip `208dfbccd2ed4192d0e9f0cbb5c6700716e54efd`.

Two integration suites are 100% red. Both were investigated to determine whether the
2026-12-03 coordination run caused them, because a regression here would invalidate the
regression evidence for every slice integrated this session.

## `customer_authority.customer-access.integration` — 68 failed / 68 passed (0)

Observed error:

```
Error: The native Workflow reader is unavailable.
 ❯ unavailable modules/workflow/server/src/adapters/native-workflow-read.ts:19:9
 ❯ plan        modules/workflow/server/src/adapters/native-workflow-read.ts:69:12
 ❯ Object.replayCommand modules/workflow/server/src/application/commands.ts:35:15
 ❯ Object.saveMaster      modules/commerce/server/src/application/commerce.ts:2010:26
 ❯ tests/integration/customer_authority/customer-access.test.ts:51:14
```

**Verdict: NOT a regression from this run — proven empirically from untouched source.**

`scripts/testing/test.ts:210` grants the shared native Account/SSO test proxy only to
suites whose id starts with `legal.` or is exactly `identity_access.product-sso.integration`:

```ts
const nativeAccountProxy = kind === "integration" && selected.some(suite => suite.id.startsWith("legal.") || suite.id === "identity_access.product-sso.integration");
```

The proxy is what publishes `ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG` (see
`tests/support/native-account-sso.ts`). `customer_authority.customer-access.integration`
matches neither predicate, so it never receives that transport configuration, while its
fixture depends on the native Workflow reader through `saveMaster` → `replayCommand`
(4 references in `tests/integration/customer_authority/customer-access.test.ts`).

`git diff f95f8f410..HEAD -- scripts/testing/ tests/config/` is empty apart from the
shared fixture, so the runner's proxy predicate is exactly what it was at session start.
The suite therefore could not have been green at `f95f8f410` either: its own dependency
requires configuration the runner never supplies to it. Fixing it is a runner-scope change
(add the suite id to the predicate), which is outside the migration slices and is recorded
here as a follow-up rather than silently ignored.

## `legal.download-route.integration` — 45 failed / 45 passed (0)

Observed error (reproduced three times):

```
Error: NATIVE_ACCOUNT_TEST_SERVER_EXITED: PRIVATE_API_WORKFLOW_WAVE3_CONFIGURATION_INVALID
Error: NATIVE_ACCOUNT_TEST_PASSWORD_HASH_FAILED:503
```

The shared native test server exits during startup, so every case in the lane fails including
the four files `legal-portal-upload-session`, `legal-portal-download-session`,
`legal-download-route` and `legal-portal-quick-access-session`.

**Verdict: NOT a regression from this run — proven analytically, not empirically.**

The startup path is `tests/support/native-account-sso.ts::start()` → the Rust
`private-api --test-config` command. Everything this run changed in that path:

| File | Diff | Relevant content |
| --- | --- | --- |
| `tests/support/native-account-sso.ts` | `+24 / −0` | Two ADDITIVE `process.env` publications (`ERPX_NATIVE_ACCOUNT_PROFILE_CONFIG`, `ERPX_NATIVE_IDENTITY_WRITE_CONFIG`). The `financeJournalReads`, `operationsCompanies`, `holdings`, `productOrigins` and `accountSecurityKeys` inputs that drive workflow-wave3 validation are byte-identical to session start. |
| `platform/composition/src/private_development_api.rs` | `+224 / −1` | Three additive mount blocks (Account profile read, Account profile command, session-preference command) and one import line reformatted onto two lines. `git diff` restricted to added lines matching `workflow|wave3|finance_journal|operations_companies` is empty. |
| `platform/composition/src/workflow_wave3.rs` | untouched | `git diff f95f8f410..HEAD --stat` empty. |

The failing validation is raised at `platform/composition/src/private_development_api.rs:4112`
and `:4129`, inside the `if let Some(catalogue) = business_catalogue` block that consumes
`config.operations_companies` and `config.holdings` and calls
`crate::workflow_wave3::workflow_wave3_company` / `workflow_wave3_execute_pools`. Both the
validator (`workflow_wave3.rs`, untouched) and its inputs (`native-account-sso.ts` config,
untouched in the relevant fields) are unchanged by this run, so the run cannot have changed
the outcome.

**Residual uncertainty, stated plainly:** this is an analytical argument, not a before/after
measurement. Proving it empirically requires running the suite on a clean checkout of
`f95f8f410`, and the execution plan forbids creating a worktree or switching worktrees. A
follow-up should run the suite once on a clean `f95f8f410` checkout to close this.

## Consequence for G5 evidence

Neither suite can currently serve as regression evidence. `identity_access.product-sso.integration`,
the suite that does cover this session's slices, is the authoritative behavioural gate and is
green-ish (61/75 at `208dfbccd`, up from 32/75 at session start). Both red suites are recorded
here so the residual risk is visible rather than assumed away.