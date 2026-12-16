# Test Case Map

The [main table](cases.csv) contains 1513 routes and 168 files requiring review to determine whether they are genuine background jobs. Generate with `python3 scripts/docs/foundation-trace.py`; verify with `--check`.

Look up each route's `case_id` in the [intents](../intents/) files via `semantic_basis`. The `.allow`, `.deny`, and `.failure` suffixes correspond to the expected-outcome columns in that row. The `intent` and `permission` fields state the designed task and conditions. The owner must compare them against actual behavior and policy before decommissioning the legacy system. Crate names are search aids only.

[Route groups](aliases.csv) collect parallel views and matching URLs; review host and app before treating them as interchangeable. A job-named file may be only an employee page or UI tool, so check its registration in [Rust](../mounts/) and its actual callers before proceeding. Generating this table certifies and retires no feature.
