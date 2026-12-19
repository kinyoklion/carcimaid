# Changelog

## [0.1.7](https://github.com/kinyoklion/carcimaid/compare/carcimaid-v0.1.6...carcimaid-v0.1.7) (2026-12-19)

### Features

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
