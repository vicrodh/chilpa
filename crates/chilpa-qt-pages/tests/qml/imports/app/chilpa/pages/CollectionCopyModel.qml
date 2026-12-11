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
    // Test switches: a copy not walked yet; answers held until settle();
    // the next action or list play answered "stale".
    property bool walked: true
    property bool answerLater: NativePages.copiesAnswerLater
    property bool staleNext: false
    property var held: []
    property int loaded: walked ? originals.length : 0
    property bool complete: walked
    property bool limited: false
    property bool updating: false
    property string columnResult: ""
    property string action: "{}"
    property bool busy: false
    // True from a filter change until its answer, as the real model says it.
    property bool filtersPending: false
    // Test switch: rows are served only from the windows of 100 that were sought and polled,
    // as the real model reads them; a new filter set comes with its first window, the top one.
    property bool windowed: false
    property var windows: [0]
    property var sought: []
    property string error: ""
    property var originals: []
    property var calls: []
    property int choicesPerPage: 100
    property int previewsReleased: 0
    // The pinned preview, as the window model keeps it until released.
    property string preview: "{}"
    // Test switch: the next poll finds the collection moved and walks it again.
    property bool walkOnPoll: false
    property int released: 0
    property int lease: 0
    property int pinnable: 0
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
    // A select answers later too, when answers wait: until then the old rows stay.
    onFiltersChanged: {
        log(["select", filters])
        filtersPending = true
        later(() => { windows = [0]; sought = []; update(); filtersPending = false })
    }
    onOriginalsChanged: update()
    onFillingChanged: log(["fill", filling])
    function reset() { columnResult = ""; action = "{}"; pinnable = 0; error = ""; held = []; busy = false }
    function poll() {
        log(["poll"])
        if (walkOnPoll) { walkOnPoll = false; busy = true }
        if (sought.length) { windows = windows.concat(sought); sought = []; busy = held.length > 0; revision++ }
    }
    function seek(first, last) {
        log(["seek", first, last])
        // Rows are not asked while a count for new filters is due, as the real model waits.
        if (!windowed || filtersPending) return
        const wanted = []
        for (let at = Math.floor(first / 100) * 100; at <= last; at += 100)
            if (!windows.includes(at) && !sought.includes(at)) wanted.push(at)
        if (wanted.length) { sought = sought.concat(wanted); busy = true }
    }
    function entry(index, rev) {
        if (index < 0 || index >= rows.length) return "{}"
        if (windowed && !windows.includes(Math.floor(index / 100) * 100)) return "{}"
        const position = rows[index]
        return JSON.stringify(Object.assign({}, originals[position], {rowToken: "copy:" + position, position: position}))
    }
    // Runs `work` now, or on settle() when answers wait for the test.
    function later(work) {
        if (!answerLater) { work(); return }
        held = held.concat([work]); busy = true
    }
    function settle() {
        const works = held
        held = []; busy = false
        for (const work of works) work()
    }
    function requestColumn(field, search, cursor) {
        log(["column", field, search, cursor, filters])
        columnResult = ""
        later(() => column(field, search, cursor))
    }
    function column(field, search, cursor) {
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
    // The window model's action keys, as Catalog::collection_action gives them.
    function respond(position, extra) {
        const item = originals[position]
        lease++
        pinnable = lease
        const key = "fixture _collection-action:" + lease
        action = JSON.stringify(Object.assign({lease: lease, key: key, kind: item.kind, ref: item.ref, trackRow: item.kind === "track" ? 0 : -1,
            cardId: item.kind === "track" ? 0 : position + 1, navigationKey: "fixture native:" + item.ref,
            title: item.title ?? "", artist: item.artist ?? "", available: item.available !== false}, extra))
    }
    // As the real model, a stale answer reads the rows again.
    function markStale() { action = JSON.stringify({stale: true}); log(["reread"]); update() }
    function stale() {
        if (!staleNext) return false
        staleNext = false
        markStale()
        return true
    }
    function prepareAction(token) {
        const match = /^copy:(\d+)$/.exec(String(token))
        if (!active || !match) return false
        log(["action", token])
        const position = Number(match[1])
        action = "{}"
        later(() => {
            if (stale()) return
            if (position >= originals.length) markStale()
            else respond(position, {})
        })
        return true
    }
    function prepareListPlay(position, reference) {
        if (!active || loaded === 0 || position < 0 || !reference) return false
        log(["listPlay", position, reference])
        action = "{}"
        later(() => {
            const item = originals[position]
            if (stale()) return
            if (!item || item.ref !== reference || item.kind !== "track") { markStale(); return }
            const tracks = rows.filter(at => at < loaded && originals[at].kind === "track")
            // The listed shelf has an action's key, as Catalog::collection_list gives it.
            respond(position, {trackRow: tracks.indexOf(position), cardId: 0, listed: true})
        })
        return true
    }
    function pinAction() {
        const lease = JSON.parse(action).lease
        if (!active || !lease || pinnable !== lease) return false
        pinnable = 0
        log(["pin", JSON.parse(action).ref])
        preview = action
        return true
    }
    function releaseAction() { if (action !== "{}") released++; action = "{}"; pinnable = 0 }
    function releasePreview() { if (preview !== "{}") previewsReleased++; preview = "{}" }
}
