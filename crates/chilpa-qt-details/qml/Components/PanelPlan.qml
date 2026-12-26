import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// How the queue, the lyrics and the details of a record share the height of
// the right card. Alone each has it all; two and three split it by shares,
// never under a panel's minimum. When the height cannot hold them, the last
// one folds to its title, then the one before it: the details first, unless
// a title was pressed, which keeps its panel whole and folds another. The
// queue and the lyrics alone never fold: the lyrics take what is left.
QtObject {
    id: plan

    property real height: 0
    // Which are open, and the one asked for by its title.
    property bool queue: false
    property bool lyrics: false
    property bool details: false
    property string front: ""
    // Shares in thousandths, zero until a divider moves: the queue's beside
    // the lyrics, the upper one's beside the details, and the first two of
    // the three. Each arrangement keeps its own, so opening the details
    // never moves the split the other two had.
    property int pair: 0
    property int beside: 0
    property int first: 0
    property int second: 0

    // A share to keep, by the name of its property.
    signal shared(string name, int value)

    readonly property var names: ["queue", "lyrics", "details"]
    readonly property var least: ({ queue: Metrics.queueMin, lyrics: Metrics.lyricsMin, details: Metrics.detailsMin })
    // While a divider is dragged: the panel over it, its height when the
    // drag started and the one it has now.
    property var held: null

    // Of each panel `{y, height, folded, seam}`: `seam` is whether a divider
    // goes at its end.
    readonly property var at: {
        const open = names.filter(name => plan[name])
        const whole = kept(open)
        const sizes = heights(whole, room(open, whole))
        const found = {}
        let y = 0
        for (const name of names) {
            const place = whole.indexOf(name)
            const folded = place < 0 && open.includes(name)
            const size = folded ? Metrics.panelHeader : place < 0 ? 0 : sizes[place]
            found[name] = { y: y, height: size, folded: folded, seam: place >= 0 && place < whole.length - 1 }
            y += size
        }
        return found
    }

    function room(open, whole) { return Math.max(0, height - (open.length - whole.length) * Metrics.panelHeader) }

    // Three fit when each can have its third; two, when their minimums do.
    function fits(some, space) {
        const sizes = some.map(name => least[name])
        const sum = sizes.reduce((total, size) => total + size, 0)
        return space >= (some.length < 3 ? sum : Math.max(sum, Math.max(...sizes) * some.length)) // derived: a third for the largest
    }
    function kept(open) {
        if (!details) return open
        const whole = open.filter(name => name === front).concat(open.filter(name => name !== front))
        while (whole.length > 1 && !fits(whole, room(open, whole))) whole.pop()
        return open.filter(name => whole.includes(name))
    }

    function clamp(size, low, high) { return Math.max(low, Math.min(high, size)) }
    function heights(whole, space) {
        const part = (share, among) => Math.round(space * (share > 0 ? share / Metrics.shareUnits : 1 / among))
        const [a, b, c] = whole.map(name => least[name])
        if (whole.length < 2) return [space]
        if (whole.length === 2) {
            const upper = clamp(held ? held.now : part(whole[1] === "details" ? beside : pair, 2), a, space - b)
            return [upper, space - upper]
        }
        let top = clamp(part(first, 3), a, space - b - c)
        let middle = clamp(part(second, 3), b, space - top - c)
        // A divider moves the two it is between and leaves the third alone.
        if (held && held.upper === whole[0]) {
            const both = top + middle
            top = clamp(held.now, a, both - b)
            middle = both - top
        } else if (held) middle = clamp(held.now, b, space - top - c)
        return [top, middle, space - top - middle]
    }

    // A drag of the divider under `upper`.
    function grab(upper) { held = { upper: upper, from: at[upper].height, now: at[upper].height } }
    function drag(delta) { if (held) held = { upper: held.upper, from: held.from, now: held.from + delta } }
    function cancel() { held = null }
    function drop() {
        if (held && held.now !== held.from) {
            const open = names.filter(name => plan[name])
            const whole = kept(open)
            const space = room(open, whole)
            const share = name => Math.max(1, Math.round(at[name].height / space * Metrics.shareUnits))
            const found = whole.length === 3 ? [["first", share(whole[0])], ["second", share(whole[1])]]
                : [[whole[1] === "details" ? "beside" : "pair", share(whole[0])]]
            for (const [name, value] of found) shared(name, value)
        }
        held = null
    }
}
