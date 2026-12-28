import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"
import "../Patterns"

// The pieces of collections with made-up ones: a line of the list, a cover,
// the page before there is any, and the questions. What is chosen here acts
// on the listener's library, so the sample has an id that none of theirs has.
TitledFlow {
    id: page
    title: "Collections"
    readonly property var road: ({ id: Number.MAX_SAFE_INTEGER, name: "Road", description: "Long ones, for the car", cover: "", covers: [], count: 7, counted: "7 items", visible: true })
    readonly property var here: ({ id: "local:default", name: "Local library", icon: "" })
    readonly property var items: [
        { id: 1, kind: "album", label: "Album", title: "A record of the road", artist: "Ana", cover: "", year: 1999, tracks: 12, quality: { label: "FLAC", tier: 2 }, source: here, available: true, why: "" },
        { id: 2, kind: "track", label: "Track", title: "A song of the road", artist: "Ana", cover: "", year: 2004, tracks: null, quality: { label: "", tier: 0 }, source: here, available: false, why: "It is no longer in your library" }
    ]

    MixtapeLine { width: Metrics.playlistModalWidth; mixtape: page.road }
    MixtapeLine { width: Metrics.playlistModalWidth; rowIndex: 1; mixtape: ({ name: "Nothing in it", counted: "0 items" }) }
    MixtapeLines { width: Metrics.playlistModalWidth; height: contentHeight; label: "Collections"; model: KeyedModel { items: [page.road] } }
    MixtapeArt {}
    MixtapeSidebarRow { width: Metrics.sidebarWidth; name: "Road"; active: true }
    MixtapeBlock { width: Metrics.sidebarWidth }
    MixtapesEmpty { width: Metrics.playlistModalWidth }
    PillButton { text: "Play next…"; onClicked: menu.show(page.road, 0, height, { first: true, last: false }) }
    MixtapeMenu { id: menu }
    MixtapeEditor { visible: false }
    MixtapeDeletion { visible: false }
    MixtapePickerRow { width: Metrics.playlistModalWidth; fresh: true; name: "New collection" }
    MixtapePickerRow { width: Metrics.playlistModalWidth; name: "Road"; detail: "7 items"; holds: true }
    MixtapePicker { visible: false }
    MixtapeExport { visible: false }
    MixtapeColumns { id: columns; width: wide.width }
    MixtapeSelection { shown: page.items }
    MixtapeModel { id: cards; Component.onCompleted: follow(page.items) }
    MixtapeLook { id: look }
    Column {
        id: wide
        width: Metrics.outputDetailsWidth
        MixtapeTools { width: parent.width; items: page.items; look: look }
        MixtapeRowsHead { width: parent.width; columns: columns }
        MixtapeRow { width: parent.width; columns: columns; number: 1; entry: page.items[0]; foldable: true }
        MixtapeRow { width: parent.width; columns: columns; number: 2; entry: page.items[1] }
        MixtapeCards {
            width: parent.width; height: CardLayout.cardHeight + Metrics.gridGap
            model: cards
            delegate: Item { width: CardLayout.cardWidth; height: CardLayout.cardHeight }
        }
    }
    MixtapeBar { text: "2 selected"; PillButton { kind: "ghost"; text: "Undo" } }
    MixtapeItemMenu { id: itemMenu }
    PillButton { text: "Remove from collection…"; onClicked: itemMenu.show(page.items[0], [1], true, null, 0, height) }
    MixtapeMix { visible: false }
    // Named and not made: these write, or answer what any menu asks.
    Component { MixtapesHost {} }
    Component { MixtapeCoverMaker {} }
    Component { MixtapeCardOver {} }
    Component { MixtapeExpanded {} }
    Component { MixtapeRows {} }
    Component { MixtapeRowsDrag { rows: null } }
    Component { MixtapeSelectionBar {} }
    Component { MixtapeUndoBar {} }
}
