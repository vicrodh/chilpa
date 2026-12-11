import QtQuick
import app.chilpa

// The column filters of one plugin collection view, in the shape the Tracks
// pieces use: a field maps to an array of keys, `favorite` may be a boolean.
// They are kept per plugin and view, and an empty selection removes the field.
// With no plugin or no base nothing is read or kept, the filters live in memory.
QtObject {
    id: self

    required property string plugin
    required property string base

    property var filters: ({})
    // Display names of the selected keys, by field: { field: { key: label } },
    // so a trail can name them after a restart. At most 256 names.
    property var labels: ({})
    readonly property bool filtered: Object.values(self.filters).some(
        value => typeof value === "boolean" || Array.isArray(value) && value.length > 0)

    // Functions, not bindings: a change handler can run before a binding on the same property updates.
    function _keeps() { return self.plugin !== "" && self.base !== "" }
    function _filtersKey() { return "ui.source." + self.plugin + ".collection.columns " + self.base }
    function _labelsKey() { return "ui.source." + self.plugin + ".collection.column labels " + self.base }

    function _load(key) {
        try {
            const parsed = JSON.parse(SettingsModel.kept(key))
            if (parsed !== null && typeof parsed === "object" && !Array.isArray(parsed)) return parsed
        } catch (error) {}
        return ({})
    }

    // Reads the kept values of the current view; never writes.
    function _reload() {
        self.filters = self._keeps() ? self._load(self._filtersKey()) : ({})
        const names = self._keeps() ? self._load(self._labelsKey()) : ({})
        for (const field of Object.keys(names))
            if (names[field] === null || typeof names[field] !== "object" || Array.isArray(names[field])) delete names[field]
        self.labels = names
    }

    // A list handed over from C++ is a sequence wrapper, not a JS Array.
    function _list(value) {
        return value !== null && typeof value === "object" && typeof value.length === "number" ? Array.from(value) : value
    }

    // Filters changed by hand, about to be set; kept ones being read are not announced.
    signal applying()

    function _commit(next, names) {
        self.applying()
        const kept = ({})
        let count = 0
        for (const field of Object.keys(next)) {
            if (!Array.isArray(next[field])) continue
            for (const key of next[field]) {
                const name = names[field] ? names[field][key] : undefined
                if (name === undefined || count >= 256) continue
                if (kept[field] === undefined) kept[field] = ({})
                kept[field][key] = name
                count++
            }
        }
        self.filters = next
        self.labels = kept
        if (!self._keeps()) return
        SettingsModel.keep(self._filtersKey(), JSON.stringify(next))
        SettingsModel.keep(self._labelsKey(), JSON.stringify(kept))
    }

    // `labels` maps the keys of `values` to their display names, or is null.
    function apply(field, values, labels) {
        const list = self._list(values)
        const next = Object.assign({}, self.filters)
        const names = Object.assign({}, self.labels)
        if (list === null || list === undefined || Array.isArray(list) && list.length === 0) delete next[field]
        else next[field] = list
        names[field] = Object.assign({}, names[field] || ({}), labels || ({}))
        self._commit(next, names)
    }

    function remove(field) { self.apply(field, null, null) }
    function clear() { self._commit(({}), ({})) }

    onPluginChanged: self._reload()
    onBaseChanged: self._reload()
    Component.onCompleted: self._reload()
}
