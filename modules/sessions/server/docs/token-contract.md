# Token and stored-id contract

`create_session` returns both values in `SessionView`: `token` is the raw
bearer secret (shown once, only on creation) and `id` is its stored digest
(`digest_token(token)`). Listings expose only `id`; `token` is `None` there.

Which presented value each operation accepts:

| Operation | Raw token | Stored id (digest) |
| --- | --- | --- |
| `revoke_session` | accepted | accepted |
| `revoke_other_sessions` (current session) | accepted | accepted |
| `renew_session_if_due` | accepted | rejected (`SESSION_NOT_FOUND`) |
| `list_sessions` current marking | matched | matched |

Renewal digests the presented value unconditionally, so presenting a listed
`view.id` can revoke that session but can never renew it. Handlers that
renew must retain the raw token from creation or from the credential the
client presented; handlers that only have the listed id may revoke but must
not attempt renewal. Both values are 64 lowercase hex characters; anything
else fails closed with `SESSION_NOT_FOUND` before any hashing.
