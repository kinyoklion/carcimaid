# carcimaid

A pure-Rust renderer that turns [mermaid](https://github.com/mermaid-js/mermaid)
diagrams into SVG — no browser, no Node.

> *carcinisation, but for diagrams: everything eventually renders to a crab.*

## Why

mermaid is the de-facto diagram-as-text format, but rendering it requires a
headless browser (mermaid runs in the DOM). carcimaid aims to render mermaid to
SVG natively in Rust, suitable for embedding in build tools, docs pipelines, and
servers without spinning up Chromium.

## Approach: compliance-driven development

We treat the official mermaid CLI as an **oracle**. For every diagram in a test
corpus we render twice — with carcimaid and with mermaid-cli — and **structurally
diff** the two SVGs (element tree + classes + text exactly; numeric geometry
within a tolerance). The gap drives development: we grow the parser, layout, and
renderer until the structural diff shrinks to within tolerance.

See [`ATTRIBUTION.md`](ATTRIBUTION.md) for the grammar, layout algorithm, and
corpus this work derives from, all used under their original licenses.

## Workspace layout

| Crate | Path | What it is |
|-------|------|-----------|
| `carcimaid` | `crates/carcimaid` | The library: `parse → ir → layout → render → svg`. |
| `carcimaid-cli` | `crates/carcimaid-cli` | CLI front-end (binary `carcimaid`). |
| `compliance` | `crates/compliance` | Harness: runs the oracle + carcimaid and diffs the SVGs. |
| `roughr` | `crates/roughr` | Rust port of the rough.js subset mermaid uses for its hand-drawn look. |

The corpus lives in [`corpus/`](corpus/), organised by diagram type.

## Usage

```sh
# Render a diagram to SVG
cargo run -p carcimaid-cli -- input.mmd -o out.svg
# or via stdin/stdout
echo 'flowchart TD
  A[Start] --> B[End]' | cargo run -p carcimaid-cli
# For viewers that draw with librsvg (GNOME, Emacs, rsvg-convert), which get
# some of mermaid's SVG wrong; the output then differs from mermaid's
cargo run -p carcimaid-cli -- --librsvg input.mmd -o out.svg

# Run the compliance suite (needs Docker/Podman for the oracle)
cargo run -p compliance -- --corpus corpus --artifacts artifacts
# carcimaid-only (skip the oracle):
cargo run -p compliance -- --no-oracle
```

## Visual comparison viewer

After a compliance run (which writes `<artifacts>/<case-id>/{oracle,carcimaid}.svg`
plus a diff report per case), build a self-contained browser page to compare
every corpus diagram side by side:

```sh
cargo run -p compliance -- --artifacts artifacts/corpus
python3 tools/build_viewer.py            # writes artifacts/viewer.html
```

Open `artifacts/viewer.html` in any browser (no server needed — everything is
inlined). Features:

- **mermaid (oracle) vs carcimaid** rendered side by side, with our pane given a
  mermaid-like theme so unstyled geometry is legible.
- **Next/Prev** buttons and <kbd>←</kbd>/<kbd>→</kbd> keys; filter by diagram
  type and status (diffs/passes/errors), jump to any case by id, sort (by id /
  most / fewest diffs), and a fit-width toggle.
- Each view shows the **case ID** (with a copy button) — use it to give feedback
  on a specific diagram. A per-case notes box saves to `localStorage`, and
  **export feedback** downloads all notes as JSON.
- The source `.mmd` and the structural diff are shown below the renders.

## The oracle (mermaid-cli)

The harness shells out to the official mermaid CLI via its Docker image so the
reference renderer is reproducible. On this NixOS host it runs under rootless
podman; the harness invokes it as `--user 0:0`. One-time host setup, if the
image won't pull/run under rootless podman:

```sh
# ~/.config/containers/policy.json
{ "default": [{"type": "insecureAcceptAnything"}] }

# ~/.config/containers/storage.conf  (single-UID hosts with no /etc/subuid)
[storage]
driver = "overlay"
[storage.options.overlay]
ignore_chown_errors = "true"

docker pull "$(cargo run -q -p compliance -- --print-oracle-image)"
```

The image is pinned to the mermaid release carcimaid targets (11.15.0, see
`ORACLE_IMAGE` in `crates/compliance/src/oracle.rs`), not `:latest`: a newer
mermaid changes the reference output (mermaid 12 lays flowcharts out with ELK
and draws its `neo` look by default), so moving the pin is a deliberate change
made together with a new baseline.

## The compliance baseline (CI)

[`compliance-baseline.tsv`](compliance-baseline.tsv) records, for every corpus
case, how many structural differences carcimaid's SVG has from the oracle's
(`ERR` where carcimaid can't render it yet). CI's *compliance baseline* job
re-runs the suite and fails if any case gets **worse**, or gets **better**
without the baseline being updated, so diffs only ever go down. To record an
improvement:

```sh
cargo run --release -p compliance -- --corpus corpus --artifacts artifacts/corpus \
  --reuse-oracle --write-baseline compliance-baseline.tsv
```

(or take `compliance-baseline.new.tsv` from the job's `compliance-baseline`
artifact) and commit the changed lines with the pull request.

CI's counts are the reference: an oracle run on another architecture (e.g. the
arm64 build of the same image) can differ by a diff or two on
hand-drawn cases, so prefer the job's artifact when the two disagree.

The oracle must be deterministic for this to work, so its config pins
`handDrawnSeed: 1` (mermaid's default seeds the hand-drawn look randomly), and
its Chromium runs V8 with `--random-seed=1`, so `Math.random` (which names git
commits that have no `id:`) gives the same sequence on every run. If
some case still turns out noisy, its entry can be a range (e.g. `8-9`) that
any count inside matches.

## Status

Early but real: all 28 diagram types render.

- **Corpus**: ~1,100 diagrams covering all 28 mermaid diagram types, harvested
  from mermaid 11.15.0's own cypress specs and demos (MIT, per-file provenance
  in each `corpus/<type>/mermaid/SOURCES.tsv`), plus a few hand-written seeds.
- **Themes and looks**: all eleven mermaid themes (`default`, `base`, `dark`,
  `forest`, `neutral`, and the `neo*` and `redux*` ones) for every type but
  ZenUML, with `themeVariables` and the colours derived from them, `fontFamily`
  and `themeCSS`, and `look: neo` for the types that have one.
- **Flowchart** (most mature): parser covers directions, the v11 shape catalog
  (`@{shape: …}`, including the rough.js hand-drawn `look` via `roughr`), icon and
  image nodes, edge chains/styles/labels/ids (with their curves and animations), markdown strings, `A & B` groups, subgraphs with per-subgraph direction,
  `style`/`classDef`/`class`/`:::`/`linkStyle` (font sizes resize the node, and arrowheads take
  the edge's colour), `click` links and tooltips, and YAML frontmatter config
  (`nodeSpacing`/`rankSpacing`, themes and `themeVariables`, whose font also
  sizes the labels). Layout runs the real dagre algorithm
  (via the `dagre` crate) with mermaid's parameters and measures text with the
  same font the oracle resolves to (DejaVu Sans), so node coordinates, edge
  `curveBasis` routing, and the viewBox match mermaid exactly on supported
  features. The renderer emits mermaid's `htmlLabels:false` SVG DOM
  element-for-element.
  `layout: elk` (and `flowchart-elk`) switch to a built-in, dependency-free
  port of the ELK layered algorithm with orthogonal edge routing. It lays out
  nested subgraphs, self-loops and labels as mermaid's ELK does and takes the
  `config.elk` options `mergeEdges`, `considerModelOrder` and
  `forceNodeModelOrder`. The port is the `carcimaid-elk` crate, under ELK's
  licenses (see License), included through the default `elk` feature; without
  it, these flowcharts use the default layout.
- **Sequence** (in progress): participants/actors (UML shapes, boxes,
  create/destroy), all message arrow types, central connections (`()`),
  activations, `autonumber`, notes,
  `loop`/`alt`/`opt`/`par`/`critical`/`break`/`rect` blocks, text wrapping
  (`wrap`), multi-line labels, `mirrorActors`, `showSequenceNumbers`,
  participant link menus (`link`/`links`, `forceMenus`), the `class` of
  `properties`, accessibility text, themes and `themeVariables`.
- **Class**: classes with generics, labels, annotations, members/methods
  (visibility, `$` static, `*` abstract), all relation types with cardinality
  labels, notes, lollipop interfaces, namespaces (nested, dotted, and
  `hierarchicalNamespaces`), `style`/`cssClass`/`:::`, `link`/`click`, and
  `direction`. It reuses the flowchart's dagre layout and scope rendering, and
  measures class titles with DejaVu Sans Bold.
- **State**: states with descriptions, start/end, fork/join/choice, composite
  states with concurrency regions, notes, self-transitions, `direction`, and
  `classDef`/`class`/`:::`/`style`. It reproduces mermaid's cluster extraction
  and edge re-pointing on top of the shared dagre layout; every state diagram
  in the corpus matches the oracle.
- **Git**: commits (`id:`, `msg:`, `tag:`, `type: NORMAL | REVERSE |
  HIGHLIGHT`), `branch` (with `order:`), `checkout`/`switch`, `merge` (with its
  own id, tags and type) and `cherry-pick` (with `parent:` for merges);
  `LR`/`TB`/`BT`; titles and accessibility text; and the `gitGraph` options
  `showBranches`, `showCommitLabel`, `rotateCommitLabel`, `parallelCommits`,
  `mainBranchName` and `mainBranchOrder`. Generated commit ids replay the
  oracle's seeded `Math.random`, so they match it too; every git graph in the
  corpus that mermaid renders matches the oracle.
- **Entity relationship**: entities (quoted names, `name[alias]`), attribute
  tables (types with `~generic~`s, names, `PK`/`FK`/`UK` keys, comments),
  every cardinality spelling (`||`, `o{`, `one or more`, `1+`, `many(0)`, …)
  with identifying and non-identifying lines, self-relationships, `direction`,
  `classDef`/`class`/`:::`/`style`, titles, accessibility text and themes.
  Labels are markdown (`**bold**`, `*italic*`, `<br>`), measured as mermaid's
  SVG text is. It reuses the shared dagre layout; the ER corpus matches the
  oracle except where a label holds glyphs DejaVu Sans lacks (emoji, some
  symbols), whose fallback-font widths are not modelled.
- **XY chart**: `xychart` / `xychart-beta` (vertical or `horizontal`), bar and
  line plots, category and numeric axes (with d3's tick choice for numeric
  ones), titles, accessibility text, data labels, the `config.xyChart` options
  (sizes, paddings, fonts, `show*` toggles, `chartOrientation`,
  `plotReservedSpacePercent`) and `themeVariables.xyChart` colours, in every
  theme. Every xychart in the corpus matches the oracle.
- **Gantt**: sections, tasks with `active`/`done`/`crit`/`milestone`/`vert`
  tags, `after`/`until` references, dates in any `dateFormat` (resolved as
  mermaid's Day.js and the browser's `Date` resolve them), durations,
  `excludes`/`includes`/`weekend`, `inclusiveEndDates`, `axisFormat`,
  `tickInterval`/`weekday`, the today marker, `click` classes, compact
  `displayMode`, accessibility text and the `config.gantt` options, in every
  theme and with `themeVariables`. Every gantt chart in the corpus matches the
  oracle. Charts read the clock as mermaid's do (the today marker, dates without
  a day); `RenderOptions::now` pins it.
- **Block**: `block` / `block-beta` with `columns` (a number or `auto`),
  widths (`id:3`), `space`/`space:n`, nested `block … end` composites (with
  their own ids, widths and columns), every node shape (squares, rounds,
  circles, double circles, diamonds, hexagons, stadiums, subroutines,
  cylinders, leans, trapezoids, flags) and block arrows with their
  directions, edges (`-->`, `---`, `==>`, `-.->`, `--x`, `o--o`, `<-->`) with
  labels, multi-line labels, `classDef`/`class`/`style`, in every theme.
  Generated ids replay the oracle's seeded `Math.random`; every block diagram
  in the corpus matches the oracle.
- **Requirement**: `requirementDiagram` with the six requirement kinds (`id`,
  `text`, `risk`, `verifymethod`), elements (`type`, `docRef`), quoted and
  unquoted names, the seven relationships in both arrow directions,
  markdown in names and fields, `direction`, `classDef`/`class`/`:::`/`style`,
  titles and accessibility text, in every theme. Every requirement
  diagram the oracle renders matches it.
- **Treemap**: `treemap` / `treemap-beta` with nested sections and leaves
  (nesting by indentation), values with commas, `classDef` and `:::class`,
  titles and accessibility text, the `config.treemap` options (`valueFormat`
  as a d3-format specifier, `padding`, `diagramPadding`, `showValues`,
  `nodeWidth`, `nodeHeight`, `useMaxWidth`), in every theme. Labels are
  sized, cut short and hidden as mermaid's renderer does in the browser.
  Every treemap in the corpus matches the oracle byte for byte.
- **Venn**: `venn-beta` with sets and unions (sizes, `["labels"]`), `text`
  nodes, `style` statements, titles, `themeVariables` (`venn1`–`venn8`,
  `vennTitleTextColor`, `vennSetTextColor` among them), the `config.venn`
  options (`width`, `height`, `padding`, `useMaxWidth`, `useDebugLayout`) and
  `look: handDrawn`, in every theme. Circles are placed by a port of
  venn.js, which mermaid uses; every venn diagram the oracle renders matches
  it.
- **Ishikawa** (fishbone): `ishikawa` and `ishikawa-beta` with an effect and
  its causes, nested to any depth by indentation, `<br>` breaks, `#…;` entity
  escapes and comments, the `config.ishikawa` options (`diagramPadding`,
  `useMaxWidth`), the `fontSize` setting, `themeVariables` and
  `look: handDrawn`, in every theme. Every Ishikawa diagram the oracle
  renders matches it, except where the effect's bold label is in DejaVu Serif
  or needs a fallback font.
- **Tree view**: `treeView-beta` with quoted names nested by their
  indentation, comments, `#…;` entity escapes, accessibility text, the
  `config.treeView` options (`rowIndent`, `paddingX`, `paddingY`,
  `lineThickness`, `useMaxWidth`) and the `themeVariables.treeView` ones
  (`labelFontSize`, `labelColor`, `lineColor`), in every theme. Every
  tree view the oracle renders matches it.
- **Wardley map**: `wardley-beta` with anchors, components (label offsets,
  sourcing strategies, inertia), links with flows and labels, pipelines,
  `evolve` trends, custom evolution stages, notes, annotations with their box,
  accelerators and deaccelerators, `size`, titles and accessibility text, in
  every theme with the `themeVariables.wardley` colours. Every Wardley
  map the oracle renders matches it. As in mermaid, the map has no stylesheet
  (its text is in the viewer's default font) and a diagram's own
  `config.wardley-beta` is ignored.
- **Event modeling**: `eventmodeling` with time and reset frames (`tf`, `rf`
  and their long forms), all entity types, inline data and `data` blocks,
  explicit (`->>`) and inferred relations, namespaces, and the `padding` and
  `useMaxWidth` options, in every theme with the `em…` `themeVariables`.
  Every event model in the corpus that the oracle renders matches it, but for
  one with a long label in a serif font, whose bold face we do not have. As in
  mermaid, `entity`, `note` and `gwt` statements are read but not drawn, and
  each frame with a namespace gets a swimlane of its own.
- **Mindmap**: `mindmap` with nesting by indentation, all seven node shapes
  (default, `[square]`, `(rounded)`, `((circle))`, `)cloud(`, `))bang((` and
  `{{hexagon}}`), quoted and markdown labels wrapped at `maxNodeWidth`,
  `::icon()` and `:::class` decorations, the `config.mindmap` options
  (`padding`, `maxNodeWidth`, `useMaxWidth`), in every theme. Nodes are
  placed by a port of cytoscape's cose-bilkent layout, which mermaid uses;
  every mindmap the oracle renders matches it.
- **Architecture**: `architecture-beta` with groups (nested with `in`),
  services, junctions, edges between sides (`L`, `R`, `T`, `B`) with
  arrowheads, labels and `{group}` endpoints, the built-in icons (`cloud`,
  `database`, `disk`, `internet`, `server`), icon text and unknown icons,
  markdown titles, accessibility titles and descriptions, the
  `config.architecture` options (`padding`, `iconSize`, `fontSize`), in every
  theme. Nodes are placed by a port of cytoscape's fCoSE layout,
  which mermaid uses, constraints included; every architecture diagram in
  the corpus matches the oracle.
- **Timeline**: `timeline` (left to right) and `timeline TD` (top to
  bottom) with titles, sections (repeated names included), time periods and
  their events (on one line or continued on the next), `#` and `%%`
  comments, `<br>` breaks, `#…;` entity escapes, the `config.timeline`
  options (`leftMargin`, `padding`, `disableMulticolor`, `useMaxWidth`), the
  `fontSize` setting and `themeVariables.fontSize`/`fontFamily`, and the neo
  look's title placement, in every theme. Labels wrap as mermaid's d3
  renderer wraps them in the browser; every timeline in the corpus matches
  the oracle.
- **Quadrant chart**: titles, axis labels (with or without `-->`), the four
  quadrant texts, points with `:::class` and inline styles (`radius`,
  `color`, `stroke-color`, `stroke-width`), `classDef`, quoted and markdown
  strings, comments, accessibility titles and descriptions, the
  `config.quadrantChart` options and the `themeVariables.quadrant*`
  colours, in every theme; all but one corpus case match the oracle
  byte for byte.
- **Radar chart**: axes and curves with labels, value lists and
  `axis value` entries, several of either on one line, the `showLegend`,
  `ticks`, `min`, `max` and `graticule` (circle or polygon) options, titles,
  comments, accessibility titles and descriptions, the `config.radar`
  options and the `themeVariables` colours (`cScale*`, `radar.*`), in every
  theme. Every radar chart in the corpus matches the oracle byte for
  byte.
- **Pie chart**: sections (a label keeps its first value; negative values
  are rejected), `showData`, slices under 1% left out of the pie but kept in
  the legend, titles (statement or frontmatter), comments, accessibility
  titles and descriptions, the `config.pie` options (`textPosition`,
  `useMaxWidth`) and the `themeVariables` the pie reads (`pie1`…`pie12`,
  `pieOuterStrokeWidth` and the other `pie*` styles, `cScale*` in the dark
  and neutral themes), in every theme. Every pie chart in the corpus
  matches the oracle byte for byte.
- **Kanban**: sections and their items by indentation, ids with or without
  `[labels]`, markdown labels that wrap to the card, `::icon()`, the
  `@{ … }` metadata (`ticket`, `assigned`, `priority` with its coloured
  bar, `label`, `icon`; on one line or several, sequences joined with
  commas), ticket links through
  `kanban.ticketBaseUrl`, `kanban.sectionWidth`, comments, and the
  `mindmap` padding and `useMaxWidth` the kanban renderer reads, in every
  theme. Every kanban case in the corpus matches the oracle.
- **Sankey**: `sankey` and `sankey-beta` with CSV records (quoted fields
  with commas, line breaks and `""` escapes; blank lines and comments),
  laid out by a port of d3-sankey, and the `config.sankey` options
  (`width`, `height`, `nodeAlignment`, `nodeWidth`, `nodePadding`,
  `showValues` with `prefix` and `suffix`, `linkColor` as a gradient, the
  source's or target's colour or any colour, `nodeColors`, `labelStyle:
  outlined`, `useMaxWidth`), in every theme. Every sankey diagram in
  the corpus matches the oracle byte for byte.
- **User journey**: `journey` with titles (statement or frontmatter),
  sections, tasks scored with `Number()` (smiling, neutral or sad faces)
  and their people, accessibility text, comments and `<br>` line breaks;
  the actor legend with its wrapping at `maxLabelWidth`, and the
  `config.journey` options (`leftMargin`, `width`, `height`, `taskMargin`,
  `diagramMarginX`/`Y`, `boxTextMargin`, `textPlacement` as `fo`, `tspan`
  or `old`, `taskFontSize`, `taskFontFamily`, the title's colour, size and
  font, `useMaxWidth`), in every theme. Every journey in the corpus
  matches the oracle byte for byte.
- **C4**: `C4Context`, `C4Container`, `C4Component`, `C4Dynamic` and
  `C4Deployment` with every element kind (people, systems, containers and
  components, external or not, as boxes, databases or queues), boundaries
  (`Boundary`, `Enterprise_Boundary`, `System_Boundary`,
  `Container_Boundary`) and deployment nodes (`Deployment_Node`, `Node`,
  `Node_L`, `Node_R`), nested at any depth, relationships (`Rel`, `BiRel`,
  `Rel_U`/`D`/`L`/`R` and their long spellings, `Rel_Back`, `RelIndex`,
  numbered in dynamic diagrams), `$key="value"` attributes,
  `UpdateElementStyle`, `UpdateRelStyle` and `UpdateLayoutConfig`, titles,
  accessibility text, `<br>` breaks, wrapping (`wrap: true`) and the
  `config.c4` options (margins, padding, sizes, the fonts and colours of
  each kind, `textPlacement` as `tspan`, `fo` or `old`, `useMaxWidth`), in
  every theme. Text is measured in Open Sans, which the oracle's image
  installs. Every C4 diagram in the corpus matches the oracle; 27 of the 32
  match byte for byte, and the rest differ by a pixel in a label's width.
- **Packet**: `packet` and `packet-beta` with `start-end`, `start` and
  `+bits` blocks (split where they cross a row's end, and rejected as
  mermaid rejects them when they skip a bit, run backwards or have no
  bits), titles, accessibility text and the `config.packet` options
  (`rowHeight`, `bitWidth`, `bitsPerRow`, `showBits`, the paddings,
  `useMaxWidth`), in every theme with the `packet` theme variables
  mermaid keeps. Every packet diagram in the corpus matches the oracle byte
  for byte.
- **ZenUML**: `zenuml` diagrams, through a port of ZenUML's ANTLR grammar
  and of its SVG renderer (the one mermaid-zenuml draws with): titles,
  participants with types, stereotypes, labels, colours and emoji, groups,
  the starter (`@Starter`), sync, async, creation and self messages, nested
  blocks, assignments, returns (`return`, `@return`, `@reply`), every
  fragment (`if`/`else if`/`else`, `while`/`for`/`forEach`/`loop`, `opt`,
  `par`, `critical`, `section`, `ref`, `try`/`catch`/`finally`), dividers,
  and comments with their colour and style markers and markdown, laid out
  as ZenUML lays them out, with text measured as Chromium measures it in
  DejaVu Serif. Every hand-written and harvested zenuml case matches the
  oracle byte for byte except one whose emoji text Chromium measures from
  its emoji font.

A growing share of corpus diagrams already match the oracle's SVG structurally
diff-for-diff; run the compliance suite for current numbers.

Not production-ready.

## License

MIT — see [`LICENSE`](LICENSE) — except for the port of the Eclipse Layout Kernel,
the [`carcimaid-elk`](crates/carcimaid-elk) crate, which is under ELK's licenses:
the [EPL-2.0](crates/carcimaid-elk/LICENSE-EPL-2.0.md) or the
[GPL-3.0 or later](crates/carcimaid-elk/LICENSE-GPL-3.0.txt). carcimaid includes
it through its default `elk` feature; build with `default-features = false` to
leave it out (`layout: elk` then uses the default layout). Bundled third-party material (mermaid-derived
corpus and SVG fragments, the rough.js port, the DejaVu Sans font) is
inventoried with full license texts in [`ATTRIBUTION.md`](ATTRIBUTION.md).
