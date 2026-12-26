# carcimaid-elk

A Rust port of the parts of the [Eclipse Layout Kernel](https://github.com/eclipse/elk)
(ELK) 0.9.1's *layered* algorithm that mermaid uses through `elkjs`, checked
against `elkjs` 0.9.3. carcimaid uses it for flowcharts with `layout: elk`.

## License

This crate is a derivative work of ELK, © Kiel University and others, and is
under ELK's licenses, not carcimaid's MIT license:

- the [Eclipse Public License 2.0](LICENSE-EPL-2.0.md), or
- as ELK's Secondary License, the [GNU General Public License 3.0](LICENSE-GPL-3.0.txt)
  or (at your option) any later version.

`src/random.rs` (Java's random number generator and GWT's sort order) is
carcimaid's own code, under the [MIT license](LICENSE-MIT).

carcimaid includes this crate through its default `elk` feature. To build
carcimaid without it, turn default features off (`default-features = false`);
`layout: elk` then falls back to carcimaid's default layout.
