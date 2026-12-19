# Work engineering guide

## Ownership and entry points

[Product](../crates/zephium-product/src/lib.rs) owns the profile writer.
[Workspace](../crates/zephium-product/src/workspace/) prepares model calls,
checks their replies and records answers. The [card host](../crates/zephium-host/src/cards/runs.rs)
connects those requests to a live page and the model client.
[Page assist](../crates/zephium-page-assist/src/steps.rs) plans person-directed
steps from an observation. See the [browser substrate](agentic-browsing.md)
for native execution, verification and isolation.

The 1.0 execution service and controller were removed. Their engineering
guide is available at `before-1.0-removal:docs/work.md`. The stored records
and migrations remain in [store](../crates/zephium-store/src/).

## Workspace and objective identity

The workspace belongs to a regular profile and Space.
Incognito does not acquire the regular-profile workspace through this path.

Environment elements can reference tabs, resources, objectives and immutable
artifacts. Attaching an objective or execution creates a relationship;
it does not grant authority to execute it.
Keep placement and view state separate from the objective's execution state.
Moving an element on the canvas must not rerun its producer.

The domain distinguishes durable identities from process-local capabilities.
A serialized identifier can locate a record, but cannot reconstruct a live
attempt, native lease or approval.

## Authoring, planning and execution

[Authoring](../crates/zephium-core/src/work/authoring.rs),
[planning](../crates/zephium-core/src/work/planning.rs) and
[runtime](../crates/zephium-core/src/work/runtime.rs) are distinct contracts.
An editable objective, a proposed plan and a running attempt are different
states with different owners. Review the relevant reducer before extending UI.

Check the scope and revision before writing a checkpoint. A stale revision
or repeated command must never cause a second external effect.

## Trusted form transitions

A trusted caller supplies the context, account and origin. Page content and
model output cannot create goals or grant execution authority. Treat
autosave and other remote updates as external writes.

Fields must resolve uniquely. Transition goals admit the expected prior value
or an already-satisfied destination, refusing other values. Every goal in the
current phase must be independently observed before advancing to the next.
These field contracts are separate from product-level task proposals and approval.

## Confirmation and human decisions

A proposed action cannot approve itself. Keep user confirmation bound to the
current proposal and execution state. Revalidate after edits, navigation or
other changes that invalidate the approved facts.
[execution_proposal.rs](../crates/zephium-core/src/work/execution_proposal.rs)
and [runtime.rs](../crates/zephium-core/src/work/runtime.rs) define the domain
transitions. The host checks whether a proposed step still applies to
the page in front of the person.

Human questions, sign-in and native takeover have their own state.
Presentation does not transfer ownership of a browser page.
Continuing after a human decision requires current evidence and fresh
execution authority; a button press alone cannot prove a site accepted a form
or that an authentication wall disappeared.

If an operation's outcome is unknown, preserve that uncertainty.
Do not retry a potentially completed external write solely because its reply
was lost. Recovery should expose enough state for a safe new decision.

## Retained pages and execution leases

A Work browser resource has stable Work, resource, profile and context identity.
Its [functional contract](../crates/zephium-agentic/src/work_browser_resource.rs)
is separate from task, account, navigation and effect authority.
The application supplies those permissions at the appropriate admission point.

An execution lease is revocable and run-bound. Ending a lease and destroying
its retained page are different operations. Reuse requires a new admitted
lease and current document evidence; previous references do not survive by
virtue of a stable resource identifier.

Navigation, actions, waits and human handoff have separate resource modules.
Read their tests when changing an asynchronous completion: each completion
must still belong to the current resource, lease and document generation.
Quarantine prevents uncertain native state from being silently reused.

A retained page is not an ordinary tab-strip entry.
Inspecting it must not implicitly adopt it into Browse or enable extensions.
Use the [substrate guide](agentic-browsing.md) for storage and input boundaries.

## Persistence and recovery

[work_document.rs](../crates/zephium-store/src/hub/work_document.rs) owns the
objective document; [work_runtime.rs](../crates/zephium-store/src/hub/work_runtime.rs)
owns durable execution transitions. Environment placement has its own store
owner. Keep changes transactional at the owning boundary.

Restored records describe what was admitted and observed.
They do not restore native handles, live provider calls, browser execution
leases or permission to repeat an effect.
On restart, reconcile in-progress state before admitting fresh work.
A process-local attempt cannot be fabricated from its persisted identity.

The [agent journal](../crates/zephium-agentic/src/agent_work_journal.rs)
keeps content-free recovery facts. A restored journal cannot grant authority
to resume execution.

Profile deletion, shutdown and cancellation must settle native work as well as
durable state. A successful store write cannot attest native teardown.

## Results and evidence

An artifact records a result of an execution; it is not permission to rerun it.
[artifact.rs](../crates/zephium-core/src/work/artifact.rs) and the corresponding
store tests define accepted result shapes and provenance joins.
Preserve the relationship between a finding, its source and its execution.
A result view should expose uncertainty instead of laundering it into success.

Semantic observations, extracted text, screenshots and native completion
receipts have different evidentiary value. Native dispatch success does not
prove the intended business effect. Verification must use current observations
and the admitted postcondition.

Keep raw page content and credentials out of content-free diagnostics.
Follow the media custody types when handling screenshots; do not add generic
serialization to move private native images across boundaries.
The browser guide links the relevant evidence and media owners.

## Page assistance

[zephium-page-assist](../crates/zephium-page-assist/src/lib.rs) is the pure core
for page framing, references, citations, streams, policies, styles and steps.
It owns no I/O, threads or async runtime.

Committing page steps wait for the person. The platform-specific readers
are in the engine code for
[macOS](../crates/zephium-engine/src/platform/macos/browse_reader.rs) and
[Windows](../crates/zephium-engine/src/platform/windows/browse_reader.rs).
Page text is data, and stale document references cannot authorize an action.
Keep CSS validation and page-step policy in the pure core; keep native access
in the ports and adapters.

## Changing the contracts

Use adjacent domain, store, application and component tests for the boundary
being changed. See CONTRIBUTING for exact hosted and local check coverage.
A pure reducer test cannot establish native rendering, input or storage behavior.
Windows and macOS native evidence must be evaluated independently.

Read limits from the owning types and tests rather than copying a second
catalog here. The same applies to tool schemas, effect classes and budgets.
Keep qualification evidence under [eval/agentic-browsing](../eval/agentic-browsing/).
