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

// A text with no markup of its own, drawn as it was typed.
function plain(text) {
    return String(text || "").replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/\r?\n/g, "<br>")
}

// The names a biography uses most; any other stays as it was written.
const named = { ndash: "–", mdash: "—", hellip: "…", lsquo: "‘", rsquo: "’", ldquo: "“", rdquo: "”", laquo: "«", raquo: "»",
    aacute: "á", eacute: "é", iacute: "í", oacute: "ó", uacute: "ú", ntilde: "ñ", ccedil: "ç", agrave: "à", egrave: "è",
    ecirc: "ê", ocirc: "ô", auml: "ä", euml: "ë", iuml: "ï", ouml: "ö", uuml: "ü", aring: "å", oslash: "ø", aelig: "æ", szlig: "ß",
    Aacute: "Á", Eacute: "É", Iacute: "Í", Oacute: "Ó", Uacute: "Ú", Ntilde: "Ñ", Ccedil: "Ç", Agrave: "À", Egrave: "È", Auml: "Ä", Ouml: "Ö", Uuml: "Ü", Aring: "Å", Oslash: "Ø", AElig: "Æ" }

// The words of a marked up text, to be edited as plain text.
function words(markup) {
    return String(markup || "").replace(/<br\s*\/?>|<\/p>/gi, "\n").replace(/<\/?[a-z][^>]*>/gi, "")
        .replace(/&lt;/gi, "<").replace(/&gt;/gi, ">").replace(/&quot;/gi, '"').replace(/&#0?39;|&apos;/gi, "'").replace(/&nbsp;/gi, " ")
        .replace(/&([a-z]+);/gi, function(entity, name) { return named[name] || entity })
        .replace(/&#(?:x([0-9a-f]{1,6})|([0-9]{1,7}));/gi, function(entity, hex, decimal) {
            const code = hex ? parseInt(hex, 16) : parseInt(decimal, 10)
            return code > 31 && code <= 0x10ffff ? String.fromCodePoint(code) : entity
        })
        .replace(/&amp;/gi, "&").trim()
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
