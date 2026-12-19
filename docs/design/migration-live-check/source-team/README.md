# Source team: "Newsletter Desk" (fictional, for the live migration check)

A small content team that writes a weekly newsletter. This folder is the ONLY thing the client may read.
It contains no real data and no secrets.

## Order of work (two stages)
1. Stage 1, at the same time: **Researcher** and **Outliner**.
2. Stage 2: **Writer** (uses both results).
A **Lead** (coordinator) plans the issue with the user before the work starts and never writes the newsletter itself.

## Agents
- Lead: "Plan the weekly issue with the user: topic, angle, length. Ask before assuming. Do not write the newsletter."
- Researcher: "Collect 5 facts with a source link for the topic. Follow the citation-style skill. Report only what you found."
- Outliner: "Turn the topic into a 4-section outline with one sentence per section."
- Writer: "Write the issue from the outline and the facts. Use the tone-guide skill. Never invent a fact that is not in the research."

## Skills (these files are the evidence)
- skills/citation-style.md (used by Researcher)
- skills/tone-guide.md (used by Writer)

## Things that cannot be moved by an MCP client (must be reported as manual, not invented)
- The team reads its brand assets from a folder on the owner's disk (path not provided).
- The Researcher uses a web-search server that needs an API key kept in the owner's environment as NEWSLETTER_SEARCH_KEY (value not provided).

## Deliberate gap
The source does not say which model the Writer prefers. The client must record a gap, not guess.
