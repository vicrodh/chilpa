.pragma library

// I style each anchor separately; Text.linkColor would recolor every artist.
function render(markup, hovered, normal, active) {
    return String(markup || "").replace(/<a\b([^>]*)>/gi, function(tag, attributes) {
        const href = attributes.match(/\bhref\s*=\s*(["'])(.*?)\1/i)
        const color = href && hovered && href[2] === hovered ? active : normal
        const clean = attributes.replace(/\sstyle\s*=\s*(["']).*?\1/gi, "")
        return '<a' + clean + ' style="text-decoration: none; color: ' + color + ';">'
    })
}

// The same links for a StyledText preview. It reads every "&" as an entity
// and drops what follows one it does not know, so a bare "&" becomes "&amp;"
// and a hex entity decimal; it underlines links, and a font tag colors them.
function styled(markup, hovered, normal, active) {
    return String(markup || "").replace(/\s+/g, " ")
        .replace(/&#x([0-9a-f]+);/gi, function(entity, hex) { return "&#" + parseInt(hex, 16) + ";" })
        .replace(/&(?!(?:amp|lt|gt|quot|apos|nbsp|#[0-9]+);)/g, "&amp;")
        .replace(/<a\b([^>]*)>(.*?)<\/a>/gi, function(tag, attributes, inner) {
            const href = attributes.match(/\bhref\s*=\s*(["'])(.*?)\1/i)
            if (!href) return inner
            const color = hovered && href[2] === hovered ? active : normal
            return '<a href="' + href[2] + '"><font color="' + color + '">' + inner + '</font></a>'
        })
}
