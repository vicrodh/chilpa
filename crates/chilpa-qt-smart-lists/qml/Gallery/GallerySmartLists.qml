import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"
import "../Patterns"
import "../Theme"

// The pieces of a smart playlist with made-up rules: a value of each kind, a
// rule, a group with another inside, the bounds, and a list in the sidebar.
TitledFlow {
    id: gallery
    title: "Smart playlists"
    readonly property var fields: [
        { key: "genre", label: "Genre", names: true, choices: [], operators: [{ key: "is", label: "is", asks: "text" }, { key: "in", label: "is any of", asks: "text_list" }] },
        { key: "year", label: "Year", names: false, choices: [], operators: [{ key: "between", label: "is between", asks: "int_range" }] },
        { key: "quality", label: "Quality", names: false, choices: [{ key: "cd", label: "CD" }, { key: "hires", label: "Hi-Res" }], operators: [{ key: "in", label: "is any of", asks: "choices" }] }
    ]
    readonly property var jazz: ({ kind: "condition", field: "genre", op: "is", value: { type: "text", value: "Jazz" } })
    readonly property var sixties: ({ kind: "condition", field: "year", op: "between", value: { type: "int_range", value: { from: 1960, to: 1969 } } })

    SmartNumberField { base: "length"; value: 210 }
    SmartValueInput { width: SmartTheme.valueWide; asks: "choices"; choices: gallery.fields[2].choices; value: ({ type: "text_list", value: ["hires"] }) }
    SmartRuleRow { width: SmartTheme.editorWide; fields: gallery.fields; rule: gallery.jazz }
    SmartRuleGroup { width: SmartTheme.editorWide; fields: gallery.fields; group: ({ match_mode: "all", rules: [gallery.sixties, { kind: "group", match_mode: "any", rules: [gallery.jazz] }] }) }
    SmartLimitBar { width: SmartTheme.editorWide; sorts: [{ key: "year", label: "Year", asc: "Oldest first", desc: "Newest first" }]; sort: ({ field: "year", direction: "desc" }); limit: ({ kind: { type: "tracks", value: 100 }, max_per_artist: 3 }) }
    SmartListRow { width: Metrics.sidebarWidth; name: "Jazz of the sixties"; active: true }
    SmartListBlock { width: Metrics.sidebarWidth }
    PillButton { text: "Edit rules…"; onClicked: menu.show({ id: 1, name: "Jazz of the sixties", visible: true }, 0, height) }
    SmartListMenu { id: menu }
    SmartPlaylistEditor { visible: false }
    SmartListsHost {}
    WeeklyShelf { width: SmartTheme.editorWide; entry: ({ title: "Playlists of the week" }); card: Component { Item {} } }
}
