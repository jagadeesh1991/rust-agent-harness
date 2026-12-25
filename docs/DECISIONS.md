# Decisions

Each entry gives the choice, the reason, what was rejected, and what would change it.

## 1. Write the loop instead of using a framework

**Why:** the loop is the subject of this project, and it is small. Approval, ordering and limits are
exactly the parts a framework would hide.
**Rejected:** Claude Managed Agents, where Anthropic runs the loop and the sandbox. For a product, that
would be the first choice to consider. The Rust SDK has no built-in tool runner.
**Would change it:** needing hosted, long-running sessions more than control over the loop.

## 2. Rust

**Why:** the compiler checks that every tool states its effect, that every stop reason is handled, and
that shared state is safe across parallel calls. The result is one binary.
**Rejected:** Python and TypeScript, which have larger agent ecosystems and SDKs with more helpers.
**Cost:** the official Rust SDK is in beta, so an update can break the build.

## 3. Three effects instead of a `read_only` flag

**Why:** approval and retry are different questions. Overwriting a file needs approval but is safe to
repeat. Sending a message needs approval and is not.
**Rejected:** a flag, and separate settings for approval, parallelism and retry, which allow combinations
that make no sense.
**Would change it:** a real tool that fits none of the three.

## 4. No default effect, and deny by default

**Why:** if a forgotten setting is unsafe, someone will forget it. A tool without an effect doesn't
compile. An agent without an approver can't change anything.

## 5. Writes are barriers

**Why:** it is correct without knowing which files a call touches.
**Rejected:** running everything in parallel, which gives wrong results; and tracking dependencies, which
needs every tool to declare its resources.
**Cost:** independent writes don't run at the same time.

## 6. Hitting a limit is a result, not an error

**Why:** the caller wants the partial text and the usage. An `Err` would lose both.
**Consequence:** callers must check `outcome.stop`. Only `Completed` means that the model finished.

## 7. Traces are private, replays are public

**Why:** debugging needs everything; publishing needs as little as possible. A replay is built from a
list of allowed fields, so a new field in a trace stays private until someone adds it.
**Rejected:** redacting the trace itself. It would lose information needed for debugging, and any
missed pattern would be public.

## 8. Scripted runs are marked in the data

**Why:** a demo with hand-written replies must not pass for a result. The model name `scripted` sets a
field in the replay, and the site shows it next to the run.

## 9. Mock the API, not the agent

**Why:** tests use the SDK's own mock transport, so they cover the real request building, streaming and
parsing. They run in well under a second and cost nothing.
**Rejected:** a trait around the model just for tests, which would leave the integration untested.
**Not covered:** whether the live API accepts the requests. That needs a real run, which is still to do.

## 10. A chain of hashes, not signatures

**Why:** editing a trace becomes visible, with one small dependency and no key to protect.
**Rejected:** signing each line. The key would be on the same machine as the agent, so whoever can edit the trace could
also sign it. Keeping the head in another place gives the same protection with less.
**Consequence:** without the head, a trace that was written again as a whole passes. `verify-trace` says so each time.
