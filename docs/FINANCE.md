# Finance data engineering: five projects for the software factory

**Status:** K1 works, in the repository `factory-sandbox`. The others are planned. The factory (H1 to H5 in the [plan](PLAN.md)) needs something real to work on. These five projects are
its workload: agents take issues, change the code, and a person merges.

## Why finance data

- **Right and wrong are clear.** Debits equal credits. Every payment matches or is reported. So a program can judge an
  agent, and not another model.
- **Mistakes are quiet.** Code that rounds wrongly or counts a row twice still runs. This tests the quality gates harder than
  code that simply crashes.
- **The routine work is real.** Feeds change, months are reloaded, rules get added: small, well-described issues that a
  factory should handle.

## The projects

| # | Project | What it does | What must always hold | Data |
|---|---|---|---|---|
| K1 | **Journal entry engine** | Takes journal entry vouchers (JEVs), validates, approves, posts and reverses them | Debits equal credits. Posted entries never change; a correction is a new entry. Nobody approves their own entry | Generated |
| K2 | **Reconciliation** | Matches a bank statement with the ledger: one to one, one to many, with tolerance and date shifts | Each line is matched once or reported. Matched plus open amounts equal the total | Generated, with planted breaks |
| K3 | **Market data pipeline** | Loads daily prices, applies splits and dividends, and answers "what did we know on that day?" | Loading twice changes nothing. No answer uses later information | Generated; a public source after checking its license |
| K4 | **Company filings warehouse** | Turns the financial data in SEC filings into tables that can be compared | Assets equal liabilities plus equity, or the difference is explained. Each number links to its filing | SEC EDGAR, public |
| K5 | **Feed monitor** | Notices when a feed changes, is late or looks wrong, and shows which reports depend on it | A bad file never reaches a report. Every report column can be traced to its source | Changes planted in the feeds of K1 to K4 |

**Order: K1, K2, K5, K4, K3.** K1 is small and gives K2 its ledger. K5 then creates the most interesting issues for the
factory: "the bank renamed a column, repair the loader".

**Java.** Much of the older software in finance is written in Java. So K1 will get an extra task: a small Java batch job that
posts journal entries is moved to Rust by the agent. Both versions get the same 10,000 entries, and every difference counts
as a failure. The Java job is only the starting point; new code stays in Rust.

## How the factory is tested on them

A person writes the first version of each project with an agent. After that, all changes go through the factory.

| Kind of issue | Example | Checked by |
|---|---|---|
| New rule | "Reject entries in a closed period" | Tests that the agent doesn't see |
| Bug | "A reversal of a split entry leaves 0.01 open" | A test that fails before and passes after |
| Changed feed | "The statement now has dates as DD/MM/YYYY" | The planted file, and all older files |
| Reload | "Load March again after a correction" | The same totals after one and two loads |
| Unclear request | "Fix the rounding" | The agent must ask, not guess |

Ten issues for each project, 50 in total. Published for each: solved or not, attempts, time, tokens, and what the reviewer
changed.

**Baselines:** one agent without the factory, on the same issues with the same number of tokens. If the factory isn't better,
the page says so.

## Quality gates for finance

These come on top of the normal gates (build, tests, lint, review):

1. **Money is never a floating point number.** A lint blocks `f32` and `f64` in amounts.
2. **Rules are tested on random data.** For each rule in the table above, thousands of generated cases must hold.
3. **Every job can run twice** with the same result.
4. **Old and new version run side by side,** and each difference in the output must be named in the pull request.
5. **An agent can't change the rules.** The files with the invariants need a person's approval ([policy as code](GOVERNANCE.md)).

Gates 4 and 5 also catch an agent that cheats: editing the test is the easiest way to make it pass.

## Concepts it shows

| Data engineering | AI engineering |
|---|---|
| Idempotent loads, reloads, late data | Long tasks that continue after a crash |
| Data as known on a date | Evals without leaked answers |
| Schema changes and data contracts | Agents that react to an event instead of a prompt |
| Lineage and data quality | Audit trail from a number to a run, a commit and a reviewer |
| Double-entry accounting, segregation of duties | Human approval, least privilege |

## Limits

- Generated data is cleaner than real data. K4 is the only one that starts with real data.
- These are demonstrations, not accounting software, and nothing here is financial advice.
- No customer data, and no code or data from an employer.
- The factory needs a budget or a capable local model. The five projects themselves can be built without one.

## Where they live

One repository, `factory-sandbox`, with one crate per project. The factory's token reaches only that repository.
