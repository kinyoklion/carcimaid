# Changelog

## [0.1.9](https://github.com/kinyoklion/carcimaid/compare/carcimaid-v0.1.8...carcimaid-v0.1.9) (2026-12-29)

### Features

* **theme:** apply theme overrides, the redux and neo themes and the neo look (#105) ([#105](https://github.com/kinyoklion/carcimaid/issues/105)) ([#81](https://github.com/kinyoklion/carcimaid/issues/81))
* **eventmodeling:** render event modeling diagrams (#104) ([#104](https://github.com/kinyoklion/carcimaid/issues/104)) ([#80](https://github.com/kinyoklion/carcimaid/issues/80))
* **wardley:** render Wardley maps (#103) ([#103](https://github.com/kinyoklion/carcimaid/issues/103)) ([#79](https://github.com/kinyoklion/carcimaid/issues/79))
* **treeview:** render tree view diagrams (#102) ([#102](https://github.com/kinyoklion/carcimaid/issues/102)) ([#78](https://github.com/kinyoklion/carcimaid/issues/78))
* **ishikawa:** render ishikawa diagrams (#101) ([#101](https://github.com/kinyoklion/carcimaid/issues/101)) ([#77](https://github.com/kinyoklion/carcimaid/issues/77))
* **venn:** render venn diagrams (#100) ([#100](https://github.com/kinyoklion/carcimaid/issues/100)) ([#76](https://github.com/kinyoklion/carcimaid/issues/76))
* **sequence:** draw participant menus and accessibility text like mermaid (#99) ([#99](https://github.com/kinyoklion/carcimaid/issues/99))
* **sequence:** size blocks, rects and boxes like mermaid (#97) ([#97](https://github.com/kinyoklion/carcimaid/issues/97)) ([#73](https://github.com/kinyoklion/carcimaid/issues/73))
* **sequence:** wrap text and space participants like mermaid (#96) ([#96](https://github.com/kinyoklion/carcimaid/issues/96))
* **sequence:** draw `@{ type }` participant shapes like mermaid (#95) ([#95](https://github.com/kinyoklion/carcimaid/issues/95))
* **sequence:** draw central connections (`()`) like mermaid (#94) ([#94](https://github.com/kinyoklion/carcimaid/issues/94))
* **flowchart:** lay out ELK diagrams exactly like mermaid (#93) ([#93](https://github.com/kinyoklion/carcimaid/issues/93)) ([#69](https://github.com/kinyoklion/carcimaid/issues/69))
* **theme:** honour themeVariables in flowchart, sequence and gantt (#90) ([#90](https://github.com/kinyoklion/carcimaid/issues/90))
* **flowchart:** size nodes for styled text and colour markers like mermaid (#92) ([#92](https://github.com/kinyoklion/carcimaid/issues/92)) ([#68](https://github.com/kinyoklion/carcimaid/issues/68))
* **flowchart:** support invisible links, edge ids, double circles and icon/image nodes (#91) ([#91](https://github.com/kinyoklion/carcimaid/issues/91)) ([#67](https://github.com/kinyoklion/carcimaid/issues/67))
* **flowchart:** draw self-loops and edges to subgraphs like mermaid (#89) ([#89](https://github.com/kinyoklion/carcimaid/issues/89)) ([#66](https://github.com/kinyoklion/carcimaid/issues/66))
* render label markdown, line breaks and HTML tags like mermaid (#87) ([#87](https://github.com/kinyoklion/carcimaid/issues/87))

### Bug Fixes

* **sequence:** number messages like mermaid (#98) ([#98](https://github.com/kinyoklion/carcimaid/issues/98)) ([#74](https://github.com/kinyoklion/carcimaid/issues/74))

## [0.1.8](https://github.com/kinyoklion/carcimaid/compare/carcimaid-v0.1.7...carcimaid-v0.1.8) (2026-12-25)

### Features

* **flowchart:** match mermaid's hand-drawn look (#86) ([#86](https://github.com/kinyoklion/carcimaid/issues/86)) ([#64](https://github.com/kinyoklion/carcimaid/issues/64))
* **flowchart:** wrap `click` nodes in links (#83) ([#83](https://github.com/kinyoklion/carcimaid/issues/83)) ([#63](https://github.com/kinyoklion/carcimaid/issues/63))

### Bug Fixes

* **render:** draw correctly in librsvg (#85) ([#85](https://github.com/kinyoklion/carcimaid/issues/85))
* **flowchart:** reserve the right space for edge labels (#82) ([#82](https://github.com/kinyoklion/carcimaid/issues/82)) ([#62](https://github.com/kinyoklion/carcimaid/issues/62))
* satisfy clippy 1.101 in the ELK layered layout (#60) ([#60](https://github.com/kinyoklion/carcimaid/issues/60))

## [0.1.7](https://github.com/kinyoklion/carcimaid/compare/carcimaid-v0.1.6...carcimaid-v0.1.7) (2026-12-21)

### Features

* **zenuml:** render ZenUML diagrams (#58) ([#58](https://github.com/kinyoklion/carcimaid/issues/58)) ([#41](https://github.com/kinyoklion/carcimaid/issues/41))
* **packet:** render packet diagrams (#57) ([#57](https://github.com/kinyoklion/carcimaid/issues/57)) ([#40](https://github.com/kinyoklion/carcimaid/issues/40))
* **c4:** render C4 diagrams (#56) ([#56](https://github.com/kinyoklion/carcimaid/issues/56)) ([#39](https://github.com/kinyoklion/carcimaid/issues/39))
* **journey:** render user journey diagrams (#55) ([#55](https://github.com/kinyoklion/carcimaid/issues/55)) ([#38](https://github.com/kinyoklion/carcimaid/issues/38))
* **sankey:** render sankey diagrams (#54) ([#54](https://github.com/kinyoklion/carcimaid/issues/54)) ([#37](https://github.com/kinyoklion/carcimaid/issues/37))
* **kanban:** render kanban boards (#53) ([#53](https://github.com/kinyoklion/carcimaid/issues/53)) ([#36](https://github.com/kinyoklion/carcimaid/issues/36))
* **pie:** render pie charts (#52) ([#52](https://github.com/kinyoklion/carcimaid/issues/52)) ([#35](https://github.com/kinyoklion/carcimaid/issues/35))
* **radar:** render radar charts (#51) ([#51](https://github.com/kinyoklion/carcimaid/issues/51)) ([#34](https://github.com/kinyoklion/carcimaid/issues/34))
* **quadrant:** render quadrant charts (#50) ([#50](https://github.com/kinyoklion/carcimaid/issues/50)) ([#33](https://github.com/kinyoklion/carcimaid/issues/33))
* **timeline:** render timeline diagrams (#49) ([#49](https://github.com/kinyoklion/carcimaid/issues/49)) ([#32](https://github.com/kinyoklion/carcimaid/issues/32))
* **architecture:** render architecture diagrams (#48) ([#48](https://github.com/kinyoklion/carcimaid/issues/48)) ([#31](https://github.com/kinyoklion/carcimaid/issues/31))
* **mindmap:** render mindmaps (#47) ([#47](https://github.com/kinyoklion/carcimaid/issues/47)) ([#30](https://github.com/kinyoklion/carcimaid/issues/30)) ([#35](https://github.com/kinyoklion/carcimaid/issues/35)) ([#60](https://github.com/kinyoklion/carcimaid/issues/60))
* **treemap:** render treemap diagrams (#46) ([#46](https://github.com/kinyoklion/carcimaid/issues/46)) ([#29](https://github.com/kinyoklion/carcimaid/issues/29))
* **requirement:** render requirement diagrams (#45) ([#45](https://github.com/kinyoklion/carcimaid/issues/45)) ([#28](https://github.com/kinyoklion/carcimaid/issues/28))
* **block:** render block diagrams (#44) ([#44](https://github.com/kinyoklion/carcimaid/issues/44)) ([#27](https://github.com/kinyoklion/carcimaid/issues/27))
* **gantt:** render gantt charts (#43) ([#43](https://github.com/kinyoklion/carcimaid/issues/43)) ([#23](https://github.com/kinyoklion/carcimaid/issues/23))
* **xychart:** render xycharts (#42) ([#42](https://github.com/kinyoklion/carcimaid/issues/42)) ([#22](https://github.com/kinyoklion/carcimaid/issues/22))
* **er:** render entity relationship diagrams (#26) ([#26](https://github.com/kinyoklion/carcimaid/issues/26)) ([#21](https://github.com/kinyoklion/carcimaid/issues/21))
* **git:** render git graphs (#25) ([#25](https://github.com/kinyoklion/carcimaid/issues/25))
* **state:** render state diagrams (#24) ([#24](https://github.com/kinyoklion/carcimaid/issues/24)) ([#19](https://github.com/kinyoklion/carcimaid/issues/19))
* **class:** render class diagrams (#14) ([#14](https://github.com/kinyoklion/carcimaid/issues/14))
* **flowchart:** add a built-in ELK layered layout engine (#11) ([#11](https://github.com/kinyoklion/carcimaid/issues/11)) ([#10](https://github.com/kinyoklion/carcimaid/issues/10))

### Bug Fixes

* **compliance:** pin the oracle to mermaid 11.15.0 and gate CI on a diff baseline (#18) ([#18](https://github.com/kinyoklion/carcimaid/issues/18)) ([#15](https://github.com/kinyoklion/carcimaid/issues/15))
* **compliance:** render the oracle even when carcimaid cannot (#17) ([#17](https://github.com/kinyoklion/carcimaid/issues/17)) ([#16](https://github.com/kinyoklion/carcimaid/issues/16))

## [0.1.6](https://github.com/kinyoklion/carcimaid/compare/carcimaid-v0.1.5...carcimaid-v0.1.6) (2026-12-07)

### Bug Fixes

* omit dimensionless placeholder rects from flowchart SVG (#8) ([#8](https://github.com/kinyoklion/carcimaid/issues/8)) ([#7](https://github.com/kinyoklion/carcimaid/issues/7))

## [0.1.5](https://github.com/kinyoklion/carcimaid/compare/carcimaid-v0.1.4...carcimaid-v0.1.5) (2026-07-28)

### Features

* match the oracle's text metrics, stadium shape, and edge styles (#5) ([#5](https://github.com/kinyoklion/carcimaid/issues/5))

## [0.1.4](https://github.com/kinyoklion/carcimaid/compare/carcimaid-v0.1.3...carcimaid-v0.1.4) (2026-07-10)

### Features

* **sequence:** honor the theme override in sequence diagrams

## [0.1.3](https://github.com/kinyoklion/carcimaid/compare/carcimaid-v0.1.2...carcimaid-v0.1.3) (2026-07-10)

### Features

* **api:** let callers override the theme via RenderOptions

## [0.1.2](https://github.com/kinyoklion/carcimaid/compare/carcimaid-v0.1.1...carcimaid-v0.1.2) (2026-07-10)

### Features

* **api:** add render_to_svg_with(source, Background) knob
* **sequence:** honor @{ "alias": … } participant metadata

### Bug Fixes

* **compliance:** exit 0 when the harness completes

## 0.1.1 (2026-07-08)

### Bug Fixes

* **sequence:** render empty label lines as zero-width space

## 0.1.0

Initial release baseline. Pure-Rust mermaid-diagram → SVG renderer with
flowchart and sequence-diagram support (developed against a structural +
visual diff of the mermaid CLI). Subsequent versions are cut by Synthase from
Conventional-Commit history.
