import QtQuick
import QtQuick.Controls.Basic
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"
import "../Theme/MixtapeOrder.js" as MixtapeOrder

// Where "Add to collection…" leads, from any menu: what is about to be
// added, and the collections it can go to or a new one. The one that has all
// of it already asks first, and what could not be saved is said here, with
// what was typed still there.
Modal {
    id: picker
    objectName: "mixtapePicker"
    preferredWidth: Metrics.playlistModalWidth
    // What it waits for or shows; none once it is closed, so that an answer
    // that comes later is nobody's.
    property int request: 0
    // As the bridge gave them: a command takes them as they are.
    property string items: "[]"
    property var offer: null
    // "list", "name" of a new one, "again" for one that has it, or "done".
    property string step: "list"
    property var place: ({})
    property var done: ({})
    property string error
    property bool written: false
    // The line the keys are on. None at first: the Enter that chose the
    // menu's entry chooses nothing here.
    property int current: -1

    readonly property bool refused: !!offer?.error
    readonly property var collections: offer?.collections || []
    readonly property var found: MixtapeOrder.shown(collections, search.text, "custom")
    readonly property bool listing: offer !== null && !refused && step === "list"
    readonly property string what: !offer || refused ? "" : offer.count === 1 && offer.title ? offer.title.replace(/\s+/g, " ")
        : I18n.trCount("{} item", "{} items", offer.count, I18n.rev)

    // It opens with the answer, or without it when that takes long enough to
    // be noticed.
    function wait(asked) {
        begin(asked)
        late.restart()
    }
    function begin(asked) {
        late.stop()
        request = asked
        items = "[]"
        offer = null
        place = ({})
        done = ({})
        error = ""
        written = false
        search.text = ""
        name.text = ""
        list()
    }
    function show(asked, chosen, shown) {
        if (request === 0 || asked !== request) return
        late.stop()
        items = chosen
        offer = JSON.parse(shown)
        reveal()
    }
    function reveal() {
        open()
        list()
    }
    function list() {
        step = "list"
        error = ""
        current = first()
        if (search.visible) search.focusInput(); else pane.forceActiveFocus()
    }
    function choose(at) {
        if (!listing || written) return
        error = ""
        if (at > 0) {
            place = found[at - 1]
            return place.holds ? ask() : add(false)
        }
        step = "name"
        name.text = search.text.trim()
        name.focusInput()
    }
    // Asked over the line that was pressed: the second press of a double
    // click must not be its answer.
    function ask() {
        step = "again"
        settling.restart()
        pane.forceActiveFocus()
    }
    function add(repeats) {
        const did = write('{"do":"add","id":' + place.id + ',"repeats":' + repeats + ',"items":' + items + '}')
        if (!did) return
        // It was put there after the list was read.
        if (did.added === 0 && did.already > 0) { written = false; return ask() }
        finish(did, place.name)
    }
    function create() {
        const named = name.text.trim()
        if (named === "") return
        const did = write('{"do":"create","name":' + JSON.stringify(named) + ',"items":' + items + '}')
        if (did) finish(did, named)
    }
    function write(command) {
        if (written || request === 0) return null
        const did = JSON.parse(Mixtapes.write(command))
        error = did.error
        written = !did.error
        return written ? did : null
    }
    function finish(did, named) {
        if (did.already === 0 && did.left_out === 0) return close()
        done = Object.assign({ name: named }, did)
        step = "done"
        pane.forceActiveFocus()
    }
    function accept() {
        if (step === "name") create()
        else if (step === "done" || refused) close()
        else if (current >= 0) choose(current)
    }
    function move(by) {
        if (!listing) return
        current = Math.max(0, Math.min(found.length, current + by))
        rows.positionViewAtIndex(current, ListView.Contain)
    }
    // The first that what is typed finds, or a new one when it finds none.
    function first() { return search.text.trim() === "" ? -1 : Math.min(1, found.length) }
    onFoundChanged: { current = first(); rows.positionViewAtBeginning() }
    onClosed: begin(0)

    Timer { id: late; interval: Motion.fast; onTriggered: picker.reveal() }
    Timer { id: settling; interval: Qt.styleHints.mouseDoubleClickInterval }

    Column {
        id: pane
        width: parent.width
        spacing: Metrics.gap8
        // The fields let Enter through; a held one is still the press before.
        Keys.onPressed: event => {
            if (event.key === Qt.Key_Down || event.key === Qt.Key_Up) picker.move(event.key === Qt.Key_Down ? 1 : -1)
            else if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter) return
            else if (!event.isAutoRepeat) picker.accept()
            event.accepted = true
        }

        Item {
            width: parent.width
            height: heading.height + Metrics.gap4
            Column {
                id: heading
                width: parent.width - leave.width - Metrics.gap8
                spacing: Metrics.gap2
                Text {
                    visible: picker.what !== ""
                    width: parent.width
                    text: I18n.tr("Add to collection", I18n.rev)
                    elide: Text.ElideRight
                    font.pointSize: Type.small
                    color: Theme.color.textSecondary
                }
                Text {
                    objectName: "mixtapePickerWhat"
                    width: parent.width
                    text: picker.what || I18n.tr("Add to collection", I18n.rev)
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    maximumLineCount: 2
                    elide: Text.ElideRight
                    font.pointSize: Type.titleSmall
                    font.weight: Type.bold
                    color: Theme.color.textPrimary
                }
                Said { objectName: "mixtapePickerArtist"; text: picker.what !== "" && picker.offer.count === 1 ? picker.offer.artist : ""; wrapMode: Text.NoWrap; font.pointSize: Type.small }
            }
            IconButton { id: leave; objectName: "mixtapePickerLeave"; anchors.right: parent.right; glyph: Icons.x; tip: I18n.tr("Close", I18n.rev); onClicked: picker.close() }
        }
        Said {
            objectName: "mixtapePickerLeftOut"
            text: picker.listing && picker.offer.left_out > 0 ? picker.lost(picker.offer.left_out) : ""
            font.pointSize: Type.small
        }
        Said { objectName: "mixtapePickerLoading"; text: picker.offer === null ? I18n.tr("Loading…", I18n.rev) : "" }

        SearchField {
            id: search
            objectName: "mixtapePickerSearch"
            visible: picker.listing && picker.collections.length > 0
            width: parent.width
            placeholder: I18n.tr("Search", I18n.rev)
            onStepped: by => picker.move(by)
            onEscaped: picker.close()
        }
        Item {
            visible: picker.listing
            width: parent.width
            // Of all there are, so that it stays as tall while one types.
            height: Math.min((1 + Math.max(1, picker.collections.length)) * Metrics.deviceRowHeight, Metrics.playlistChoiceList) // derived: a new one and them, or why there are none
            ListView {
                id: rows
                objectName: "mixtapePickerList"
                anchors.fill: parent
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                model: picker.listing ? 1 + picker.found.length : 0
                ScrollBar.vertical: ViewportScrollBar { gutter: -Metrics.gap8 }
                delegate: MixtapePickerRow {
                    required property int index
                    readonly property var collection: index > 0 ? picker.found[index - 1] || ({}) : ({})
                    objectName: "mixtapePickerRow"
                    width: rows.width
                    fresh: index === 0
                    name: fresh ? I18n.tr("New collection", I18n.rev) : collection.name || ""
                    detail: collection.counted || ""
                    own: collection.cover || ""
                    covers: collection.covers || []
                    tint: index
                    holds: collection.holds === true
                    current: index === picker.current
                    onChosen: picker.choose(index)
                }
            }
            Said {
                objectName: "mixtapePickerNone"
                y: Metrics.deviceRowHeight
                height: Metrics.deviceRowHeight
                horizontalAlignment: Text.AlignHCenter
                verticalAlignment: Text.AlignVCenter
                text: picker.found.length > 0 ? "" : picker.collections.length > 0 ? I18n.tr("No results found", I18n.rev) : I18n.tr("No collections yet", I18n.rev)
            }
        }

        Said { visible: name.visible; text: I18n.tr("Name", I18n.rev); font.pointSize: Type.small }
        TextField {
            id: name
            objectName: "mixtapePickerName"
            visible: picker.step === "name"
            width: parent.width
            placeholder: I18n.tr("Name", I18n.rev)
            onTextEdited: picker.error = ""
        }
        Said { objectName: "mixtapePickerQuestion"; text: picker.step === "again" ? I18n.trArgs("Already in “{}”", [picker.place.name], I18n.rev) : ""; color: Theme.color.textPrimary }
        Said { objectName: "mixtapePickerDone"; text: picker.step === "done" ? I18n.trArgs("Added to “{}”", [picker.done.name], I18n.rev) : ""; color: Theme.color.textPrimary }
        Said { objectName: "mixtapePickerAdded"; text: picker.step === "done" ? I18n.trCount("{} item added", "{} items added", picker.done.added, I18n.rev) : "" }
        Said { objectName: "mixtapePickerAlready"; text: picker.done.already > 0 ? I18n.trCount("{} was already there", "{} were already there", picker.done.already, I18n.rev) : "" }
        Said { text: picker.done.left_out > 0 ? picker.lost(picker.done.left_out) : "" }
        Said { objectName: "mixtapePickerError"; text: picker.error || picker.offer?.error || ""; color: Theme.color.statusNegative }

        Flow {
            visible: picker.refused || picker.step !== "list"
            width: parent.width
            topPadding: Metrics.gap8
            spacing: Metrics.gap8
            layoutDirection: Qt.RightToLeft
            PillButton { objectName: "mixtapePickerCreate"; visible: name.visible; kind: "primary"; enabled: name.text.trim() !== ""; text: I18n.tr("Create & Add", I18n.rev); onClicked: picker.create() }
            PillButton { objectName: "mixtapePickerAgain"; visible: picker.step === "again"; kind: "primary"; text: I18n.tr("Add again", I18n.rev); onClicked: if (!settling.running) picker.add(true) }
            PillButton { objectName: "mixtapePickerBack"; visible: name.visible || picker.step === "again"; text: I18n.tr("Cancel", I18n.rev); onClicked: picker.list() }
            PillButton { objectName: "mixtapePickerClose"; visible: picker.refused || picker.step === "done"; kind: "primary"; text: I18n.tr("Close", I18n.rev); onClicked: picker.close() }
        }
    }

    function lost(count) {
        return I18n.trCount("{} will not be added: its source keeps no lasting address for it", "{} will not be added: their sources keep no lasting address for them", count, I18n.rev)
    }
    // A sentence of the picker's, gone while it has nothing to say.
    component Said: Text {
        visible: text !== ""
        width: parent.width
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        elide: Text.ElideRight
        font.pointSize: Type.body
        color: Theme.color.textSecondary
    }
}
