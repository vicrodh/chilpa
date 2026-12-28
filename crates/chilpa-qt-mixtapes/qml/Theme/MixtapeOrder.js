.pragma library
.import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/NaturalOrder.js" as NaturalOrder

// Which collections the page shows, and in what order.

function letters(text) { return String.fromCodePoint(...NaturalOrder.folded(text)) }

// Those whose name or description has what is typed, whatever its accents and
// its case. `order` is a SortButton's: an order alone in its own direction,
// or with "-asc" or "-desc" the other way. "custom" is the listener's, which
// is how they come. Equal ones go by name.
function shown(mixtapes, typed, order) {
    const sought = letters(typed.trim())
    const found = sought === "" ? mixtapes.slice()
        : mixtapes.filter(mixtape => letters(mixtape.name).includes(sought) || letters(mixtape.description).includes(sought))
    const byName = (a, b) => NaturalOrder.compare(a.name, b.name) || a.id - b.id
    switch (order) {
    case "name": return found.sort(byName)
    case "name-desc": return found.sort((a, b) => byName(b, a))
    case "items": return found.sort((a, b) => b.count - a.count || byName(a, b))
    case "items-asc": return found.sort((a, b) => a.count - b.count || byName(a, b))
    case "updated": return found.sort((a, b) => b.updated_at - a.updated_at || byName(a, b))
    case "updated-asc": return found.sort((a, b) => a.updated_at - b.updated_at || byName(a, b))
    default: return found
    }
}
