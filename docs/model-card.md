# Model card: `models/page.json`

**What it is.** A softmax regression that labels rows of a terminal screen as one of five kinds — `Block`,
`ToolCall`, `Meter`, `Thought`, `Diff` — plus a rule layer that turns contiguous runs of one kind into
components. It is not a language model and it does not generate anything.

**The catalogue has seven kinds; the model labels five.** `Frame` and `Table` are shaped by the rule layer and never
by the model - a floating window is recognised by its border and a table by its numeric columns (ADR 0006,
ADR 0008). That is the split the project runs on: what a thing *is*, is learned; how it is *shaped*, is written.

| | |
|---|---|
| weights | `models/page.json`, **2,778 bytes**: a 19 x 5 matrix and 5 biases, SHA-256 begins `4C0EF9A2F2F6BF0E` |
| features | 19, read off the screen itself: tool glyphs, meter ratios, indentation, box characters, elapsed-time phrases, diff markers, and so on |
| generalisation | **129 recordings, 1,727 frames, every one at 100%** - from 13 distinct commands, including the six
held-out Codex recordings made after training |
| parameters | 100 |
| inference | Rust, `crates/model`, no runtime dependencies |
| training code | `scripts/train_model.py`, `python3 scripts/train_model.py` |
| reproducibility | **deterministic given the pairs**: `--seed 7` and a fixed shuffle, and the pairs are kept locally as `models/page.pairs.jsonl` (ignored, like the recordings). Retraining on them reproduced this artefact byte for byte (the same SHA-256, `4C0EF9A2F2F6BF0E...`) |

## Training data

**153 screens from two agent CLIs and non-agent programs**: 91 from Codex CLI, 46 kept from Grok Build (recorded
while its turns still completed), and 16 drawn or recorded programs that are not the application under study - a
directory listing, a PowerShell listing, a shape panel, a diff and twelve edit reports. Every screen was paired with
the page the *rule-based reader* produced for it — the reader is the teacher, so the model learns to imitate a
program, not to discover structure.

The held-out application, Freebuff, is **not in this data**, and neither is any evaluation set. That absence is the
generalisation test, not an omission: the model has to read an application it has never seen, and the paragraph on
disagreement below says how much of it it gets wrong.

## Evaluation

| set | what it is | result |
|---|---|---|
| every recording here | **129 recordings, 1,727 frames** from **13 distinct commands**, both builders | every one read without an error; both builders consistent with their screens |
| seven evaluation sets | Grok and non-Grok screens, 296 frames | 100% every set |
| Codex, held out | 6 fresh recordings, 90 frames, never in the training corpus | 100% every set |
| **21 recordings, 1,111 frames, never trained on** | **Freebuff, the held-out application** | **100%, every component** |
| fresh batches | recorded **after** training, **34 batches** | 100% every batch, every kind it held |

**The floor matters as much as the score.** `score` also reports a text-only converter that splits
paragraphs; a set where the floor is already 100% cannot distinguish the model from that converter, and
`score` now says so in its output:

```
model 100.0%  floor 100.0%  over 1 frame(s), trained on 153 screen(s)
  the floor reproduces this set exactly, so a perfect score here proves nothing
```

Two of the nine evaluation sets are in that state (`scratch` and `workflow`); the rest have real floors, from 21.9%
on Freebuff to 87.7% on `apps`, and every one is perfect.

## What it cannot do

- **It cannot grow by finding another kind.** It labels five; the seventh kind, `Table`, was added by a rule the model never touches (ADR 0008), and a sixth *label* would be a change
  to the page format, the reader, both renderers and the checks — see `docs/adding-a-component.md`.
- **A table is a run of numbers, a grid of words, or an underlined heading.** `Table` is the seventh kind: two vertical
  strips holding digits in a majority of rows, in a block of its own (ADR 0008); a heading the application underlines;
  or - ADR 0009 - a grid of single words at fixed columns, which is what `ls -C`, `pip list`, PowerShell's `Format-Wide`,
  `column` and `pr` draw. A grid's rows may stop short, down to one name, because a column-major listing does; a row may not skip a column, and the grid still needs two. The values rule admits two agent screens of three or four rows where prose aligns by accident -
  a boundary measured at three thresholds and written into `scripts/measure-tables.py`.
- **A drawn meter reaches the page as text and as a bar.** It was the last kind that could not round trip; it does since
  `emit` gave the meter a line of its own and `next_row` stopped skipping the rows before a plain one. Every kind now rebuilds
  over nine sessions and 136 lines.
- **It is near its ceiling on this feature set.** Measured on the one-application corpus: 60% more corpus gave
  +0.1% row accuracy; a twentieth feature was worse on every screen family; training on plain screens was three times
  worse. The retrain found the one axis those measurements did not vary - the rare-class weight; softening it from
  inverse frequency to inverse square root raised held-out row accuracy from 90.7% to 99.0%.
- **It does not generalise on its own — the assembly does.** Measured with `disagree`, which compares the model's
  row labels with the reader's kinds:

  | set | rows where the model disagrees |
  |---|---|
  | `unseen` (Grok, untrained tasks) | **0.5%** |
  | `tui` | **4.1%** |
  | `workflow` | **5.1%** |
  | `freebuff` (never trained on) | **12.1%** |
  | `apps` | **14.8%** |
  | `structured` | **60.0%** |

  **Rows inside a `Table` or a `Frame` are excluded and counted.** Those two kinds are drawn by rules the model never
  labels, so scoring them says nothing about the model: before the exclusion, `tui` read 43.6% and `workflow` 56.8% -
  numbers about the rules, not the judgement. `disagree` prints how many rows it set aside.

And the disagreements are not spread evenly — they have one shape, measured by confusion pair:

  | reader says | model says | where |
  |---|---|---|
  | Block | **Meter** | 3,180 rows - Freebuff's chrome and status lines |
  | Diff | Block | 579 rows - diffs the model has never seen |
  | Thought | Block | 550 rows - reasoning read as ordinary text |
  | Block | Diff | 59 rows |
  | Block | ToolCall | 2 rows |

  The model over-reads meters and under-reads diffs and reasoning on an application whose screens it has never seen,
  and the guards that stop it are the **narrow** ones — a meter needs a drawn limit, a diff needs an addition beside a
  removal, a reasoning heading must end after its word — all written for other screens, and all doing their job here.

  The pages are still exact because the guards correct what the model gets wrong, not because the model
  learned a second application. **What generalises is the assembly, and the vocabulary it asks the reader for.**
- **Its raw labels disagree with the reader on 0.5% to 60% of rows, set by set.** Structural guards are what keep pages
  exact; the model is one voice in an assembly, not an oracle.
- **`Meter` has producers that are not agents, and two accepted shapes.** An agent prints a budget (`25K / 500K`)
  because a budget is what it manages; `git clone --progress` prints `Receiving objects: 100% (15006/15006)`. The rule
  admits a spaced slash and a parenthesised fraction, and refuses a bare `N/M` because 2,413 corpus lines carry it and
  nearly all are dates. A drawn progress bar with no limit is deliberately not a meter.
- **The model's raw labels are weakest exactly where the pages look easiest.** The worst set is `structured` at
  **60.0%**: plain screens of shell output that a text-only converter already reproduces perfectly. On `cargo test`
  output the model calls `tests::it_adds --- FAILED` a `Diff`, because it learned `---` as a diff marker and nothing in
  those rows is anything else. `workflow`, 45.5% under the previous weights, is **5.1%** now. **The guards are the only
  reason those pages are right**, which is the same conclusion the second agent produced from the other direction.

- **Provenance cannot be carried by the model's pages at all.** A page marks a component `Carried` when its text
  appeared in an earlier frame; `Model::page` sees **one frame at a time**, so it cannot know. Measured across the
  corpus with `provenance --model`:

  | builder | components | carried | contradictions |
  |---|---|---|---|
  | reader | 13,308 | 11,094 | **0** |
  | model | 13,308 | **0** | **11,094** |

  A page from the model is honest about *what* it read and silent about *whether it had read it before*. That is a
  property of the per-frame API, not of the weights, and it would be fixed by giving `Model::page` the frames before
  it — the same threading the reader already does.

- **`Frame` has three shapes and three applications.** A heavy-ruled box (vim's `popup_create`), a single-ruled box
  whose caption sits in the top border - whiptail's `┤…├` form or tmux's `─Title─` run - and an untitled box centred in
  the screen (tmux 3.4's `display-popup`, driven with the recorder's key script). Sixteen components across the three. The declines are as
  tested as the accepts: `vim`'s completion popup (a float without a border), Freebuff's composer (a border touching
  the edge), and a popup drawn off-centre are all `Block`.

- **A budget glued into one token is *declined*, and the cost is measured.** `0/5 hours remaining`, drawn inside the
  second agent's quota panel, is not read as a meter. Accepting it was measured on
  `eval/freebuff/quota-panel` (round 130): the round trip fell from **86/86 to 67/86** because a meter's extent is
  decided by the row that starts it and the reader has no rule that ends one inside a box — it swallowed the panel's
  remaining rows and its closing border. **Nineteen lines for one meter.** The rule stays narrow, and this is now a
  number rather than a preference.

## Every boundary, and what stops it widening silently

Each of these is a place where a rule *could* be widened to catch one more screen, at the cost of reclassifying
screens already in the corpus. Widening is the change that looks like progress, so each boundary names what would
catch it:

| boundary | the rule | the counterexample | the guard |
|---|---|---|---|
| `Frame` | a box with corners, indented from the screen's edge, either **titled** or **centred within two rows of the screen's middle** | vim's completion popup (borderless), Freebuff's composer (a box touching the edge), a tmux popup drawn off-centre, and a boxed table (`┌────┬────┐`), all read as `Block` | `check-hard` forbids `Frame` on `vim-completion-popup` and `tmux-offcentre-popup`; unit tests hold the borderless, off-centre and boxed-table shapes; and `check-hard` forbids `Meter`/`Thought`/`ToolCall`/`Diff`/`Frame` on the two shell-only cases `pane-resize` and `agent-beside-shell` |
| a **divider** | a column of bars **not matched** by a bar on the same rows | a centred `whiptail` dialog, whose border looked like a divider | the `tmux-two-panes` and `grok-help-frame6` fixtures, plus `whiptail-menu` |
| `Meter` | a count against a drawn limit; a percentage is not one | `top`'s `%Cpu(s)` header | the `second machine` job forbids `Meter` on a monitor |
| a **listing** | one `Block`, never a meter, thought or tool call | a directory listing, on any machine | the same job forbids all four on a listing |
| `Diff` | **any** addition beside **any** removal | `- buy milk` / `+ buy eggs`, which is not a patch | a test that *pins the cost* rather than forbidding it: 129 of 171 corpus diffs carry no `@@` hunk header (119 carry no header at all), so narrowing was reverted |
| `Table` | two vertical strips of digits in most rows, in a block of its own | the alignment rule matched vim's help rows and scored zero on `df`; the values rule matches nineteen recordings, two of them agent prose | ADR 0008 accepted; `pane-resize` forbids a table |

**Five boundaries guard against widening; one pins an accepted cost.** The difference matters: forbidding is right
where the wide rule would be *wrong*, and pinning is right where the wide rule is merely *expensive*.

## What it can do that it was not trained for

**A second agent CLI, read without ever seeing it.** Freebuff (`freebuff`, an npm package that draws its own
TUI) was recorded eighteen times, 857 frames, across the whole shape of agent work: reading a file, creating one,
showing a `git diff`, showing a *rename* in a diff, searching several files, a full fix cycle, two refusals where
the task could not succeed, a repository it had never seen, and one session cut short by a quota. Every component
in every frame is reproduced.

| | |
|---|---|
| Block | 4652/4652 |
| ToolCall | 158/158 |
| Thought | 385/385 |
| Diff | 54/54 (two shapes: `+++`/`---` and a `similarity index` rename) |
| Meter | none — freebuff shows `15.4K (1%)` with no limit on screen, so it stays a Block |

That is the claim this model exists to test, and `check-agents` holds it: the recordings are scored, drawn
back, audited, counted, and bounded by shape. Its material is local, like the hard cases.

## Intended use

Describing a terminal screen as structured content, so a renderer that never saw the screen can rebuild
it. `crates/render` does that for HTML, `ui-lm-serve` for a live view, and `ui-lm-capture tui` for text.

## Out of scope

- Interactive programs whose state is not a screen (a daemon, a file).
- Screens whose meaning depends on what was on the screen *before* the frame — the model sees one screen.
- Any decision where being wrong is expensive. It labels rows; it does not verify them.

## Reproducing the numbers

```
powershell -File scripts/check-all.ps1          # the curated axes, both builders
powershell -File scripts/check-fresh.ps1        # record new material and score it
powershell -File scripts/check-diff-fresh.ps1   # the fifth kind, on new material
```