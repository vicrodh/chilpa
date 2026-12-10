import QtQuick
import app.chilpa

// The column filters of one plugin collection view, in the shape the Tracks
// pieces use: a field maps to an array of keys, `favorite` may be a boolean.
// They are kept per plugin and view, and an empty selection removes the field.
QtObject {
    id: self

    required property string plugin
    required property string base

    property var filters: self._load(self._filtersKey, ({}))
    // Display names of the selected keys, so a trail can name them after a restart.
    property var labels: self._load(self._labelsKey, ({}))
    readonly property bool filtered: Object.values(self.filters).some(
        value => typeof value === "boolean" || Array.isArray(value) && value.length > 0)

    readonly property string _filtersKey: "ui.source." + self.plugin + ".collection.columns " + self.base
    readonly property string _labelsKey: "ui.source." + self.plugin + ".collection.column labels " + self.base

    function _load(key, fallback) {
        try {
            const parsed = JSON.parse(SettingsModel.kept(key))
            if (parsed !== null && typeof parsed === "object" && !Array.isArray(parsed)) return parsed
        } catch (error) {}
        return fallback
    }

    function _commit(next, names) {
        const kept = ({})
        for (const value of Object.values(next))
            if (Array.isArray(value)) for (const key of value) if (names[key] !== undefined && Object.keys(kept).length < 256) kept[key] = names[key]
        self.filters = next
        self.labels = kept
        SettingsModel.keep(self._filtersKey, JSON.stringify(next))
        SettingsModel.keep(self._labelsKey, JSON.stringify(kept))
    }

    function apply(field, values, labels) {
        const next = Object.assign({}, self.filters)
        if (values === null || Array.isArray(values) && values.length === 0) delete next[field]
        else next[field] = values
        self._commit(next, Object.assign({}, self.labels, labels || ({})))
    }

    function remove(field) { self.apply(field, null, null) }
    function clear() { self._commit(({}), ({})) }
}
