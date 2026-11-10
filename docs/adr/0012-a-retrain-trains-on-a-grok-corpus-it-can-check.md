# 0012: a retrain trains on a Grok corpus it can check

**Date:** 2026-11-09
**Status:** implemented in the working tree

## The question

`scripts/retrain.ps1` records its training application fresh on every run: two Grok batches, a dozen edit reports, and
now the ten Codex sessions. On 2026-11-08 the installed Grok Build stopped completing turns on this machine: every
response fails in the local model proxy with

```
Internal error: "serialization error: missing field `sequence_number`"
```

The unified log holds 34 such failures between 2026-11-08 05:37 and 2026-11-09 11:23. The other Grok backends are not
usable either: `grok-4.5` and `grok-4.6` answer `401 Unauthorized from cli-chat-proxy.grok.com ... no auth context`.
The two batches the failed retrain recorded therefore hold only welcome and echo screens - measured: 13 sessions each,
`Block` and `Meter` only, no `Thought`, no `ToolCall`, no `Diff`.

The retrain on that material produced a model blind to those kinds. `check-all` scored every page set at 100%, and the
row-level ceilings caught what pages could not: `disagree` on unseen 74.7% (ceiling 15%), tui 67.1% (ceiling 10%),
apps 24.9% (ceiling 20%), freebuff 49.3% (ceiling 30%). The training pairs held `Thought=0` of 9,280 rows.

## The decision

A retrain trains on a **kept Grok corpus** instead of re-recording the application:

- `scripts/build-corpus.ps1` gains `-SkipGrok`; the retrain passes it, so a broken application cannot poison the pairs.
- `scripts/retrain.ps1` gains `-GrokCorpus` (default `corpus\grok-legacy`). The folder is required, and at least one
  session in it must hold a `Thought` or `ToolCall` component - the material check the failed run lacked.
- The training application's material that survives is carved from the held-out corpus: `eval/unseen/unseen-listing`
  (9 Thought, 18 ToolCall) and `unseen-longlog` (8 Thought, 9 ToolCall), both recorded while the application worked
  (2026-10-28 and 2026-10-29). They are now `corpus/grok-legacy` - 49 frames, `Block 255, Meter 39, Thought 17,
  ToolCall 27`. `eval/unseen` keeps four recordings and loses those two; the corpus totals move from 131 recordings
  and 1,776 frames to 129 and 1,727.

## What this costs, named

- Two held-out sessions become training data. The set's claim changes from "Grok, untrained tasks" to "the Grok
  recordings not in training", and the model card says which recording trained and which is held out.
- The legacy corpus is small: 17 `Thought` rows, where the original training report counted 9 reasoning rows and said
  the model learned the kind from them. The row count is not the test; `check-all`'s ceilings are.
- The shipped model remains recoverable from `v0.66.0` in git; the working tree carries the retrained weights.
- Fresh Grok batches cannot be recorded until the proxy speaks the application's protocol again or the real backend
  has credentials. Reopen with a working turn: the fresh batches may then return, and this decision can be re-measured.

## Evidence

The failed corpus, measured: 2 batches, 13 sessions each, kinds only `Block` and `Meter`. The legacy corpus, measured:
2 sessions, 49 frames, `Block 255, Meter 39, Thought 17, ToolCall 27`. The retrain that failed: 241 pairs, 9,280 rows,
`Block=8808 ToolCall=266 Meter=176 Thought=0 Diff=30`; the ceilings it broke are quoted above.
