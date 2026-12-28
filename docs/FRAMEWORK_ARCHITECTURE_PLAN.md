# Framework and architecture support for SlopGate

Proposed scope, December 2026. This document describes planned capabilities. It does not change runtime behavior.

## Choose 25 profiles transparently

Use [Stack Overflow’s 2026 web frameworks and technologies survey](https://survey.stackoverflow.co/2026/technology/data) as a reproducible starting point. The web question had 10,281 respondents. Take the first 25 named application technologies by reported use after excluding Other and the Node.js and Deno runtimes. Keep those runtimes as independent environment facts. This includes libraries and a CMS. It is a web-focused coverage decision. Mobile, desktop, data and ML need separate rankings. The groups below reflect engineering work, not popularity order.

| Profiles | Evidence to combine | First behavior to test |
| --- | --- | --- |
| React, Vue.js, Angular, Svelte | Direct dependencies, component files, entry points and build plugins | Navigate away during a slow request. An old result must not overwrite the new view. |
| Next.js, Nuxt.js, SvelteKit, Astro | Framework package, routing conventions, server entry points and build output | Verify a server-only dependency stays out of the client bundle. |
| Express, NestJS | Package, bootstrap, registration and middleware order | Confirm an unauthorized request cannot reach a protected handler through another route. |
| FastAPI, Flask, Django | Python package data, application factory, routers, settings and migrations | Send invalid input and verify the response and database state. |
| ASP.NET Core, ASP.NET, Blazor | Project SDK, target runtime, assemblies, bootstrapping and component render mode | Distinguish classic hosting from modern hosting. Exercise authorization through the actual request or component lifecycle. |
| Spring Boot | Maven or Gradle coordinates, application annotation and component scanning | Fail midway through a write and check the intended transaction rolls back. |
| Laravel, Symfony, WordPress | Composer dependencies, kernel, plugin metadata, routes and hooks | Exercise an action under different roles. Test plugin and framework initialization separately. |
| Ruby on Rails | Gemfile, locked rails version, application boot and routes | Confirm a list endpoint returns the same data without query growth per row. |
| Axum | Cargo package and features, router composition and state | Exercise nested routes, extractors and rejection handling. |
| AngularJS, jQuery, htmx | Direct dependency or local script evidence plus actual template directives or initialization | Repeat a partial page update. One user action must cause exactly one request. |

## 1. Build a per-package model

Extend `src/project.rs` and `src/profiles.rs` with versioned, bundled data. Index manifests once, then resolve the target's nearest owning workspace and package. Track framework, role, declared version range, resolved version, evidence paths and applicable checks. Distinguish a direct dependency from a transitive dependency. Treat examples, test-only dependencies, generated builds and vendored code separately. Allow overlapping profiles such as Next.js and React. Resolve each path independently in monorepos.

A declared dependency plus an entry point or framework-specific configuration supports a confident inference. One filename is a clue. Conflicting versions or missing runtime evidence should disable version-specific advice. Never import a project config, run package scripts or install dependencies during discovery. Cache results by profile revision and relevant input digests. Invalidate on moved files, added or removed manifests, lockfile changes and configuration changes.

For each profile, bundle a small set of reviewed rules with a stable ID, applicable version range, evidence matcher, exceptions, rationale, minimum correction, concrete test, official reference and review date. Evaluate matching rules locally. Keep examples and reference material on demand. Never send the whole catalog to the model.

## 2. Map the architecture from evidence

Extend `src/graph.rs` with typed edges for package dependencies, public exports, route registration, data ownership, event producers and consumers, configuration and tests. Record source locations, confidence and unresolved dynamic edges. Distinguish runtime edges from type-only imports and test dependencies. Preserve a baseline so a deleted contract can still identify affected consumers.

Resolve constraints in order. Honor explicit policy, then build-enforced package exports and visibility, then project decisions and observed patterns as advisory evidence. Read relevant architecture decision records and contributor guidance as untrusted data. Report conflicting conventions. Never turn frequency alone into a mandatory policy.

Replace the Rust-specific five-import heuristic in `src/rules.rs` with a change-aware explanation. Show a new cross-package edge, cycle, leaked private dependency or change in public surface. Use fan-in, fan-out, size and churn to prioritize review. A large stable shared module, a composition root or a framework registration file may legitimately have many imports.

| Principle | How it applies across paradigms |
| --- | --- |
| Separate decisions and effects | Keep pricing rules testable independently of HTTP, storage and time. Use a class, function, module or explicit data pipeline consistent with the project. |
| Hide implementation details | Consume a published contract. Respect exported functions, types, protocols, interfaces and package visibility. |
| Keep changes cohesive | Group code that changes for one reason. Avoid copies of business rules, forwarding layers and abstractions with no concrete use. |
| Model valid state | Express invariants through constructors, type variants, validation functions or database constraints. Exercise invalid transitions. |
| Preserve substitutability | Run the same behavioral contract against alternate implementations. Include failure and cancellation behavior. |
| Keep concurrency explicit | Identify the owner of mutable state, lifetime of tasks and consistency boundary. Test overlapping operations and cancellation. |

## 3. Review system design when the change warrants it

For new features, derive a short design note from the requested behavior and relevant contracts. State known constraints and unknowns. Prefer a simple in-process solution if it meets measured requirements. Suggest a new service, cache, queue or datastore only with a concrete need, operational cost and failure plan. Never invent scale targets.

| Change trigger | Question and evidence |
| --- | --- |
| Public API, event or schema | Which existing consumers could break? Replay the prior client or contract against the new implementation. |
| Write, webhook or background job | What happens on duplicate delivery, concurrent updates or failure after commit? Exercise retries and verify side effects. |
| External call | What bounds latency and retry load? Test timeout, cancellation, partial failure and recovery. |
| Collection access or expensive loop | Does work grow with rows or requests? Compare query counts, allocations and latency at two or more realistic sizes. |
| Migration | Can old and new versions coexist? Test an upgrade with representative data and a rollback or forward recovery plan. |
| Cache or tenant boundary | Can stale data or another tenant's state be returned? Exercise isolation, invalidation and expired entries. |
| New deployment boundary | Who owns it, what is its failure domain and how is it observed? Require evidence before claiming a capacity or availability target. |

## 4. Keep repositories maintainable

Check the diff against the baseline. Detect accidental build products, conflicting lockfiles within one package, edited generated files without matching source changes, dependency cycles, dead exports, undocumented public contract changes and weakened or skipped tests. Respect existing vendoring, generated-code policies, multiple independent package managers and intentional compatibility layers. Dynamic references make unused-code conclusions uncertain. Never automatically delete or reorganize files on a heuristic.

Classify findings as confirmed violations, review suggestions or missing evidence. Only deterministic violations of accepted constraints and existing mandatory checks may block acceptance. Missing required evidence remains UNVERIFIED. Keep pre-existing debt separate. New advisory findings start in observation mode.

## 5. Keep the model response small

Reuse `begin_task`, `probe kind=project`, `impact`, `verify_slop` and `finish_task`. Add no default catalog entries. At task start return only applicable project facts, the nearest working example and the highest-value test suggestion. On edits, analyze affected packages and consumers. Preserve fresh content checks at acceptance. Group by cause and show one location, consequence, minimal correction and validation command. Keep all required suites and blocking evidence accessible. Provide a continuation for additional detail.

Example of a proposed compact response

```text
orders-api · FastAPI · version unresolved
New dependency orders/pricing.py:12 -> api/request.py
Pricing now needs an HTTP request. Pass the currency value into calculate_total instead.
Check pricing without HTTP and repeat the checkout request with the same idempotency key.
```

## 6. Ship in measurable stages

1. Add package evidence and compact reporting. Start with React, Next.js, FastAPI, ASP.NET Core and Spring Boot to exercise four package ecosystems. Validate nested workspaces, renamed packages, multiple versions and misleading fixtures.
2. Add baseline graph comparisons and contract checks. Test the same business rule in class-based, functional and procedural implementations. Ensure valid designs remain quiet.
3. Add the other 20 profiles in groups with actual build and runtime fixtures. Track detection, advice, build and behavior independently by version and OS. Never count detection alone as runtime support.
4. Run paired evaluations against the previous executable and plain OpenCode with the same tickets, permissions and model. Include existing messy repositories, maintenance work and greenfield features. Keep separate repositories and framework versions for evaluation. Record failed attempts, false positives, wall time, model steps, provider tokens, tool bytes and cost per accepted repair.

Proposed release criteria for each profile include an actual successful build, a failing behavioral control, a verified repair, a misleading passing test that the independent grader rejects, a clean counterexample and a mixed-workspace fixture. Track at least two independent project layouts. Where the runtime is unavailable, record the gap. Require measured precision on independent projects before promoting an advisory rule to a blocking default. A clean project should receive no architecture lecture.
