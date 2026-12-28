# Roadmap

carcimaid is a pure-Rust mermaid-diagram → SVG renderer, developed against a
structural diff of its output versus the mermaid CLI (the "oracle", mermaid
**11.15.0**, `htmlLabels:false` / `useMaxWidth:false` / `securityLevel:loose`).

**Goal:** render *all* mermaid diagram types, growing compatibility incrementally
against a complete corpus. Progress is measured two ways, both necessary:

- **Structural** — `cargo run -p compliance -- --corpus ./corpus [--filter …]`
  diffs the element trees (tag/class/id/attrs). **Exact passes (0 diffs) is the
  north-star**; tag-similarity is a secondary signal. The comparator ignores
  `<style>` text, so it can report ~1.0 while the render looks wrong.
- **Visual** — render both sides to PNG and compare (the comparator misses
  colour/stroke/font/wrapping, all CSS-driven). The `compliance` run also emits
  `artifacts/corpus/**` which `tools/build_viewer.py` bundles into
  `artifacts/viewer.html` (type filter + jump-to-id). Always regenerate the
  viewer before ending a work session.

## Status

The corpus is **1880 cases across 28 diagram types** (harvested from mermaid's
cypress specs + demos by `tools/harvest_corpus.py`, plus some hand-written
ones). All 28 types are implemented:

| type | cases | exact passes |
|------|-------|--------------|
| flowchart | 232 | 207 |
| sequence  | 185 | 153 |
| class     | 113 | 96 |
| state     | 81  | 81 |
| git       | 133 | 113 |
| er        | 62  | 55  |
| xychart   | 56  | 56  |
| gantt     | 52  | 52  |
| block     | 54  | 54  |
| requirement | 41 | 39 |
| treemap   | 38  | 38  |
| mindmap   | 40  | 35  |
| architecture | 40 | 40 |
| timeline  | 41  | 41  |
| quadrant  | 33  | 32  |
| radar     | 27  | 27  |
| pie       | 27  | 26  |
| kanban    | 34  | 34  |
| sankey    | 46  | 41  |
| journey   | 37  | 37  |
| c4        | 32  | 32  |
| packet    | 28  | 25  |
| zenuml    | 41  | 40  |
| venn      | 58  | 54  |
| ishikawa  | 50  | 45  |
| treeview  | 62  | 54  |
| wardley   | 93  | 79  |
| eventmodeling | 110 | 89 |
| **total compared** | 1826 | **1675** |

(17 of the class cases are inputs the mermaid CLI itself rejects, so all 96
comparable class cases pass. Likewise 20 git cases open with an indented
`---` frontmatter block, which mermaid rejects; all 113 others pass. Three er
cases are inputs mermaid rejects too, so 55 of the 59 comparable ones pass.
One requirement case closes its frontmatter with an indented `---`, which
mermaid rejects, so 39 of the 40 comparable ones pass. The five
`mindmap-tidy-tree` cases indent their frontmatter too, so all 35 comparable
mindmaps pass. Four venn cases are inputs mermaid rejects, so all 54
comparable ones pass. Three Ishikawa cases are inputs mermaid rejects, so 45
of the 47 comparable ones pass. Eight tree view cases are inputs mermaid
rejects, so all 54 comparable ones pass. 14 Wardley cases are inputs mermaid
rejects, so all 79 comparable ones pass. 20 event modeling cases are inputs
mermaid rejects, so 89 of the 90 comparable ones pass. The `pie/negative` case gives a slice a negative value,
which mermaid rejects, so all 26 comparable pie charts pass. Five sankey
cases are inputs mermaid rejects (a circular link, no records, a non-ASCII
label, a `#…;` entity escape and an unknown `nodeAlignment`), so all 41
comparable ones pass. Three packet cases are inputs mermaid rejects (blocks
that skip a bit, run backwards or have no bits), so all 25 comparable packet
diagrams pass. The zenuml case that does not pass draws emoji in message
text, which Chromium measures from its emoji font.)

## Flowchart

Geometry is correct where element trees line up: dagre layout, `curveBasis`
edge routing, viewBox, clusters, and the calibrated node shapes match the oracle
exactly. Text is measured with DejaVu Sans via `ttf-parser` (mermaid's headless
Chromium resolves its font stack to DejaVu); labels wrap into per-word `tspan`
rows, with markdown strings, `\n` and `<br>` breaks and HTML tags treated as
mermaid's SVG labels do; `classDef`/`class`/`style`/`linkStyle`/`click` directives and `:::class`
suffixes are handled; a node with a `click` URL is wrapped in `<a>`, and its
tooltip becomes the node's `title`. `look: handDrawn` nodes, clusters and edges
are drawn by the `roughr` crate (rough.js port): with the oracle's
`handDrawnSeed: 1` the sketches match mermaid's, and nodes are laid out at their
sketched size.
The stylesheet and the colours written onto elements come from `theme.rs`, a
port of mermaid's theme classes, so `themeVariables` and the colours derived
from them are honoured; `fontFamily` and `fontSize` also size the labels, in
the faces `text::Family` lists (other families measure as DejaVu Sans).

Edges can have ids (`A id@--> B`), by which `class` and `@{ curve, animate,
animation }` apply to them, and `~~~` edges only take part in the layout. The
`config.flowchart.curve` and `linkStyle … interpolate` curves are not applied yet.

A node's `@{ icon: … }` is always drawn as mermaid's unknown icon (a `?`), as the
CLI does too with no icon packs. `@{ img: … }` links to the image. mermaid sizes
one without a `w` or `h` by loading it; we make it a 100px square, or as wide as
it is high.

Self-loops are split into three edges through two hidden "cyclic-special"
nodes, and edges to or from a subgraph go through a port of mermaid-graphlib's
`adjustClustersAndEdges` (`layout/graphlib.rs`, shared with state diagrams):
they are re-pointed at a node inside, then cut at the subgraph's box. An empty
subgraph should be drawn as a plain box, but is not yet.

The bottleneck is **structural coverage, not geometry**: once a diagram uses a
feature we don't model, child counts diverge and everything downstream compares
against the wrong element. Remaining flowchart gaps, by corpus frequency:

- **Exotic node shapes** — polygon family (hexagon/trapezoid/parallelogram/
  subroutine) is calibratable like rhombus/circle; path family (stadium/cylinder)
  uses bezier/arc `d` (harder).
- **Edge-label positioning** — `g.edgeLabel` groups need to sit at the edge
  midpoint with sized background rects.
- **ELK layout** — `layout: elk` / `flowchart-elk` run a port of ELK layered
  (the `carcimaid-elk` crate), followed by mermaid's `layout-elk` post-processing. The
  port was compared with elkjs on thousands of random graphs (nested subgraphs
  with and without their own direction, self-loops, labels, merged edges, all
  model-order options) and some of them are kept as tests. Not supported: node
  placement strategies other than Brandes & Köpf, and ELK algorithms other than
  layered.
- **~1px width drift** — advance-width sum runs ~0.04px/char under mermaid's
  browser `getBBox`; a fundamental metric limit that caps some long-label passes.

## Sequence

Implemented end-to-end (`parser/layout/render/seq_defs`, single ordered event
walk sharing one vertical cursor; DOM order follows mermaid's `.lower()`). The
full mermaid sequence CSS is emitted, with the theme's variables (`theme.rs`)
and any `themeVariables`, so renders match visually.

Done: `participant`/`actor` (stick figure) declarations · `box` groupings (with
title-driven width) · all message arrow types incl. the 16 directional arrows
(`-|/` solid / `-//` stick + reverse/dotted) · central connections
(`()`) · notes (left/right/over) · blocks
(loop/alt/opt/par/par_over/critical/break, sections) with depth-proportional
nested margins and titles wrapped to the block (`calculateLoopBounds`) · rect
background regions (nested, drawn outer-first) · activations (`+`/`-` bars) ·
create/destroy participants · `autonumber` (decimal starts and steps, counting on
while off) and `showSequenceNumbers` · title · multi-line (`<br>`) labels ·
`#entity;` escapes · wrapping of notes, messages, participant labels and `box`
names with `:wrap:`/`:nowrap:` or the `wrap` option, at the same words as mermaid ·
`mirrorActors` · spacing for long notes and labels · the `@{ type }` participant shapes (boundary/control/entity/
database/queue/collections), with `alias` · redeclared participants · `link`/`links` popup menus and
`forceMenus` · the `class` of `properties` · `accTitle`/`accDescr`.

Remaining:

- **KaTeX math labels** (`$$…$$`) — out of scope; needs a LaTeX math engine
  (mermaid bundles KaTeX). ReX is the pure-Rust option if visual math is wanted.
- **`properties` icons** (`{"icon": …}`) are not drawn. `details` takes its data
  from an element of the surrounding page, so it only declares the participant.
- **Link menus on figures** (`actor`, `boundary`, `control`, `entity`) — mermaid
  fails to render these diagrams; carcimaid draws them without the menu.
- **Top-level `fontFamily`/`fontSize`** (and `config.sequence`'s) — mermaid
  measures actor and message labels with these; carcimaid always uses the
  default font. `themeVariables` fonts, which only restyle the text and resize
  notes, are honoured.

## Class

Implemented end-to-end (`parser/class`, `layout/class`, `render/class`). Class
diagrams use mermaid's unified dagre renderer, so layout goes through the
flowchart's dagre scopes (namespaces become subgraphs) and rendering reuses the
flowchart's scope walk (`render_scope` with a class-specific `ScopeDraw`).

Done: class declarations (generics `~T~`, `["label"]` titles, `:::css`,
`<<annotation>>`, `{ … }` bodies, `A : member` lines) · member/method parsing
(visibility, `$` static → underline, `*` abstract → italic, return types,
HTML entities) · the `classBox` geometry (annotation/title/members/methods
groups and dividers, bold titles measured with DejaVu Sans Bold) · all relation
types (aggregation/extension/composition/dependency/lollipop, solid/dashed) with
mermaid's marker offsets and `intersect.rect` clipping · relation labels at
dagre's label point · cardinality labels (`edgeTerminals`) · notes (`note for`,
floating) · lollipop interfaces · namespaces: nested, dotted
(`a.b.c` ancestors), `hierarchicalNamespaces: false`, empty namespaces drawn as
boxes · the order mermaid-graphlib's cluster extraction gives nodes, clusters,
and nested namespace directions · self-relations, split like a flowchart's
self-loops · `style`/`cssClass`/`classDef` · `link`/`click`
(href + tooltip) · titles and accessibility text · themes.

Remaining:

- **Markdown in members** (`**bold**`, `*italic*`, `_x_`) and **HTML in notes**.
- **ELK / neo look** for class diagrams (the corpus's `elk-v3` and `handDrawn`
  cases don't actually select them).

## State

Implemented end-to-end (`parser/state`, `layout/state`, `render/state`); every
corpus case matches the oracle exactly. Like class diagrams, state diagrams go
through mermaid's unified dagre renderer, so the layout reuses the flowchart's
dagre scopes and the rendering reuses `render_scope`.

Done: a port of the jison grammar and lexer (states, `state "…" as id`,
descriptions, `[*]` start/end per composite, `<<fork>>`/`<<join>>`/`<<choice>>`,
composite states with `--` concurrency regions, notes (`left of`/`right of`,
multi-line), `direction`, `classDef`/`class`/`:::`/`style`, titles and
accessibility text) · `StateDB.extract` + the `dataFetcher` that turns the
document into nodes and edges · mermaid-graphlib's `adjustClustersAndEdges`
(which composite states are laid out on their own, re-pointing transitions on a
composite at one of its states and cutting them at its box) · self-transitions
split through two hidden "cyclic-special" waypoints · the shapes (rounded
states, title/description boxes, start/end circles, fork/join bars, choice
diamonds, notes, composite and region clusters) with their `intersect`
clipping · edge labels at dagre's point or the cut path's midpoint · themes.

Remaining:

- **`look: handDrawn`** and the **neo** look draw states like the classic look.
- **`click` links** on states are parsed but not drawn.
- **Markdown** in labels is limited to dropping escape tokens (`\\`).

## Git

Implemented end-to-end (`parser/git`, `layout/git`, `render/git`); every corpus
case the oracle renders matches it exactly. mermaid's git renderer places everything
itself and measures text as it draws, so `layout/git` ports
`gitGraphRenderer.ts` as one piece: it builds the element tree in DOM order
and computes Chromium's bounding boxes (rotated commit labels included) for
the title position and the viewBox. `render/git` only serialises it.

Done: a port of the langium grammar (`commit` with `id:`/`msg:`/`tag:`/`type:`,
`branch … order:`, `checkout`/`switch`, `merge` with `id:`/`tag:`/`type:`,
`cherry-pick` with `id:`/`tag:`/`parent:`, `LR`/`TB`/`BT`, titles and
accessibility text) · `gitGraphAst`'s statement semantics and errors · commit
ids without `id:` (`<seq>-<7 hex>`), which replay V8's seeded `Math.random`:
the oracle runs Chromium with `--random-seed=1`, and `parser::git::V8Random`
reproduces its xorshift128+ sequence · branch lanes and label boxes · commit
symbols (normal, merge, reverse, highlight, cherry-pick) · commit labels
(rotated or not) and tags in all three directions · arrows with mermaid's lane
search for rerouted ones · `parallelCommits` · `showBranches`,
`showCommitLabel`, `rotateCommitLabel`, `mainBranchName`, `mainBranchOrder` ·
the git stylesheet and gradient `<defs>` for the five themes (the corpus
adds hand-written `dark` and `forest` cases).

Remaining:

- **`look: neo`** and the `redux*`/`neo*` themes (their geometry and
  drop-shadow filters) are not modelled; the corpus has none.
- **`themeVariables`** overrides (`git0`…, `commitLabelColor`, …) are ignored:
  the stylesheet is the theme's stock one.
- Commit ids and tags are not passed through mermaid's `sanitizeText`.

## Entity relationship

Implemented end-to-end (`parser/er`, `layout/er`, `render/er`). ER diagrams go
through mermaid's unified dagre renderer, so the layout reuses the flowchart's
dagre pass (with ER's 140px node / 80px rank spacing); entities are sized the
way mermaid's `erBox` shape sizes them, and edges are clipped to the boxes.

Done: a port of the jison lexer (first-match rule order, case-insensitive,
exclusive start states, the implicit `\b` jison adds to rules ending in a
word character) and grammar · `ErDB`'s entity ids, aliases (`p[Person]`),
attributes, relationships, `classDef`/`class`/`:::`/`style` and `direction` ·
every cardinality spelling and identifying (`--`, `to`) / non-identifying
(`..`, `.-`, `-.`, `optionally to`) lines, with the four marker pairs · plain
entities (`drawRect`, 100px minimum width) and attribute tables (type / name /
keys / comment columns, absent columns dropped and the slack spread over the
rest, odd/even row stripes, dividers) · `~generic~` types, which mermaid
flattens to plain text · markdown labels (`**strong**`, `*em*`, `_em_`, inline
HTML tags kept as words, `<br>` breaks, wrapping at 200px for edge labels and
plain entities) · label styles (their font size is measured; a bold
`font-weight` never reaches the words) · self-relationships split through two
waypoints · edge labels at dagre's point, measured at 16px and centred at
14px · titles, accessibility text, the stylesheet and gradient for the five
themes (the corpus adds hand-written `base`, `dark` and `neutral` cases).

Remaining:

- **Fallback-font glyphs** — emoji, CJK and some symbols are measured as one
  em; Chromium draws them from fallback fonts with their own widths, which
  leaves the four non-passing cases a few pixels off.
- **`look: handDrawn`** and the **neo** look (and its markers) draw like the
  classic look; `layout: elk` is not used for ER diagrams.
- **Markdown** beyond emphasis, inline HTML and line breaks (headings, lists,
  code spans, `~~strikethrough~~`) is treated as plain text.
- `config.er` options (`nodeSpacing`, `entityPadding`, `minEntityWidth`, …)
  are not read from frontmatter.

## XY chart

Implemented end-to-end (`parser/xychart`, `layout/xychart`, `render/xychart`);
every corpus case matches the oracle exactly. mermaid's xychart renderer
places everything itself, so `layout/xychart` ports its `chartBuilder` (the
orchestrator and the title, axis and plot components) and produces the same
list of drawable elements; `render/xychart` writes them out under their
group paths the way `xychartRenderer.ts` does.

Done: a port of the jison lexer and grammar (jison's first-match rules, the
inclusive `axis_data`/`data` start conditions, unquoted words joined without
spaces as `alphaNum` does) and `xychartDb`'s bookkeeping (automatic `1 --> n`
x ranges and y ranges widened by each plot until an axis is given) · band and
linear axes on the left, bottom and top, with ports of d3's `scaleBand`,
`scaleLinear` and its `ticks()` · bar and line plots (d3 `line()` paths,
rounded to three decimals) in both orientations · `showDataLabel` /
`showDataLabelOutsideBar` labels with mermaid's uniform font-size search ·
the `config.xyChart` options from frontmatter or `%%{init}%%` (a small nested
config reader, `parser/config.rs`) · `themeVariables.xyChart` colours and the
five themes' palettes and stylesheets · titles and accessibility text.

Text is measured as `getBoundingClientRect` reports it, in screen pixels: the
root `<svg>` is `width: 100%` with the chart width as `max-width`, and the
mermaid CLI's page leaves 784px for it, so text in a wider chart is measured
at the scaled-down size.

Remaining:

- **HTML in labels**: mermaid passes titles and categories through DOMPurify;
  carcimaid decodes and re-escapes character references but keeps tags as
  written (DOMPurify would close an unclosed `<b>`).
- `themeVariables` other than `xyChart` (e.g. `primaryTextColor`) and
  `fontFamily` overrides do not change the colours or stylesheet.

## Gantt

Implemented end-to-end (`parser/gantt`, `layout/gantt`, `render/gantt`, with
the date handling in `datetime.rs`); every corpus case matches the oracle
byte for byte, apart from where the today marker lands (see below).

Done: a port of the jison lexer and grammar (first-match rules, exclusive
`click`/`href`/`call`/`acc*` states, the comment rules that swallow a
character before `%`) and `ganttDb`'s bookkeeping (tags, auto ids, sections,
`click` classes) · `getTasks`' date resolution, repeated until tasks waiting
on others resolve: Day.js strict parsing against the `dateFormat` (a port of
`customParseFormat`'s token parser, defaults from the current date and all),
V8's `Date` parser as the fallback, `after`/`until`, durations through
Day.js's `add` (months clamp, days round), `inclusiveEndDates`, and
`excludes`/`includes`/`weekend` stretching ends over excluded days · the
renderer: rows in source or compact order, bars, milestones and `vert`
markers, labels inside or outside their bars (measured as `getBBox`
reports, with SVG's whitespace collapsing), section titles in JavaScript
object-key order, excluded-day ranges, d3's time scale, ticks (automatic or
`tickInterval`, with `weekday`) and `timeFormat` labels on a bottom (and
`config.gantt.topAxis`) axis, the today marker and its style · the
`config.gantt` options, the five themes' stylesheets and `themeVariables`
(`theme.rs`).

mermaid reads the clock: the today marker, dates whose format has no day
(`HH:mm`, `ss`), and `after`/`until` references to missing tasks.
`RenderOptions::now` sets the time carcimaid renders at. The compliance harness
records when the oracle drew each case (`oracle-rendered-at`, else the
SVG's mtime) and renders carcimaid at that time, and the comparator ignores
the today line's `x1`/`x2`, which on charts spanning milliseconds move by
thousands of pixels between the two renders.

Remaining:

- `topAxis` as a statement fails in mermaid 11.15 (its grammar calls an
  undefined `yy.TopAxis`), and carcimaid reports the same error; the config
  option works.
- Day.js week tokens (`w`, `gggg`) and zone names (`z`) need plugins mermaid
  does not load, so they fail in mermaid; carcimaid treats such dates as
  invalid rather than reproducing each failure.
- Character references in text (`#quot;`) are not decoded the way mermaid's
  `encodeEntities`/`decodeEntities` round trip decodes them.

## Block

Implemented end-to-end (`parser/block`, `layout/block`, `render/block`); every
corpus case matches the oracle byte for byte outside the stylesheet.

Done: a port of the jison lexer (first-match rules, exclusive states for
strings, node shapes, block arrows and `classDef`/`class`/`style`) and grammar,
and `populateBlockDatabase`'s bookkeeping (a repeated id only relabels the
first block, `space:n` expands to n spaces, composites keep their own ids and
`columns`, a source node that starts an edge loses its width) · ids that
mermaid generates (spaces, anonymous composites) replay the oracle's seeded
`Math.random` in reduction order · `layout.ts`: block sizes (the widest child
sets every sibling's width), row wrapping by `columns`, and positions · the
old dagre-wrapper shapes (`nodes.js`), their `intersect` functions and
`insertEdge`'s basis curves with marker offsets, `blockArrowHelper`'s arrows ·
labels drawn as `createText`'s tspans, measured as Chromium's `getBBox`
reports them (each word shaped on its own with its advance rounded up to
1/64px, row heights in single precision, stray `<`/`>` kept as text) · the
edge, class and style CSS and the five themes' stylesheets.

Remaining:

- Chained edges (`A --> B --> C`) are a parse error in carcimaid; mermaid
  accepts them but mangles the chain (it draws a block named `undefined`).
- Markdown strings (`"`…`"`) fail in mermaid 11.15 (its lexer returns a
  token the grammar does not expect), and in carcimaid too.
- `themeVariables` overrides do not change the stylesheet.

## Requirement

Implemented end-to-end (`parser/requirement`, `layout/requirement`,
`render/requirement`). Requirement diagrams go through mermaid's unified
dagre renderer (with the 50px spacing its renderer falls back to), so the
layout reuses the flowchart's dagre pass; 38 of the 40 comparable cases
match the oracle byte for byte outside the stylesheet.

Done: a port of the jison lexer (first-match rules, case-insensitive, the
implicit `\b` after word rules, the exclusive `string`/`style`/accessibility
states, and its quirks: a value starting with a keyword fails, whitespace
before a line break swallows it) and grammar · `RequirementDB`'s bookkeeping
(the first field of a body wins, a repeated name keeps its first definition,
`setCssStyle` stopping at an unknown id, `classDef` styles reaching nodes that
already have the class) · edges named `src-dst-0`, so a second relationship
between the same pair replaces the first · `requirementBox`: the kind, bold
name and body labels measured as Chromium's `getBBox` reports them (each word
its own tspan with its advance rounded up to 1/64px), the box around them, the
rough.js rect and divider at roughness 0 (left out when only the last body
line is present, as mermaid does) · markdown in names and fields · node
styles on the box, divider and labels · the two requirement markers, dashed
and `contains` edges, `<<kind>>` labels at dagre's point or the route's
midpoint (rounded to five decimals as mermaid does) · titles, accessibility
text and the five themes' stylesheets (the corpus adds hand-written `base`,
`dark`, `forest` and `neutral` cases).

Remaining:

- **Italic and kerned bold text**: an italic name is measured upright, and
  Chromium kerns some bold pairs (a user style making body text bold) that
  carcimaid does not, leaving such boxes up to a pixel off.
- **`look: handDrawn`** and the **neo** look (and its markers) draw like the
  classic look; `layout: elk` is not used.
- A relationship naming neither a requirement nor an element is an error.
- `themeVariables` overrides do not change the stylesheet.

## Treemap

Done (every treemap in the corpus matches the oracle byte for byte): the
Langium grammar's lexer and parser (indentation nesting, values with commas,
`classDef` and `:::class`, `title`/`accTitle`/`accDescr`, and the errors
mermaid throws for anything its lexer or parser rejects) · d3-hierarchy's
sum, sort and squarified tiling with mermaid's paddings, rounded · the
ordinal colour scales in mermaid's call order, for all five themes · section
labels cut short with `...` and leaf labels shrunk to fit, measured as
Chromium measures them in an SVG scaled into the CLI's 800px page (the screen
font size floored to 1/100px and to FreeType's 1/64, advances rounded up) ·
values formatted with a d3-format port (`valueFormat`, mermaid's `$` cases
included) · class styles reserialized as Chromium writes inline styles back
out · the viewBox from `getBBox` over the shapes and the section and title
texts · the `config.treemap` options and the stylesheets (the corpus adds
hand-written cases for the base theme, config, classes, entities and narrow
sections).

Remaining:

- `themeVariables` overrides (`cScale*`, `cScalePeer*`, `cScaleLabel*`) do
  not change the colours or the stylesheet.
- Glyphs DejaVu Sans lacks (emoji, some symbols) are measured without the
  fallback font, so such labels may be sized differently.
- By design, a `valueFormat` width over 1024 fails the render (d3 pads to
  any width it can build a string for), so a short config string cannot make
  an enormous SVG.

## Venn

Done (every venn diagram the oracle renders matches it with no structural
differences, nearly all of them byte for byte): the jison grammar's lexer and
parser (sets, unions, sizes, bracketed labels, indented `text` nodes,
`style`) and `vennDB`'s errors · venn.js's greedy and multidimensional-scaling
layouts, refined with fmin's Nelder–Mead, and its label placement, with
`Math.random` replayed and `Math.acos`/`atan2` ported from fdlibm so the
minimizers stop where V8's do · the grid of `text` nodes and its debug
outlines · inline styles reserialized as Chromium writes them back out ·
`look: handDrawn`, with rough.js's cross-hatch fill · the five themes with
`themeVariables` overrides · the `config.venn` options (the corpus adds
hand-written cases for all of these).

Remaining:

- `Math.sin` and `Math.cos` come from the standard library, whose last digit
  can differ from V8's, so a coordinate may differ in its last digits.

## Ishikawa

Done (47 cases compared, 45 without structural differences and nearly all of
those byte for byte): the jison grammar, with its rules on blank lines (one
right after the header is an error, as in mermaid) and on the header keyword,
and `ishikawaDb`'s nesting · the renderer's bones, whose place depends on the
measured labels · labels wrapped by characters, `<br>` breaks and entity
escapes · `fontSize`, which only spaces the lines, and
`themeVariables.fontSize`, which sizes the causes' labels ·
`look: handDrawn` · the five themes with `themeVariables` overrides ·
`diagramPadding` and `useMaxWidth`.

Remaining:

- The effect is in bold, and only DejaVu Sans's bold face (and Open Sans's) is
  there to measure it with: in DejaVu Serif its width comes from the regular
  face, and characters DejaVu lacks (CJK) are taken to be 1em wide.

## Tree view

Done (54 cases compared, all without structural differences and nearly all of
them byte for byte): the Langium grammar, where blanks at the end of a line
indent the next name (or are an error, as in mermaid) and statements come
before the names · rows as high as their label's `getBBox`, down to nothing
for a blank name · the `config.treeView` options and
`themeVariables.treeView` · accessibility text. As in mermaid, the `title` is
read but not drawn, the root is always `/`, `look` changes nothing, and labels
and lines are black in every theme unless `themeVariables.treeView` says
otherwise.

## Wardley maps

Done (79 cases compared, all of them the same element for element and
attribute for attribute): the Langium grammar and its lexer, whose keywords have
no word boundary (`buyer` cannot start a bare name) and whose bare names run on
over spaces; checked against mermaid's own parser on 2,500 random inputs as well
· the builder's bookkeeping (repeated components move, links find pipeline
components by name, `evolve` does not) · every element the renderer draws ·
the `wardley` theme variables in all five themes, and the fallbacks they give
way to when a diagram names a theme and sets some of them · the box of
annotations, measured at the size the page shrinks a wide map to.

mermaid's renderer empties the `<svg>` before it draws, its stylesheet included,
so there is none here either: colours are on the elements, and text is in the
font of whatever is around the map. Options in a diagram's own
`config.wardley-beta` (`showGrid`, `nodeRadius`, …) do nothing, as mermaid's
default configuration does not name them and its sanitizer drops what that does
not know. Only a site's configuration can set them, which carcimaid has no
counterpart of.

## Event modeling

Done, but for the width of labels in a bold serif font (we have no such face to
measure with): the Langium grammar and its lexer, the sizes of the boxes, which
mermaid takes from their HTML measured as text, the swimlanes and arrows, and
the `em…` theme variables in all five themes. Checked against mermaid's own
output on 2,400 random inputs, valid and invalid, as well: the differences left
are entity escapes that mermaid cuts in half at the end of data, a tag that never
ends, and an unclosed `%%{`.

Things that look wrong but are mermaid's: a second frame of a namespace gets a
second swimlane; data loses the character before its closing brace (`{x}` is
empty, `{ x }` is not); an empty `data` block runs on into the next one;
`title`, `accTitle` and `accDescr` only parse after something on the same line,
and the accessibility text then starts with its keyword. A tag with attributes in
data comes out of mermaid as malformed XML, so here the tag is dropped. Data with
a blank first line makes mermaid fail, but is drawn here.

## Mindmap

Done (every mindmap the oracle renders matches it with no structural
differences): the jison
grammar's lexer and parser (nesting by indentation, the seven node shapes,
quoted and markdown labels, `::icon()` and `:::class`, comments, and the
"only one root" error) · node sizes as the unified renderer's mindmap shapes
draw them and Chromium's `getBBox` measures them in single precision: labels
wrapped at `maxNodeWidth` with each word's tspan a whole number of 1/64 px
wide, left-aligned labels overhanging their shape, the background a node
with an `::icon()` gets (mermaid draws no icon itself here), and
the cloud and bang paths bounded as Skia bounds their arcs (`arcTo` conics
and `computeTightBounds`, `src/layout/skpath.rs`) · a port of cytoscape's
cose-bilkent layout for a tree (`src/layout/cose.rs`: the radial placement
with `findCenterOfTree`, the spring embedder with its FR grid, and V8's
`Math.pow` values for the cooling schedule) · edges between the points where
cytoscape clips them at its default 30px round nodes · sections, classes,
the viewBox and `config.mindmap` (`padding`, `maxNodeWidth`, `useMaxWidth`),
the stylesheets and the drop-shadow and gradient definitions of all five
themes (the corpus adds hand-written cases for the shapes, icons and classes,
markdown, HTML entities, `#…;` placeholders and escaped text, wrapping, config, the dark and
forest themes, a deep tree and an empty mindmap).

Remaining:

- The `tidy-tree` layout, the neo and `handDrawn` looks and `themeVariables`
  overrides are not used.
- A graph of a thousand nodes or more has a different cooling schedule,
  which uses the platform's `pow` rather than V8's values, so it may settle
  differently.

## Architecture

Done (every architecture diagram in the corpus matches the oracle with no
structural differences): the Langium grammar's lexer and parser (groups,
services, junctions, `in`, edges with sides, arrowheads, labels and
`{group}` endpoints, icons, icon text, quoted and markdown titles,
`accTitle`/`accDescr`) with `architectureDb.ts`' checks · the spatial maps and
group alignments `architectureDb.ts` derives, and the alignment and
relative-placement constraints `architectureRenderer.ts` hands the layout ·
a port of cytoscape's fCoSE layout (`src/layout/fcose.rs`: the compound
graph, constraint enforcement and relaxation, the incremental spring
embedder and its V8 `Math.pow` cooling schedule), run twice as mermaid does,
with the edges bent between the runs · cytoscape's bounding boxes, edge
endpoints and segment points · edge labels along X, Y and XY edges, the
built-in icons with Iconify's id renaming, the viewBox, the
`config.architecture` options and the stylesheets of all five themes (the
corpus adds hand-written cases for the themes, icons, edge and group-edge
labels, markdown titles, numeric ids, disconnected services, groups only,
an untitled diagram, accessibility and config sizes).

The layout shuffles its constraints with `Math.random`, which the oracle's
Chromium seeds with `--random-seed=1`; carcimaid uses the same V8
generator, and counts the calls the page makes before the layout runs (one
when Iconify loads, then one for each `database` icon, whose ids Iconify
renames).

Remaining:

- Icons from registered icon packs (`logos:…`, `fa:…`) are drawn as the
  unknown icon, as the oracle draws them with no packs registered.
- An italic word that ends a centred row is measured with the upright
  font's ink, so its label box can be a fraction of a pixel narrower than
  Chromium's (DejaVu Sans Oblique is not bundled).

## Timeline

Done (every timeline in the corpus matches the oracle with no structural
differences, all but two byte for byte): the jison grammar's lexer and
parser (its ordered, case-insensitive rules: `#` and `%` comments wherever a
token can start, periods running up to the next `:` or `#`, events split on
`: `, `timeline LR`/`TD`, titles, sections, `accTitle`/`accDescr`) with
`timelineDb.js`' bookkeeping (periods before the first section are not
drawn; a repeated section name gets every period of that name) · both
renderers, `timelineRenderer.ts` and `timelineRendererVertical.ts`, with
their quirks (the virtual period nodes are measured as `[object Object]`;
the vertical one draws without the diagram id, so its ids say `undefined`,
and lowers its axis in front of the stylesheet) · `svgDraw.js`' `wrap`:
words and separators split as `/(\s+|<br>)/` splits them, rows measured
with `getComputedTextLength()`, and the empty rows an over-long word leaves
behind · node heights from Chromium's `getBBox` of the wrapped text in
single precision (19px rows `1.1em` apart, rows with nothing to draw left
out), and the SVG's own `getBBox` as a single-precision `RectF` union for the
title position, the axis and the viewBox · the bold `4ex` title · `#…;`
escapes measured as their placeholders and shown as the characters they
name · `config.timeline` (`leftMargin`, `padding`, `disableMulticolor`,
`useMaxWidth`), the top-level `fontSize`, `themeVariables.fontSize` and
`fontFamily`, the neo look's title placement and `data-look`, and the
stylesheets of all five themes (the corpus adds hand-written cases for
both directions, wrapping, long words and titles, comments, colons,
entities, whitespace, repeated and empty sections, the colour cycle, config
options and an empty timeline).

Remaining:

- `themeVariables` colour overrides (`cScale0`…) do not change the
  stylesheet; only the font size and family are applied.
- The `redux` themes and the neo look's gradient (`useGradient`) are not
  drawn.
- One vertical case's height differs from the oracle's in the last bit of
  its single-precision `getBBox`.

## Quadrant chart

Done: a port of `quadrant.jison`'s ordered, case-insensitive lexer and of
`quadrantDb`/`QuadrantBuilder` · titles (statement or frontmatter), axis
labels with and without `-->` (a lone delimiter appends ` ⟶ `), the four
quadrant texts, points with `:::class` and inline styles (`radius`,
`color`, `stroke-color`, `stroke-width`, validated as mermaid does), later
`classDef`s replacing earlier ones, quoted and markdown strings, `;`
statement ends (a title runs to the end of its line), comments,
accTitle/accDescr · the `config.quadrantChart` options (sizes, paddings,
font sizes, axis positions, border widths, `useMaxWidth`) and the axis
moving to the bottom once there are points · the `themeVariables.quadrant*`
overrides, with mermaid's point colour of `hsl(…, NaN%)` (its themes'
`lighten`/`darken` without an amount), taken from the overridden
`quadrant1Fill` only when the configuration names the theme, and border
colours serialised as the browser writes them in a `style` · the
stylesheets of all five themes (the corpus adds hand-written cases for the
themes, overrides, classes, strings, separators, special characters,
accessibility and config options).

Remaining:

- `themeVariables` overrides other than the `quadrant*` ones
  (`primaryColor`, …) do not recompute the quadrant colours.
- DOMPurify closes tags a title leaves open (`<big>` gains a `</big>`);
  the sanitizer does not.

## Radar chart

Done: a port of the `radar.langium` grammar with Chevrotain's lexing as
Langium sets it up (keywords before terminals, a longer `ID` winning over a
keyword, `circle`/`polygon`/`true`/`false` never names, the `NUMBER` regex's
backtracking) and of the radar `db` (labels defaulting to names, `axis
value` entries put in the axes' order, missing ones rejected, the last
setting of each option winning) · titles (statement or frontmatter),
accTitle/accDescr, comments, `radar-beta:` · the renderer's arithmetic
operation for operation (graticule circles or polygons, fractional `ticks`,
values clipped to `min`/`max`, the closed round curve and its
`curveTension`, curves whose entry count differs from the axis count left
out but kept in the legend) · the `config.radar` options (size, margins,
`axisScaleFactor`, `axisLabelFactor`, `useMaxWidth`) · the stylesheet of all
five themes with the `themeVariables` overrides it reads: `cScale0..11`,
`titleColor`, `fontSize`, `lineColor` (which recolours the axes only when
the configuration names the theme) and a `radar` object (whose missing keys
fall back to the default theme's). The corpus adds hand-written cases for
these; every radar case matches the oracle byte for byte.

Remaining:

- `themeVariables` overrides that only feed derived colours (`primaryColor`,
  `background`, …) do not recompute the curve colours.

## Pie chart

Done: a port of the `pie.langium` grammar (the `pie` and `showData`
keywords only before whitespace or `%%`, `NUMBER_PIE`'s sign and its
regex's backtracking, quoted labels with escapes) and of `pieDb` (a label
keeps its first value, negative values are rejected) · titles (statement
or frontmatter), accTitle/accDescr, comments · `pieRenderer.ts` with the
d3 it uses: `d3.pie` over the sections of at least 1%, `d3.arc` and its
centroid, `d3-path`'s rounding, slices that would read 0% left out, the
legend keeping every section, the viewBox grown to the longest legend
label and to the title (measured as `getBoundingClientRect` does: the
advance rounded up to 1/64px, the ink as it is, DejaVu's `ff`/`fi`/`fl`
ligatures formed) · `config.pie` (`textPosition`, `useMaxWidth`) · the
stylesheet of all five themes with the `themeVariables` it reads: `pie1` …
`pie12` (dark leaves `pie12` unset, so its twelfth slice has no fill),
`cScale*` (which the dark and neutral themes copy into the pie colours) and
the `pie*` sizes, colours, stroke widths and opacity. The legend swatches'
`hsl()` colours are serialized as Chromium computes them (CSS Color 4 in
single precision). Every pie chart in the corpus matches the oracle byte
for byte.

Remaining:

- `themeVariables` overrides that only feed derived colours (`primaryColor`,
  `textColor`, …) do not recompute the pie colours.
- `fontFamily` overrides do not reach the stylesheet or the measurements.

## Kanban

Done: a port of the `kanban.jison` grammar, which shares the mindmap's
lexer and statement grammar (the `kanban` keyword, node ids that stop at
`@`, and `@{ … }` shape data with its quoted strings) and of `kanbanDb`
(the first node's indentation is the section level, any other node is an
item of the last section, items before their section rejected; `::icon()`)
· the shape data read as YAML with js-yaml's JSON schema, on one line (a
flow mapping) or several (a block mapping), with flow (`[a, b]`) and block
(`- a`) sequences joined with commas as `toString` does: `label`, `ticket`,
`assigned`, `priority` and `icon`, duplicate keys and upper-case shapes rejected ·
`kanbanRenderer.ts`: sections `sectionWidth` wide side by side, items
stacked under the tallest section title, the sections grown to hold them,
and the viewBox from the drawing's `getBBox` with the `mindmap` padding and
`useMaxWidth` (which the renderer reads instead of the kanban's) · the
`kanbanSection` cluster and the `kanbanItem` card: markdown labels wrapped
10px inside the card, the ticket (linked through `ticketBaseUrl`) and the
assignee under the title, the priority bar (none for `Medium` and unknown
priorities), an icon's label background · the stylesheet of all five
themes. Labels' heights are unioned row by row in single precision, as
Chromium does. Every kanban case in the corpus matches the oracle
structurally; most match it byte for byte, the rest differ only in the
last bit of a float where a height falls halfway between two.

Remaining:

- `themeVariables` overrides are not applied to the stylesheet.
- `look: handDrawn` draws the sections like the classic look (mermaid
  sketches them with rough.js; its cards stay classic either way).
- Icons are not drawn (mermaid only gives their label a background).

## Sankey

Done: a port of the `sankey.jison` grammar (`sankey` or `sankey-beta`, then
`source,target,value` records: bare fields of printable ASCII, quoted ones
that may hold commas, line breaks and `""`; anything else, such as a tab
or a non-ASCII letter, is rejected as mermaid's lexer rejects it), the text
preparation of `sankeyUtils.ts` (blank lines dropped), an unknown `nodeAlignment` rejected, and `sankeyDB`
(nodes in order of first use, ids trimmed and sanitised, values read with
`parseFloat`) · d3-sankey 0.12.3's generator, kept in d3's arithmetic
order: node values, depths and heights (circular links rejected), the four
alignments, the even initial stacking, six relaxation passes with collision
resolution, link breadths, and `sankeyLinkHorizontal` paths ·
`sankeyRenderer.ts`: the `nodePadding` grown by 15 when values are shown,
node colours from `nodeColors` or `scaleOrdinal(schemeTableau10)`,
labels beside their node (by position, or by layer around the largest node
for `labelStyle: outlined`, which draws each label twice), values rounded
to two decimals with `prefix` and `suffix`, links coloured by gradient,
source, target or a fixed colour, and the viewBox from the drawing's
`getBBox()` in single precision (labels included, the `text-anchor: end`
shift in 26.6 fixed point; empty rects and paths with NaN coordinates left
out, as Chromium leaves them out, so zero, NaN and infinite values and
`nodeWidth: 0` size the drawing as mermaid does) · the sankey stylesheet in all five themes.
Every sankey case in the corpus matches the oracle byte for byte.

Remaining:

- `themeVariables` overrides (`fontFamily`, `mainBkg`, `textColor`) are
  not applied to the stylesheet.

## User journey

Done: a port of the `journey.jison` lexer (first-match rules, the
case-insensitive keywords, task names up to the next `:` and task data up
to the next `#` or `;`, comments, the accessibility states) and grammar,
and `journeyDb` (scores read with `Number()`, people split on commas and
trimmed, the actors sorted as JavaScript sorts strings) · the frontmatter
title, sanitised like the `title` statement · `journeyRenderer.ts` and
`svgDraw.js`: the actor legend, with names wider than `maxLabelWidth`
wrapped at spaces and over-long words broken with a hyphen (measured as
Chromium's `getBoundingClientRect()` reports 16px text), and the left
margin grown by the widest legend row past half of it · a section box over
each run of tasks in the same section, with the fills read when mermaid's
renderer module loads (so `sectionFills` never reaches it) · task lines,
faces (smile above 3, frown below, a flat mouth otherwise, `NaN`
included), boxes, people and labels in the `fo`, `tspan` and `old`
placements, `<br>` splitting the `tspan` lines · the title, the activity
line, the bounds and the viewBox, and the `config.journey` options · the
journey stylesheet in all five themes. Every journey in the corpus matches
the oracle byte for byte.

Remaining:

- `actorColours` and other list-valued options are not read (the
  configuration reader takes scalars only).
- `themeVariables` overrides (`fillType0`…, `actor0`…, `faceColor`) are
  not applied to the stylesheet.

## C4

Done: a port of the `c4Diagram.jison` lexer (first-match rules, keywords
as whole words, each keyword's state and the attribute states: quoted
strings, `$key="value"` pairs, and bare text that runs to the next comma,
past a `)` and across lines as mermaid's does) and grammar, and `c4Db`
(elements, boundaries and relationships updated in place when redeclared,
a pair setting the field it names, the boundary types `Enterprise_`,
`System_` and `Container_Boundary` splice in, `UpdateElementStyle`,
`UpdateRelStyle` with `parseInt` offsets, `UpdateLayoutConfig`, `accTitle`
setting the title) · `c4Renderer.js`: the row-filling `Bounds` (the
outermost boundaries share the screen's 800px, and the row count carries
over between sibling boundaries, as mermaid's does), the text of elements
and boundaries measured as `calculateTextDimensions` measures it and
wrapped as `wrapLabel` wraps it, the edge points of each relationship, and
`C4Dynamic`'s numbering · `svgDraw.js`: boxes, databases and queues, the
`«kind»` line, the person images, boundaries (dashed) and deployment nodes
(solid), relationships (a line, then quadratic curves) with their labels,
in the `tspan`, `fo` and `old` placements, and the icon symbols and
markers · the title and the viewBox, the `config.c4` options, and the C4
stylesheet in all five themes. Every C4 diagram in the corpus matches the
oracle structurally, 27 of the 32 byte for byte.

Text is measured in Open Sans (vendored; the oracle's image installs it),
with its fractional advances. Chromium's advances for a few glyphs (`w`,
`y`, `r`) run a hundredth of a pixel or so past the font's, so some labels
come out a pixel narrower than mermaid's; that is the difference in the
other five cases.

Remaining:

- Element and relationship fields mermaid reads only to crash on (a
  `$techn` passed to `UpdateElementStyle`, a relationship whose ends are
  boundaries) are ignored or reported as errors rather than reproduced.
- Sprites, tags, links and legends are parsed but not drawn, as in mermaid
  (a sprite only reserves room for an image).

## Packet

Done: a port of the `packet.langium` grammar (`packet` only before
whitespace or `%%`, `packet-beta`, `INT` with its regex's backtracking,
`start-end`, `start` and `+bits` blocks, quoted labels with escapes) and of
`populate` in `packet/parser.ts` (blocks must follow on from the last bit,
run forwards and have bits, or the diagram is rejected; a block that
crosses the end of a row is split there; rows stop at 10000) · titles
(statement or frontmatter), accTitle/accDescr, comments · `renderer.ts`:
the boxes, labels and bit numbers (one centred number for a one-bit
block), the title row, and the viewBox · `config.packet` (`rowHeight`,
`bitWidth`, `bitsPerRow`, `showBits`, which adds 10 to `paddingY`,
`paddingX`, `paddingY`, `useMaxWidth`) · `styles.ts` in all five themes,
with the `packet` theme variables as mermaid ends up with them: its
`sanitizeDirective` drops every key the default configuration does not
use, which leaves only `labelColor`, `labelFontSize`, `titleColor` and
`titleFontSize`, and in the dark and forest themes a `packet` object
replaces the colours the theme derives from `primaryTextColor` and
`background`/`mainBkg`. Every packet diagram in the corpus matches the
oracle byte for byte.

Remaining:

- `themeVariables` overrides that only feed derived colours (`primaryColor`,
  …) do not recompute the dark theme's packet colours.

## ZenUML

Done: mermaid-zenuml hands the text after `zenuml` to ZenUML's own
renderer (3.48.3), which carcimaid ports whole:

- The ANTLR lexer (its modes, the title and divider predicates, comments
  and whitespace on hidden channels) and the grammar, run as an
  interpreter that picks the alternative ANTLR's prediction would. Results
  are memoized per rule and position, and loops are kept as shared tails,
  so parsing stays linear in the number of statements.
- The tree helpers the renderer reads (signatures, owners and origins,
  `From`/`To`, assignments, the participants a diagram declares or
  implies, frames) and the comment syntax: `[red]`, `[bold, italic]` and
  CSS colours, emoji shortcodes, and the markdown subset (paragraphs,
  code, emphasis, line breaks) that `marked` gives it.
- The layout: `Coordinates` (participant widths in the canvas font, the
  gaps messages need, the positions `find_optimal` settles), the vertical
  pass that measures every statement and fragment, occurrences and their
  depths, return debt (including the shift an assignment makes), groups,
  the frame and the title, then the SVG components in the order ZenUML
  writes them, with its stylesheet and icons. `sequence.useMaxWidth`
  sizes the root as mermaid does.

Every zenuml case in the corpus matches the oracle byte for byte, except
one with emoji in message text.

Remaining:

- Input the grammar rejects is an error; ZenUML's ANTLR parser recovers
  from errors and draws what it could make of the input.
- Emoji and other characters DejaVu Serif lacks are measured with its
  fallback advance, where Chromium uses another font.

## Next diagram types

Every mermaid diagram type now renders. Each new type is a fresh renderer dispatched from the
`Diagram` enum, following the sequence pattern (parser → IR → layout → render,
verified structurally then visually across *all* corpus cases of that type).
