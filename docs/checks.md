# The checks, and how each was made to fail

A check that has never failed is a check of unknown strength. This is the ledger: every script in
`scripts/`, what it protects, and the failure that was produced to prove it can fail.

**Every row quotes a message the check actually printed when it was broken on purpose.**
32 scripts were each made to fail, and the output kept — five of them re-proven in the last week
because their first proof had been remembered rather than recorded.

## A number inside a check is a claim

Two constants decided a check's verdict for two days and neither was written down as a claim: **three seconds** and **one
count per read**. `check-race` reported `26 of 166 reads during a redraw failed` while passing on its own a minute later,
because the machine was busy with the other checks and one response could be counted as both a success and a failure.

What the ledger asks of an assertion, it now asks of the numbers inside one:

- **a timeout is patience, not a claim.** The claim is that the viewer *answers during a redraw*; the wait was never part of
  it. It is ten seconds wherever a check waits for the viewer under load.
- **one observation, one count.** A read that answers without a page is a different event from a read that never answered,
  and a check that adds both to the same counter cannot say which happened.

Swept afterwards: the four checks that wait on the viewer use five seconds and none of them has ever failed under load;
`check-race`, which waits inside a redraw, uses ten.

| check | protects | how it was made to fail |
|---|---|---|
| `gate.ps1` | clippy, fmt, tests | an unformatted function in a shipped file printed "the gate is closed: 2 check(s) failed, nothing is committed" |
| `check-release` | a published release has three archives and a binary that runs | asking for a tag that does not exist printed "the release had no Windows archive" |
| `check-all` | every curated axis, both builders | making the label path report a different role printed "fields: 688 component(s) compared, 2 differing" | Attempts this month made the reader and the label path change *together*, which this check cannot see — it compares the two builders, so it catches divergence and not a systematic error. Its earlier proof is remembered, not kept. ; and `disagree` runs with a ceiling per population, proven by pinning 1%, which printed "disagree (unseen): 3.5% of rows differ, and the pinned ceiling is 1%" ; four sets carry a disagreement ceiling and the two text-only ones are reported without one, because a ceiling permitting half wrongness is a formality, proven by pinning `apps` at 1%, which printed "disagree (apps): 13.3% of rows differ, and the pinned ceiling is 1%" ; and a set whose floor rises past its ceiling fails, proven by pinning `freebuff` at 21%, which printed "freebuff: floor 21.8% is above the pinned ceiling 21% - the set is mostly text now, and a set of text cannot fail a model" |
| `check-corpus` | everything ever recorded reads without an error — and a failed program holding nothing is caught | every recording reads with both builders | a session with no readable frame produced "no page at all" ; and the pinned diff count in the model card is re-derived from the corpus, proven by quoting 30 instead, which printed "the card says 30 of 61 diffs carry no @@ header; the corpus holds 34 of 61" ; and every kind is carried above its floor, proven by asking for four `Frame` components when the corpus holds three, which printed "a kind is carried by too little material to be claimed" ; and provenance contradictions stay within a pinned ceiling, proven by pinning 20 when the corpus holds 47, which printed "more pages contradict themselves than this project has accounted for" |
| `check-audit` | pages agree with their screens, both builders | a page built by hand with a span past its line, and the assertion made to fail, printed "component \"b\" has a span 0..9 in a line of 2 character(s)" |
| `check-html` | words, pane structure, and that panes are laid out side by side | forcing the renderer flat printed "no pane wrapper"; rendering `data-layout="column"` printed "a paned page was not drawn as panes" ; and that a paned document hides its screen view from a browser, proven by emptying the rule, which printed "the screen view is not hidden from a browser" |
| `check-kinds` | every component kind reaches the document as its own class | all seven kinds probed; demanding `shade` on a meter printed "eval\nongrok\banner: its document holds no shade - a meter must be drawn, not described" ; plus three rows of the catalogue contract (tab strip, table cells, panes), proven by stripping `data-cells`, which printed "the document does not carry a table cells: no data-cells" |
| `check-claims` | no document contradicts the catalogue: counts of kinds, and components called rejected | putting "The five kinds" back in the glossary printed "GLOSSARY.md: says 5 kinds; the catalogue defines 7" ; and a glossary that counts the kinds without defining one, proven by renaming the `Table` entry, which printed "the glossary's kinds section does not define: Table" ; and the catalogue's draw contract, proven by renaming the `Frame` row to `Window`, which printed "the draw contract does not list: Frame" ; and a table row that states the count over a short list, proven by dropping "tables" from the handoff's evidence row, which printed "HANDOFF.md: states the count and its list leaves out Table" ; and a component with no catalogue section, proven by renaming the `Frame` heading, which printed "the catalogue has no section for: Frame" ; and a document that calls a shipped kind unimplemented, proven by appending "`Table` is not implemented." to the catalogue, which printed "docs\catalogue\moreweb.terminal-v1.md: calls Table rejected or absent, and the catalogue defines it" |
| `check-enumerations` | every list of three or more kinds names every kind the catalogue defines | dropping two names from `check-fresh`'s filter printed "scripts\check-fresh.ps1: lists 5 kind(s) and leaves out Frame, Table" |
| `check-loop` | every binding a page offers is accepted by the viewer | making the viewer refuse `ctrl+*` printed "the page offers 3 binding(s) and the viewer refuses 3: ctrl+r, ctrl+w, ctrl+q" |
| `check-tables` | the documented table rule and the shipped reader agree about every component | a predicate that promotes nothing printed "the rule and the reader disagree about a component" ; and a reader that demanded a rectangle again, proven by forbidding short rows, which printed "the predicate would promote 1 component(s) the reader left alone" and named "cases/hard/ls-ragged-grid" |
| `check-schema` | every page the recorder produces satisfies the envelope's schema | replacing `oneOf` with `allOf` printed "every page satisfies the schema" but a schema that requires every kind at once; the real failure was found by validating: 47,141 pages did not satisfy the first, assumed schema ; and a conformance page the schema rejects, proven by deleting `createSurface` from the meter case, which printed "conformance/meter at (root): 'createSurface' is a required property" |
| `check-conformance` | eight stored pages draw the screens they are defined by | changing one word of a case's expected screen printed "table: line 1 differs - the page draws 'Name                        Id         WS', the case expects 'Nom                        Id         WS'" ; and a stored document that has drifted from the renderer, proven by changing one class name, which printed "meter: the stored page.html differs from a fresh render" |
| `check-html-to-tui` | the rendered document can be turned back into the screen | a parser that dropped the text printed "eval\structured\diff-f1 (a diff page): 10 line(s) of the screen cannot be rebuilt from the document" ; now through the shipped `read` command, plus a table this project did not write, proven by collapsing the reader whitespace, which printed "2 line(s) of the screen cannot be rebuilt" ; and a wrapper `div` with a form inside it, proven by disabling the container rule, which printed "a document with a wrapper div read back as 7 line(s), not 6" ; and a diff printed by git itself, which takes the round trip to 7 session(s) and 112 line(s) ; and the row rule, proven by making the reader ignore the stylesheet, which printed "a framework-shaped page read back as 10 line(s), not 4" |
| `check-layout` | a paned page is drawn side by side, and a frame with no split carries no pane container | stacking the stylesheet with `display: block` printed "the pane container's stylesheet does not lay two tracks out in a row" ; and it now walks every recording that holds a split (15 of them), not one ; both builders and every paned recording (30 documents) |
| `check-second-machine` | a screen recorded on this machine round trips exactly, and reads as the same shape on any machine | recording `cmd /c exit` printed "the screen holds no lines, so a perfect round trip would prove nothing"; applying its shape rule to `cases/hard/pane-conversation` printed "a plain directory listing was read as Meter, which no machine's listing is" ; and a whiptail dialog is a `Frame` on any machine, proven by expecting a `Diff`, which printed "a dialog box -> was read as Column=1, Frame=1, and this screen is a Diff" |
| `check-hard` | the hard recordings are no worse — in score, in round trip, and in shape | disabling the paned renderer printed "draws back at 23.8%"; lowering a component ceiling printed "busiest frame holds 2 components, the ceiling is 1"; and blinding a kind's predicate printed "vim-floating-popup — no Frame component, and this case exists for it", the same for Thought and Meter ; and every entry names a case in the folder, proven by renaming one entry, which printed "a table on this check names a case that is not here" ; and the word-grid case's required kind, proven by removing ADR 0009's rule, which printed "ls-word-grid no Table component, and this case exists for it" ; the Frame boundary, proven by widening the centring tolerance to forty rows, which printed "tmux-offcentre-popup holds a Frame, and this screen is the counterexample for it" ; and a Frame's title on real material, proven by discarding the caption, which printed "tmux-titled-popup no Frame titled 'Title Here', and this case exists for it" ; and the word grid's ragged row, proven by demanding a rectangle again, and again by demanding two cells in every row, each of which printed "ls-ragged-grid no Table component, and this case exists for it" |
| `check-validate` | the validator agrees and disagrees correctly | a validator forced to accept everything printed "the validator accepted a dump with a wrong cell"; and with the recording made deterministic the check says "agree on all 400 cell(s)" and "disagree on 1 of 400 cell(s)" |
| `check-sizes` | the smallest and largest screens round trip | demanding more lines than exist printed "only 30 line(s) of content, so nothing was really drawn" |
| `check-scrub` | a shared pair keeps its catalogue | removing the protection printed "the catalogue's name was scrubbed away" |
| `check-agents` | the second Agent CLI reads perfectly, untrained — and its material holds structure | with the recordings moved away: "no second-agent recordings on this machine, so nothing was exercised"; with a prose-only recording swapped in: "every component was one kind (Block), so the set tests nothing"; with a lowered ceiling: "busiest frame holds 10 components, the ceiling is 3"; and blinding a predicate printed "no Thought component anywhere in the set, and the set exists for it", the same for Diff |
| `check-corrupt` | damaged recordings are skipped, not fatal | rewording the skip message printed "nothing said the frame was skipped" |
| `check-orphans` | a killed runner takes its children with it — killed on purpose, then the same runner without the job object to prove the experiment can see survival | disabling the job's `KILL_ON_JOB_CLOSE` flag printed "a killed runner left its child running" |
| `check-encoding` | every check sets its decoding before the first native capture — the suite's own regression guard | deleting the dot-source from `check-html` printed "check-html.ps1: captures a native command and never loads scripts/utf8.ps1, and moving it after the first capture printed "check-html.ps1: loads scripts/utf8.ps1 after its first capture" |
| `check-readme` | the README describes every command the binary has | replacing a command's name in the README printed "the README never mentions: disagree" |
| `check-docs` | the documents' numbers match the tree | the page said v0.10.0 while v0.13.0 was tagged: "the state page names a release that is not the newest one"; and a spelled count printed "spells 'eighteen checks' - counts belong in digits here" ; and every forbidden guard is named in the boundary table, proven by renaming the borderless popup, which printed "the boundary table does not name the guard on vim-completion-popup" ; and the training count on the model card matches the weights, proven by quoting 500 instead of 434, which printed "the model card quotes a training set that is not in the model file" ; and the model card's feature and parameter counts match the weights, proven by claiming 250 parameters, which printed "the model card describes a different model from the one in the repository" ; and the handoff names the newest release, proven by naming v0.19.0 instead, which printed "the handoff names an older release than the newest tag" ; all three describing documents are checked for the corpus counts, proven by the handoff quoting 88 recordings, which printed "HANDOFF.md says 88 recordings, the corpus holds 97" ; and the implementing guide's document-shape count, proven by putting "ten" back, which printed "the guide says ten document shapes; the catalogue holds 12" |
| `check-race` | the viewer survives redraws and half-written files | flipping the blank-screen test printed "the viewer served the blank screen a program left behind instead of the last one with content" ; the child redraws every 400 ms so the screen is quiet long enough to be framed, after a loaded suite produced one frame and the guard refused |
| `check-interaction` | typing reaches the program | neutralising **both** key writers printed "interaction failed: the typed text never appeared on screen" |
| `check-live-page` | the live page moves, a finished one does not | a constant document printed "the page did not change across three seconds of a drawing program" ; and the served document holds the recording's own words, proven by demanding a word it does not serve, which printed "the served document is missing 19 word(s), such as tick" ; and the viewer serves the model's pages too, proven by demanding a word they do not hold, which printed "the model's served document is missing 19 word(s), such as tick" ; and that the served page reads back as the same screen ("the served page reads back as the screen: 19 line(s)") |
| `check-render-scale` | exporting stays linear | a 50 ms delay per page printed "a page cost 53.1 ms, more than the 11.0 ms limit" |
| `check-fresh` | new material matches the model, the batch finishes, and it holds the kinds a program draws without an agent | an older model scored below the floor on the same batch; with the time limit at one second it printed "recording the batch took 262 s, beyond the 1 s limit" ; and a probe that does not draw its kind, proven by expecting a `Diff` from the dialog, which printed "probe-dialog: the last frame holds no Diff - it says 'frame 1 Frame=1 one pane'" |
| `check-diff-fresh` | a diff on new material is read exactly - Freebuff, on Windows, in a repository on this machine (12 diffs, 31 frames, floor 19%) | removing the diff request printed "no diff appeared, so the check measured nothing" |

And four properties that run under `cargo test`, each proven by mutation:

| property | how it was made to fail |
|---|---|
| 416 screens make no panic and no invalid page | the audit was forced to refuse every page: "416 screen(s) produced a page the audit refuses" |
| 300 pages draw without dropping a word | `render_component` was made to write nothing: "1637 page(s) drew badly" |
| 300 screens through the model make no bad page | the audit was forced to refuse: "300 page(s) from the model fail the audit" |
| 300 byte streams make a consistent frame | the emulator's panic was reproduced: a wide glyph on a 1x1 screen |

## The rule underneath them: nothing is judged from nothing

**Thirteen of the thirty-one checks refuse to pass on empty material.** The count was written as three for a week,
which is what a rule kept in prose rather than in code is worth — it was true when it was written and nobody
counted again. Each guard prints its own sentence:

- `check-audit` — it inspected no recording
- `check-corpus` — there are no recordings, or none carries an exit status
- `check-sizes` — under eight lines of content came back
- `check-diff-fresh` — no diff appeared
- `check-html` — there are no recordings
- `check-agents` — there is no model, or no second-agent recordings
- `check-hard` — the hard cases are not on this machine
- `check-corrupt` — there is no recording to damage
- `check-orphans` — the runner never started its child, or the child was gone before the kill
- `check-encoding` — fewer than twenty checks were found, or fewer than ten capture a native command
- `check-scrub` — no recording with a path was found
- `check-docs` — there is no state page, or no corpus to count
- `check-readme` — there is no README, or the handoff no longer lists the commands

The reason is the floor's reason, one level up: **a check that passes on nothing has proved nothing**, and a
green tick from an empty set is worse than a red one, because it looks like evidence.