import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.pages
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

Flow {
    id: controls
    required property var about
    required property string source
    property bool busy: false
    property bool silentWork: false
    property bool active: true
    // CollectionViewMode, or null where the page has no list to switch to.
    property var viewMode: null
    signal refreshRequested()
    signal createPlaylistRequested()
    spacing: Metrics.gap8
    function applyField(key, value, excludes) {
        const fields = Object.assign({}, about.filters || {})
        fields[key] = value
        for (const excluded of excludes || []) fields[excluded] = false
        navigate({filters: fields, order: about.order || "added"})
    }
    function navigate(query) {
        const base = about.base_key || source
        const route = NativePages.requestKey(base, JSON.stringify(query))
        if (!route) return
        SettingsModel.keep("ui.source.collection." + base, route)
        Navigation.goKey("source", route)
    }
    KeyedModel { id: fields; items: controls.about.filter_controls || []; keyField: "key" }
    Repeater {
        model: fields
        Loader {
            id: field
            required property var entry
            readonly property var value: (controls.about.filters || {})[entry.key]
            sourceComponent: entry.type === "search" ? search : entry.type === "toggle" ? toggle : choice
            Component {
                id: search
                SearchField {
                    width: Metrics.screenSearch
                    maximumLength: 256
                    placeholder: field.entry.label
                    text: String(field.value || "")
                    onAccepted: controls.applyField(field.entry.key, text, [])
                    onCleared: controls.applyField(field.entry.key, "", [])
                    onEscaped: controls.applyField(field.entry.key, "", [])
                }
            }
            Component {
                id: toggle
                PillButton {
                    text: field.entry.label
                    kind: field.value === true ? "primary" : "secondary"
                    glyph: field.value === true ? Icons.check : ""
                    onClicked: controls.applyField(field.entry.key, field.value !== true, field.entry.excludes)
                }
            }
            Component {
                id: choice
                SortButton {
                    glyph: Icons.filter
                    directed: false
                    value: String(field.value ?? "")
                    options: (field.entry.options || []).map(option => ({value: String(option.value), text: option.label}))
                    onPicked: value => {
                        const option = (field.entry.options || []).find(option => String(option.value) === value)
                        controls.applyField(field.entry.key, value, option?.excludes || field.entry.excludes)
                    }
                }
            }
        }
    }
    PillButton {
        objectName: "collectionRefresh"
        text: I18n.tr("Refresh", I18n.rev)
        glyph: Icons.refresh
        enabled: !controls.busy || controls.silentWork
        onClicked: controls.refreshRequested()
    }
    PillButton {
        visible: controls.about.playlist_edit === true
        text: I18n.tr("New playlist", I18n.rev)
        onClicked: controls.createPlaylistRequested()
    }
    BusyIndicator {
        objectName: "collectionLoadingFeedback"
        width: Metrics.button28; height: width
        visible: controls.busy && !controls.silentWork || controls.about.updating === true
        running: visible && controls.active
    }
    Text {
        visible: controls.about.sync_loaded !== undefined && controls.about.sync_loaded !== null
        text: I18n.trCount("{} item", "{} items", controls.about.sync_loaded || 0, I18n.rev)
        color: Theme.color.textSecondary; font.pointSize: Type.small
    }
    SortButton {
        objectName: "collectionOrder"
        visible: options.length > 0
        directed: false
        value: controls.about.order || "added"
        options: (controls.about.order_options || []).map(option => ({value: option.value, text: option.label}))
        onPicked: value => controls.navigate({filters:controls.about.filters || {},order:value})
    }
    Item {
        visible: !!controls.viewMode && !controls.viewMode.needsSample && controls.viewMode.shape === "both"
        width: views.width; height: Metrics.button30
        SegmentedControl {
            id: views
            objectName: "collectionViewToggle"
            anchors.verticalCenter: parent.verticalCenter
            options: [
                { glyph: Icons.list, tip: I18n.tr("List", I18n.rev) },
                { glyph: Icons.layoutGrid, tip: I18n.tr("Grid", I18n.rev) }
            ]
            current: controls.viewMode?.mode === "list" ? 0 : 1
            onActivated: index => { if (index !== current) controls.viewMode.toggle() }
        }
    }
}
