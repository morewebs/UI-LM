# 0010: a row the document states is read as a row

**Date:** 2026-11-09
**Status:** implemented in the working tree
**Reopens:** the question `HANDOFF.md` closed as "whether losing side-by-side layout matters: no consumer has asked"

## The question

A framework-shaped page - layout divs, CSS classes, no semantic tags - used to read back as its blocks in document
order: inline spans joined on a line (round 92), each block element was its own line, and a row of block cells became a
column. That was measured and stated as the cost: "a dashboard's side-by-side cells become a column."

On 2026-11-09 the consumer this project is written for said side-by-side matters. The reopening condition in the old
answer was exactly that: "Reopen with a consumer that needs columns."

## What changed

The reader reads the **document's own layout declarations** - the declarations of every `<style>` block, and each
element's inline `style` - for the one fact a terminal can use without a layout engine:

- a container whose `display` is `flex` or `inline-flex`, unless `flex-direction` is `column` or `column-reverse`;
- a container whose `display` is `grid` or `inline-grid` with two or more tracks in `grid-template-columns`, or
  `grid-auto-flow: column`.

Such a container's direct block children are read as **cells on one line, one space apart**, when every one of them
holds one line of text and nothing in the container sits outside a cell. Anything else - an inline child, a child
holding blocks, a `<br>`, stray text - leaves the document reading exactly as it did before.

## What it cannot recover, named

- **A width.** One space separates cells; alignment is not invented, because a class name is not a layout engine.
- **A linked stylesheet.** Only `<style>` blocks and inline `style` are read. A class defined in a `<link>` is invisible.
- **`@media`.** Its body is skipped, so a rule that exists only inside one is not applied.
- **Specificity.** Matching rules apply in document order and the inline style wins. A more specific selector does not
  beat a later one.
- **`row-reverse`.** The cells keep document order; the reader does not reverse them.
- **`repeat(auto-fit, ...)`.** It counts as one track, because its count depends on a width this reader does not have.

## Evidence

`check-html-to-tui`'s framework fixture held ten lines:

```
Dashboard Settings
Name
Status
Uptime
api
running
4d 2h
worker
stopped
-
```

It now holds four:

```
Dashboard Settings
Name Status Uptime
api running 4d 2h
worker stopped -
```

The first row is spans and joins as it always did; the three rows below it are block cells and each is now a row. Unit
tests hold the positive shapes and the refusals: a flex row joins, a flex column stays a column, an inline style states a
row, a grid needs two tracks, a row holding blocks is not glued into one line, and a class prefix (`.flex` against
`flex-1`) is not a match.

The change exposed a latent defect in `close_of`: when the last child of a container was the last element of its tag in
the document, the function returned the child's close as the container's. Every earlier caller had either no same-tag
children or another one after them, so the defect was invisible until rows were read from containers at the end of a
document. It is fixed, and the tests that found it stay.

## Consequences

- The catalogue's "A page may arrive from anywhere" table gains the row, and the sentence "does not invent rows from
  CSS" becomes "does not invent rows from CSS the document does not state".
- The answer to "what does it say when it recognises nothing" is unchanged for a document that states nothing; for a
  document that states a row, the answer is the row.
