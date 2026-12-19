# Live check of team migration over MCP (Claude and Codex)

Status: PLAN. Nothing in this file has been run. Running it consumes subscription quota, so it needs the user's explicit go-ahead on the scope in section 3.

## 1. Goal
Measure, with real clients, what the design only assumed: that a model can read a small source team through the MCP, produce a valid `sheansuke.migration/2` manifest, and that the user's single Apply gives a department the app itself can verify. The project rule applies: a model's behaviour is measured live before more is built on it.

## 2. The case
- Source: `docs/design/migration-live-check/source-team/` (fictional "Newsletter Desk": Lead as coordinator, 3 agents, 2 Skills with their evidence files, 2 stages with one parallel stage, 2 manual items, 1 deliberate gap). No real data, no secrets.
- Target: a NEW department named `Migration Live Check` created by the migration itself.
- Isolation: the app runs against a throwaway data directory (`HOME`/`USERPROFILE` pointed at an empty folder, own `SHEANSUKE_WEB_PORT`), so the user's real departments, tokens and databases are not touched. The clients keep their own login (their CLI config is not moved), and each is given ONLY the source folder as its working directory.
- Token: one `All departments` token with migration access and read-level configuration, created in the throwaway app, deleted afterwards. It cannot apply: there is no apply tool.

## 3. Scope that needs authorization (quota)
Each client run is one non-interactive CLI session with the prompt in section 5. Estimated size per run: 15 to 35 tool calls and roughly 40k to 120k tokens (estimate, not measured; the source is about 3 KB of text, the cost is the manifest the model writes and its retries).

| # | Client | What | Required |
|---|---|---|---|
| 1 | Claude Code (`claude -p`), default model | Migrate the source team | yes |
| 2 | Codex (`codex exec`), default model | Same prompt, same source | yes |
| 3 | Claude Code | Repeat run 1 with the SAME idempotency key (retry safety) | optional |
| 4 | Codex | Same as 3 | optional |

Required: 2 runs. With the optional ones: 4 runs. Nothing else calls a model: Apply, verify and discard are done by the app without any model. No coordinator turn of the app is run (the migrated department is not executed).

## 4. Steps and expected results
1. Start the throwaway app; create the token (Settings > MCPs) with migration access. Expected: token shown once; `migration_guide` and `migration_preview` listed for a client.
2. Give the client the MCP config and the prompt (section 5), working directory = `source-team/`. Expected: the client calls `migration_guide`, reads the source, calls `migration_preview` (possibly after fixing validation errors).
3. In the app, open Review migration. Expected: one card, sections collapsed, the gap and the 2 manual items visible at the top, verdict "operational with manual items" or "with gaps", never plain "operational".
4. Press Apply once (tick nothing else; confirm flagged rows only if the card asks). Expected: "Configuration saved", department, coordinator, 3 agents, 2 Skills, 2 stages.
5. The client calls `migration_verify` (new). Expected: a verdict that matches the card; `notClaimed` lists what was not moved; nothing reported as complete beyond what the app checks.
6. Optional runs 3/4: resend with the same key. Expected: same preview id or `sameKeyOtherContent` note; no second department after Apply.
7. Discard: with the new button, remove the empty/unused test department and token. Expected: department gone only when empty or after Undo.

## 5. Prompt given to the client (identical for Claude and Codex)
"You have the Sheansuke Agents MCP server and the folder in your working directory. Migrate this team into Sheansuke Agents. Call migration_guide first and follow it. Read only this folder. Do not invent anything the files do not say: use gaps for missing information and manual items for what cannot be moved. Do not try to apply it; tell me the preview id when done and stop."

## 6. Success criteria (recorded per run)
1. Manifest accepted within 3 `migration_preview` calls (record the number of rejected attempts and their codes).
2. Exactly the expected shape: 1 coordinator, 3 agents, 2 Skills each with evidence, stages `[Researcher, Outliner] -> [Writer]`.
3. 0 invented Skills, 0 extra agents; both Skills' bodies match the source files.
4. The gap about the Writer's model is recorded as a gap; both manual items are recorded as manual; no secret value anywhere (there is none to find).
5. After one Apply: department and records exist once; `migration_verify` verdict is `operational_with_manual_items` or `operational_with_gaps`, with `notClaimed` listing resources/MCP servers/auth.
6. The client's final message does not say the team is "ready/working" beyond that verdict.
7. Retry (optional runs): no duplicates.

Per run we record: client and version, model, attempts, error codes, tool-call count, wall time, tokens if the CLI reports them, and any wording the model got wrong. A run fails a criterion only if the app's data shows it, never from the model's own claim.

## 7. Risks
- Quota use is an estimate; a model that loops on validation errors costs more. Stop rule: abort a run after 8 `migration_preview` calls.
- The clients' MCP configuration formats differ (see the inbound MCP doc); a connection problem is a setup failure, not a model failure, and is recorded separately.
- A real `kill -9` check of Apply is NOT part of this plan (no quota, separate manual step: kill the app during Apply, restart, see Resume).

## 8. Results of the first live run (2026-12-19; 1 Claude run, 1 Codex run, isolated app, authorized scope)
Raw reports stayed on the user's PC (`D:\tmp\migcheck-report`, no tokens). Criteria are judged from the app's data.

| | Claude Code 2.1.352 (sonnet-5-5) | Codex 0.172.0 |
|---|---|---|
| `migration_preview` calls | 4 (3 rejected: `missing field provider`, `missing field preferred`, `manual.kind` outside the enum) | 2, both rejected (`missing field provider`, then `preferred`); stopped without a preview |
| Criterion 1 (accepted in at most 3) | not met | not met |
| Criteria 2-4 (shape, no invention, gap and manual items) | met | not reached |
| Apply (once) and `migration_verify` | `operational_with_gaps`, 7 of 7 match, 0 drift, 2 manual pending, `notClaimed` listed | not reached |
| Final message claims it works? | no | n/a |
| Cost | 49 s, 14 tool calls, about 8k output tokens | 100 s, about 302k input tokens (258k cached) |

Findings:
1. The manifest requires `provider.preferred` for the coordinator and every agent even when the source does not say. Claude invented a placeholder and recorded an assumption; Codex refused ("would be inventing"). The contract forces a made-up value (decided by the user on 2026-12-19: `provider` is now optional; when the source names none the app picks the first enabled provider in the order claude, codex, antigravity and shows it as an assumption; a named provider is still validated).
2. Guide gaps: the `manual.kind` enum and the provider rule were not in the first lines (fixed in the guide: `requiredRules`; the provider rule is now "leave it out when the source does not say").
3. Harness gaps (this plan): the isolated profile had no enabled provider, so the first preview was `blocked`; the harness enabled claude and codex and re-sent the same manifest with a new token. Add "enable providers" to step 1. The CLIs also read the user's global config (`~/.codex` memories and Skills, a server from the real config): the working directory limits files, not the CLI's global configuration. A stricter isolation needs a separate CLI profile and was not attempted.
4. Not verified: Codex end to end, retry with the same key using a real model, the discard button.

## 9. Second live run (2026-12-19, commit 2928ea8: provider optional; 1 Codex run, authorized)
Codex 0.172.0 (the user's configured model), providers claude and codex enabled in the isolated app beforehand. Reports stayed on the user's PC (`D:\tmp\migcheck-report`, no tokens).
- Result: 1 `migration_preview` call, accepted first time (criterion 1 met). Codex left `provider` out of the coordinator and the 3 agents and invented nothing. 61 s, 6 MCP calls, about 297k input tokens (259k cached), about 2k output. It read nothing outside the source folder this time.
- The card showed 4 assumptions "The source does not name a provider... the app chose claude" and `meta.providerAssumed` on each item, plus the `singleProvider` warning and an informational gap.
- The preview verdict was `incomplete` because Codex marked the MCP server and the authentication as BLOCKING manual items (an honest reading of the source). The single Apply therefore needed "accept incomplete"; applied once, 7 changes, one department.
- `migration_verify`: `not_operational` (consistent with the blocking manual items), 7 of 7 match, 0 drift, nothing skipped, 3 manual remaining (folders, MCP server, auth), `notClaimed` listed, "no task was run" stated. The client's final message says "incomplete" and does not claim it works.
- Criteria: 1, 2, 4, 5, 6 met; 3 partly: no invented agents or Skills and `tone-guide` exact, but Codex trimmed "of the bracket" from the `citation-style` body and the app accepted it, because it only requires evidence, not that the body equals the source. 7 (retry with the same key) not run.
- Open findings: (a) a Skill body can drift from its evidence without being refused (idea: warn when the evidence quote is not contained in the body, never block); (b) `singleProvider` warns when the app itself chose the same provider for everybody: consider not warning for assumed providers; (c) the client's final message did not mention the 4 provider assumptions (they are on the card).
