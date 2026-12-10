import QtQuick

// Answers at once from `originals`, as the real CollectionCopyModel answers
// after its polls: the same JSON shapes, tokens and error codes.
QtObject {
    id: model
    property string route: ""
    property bool active: false
    property bool filling: false
    property string filters: "{}"
    property int count: 0
    property int revision: 0
    property int loaded: originals.length
    property bool complete: true
    property bool limited: false
    property bool updating: false
    property string columnResult: ""
    property string action: "{}"
    property bool busy: false
    property string error: ""
    property var originals: []
    property var calls: []
    property int choicesPerPage: 100
    property int previewsReleased: 0
    property int released: 0
    property int lease: 0
    property var rows: []

    readonly property var fields: ["title", "artist", "album", "label", "year", "quality", "kind"]
    function log(call) { calls = calls.concat([call]) }
    function parsed() { try { const value = JSON.parse(filters || "{}"); return value && typeof value === "object" ? value : {} } catch (_) { return {} } }
    function value(item, field) {
        if (field === "favorite") return String(item.favorite === true)
        if (field === "year") return String(item.year ?? String(item.release_date || "").slice(0, 4))
        return String(item[field] ?? "")
    }
    function flag(wanted) {
        if (typeof wanted === "boolean") return wanted
        const keys = Array.isArray(wanted) ? wanted.map(String) : []
        if (keys.includes("true") === keys.includes("false")) return null
        return keys.includes("true")
    }
    function passes(item, wanted, skip) {
        for (const field in wanted) {
            if (field === skip) continue
            if (field === "favorite") {
                const on = flag(wanted[field])
                if (on !== null && (item.favorite === true) !== on) return false
            } else if (fields.includes(field)) {
                const keys = (Array.isArray(wanted[field]) ? wanted[field] : []).filter(key => typeof key === "string")
                if (keys.length && !keys.includes(value(item, field))) return false
            }
        }
        return true
    }
    function filtered() {
        const wanted = parsed(), out = []
        originals.forEach((item, position) => { if (passes(item, wanted, "")) out.push(position) })
        return out
    }
    function update() {
        const open = active && route !== ""
        rows = open ? filtered() : []
        count = rows.length
        revision++
    }
    onRouteChanged: { if (route) log(["route", route]); reset(); update() }
    onActiveChanged: { if (!active) { log(["close"]); reset() } update() }
    onFiltersChanged: { log(["select", filters]); update() }
    onOriginalsChanged: update()
    onFillingChanged: log(["fill", filling])
    function reset() { columnResult = ""; action = "{}"; lease = 0; error = "" }
    function poll() {}
    function seek(first, last) { log(["seek", first, last]) }
    function refresh(manual) { log(["refresh", manual]); update() }
    function entry(index, rev) {
        if (index < 0 || index >= rows.length) return "{}"
        const position = rows[index]
        return JSON.stringify(Object.assign({}, originals[position], {rowToken: "copy:" + position, position: position}))
    }
    function requestColumn(field, search, cursor) {
        log(["column", field, search, cursor, filters])
        columnResult = ""
        const echo = {field: field, search: search, cursor: cursor}
        if (!active) { columnResult = JSON.stringify(Object.assign(echo, {items: [], next: "", more: false, error: "The collection copy could not be read."})); return }
        if (field !== "favorite" && !fields.includes(field)) { columnResult = JSON.stringify(Object.assign(echo, {items: [], next: "", more: false, error: "This column cannot be filtered."})); return }
        const wanted = parsed(), groups = {}
        for (const item of originals) if (passes(item, wanted, field)) { const key = value(item, field); groups[key] = (groups[key] || 0) + 1 }
        const needle = String(search).toLowerCase()
        const keys = Object.keys(groups).filter(key => key.toLowerCase().includes(needle))
            .sort((a, b) => (a === "") - (b === "") || a.toLowerCase().localeCompare(b.toLowerCase()) || a.localeCompare(b))
        const start = Number(cursor) || 0
        const more = keys.length > start + choicesPerPage
        const items = keys.slice(start, start + choicesPerPage).map(key => ({key: key, label: key, count: groups[key]}))
        columnResult = JSON.stringify(Object.assign(echo, {items: items, next: more ? String(start + choicesPerPage) : "", more: more, error: ""}))
    }
    function closeColumn() { log(["closeColumn"]); columnResult = "" }
    function answer(position, extra) {
        const item = originals[position]
        lease++
        const key = "fixture _collection-action:" + lease
        action = JSON.stringify(Object.assign({lease: lease, key: key, kind: item.kind, ref: item.ref, trackRow: item.kind === "track" ? 0 : -1,
            cardId: item.kind === "track" ? 0 : position + 1, navigationKey: "fixture native:" + item.ref}, extra))
    }
    function prepareAction(token) {
        const match = /^copy:(\d+)$/.exec(String(token))
        if (!active || !match) return false
        log(["action", token])
        const position = Number(match[1])
        if (position >= originals.length) action = JSON.stringify({error: "The selected item is no longer available.", failed: true})
        else answer(position, {})
        return true
    }
    function prepareListPlay(position, reference) {
        if (!active || loaded === 0 || position < 0 || !reference) return false
        log(["listPlay", position, reference])
        const item = originals[position]
        if (!item || item.ref !== reference || item.kind !== "track") { action = JSON.stringify({stale: true}); return true }
        const tracks = rows.filter(at => at < loaded && originals[at].kind === "track")
        answer(position, {trackRow: tracks.indexOf(position), listed: true, title: item.title})
        return true
    }
    function pinAction() {
        if (!active || !JSON.parse(action).lease) return false
        log(["pin", JSON.parse(action).ref])
        return true
    }
    function releaseAction() { if (action !== "{}") released++; action = "{}" }
    function releasePreview() { previewsReleased++ }
}
