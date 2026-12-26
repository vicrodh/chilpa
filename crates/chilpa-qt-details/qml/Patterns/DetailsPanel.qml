import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import app.chilpa.details
import "../Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// Who is in the record on screen, its label and where else it is written
// about: the record of the page in the tab that shows, else the one that
// plays. It exists only while it shows.
Item {
    id: panel

    // The record that plays, zero for none; a station or an episode is none.
    property double playing: 0
    signal closed()

    readonly property var about: JSON.parse(record.document || "{}")
    readonly property var people: about.people || []
    readonly property bool empty: people.length === 0 && !about.label && !(about.sites || []).length

    // A record can also be open by its source's address, as a blocked one is:
    // the card the source has for it.
    readonly property double addressed: {
        const found = Navigation.screen === "source" ? /^(\S+) native:(album:[^|]+)$/.exec(Navigation.routeKey) : null
        return found ? Sources.referenceCard(found[1], found[2]) : 0
    }

    AlbumDetails {
        id: record
        looked: Navigation.screen === "album" ? Details.shown || Navigation.routeId : panel.addressed
        playing: panel.playing
        contentRev: Library.contentRev + I18n.rev
        remoteRev: Library.remoteRev
        onVisited: (url) => Qt.openUrlExternally(url)
    }

    PanelHeader {
        id: head
        width: parent.width
        title: I18n.tr("Details", I18n.rev)
        detail: panel.about.title || ""

        IconButton {
            objectName: "detailsClose"
            tip: I18n.tr("Close", I18n.rev)
            glyph: Icons.x
            size: Metrics.button26
            onClicked: panel.closed()
        }
    }

    // Another record starts at its top. Its answer comes after the panel, and
    // the heading over the first name has no height until then.
    readonly property double shown: about.id || 0
    onShownChanged: Qt.callLater(list.positionViewAtBeginning)

    ListView {
        id: list
        objectName: "detailsList"
        anchors.top: head.bottom
        anchors.bottom: parent.bottom
        width: parent.width
        clip: true
        visible: !panel.empty
        model: panel.people
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ViewportScrollBar { gutter: -Metrics.gap8 }

        header: PanelSection { width: ListView.view.width; visible: panel.people.length > 0; text: I18n.tr("Credits", I18n.rev) }
        delegate: PersonRow {
            required property var modelData
            objectName: "detailsPerson"
            width: ListView.view.width
            person: modelData
            onClicked: Navigation.goKey(person.target, person.key)
        }
        footer: RecordAddresses {
            width: ListView.view.width
            label: panel.about.label || null
            sites: panel.about.sites || []
            onOpened: (target, key) => Navigation.goKey(target, key)
            onVisited: (site) => record.visit(site)
        }
    }

    Text {
        objectName: "detailsEmpty"
        visible: panel.empty && record.document !== ""
        anchors.centerIn: list
        width: list.width - Metrics.gap24
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        text: I18n.tr("No album details to show.", I18n.rev)
        font.pointSize: Type.body
        color: Theme.color.textTertiary
    }
}
