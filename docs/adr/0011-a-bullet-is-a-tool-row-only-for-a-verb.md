# 0011: a bullet is a tool row only when its word is a measured verb

**Date:** 2026-11-09
**Status:** implemented in the working tree

## The question

Freebuff draws a tool row with a bullet (`• Read notes.txt`) and the same bullet introduces a reasoning row
(`• Thinking`). Round 92's rule was: a bullet marks a tool row when the word after it starts with a capital letter. Prose
almost never uses that shape.

Codex breaks that assumption. It draws its tool rows with a bullet (`• Ran Get-Content notes.txt`, `• Explored 1 file`,
`• Exited (status 1) ...`, `• Edited notes.txt (+1 -1)`, `• Added greeting.txt (+1 -0)`) **and wraps its answer and
working prose in the same bullet**:

```
• The first line is: alpha
• I'm switching the command shell explicitly, then ...
• Working (7s · esc to interrupt)
• Bash shell failed because likely bash WSL denied.
```

Measured on the ten Codex sessions recorded for training (138 frames, 1,182 Block and 644 ToolCall components): 110
ToolCalls whose tool word was `The`, 28 `I'm`, 25 `I'll`, 18 `We`, 17 `Need`, plus `Working`, `Bash`, `Short`, `No`,
`Tiny`, `Odd`, `Now`, `Policy`, `This`, `Maybe`, `However`, `Should`, `README`, `Existing` - roughly 300 of 644 tool
components are prose rows. Training on those labels would teach the model that a bullet means a tool call, an error it
would then make on every application.

The old boundary was pinned by `a_bare_bullet_list_reads_as_one_tool_call` with the comment that "no rule here can
tell `• Read the docs` from `• Read notes.txt` without inventing a vocabulary of verbs". The vocabulary now exists, from
measurement.

## What changed

One predicate, asked by the reader and the label path alike (`crate::is_tool_line`):

- the diamond `♦` is always a tool marker - Grok marks tools with it and prose with nothing;
- a bullet is a tool marker only when the word after it is one of the measured tool verbs
  {`Read`, `Edit`, `List`, `Create`, `Search`, `Glob`} (Freebuff: 371/371 tool calls) or
  {`Ran`, `Explored`, `Exited`, `Edited`, `Added`} (Codex's tool rows), or names reasoning (`Thought`/`Thinking`, which
  the Thought rule then takes).

`tool_marker` still recognises the glyph and returns the text after it, because `is_reasoning_heading` needs the rest to
see whether a Thought heading ends after its word.

## Evidence

- Freebuff: every one of its 371 tool calls uses one of the six verbs, so its pages are unchanged by the rule -
  measured 371 before and 371 after.
- Codex: the tool rows above stay `ToolCall`; the training set's 644 tool components became 376, and every word that
  remains is one of the eleven. `• The first line is: alpha` becomes `Block`.
- `cases/hard` fell from 152 to 149, and the three removed rows were changelog bullets - `• Answered questions now
  have a blank line between turns` - which the old rule had called tool calls. The held-out Codex set holds 249 tool
  components.
- The guard tests: a prose bullet labelled `ToolCall` stays a `Block`; five measured tool bullets stay `ToolCall`; a
  diamond row stays a `ToolCall`; `• Thinking` still becomes a `Thought`; `• Thinking about the problem` still does not.

## Consequences

- The bare-bullet boundary now has a measured side: a list whose first word is not a tool verb reads as a block. The
  test is kept and its comment names the vocabulary instead of denying one.
- A tool row drawn with an unmeasured verb after a bullet reads as a block. The list grows only with a recorded screen.
