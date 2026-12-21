.pragma library

// The natural order of names, for the lists QML sorts itself: a run of
// digits compares as the number it writes, so "B2" comes before "B10" and
// "Track 9" before "Track 10". It is chilpa-collate's order step for step,
// so a list sorted here and the same list sorted by the library come out
// alike: each character folds to lower case on its own, everything else
// compares by code point (an accented letter after Z) and leading zeros
// only break a tie ("7" before "07").

// The code points of a text, each folded to lower case on its own.
function folded(text) {
    const out = []
    for (const c of String(text === undefined || text === null ? "" : text))
        for (const lower of c.toLowerCase())
            out.push(lower.codePointAt(0))
    return out
}

function digit(c) {
    return c >= 48 && c <= 57
}

function sign(n) {
    return n < 0 ? -1 : n > 0 ? 1 : 0
}

// -1, 0 or 1: a against b.
function compare(a, b) {
    const x = folded(a), y = folded(b)
    let i = 0, j = 0, zeros = 0
    for (;;) {
        if (i >= x.length || j >= y.length)
            return i < x.length ? 1 : j < y.length ? -1 : zeros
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
