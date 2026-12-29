# Twenty AI engineering projects

**Status:** plan of 2026-12-25; projects are built in the order of the waves below. It puts the projects that others
recommend next to what exists here. The [plan](PLAN.md) and its principles stay valid: one subject, a number for every
claim, and a simpler baseline.

## How the list was made

Nobody publishes an objective "top 20", and most lists are opinions of blogs and course sellers. So this list counts in
how many of six public project collections a type of project appears, then drops what doesn't fit AI for software
development.

The collections: [13 projects to land an AI job](https://github.com/landedjobs/projects-to-land-an-ai-job) (A),
[86 portfolio projects](https://github.com/landedjobs/ai-engineer-portfolio-projects) (B, whose table is only an excerpt
of its catalogue), [ezzy1231's portfolio](https://github.com/ezzy1231/ai-engineer-portfolio) (C),
[AI engineering hub](https://github.com/patchy631/ai-engineering-hub) (D),
[awesome LLM apps](https://github.com/Shubhamsaboo/awesome-llm-apps) (E), and
[15 production-style projects](https://github.com/divyapasupuleti/ai-engineering-projects) (F). A and B have the same
author. "Named" counts clear and partial matches.

**What job postings say** is less clear than the lists suggest.
[One analysis of 390 postings](https://dev.to/ali_82f3409ed625e8ba8515b/ai-engineer-roadmap-2026-what-390-job-postings-actually-require-3jdo)
finds evaluation in 56%, agents in 50% and RAG in 26%.
[Another, of 4,155](https://interviewstack.io/blog/how-ai-is-changing-ai-engineer-2026), finds agents in 47% and RAG in 40%.
Other counts put evaluation at about 5%. They agree that Python is asked for most, in 71% to 83% where it was counted.
Rust sets this portfolio apart, but it doesn't show that skill.

## The projects

| # | Project | Named in | Checked by | Needs | State |
|---|---|---|---|---|---|
| 1 | **MCP server** for code search and callers | 5 of 6 | Callers found and right, against grep | Nothing | Works, measured |
| 2 | **Evals with a regression gate** | 6 | A planted bug must fail CI | Nothing | Works, measured |
| 3 | **Hybrid search** with reranking | 5 | 600 questions, seven systems | Nothing | Works, measured |
| 4 | **Graph RAG** on calls between functions | 3 | "Who uses it?" questions | Nothing | Works, measured |
| 5 | **LLM gateway:** routing, fallback, retries, budgets | 4 | Injected failures; requests lost, budget overrun | Nothing | [Works](https://github.com/jagadeesh1991/agent-patterns/tree/HEAD/crates/gateway) |
| 6 | **Semantic cache** that refuses unsafe hits | 4 | Wrong hits against cost saved, over all thresholds | Nothing | [Measured: not safe enough](https://github.com/jagadeesh1991/agent-patterns/tree/HEAD/crates/semantic-cache) |
| 7 | **Guardrails:** secrets and personal data | 5 | Planted secrets caught, false alarms | Nothing | [Works, measured](https://github.com/jagadeesh1991/agent-patterns/tree/HEAD/crates/guardrails) |
| 8 | **Tracing:** cost, latency, cause of failure | 5 | Planted faults found | Nothing | [Works, measured](TRACES.md#explain-a-run) |
| 9 | **Text-to-SQL** on the [journal engine](FINANCE.md) | 4 | Same rows as the reference query; no write gets through | Local model | Planned |
| 10 | **Document extraction:** invoice to journal entry | 6 | Fields right; wrong entries posted | Local model | [Measured on plain text](https://github.com/jagadeesh1991/agent-patterns/tree/HEAD/crates/invoice-agent), with permissions that the agent earns. No scans or PDF files yet |
| 11 | **Answers with citations** that can say "I don't know" | 6 | Citation supports the answer; refusals on questions without one | Local model | Search part works |
| 12 | **Attack range** for prompt injection | 4 | Attacks that succeed with each defense | Local model | [Works, measured](ATTACKS.md) |
| 13 | **Agent reliability:** the same task k times | 2 | Share solved every time, not once | Local model | Planned |
| 14 | **Local model benchmark** | 4 | Tokens per second, quality, memory | Local model | Planned |
| 15 | **Coding agent:** upgrades a dependency | 3 | Compiler and tests | Local model, better Claude | Engine works |
| 16 | **Pull request reviewer** | 1 | Known bugs from git history, false alarms | Local model, better Claude | Planned |
| 17 | **Issue triage with approval** (the support agent) | 5 | Labels right; asks when something is missing | Local model | Planned |
| 18 | **Agent memory** | 2 | Is the second run cheaper, and is old memory harmful? | Local model | Planned |
| 19 | **Several agents** research a question | 4 | Against one agent with the same tokens | Claude budget | Planned |
| 20 | **Fine-tuning against a better prompt** | 5 | Same test set, cost and data needed | GPU time | Planned |

**Built in addition:** [old code to Rust](https://github.com/jagadeesh1991/agent-patterns/tree/HEAD/crates/old-to-rust). No list names it, but moving old finance code is a real need, and the old program is a
perfect reference to check an agent against. Of 104 rewrites that passed example tests, 33 were wrong. With a search for differences, 80
of 120 were accepted, and no difference was found in them.

**Left out:** voice agents (4 of 6), and image and video apps, because they don't help to build software. Training a
model from scratch shows other skills than these.

## Waves

Each wave can stop with something complete. A project counts as done with code, tests in CI, a result against a baseline,
a page that says what failed, and a link on nayamgrid.com.

| Wave | Projects | Why this order |
|---|---|---|
| 1 | 1, 5, 6, 7, 8 | No model needed, so results are free and repeatable. Together they are the layer every other project calls through |
| 2 | 14, 11, 9, 10 | 14 finds a local model that is good enough. 9 and 10 use the finance engine |
| 3 | 12, 13, 17, 18 | Agents under attack, repeated, with a person in the loop |
| 4 | 15, 16, 19, 20 | The hardest, and they need a budget to be convincing. They lead into the software factory |

**The rule against sprawl still holds:** one project at a time. Three finished ones are worth more than twenty started.

## How they fit together

```
 people and editors ──► 1 MCP server ──► 3, 4 search ──► 11 answers with citations
                                              │
 15 coding agent, 16 reviewer, 17 triage, 19 several agents   (engine: ai-harness, memory: 18)
                                              │
                     5 gateway ──► 6 cache ──► 7 guardrails ──► model: 14 local, or Claude
                                              │
                     8 traces ──► 2 evals, 13 reliability ──► 12 attacks, 20 fine-tuning
```

| Repository | Projects |
|---|---|
| `agent-patterns` | 1 to 4, 5 to 7, 11 to 14, 16, 18 to 20, one crate each |
| `rust-agent-harness` | The engine, 8 |
| `software-factory` (later) | 15, 17 |
| `factory-sandbox` | The journal engine that 9 and 10 use |
