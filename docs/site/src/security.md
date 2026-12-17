# Security

> **Status: Pre-release.** There is no community production release and no published stable support window. The `development` branch receives security review during migration. Installed private services and dated verification receipts do not imply support for every historical snapshot.

## Report a vulnerability privately

Use GitHub private vulnerability reporting on this repository when it is available. If private reporting is unavailable, open an issue containing only a request for a private security contact, with no technical details, personal data, or credentials. The maintainers will arrange a private channel before requesting details.

Include the affected commit or version, a minimal reproduction using fictional data, the impact, and any proposed mitigation. Share sensitive material only through the agreed private channel.

- The maintainers aim to acknowledge a report within five business days and agree on the next update. This is an aim, not a guaranteed response or resolution service level.
- Fix and disclosure timing depends on impact and available evidence. Coordinate publication after a fix and an appropriate migration path are available.
- Never place live tokens, database dumps, customer records, or private logs in an issue, pull request, browser trace, or public artifact.

## Safe verification

- Use isolated disposable databases and synthetic accounts.
- Do not probe production, staging, another Holding, or an external provider without explicit authorization. A security report does not authorize destructive testing or access to someone else's data.
- Normal test credentials and local configuration must never grant access to installed environments.
- If you find a real secret, privately identify its location rather than repeating its value. Revoke or rotate it before relying on history cleanup. Removing a working-tree file does not remove it from Git history, previous releases, or other copies.

## Boundaries for contributions and releases

Pull request verification uses read-only permissions, public dependencies, and disposable test services. Deployment credentials, repository visibility changes, public artifact publication, and production acceptance are not ordinary pull request actions. Fork verification must work with a read-only token and disposable fixtures, and must not require deployment secrets, private hosts, or a maintainer's local environment.

Public-release gates remain pending until their evidence is recorded, including rights and secret review of the tree and intended refs, provenance completion, and verification of the private vulnerability reporting path. Adding community files does not publish the repository or clear retained history. See `.github/SECURITY.md` and `docs/community/open-source.md` in this repository for the full policy.

## Data rules for everyone

- Public contributions use fictional data only. No customer data, credentials, private hostnames, operational logs, or agent transcripts belong in public material.
- Permissions are checked per menu, per item, and per field for read, write, and export. Money fields are never exposed on screen visibility alone.
- AI channels receive only per-field-permitted schema and fictitious data. See [Extensions and AI](extensions-ai.md).
