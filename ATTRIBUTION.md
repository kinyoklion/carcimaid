# Attribution

carcimaid is developed for behavioural compliance with [mermaid][mermaid] and
derives from several open-source projects. This file records every external
work we reference, reuse, or compare against, and the license under which we do
so. carcimaid itself is MIT-licensed (see `LICENSE`), except for its port of ELK,
the `carcimaid-elk` crate (`crates/carcimaid-elk/`), which is under ELK's
licenses: the EPL-2.0, or the GPL-3.0 or later. carcimaid includes it through
its default `elk` feature; built without it, carcimaid is MIT throughout.

## Reference & comparison

### mermaid — MIT
- Repository: <https://github.com/mermaid-js/mermaid>
- License: MIT — `Copyright (c) 2014 - 2022 Knut Sveidqvist` (full text below).
- How we use it:
  - **Oracle**: the official mermaid CLI (`@mermaid-js/mermaid-cli`, run via the
    `minlag/mermaid-cli` Docker image) renders the reference SVG that our
    compliance harness diffs against.
  - **Grammar reference**: our parsers follow the syntax defined in mermaid's
    grammars and feature tests — flowchart
    (`packages/mermaid/src/diagrams/flowchart/parser/flow.jison` and its
    `*.spec.js` tests) and sequence
    (`packages/mermaid/src/diagrams/sequence/parser/sequenceDiagram.jison`),
    git graphs (`packages/parser/src/language/gitGraph/gitGraph.langium`,
    with the statement semantics of `gitGraphAst.ts`), and entity relationship
    diagrams (`packages/mermaid/src/diagrams/er/parser/erDiagram.jison`, with
    the bookkeeping of `erDb.ts`), xycharts
    (`packages/mermaid/src/diagrams/xychart/parser/xychart.jison`, with the
    bookkeeping of `xychartDb.ts`), gantt charts
    (`packages/mermaid/src/diagrams/gantt/parser/gantt.jison`, with the
    bookkeeping of `ganttDb.js`), block diagrams
    (`packages/mermaid/src/diagrams/block/parser/block.jison`, with the
    bookkeeping of `blockDB.ts`), requirement diagrams
    (`packages/mermaid/src/diagrams/requirement/parser/requirementDiagram.jison`,
    with the bookkeeping of `requirementDb.ts`), treemaps
    (`packages/parser/src/language/treemap/treemap.langium` and its value
    converter, with the bookkeeping of the treemap's `parser.ts`, `utils.ts`
    and `db.ts`), mindmaps
    (`packages/mermaid/src/diagrams/mindmap/parser/mindmap.jison`, with the
    bookkeeping of `mindmapDb.ts`), timelines
    (`packages/mermaid/src/diagrams/timeline/parser/timeline.jison`, with the
    bookkeeping of `timelineDb.js`), quadrant charts
    (`packages/mermaid/src/diagrams/quadrant-chart/parser/quadrant.jison`,
    with the bookkeeping of `quadrantDb.ts`), radar charts
    (`packages/parser/src/language/radar/radar.langium` and its value
    converter, with the bookkeeping of the radar's `db.ts`), pie charts
    (`packages/parser/src/language/pie/pie.langium`, with the bookkeeping of
    `pieDb.ts`), kanban boards
    (`packages/mermaid/src/diagrams/kanban/parser/kanban.jison`, with the
    bookkeeping of `kanbanDb.ts`), sankey diagrams
    (`packages/mermaid/src/diagrams/sankey/parser/sankey.jison`, with the
    text preparation of `sankeyUtils.ts` and the bookkeeping of
    `sankeyDB.ts`), user journeys
    (`packages/mermaid/src/diagrams/user-journey/parser/journey.jison`, with
    the bookkeeping of `journeyDb.js`), C4 diagrams
    (`packages/mermaid/src/diagrams/c4/parser/c4Diagram.jison`, with the
    bookkeeping of `c4Db.js`), packet diagrams
    (`packages/parser/src/language/packet/packet.langium`, with the
    checking and row splitting of the packet's `parser.ts`), venn diagrams
    (`packages/mermaid/src/diagrams/venn/parser/venn.jison`, with the
    bookkeeping of `vennDB.ts`), Ishikawa diagrams
    (`packages/mermaid/src/diagrams/ishikawa/parser/ishikawa.jison`, with the
    bookkeeping of `ishikawaDb.ts`), tree views
    (`packages/parser/src/language/treeView/treeView.langium` and its value
    converter, with the bookkeeping of the tree view's `db.ts`), Wardley maps
    (`packages/parser/src/language/wardley/wardley.langium` and its value
    converter, with the bookkeeping of `wardleyParser.ts` and
    `wardleyBuilder.ts`), event models
    (`packages/parser/src/language/eventmodeling/event-modeling.langium`), and
    architecture diagrams
    (`packages/parser/src/language/architecture/*.langium` and its value
    converter, with the bookkeeping of `architectureDb.ts`).
  - **SVG structure reference / ported layout**: our renderer targets the DOM
    structure produced by mermaid's renderers (flowchart:
    `flowRenderer-v3-unified.ts`, `rendering-elements/nodes.ts`, `edges.js`,
    `markers.js`; sequence: `sequenceRenderer.ts`, `svgDraw.js`). The sequence
    layout (`crates/carcimaid/src/layout/sequence.rs`) is a Rust port of the
    geometry in mermaid's `sequenceRenderer`, and the git-graph layout
    (`crates/carcimaid/src/layout/git.rs`) a port of `gitGraphRenderer.ts`.
    The xychart layout (`crates/carcimaid/src/layout/xychart.rs`) is a port
    of mermaid's xychart `chartBuilder` and the data labels of
    `xychartRenderer.ts`, and the gantt layout
    (`crates/carcimaid/src/layout/gantt.rs`) a port of `ganttRenderer.js`
    with the date resolution of `ganttDb.js` (`getTasks`). The block layout
    (`crates/carcimaid/src/layout/block.rs`) is a port of the block
    diagram's `layout.ts` and `renderHelpers.ts`, with mermaid's
    `dagre-wrapper` shapes (`nodes.js`, `blockArrowHelper.ts`), their
    `intersect` functions and `edges.js`' `insertEdge`.
    The ER entity boxes (`crates/carcimaid/src/layout/er.rs`) follow the
    arithmetic of mermaid's `erBox` shape and its markdown text handling
    (`handle-markdown-text.ts`, `createText.ts`), and the requirement boxes
    (`crates/carcimaid/src/layout/requirement.rs`) those of its
    `requirementBox` shape. The treemap layout
    (`crates/carcimaid/src/layout/treemap.rs`) is a port of the treemap's
    `renderer.ts`, its label fitting included. The mindmap layout
    (`crates/carcimaid/src/layout/mindmap.rs`) follows `mindmapRenderer.ts`,
    `mindmapDb.ts`' layout data and the mindmap shapes of the unified
    renderer (`rendering-elements/shapes/*`, including the cloud and bang
    paths). The architecture layout
    (`crates/carcimaid/src/layout/architecture.rs`) is a port of
    `architectureRenderer.ts` (the spatial maps of `architectureDb.ts`, the
    alignment and relative-placement constraints, and the two layout runs)
    and of `svgDraw.ts`. The timeline layout
    (`crates/carcimaid/src/layout/timeline.rs`) is a port of
    `timelineRenderer.ts`, `timelineRendererVertical.ts` and the timeline's
    `svgDraw.js` (`drawNode` and its text wrapping). The quadrant chart
    layout (`crates/carcimaid/src/layout/quadrant.rs`) is a port of
    `quadrantBuilder.ts`, and its renderer follows `quadrantRenderer.ts`.
    The radar chart layout and renderer
    (`crates/carcimaid/src/layout/radar.rs`, `crates/carcimaid/src/render/radar.rs`)
    are a port of the radar's `renderer.ts` and `styles.ts`. The pie chart
    layout and renderer (`crates/carcimaid/src/layout/pie.rs`,
    `crates/carcimaid/src/render/pie.rs`) are a port of `pieRenderer.ts` and
    `pieStyles.ts`, with the parts of d3 they use (`d3-shape`'s `pie` and
    `arc`, `d3-path`'s rounding). The kanban layout and renderer
    (`crates/carcimaid/src/layout/kanban.rs`,
    `crates/carcimaid/src/render/kanban.rs`) are a port of
    `kanbanRenderer.ts` with the `kanbanSection` cluster and the
    `kanbanItem` shape it draws. The sankey layout and renderer
    (`crates/carcimaid/src/layout/sankey.rs`,
    `crates/carcimaid/src/render/sankey.rs`) are a port of
    `sankeyRenderer.ts` and the sankey's `styles.js`. The user journey
    layout and renderer (`crates/carcimaid/src/layout/journey.rs`,
    `crates/carcimaid/src/render/journey.rs`) are a port of
    `journeyRenderer.ts` and its `svgDraw.js`. The C4 layout and renderer
    (`crates/carcimaid/src/layout/c4.rs`, `crates/carcimaid/src/render/c4.rs`)
    are a port of `c4Renderer.js` and its `svgDraw.js`, with the text
    measuring and wrapping of `utils.ts` (`calculateTextDimensions`,
    `wrapLabel`, `breakString`). The packet layout and renderer
    (`crates/carcimaid/src/layout/packet.rs`,
    `crates/carcimaid/src/render/packet.rs`) are a port of the packet's
    `renderer.ts` and `styles.ts`. The venn layout and renderer
    (`crates/carcimaid/src/layout/venn.rs`,
    `crates/carcimaid/src/render/venn.rs`) are a port of `vennRenderer.ts`.
    The Ishikawa layout and renderer (`crates/carcimaid/src/layout/ishikawa.rs`,
    `crates/carcimaid/src/render/ishikawa.rs`) are a port of
    `ishikawaRenderer.ts`. The tree view layout and renderer
    (`crates/carcimaid/src/layout/treeview.rs`,
    `crates/carcimaid/src/render/treeview.rs`) are a port of the tree view's
    `renderer.ts` and `styles.ts`. The Wardley map layout and renderer
    (`crates/carcimaid/src/layout/wardley.rs`,
    `crates/carcimaid/src/render/wardley.rs`) are a port of
    `wardleyRenderer.ts`. The event modeling layout and renderer
    (`crates/carcimaid/src/layout/eventmodeling.rs`,
    `crates/carcimaid/src/render/eventmodeling.rs`) are a port of
    `eventmodeling/db.ts` and its `renderer.ts`.
    The theme variables of flowcharts, sequence diagrams, gantt charts,
    venn diagrams, Wardley maps and event models (`crates/carcimaid/src/theme.rs`) are a
    port of mermaid's theme classes (`themes/theme-{base,dark,default,forest,neutral}.js`,
    `theme-helpers.js`), tested against the values they compute
    (`crates/carcimaid/resources/theme/expected-variables.tsv`).
  - **Verbatim fragments**: the 12 flowchart arrowhead `<marker>` definitions
    (`crates/carcimaid/src/render/markers.rs`) and the sequence actor-icon
    `<symbol>`/marker `<defs>` (`crates/carcimaid/src/render/seq_defs.rs`) are
    reproduced verbatim from mermaid's output so the structural comparison
    matches element-for-element, as are the ER cardinality markers
    (`crates/carcimaid/src/render/er.rs`). The git-graph and ER stylesheets
    (`crates/carcimaid/resources/git/*.css`, `crates/carcimaid/resources/er/*.css`)
    are mermaid's generated CSS for each theme, captured from the oracle, as
    are the flowchart and sequence ones and gantt's `style.css` (with the theme's
    values replaced by placeholders), the xychart (which quadrant, radar and pie charts and packet diagrams share), gantt, block,
    requirement, treemap, mindmap, kanban, architecture, venn, Ishikawa, tree view and timeline ones (with the mindmap's drop-shadow and gradient definitions
    and its unified-renderer markers). The architecture icons
    (`crates/carcimaid/resources/architecture/icons/*.svg`) are mermaid's
    built-in `architectureIcons.ts` bodies and its `unknownIcon`. The block diagram's
    arrowhead markers (`crates/carcimaid/src/render/block.rs`) and the
    requirement markers (`crates/carcimaid/src/render/requirement.rs`) are
    reproduced verbatim, as are the C4 diagram's person images, icon symbols
    (`crates/carcimaid/resources/c4/database-icon.txt`) and markers
    (`crates/carcimaid/src/render/c4.rs`) and its stylesheets
    (`crates/carcimaid/resources/c4/*.css`, captured from the oracle).
  - **Corpus**: diagram source text harvested from mermaid's `cypress/` specs
    and `demos/` is vendored under `corpus/` with attribution — see
    `corpus/ATTRIBUTION.md`.

Because verbatim mermaid-derived material is redistributed in this repository
(corpus text, marker/symbol defs), mermaid's full MIT notice is reproduced
here:

```text
MIT License

Copyright (c) 2014 - 2022 Knut Sveidqvist

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### ZenUML core and mermaid-zenuml — MIT — **ported (derivative work)**
- Repositories: <https://github.com/ZenUml/core> — `Copyright (c) 2022 Peng
  Xiao`, MIT — and mermaid's `@mermaid-js/mermaid-zenuml` (MIT, see
  mermaid above).
- mermaid draws `zenuml` diagrams by handing them to `@zenuml/core` 3.48.3's
  native SVG renderer. carcimaid's ZenUML support is a port of it:
  `crates/carcimaid/src/parser/zenuml.rs` reimplements its ANTLR lexer and
  grammar (`sequenceLexer.g4`, `sequenceParser.g4`), and
  `crates/carcimaid/src/parser/zenuml_chars.rs` holds the lexer's identifier
  character tables; `crates/carcimaid/src/layout/zenuml/tree.rs` ports the
  methods ZenUML adds to the parse tree and its listeners (`Owner`, `From`,
  `Origin`, `SignatureText`, `ToCollector`, `MessageCollector`,
  `FrameBuilder`); `crates/carcimaid/src/layout/zenuml.rs` ports its
  positioning (`Coordinates`, the `find_optimal` solver,
  `VerticalCoordinates` and its statement view models, `FrameBorder`) and
  geometry builders (`src/svg/build*.ts`, `walkStatements.ts`,
  `computeReturnDebt.ts`); `crates/carcimaid/src/layout/zenuml/style.rs`
  ports its comment styling and emoji resolution, with its built-in emoji
  table and colour names in `tables.rs`; and
  `crates/carcimaid/src/render/zenuml.rs` (with the subset of `marked` its
  comments use in `render/zenuml/markdown.rs`) ports its SVG components and
  `composeSvg`, and mermaid-zenuml's `draw`.
- Verbatim: the theme stylesheet and fragment icons
  (`crates/carcimaid/resources/zenuml/theme.css`, `fragment-*.svg`) are
  copied from ZenUML's source, and the participant icons
  (`crates/carcimaid/resources/zenuml/{actor,database,ec2,lambda,azurefunction,sqs,sns,iam,boundary,control,entity}.svg`)
  were captured from the oracle's renders of ZenUML's bundled assets. Of
  those, the EC2, Lambda, SQS, SNS and IAM icons come from the AWS
  Architecture Icons and the Azure Function icon from Microsoft's Azure
  Public Service Icons, which ZenUML ships; they remain subject to their
  owners' terms for such icons.

### khroma — MIT — **ported (derivative work)**
- Repository: <https://github.com/fabiospampinato/khroma>
- License: MIT — `Copyright (c) 2019-present Fabio Spampinato, Andrew Maney`
- The colour library mermaid derives its theme colours with.
  `crates/carcimaid/src/color.rs` is a port of the operations the themes use
  (`adjust`, `lighten`, `darken`, `invert`, `rgba`), its colour parsing and
  output formats, and its keyword table.

### dagre (dagrejs) — MIT
- Repository: <https://github.com/dagrejs/dagre>
- License: MIT
- The layered graph-layout algorithm mermaid uses for flowcharts. Our layout
  engine reimplements / ports this algorithm (rank → order → coordinate
  assignment).

### dagre (kookyleo/dagre-rs) — Apache-2.0 — **dependency**
- Crate: `dagre` <https://github.com/kookyleo/dagre-rs>
- A faithful Rust port of dagre.js. carcimaid's flowchart layout
  (`crates/carcimaid/src/layout.rs`) drives this crate with mermaid's
  parameters; it reproduces mermaid's node coordinates, edge waypoints, and
  diagram dimensions. Apache-2.0 is compatible with this project's MIT license;
  note that redistributing compiled binaries that link this crate requires
  shipping a copy of the Apache-2.0 license alongside them.
- Alternatives evaluated: `rust-sugiyama` (MIT) as a fallback core;
  `layout-rs` (MIT) for SVG-emission patterns.

### Eclipse Layout Kernel (ELK) — EPL-2.0 OR GPL-3.0-or-later — **ported (derivative work)**
- Repository: <https://github.com/eclipse/elk> — © Kiel University and others,
  Eclipse Public License 2.0, with the GPL-3.0 (or later) as a Secondary
  License (`SPDX-License-Identifier: EPL-2.0 OR GPL-3.0-or-later` in ELK's
  sources).
- The `carcimaid-elk` crate (`crates/carcimaid-elk/`) is a Rust port of the parts of ELK
  0.9.1's *layered* algorithm (`org.eclipse.elk.alg.layered` and
  `org.eclipse.elk.alg.common`) that mermaid uses through `elkjs`, checked
  against `elkjs` 0.9.3 (EPL-2.0). Its output depends on ELK's order of visiting
  things, so it follows ELK's structure closely.
- **This crate is not MIT-licensed.** As a derivative work of ELK its files
  are available under ELK's licenses, the EPL-2.0 or, as ELK's Secondary
  License, the GPL-3.0 or later, as their headers say; the license texts are
  `crates/carcimaid-elk/LICENSE-EPL-2.0.md` and
  `crates/carcimaid-elk/LICENSE-GPL-3.0.txt`. Their source is available in this
  repository, <https://github.com/kinyoklion/carcimaid>. The rest of carcimaid
  stays under the MIT license.
- carcimaid depends on the crate through its `elk` feature, on by default.
  Building with `default-features = false` leaves it out: `layout: elk` then
  uses the default layout, and nothing under ELK's licenses is built in.
- `crates/carcimaid-elk/src/random.rs` (MIT) reproduces the `java.util.Random` generator, a published
  JDK algorithm, and the order in which GWT's `Collections.sort`
  (<https://github.com/gwtproject/gwt>, Apache-2.0) compares elements.
- Mermaid's `@mermaid-js/layout-elk` (MIT, see the mermaid entry above) is the
  reference for the post-processing applied around ELK: ELK option values,
  edge cutting at node shapes, label placement, and the rendered SVG DOM.

### rough.js — MIT — **ported (derivative work)**
- Repository: <https://github.com/rough-stuff/rough> — © 2019 Preet Shihn, MIT.
- `crates/roughr` is a partial Rust port of rough.js 4.6.6 (the subset mermaid
  uses for its hand-drawn `look`), including the bundled `path-data-parser`,
  `hachure-fill`, `points-on-path` and `points-on-curve` packages by the same
  author (also MIT). A verbatim copy of the
  rough.js license is vendored at `crates/roughr/LICENSE-ROUGHJS`; see
  `crates/roughr/README.md` for exactly what was ported and where we
  deliberately deviate (deterministic seeding).
- Note: an unrelated crates.io crate named `roughr` (a different rough.js port)
  already exists; ours is a path dependency and is not published.

### d3 (d3-shape / d3-path / d3-scale / d3-array / d3-time / d3-time-format / d3-axis / d3-hierarchy / d3-format) — ISC
- Repository: <https://github.com/d3/d3-shape>, <https://github.com/d3/d3-path>,
  <https://github.com/d3/d3-scale>, <https://github.com/d3/d3-array>,
  <https://github.com/d3/d3-time>, <https://github.com/d3/d3-time-format>,
  <https://github.com/d3/d3-axis>, <https://github.com/d3/d3-hierarchy>,
  <https://github.com/d3/d3-format>
- License: ISC — `Copyright 2010-2023 Mike Bostock`
- The flowchart edge curve is generated by reimplementing d3's `curveBasis`
  open B-spline (mermaid's default flowchart edge curve) in
  `crates/carcimaid/src/render.rs` (`curve_basis`), and path coordinates are
  formatted the way `d3-path` formats them. The xychart layout
  (`crates/carcimaid/src/layout/xychart.rs`) reimplements `scaleLinear`,
  `scaleBand`, d3-array's `ticks()` and `line()`. The gantt chart
  reimplements d3-time's intervals and `timeTicks`, d3-time-format's
  `timeFormat` (en-US locale) in `crates/carcimaid/src/datetime.rs`, and the
  SVG `axisBottom`/`axisTop` build (`crates/carcimaid/src/render/gantt.rs`).
  The treemap layout (`crates/carcimaid/src/layout/treemap.rs`) ports
  d3-hierarchy's `hierarchy`, `sum`, `sort` and `treemap` with the
  squarified tiling, and `scaleOrdinal`; `crates/carcimaid/src/numfmt.rs`
  ports d3-format's `format` (en-US locale). The pie chart layout
  (`crates/carcimaid/src/layout/pie.rs`) reimplements d3-shape's `pie()`,
  `arc()` and `arc.centroid()`.
  ISC notice:

```text
Copyright 2010-2023 Mike Bostock

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH
REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY
AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT,
INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM
LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR
OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR
PERFORMANCE OF THIS SOFTWARE.
```

### d3-sankey — BSD-3-Clause — **ported**
- Repository: <https://github.com/d3/d3-sankey>
- License: BSD-3-Clause — `Copyright 2015, Mike Bostock`
- The sankey layout (`crates/carcimaid/src/layout/sankey.rs`) is a port of
  d3-sankey 0.12.3's `sankey()` generator (node values, depths and heights,
  the `left`/`right`/`center`/`justify` alignments, the column relaxation
  and collision resolution, link breadths) and of `sankeyLinkHorizontal()`,
  which mermaid's sankey renderer uses. It also reimplements d3's
  `scaleOrdinal` over `schemeTableau10` (see the d3 entry above).
  BSD-3-Clause notice:

```text
Copyright 2015, Mike Bostock
All rights reserved.

Redistribution and use in source and binary forms, with or without modification,
are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this
  list of conditions and the following disclaimer.

* Redistributions in binary form must reproduce the above copyright notice,
  this list of conditions and the following disclaimer in the documentation
  and/or other materials provided with the distribution.

* Neither the name of the author nor the names of contributors may be used to
  endorse or promote products derived from this software without specific prior
  written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
(INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON
ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### venn.js — MIT — **ported**
- Repository: <https://github.com/upsetjs/venn.js>
- License: MIT — `Copyright (c) 2013 Ben Frederickson`, `Copyright (c) 2021
  Samuel Gratzl`
- mermaid draws venn diagrams with `@upsetjs/venn.js` 2.0.0.
  `crates/carcimaid/src/layout/vennjs.rs` is a Rust port of its circle
  layout (`layout.js`, `circleintersection.js`) and of the text placement of
  its `diagram.js`; `crates/carcimaid/src/layout/venn.rs` reproduces the
  paths and labels it draws. The MIT notice is the one given below for
  cytoscape.

### fmin — BSD-3-Clause — **ported**
- Repository: <https://github.com/benfred/fmin>
- License: BSD-3-Clause — `Copyright (c) 2016, Ben Frederickson`
- venn.js bundles fmin 0.0.4's minimizers (`nelderMead`, `conjugateGradient`
  with its `wolfeLineSearch`, `bisect`), which
  `crates/carcimaid/src/layout/vennjs.rs` ports. The conditions and
  disclaimer are those of the BSD-3-Clause notice given above for d3-sankey,
  with `Copyright (c) 2016, Ben Frederickson. All rights reserved.`

### fdlibm — **ported**
- Source: <https://www.netlib.org/fdlibm/>, by way of V8's `ieee754.cc`
- `crates/carcimaid/src/fdlibm.rs` is a port of its `acos`, `atan` and
  `atan2`, which V8 uses for `Math.acos` and `Math.atan2`. Its notice:

```text
Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.

Developed at SunSoft, a Sun Microsystems, Inc. business.
Permission to use, copy, modify, and distribute this
software is freely granted, provided that this notice
is preserved.
```

### cytoscape, cytoscape-cose-bilkent, cytoscape-fcose, cose-base and layout-base — MIT
- Repositories: <https://github.com/cytoscape/cytoscape.js>,
  <https://github.com/cytoscape/cytoscape.js-cose-bilkent>,
  <https://github.com/iVis-at-Bilkent/cytoscape.js-fcose>,
  <https://github.com/iVis-at-Bilkent/cose-base>,
  <https://github.com/iVis-at-Bilkent/layout-base>
- Licenses: MIT — cytoscape `Copyright (c) 2016-2026, The Cytoscape
  Consortium.`; cytoscape-cose-bilkent `Copyright (c) 2016-2018, The
  Cytoscape Consortium.`; cytoscape-fcose `Copyright (c) 2018 - present,
  iVis-at-Bilkent.`; cose-base `Copyright (c) 2019 - present,
  iVis@Bilkent.`; layout-base `Copyright (c) 2019 iVis@Bilkent`.
- mermaid lays mindmaps out with cytoscape's cose-bilkent layout.
  `crates/carcimaid/src/layout/cose.rs` is a Rust port of the part of
  cose-bilkent 4.1.0, cose-base 1.0.3 and layout-base 1.0.2 a tree needs
  (the radial placement of a flat forest, the spring embedder with its FR
  grid, the cooling schedule and the final transform), and
  `crates/carcimaid/src/layout/mindmap.rs` reproduces where cytoscape 3.33
  starts and ends a straight edge between its default round nodes
  (`intersectLineEllipse`, `shortenIntersection`).
- mermaid lays architecture diagrams out with cytoscape's fCoSE layout.
  `crates/carcimaid/src/layout/fcose.rs` is a Rust port of the part of
  cytoscape-fcose 2.2.0, cose-base 2.2.0 and layout-base 2.0.1 an
  architecture diagram needs (the compound graph, the enforcement and
  relaxation of alignment and relative-placement constraints, and the
  incremental spring embedder), and
  `crates/carcimaid/src/layout/architecture.rs` reproduces the bounding
  boxes, edge endpoints and segment points cytoscape 3.33 computes. No
  cytoscape code is bundled. The MIT notice, common to all five:

```text
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### Iconify utils — MIT
- Repository: <https://github.com/iconify/iconify> — `Copyright (c)
  2021-PRESENT Vjacheslav Trushkin`, MIT.
- mermaid draws architecture icons with `@iconify/utils` 3.0.2.
  `crates/carcimaid/src/render/architecture.rs` reimplements its
  `replaceIDs`, and `crates/carcimaid/src/layout/architecture.rs` counts the
  `Math.random` calls it makes. No Iconify code is bundled.

### Day.js — MIT
- Repository: <https://github.com/iamkun/dayjs> — `Copyright (c) 2018-present, iamkun`, MIT.
- mermaid's gantt chart parses and formats dates with Day.js and its
  `customParseFormat`, `advancedFormat` and `isoWeek` plugins.
  `crates/carcimaid/src/datetime.rs` reimplements the behaviour the gantt
  relies on (strict parsing against a format, formatting, `add`, `diff`) so
  that dates resolve as they do in mermaid. No Day.js code is bundled.

### V8 — BSD-3-Clause
- Repository: <https://chromium.googlesource.com/v8/v8> — `Copyright 2006-2011 the V8 project authors`.
- Where Day.js cannot parse a gantt date, mermaid falls back on the browser's
  `new Date(string)`. `crates/carcimaid/src/datetime.rs` (`v8_parse`)
  reimplements the algorithm of V8's date parser (`src/date/dateparser*`: the
  ES5 ISO format, then its legacy rules) so those dates resolve as they do in
  the mermaid CLI's Chromium. No V8 code is bundled.

### DejaVu Sans and DejaVu Serif — Bitstream Vera / public-domain (permissive)
- Upstream: <https://dejavu-fonts.github.io/>
- License: Bitstream Vera Fonts Copyright (permissive); DejaVu changes are
  public domain. Full text vendored at
  `crates/carcimaid/resources/DejaVuSans-LICENSE.txt`.
- Why we ship it: the mermaid CLI's headless Chromium resolves mermaid's default
  font stack (`"trebuchet ms", verdana, arial, sans-serif`) to **DejaVu Sans**.
  carcimaid measures label text with the very same font file
  (`crates/carcimaid/resources/DejaVuSans.ttf`) so node/label sizes match
  mermaid's. See `crates/carcimaid/src/text.rs`.
- `DejaVuSans-Bold.ttf` (same license, same upstream release) measures the
  bold (`font-weight: bolder`) class-diagram titles.
- `DejaVuSerif.ttf` (same license, same upstream release): ZenUML measures
  its text on a canvas in `Helvetica, Verdana, serif`, which the CLI's
  Chromium resolves to DejaVu Serif, so carcimaid measures ZenUML text with
  it.

### Open Sans — SIL Open Font License 1.1
- Upstream: <https://github.com/googlefonts/opensans> (version 3.000, the
  build Alpine packages as `font-opensans`).
- License: SIL Open Font License, Version 1.1; copyright 2020 The Open Sans
  Project Authors. Full text vendored at
  `crates/carcimaid/resources/OpenSans-LICENSE.txt`.
- Why we ship it: C4 diagrams ask for `"Open Sans", sans-serif`, and the
  mermaid CLI's image installs Open Sans, so its Chromium measures and draws
  C4 text in it. carcimaid measures C4 text with the same font files
  (`crates/carcimaid/resources/OpenSans-Regular.ttf` and
  `OpenSans-Bold.ttf`), unmodified. See `crates/carcimaid/src/text.rs`.

### warpdotdev/mermaid-to-svg — MIT
- Repository: <https://github.com/warpdotdev/mermaid-to-svg>
- An existing pure-Rust mermaid→SVG implementation studied as an end-to-end
  architectural reference.

## Tooling dependencies
Rust crate dependencies (clap, roxmltree, …) are listed with their licenses in
the respective `Cargo.toml` files and resolved by Cargo; all are permissively
licensed (MIT/Apache-2.0).

[mermaid]: https://github.com/mermaid-js/mermaid
