# Community GitHub synchronization

`sync.py` synchronizes the version-controlled mapping in `docs/community/mapping.json` to GitHub through the authenticated `gh` CLI. It uses only the Python 3 standard library.

## Commands

Run from the repository root:

```sh
python3 scripts/community/sync.py validate
python3 scripts/community/sync.py status
python3 scripts/community/sync.py plan
python3 scripts/community/sync.py sync --dry-run
python3 scripts/community/sync.py sync
python3 scripts/community/sync.py report
python3 scripts/community/sync.py reconcile
python3 scripts/community/sync.py reconcile --apply
```

Global options come before the subcommand: `--mapping PATH` (default `docs/community/mapping.json`), `--lock PATH` (default `.scratch/dev/community-sync.lock`), `--gh PATH`, `--retries N`, and `--backoff SECONDS`. `plan`, `sync`, `report`, and `reconcile` accept `--offline` and `--json`. Exit codes are `0` success, `1` sync or drift failure, `2` mapping validation failure, `3` lock held, and `4` `gh` unavailable or unauthenticated.

`status`, `validate`, `plan`, `sync --dry-run`, `report`, and `reconcile` without `--apply` do not mutate GitHub. `sync` and `reconcile --apply` require an authenticated `gh` and hold the lock file for the whole run.

## Mapping

The mapping declares one `repository`, one `project` (`owner`, optional `number`, `title`), `milestones` (`id`, `title`, `description`, `due_on`), and `issues` (`task_id`, `title`, `body`, `labels`, `milestone`, `state`). Task IDs and milestone IDs must be unique. Issue `state` must be `open`.

Each synchronized issue body carries an `<!-- erpx:task-id=... -->` marker and a managed section between `<!-- erpx:managed:start -->` and `<!-- erpx:managed:end -->`. Only the managed section, title, labels, and milestone are synchronized. Human-authored text outside the managed section is preserved.

## Safety properties

- The tool never deletes or closes issues, projects, or milestones. Remote objects that are closed, duplicated by task ID, or absent from the mapping are reported and left untouched.
- Duplicates are detected by stable task ID in the mapping and on the remote. A duplicated remote task ID is a conflict and is never modified.
- Tokens and raw API responses are never stored or printed. `gh` output is parsed in memory; reports contain task IDs, counts, issue numbers, and public URLs only.
- Concurrent mutating runs are excluded with an exclusive `flock` lock file. A held lock exits with code `3`.
- Rate-limited `gh` calls are retried with exponential backoff, honoring `Retry-After` when present. Other failures are not retried.

The bundled mapping is a minimal valid example. A real run requires the target repository and project to exist and `gh` to be authenticated with permission to write issues, milestones, labels, and project items.
