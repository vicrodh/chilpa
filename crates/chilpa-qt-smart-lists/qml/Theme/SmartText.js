.pragma library

// What a rule's value starts as when its operator asks for that kind, and
// how each kind of number is written and read.

const FIRST = { track_rating: 4, album_rating: 4, play_count: 1, bit_depth: 16, bpm: 120, sample_rate: 44100, duration_sec: 180 }

function first(field) { return field === "year" ? new Date().getFullYear() : FIRST[field] || 0 }

function dayStart(at) { const day = new Date(at * 1000); day.setHours(0, 0, 0, 0); return Math.floor(day.getTime() / 1000) }
function dayEnd(at) { const day = new Date(at * 1000); day.setHours(23, 59, 59, 0); return Math.floor(day.getTime() / 1000) }
function today() { return dayStart(Date.now() / 1000) }

// The type a value of that kind is stored as.
function typeOf(asks) {
    if (asks === "choice" || asks === "text") return "text"
    if (asks === "choices" || asks === "text_list") return "text_list"
    if (asks === "none") return "none"
    if (asks === "float" || asks === "float_range") return asks
    return asks.endsWith("_range") ? "int_range" : "int"
}

function baseOf(asks) { return asks.replace("_range", "") }

function startOf(asks, field, op, choices) {
    const type = typeOf(asks), at = first(field)
    switch (type) {
    case "none": return { type: "none" }
    case "text": return { type: type, value: asks === "choice" && choices.length > 0 ? choices[0].key : "" }
    case "text_list": return { type: type, value: [] }
    case "int_range": return asks === "date_range" ? { type: type, value: { from: today(), to: dayEnd(today()) } } : { type: type, value: { from: at, to: at } }
    case "float_range": return { type: type, value: { from: at, to: at } }
    }
    if (asks === "days") return { type: type, value: 30 }
    if (asks === "date") return { type: type, value: op === "after" ? dayEnd(today()) : today() }
    return { type: type, value: at }
}

// The value to keep when a rule's operator changes: the same one when it
// still means the same, or a fresh one.
function carried(before, asksBefore, asks, field, op, choices) {
    if (!before || asksBefore !== asks) return startOf(asks, field, op, choices)
    if (asks === "date") return { type: "int", value: op === "after" ? dayEnd(before.value) : dayStart(before.value) }
    return before
}

function two(n) { return String(n).padStart(2, "0") }

function written(base, n) {
    if (n === undefined || n === null) return ""
    if (base === "length") return Math.floor(n / 60) + ":" + two(n % 60)
    if (base === "rate") return String(n / 1000)
    if (base === "date") { const day = new Date(n * 1000); return day.getFullYear() + "-" + two(day.getMonth() + 1) + "-" + two(day.getDate()) }
    return String(n)
}

// The number typed, or null while it is not one.
function read(base, text) {
    const said = text.trim().replace(",", ".")
    if (base === "date") {
        const parts = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(said)
        if (!parts) return null
        const day = new Date(Number(parts[1]), Number(parts[2]) - 1, Number(parts[3]))
        return day.getMonth() === Number(parts[2]) - 1 ? Math.floor(day.getTime() / 1000) : null
    }
    if (base === "length") {
        const parts = /^(\d+)(?::([0-5]?\d))?$/.exec(said)
        return parts ? (parts[2] === undefined ? Number(parts[1]) * 60 : Number(parts[1]) * 60 + Number(parts[2])) : null
    }
    if (!/^\d+(\.\d+)?$/.test(said)) return null
    const n = Number(said)
    // A rate is typed in kHz, and one past a thousand was typed in Hz.
    if (base === "rate") return Math.round(n < 1000 ? n * 1000 : n)
    return base === "float" ? n : Number.isInteger(n) ? n : null
}
