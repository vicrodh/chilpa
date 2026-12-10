import QtQuick
import app.chilpa

// Decides whether a plugin collection shows as a list, a grid or either, and
// remembers the reader's choice per plugin and view.
QtObject {
    id: self

    property string plugin: ""
    property string base: ""
    // Kinds the plugin declared for the view; undefined when it did not.
    property var kinds
    // Kinds of the rows loaded so far (at most the first 20).
    property var sample: []
    // The filter values the header reports, as the controls draw them.
    property var filters
    // True while every filter is empty or off; the order does not count. Only
    // such rows may decide the shape; a filtered sample is ignored, so an
    // undecided view stays on the default "both" and its rows on the feed.
    readonly property bool unfiltered: self._isEmpty(self.filters)

    readonly property string shape: self._shapeOf(self._kinds)
    readonly property string mode: self.shape === "both"
        ? (self._view === "list" ? "list" : "grid") : self.shape
    readonly property string rowKind: self._rowKindOf(self._kinds)
    // True until kinds, a kept shape or a sample say what the view holds.
    readonly property bool needsSample: !self._declared && self._kept === "" && self.unfiltered

    readonly property string _viewKey: "ui.source." + self.plugin + ".collection.view " + self.base
    readonly property string _shapeKey: "ui.source." + self.plugin + ".collection.shape " + self.base
    readonly property bool _declared: self._isList(self.kinds) && self.kinds.length > 0

    // Bumped after each write so the bindings below re-read the settings.
    property int _revision: 0
    readonly property string _kept: { self._revision; return self._read(self._shapeKey) }
    readonly property string _view: { self._revision; return self._read(self._viewKey) }
    readonly property var _kinds: {
        if (self._declared) return Array.from(self.kinds)
        if (self._kept !== "") return self._kept.split(",")
        return self.unfiltered ? self._unique(self.sample) : []
    }

    // A list handed over from C++ is a sequence wrapper, not a JS Array.
    function _isList(value) { return value !== null && typeof value === "object" && typeof value.length === "number" }

    function _isEmpty(filters) {
        if (filters === null || typeof filters !== "object") return true
        return Object.values(filters).every(value => value === false || value === "" || value === null || value === undefined
            || (self._isList(value) && value.length === 0))
    }

    function _read(key) { return self.plugin === "" ? "" : (SettingsModel.kept(key) || "") }

    function _unique(list) {
        const seen = []
        for (const kind of self._isList(list) ? Array.from(list) : []) if (seen.indexOf(kind) < 0) seen.push(kind)
        return seen
    }

    function _shapeOf(list) {
        if (!list.length) return "both"
        if (list.length === 1 && list[0] === "track") return "list"
        const known = ["album", "track", "playlist"]
        if (list.every(kind => known.indexOf(kind) < 0)) return "grid"
        return "both"
    }

    function _rowKindOf(list) {
        if (list.length === 1) {
            if (list[0] === "track") return "track"
            if (list[0] === "album") return "release"
            if (list[0] === "playlist") return "playlist"
        }
        return "feed"
    }

    // The first rows of the unfiltered view decide a view that declared no kinds,
    // and the decision is kept.
    function _decide() {
        if (self.plugin === "" || !self.unfiltered || self._declared || self._kept !== "") return
        const found = self._unique(self.sample)
        if (!found.length) return
        SettingsModel.keep(self._shapeKey, found.join(","))
        self._revision++
    }

    function toggle() {
        if (self.shape !== "both") return
        SettingsModel.keep(self._viewKey, self.mode === "list" ? "grid" : "list")
        self._revision++
    }

    onSampleChanged: _decide()
    onPluginChanged: _decide()
    onBaseChanged: _decide()
    onKindsChanged: _decide()
    // A sample read under the other condition says nothing about this one.
    onUnfilteredChanged: self.sample = []
    Component.onCompleted: _decide()
}
