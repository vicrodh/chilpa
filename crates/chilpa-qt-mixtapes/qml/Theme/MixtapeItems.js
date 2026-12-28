.pragma library
.import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/NaturalOrder.js" as NaturalOrder

// Which items of a collection its page shows, and in what order.

const KINDS = ["album", "track", "playlist", "smart"]

function letters(text) { return String.fromCodePoint(...NaturalOrder.folded(text)) }

// What the filter offers: the kinds there are, and the sources by name.
function kinds(items) { return KINDS.filter(kind => items.some(item => item.kind === kind)) }
function sources(items) {
    const found = new Map(items.map(item => [item.source.id, item.source]))
    return Array.from(found.values()).sort((a, b) => NaturalOrder.compare(a.name, b.name))
}

// What is still there of what was chosen another day: a source whose last
// item is gone would hide all the others, with nothing on the page to say so.
function kept(chosen, there) { return chosen.filter(one => there.includes(one)) }

// NaturalOrder.compare of two names that were folded once, or 0 where it
// takes more than that: they are the same, or a number has zeros in front.
function compared(x, y) {
    const digit = code => code >= 48 && code <= 57
    let at = 0
    while (at < x.length && x[at] === y[at]) at++
    if (at === x.length && at === y.length) return 0
    let from = at
    while (from > 0 && digit(x[from - 1])) from--
    if (digit(x[from]) && digit(y[from])) {
        if (x[from] === 48 || y[from] === 48) return 0
        let a = at, b = at
        while (digit(x[a])) a++
        while (digit(y[b])) b++
        if (a !== b) return a - b
    }
    return at === x.length ? -1 : at === y.length ? 1 : x[at] - y[at]
}

// Where each item goes by its name, by its id. Every order asks for it, and it
// is worked out once for a page as it was read: folding both names at every
// comparison takes seconds of a collection of a thousand. A plain object and
// not a Map: Qt looks for a key of one from its beginning, each time.
let ranked = null, ranks = {}
function byName(items) {
    if (ranked === items) return ranks
    const names = items.map(item => ({ item: item, title: NaturalOrder.folded(item.title), artist: NaturalOrder.folded(item.artist) }))
    const either = (a, b, field) => compared(a[field], b[field]) || (a.item[field] === b.item[field] ? 0 : NaturalOrder.compare(a.item[field], b.item[field]))
    names.sort((a, b) => either(a, b, "title") || either(a, b, "artist") || a.item.id - b.item.id)
    ranked = items
    ranks = {}
    names.forEach((name, at) => { ranks[name.item.id] = at })
    return ranks
}

// Those of these kinds and sources, where none is all of them, that have what
// is typed in their title or their artist. `order` is a SortButton's, as in
// MixtapeOrder; "custom" is the listener's, which is how they come. One whose
// year or tracks nobody knows goes last, whatever the direction, and equal
// ones go by name.
function shown(items, typed, order, kinds, sources) {
    const sought = letters(typed.trim())
    const found = items.filter(item => (kinds.length === 0 || kinds.includes(item.kind)) && (sources.length === 0 || sources.includes(item.source.id))
        && (sought === "" || letters(item.title).includes(sought) || letters(item.artist).includes(sought)))
    if (order === "custom") return found
    const rank = byName(items), named = (a, b) => rank[a.id] - rank[b.id]
    const by = (field, way) => (a, b) => {
        const known = one => typeof one[field] === "number"
        return known(b) - known(a) || (known(a) ? way * (a[field] - b[field]) : 0) || named(a, b)
    }
    switch (order) {
    case "name": return found.sort(named)
    case "name-desc": return found.sort((a, b) => named(b, a))
    case "year": return found.sort(by("year", -1))
    case "year-asc": return found.sort(by("year", 1))
    case "tracks": return found.sort(by("tracks", -1))
    case "tracks-asc": return found.sort(by("tracks", 1))
    default: return found
    }
}

// Where one that nobody knows how to draw stands out.
function glyph(icons, kind) { return kind === "track" ? icons.music : kind === "album" ? icons.disc : icons.playlist }

// A source as SourceIcon takes it.
function badge(source) { return { icon: source.icon, local: source.id === "local:default", chilpa: source.id === "chilpa" } }

// Of those that are in both, the most that can stay where they are while the
// others move from one order to the other: a longest run that already goes in
// the new one. They come as the keys of an object, as `ranks` do.
function standing(now, next) {
    const place = {}, ends = [], came = {}
    next.forEach((key, at) => { place[key] = at })
    for (const key of now) {
        const at = place[key]
        if (at === undefined) continue
        let low = 0, high = ends.length
        while (low < high) { const middle = (low + high) >> 1; if (place[ends[middle]] < at) low = middle + 1; else high = middle }
        came[key] = low > 0 ? ends[low - 1] : undefined
        ends[low] = key
    }
    const stay = {}
    for (let key = ends[ends.length - 1]; key !== undefined; key = came[key]) stay[key] = true
    return stay
}
