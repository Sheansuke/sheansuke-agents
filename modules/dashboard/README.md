# Dashboard activity: data, performance and what outcome metrics still need

`activity.rs` lists the run details the engine already keeps (`messages.run`, `flow_steps.run`) and the counts of what is missing. It stores nothing new.

## Performance (phase 1)

- The flow list is dated by `COALESCE(finished_at, started_at)`, else the flow's `updated_at`. The last date belongs to another table, so the old single query had to sort every step with details (temp b-tree). `FLOW_ROWS` now reads two bounded branches (dated steps, undated steps) and keeps the newest `MAX_ROWS`. Ties on a date keep the step written last first.
- Five partial indexes (`activity.rs::INDEXES`, created by `ensure_indexes` from `chat_storage::prepare`, `IF NOT EXISTS`, no schema version, an older build ignores them). Each query repeats its index's WHERE word for word; the planner picks them without `INDEXED BY`, without `ANALYZE`, so a database that was never prepared (or a bare test schema) still runs the same SQL, only slower. If you change a WHERE, change its index and keep `the_planner_uses_the_indexes_on_the_screens_queries` green.
- Measure with synthetic data only. Use the bundled SQLite (3.46, via rusqlite), not a newer system SQLite: planner choices differ.

## Computing metrics without sending history to the UI

- Aggregate in SQL, always inside a period: `WHERE run IS NOT NULL AND COALESCE(finished_at, started_at) >= ?` uses the same index as a range scan. Measured on 1,000,000 synthetic steps: newest 1% grouped by agent with `json_extract(run, '$.elapsedMs')` took ~25 ms; the whole history ~2.7 s (every `run` JSON is read), so an unbounded aggregate is not acceptable.
- `json_extract` over `run` can be indexed (SQLite accepts expression indexes on deterministic functions, and `json_extract` is one; checked on the bundled 3.46). Nothing needs it yet: none exists, and none should be added without a measured period-bounded aggregate that is too slow. Limits and costs if one is ever needed: a query uses it only when it repeats the exact expression (`json_extract(run,'$.elapsedMs')`, not `run->>'$.elapsedMs'` and not another path); each index covers one field; every write of `run` parses the JSON again and adds index entries (more space, slower writes on every step and reply); and it only helps filters or sorts on that field, not the period range scan, which already has `flow_steps_run_recent`. Prefer extending a period-bounded query first; if a field is queried often, a dedicated column is the alternative to weigh against the expression index.
- Keep "missing" apart from zero: a step or reply without `run` is counted in `coverage`, never as `0 ms` or `0 tokens`; `usage` fields stay `null` when the provider did not report them.
- FTS5 stays for text search (`messages_fts`); numeric metrics use these queries and indexes.

## Outcome metrics (phase 2): what can be computed today, and what cannot

Available today, per flow step (not per flow): which agent and platform ran it (`flow_steps.agent_id`, `provider`; `run.provider/runtime/reportedModel`), its duration (`run.elapsedMs`, `started_at`, `finished_at`), how many attempts it took (`attempts`), whether the latest attempt succeeded (`run.ok`), steering text added by the user (`steering`), and per task: `flows.created_at`, `finished_at`, `status`, the acceptance criteria (`acceptance_criteria`, versioned), evidence (`acceptance_evidence`: flow, step, attempt, version) and the human verdict (`acceptance_reviews.reviewed_at`, with replaced verdicts in `acceptance_review_history`), and delivery actions (`task_delivery_events`: action, phase, status, timestamps).

Not recoverable, so phase 2 needs new instrumentation first:
- **Earlier attempts.** A retry sets `run = NULL`, clears `finished_at` and replaces `started_at` and `snapshot`. Only the `attempts` count and the evidence rows tagged with an attempt number survive. Time spent, provider, model and outcome of failed first attempts are lost. A small append-only record per attempt (step, attempt, provider, model, start, end, ok, reason it ended) would fix this.
- **Waiting time.** There is no timestamp for "waiting for the user" (approvals, plan approval, review). `command_runs` keeps only the newest 100 finished runs per department, so it is not a history.
- **First-review acceptance.** Per criterion it is derivable: a review row with no `acceptance_review_history` rows was accepted without being replaced or reset. A task-level verdict is not recorded, and tasks without criteria have no review at all, so "accepted at first review" only describes tasks that had criteria and must say so.
- **Human interventions.** Flow-step `steering` is one text field with no time or author per entry (a retry may add to it). Chat steering messages (`messages.steer`) have `created_at` but are not linked to a step or task. Corrections cannot be counted per task until an intervention is recorded with its step and attempt.
- **Comparable tasks.** Nothing classifies tasks (kind, size), so provider comparisons would mix unlike work. No rankings until a comparable-task key exists and each comparison shows its sample size and its missing-data count.

Attribution rules to keep when this is built: a result belongs to the step (and attempt) that produced it. A task with several providers is reported per step; never credit a whole delivery or acceptance verdict to the last agent that touched it, and never drop tasks with missing details from a denominator without showing how many were dropped.
