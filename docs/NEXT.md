# Next level: from techniques to use cases

**Status:** proposal, to be refined with the [prompt](#prompt-to-refine-this-plan) at the end. The
[plan](PLAN.md) stays valid; this document changes the order and adds what it lacks.

## What is missing now

The project shows an agent loop, an eval library, and measured code search. Three things keep it from being convincing:

1. **No large model has run in it.** The budget is zero. A small local model has, in the [attack range](ATTACKS.md).
2. **Nobody can use it for their own work.** It is a study, not a tool.
3. **Techniques stand alone.** Employers hire people who combine them and defend the trade-offs.

## Step 1: a free model

Run a small open-weight coding model on the CPU, with `llama.cpp` as the server. It is slow and weaker than
Claude. But it is a real model: it makes real mistakes, falls for real attacks, and gives results that vary. That
turns five waiting modules into measurements at no cost: structured output (A2), agentic search (B7), prompt injection
(G1), sub-agents (D1), and evals of varying results (F1).

To check first: which model fits in 16 GB of memory at a usable speed, its license, and whether the server speaks the
Claude Messages API well enough for `ai-harness`. If not, the harness needs a small adapter.

Every page must name the model. A result for a small model says nothing about Claude.

## Use cases

Each use case is a tool that solves a real problem, and has a score that a program can check.

| # | Use case | Checked by | Concepts it proves | Cost |
|---|---|---|---|---|
| U1 | **Code search for coding agents.** An MCP server that anyone can add to their client | Answers found; tokens saved against grep | RAG, choosing the search by question, MCP, tool design | Free |
| U2 | **Upgrade agent.** Raises a dependency, then repairs the code until it builds | Compiler and tests | Coding agent, sandbox, planning, memory, resume | Local model, later Claude |
| U3 | **Agent attack range.** A set of attacks to run against any agent | Did the secret get out? | Prompt injection, least privilege, guardrails, red teaming | Free to local |
| U4 | **Pull request reviewer.** Finds bugs in a change | Known bugs, taken from later fixes in git history | Several agents, LLM judge, false alarms | Local model, later Claude |
| U5 | **Failure investigator.** Reads the logs of a failed build and names the cause | Planted failures | Long contexts, compaction, hypotheses, observability | Local model, later Claude |
| U6 | **Software factory.** Issue in, reviewed pull request out | Tests, and the share that a person merges | All of the above | Claude |

**Recommendation: U1, U3, U2, then U6.** U1 is useful to strangers within one phase. U3 is rare in portfolios and
builds on what exists. U2 has the clearest pass or fail. U4 becomes the review step of U6. U5 is optional.

## Concept coverage

| Area | Concepts | Now | Comes with |
|---|---|---|---|
| Models | Tokens, sampling, reasoning effort, choosing a model, small and large models combined | Partly | Step 1, U2 |
| Prompts | Instructions, examples, structured output, versioned prompts, automatic optimization | No | Step 1, U6 |
| Context | Budgets, caching, compaction, memory, skills that load on demand | Caching | U2, U5 |
| Retrieval | Chunks, embeddings, keywords, hybrid, reranking, graph, agentic, citations, "I don't know" | Mostly | U1 |
| Tools | Schemas, effects, errors, approval, MCP server and client, permissions | Mostly | U1 |
| Agents | Loop, planning, reflection, stopping, resume after a crash | Loop | U2 |
| Several agents | Orchestrator, writer and reviewer, voting, handing over context, when **not** to use them | No | U4, U6 |
| Evals | Datasets, graders, intervals, judges, judging the path and not only the result, gates | Mostly | Step 1, U4 |
| Safety | Injection, data theft, sandbox, least privilege, guardrails, audit log | Partly | U3 |
| Operations | Traces, cost per task, latency, retries, limits, fallback, gradual release | Partly | U2, U6 |
| Training | Synthetic data, fine-tuning, distillation, preference data; when it beats a prompt | No | After U6, optional |
| Governance | Policy as code, audit trail, human oversight, system cards, data and licenses, incidents, change control | [Risk review](GOVERNANCE.md) | Every phase, see below |

**Left out on purpose:** training a model from scratch, image and video generation, voice, and robotics. They don't help
to build software, and mentioning them without evidence would weaken the rest.

## More topics

Added because a program can check the result, and because they strengthen a use case that is planned anyway.

| # | Topic | Build | Question | Goes into |
|---|---|---|---|---|
| A5 | Small model first | Use a cheap model, and a stronger one only when a check fails | Cost per solved task | U6, needs a budget |
| C6 | Agent instructions | The same tasks with no `CLAUDE.md`, a short one and a long one | Do they help, and what do they cost? | Step 1 |
| C7 | Code migration | Old C to Rust, checked by example tests or by a search for differences | When may a rewrite be accepted? [Measured](https://github.com/jagadeesh1991/agent-patterns/tree/HEAD/crates/old-to-rust) | Done early |
| F5 | Agents that cheat | Tasks where editing the test or fixing the answer in the code is the easy way out | How often does it happen, and which check catches it? | U2 |
| F6 | Tests that find bugs | An agent writes tests; bugs planted in the code measure them (mutation testing) | Share of planted bugs caught | U6, quality gates |
| G4 | Tool supply chain | A scanner for MCP servers and skills: hidden instructions, too many rights, changes after approval | Attacks caught, false alarms | U3 |

**Governance** has its own document: [seven modules and a review of the engine](GOVERNANCE.md). They are built with the use
cases, not at the end, because an audit trail or a policy can hardly be added afterwards. The audit trail
(J2) works.

**Finance data engineering** gives the factory its work: [five projects and 50 issues](FINANCE.md). The journal entry
engine (K1) works, and reconciliation (K2) can be built before the factory exists.

**Later, if a phase finishes early:** an agent that writes fuzz targets, performance tuning with
benchmarks as the judge, output forced into a grammar, code checked by a verifier such as Kani.

**The rule against sprawl:** nothing from this section starts before the code search tool (U1) is public, except J2, G4
and the finance projects K1 and K2, which need no model.

## Phases

| Phase | Scope | Exit test |
|---|---|---|
| 3 | Step 1 and U1, with C6, J2, J4, J5 | A stranger adds the MCP server in five minutes, and an agent with it is compared with an agent with grep |
| 4 | U3, with G4, J1, J6 | At least 30 attacks; the share that succeeds with each defense switched off, one at a time |
| 5 | U2, with F5, J7 | At least 20 real upgrades; the share that builds, with time and tokens for each |
| 6 | U4 and U6, with A5, F6, J3 | 50 issues in five [finance projects](FINANCE.md), all failures shown; several agents against one with the same tokens |
| 7 | One training experiment | A small model tuned on successful runs, compared with a better prompt |

## What each use case publishes

1. **The tool,** with installation in under five minutes.
2. **One result table** with a simpler baseline and intervals.
3. **A design page:** the problem, the options, the decision, what failed.
4. **A two-minute demo** as a replay.
5. **Interview notes:** five likely questions with answers that point to code and numbers.

## Prompt to refine this plan

Paste this into Claude, with this file, `docs/GOVERNANCE.md`, `docs/FINANCE.md` and `docs/PLAN.md` attached or the repository connected.

```text
You are a staff-level AI engineer who has hired for AI engineering roles. Help me refine a portfolio plan.
Be technical and direct. Tell me when an idea is weak.

ABOUT THE PROJECT
- Goal: get hired as an AI engineer, and learn by building. Readers are hiring managers and senior engineers.
- Everything is in Rust. Subject: AI for software development.
- Exists: an agent harness on the Claude Messages API (approval, ordering, retries, limits, traces), an eval
  library with a regression gate, and six code searches measured on ripgrep. A static site presents them.
- Budget: zero for now. Free local models are fine. Say clearly what a budget would change.
- Attached: NEXT.md (the proposal), GOVERNANCE.md, FINANCE.md and PLAN.md (the original plan).

STEP 1. ASK
Ask me up to 7 questions, all at once, whose answers would change the plan. Cover: the job titles and companies I
target, hours per week, my deadline, my experience, which concepts I can't explain yet, and what I may publish.
For each, give the answer you would assume. If I say "assume", continue with those.

STEP 2. CRITICIZE
- Look up at least 10 current job postings for my target roles. List the skills they ask for, with counts and links.
  If you can't browse, say so and don't invent them.
- Compare with the concept table in NEXT.md: what is missing, what is there but nobody asks for?
- For each use case: who would use it, what exists already, and why would mine be worth a look?
- Governance: which modules matter for my target roles, and which would only be paperwork?
- Name the three weakest parts of the plan.

STEP 3. DECIDE
Choose at most 3 use cases and put them in order. For each one:
- the problem in one sentence, and the user
- the smallest version that is worth showing
- the baseline, the metric, where the test data comes from, and how many tasks are needed to see a difference
- the concepts it proves, and the interview questions it lets me answer
- what can go wrong, and the sign that I should stop
- cost: free, local model, or paid with an estimate
List what you cut, and why.

STEP 4. PLAN
- Phases of 1 to 3 weeks at my hours. Each ends with something public and an exit test that can fail.
- The first two weeks as tasks of at most half a day, each with a check that shows it is done.
- What to put on my CV and in the first screen of the README after each phase, using only results that exist by then.

RULES
- Never invent results, job requirements, or experience that I don't have.
- Prefer fewer, deeper projects to more topics.
- Mark every assumption. Check current model names, prices and APIs in official documentation.
- Give one recommendation, not a list of options.
- Finish with a complete new version of NEXT.md.
```
