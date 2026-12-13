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

// The same links for a StyledText preview. In text it reads "&" as the start
// of an entity, drops what follows one that never ends, and knows decimal
// references only: between tags, an "&" that starts no entity becomes
// "&amp;" and a hex reference decimal. A tag keeps its "&"s, and a link's
// address reads "&amp;" back as "&", since StyledText takes the address as
// written. Links are underlined, and a font tag colors them.
function styled(markup, hovered, normal, active) {
    return String(markup || "").replace(/\s+/g, " ")
        .split(/(<[^>]*>)/)
        .map(function(part, index) {
            return index % 2 === 1 ? part : part
                .replace(/&#x([0-9a-f]+);/gi, function(entity, hex) { return "&#" + parseInt(hex, 16) + ";" })
                .replace(/&(?!(?:[a-z][a-z0-9]+|#[0-9]+);)/gi, "&amp;")
        })
        .join("")
        .replace(/<a\b([^>]*)>(.*?)<\/a>/gi, function(tag, attributes, inner) {
            const href = attributes.match(/\bhref\s*=\s*(["'])(.*?)\1/i)
            if (!href) return inner
            const link = href[2].replace(/&amp;/gi, "&")
            const color = hovered && link === hovered ? active : normal
            return '<a href="' + link + '"><font color="' + color + '">' + inner + '</font></a>'
        })
}
