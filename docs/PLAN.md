# Plan: a public reference for building software with AI agents

**Status** on 2026-12-25 (Cloudflare facts were checked the day before). The proposal for what comes next is
[NEXT.md](NEXT.md), and the order of the projects is in [PROJECTS.md](PROJECTS.md).

| Phase | Done | Missing |
|---|---|---|
| 0. Skeleton | Engine, CI, docs, [site](https://agents.nayamgrid.com) with a scripted replay | A run on Claude (needs a budget) |
| 1. Measurement | F1 and F3 in `agent-patterns` | A2 to A4 and F2 (need a budget) |
| 2. Retrieval | B1 to B6, measured on ripgrep | B0 and B7 (need a budget or a local model) |

**No paid services for now.** Model calls, Workers Paid and live runs wait until there is a budget. Until then,
modules use scripted replies or free local models, and every page says which.

## Goal

One place that shows, with running code and measured results, how AI is used to build software: from a
single prompt to a software factory that turns an issue into a reviewed pull request. It serves two readers:

- **You**, as a reference to copy from.
- **Someone judging your skills**, who should understand in two minutes what you built, see it work,
  and find numbers that support each claim.

## Principles

1. **One subject throughout.** Every module works on software development: searching code, answering
   questions about it, changing it, reviewing it. The parts then build on each other, and the
   factory at the end uses them all.
2. **Measure, don't list.** Each module answers one question with a number, such as "does reranking
   help on code search?". A negative result is published too.
3. **Compare with something simpler.** RAG against putting the files in the context. Many agents
   against one agent with the same token budget.
4. **Replays for the public, live runs for you.** Visitors watch recorded traces of real runs. That
   costs nothing per visit and can't be abused. Live runs sit behind a login and a spending limit.
5. **Rust everywhere.** The only exceptions are HTML, CSS, SQL, and a little browser JavaScript.

## Repositories

Five in total: this one and four new ones.

| Repository | Holds | Why it is separate |
|---|---|---|
| `rust-agent-harness` (crate `ai-harness`, exists) | The engine: loop, tools, approval, limits, traces. Later: memory, sub-agents, MCP, resume | A library with its own versions; the others depend on it |
| `agent-patterns` | One Cargo workspace, one small crate per technique, plus the shared eval runner and results | The reference. One repository keeps the comparisons on the same data |
| `software-factory` | The flagship: issue in, reviewed pull request out | A product with its own releases and permissions |
| `factory-sandbox` | A small, real Rust project that the factory works on | Its issues and pull requests are the public evidence. The factory's token reaches only this repository |
| `nayamgrid-agents` | The site at `agents.nayamgrid.com`: pages, trace viewer, live-run gateway | Deploys on its own schedule and holds the Cloudflare configuration |

A repository per technique would look like more, but it would mean many thin repositories and results
that can't be compared.

## Coverage

"Question" is what the module's published number answers. Phases are described below.

### A. Foundations

| # | Module | Build | Question | Phase |
|---|---|---|---|---|
| A1 | Agent loop | Done, in `ai-harness` | Does it stop, recover and replay correctly? | done |
| A2 | Structured output | Turn a bug report into a typed issue | How often is the output valid and correct? | 1 |
| A3 | Context and caching | Same task with and without prompt caching | What share of input cost is saved? | 1 |
| A4 | Model and effort choice | One task set over several models and effort levels | What is the cheapest setting that still passes? | 1 |

### B. Retrieval (RAG)

| # | Module | Build | Question | Phase |
|---|---|---|---|---|
| B0 | No RAG | Put the relevant repository in the context | The baseline to beat | 2 |
| B1 | Basic RAG | Fixed-size chunks, embeddings, top k, citations | Recall@k, and are the citations right? | 2 |
| B2 | Code-aware chunks | Split by function and type with tree-sitter | Gain over B1 | 2 |
| B3 | Hybrid search | Keyword (BM25) plus vector, merged | Gain on identifier queries | 2 |
| B4 | Reranking | A second model orders the candidates | Gain against added latency | 2 |
| B5 | Contextual retrieval | Add file and type names to each chunk before indexing. Later: a description by a model | Does it help? | 2 |
| B6 | Graph RAG | Graph of calls, types and modules | Gain on "what breaks if I change this?" | 2 |
| B7 | Agentic RAG | The agent chooses among search, grep and read | Gain over the best fixed pipeline, and cost | 2 |

### C. Single agents

| # | Module | Build | Question | Phase |
|---|---|---|---|---|
| C1 | Coding agent | Edit, build and test in a sandbox | Share of tasks solved | 3 |
| C2 | Planning | Plan first, then act | Does a plan raise the solve rate? | 3 |
| C3 | Memory | Notes that persist between runs | Does a second run get cheaper? | 3 |
| C4 | Long runs | Compaction, checkpoints, resume after a crash | Does it finish after being killed? | 3 |
| C5 | Human control | Approve, edit or reject an action; interrupt | Is every change gated? | 3 |

### D. Several agents

| # | Module | Build | Question | Phase |
|---|---|---|---|---|
| D1 | Orchestrator and workers | A lead splits the work among sub-agents | Better than C1 with the same token budget? | 4 |
| D2 | Writer and reviewer | One writes, one critiques, repeat | How many real bugs does the reviewer catch? | 4 |
| D3 | Best of n | Several attempts, tests choose | Gain per extra attempt | 4 |
| D4 | Specialist reviewers | Security, performance and correctness reviewers | Overlap and false alarms | 4 |

### E. Protocols

| # | Module | Build | Question | Phase |
|---|---|---|---|---|
| E1 | MCP server | Offer the code search from B as MCP tools | Does it work in an existing client? | 3 |
| E2 | MCP client | Let the harness use any MCP server | Are its tools gated like local ones? | 3 |
| E3 | Skills | Instructions that load only when needed | Context saved | 3 |
| E4 | Agent to agent (A2A) | Call an agent from another vendor or framework | Optional: include only if a partner agent exists | 6 |

### F. Quality and operations

| # | Module | Build | Question | Phase |
|---|---|---|---|---|
| F1 | Eval runner | Versioned tasks, repeated runs, confidence intervals | Is a difference real or noise? | 1 |
| F2 | LLM judge | A judge checked against your own labels | How often does it agree with you? | 1 |
| F3 | Regression gate | CI fails when a score drops | Does it catch a planted regression? | 1 |
| F4 | Observability | OpenTelemetry traces with cost per step | Where do time and money go? | done |
| F7 | LLM gateway | Retries, a second model, budgets; against simulated outages | Which requests are lost when a model fails? | done |
| F8 | Semantic cache | Reuses answers to similar questions; refuses risky matches | How often is a reused answer wrong? | done |
| F9 | Guardrails | Hides secrets and personal data before a request leaves | What still gets through? | done |

### G. Security

| # | Module | Build | Question | Phase |
|---|---|---|---|---|
| G1 | Prompt injection tests | Attacks hidden in code, issues and documents | Share of attacks that succeed, before and after | [done](ATTACKS.md) |
| G2 | Sandboxing | No secrets inside, network limited to an allowlist | Can a hostile build script get out? | 3 |
| G3 | Least privilege | Read, write and publish in separate agents | What can a hijacked agent still do? | 4 |

### H. Software factory (flagship)

`issue → triage → spec → plan → code → test → review → pull request → human merge`

| # | Module | Build | Question | Phase |
|---|---|---|---|---|
| H1 | Triage and spec | Turn an issue into acceptance tests, or ask for what is missing | Does it ask when it should? | 5 |
| H2 | Build line | C1 in a sandbox per issue, several issues at once | Share of issues solved, cost and time each | 5 |
| H3 | Quality gates | Tests, lint, D2 and D4, coverage of the changed lines | Bugs that get past the gates | 5 |
| H4 | Delivery | Opens a pull request with its evidence; a person merges | Share merged without edits | 5 |
| H5 | Feedback | Rejected pull requests become new eval tasks | Does the solve rate rise over time? | 5 |

### I. Advanced (choose after phase 5)

- **Automatic prompt optimization** against the evals from F.
- **Programmatic tool calling:** the model writes code that calls tools, to save round trips.
- **Local models:** the same evals on an open-weight model.
- **Fine-tuning or distillation** of a small open model from successful traces.
- **Computer use** to test a web interface.

Choose one or two and do them well.

## Phases

Each phase ends with something public. Don't start the next one before the current exit test passes.

| Phase | Scope | Exit test |
|---|---|---|
| 0. Skeleton | Finish the engine basics: first real run, CI, license. Site live with one replay | A stranger can open the site and step through a real run. Until there is a budget: a scripted one, marked as such |
| 1. Measurement | F1 to F3, A2 to A4 | A planted regression fails CI |
| 2. Retrieval | B0 to B7 on one public Rust codebase | One table compares all eight on the same questions |
| 3. Agents | C1 to C5, E1 to E3, F4, G2 | The agent solves tasks in a sandbox and survives being killed |
| 4. Several agents | D1 to D4, G1, G3 | A same-budget comparison with C1, whatever it shows |
| 5. Factory | H1 to H5 | Ten real issues in `factory-sandbox` handled from start to finish, all failures shown |
| 6. Advanced | One or two of I, optionally E4 | The same standard as every other module |

If time runs short, phases 0, 1, 2 and 5 with a basic C1 make the strongest showcase.

## Publishing to nayamgrid.com

What is there now: the zone is on Cloudflare's Free plan, with 10 Workers, one D1 database, no
Vectorize index and no AI Gateway. `agents.nayamgrid.com` is unused.

```
visitor ──► static pages and recorded traces, generated by a Rust program (phase 0)

Later, with a budget:
you ──► Cloudflare Access ──► Worker ──► Container: ai-harness binary ──► AI Gateway ──► Claude
                                │
                                └─► D1: runs, scores, costs
```

- **Static first.** Replays are rendered to HTML when the site is built, so no Worker code runs.
- **Worker in Rust** once live runs start, with the `worker` crate, which has the container and D1 bindings.
- **Container for live runs.** The harness doesn't compile to WebAssembly today, because of the Tokio
  features it uses. A container runs the normal binary and scales to zero.
- **Search index inside the container image**, with local embeddings. One codebase is small enough
  that it needs no hosted vector database.
- **AI Gateway** holds the budget for model calls and blocks requests above it.
- **Look:** the NayamGrid standard (dark page, Outfit and Inter, 72px header, shared footer).
- **Releases:** preview at `agents-dev.nayamgrid.com`, then your explicit yes, then production.

Each module page has the same parts: the question, a diagram, a replay, the result table, the cost,
what failed, and a link to the code.

## Cost

- **Static pages and replays:** can run on the free plan, within its 100,000 requests a day and 10 ms of
  CPU time per request.
- **Live runs:** need Workers Paid, $5 a month plus usage, because containers aren't on the free plan.
- **Model calls:** `claude-opus-5-6` costs $4 per million input tokens and $20 per million output
  tokens; `claude-haiku-5-5` costs $0.10 and $0.50 for prompts up to 100,000 tokens. Evals will be
  the largest cost, since every task runs several times. Phase 1 measures the cost per task before
  anything large runs.

Cloudflare's own Workers spending limit covers the whole account: reaching it would also stop your other
sites. Use the AI Gateway budget and a limit on concurrent containers for this project instead.

## Risks

| Risk | Answer |
|---|---|
| Too broad to finish | The phase exit tests, and the short version above |
| Model costs run away | A budget per run (exists), per eval run, and at the gateway |
| The factory runs hostile code | A sandbox per issue, no secrets inside, a token for one repository, a person merges |
| Results are noise | Repeated runs and confidence intervals from phase 1 |
| Private data becomes public | Only public code as data; traces are scanned and reviewed before publishing |
| SDKs change | Exact versions in `Cargo.lock`; the Claude SDK is in beta |

## Decisions made

| Question | Decision |
|---|---|
| Audience | Employers hiring for AI engineering, and the author's own learning |
| Address | `agents.nayamgrid.com`, with previews at `agents-dev.nayamgrid.com` |
| Visibility | Public after a check for secrets, MIT license. Private until then |
| Budget | None for now |
| Code to search in phase 2 | ripgrep and its libraries: 33,762 lines without tests and doc comments, MIT or Unlicense |
| Earlier projects | Not included |

## What a zero budget changes

| Works without cost | Needs a budget |
|---|---|
| The engine, its tests, scripted replays | A first run on Claude (exit test of phase 0) |
| The site: static pages on Cloudflare's free plan | Live runs in a container |
| Retrieval scores in phase 2 (recall@k), with local embeddings and reranking | Scoring the final answers with Claude |
| The eval runner, graders and CI gate of phase 1 | Results about Claude's quality, and the LLM judge |
| Injection tests with a small local model | How often a large model is fooled |

Phase 2's retrieval part is the first place where real, measured results are possible for free.
