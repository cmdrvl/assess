# assess

![assess: deterministic decision classification. A painterly dashboard showing a complete evidence bundle (delivery.lock, shape.report, rvl.report, fingerprint.catalog, verify.report, canon.mapping) being mapped through a visible policy.yaml file onto a four-band verdict strip. Three bands (PROCEED, ESCALATE, BLOCK) are dimmed; one (PROCEED_WITH_RISK) is lit and chosen. A reason chain below names the rule, the matched evidence, the observed value, and the decision. A WHAT ASSESS DOES NOT DO panel forbids interpretation, policy adjustment, guessing, and override. A triage tag hanging by a string carries four color-coded stickers, with the chosen band peeled off and attached to a delivery folder.](docs/images/assess.webp)

> *Given this policy and this bundle, here's the action.*

**Deterministic decision classification over a spine evidence bundle.**

`assess` is the epistemic spine tool that turns a complete set of upstream evidence artifacts into one declared decision:

- `PROCEED`
- `PROCEED_WITH_RISK`
- `ESCALATE`
- `BLOCK`

It answers one narrow question:

**Given this policy and this evidence bundle, what action band should we assign?**

> **Try `assess` offline in your browser:** Walk through the interactive 4-step demo and copy-ready Claude Artifact prompt at **[cmdrvl.com/tools/assess/](https://cmdrvl.com/tools/assess/)** (zero uploads, works offline) · Browse all 17 interactive CLI demos at **[cmdrvl.com/tools/](https://cmdrvl.com/tools/)**.

---

## Quickstart

Install with Homebrew:

```bash
brew install cmdrvl/tap/assess
```

Build from source:

```bash
cargo build --release
./target/release/assess --help
```

Run a decision against a policy:

```bash
./target/release/assess \
  fixtures/artifacts/shape_compatible.json \
  fixtures/artifacts/rvl_real_change.json \
  fixtures/artifacts/verify_pass.json \
  --policy fixtures/policies/loan_tape_monthly_v1.yaml \
  --json
```

Use a policy ID to resolve from the search path:

```bash
./target/release/assess \
  fixtures/artifacts/shape_compatible.json \
  fixtures/artifacts/rvl_real_change.json \
  fixtures/artifacts/verify_pass.json \
  --policy-id loan_tape.monthly.v1 \
  --json
```

Scan outcomes without opening the full JSON artifact:

```bash
./target/release/assess \
  fixtures/artifacts/shape_compatible.json \
  fixtures/artifacts/rvl_real_change.json \
  fixtures/artifacts/verify_pass.json \
  --policy-id loan_tape.monthly.v1 \
  --render summary

./target/release/assess \
  fixtures/artifacts/shape_compatible.json \
  fixtures/artifacts/rvl_real_change.json \
  fixtures/artifacts/verify_pass.json \
  --policy-id loan_tape.monthly.v1 \
  --render summary-tsv
```

Run the article claims-verifier example bundle:

```bash
./target/release/assess \
  fixtures/artifacts/benchmark_claims_high.json \
  fixtures/artifacts/article_verify_pass.json \
  fixtures/artifacts/decoding_claims_converged.json \
  --policy fixtures/policies/claims_verifier_graam_v1.yaml \
  --json
```

This fixture shows the non-standard tool path used by `cmdrvl-cli`
claims-verifier. `article_verify.v0` and `decoding.spine.v0` both set explicit
top-level `tool` values so policy rules can match the canonical identities
`article_verify` and `decoding`.

Inspect metadata:

```bash
./target/release/assess --describe
./target/release/assess --schema
./target/release/assess --input-schema
./target/release/assess --version
./target/release/assess --robot-triage
./target/release/assess capabilities --json
./target/release/assess robot-docs guide
./target/release/assess doctor health --json
./target/release/assess doctor capabilities --json
./target/release/assess doctor robot-docs
./target/release/assess doctor --robot-triage
```

Query the local witness log:

```bash
./target/release/assess witness last --json
./target/release/assess witness query --json
./target/release/assess witness count --json
```

Run read-only doctor diagnostics for agent automation:

```bash
./target/release/assess doctor --json              # health (cmdrvl.doctor.v1)
./target/release/assess doctor capabilities --json # cmdrvl.doctor.v1 embedding the operator.v1 contract
./target/release/assess doctor triage --json       # triage + next_actions
./target/release/assess capabilities --json        # operator.v1, byte-for-byte `assess --describe`
./target/release/assess robot-docs guide
```

`assess doctor` exits `0` when healthy and `1` when unhealthy (`2` is reserved for
usage errors). `doctor health --json` and `doctor robot-docs` keep working, and
`assess --robot-triage` / `assess doctor --robot-triage` remain as deprecated aliases
of `doctor triage --json` for at least one release. The old per-tool schema ids
(`assess.doctor.{health,capabilities,triage}.v1`) are replaced by
`schema_version: cmdrvl.doctor.v1`; the read-only detail fields (`checks`,
`observed_paths`, `config_footprint`, `side_effects`) are still present. `assess
capabilities --json` and bare `assess --json` now print the `operator.v1` document
instead of the old doctor-capabilities payload.

`assess doctor` does not read artifacts or policy files, construct bundles,
evaluate rules, query or append witness ledgers, write `.doctor/` artifacts, or
contact providers. `assess doctor --fix` is intentionally unsupported.
The top-level agent entrypoints are read-only aliases over the same doctor
contract; they exist so an agent can discover the CLI without remembering the
doctor namespace first. Bare `assess` prints long help and exits 0.

Configuration footprint:

- User policy fallback: `~/.cmdrvl/config/assess/policies/`
- Shared witness ledger fallback: `~/.cmdrvl/state/witness/witness.jsonl`
- Explicit overrides: `ASSESS_POLICY_PATH` for policy search paths and
  `EPISTEMIC_WITNESS` for a specific witness ledger
- First use copies legacy `~/.epistemic/policies/` and
  `~/.epistemic/witness.jsonl` into the canonical locations, leaves legacy
  files in place, and writes path-only records to
  `~/.cmdrvl/migrations/applied.jsonl` and
  `~/.cmdrvl/notices/deprecated-paths.jsonl`

---

## Exit Codes

| Exit | Meaning |
|------|---------|
| `0` | `PROCEED` or `PROCEED_WITH_RISK` (the risk is in the JSON output, not the code) |
| `1` | `ESCALATE` |
| `2` | refusal, CLI error, or witness I/O error — never a policy verdict |
| `3` | `BLOCK` — a valid, deterministic policy verdict, distinct from refusal |

`case $?` can therefore tell a malformed invocation or missing input (`2`) from a clean `BLOCK` (`3`).

**Migration (assess 0.3.0 → next release):** `BLOCK` moves from exit `2` to `3`, and `PROCEED_WITH_RISK` moves from exit `1` to `0`. Scripts that treated `2` as "blocked" must now check `3` (and still treat `2` as "invocation failed"); scripts that halted on `1` for `PROCEED_WITH_RISK` must read `decision_band` from `--json` output instead. The full contract is spine-rules `docs/exit-codes.md`.

---

## Output Modes

- default: compact human-readable decision or refusal report
- `--json`: canonical `assess.v0` JSON artifact or structured refusal envelope
- `assess --json`: the `operator.v1` contract document when no artifacts are supplied
- `--json` and `--render` are mutually exclusive (usage error, exit `2`); `--render summary` is one line, `--render summary-tsv` is a header plus one row; both are derived from the same decision or refusal object that `--json` prints
- Typos: a long flag or subcommand name exactly one edit (insert, delete, substitute, or swap adjacent letters) from a valid name of the command you are inside gets one `hint: did you mean `--json`?` line on stderr. A tie or a far miss gets no hint, and a hint never changes the exit code (`2`) or writes to stdout. Top-level subcommand typos (`assess capabilites`) cannot be detected because a bare word is an artifact path
- `--out PATH` (alias `--output`): write the report to `PATH` instead of stdout; stdout stays empty and the exit code is unchanged (a failed write is exit `2`)
- No ANSI escapes are emitted when output is piped, `NO_COLOR` is set, or `TERM=dumb`
- `assess witness query|count|last`: an empty result is exit `0` (`[]`, `{"count":0}`, `null`)
- `--render summary`: one-line operator summary with decision/refusal, matched rule, risk code, tools, witness state, and refusal code
- `--render summary-tsv`: stable header + row TSV summary for shell pipelines

---

## Why assess exists

The upstream spine tools each answer different questions:

- `shape`: can these artifacts be compared?
- `rvl`: what materially changed?
- `verify`: did declared constraints hold?
- `coverage`: does the observed population cover the claimed universe and meet statistical adequacy?
- `benchmark`: did the extracted facts match gold truth?

But after those reports exist, something still has to decide what to do next.

`assess` exists so that decision is:

- declared
- versioned
- deterministic
- reviewable as policy instead of ad hoc agent logic

`assess` does not change truth. It classifies already-produced evidence into action bands.

---

## What assess owns

- policy loading, validation, and content-addressed hashing
- complete-bundle epistemic-basis checks
- deterministic ordered rule matching (first match wins)
- one decision artifact per invocation
- structured refusal envelopes for unsafe or incomplete assessment attempts
- local witness receipt logging

## What assess does not own

- fact production
- structural comparison
- diffing
- business-rule validation
- gold-set scoring
- entity resolution
- factory winner selection

That means:

- `verify` stays the constraint primitive
- `coverage` stays the population coverage and statistical adequacy primitive
- `benchmark` stays the scoring primitive
- `assess` stays the decision primitive

---

## Where assess fits

`assess` sits after the evidence-producing tools and before sealing:

```text
shape / rvl / verify / coverage / benchmark -> assess -> pack
```

Related tools:

| If you need... | Use |
|----------------|-----|
| Structural comparability | `shape` |
| Material delta analysis | `rvl` |
| Constraint validation | `verify` |
| Population coverage & statistical adequacy | [`coverage`](https://github.com/cmdrvl/coverage) |
| Gold-set correctness scoring | `benchmark` |
| Evidence sealing | `pack` |

Use `assess` when the question is:

**Is this evidence bundle good enough to proceed, risky enough to annotate, uncertain enough to escalate, or unsound enough to block?**

---

## Policies

Policies are YAML files conforming to the `policy.v0` schema (`schemas/policy.v0.schema.json`).

To author one without reading the source, use `assess --input-schema` for the JSON Schema and
`assess robot-docs guide` or `assess --help` for the same minimal policy example. A policy has
`schema_version`, `policy_id`, `policy_version`, and ordered `rules`; matchers use `outcome`,
`outcome_in`, `refusal`, and `signals`. Decision bands are `PROCEED`, `PROCEED_WITH_RISK`,
`ESCALATE`, and `BLOCK`.

A policy declares:

- `requires`: which upstream tools must be present in the evidence bundle
- `rules`: an ordered list of condition/action pairs (first match wins)
- `default`: exactly one rule must be marked as the default fallback

When a policy needs multiple reports from one tool, declare typed `roles`
such as `verify_ground: {tool: verify}` and `verify_run: {tool: verify}` under
`roles:`, then use those names in `requires` and rule matchers. Supply the
reports with `assess --bind verify_ground=ground.json --bind verify_run=run.json --policy policy.yaml`.
Explicit bindings include the role, canonical tool, artifact path, and SHA-256
in the report and witness ledger. The producing tool version is included when
the input report provides it.

v0 uses exact-equality matching only. No CEL, no expression engine, no numeric-threshold DSL.
Numeric signal values are parsed from their original JSON or policy token with the shared
bounded exact-decimal type: equal spellings have equal identity, distinct values never collapse,
and JSON strings remain strings. This path does not convert values through `f64`; a token outside
the core bounds is a typed `E_BAD_ARTIFACT` or `E_BAD_POLICY` refusal rather than a rounded value.
For YAML policies, the original scalar token and its parser-reported style are used: plain
JSON-compatible numeric scalars are recovered exactly, while quoted numeric text remains a
string. YAML-only numeric spellings that the released tool treated as numbers (`+5`, `.5`,
`0x1A`, and `0o10`) are converted with exact integer/decimal arithmetic; no f64 conversion is
used. `1_000`, `.inf`, `.nan`, and leading-zero `012` retain the released behavior of not
matching numeric artifact values. YAML merge keys (`<<:`) remain unsupported and are refused
when they would be needed for exact numeric recovery. A plain number that `serde_yaml` cannot
represent with the same numeric type (for example `1e400`) is recovered from the parser's exact
source token when it remains within the core bound; only an out-of-bounds exponent is a typed
`E_BAD_POLICY` refusal, never a rounded or silently retyped match. The bounded event-tree
resolver accepts anchored aliases and standard core tags, but refuses recursive or expansion-bomb
aliases with `E_BAD_POLICY`. Nodes added by alias expansion are capped at 100,000 and a
conservative 16 MiB expanded-node estimate is checked before alias subtrees are cloned; ordinary
non-aliased policy nodes do not consume this expansion budget. Compatibility
differences from released 0.4.1 are intentional:
plain numeric `5` now matches `5.0` by exact numeric value, and duplicate YAML mapping keys are
refused instead of being accepted ambiguously.

Policy resolution:

1. `--policy <path>` loads a policy from a file path
2. `--policy-id <id>` searches `ASSESS_POLICY_PATH` directories, builtin policies, and `~/.cmdrvl/config/assess/policies/` for a matching `policy_id`

---

## Refusal Codes

When assess cannot produce a valid decision, it emits a structured refusal envelope:

| Code | Meaning |
|------|---------|
| `E_BAD_POLICY` | Policy file is malformed YAML or fails schema validation |
| `E_AMBIGUOUS_POLICY` | Both `--policy` and `--policy-id` were specified |
| `E_UNKNOWN_POLICY` | Policy ID could not be resolved from search paths |
| `E_BAD_ARTIFACT` | An artifact file could not be read, parsed as JSON, or contains an out-of-bounds exact signal number |
| `E_DUPLICATE_TOOL` | Multiple artifacts claim the same upstream tool |
| `E_INCOMPLETE_BASIS` | Required tools are missing from the evidence bundle |
| `E_MISSING_RULE` | No rule matched the evidence (should not happen with a default rule) |

---

## Library: in-memory evaluation

Without the default `cli` feature, the crate is the decision engine alone: no
`clap`, no file system, no environment, no clock and no witness ledger. It
builds for `wasm32-unknown-unknown`, which is how
[`@cmdrvl/web`](https://github.com/cmdrvl/web) runs assess in a browser.

```toml
assess = { git = "https://github.com/cmdrvl/assess", tag = "v0.6.1", default-features = false }
```

```rust
let artifacts = r#"[
  {"path": "shape.json", "text": "<shape report JSON>"},
  {"path": "rvl.json", "text": "<rvl report JSON>"},
  {"path": "verify.json", "text": "<verify report JSON>", "role": "verify"}
]"#;
let out = assess::evaluate_bundle_json(artifacts, policy_yaml_bytes, "policy.yaml");
// out.json: the assess.v0 decision or refusal, exactly as `--json` prints it.
// out.exit_code: 0, 1, 2 or 3, as the CLI exits.
```

Each artifact's `path` is its name in `epistemic_basis` and `text` its exact
bytes; `role` binds it like `--bind ROLE=PATH`. List positional artifacts
before bound ones, as on the command line. `policy_yaml` is the policy file's
bytes (its SHA-256 is the policy hash), and the last argument is the name the
CLI would have read it from. With the same names and bytes, the output equals
`assess <ARTIFACT>... --policy <POLICY> --json` byte for byte;
`tests/portable_parity.rs` checks this against the binary across all four
bands and the bundle and policy refusals. Policy lookup by `--policy-id` and
the witness ledger stay CLI-only.

---

## Repository Structure

| Path | Purpose |
|------|---------|
| `src/main.rs` | Thin binary entrypoint |
| `src/lib.rs` | Module tree and top-level execution surface |
| `src/portable.rs` | In-memory `evaluate_bundle_json` (no `cli` feature, wasm32) |
| `src/cli/` | CLI argument parsing, routing, exit-code model |
| `src/policy/` | Policy loading, validation, schema types |
| `src/bundle/` | Artifact loading, basis derivation |
| `src/evaluate/` | Rule matching and decision orchestration |
| `src/output/` | Deterministic JSON, human, summary, and TSV rendering |
| `src/refusal/` | Refusal codes and envelope model |
| `src/witness/` | Local witness ledger, record schema, query surface |
| `schemas/` | Embedded JSON schemas (`assess.v0`, `policy.v0`) |
| `rules/` | Golden-rule enforcement artifacts |
| `fixtures/` | Policy, artifact, and golden-output fixtures |
| `tests/` | 14 named test suites, 147+ tests |

The fixture set includes both the canonical loan-tape bundle and the
claims-verifier bundle. The latter demonstrates that `assess` can classify
spine-compatible reports from upstream tools outside the original
`shape`/`rvl`/`verify` trio when those reports expose `version`,
`policy_signals`, and an explicit canonical `tool`.

---

## Quality Gates

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo check --locked --lib --target wasm32-unknown-unknown --no-default-features
./scripts/ubs_gate.sh
```

---

## Core Invariants

1. **Determinism is constitutional.** Same artifacts + same policy = same decision bytes. No timestamps, no random ordering, no ambient state in decision output.
2. **No expression engine in v0.** Policy matching is exact equality only.
3. **Every input is accounted for.** Every artifact appears in `epistemic_basis`.
4. **Ordered rule matching only.** Rules evaluated in declaration order. First match wins. Default rule must be last.
5. **assess is not a scorer.** It classifies evidence into action bands. Scoring belongs in `benchmark`.
6. **Witness is local only.** Witness records are local receipt logs, not portable evidence.
7. **Refusals are protocol surface.** Structured envelopes, not ad hoc text.

---

## Release

Releases are cut automatically via `.github/workflows/release.yml` when `Cargo.toml` version changes on `main`. The workflow builds cross-platform binaries (5 targets), generates SHA256SUMS with cosign signing, SBOM, and SLSA provenance, and publishes to GitHub Releases and the Homebrew tap.

For the full toolchain guide, see the [Agent Operator Guide](https://github.com/cmdrvl/.github/blob/main/profile/AGENT_PROMPT.md). Run `assess --describe` for this tool's machine-readable contract.

---

## Part of the CMD+RVL Open-Source Suite

- **Interactive offline demo & Claude Artifact prompt: [cmdrvl.com/tools/assess/](https://cmdrvl.com/tools/assess/)**
- **`verify`** ([demo](https://cmdrvl.com/tools/verify/) · [GitHub](https://github.com/cmdrvl/verify)) — evaluate declared constraints and ground quotes against pinned sources
- **`benchmark`** ([demo](https://cmdrvl.com/tools/benchmark/) · [GitHub](https://github.com/cmdrvl/benchmark)) — score candidate extractions against gold assertions (`wrong_value` vs `missing`)
- **`shape`** ([demo](https://cmdrvl.com/tools/shape/) · [GitHub](https://github.com/cmdrvl/shape)) — check schema, key, granularity, and type comparability before diffing
- **`rvl`** ([demo](https://cmdrvl.com/tools/rvl/) · [GitHub](https://github.com/cmdrvl/rvl)) — rank the smallest set of numeric cells explaining >=95% of change
- **`pack`** ([demo](https://cmdrvl.com/tools/pack/) · [GitHub](https://github.com/cmdrvl/pack)) — seal locks, reports, and profiles into an offline-verifiable evidence pack

**In production ([Private Credit Watch](https://privatecredit.watch)):** `assess` gates [Q3 2026 BDC market-coverage claims across 171 reconciled BDCs](https://privatecredit.watch/coverage), classifying denominator evidence bundles from `coverage` into explicit `PROCEED` verdicts sealed inside downloadable `.pack.tar` Roster & Claim Packs.

**Pairing with hosted data & MCPs:** `assess` applies versioned policy gates locally. For upstream provenance receipts and domain policy workflows, pair it with [**Evidence MCP**](https://cmdrvl.com/tools/evidence/) (keyed lineage receipts), [**Signet MCP**](https://cmdrvl.com/tools/signet/) (keyed contract policy review), and [**Vigil MCP**](https://cmdrvl.com/tools/vigil/) (keyed filing and obligation findings). See a live three-scope `assess` walkthrough in [AI Needs More Structure](https://cmdrvl.com/blog/ai-needs-more-structure/).

Browse all 17 interactive CLI demos at **[cmdrvl.com/tools/](https://cmdrvl.com/tools/)**, embed browser verification with **[`@cmdrvl/web`](https://github.com/cmdrvl/web)**, or inspect the full open-source suite at **[github.com/cmdrvl](https://github.com/cmdrvl)**.

---

*`assess` is part of the open-source toolchain from [CMD+RVL](https://cmdrvl.com) ([CLI demos](https://cmdrvl.com/tools/) · [MCP servers](https://cmdrvl.com/mcp-servers/) · [workshops & engagements](https://cmdrvl.com/packages/)). MIT-licensed. Contributions welcome from any practice or stack.*
