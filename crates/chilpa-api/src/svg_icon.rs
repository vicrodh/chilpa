//! Bounded, self-contained vector icons. No scripts, foreign objects or network references.
pub(crate) fn validate(bytes: &[u8]) -> Result<(), String> {
    let invalid = || "Use a self-contained SVG with vector shapes and internal references.".to_string();
    if bytes.len() > 256 * 1024 { return Err("The SVG icon is too large.".into()); }
    let text = std::str::from_utf8(bytes).map_err(|_| invalid())?;
    let document = roxmltree::Document::parse(text).map_err(|_| invalid())?;
    let root = document.root_element();
    if root.tag_name().name() != "svg" || document.descendants().count() > 5000 { return Err(invalid()); }
    for node in document.descendants().filter(|node| node.is_element()) {
        if node.ancestors().count() > 64 || node.tag_name().namespace().is_some_and(|ns| ns != "http://www.w3.org/2000/svg") { return Err(invalid()); }
        if !matches!(node.tag_name().name(), "svg" | "g" | "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" | "defs" | "use" | "symbol" | "clipPath" | "mask" | "linearGradient" | "radialGradient" | "stop" | "title" | "desc") { return Err(invalid()); }
        for attribute in node.attributes() {
            let value = attribute.value().trim();
            let name = attribute.name();
            if !matches!(name, "id" | "version" | "viewBox" | "preserveAspectRatio" | "width" | "height" | "x" | "y" | "x1" | "y1" | "x2" | "y2" | "cx" | "cy" | "r" | "rx" | "ry" | "fx" | "fy" | "d" | "points" | "transform" | "fill" | "fill-rule" | "fill-opacity" | "stroke" | "stroke-width" | "stroke-linecap" | "stroke-linejoin" | "stroke-miterlimit" | "stroke-dasharray" | "stroke-dashoffset" | "stroke-opacity" | "opacity" | "color" | "clip-path" | "clip-rule" | "mask" | "maskUnits" | "maskContentUnits" | "clipPathUnits" | "gradientUnits" | "gradientTransform" | "spreadMethod" | "offset" | "stop-color" | "stop-opacity" | "href" | "class" | "role" | "aria-hidden" | "focusable") { return Err(invalid()); }
            if name == "href" && (!value.starts_with('#') || value.len() < 2) { return Err(invalid()); }
            if matches!(name, "fill" | "stroke" | "clip-path" | "mask") && value.to_ascii_lowercase().contains("url") {
                let reference = value.strip_prefix("url(#").and_then(|value| value.strip_suffix(')')).ok_or_else(invalid)?;
                if reference.is_empty() || !reference.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-.:".contains(&byte)) { return Err(invalid()); }
            }
            if matches!(name, "width" | "height") && value.trim_end_matches("px").parse::<f64>().is_ok_and(|size| !size.is_finite() || size > 4096.0) { return Err(invalid()); }
        }
    }
    Ok(())
}
/// The paint a shape takes, its own or the nearest above it.
fn paint<'a>(node: roxmltree::Node<'a, 'a>, name: &str) -> Option<&'a str> {
    node.ancestors().find_map(|above| above.attribute(name)).map(str::trim)
}

fn is_shape(node: &roxmltree::Node) -> bool {
    matches!(node.tag_name().name(), "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon")
}

/// Whether a shape is drawn, and does not only cut or define others.
fn is_drawn(node: &roxmltree::Node) -> bool {
    !node.ancestors().any(|above| matches!(above.tag_name().name(), "defs" | "clipPath" | "mask" | "symbol"))
}

/// Only a single neutral paint is safe to adapt without changing brand
/// colors. A shape that names no fill is black, as SVG has it.
pub(crate) fn monochrome(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else { return false };
    let Ok(document) = roxmltree::Document::parse(text) else { return false };
    let mut tone = None;
    let mut adapts = |value: &str| {
        let value = value.trim().to_ascii_lowercase();
        let new = match value.as_str() {
            "none" => return true,
            "black" | "#000" | "#000000" | "currentcolor" => 0,
            "white" | "#fff" | "#ffffff" => 1,
            _ => return false,
        };
        tone.replace(new).is_none_or(|previous| previous == new)
    };
    document.descendants().filter(|node| node.is_element()).all(|node| {
        if matches!(node.tag_name().name(), "linearGradient" | "radialGradient" | "mask") { return false; }
        if node.attribute("color").is_some_and(|value| !adapts(value)) { return false; }
        // A group's paint counts even where its shapes have others, and a
        // definition may be drawn by a `use`, with a paint of its own.
        if !is_drawn(&node) || !is_shape(&node) {
            return ["fill", "stroke"].into_iter().filter_map(|name| node.attribute(name)).all(&mut adapts);
        }
        adapts(paint(node, "fill").unwrap_or("black")) && adapts(paint(node, "stroke").unwrap_or("none"))
    })
}

/// Whether a vector lays a ground over its whole square.
pub(crate) fn grounded(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else { return false };
    let Ok(document) = roxmltree::Document::parse(text) else { return false };
    let root = document.root_element();
    let number = |node: roxmltree::Node, name: &str| node.attribute(name).and_then(|value| value.trim().trim_end_matches("px").parse::<f64>().ok());
    let view: Vec<f64> = root.attribute("viewBox").unwrap_or_default().split([' ', ',']).filter_map(|value| value.parse().ok()).collect();
    let (wide, high) = match view.as_slice() {
        [_, _, wide, high] => (*wide, *high),
        _ => match (number(root, "width"), number(root, "height")) { (Some(wide), Some(high)) => (wide, high), _ => return false },
    };
    document.descendants().filter(|node| node.tag_name().name() == "rect" && is_drawn(node)).any(|node| {
        let covers = |name: &str, whole: f64| node.attribute(name) == Some("100%") || number(node, name).is_some_and(|size| size >= whole * 0.95);
        covers("width", wide) && covers("height", high) && paint(node, "fill") != Some("none")
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_flat_neutral_vectors_adapt_to_the_theme() {
        assert!(monochrome(br##"<svg fill="none"><path stroke="#000000" d="M0 0L4 4"/></svg>"##));
        assert!(monochrome(br##"<svg><path fill="#fff"/></svg>"##));
        for source in [r##"<svg><path fill="#f00"/></svg>"##, r##"<svg fill="#000"><path fill="#fff"/></svg>"##,
            r##"<svg><path d="M0 0h24v24H0z"/><path fill="#fff" d="M4 4h8"/></svg>"##, r##"<svg><defs><linearGradient/></defs></svg>"##] { assert!(!monochrome(source.as_bytes())); }
    }
    #[test]
    fn a_ground_is_a_drawn_rectangle_over_the_whole_square() {
        assert!(grounded(br##"<svg viewBox="0 0 24 24"><rect width="24" height="24" rx="4"/><path fill="#fff"/></svg>"##));
        assert!(grounded(br##"<svg width="24px" height="24px"><rect width="100%" height="100%" fill="#f00"/></svg>"##));
        for source in [r#"<svg viewBox="0 0 24 24"><rect width="24" height="24" fill="none"/></svg>"#, r#"<svg viewBox="0 0 24 24"><rect width="8" height="24"/></svg>"#,
            r#"<svg viewBox="0 0 24 24"><clipPath><rect width="24" height="24"/></clipPath></svg>"#] { assert!(!grounded(source.as_bytes())); }
    }
    #[test]
    fn vector_paths_and_internal_gradients_are_supported_without_external_resources() {
        assert!(validate(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor"><path d="M2 2L22 22"/><defs><linearGradient id="tone"><stop offset="0" stop-color="#fff"/></linearGradient></defs><circle r="2" fill="url(#tone)"/></svg>"##).is_ok());
        for source in [r#"<svg><script/></svg>"#, r#"<svg><image href="https://example.org/a.png"/></svg>"#,
            r#"<svg onload="run()"/>"#, r#"<svg><use href="file:///private"/></svg>"#,
            r#"<svg><path fill="url(https://example.org/a)"/></svg>"#,
            r#"<!DOCTYPE svg [<!ENTITY x SYSTEM "file:///private">]><svg>&x;</svg>"#] {
            assert!(validate(source.as_bytes()).is_err());
        }
    }
}
