.pragma library

// The natural order of names, for the lists QML sorts itself: a run of
// digits compares as the number it writes, so "B2" comes before "B10" and
// "Track 9" before "Track 10", and a Latin letter files without its accent,
// so "Ñandú" sorts with the N. It is chilpa-collate's order step for step,
// so a list sorted here and the same list sorted by the library come out
// alike: each character folds to lower case on its own and then loses its
// accent (the same table), anything else compares by code point, leading
// zeros only break a tie ("7" before "07"), and when all of that ties the
// code points of the texts themselves do.

// chilpa-collate's FOLDS: each entry is a lower-case letter and the one or
// two letters it files under, padded to three characters.
const FOLDS = (function () {
    const table = "\u00dfss\u00e0a \u00e1a \u00e2a \u00e3a \u00e4a \u00e5a \u00e6ae\u00e7c \u00e8e \u00e9e \u00eae \u00ebe \u00eci \u00edi \u00eei " +
    "\u00efi \u00f0d \u00f1n \u00f2o \u00f3o \u00f4o \u00f5o \u00f6o \u00f8o \u00f9u \u00fau \u00fbu \u00fcu \u00fdy \u00feth\u00ffy " +
    "\u0101a \u0103a \u0105a \u0107c \u0109c \u010bc \u010dc \u010fd \u0111d \u0113e \u0115e \u0117e \u0119e \u011be \u011dg \u011fg " +
    "\u0121g \u0123g \u0125h \u0127h \u0129i \u012bi \u012di \u012fi \u0131i \u0133ij\u0135j \u0137k \u0138k \u013al \u013cl \u013el " +
    "\u0140l \u0142l \u0144n \u0146n \u0148n \u0149n \u014bn \u014do \u014fo \u0151o \u0153oe\u0155r \u0157r \u0159r \u015bs \u015ds " +
    "\u015fs \u0161s \u0163t \u0165t \u0167t \u0169u \u016bu \u016du \u016fu \u0171u \u0173u \u0175w \u0177y \u017az \u017cz \u017ez " +
    "\u017fs \u0180b \u0192f \u019al \u01a1o \u01b0u \u01b6z \u01c6dz\u01c9lj\u01ccnj\u01cea \u01d0i \u01d2o \u01d4u \u01d6u \u01d8u " +
    "\u01dau \u01dcu \u01dfa \u01e1a \u01e3ae\u01e5g \u01e7g \u01e9k \u01ebo \u01edo \u01f0j \u01f3dz\u01f5g \u01f9n \u01fba \u01fdae" +
    "\u01ffo \u0201a \u0203a \u0205e \u0207e \u0209i \u020bi \u020do \u020fo \u0211r \u0213r \u0215u \u0217u \u0219s \u021bt \u021fh " +
    "\u0225z \u0227a \u0229e \u022bo \u022do \u022fo \u0231o \u0233y \u023cc \u0247e \u0249j \u024dr \u024fy \u1e01a \u1e03b \u1e05b " +
    "\u1e07b \u1e09c \u1e0bd \u1e0dd \u1e0fd \u1e11d \u1e13d \u1e15e \u1e17e \u1e19e \u1e1be \u1e1de \u1e1ff \u1e21g \u1e23h \u1e25h " +
    "\u1e27h \u1e29h \u1e2bh \u1e2di \u1e2fi \u1e31k \u1e33k \u1e35k \u1e37l \u1e39l \u1e3bl \u1e3dl \u1e3fm \u1e41m \u1e43m \u1e45n " +
    "\u1e47n \u1e49n \u1e4bn \u1e4do \u1e4fo \u1e51o \u1e53o \u1e55p \u1e57p \u1e59r \u1e5br \u1e5dr \u1e5fr \u1e61s \u1e63s \u1e65s " +
    "\u1e67s \u1e69s \u1e6bt \u1e6dt \u1e6ft \u1e71t \u1e73u \u1e75u \u1e77u \u1e79u \u1e7bu \u1e7dv \u1e7fv \u1e81w \u1e83w \u1e85w " +
    "\u1e87w \u1e89w \u1e8bx \u1e8dx \u1e8fy \u1e91z \u1e93z \u1e95z \u1e96h \u1e97t \u1e98w \u1e99y \u1e9aa \u1e9bs \u1e9cs \u1e9ds " +
    "\u1ea1a \u1ea3a \u1ea5a \u1ea7a \u1ea9a \u1eaba \u1eada \u1eafa \u1eb1a \u1eb3a \u1eb5a \u1eb7a \u1eb9e \u1ebbe \u1ebde \u1ebfe " +
    "\u1ec1e \u1ec3e \u1ec5e \u1ec7e \u1ec9i \u1ecbi \u1ecdo \u1ecfo \u1ed1o \u1ed3o \u1ed5o \u1ed7o \u1ed9o \u1edbo \u1eddo \u1edfo " +
    "\u1ee1o \u1ee3o \u1ee5u \u1ee7u \u1ee9u \u1eebu \u1eedu \u1eefu \u1ef1u \u1ef3y \u1ef5y \u1ef7y \u1ef9y "
    const map = new Map()
    for (let at = 0; at < table.length; at += 3)
        map.set(table.charCodeAt(at), table.substr(at + 1, 2).trim())
    return map
})()

function text(value) {
    return String(value === undefined || value === null ? "" : value)
}

// The code points of a text as they are compared: each in lower case, a
// Latin letter without its accent, and a combining mark dropped.
function folded(value) {
    const out = []
    for (const c of text(value)) {
        for (const lower of c.toLowerCase()) {
            const code = lower.codePointAt(0)
            if (code >= 0x300 && code <= 0x36f)
                continue
            const base = FOLDS.get(code)
            if (base === undefined) {
                out.push(code)
            } else {
                for (let i = 0; i < base.length; ++i)
                    out.push(base.charCodeAt(i))
            }
        }
    }
    return out
}

function points(value) {
    const out = []
    for (const c of text(value))
        out.push(c.codePointAt(0))
    return out
}

function digit(c) {
    return c >= 48 && c <= 57
}

function sign(n) {
    return n < 0 ? -1 : n > 0 ? 1 : 0
}

// The texts by their code points, which is the byte order the library
// breaks a tie with.
function byPoints(a, b) {
    const x = points(a), y = points(b)
    for (let i = 0; i < x.length && i < y.length; ++i)
        if (x[i] !== y[i])
            return sign(x[i] - y[i])
    return sign(x.length - y.length)
}

// -1, 0 or 1: a against b.
function compare(a, b) {
    const x = folded(a), y = folded(b)
    let i = 0, j = 0, zeros = 0
    for (;;) {
        if (i >= x.length || j >= y.length)
            return i < x.length ? 1 : j < y.length ? -1 : zeros || byPoints(a, b)
        if (digit(x[i]) && digit(y[j])) {
            const start = [i, j]
            while (x[i] === 48) ++i
            while (y[j] === 48) ++j
            const padded = sign((i - start[0]) - (j - start[1]))
            let first = 0
            for (;;) {
                const more = [i < x.length && digit(x[i]), j < y.length && digit(y[j])]
                if (more[0] && more[1]) {
                    first = first || sign(x[i] - y[j])
                    ++i
                    ++j
                } else if (more[0] || more[1]) {
                    return more[0] ? 1 : -1
                } else {
                    break
                }
            }
            zeros = zeros || padded
            if (first)
                return first
        } else if (x[i] !== y[j]) {
            return sign(x[i] - y[j])
        } else {
            ++i
            ++j
        }
    }
}

// The letter a name files under on an A-Z bar, as the library's
// `letter_of` gives it: the first of its folded text, so an accent files
// with its letter, and "#" for anything else.
function initial(value) {
    const first = folded(String(value === undefined || value === null ? "" : value).trim())[0]
    return first >= 0x61 && first <= 0x7a ? String.fromCharCode(first - 0x20) : "#"
}

// The leading words an artist is not sorted by, as the library's
// IGNORED_ARTICLES.
const ARTICLES = ["the", "a", "an"]

// The name an artist sorts and files by, as the library's `default_key`
// takes it: without the spaces around it and without one leading "The ",
// "A " or "An " (ASCII case ignored). A name that is only the article
// keeps it.
function artistKey(name) {
    const trimmed = text(name).trim()
    for (const article of ARTICLES) {
        const len = article.length
        if (trimmed.length > len && trimmed.charAt(len) === " " && /^[A-Za-z]+$/.test(trimmed.substr(0, len))
                && trimmed.substr(0, len).toLowerCase() === article) {
            const rest = trimmed.substr(len).replace(/^ +/, "")
            if (rest.length > 0)
                return rest
        }
    }
    return trimmed
}
