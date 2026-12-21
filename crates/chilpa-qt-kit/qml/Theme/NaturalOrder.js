.pragma library

// The natural order of names, for the lists QML sorts itself: a run of
// digits compares as the number it writes, so "B2" comes before "B10" and
// "Track 9" before "Track 10". The text between the numbers keeps the
// locale's order without case. Leading zeros only break a tie ("7" before
// "07"). It is the order the library gives (chilpa-collate), with the
// locale's accents.

function runs(text) {
    return String(text === undefined || text === null ? "" : text).match(/[0-9]+|[^0-9]+/g) || []
}

function digits(run) {
    return run.charCodeAt(0) >= 48 && run.charCodeAt(0) <= 57
}

// -1, 0 or 1: a against b.
function compare(a, b) {
    const x = runs(a), y = runs(b)
    let zeros = 0
    for (let i = 0; i < x.length && i < y.length; ++i) {
        let order = 0
        if (digits(x[i]) && digits(y[i])) {
            const m = x[i].replace(/^0+/, ""), n = y[i].replace(/^0+/, "")
            order = m.length - n.length || (m < n ? -1 : m > n ? 1 : 0)
            if (!order && !zeros)
                zeros = x[i].length - y[i].length
        } else {
            order = x[i].toLowerCase().localeCompare(y[i].toLowerCase())
        }
        if (order)
            return order < 0 ? -1 : 1
    }
    const left = x.length - y.length || zeros
    return left < 0 ? -1 : left > 0 ? 1 : 0
}
