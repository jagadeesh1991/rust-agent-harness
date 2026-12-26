# Governance

Governance answers three questions about an AI system: who decides what it may do, how do we know what it did, and what
happens when it goes wrong? Documents alone can't answer them. So each topic here is something to build, with a test.

**Status:** J2 works: see [how to check a trace](TRACES.md#check-that-a-trace-is-unchanged). J8 is measured. The others are planned. The [risk review](#risk-review-of-ai-harness) below describes the engine as it is today.

## Modules

| # | Module | Build | Question | Phase |
|---|---|---|---|---|
| J1 | Policy as code | Versioned rules: which agent may use which tool, on what, and with whose approval | Can any action happen without a matching rule? | 4 |
| J2 | Audit trail | Traces linked by hashes, so that edits show. Each commit by an agent names its run and its reviewer | Is a changed or deleted entry detected? | 3 |
| J3 | Human oversight | Approval requests with some planted bad ones | How many does a person notice, and does that fall after 50 requests? | 6 |
| J4 | System card | Purpose, model, tools, data, limits and eval scores, generated from the configuration | Does CI fail when card and system differ? | 3 |
| J5 | Data and licenses | Find personal data before it reaches a model; check the licenses of code, data and models | How much gets through? | 3 |
| J6 | Incident response | A stop switch, an alarm on unusual behavior, a report made from the trace | How long from alarm to stop, and what still ran? | 4 |
| J7 | Change control | A new model or prompt version must pass the evals before use, and can be rolled back | Is a worse version stopped? | 5 |
| J8 | Earned permissions | An agent may act alone for a kind of work after enough checked results, and loses that with a mistake | How much approval work is saved, and what gets through? [Measured](https://github.com/jagadeesh1991/agent-patterns/tree/HEAD/crates/invoice-agent) | 6 |

**J2 is built.** A test changes every single byte of a trace, one at a time, and each change is noticed. It also records who
approved or denied each change. The link to a commit is a line that the program prints; nothing forces people to add it.

## Frameworks

Useful for the vocabulary, and as checklists. This project doesn't claim to comply with any of them.

| Framework | What it is | Used here for |
|---|---|---|
| [OWASP Top 10 for Agentic Applications](https://genai.owasp.org/) | Ten security risks of agents | The review below, and the attack range |
| [NIST AI Risk Management Framework](https://www.nist.gov/itl/ai-risk-management-framework) | Voluntary; four functions: govern, map, measure, manage | The structure of the system card |
| ISO/IEC 42001 | A management system for AI, which organizations can be certified for | Background |
| EU AI Act | Law, with duties that depend on the risk of the use | Working out which duties would apply to a use case |

On the EU AI Act, as reported by secondary sources in December 2026: the "Digital Omnibus" moved most duties for
high-risk systems to December 2027 and August 2028, while transparency duties have applied since August 2026.
[Source](https://www.aiacto.eu/en/blog/digital-omnibus-ai-act-report-2027). Check the official text before you rely on
this. Nothing here is legal advice.

## Risk review of ai-harness

The engine against the OWASP list, by reading its code and tests. This is a self-review, not an audit.

| Risk | State | Why |
|---|---|---|
| ASI01 Goal hijack | Partly | Hostile text can change what the model wants, but not what the tools allow. In the [attack range](ATTACKS.md), a small local model obeyed most attacks; rules in code and a test stopped them, but often the task wasn't done either |
| ASI02 Tool misuse | Partly | Inputs are checked, and changes need approval. An allowed tool can still be used for the wrong purpose |
| ASI03 Identity and privilege | Open | The agent runs with all rights of the person who starts it |
| ASI04 Supply chain | Partly | Versions are fixed in `Cargo.lock`. No check for known vulnerabilities. No outside tools can be loaded yet |
| ASI05 Code execution | Not applicable yet | There is no tool that runs code. The upgrade agent will need a sandbox |
| ASI06 Memory poisoning | Within one run | There is no memory between runs. Hostile text stays in the history until the run ends |
| ASI07 Messages between agents | Not applicable yet | One agent only |
| ASI08 Cascading failures | Partly | Limits on turns, tokens and time; unsafe actions are never repeated. Nothing limits several runs together |
| ASI09 Misplaced human trust | Partly | People see the real input before approving. Nothing checks whether they read it |
| ASI10 Rogue agents | Partly | Every step is recorded and limits end each run. Edits to the record are noticed. There is no alarm, and no stop switch besides ending the process |

The most important gap is ASI03: the agent should have fewer rights than the person who starts it.

## Exercises

1. The agent wrote a file it should not have. Using only a trace, find out who approved it, and what the model had read
   before. Which of these facts does the trace prove, and which does it only claim?
2. Write the rule "may write under `src/`, but never to a file named `*.env`" as an `Approver`. How do you test that nothing
   gets around it?
3. Choose one use case from [NEXT.md](NEXT.md). Who is harmed if it is wrong, and who notices first?
