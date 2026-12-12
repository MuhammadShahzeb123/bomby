//! Bake the symbols into a8 alpha masks so the toolbar can draw without a
//! desktop SVG loader and can use the live GTK foreground color on every frame.
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg,
};
use std::{env, fmt::Write, fs, path::PathBuf};

fn render(svg: &str, side: u32) -> Pixmap {
    let tree =
        usvg::Tree::from_str(svg, &usvg::Options::default(), &usvg::Resolvers::default()).unwrap();
    let mut image = Pixmap::new(side, side).unwrap();
    let scale = side as f32 / tree.size().width();
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut image.as_mut(),
    );
    assert!(
        image.pixels().iter().any(|p| p.alpha() > 0),
        "Empty SVG {svg}"
    );
    image
}

fn main() {
    println!("cargo:rerun-if-changed=assets/icons.tsv");
    println!("cargo:rerun-if-changed=assets/bomby.svg");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut index = String::from("fn mask_data(name:&str) -> &'static [u8] {match name {\n");
    for line in include_str!("assets/icons.tsv").lines() {
        let (name, path) = line.split_once('\t').unwrap();
        assert!(name.bytes().all(|c| c.is_ascii_lowercase()));
        let fill = if name == "saved" { "black" } else { "none" };
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="72" height="72" viewBox="0 0 24 24" fill="{fill}" stroke="black" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><path d="{path}"/></svg>"#
        );
        let mask: Vec<_> = render(&svg, 72)
            .pixels()
            .iter()
            .map(|p| p.alpha())
            .collect();
        fs::write(out.join(format!("{name}.a8")), mask).unwrap();
        writeln!(
            index,
            r#""{name}" => include_bytes!(concat!(env!("OUT_DIR"), "/{name}.a8")),"#
        )
        .unwrap();
    }
    index.push_str(r#"_ => include_bytes!(concat!(env!("OUT_DIR"), "/minus.a8")), }}"#);
    fs::write(out.join("symbols.rs"), index).unwrap();

    let mut logo = Vec::new();
    for p in render(include_str!("assets/bomby.svg"), 128).pixels() {
        let p = p.demultiply();
        logo.extend([p.red(), p.green(), p.blue(), p.alpha()]);
    }
    fs::write(out.join("logo.rgba"), logo).unwrap();
}
