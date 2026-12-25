# Changelog

Release history is retained in the
[complete pre-rebuild changelog](docs/history/pre-rebuild-2026-09-18/CHANGELOG.md).
That snapshot preserves the original entries byte for byte; it includes old
names, plans and some documentation errors. It is history, not current setup
guidance. In particular, the plugin's data directory remains `underpass-made`
even though the new catalogue identity is `made`.

## Unreleased

### Installing on more systems

- The install guides no longer name a release. They use the `marketplace`
  branch, which advances only after a release is fully published, and
  `cargo install made-mcp --locked`. The README still installed 0.10.0 and then
  asked for `made-grant.sh`, which that release does not have. The marketplace
  contract check now refuses a pinned version in those guides.
- The Linux executables start on glibc 2.34 and later: RHEL 9, Amazon Linux
  2023, Debian 12 and Ubuntu 22.04. 0.12.1 needed glibc 2.39 and failed on all
  of them. Packaging refuses a binary that needs more.
- Setup runs the downloaded executable before it replaces the installed one,
  and prints the loader's message when it cannot start.
- Native Windows gains `made-grant.cmd`, `made-approve.cmd` and
  `made-export-evidence.cmd`. Without the first, a Windows plugin install could
  not give the host any authority. Setup there also creates the evidence
  signing key and prints the grants the host holds, as it does elsewhere, and
  refusals and help name the `.cmd` commands.

### A smaller discovery answer

- `made_discover_capabilities` no longer repeats each tool's `input_schema`
  or the design patterns' `definition_fragment_yaml`. Both stay in
  `tools/list`, which the new `tool_schemas` field names. Under the `core`
  profile the answer falls from 329 841 to 36 995 bytes, and a test holds it
  under 40 000.
- What to do: a host that read a schema or a pattern's YAML from discovery
  reads it from `tools/list`.

### Fixed

- A ceremony that was paused and resumed now ends when it completes. It
  stayed `running` with no `ended_at`, so its integrator kept waiting, it
  still accepted a pause or a cancel, and a deadline could mark it as
  expired. No stored event or snapshot changes: journals written before
  this fix read as `ended`/`completed` too, unless they already sealed a
  later cancellation or deadline, which keeps its reason.
- A line on stdin that is not UTF-8 no longer stops `made-mcp`. It gets a
  JSON-RPC parse error (`-32700`) and the server keeps serving.
- `made-mcp` answers the MCP `ping` request with an empty result instead of
  `-32601`.
- A `steps_completed:n` guard that asks for more steps than its source state
  has is refused in sequential states too, as it already was in concurrent
  ones. Such a definition published, and its ceremony waited forever.
  One already published still lists, starts and can be cancelled. Reading it
  back with `made_get_ceremony_definition` is refused with the same error,
  because that YAML could no longer be published.
- `made-mcp grant` and `made-mcp approve-guard` exit with `2` when there is
  no terminal and `1` when the store or the policy refuses, as documented.
  `grant` had them the other way round and `approve-guard` answered `1` to
  both.
- `made-mcp export-evidence` and `made-mcp approve-guard` refuse a path that
  holds no store instead of creating an empty one there.
- One `made_issue_authorization_grant` call can name every action it offers;
  its schema stopped at 100 of them.
- Errors that no retry can fix no longer say `retryable: true`: an artifact
  idempotency key or a lease renewal id reused with other content, a chunk at
  the wrong offset, and an upload already committed or aborted. Over gRPC the
  two reused identities answer `FAILED_PRECONDITION` instead of `ABORTED`.
  Reading an artifact past its end names the valid range, and claiming a
  completed step says that it is completed.

### Security

- Every dependency moves to its newest compatible release, which closes
  the advisories open against 0.12.1: `serde_json` 1.0.157
  (RUSTSEC-2026-0649, -0650 and -0659; -0650 is a stack overflow while
  parsing untrusted input), `url` 2.5.9 (RUSTSEC-2026-0592),
  `quinn-proto` 0.11.19 (RUSTSEC-2026-0338..0342, -0523, -0524) and
  `quinn-udp` 0.5.16 (RUSTSEC-2026-0538). The yanked `serde` 1.0.229 and
  `pin-project-lite` 0.2.17 leave the lockfile.
- `ed25519-dalek` moves to 3.0 and `async-nats` is built without its
  `nkeys` feature, so `curve25519-dalek` 4.1.3 (RUSTSEC-2026-0620) leaves
  the graph. That defect needs a nightly compiler and the AVX-512 backend,
  which MADE does not use. Evidence keys and signatures do not change: a
  test pins them to the RFC 8032 vector. MADE never configured an NKey or
  a credentials file for NATS, so its connections do not change either.

## 0.12.1 — 2026-11-30

### Fixed
- Fix container, OpenTelemetry, and NATS issues (#295–#298, #304).

## 0.12.0 — 2026-11-19

This is a minor release, not a patch: `tonic` types are part of the API of
the published `made-client`, `made-proto` and `made-mcp-proto` crates, and
they move from tonic 0.12 to 0.13. A consumer that names tonic types next to
these crates has to move to tonic 0.13 with them.

### Security

- `tonic` and `tonic-build` move from 0.12 to 0.13.1, which drops the
  unmaintained `rustls-pemfile` (RUSTSEC-2025-0134). The `tls` and
  `tls-roots` features become `tls-ring` and `tls-native-roots`: still
  rustls with the ring provider, still native roots only when a caller
  asks for them. tonic 0.14 stays in the graph through
  `opentelemetry-otlp` 0.32 and the `tonic-otel` dev-dependency of
  `made-mcp`'s tests; MADE's own gRPC surface is on 0.13.
- `serde_yaml` 0.9, deprecated and built on the unmaintained
  `unsafe-libyaml` (RUSTSEC-2024-0449), is replaced by `serde-saphyr` 2.2,
  a pure-Rust parser. One dialect, `made_adapters::yaml::YamlDialect`, now
  reads and writes YAML for `made-adapters`, `made-mcp` and the E2E runner.
  It is set to read documents as before: only `true`/`false` are booleans
  (`yes`, `on` stay text), `007` and `1_000` stay text, `~` in a text field
  is the text `~`, a repeated key keeps the last value in a map and is
  refused in a struct, and `<<` is an ordinary key. The single-document
  YAML files under `api/`, `crates/`, `plugins/` and `tests/` read to the
  same value under both parsers, and write back to it. New: documents
  with alias bombs or past the parser's size budget are refused.
- `chacha20` moves from the yanked 0.10.1 to 0.10.2.
- The container-backed test suites no longer use `testcontainers`, whose
  `astral-tokio-tar` is unmaintained (RUSTSEC-2026-0440) with no fixed
  release. `made-tests-integration` has its own small helper,
  `docker_container`, that drives the `docker` CLI: run an image with
  its environment, command, bind mounts and ports published on
  `127.0.0.1`, wait for a readiness line, run a command inside, and
  remove the container with its volumes when the handle drops. No
  container client crate is linked, so `bollard` and its 50-odd
  dependencies leave the lockfile. The suites now need a `docker` binary
  on the path (`MADE_TEST_DOCKER` names another, such as `podman`), not
  only a socket. Test-only: nothing shipped changes.

### YAML written by MADE changes its quoting

- `definition_yaml` returned by design and catalogue calls is written by
  the new writer. Text that needs quotes is now double-quoted
  (`version: "1.0"`, was `version: '1.0'`), and text that reads as a
  YAML 1.1 boolean (`y`, `n`) is quoted too; plain text, block text and
  long lines are written as before. The value is the same and the
  definition digest does not change. A consumer that compares this text
  byte for byte has to compare parsed values instead. The `advisor`
  fragment and `tests/e2e/ceremonies/incident_review.yaml` are regenerated
  to match.
- Error text from `invalid definition YAML: …` now comes from the new
  parser: still one line with line and column, worded differently.

## 0.11.2 — 2026-11-19

### Security

- `rusqlite` moves to 0.41.1, bringing the bundled SQLite of
  `libsqlite3-sys` 0.39.1 (SQLite 3.54), which closes CVE-2026-119375
  (RUSTSEC-2026-0459): a crafted database and `-wal` pair could return
  uninitialized page-cache memory. `sqlx` follows to 0.9.1 so one
  `libsqlite3-sys` stays in the graph.
- `rustls` moves to 0.23.46, which closes CVE-2026-123609..123612
  (RUSTSEC-2026-0346..0349; Dependabot GHSA-h2v8-394m-p7vv,
  GHSA-w44r-93j7-qv28, GHSA-vp88-798v-h67f).
- `rustls-webpki` 0.103.17 and `webpki-roots` 1.0.12 close CVE-2026-111943
  (RUSTSEC-2026-0381, RUSTSEC-2026-0382): distrusted emSign intermediates.
- `h2` 0.4.20 closes RUSTSEC-2026-0258 (unbounded empty DATA frames),
  `ctutils` 0.4.8 closes RUSTSEC-2026-0385 (non-constant-time comparisons),
  and `tokio` 1.54.1 and `rustix` 1.1.6 close the unsound advisories
  RUSTSEC-2026-0386 and RUSTSEC-2026-0486.

## 0.11.1 — 2026-11-19

### An imported artifact upload begins

- `made_begin_artifact_upload` refused every `imported` provenance, and
  every execution provenance (`external_execution`, `fixture`, `no_op`),
  with "satisfies 2 of the 3 mutually exclusive alternatives". The
  published schema was right; the request gate that checks calls against
  it ignored `const`. The generated-report alternative is told apart only
  by `source_kind: {const: "generated_report"}`, so it matched every kind.
- The gate now checks `const`, on both backends. Schemas that already
  declared one now mean what they say: a `children_completed` exit guard
  that joins `all` or `any` is accepted without the `count` it must not
  carry (it was refused for want of one), a `quality: unknown`
  measurement must carry `amount` 0 or none, and a `join` or `aggregate`
  alternative no longer accepts a mismatched discriminator (for example
  `strategy: vote` without `output_field`).

## 0.11.0 — 2026-11-18

### Draft validation reports every defect of a transition at once

- `made_validate_ceremony_draft` (and `ValidateCeremonyDraft`,
  `made_explain_ceremony_draft`, `made_design_ceremony`) promised every
  structural defect at once, but stopped at the first defect of each
  transition. A transition to an undeclared state hid its undefined guard;
  a terminal source or a repeated state and trigger hid it too, and a
  broken transition never claimed its state and trigger, so a later
  duplicate showed up only once the first was fixed. The same early exit
  hid a step's own defects (spawn conflicts, dynamic roles) when its
  state was missing.
- Each check now reports on its own. Only the checks that read the source
  state, or the step's state, still wait for it. Every transition keeps
  its first finding first, so publication still fails with the same error.

### What the host may do is granted from the person's own terminal

- A fresh install reached a dead end. `made-setup` bootstraps the policy and
  grants nothing, so the first `made_design_ceremony` of a new session was
  refused with a bare decision id, and under the launcher's default `core`
  profile the only way to issue a grant, `made_issue_authorization_grant`,
  was hidden. The agent's own session was never meant to grant itself; what
  was missing was the person's channel.
- New `made-mcp grant <store> --profile core | --actions <a,b,...>`
  (`--grantee`, `--scope global|ceremony:<id>|definition:<name>[@<version>]`,
  `--valid-until`, `--grant-id`, `--show`). Like `approve-guard` it runs only
  at an interactive terminal, shows the grantee, the scope and every action,
  asks, and issues the grant as the policy owner under the same policy the
  server reads; a running session sees it on its next call. `--profile` takes
  the spelling of `MADE_MCP_TOOL_PROFILE`, so `core` grants exactly the
  twenty-two business actions of the tools that profile lists. `--show` reads
  what a principal holds and asks nothing. The plugin ships
  `scripts/made-grant.sh`; its setup prints the `--show` lines in the receipt
  and the command to run instead of granting anything.
- A refusal for want of a grant now names the denied action and the
  principal and says how a grant is issued (a person's terminal for a local
  store, an administrator over MCP for a service), instead of only the
  decision id; a separation-rule denial says which approval it needed. The
  wording lives in `made_adapters::authorization_denial` and the gRPC service
  uses it too, so both MCP backends answer the same refusal.
  `made_discover_capabilities` on the protected embedded backend carries
  `authorization`: principal, policy and version, the grants that name the
  principal, the actions a live grant admits at global scope, and
  `listed_tools_without_grant`, so a session learns what it will be refused
  for before it is refused. Agent help and the two plugin skills say to ask
  the person rather than widen the profile to self-grant.
- `record_ceremony_host_handoff` was a domain action the grant schema did not
  accept, so no grant over MCP could ever name it; it is accepted now. The
  `Terminal` abstraction moved to `made_mcp::terminal`, shared by both
  terminal commands; `approve_guard_command` re-exports it. No proto, gRPC or
  stored-event change.

### A human guard is approved from the person's own terminal (#1 of the distinction plan)

- New `MADE_HUMAN_APPROVAL_SOURCE`: `host` (the default of the bare binary and
  every gRPC deployment) keeps today's behaviour, where the MCP session records
  a relayed human decision with a declared `role_kind`; `terminal` refuses
  `made_approve_ceremony_guard` on the MCP session and points at the new
  `made-mcp approve-guard <store> --ceremony <id> --guard <name> --role <role>`,
  which runs only at an interactive terminal, shows the instance and the guard,
  asks, and seals the same `HumanApprovalRecorded` fact under the same
  authorization policy as actor kind `human`. The plugin launcher now defaults
  to `terminal` and ships `scripts/made-approve.sh`.
- `made_discover_capabilities` carries `human_approval`: the source this server
  accepts, the terminal command, and what the channel proves (the terminal,
  not the identity of whoever sat at it; a process driving a pseudo-terminal
  can confirm one). `made_get_help` tells both audiences what to do when a
  session waits on a person.
- The domain is unchanged: it still records the kind it is told. What changed
  is which channel the server accepts the telling on.

### Tool profiles cut what a host loads (#3 of the distinction plan)

- New `MADE_MCP_TOOL_PROFILE`: `full` (the default of the bare binary), `core`
  (the twenty-four tools of the ordinary route: discover, design, publish,
  start, claim, complete, transition, pause/resume/cancel, approve/defer, read,
  verify, transcript, report) or `core+<group>[+<group>]` to add capability
  groups by the ids discovery already uses. `tools/list` lists only what the
  profile admits; a hidden tool called by name is refused with the profile
  named and how to widen it, never served under another name; the server-owned
  discovery and help tools are always listed. A misspelt profile or an unknown
  group refuses to start.
- `made_discover_capabilities` carries `tool_profile`: the active profile,
  how many tools the backend serves that it hides, which groups they belong
  to, and the remedy. The plugin launcher defaults new sessions to `core`;
  the plugin smoke and the intervention bridge set `full` because they
  exercise every group. The full catalog's `tools/list` is 209 KB on 0.10.0.

### Signed evidence bundles (#5 of the distinction plan)

- `made-mcp keygen`, `public-key`, `export-evidence` and `verify-evidence`:
  one ceremony's journal, verified, with its head signed by an Ed25519 key the
  operator holds, as a JSON file under
  `underpass.made.signed-evidence-bundle.v1`. The verifier recomputes the
  chain and the head from the records and checks the signature with the
  public key the file carries, pinned with `--public-key`; it needs no store.
  Tampered records, a rewritten head, a forged signature and another signer's
  key are each reported on their own line.
- `made-core` gains `EvidenceBundle`, `SignedEvidenceBundle`, the
  `EvidenceSignerPort`/`EvidenceVerifierPort` ports and the verdict; `made-app`
  gains the export and verify use cases; `made-adapters` gains the Ed25519
  adapters (`ed25519-dalek`, already in the lockfile, now a direct dependency)
  and the owner-only seed file; `EmbeddedMade::export_evidence_bundle` serves
  the facade. The plugin's setup creates the key once per store and ships
  `scripts/made-export-evidence.sh`. Guide: [evidence bundles](docs/operations/evidence-bundles.md).

### Positioning and skills

- The README leads with what MADE keeps rather than how it keeps it: the
  record of one review, who acted, which person approved, and the journal's
  verdict. The three plugin skills are cut to decision rules; the detailed
  sequences they carried are served by `made_get_help` on demand.

### Also in this release

- `made-mcp --help` prints the usage and the terminal commands and exits,
  instead of being taken as an unknown command (#284).
- `rustls` 0.23.45 (#280).

## 0.10.0 — 2026-10-04

### Canonical advisor ceremony (#274)

- New stage pattern `kind: advisor`, the eighth canonical coordination
  shape. An executor orients and consults an advisor before substantive
  work, then each pass ends with the advisor's review, which returns
  `blocks`: `false` goes to delivery, `true` to another pass and, at
  `max_iterations`, to `fallback_role_id`. Exactly two roles (executor,
  advisor); which model backs the advisor is an agent binding.
- `made_design_ceremony` accepts the kind and lists the canonical
  [advisor fragment](api/examples/ceremonies/fragments/advisor.yaml) in its
  pattern catalog. The fragment is the designer's own output, compared byte
  for byte on both editions, and runs over gRPC and embedded.
- Guide: [the advisor ceremony](docs/authoring/advisor.md).

### SQLite backend failures are the server's, not the caller's (#268)

- A SQLite failure in the authorization policy store (a locked or read-only
  file, a full disk, a trigger that aborts) no longer reaches the client as
  `invalid_argument` over gRPC and `invalid_request` over MCP, as if the
  request were at fault. Both SQLite stores, authorization and budget ledger,
  now return `InvariantViolated` with their own reason
  (`sqlite: authorization persistence backend failed`,
  `sqlite: budget persistence backend failed`), which is
  `failed_precondition` over gRPC and `refused` over MCP: the classification
  the Postgres authorization store kept in #266.
- The cause no longer travels in the error. The structured log names the
  phase (for example `project authorization decision`) and a cause built from
  the SQLite result and extended codes only, never from the driver's text, so
  no stored value, trigger message or database path is logged. The budget
  store used to log that text.
- A storage variant of `DomainError` that carries the sanitized cause to the
  client and maps to `unavailable` stays a future improvement: adding it
  breaks `made-core`'s semver.

### Tell an edit of a missing agentic system from a stale one (#224)

- `made_design_agentic_system` (MCP and gRPC `DesignAgenticSystem`) with an
  `expected_revision` for a design that was never stored now answers
  `not_found` (`NOT_FOUND`) instead of a conflict claiming the design is at
  revision 1. A caller that retried against that revision conflicted forever.
  The repository port gains `AgenticSystemSaveOutcome::Absent`, returned by the
  in-memory, SQLite and PostgreSQL stores, and the conformance suite pins it.
  The in-memory store no longer leaves an empty history behind on a refused
  save.

### Container-backed tests are discovered, not listed (#225)

- A container-backed test target now registers itself with its crate-level
  gate: `#![cfg(feature = "container-postgres")]` or
  `#![cfg(feature = "container-nats")]` in `made-tests-integration`
  (`container-tests` remains the umbrella for a local run). The integration
  scripts derive each suite's `--test` list from that line through
  `scripts/ci/integration-targets.sh`, and fail when a container-gated target
  belongs to no suite, instead of the hand-kept lists that let a new suite
  silently never run. The split by container kind and single-threaded startup
  are unchanged.
- Run `made-mcp`'s `real_kernel` test, which was gated on `container-tests`
  and run by nothing, in a new `integration-image` job. Unrun, it had stopped
  matching the server: it now serves only behind mutual TLS with an
  authorization policy. The test prepares both as the compose E2E does
  (`tests/e2e/prepare-auth.sh`, `bootstrap-authorization`), trusts its client
  as the MCP proxy, grants the read tools through `made_issue_authorization_grant`,
  waits for readiness on stdout where the service logs, and accepts
  `MADE_REAL_KERNEL_IMAGE` to run against a locally built image.
- Lint the container-backed targets in the clippy job, and split the three
  over-long tests in `artifact_postgres_protection` that the missing lint had
  let through.

### Prove the authorization request-index collision is resolved (#233, #238)

- A deterministic test on SQLite and Postgres lets a rival host record its
  decision between another host's request lookup and its snapshot load, which
  forces the `(policy_id, request_id)` unique-index collision #233 described.
  The store reports it as a conflict and the authorize use case re-reads by
  request id and returns the rival's decision; one decision is recorded.
- The SQLite authorization policy and budget ledger stores enter WAL mode
  through the same retrying path as the embedded engine, so two hosts opening
  a fresh file no longer race the exclusive lock the conversion takes.
- A backend failure in the Postgres authorization policy store keeps the
  error it always returned (`InvariantViolated`, `failed_precondition` over
  gRPC), now with its own reason (`postgres: authorization persistence
  backend failed`). Its structured log names the phase (for example
  `project authorization decision`) and a cause built from the error kind
  only (SQLSTATE, table, constraint, I/O kind), never from driver text, so no
  stored or configured value is logged.

## 0.9.1 — 2026-09-30

### Read publications sealed before the rename (#253)

- Verify a stored ceremony publication under the digest scheme it was sealed
  with. Publications sealed by Underpass Choreographer
  (`underpass.choreo.ceremony-definition.v1`) and carried into a MADE store
  without the ADR-008 importer were refused on every read and listed as
  `unreadable` by `made_list_ceremony_definitions`; they now read, list and
  render as YAML with their recorded digest, so instances bound to them keep
  resolving. The stored rows are not rewritten, and a digest matching no known
  scheme is still refused. Republishing unchanged content over such a row is
  `AlreadyPublished` rather than a version conflict. Session reports and
  succession plans of a session bound to such a publication show and pin its
  recorded digest instead of one recomputed under the current scheme. See
  ADR 023.

### Guides for published 0.9.0 (#259)

- Align the README, plugin/manual setup, runtime, authoring and migration guides
  with published 0.9.0. The rolling marketplace now serves 0.9.0, so refreshing
  it updates an installation; tag-pinned installation remains documented. Add
  the 0.8 → 0.9 migration notes: definition read-back verbs, the
  `state_repeat_exhausted` guard, per-step `timeout_seconds` and the new MCP
  request-gate refusal wording. Preserve historical release entries and
  archived prose.

### Workers and daemon (#254, #256, #258)

- Arm the daemon's SIGTERM/SIGINT handlers before any worker, subscriber or
  listener starts. They used to be registered inside a spawned task, so a
  SIGTERM that arrived while the daemon was already serving could still take
  the default action and kill it without draining (#256).
- Report why the mTLS principal map was rejected (read error, JSON error, empty
  map) instead of only "invalid mTLS principal map at <path>".
- Let a worker take over a step whose owner died or whose attempt failed
  (#254). The worker keyed each claim on the record's current attempt, so the
  claim that replaces an expired lease, or retries a failed attempt, replayed
  the first claim's idempotency key and was refused as `AlreadyExists`: such a
  step was never claimed again by a worker. Claims are now keyed on the attempt
  they start (`…:attempt:<n>`, disjoint from keys earlier versions recorded).
- Bind the gRPC and HTTP listeners before serving, accept port `0` for either,
  and publish the ports actually bound as JSON at `MADE_LISTEN_PORTS_PATH` when
  set (#258). Supervisors and tests no longer pick a "free" port and race other
  processes for it before the service binds it.

## 0.9.0 — 2026-09-30

### End an exhausted group repeat on purpose (#251)

- Give an exhausted group/state repeat a declared ending. Until now, when a
  repeating state's last permitted iteration ended without its `until`
  condition, the instance stayed in that state — not terminal, every
  transition refused with `ceremony state repeat condition is not satisfied`,
  and a one-shot run failed with `state_repeat_limit`. A new
  `state_repeat_exhausted` guard (`state_repeat_exhausted:<STATE>` in YAML)
  holds on a transition leaving that exhausted state, and such a transition is
  the one move the exhausted repeat permits. `made_design_ceremony` generates
  it from an optional `on_exhausted: {terminal}` on a group `repeat` (also in
  the proto `CeremonyDesignGroupRepeat.on_exhausted`, both MCP arms). The guard
  kind is additive: existing definitions serialize, digest and behave exactly
  as before. Analysis (and so `made_validate_ceremony_draft` and
  `made_explain_ceremony_draft`) now warns — without blocking publication —
  when a repeating state has no `state_repeat_exhausted` exit.

### Say which shape a refused design expected (#251)

- Say which `repeat` shape was expected when `made_design_ceremony` refuses
  one. A stage repeat is flat (`{max_iterations, output_field, equals}`) and a
  group repeat nests its condition (`{max_iterations, until: {step,
  output_field, equals}}`); both published schemas now state their shape and an
  example in `description`. The request gate reports the complaint of the one
  `oneOf` alternative a value was evidently written for, naming in one line
  every undeclared field and every missing required field of an object (on
  every tool, not only design) — a stage carrying
  `group` is judged as a group, so a flat repeat there is reported at
  `stages[i].group.repeat` with the nested shape, never as a plain stage missing
  `owner_role_id`/`instructions` — and appends an object's declared shape hint
  to a missing- or undeclared-field refusal. The design schema's root `oneOf`
  and the stage `oneOf` also describe their mutually exclusive shapes
  (`stages` ≥ 1 without `pattern`, or `pattern` with `stages` empty/absent;
  leaf, group or pattern stage), and an ambiguous refusal quotes them. The
  accepted shapes are unchanged.

### Read the published catalogue back (#252)

- Read back what was published without keeping the document that was sent.
  `made_list_ceremony_definitions` pages through the published catalogue in
  name-then-version order — each version's name, version, digest (hex),
  description and state and step counts — bounded like the other listings
  (50 by default, at most 100) and resumed from the `next_cursor` it returns,
  optionally narrowed to one name. `made_get_ceremony_definition` returns one
  published version as authoring YAML with the digest it was published with;
  the YAML parses back to that digest, and a definition the authoring shape
  cannot express is refused rather than approximated. Both are on the proto
  contract (`ListCeremonyDefinitions`, `GetCeremonyDefinition`), both MCP
  backends and the embedded facade (`list_definitions`, `get_definition`), and
  read the catalogue only, never a definition mounted in one process. A stored
  publication whose definition no longer yields the digest it was recorded
  with is listed with `unreadable` saying why, instead of failing the whole
  listing, and reading it is refused; the SQLite and Postgres stores name such
  a row from its key or columns (new `catalogue_entries` port method, whose
  default serves stores that cannot hold a damaged row). Listing
  authorizes globally; reading one version is scoped to that definition. The
  `list_ceremony_definitions` parity row, previously a facade-only host
  affordance, now names all four surfaces.

### Give a designed stage its own timeout (#250)

- Give a designed stage its own technical timeout. `made_design_ceremony`
  accepts an optional `timeout_seconds` on each simple stage and on each step
  of a group, overriding `step_timeout_seconds` for that step alone; the
  bookkeeping steps around a thirty-minute review no longer inherit its
  budget. Same limit as the ceremony-wide value (positive integer, zero
  refused); a group or pattern container cannot carry one. The field is
  carried by the MCP schema, both MCP backends, the proto contract
  (`CeremonyDesignStage.timeout_seconds = 20`,
  `CeremonyDesignGroupStep.timeout_seconds = 14`) and ceremony YAML, where a
  step may now declare `timeout_seconds` over `timeouts.step_default`. The
  designed YAML writes `step_default` from the ceremony-wide value instead of
  the first step's, and writes a step's `timeout_seconds` only when it differs,
  so a design without per-stage timeouts renders the same bytes and the same
  definition digest as before; published definitions do not change.
  `made_get_ceremony_definition` writes a published definition whose steps
  have different timeouts back the same way (first step's timeout as
  `step_default`, `timeout_seconds` on each step that differs) instead of
  refusing it; a mix of timed and untimed steps is still refused.
  Minimum version: this is the first release that honours a per-step
  `timeout_seconds`. MADE 0.8.0 and earlier ignore it silently in ceremony
  YAML (and a server that old drops the proto field from a newer gRPC
  client), applying the ceremony-wide timeout to every step; their MCP
  `made_design_ceremony` refuses it as an undeclared field.

- Align the README, plugin/manual setup, runtime, authoring and migration guides
  with published 0.8.0. Document tag-pinned installation while the rolling
  marketplace remains on 0.7.8, required authorization/cursor configuration,
  automatic Windows launcher setup, and the released status of the 0.7/0.8
  capabilities. Preserve historical release entries and archived prose.

## 0.8.0 — 2026-09-22

### Hand a paused ceremony to a successor (#187)

- Hand a paused ceremony whose definition turned out to be wrong to an
  auditable successor, across the proto contract, both MCP backends and the
  embedded facade. `made_plan_ceremony_successor` reads the diff, the whole
  resume preflight, the evidence a successor could start from, the disposition
  every outstanding claim would require and the blockers in the way, sealing
  nothing. `made_start_ceremony_successor` seals the handoff in the
  predecessor and only then opens the successor, so a crash between the two is
  resumable rather than duplicated: the successor's id derives from the plan,
  an identical retry verifies the opening it already made, and the same plan id
  asking for something else conflicts. Evidence is carried by reference and
  each carried step record says where its work happened; a predecessor that
  sealed a handoff can be cancelled but no longer resumed. (#221)

### Put a question to the agent that is working (#192)

- Put an intervention in front of the agent that is working, and know whether
  it arrived. An intervention can now name one live agent execution and the
  process generation running it, carry an intent and delivery terms, and be
  asked by a supervisor who holds no seat. A working agent takes its own
  questions under an expiring lease with
  `made_pull_ceremony_agent_interventions` and says what it saw with
  `made_acknowledge_ceremony_agent_intervention`;
  `made_get_ceremony_intervention` and `made_list_ceremony_interventions`
  report every route an item took and where it stands. The status is computed
  from the sealed stream and the delivery ledger together and never reports
  `delivered` without a lease or an activation receipt behind it: the evidence
  that an intervention reached somebody is the sealed acknowledgement, and the
  host-reported `intervention_delivered` label remains a claim by the reporter
  rather than proof. Only that acknowledgement enters the journal; queueing,
  leasing, attempts and expiry stay in the ledger. (#222)

### Compose several ceremonies into one system (#203)

- Add the agentic system: the level above a ceremony, with business roles,
  logical participants, a collaboration topology and several published
  ceremonies composed together under one supervision and attention policy. It
  references ceremonies and never owns them — every composition pins a name, a
  version and a digest — and it persists as a revision log under
  compare-and-swap, so a concurrent edit is refused with the revision to rebase
  onto rather than silently overwritten. Validation resolves every pin and
  reports every defect at once, located at the element it is about. A run is a
  separate entity with its own store; a participant the host does not offer is
  recorded unavailable and the ceremonies needing it are skipped with the
  reason, never stood in for. Nine tools across proto, both MCP backends and
  the Rust facade, including a Mermaid diagram with its text equivalent — the
  host renders the picture, and no renderer is vendored. (#223)
- Fix the PostgreSQL agentic system repository, which could not save at all:
  it locked the revision head with `FOR UPDATE` on an aggregate, which
  PostgreSQL refuses at planning time. It now locks the head row, and a race
  between two creations of the same design is refused by the revision primary
  key and reported as a conflict rather than a backend failure. The
  conformance suite that proves it, and two other container-backed suites, now
  run in CI. (#227)

### Put one host in charge of a whole scope (#204)

- Read the global ceremony feed as attention an integrator can act on: typed
  events derived from sealed records, an identity that makes replaying the feed
  harmless, a result that says whether it is sealed or merely reported by a
  host, and the loop state a host stops on. Nothing is appended to a journal,
  so two integrators bound to one ceremony agree without coordinating. (#228)
- Tell an integrator which step ran out of time. A step deadline carries the
  step inside the deadline rather than beside it, so the attention reading
  dropped it and woke a host that could not say what to retry. The three
  readings that had no test — a step that failed, a step that timed out and a
  question put to somebody else — have one now, and the human decision request
  the projector owed at the time is written down beside the other declared
  gaps; it has a producer later in this release. (#229)
- Let the delivery ledger hear back from an activation adapter. A delivery
  pushed to a host had nowhere to record that it arrived: the state and the
  receipt were modelled, but every write the ledger offered went through a
  lease, and an activation holds none. `record_activation` writes down what the
  adapter did — the host was reached, this deployment wakes nobody, or the
  wake-up failed and cost an attempt like any other — and a delivered record
  stays offerable, because reaching a host is transport and never the host
  having taken the work. Four conformance properties, on all three stores.
  (#230)
- Read the global feed as attention, durably, one cursor per bound integrator.
  A projector walks the feed for each binding, derives what that integrator can
  act on, offers it to the delivery ledger under an identity that makes
  replaying the feed free, and wakes the host when the destination is one that
  can be woken. The cursor advances past records that produce nothing, because
  most of a global feed belongs to somebody else. A binding's scope is resolved
  into ceremonies each round, so an integrator driving a composed system is
  woken for the runs its own execution opens later. A full queue sheds the
  oldest thing nobody is waiting on, keeps every decision, block and ending,
  and tells the host it fell behind. (#232)
- Put an integrator in charge of a ceremony or a system run, and move the work
  when the host is replaced. Binding a scope that already has one displaces the
  incumbent and raises the fence, and whatever the outgoing host was offered
  and never answered either follows to the new destination or stays behind with
  the reason it stopped — work addressed to somewhere nobody is listening is
  the failure this prevents. An attention event's identity now carries where in
  the feed its record sits, so handing a host the event itself is one bounded
  read rather than a scan. (#234)
- A bound integrator can ask what it is owed and be handed it, with enough
  context to decide and not enough to act on blindly. The read path is where
  the loop recovers — what has run out is expired and what is offerable is
  leased on the way in — so a deployment with no background sweeper still gets
  its work back after a host dies holding a lease. An offer is read back into
  the event it stands for by deriving it again from the journal, never from a
  stored copy, so a host is told what the rules say now; one that cannot be
  derived is handed back rather than invented into news. A host that was
  replaced is refused before anything is leased. (#235)
- Close the loop: a host can now say what it is about to do, and later that it
  did it. Intent and effect are two calls in that order and on purpose — a
  single call after the fact cannot tell a crash mid-effect from an effect that
  never started, which is the difference between resuming and doing the work
  twice. An intent keeps the lease, because the host is still holding the work;
  claiming to have acted on something never received is refused rather than
  closing a hand-off nobody made; and a host that was replaced cannot close its
  successor's work. None of it confers authority: the effect itself still goes
  through the commands the host already has, authorized as they already are.
  (#236)
- Read the loop's paperwork: what an integrator has been offered, and what
  became of it. The question a queue cannot answer is not "what is waiting" but
  "what happened to the thing nobody ever came back about", and endings stay in
  the ledger with their cause, so an offer that expired, was shed by a full
  queue or was superseded reads differently from one still waiting. The five
  integrator use cases now live in one module, because they are two halves of
  one round trip and reading them apart hides that the fence checked in one is
  the fence raised by another. (#237)
- The integrator loop is connected, not just built. Every append now wakes the
  attention projection for the live bindings that ceremony concerns, in the
  service and in the embedded engine alike, and the five integrator use cases
  are composed in both. A wake-up can be missed — the process was down when the
  append landed — so the journal and the cursor stay the authority: `await` and
  `list` walk the feed before they read, which is how a restart recovers by
  being asked an ordinary question rather than by a sweeper nobody deployed. A
  projection that cannot run fails neither the append nor the read. Host
  activation stays on the `none` adapter: an engine that claimed to wake hosts
  before it could would be lying in discovery. (#239)
- The integrator loop has a way in. Binding a host, asking what it is owed,
  saying what was done about it and reading the paperwork are now five tools on
  all four surfaces — the contract, MCP over gRPC, MCP embedded and the
  `EmbeddedMade` facade — in one change, because a trait generated over every
  rpc cannot be half implemented and a capability that arrives on one surface
  first is how two distributions start drifting. The wait is capped at 30000ms
  and the page at 100, and every batch says what the loop is doing even when it
  hands over nothing: "nothing yet" and "nothing ever" are otherwise identical
  from outside, and a host that could not tell them apart would either give up
  early or poll a finished session until somebody noticed the bill. Discovery
  now reports which activation adapter a deployment composed and the tool a host
  follows its scope with instead, so a host asking whether it can wait to be
  woken gets an answer rather than an assumption. (#240)
- A deployment can wake the hosts it is waiting on. `HostActivationPort` gains
  its `command` adapter: one command, named in `MADE_HOST_ACTIVATION_COMMAND`,
  resolved to an absolute file at startup and run with the activation envelope
  as JSON on its standard input. Nothing in that envelope picks a program, an
  argument or a shell — the difference between waking a host and letting a
  payload choose what runs — and the child starts with a cleared environment
  plus the destination, the host kind and the delivery id, so a wake-up is not
  a hole the engine's environment leaves through. Exit zero is a transport
  receipt carrying the head of what the command printed; any other exit, and a
  command that does not answer inside `MADE_HOST_ACTIVATION_TIMEOUT_MS`, fails
  the delivery with the reason, and the work is offered again. A command that
  is configured and cannot be resolved stops the process instead of quietly
  becoming `none`, because a queue draining into silence is the one failure an
  operator cannot see. Discovery no longer declares the adapter from a
  constant: it asks the composed engine, so an operator's command and a host
  that wired its own port are both reported honestly on the embedded MCP
  backend and the facade. Through the gRPC-backed MCP server it still answers
  `none` whatever the service composed — the adapter is a fact about the
  service's process and the contract carries no field to forward it — which the
  reference and the operator note now say in as many words. `scripts/host/`
  carries two worked examples, for Claude Code and for Codex, as operator
  examples rather than supported surface; both run a whole CLI turn, so they
  need `MADE_HOST_ACTIVATION_TIMEOUT_MS` raised well above its 10s default or
  every activation times out and is retried forever. (#241)
- The loop can be stopped, and something has to answer a human guard. A
  loop that asks round after round while holding work it never closed
  now reads as `blocked` rather than as busy, and one that has asked
  as many times as its policy allows stops being
  offered results at all — only a block, an ending or a human decision
  still reaches it. Both counts are read from the delivery ledger rather
  than kept beside it, so the process that comes back after a crash
  reaches the same conclusion as the one that died, instead of returning
  fresh and going round for ever. And approving or deferring a human
  guard is now news in its own right: the loop stops in front of such a
  guard on purpose, and before this nothing in the journal ever started
  it again, so a session that a person had already answered sat waiting
  for an answer it had. The whole of it — one delegation, a refused
  review that sends the work back, the stop in front of the guard, the
  person's answer, the ending — runs end to end against a real host that
  the engine wakes through the `command` adapter, over two processes and
  one durable store, with three kills in the middle of it.
  `tests/e2e/ceremonies/integrator-loop.yaml` is the ceremony, and it is
  the same file the test reads.

  A loop is told at request time: the moment a transition moves a
  session into a state only a person can take it out of, the bound host
  is told, once per guard and per visit, read from the definition rather
  than from the instance. It matters most when somebody other than the
  integrator made that move, because before this the bound host had no
  way of learning it. The answer a person gives arrives as news of its
  own; request and answer still share one `AttentionKind` and are told
  apart by their reason, which is the remaining declared gap. Rounds are
  now asks rather than hand-overs, measured against `journal_head` —
  which every batch now carries — the furthest record this binding has
  been offered something from, this binding's own rather than the
  engine's cursor over the whole deployment, so a busy neighbour can no
  longer hide a stall. A round only counts against the loop when the
  binding is holding outstanding work and neither the head nor what it
  has closed moved: a loop waiting with nothing owed is waiting, not
  stuck, and a host slower than its own lease is no longer accused of
  one. The count lives on the binding, durably, because a process that
  restarted mid-loop used to come back looking fresh. (#243)

### Shared foundations, decisions and guidance

- Add a durable host delivery ledger, integrator bindings and a host activation
  port (no public surface yet) as the shared foundation for #192 and #204. (#220)
- Record the C7 architecture decisions before their implementation: an
  auditable successor sealed in its predecessor before the successor stream is
  opened, one shared durable host delivery ledger that keeps transport facts out
  of the sealed journal, an agentic system aggregate that pins the ceremonies it
  composes and persists under compare-and-swap, and an integrator loop driven by
  a typed projection of the global feed. (#219)
- Read the cut by the path an operator walks, and be told what it will not
  do. `docs/corte7/README.md` carries the four capabilities as the exact
  JSON-RPC fed to the plugin launcher over stdio, with an acceptance table per
  issue pointing at the transcript that proved each claim.
  `made_discover_capabilities` and `made_get_help` now carry `declared_limits`
  beside the capability groups: a refused budget transfer, a grant that cannot
  be narrowed to one system, an agent roster the next process cannot see, and
  an activation adapter that reads `none` over gRPC whatever the service
  composed. A limit that lives only in a release note is one a host meets as an
  error it cannot explain. Succession and intervention delivery also gained the
  ordered route each already deserved. (#244)

### Make the intermittent CI tests deterministic (#242)

- The four intermittent tests recorded in #238 stop failing on changes that
  cannot have caused them, and #233 is fixed with them: a UNIQUE violation on
  (policy_id, request_id) during authorization decision projection is now
  reported as an append conflict that the caller resolves by re-reading the
  recorded decision, in both the SQLite and the Postgres store, instead of
  crashing on the index. The code above the index enforces one decision per
  request; the index is the safety net the test proves is never hit.
- Every wall-clock budget the timing-sensitive suites wait on derives from one
  constant, `MADE_TEST_TIMING_SCALE`, which the coverage job sets to 3 because
  llvm-cov instrumentation multiplies spawned-binary latency; failure messages
  name elapsed time against the budget instead of a bare signal status.
- `ArtifactStoreError::StorageUnavailable` carries the underlying sqlx or io
  error and the phase that failed, so a CI failure says whether it was a
  connect, a pool exhaustion, a query or a decode instead of one opaque
  variant; the postgres fixture scales its warmup retries with the same
  constant and names attempts and last error.
- The multiprocess claim test keeps its poll window strictly inside the lease
  TTL (both scale together), so its scenario is deterministic under
  instrumentation, and it asserts the real capacity property — no two claims
  with overlapping 500 ms leases — from per-process accept timestamps.
- The architecture ratchet is paid down, not baselined: the postgres artifact
  store split its record queries into a sibling module and the sqlite
  authorization store lost a redundant enum.

### Also in this release

- Add a bounded, read-only pause/resume preflight and durable host-handoff
  evidence across embedded Rust, gRPC and both MCP backends. Host quiescence,
  engine drain, receipt recovery and absolute deadlines remain separate facts;
  the protocol neither infers liveness nor grants takeover or extends clocks.
  Exact handoff retries return their durable receipt while changed payloads
  conflict. (#218)
- Make native Windows `made-setup` replace the bundled registration command
  atomically with the batch launcher, so clean Codex and Claude installs need
  no manual MCP edit and repeated setup keeps exactly one registration. (#209)

## 0.7.8 — 2026-09-19

- Refresh the configured Codex or Claude marketplace before `made-setup` reads
  the installed plugin manifest, preventing a stale cache from configuring an
  older MADE release after publication. (#186)

## 0.7.7 — 2026-09-19

- Preserve line separators in the native Windows private configuration file
  so the `cmd` launcher can parse all four setup values.

## 0.7.6 — 2026-09-19

- Make the native Windows bootstrap verify the same private configuration
  reader used by the `cmd` launcher before starting the embedded server.

## 0.7.5 — 2026-09-19

- Normalize Windows store paths consistently between setup and the `cmd`
  launcher when addressing private per-store configuration.

## 0.7.4 — 2026-09-19

- Fix the native Windows setup adapter's trusted-host variable name so it does
  not collide with PowerShell's reserved `$Host` variable.

## 0.7.3 — 2026-09-19

- Make the shared Git Bash configuration adapter defer private-file
  permission validation to native Windows ACL checks while retaining strict
  mode checks on Unix hosts.

## 0.7.2 — 2026-09-19

- Harden the plugin publication checks across macOS and native Windows so the
  private embedded setup configuration is verified with portable file and ACL
  checks.

## 0.7.1 — 2026-09-19

- Automate embedded plugin setup for Codex and Claude: `made-setup` now
  creates owner-only per-store configuration, generates and preserves the
  search cursor HMAC key, bootstraps authorization idempotently, and keeps the
  shared launcher fail-closed for malformed or unreadable configuration.

## 0.7.0 — 2026-09-19

- Add orthogonal ceremony pause, resume and irreversible cancellation plus
  sealed ceremony, state and step deadlines across Rust, gRPC and both MCP
  backends. Paused sessions drain already accepted fenced work; timed-out or
  terminal late results become idempotent observations without changing
  outputs or terminality. Historical event bytes remain stable, and snapshot
  envelope v2 prevents older writers from reopening a partial lifecycle tail.

- Stream resumable ceremony progress as sealed event records over gRPC, both
  MCP backends and `EmbeddedMade`. Requests bound replay and waiting, return an
  explicit resume cursor/end reason, catch up with external store writers and
  cancel producers on client drop. (#163)
- Add composable `stages[].pattern` authoring for broadcast/collect, managed
  group chat, maker-checker, bounded handoff and magentic task-ledger flows.
  Ship executable fragments, cross-edition design parity and Mermaid pattern
  regions with concurrent fork/join rendering. (#159)
- Add an explicit application opt-in for bounded parallel initial proposals,
  sharing one call pool across simultaneous councils. Record experiment 003
  with a controlled provider-capacity fixture; retain sequential defaults. (#161)
- Add durable child-ceremony spawning with sealed publications, projected
  inputs, deterministic lineage and bounded depth. Parent steps open every
  planned child before completing; `children_completed` joins accept only
  verified terminal records, and cursor recovery resumes crashes across
  embedded, gRPC and both MCP backends. (#160)
- Add typed `synthesize` and deterministic strict-majority `vote` aggregation
  to the first step after an all-siblings concurrent join. YAML, design,
  protobuf, both MCP backends and the embedded facade share one schema;
  omitted aggregation preserves existing definition bytes and digests. (#156)
- Adopt the full-color Cuatro voces artwork and English slogan in the README,
  documentation, plugin and skill cards, MCP identity, and Helm chart icon.

- Expose all council, agent and output-contract operations through
  `EmbeddedMade` and the embedded MCP backend. Local composition accepts
  injected registries, agent factories, deliberation stores, validators,
  scoring, execution and messaging ports; defaults remain socket-free,
  retain in-process messages and reject orchestration until an executor is
  configured. (#157)
- Run siblings in concurrent ceremony states with bounded automatic fan-out,
  durable claims before handlers, drained completions and early-join checks
  between batches. Document delegated host/subagent fan-out and prove distinct
  claims from two processes sharing SQLite. (#155)
- Project peak live ceremony claims per state visit/iteration and classified
  step failures from ordered sealed events in both editions. Preserve
  `NoValidProposal` as a typed `StepFailed` v4 result; old payloads retain
  their bytes and versions. Clarify that `num_agents` caps council size. (#158)

- Wait for a private NATS inbox round trip before E2E scenarios trigger events
  from another connection. The harness no longer treats a local socket flush
  as server acknowledgement of its subscription. (#153)

## 0.6.0 — 2026-09-18

The release installation paths require public 0.6.0 assets and the stable
`marketplace` branch at that release. Before publication, use the
[source candidate route](docs/embedded/README.md#test-a-source-candidate).

### Breaking client changes

- Require the accepted claim's opaque `claim_fence` on completion across
  direct RPC, both MCP backends and Rust. Missing identities are refused;
  Rust callers must retain the new claim output and pass its fence to
  completion. Claim responses keep
  the accepted snapshot/audit identity; delegated and application-owned work
  cannot rebind old results to a replacement claim. (#127)
- Validate unique report ids, reconsideration conditions and scoped recipients
  with a shared 100-item cap at command boundaries. Report ids and conditions
  must be nonempty; empty recipient lists address the table. Rust callers use
  the validated list types and fallible constructors. Historical event payloads
  remain readable. (#100)

### Execution and diagnostics

- Add durable state visits to execution coordinates and fact identities. New
  transitions seal destination reset sets; old event bytes and fold behavior
  remain compatible. State repetition retains its visit; a transition opens a
  new visit. New event schemas require a compatible reader. (#129)
- Warn during definition analysis when global `all_steps_completed` can wait
  on downstream work. Runtime guard semantics are unchanged. (#143)
- Fix counted-join serialization so `steps_completed:n` definitions can be
  published, reopened and executed across the shared surfaces. Other guard
  representations and existing definition digests are unchanged. (#150)

### Installation and documentation

- Prepare the co-located marketplace identity `made`, displayed as **MADE**,
  independently of KMP. The stable branch advances only after the new immutable
  release and its required assets publish. (#39)
- Rebuild documentation from a new structure around local setup, host execution,
  public contracts and service operations; preserve previous prose and hashes.
- Add the MADE block wordmark and matching SVG to active entrypoints.
- Remove the repository `.kmp` memory export; this does not remove live stores.

[Migration guidance](docs/migrations/README.md) covers required client changes
and historical-data behavior. The
[hardening prose snapshot](docs/history/hardening-integration-2026-09-18/INDEX.md)
preserves the incoming ADRs and implementation notes without changing the
original documentation archive.

## 0.5.0 — 2026-09-18

Event-stream foundation, durable SQLite session state/memory, ceremony
history and reporting, cross-surface parity, and bounded concurrency,
repetition, transitions and context primitives. Hosts still schedule and
perform external work; full orchestration patterns remain future work.

[Complete release record](docs/history/pre-rebuild-2026-09-18/CHANGELOG.md#050---2026-09-18)
· [Release](https://github.com/underpass-ai/made/releases/tag/v0.5.0).

## Earlier release records

The archived changelog retains the complete entries and validation detail
for [0.3.0](docs/history/pre-rebuild-2026-09-18/CHANGELOG.md#030---2026-09-03),
[0.2.0](docs/history/pre-rebuild-2026-09-18/CHANGELOG.md#020---2026-09-02),
and 0.1.0–0.1.6. The v0.2.0 binary provides the one-time Redb-to-SQLite
conversion needed by old stores. Use the [migration guide](docs/migrations/README.md)
before changing stored data or clients.
