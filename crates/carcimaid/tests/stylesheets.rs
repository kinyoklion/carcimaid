//! Every diagram type's stylesheet, in every theme, against mermaid's own.
//!
//! The compliance suite does not compare `<style>`, and this does so without
//! needing the oracle: `stylesheets.txt` has a source for each type, then the
//! hash of the stylesheet mermaid writes for it in each configuration.

/// The configurations, by the name `stylesheets.txt` gives them.
fn config(name: &str, theme: &str) -> String {
    match name {
        "classic" | "neo" => format!(r#"{{"theme": "{theme}", "look": "{name}"}}"#),
        "neo-unnamed" => r#"{"look": "neo"}"#.into(),
        "css" => format!(
            r##"{{"theme": "{theme}", "fontFamily": "Fira-Code, monospace", "themeCSS": ".node rect, .label text {{ fill: #F00 !important; stroke-width: 3px }}\nrect{{opacity:.5}}"}}"##
        ),
        // Overrides that a named theme derives other colours from.
        "over" if theme != "default" => format!(
            r##"{{"theme": "{theme}", "themeVariables": {{"primaryColor": "#224466", "background": "#222222", "darkMode": true, "lineColor": "#ff8800", "fontSize": "20px", "fontFamily": "Courier New, monospace", "radar": {{"axisColor": "red"}}, "packet": {{"labelColor": "#ff00ff", "startByteColor": "red"}}, "xyChart": {{"titleColor": "#ff0000"}}, "cScale1": "#123456", "git1": "#00aa00"}}}}"##
        ),
        // And without naming a theme, which derives nothing.
        "over" => r##"{"themeVariables": {"primaryColor": "#224466", "textColor": "#ff0000", "nodeBorder": "#00ff00", "mainBkg": "#eeeeee", "noteBkgColor": "", "cScale0": "#aabbcc", "radar": {"axisColor": "red"}, "packet": {"labelColor": "#ff00ff"}, "treemap": {"titleColor": "red"}, "xyChart": {"titleColor": "#ff0000"}, "pie1": "#ff0000"}}"##.into(),
        _ => panic!("no configuration {name}"),
    }
}

fn fnv1a(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100_0000_01b3)
    })
}

/// The configurations of one type whose stylesheet differs, and how many there
/// are in all.
fn check(section: &str) -> (Vec<String>, usize) {
    let (kind, section) = section.split_once('\n').unwrap();
    let mut parts = section.split("\n-- ");
    let source = parts.next().unwrap();
    let mut wrong = Vec::new();
    let mut checked = 0;
    for case in parts {
        let [name, theme, want] = case.split_whitespace().collect::<Vec<_>>()[..] else {
            panic!("{case}");
        };
        let source = format!("---\nconfig: {}\n---\n{source}\n", config(name, theme));
        let svg = carcimaid::render_to_svg(&source).unwrap();
        let doc = roxmltree::Document::parse(&svg).unwrap();
        let style = doc.descendants().find(|n| n.has_tag_name("style")).unwrap();
        if format!("{:016x}", fnv1a(style.text().unwrap_or(""))) != want {
            wrong.push(format!("{kind} {name} {theme}"));
        }
        checked += 1;
    }
    (wrong, checked)
}

#[test]
fn stylesheets_match_mermaid() {
    let sections = include_str!("stylesheets.txt").split("\n== ").skip(1);
    let results: Vec<(Vec<String>, usize)> = std::thread::scope(|s| {
        let threads: Vec<_> = sections.map(|t| s.spawn(move || check(t))).collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let checked: usize = results.iter().map(|r| r.1).sum();
    let wrong: Vec<String> = results.into_iter().flat_map(|r| r.0).collect();
    assert!(wrong.is_empty(), "{} of {checked}: {wrong:?}", wrong.len());
    assert!(checked > 600, "{checked}");
}
