import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"

// Works as Roon lays them out: the work, its composers as links, then its
// date, period, form and instrumentation, and how many recordings the
// library holds. Date and instrumentation take a column only when some work
// of the result has one. Recordings of one work keep their own columns.
Item {
    id: table
    property var entries: []
    property var dataSource: null
    property bool recordings: false
    property var workSelection: ({})
    property var excludedSources: []
    // {date, instrumentation}: whether the result has any value for them.
    property var columns: ({})
    // The page whose margin holds the scrollbar: hover reaches it there.
    property Item scrollbarOverlay: null
    readonly property int total: dataSource ? dataSource.count : entries.length
    property bool ready: true
    readonly property alias scrollView: rows
    readonly property bool counts: width >= Metrics.discoveryTableCountsMin
    readonly property real countWidth: counts ? Metrics.discoveryTableCountWidth + Metrics.gap12 : 0
    readonly property real factWidth: Metrics.discoveryTableCountWidth * 1.5 + Metrics.gap12 // derived: a word such as "Renaissance" beside a count column
    readonly property var factKeys: recordings ? [] : [columns.date ? "date" : "", "period", "form", columns.instrumentation ? "instrumentation" : ""].filter(Boolean)
    readonly property bool facts: counts && width >= Metrics.discoveryTableCountsMin + countWidth + factKeys.length * factWidth
    readonly property int countColumns: recordings ? 3 : 2
    readonly property real inset: Metrics.gap12
    readonly property real coverSize: Metrics.rowRich - Metrics.gap12
    readonly property real arrowWidth: Metrics.iconSm + inset * 2 // derived: icon and two insets
    readonly property real textWidth: Math.max(0, width - arrowWidth - countWidth * countColumns - (facts ? factKeys.length * factWidth : 0))
    readonly property real nameWidth: counts ? textWidth * Metrics.discoveryTableTitleRatio : textWidth
    readonly property real creditWidth: counts ? textWidth - nameWidth : 0
    // The columns after the name.
    function cell(key, title, wide) { return {key:key, title:title, wide:wide, count:wide === countWidth} }
    readonly property var cells: !counts ? [] : recordings
        ? [cell("credit", I18n.tr("Performer", I18n.rev), creditWidth), cell("parts", I18n.tr("Parts", I18n.rev), countWidth), cell("length", I18n.tr("Duration", I18n.rev), countWidth), cell("sources", I18n.tr("Source", I18n.rev), countWidth)]
        : [cell("credit", I18n.tr("Composer", I18n.rev), creditWidth)].concat(facts ? factKeys.map(key => cell(key, factTitle(key), factWidth)) : [])
            .concat([cell("recordings", I18n.tr("Recordings", I18n.rev), countWidth), cell("sources", I18n.tr("Source", I18n.rev), countWidth)])
    signal activated(var entry)
    signal queueRequested(string key, string action, string label)
    function factTitle(key) {
        return key === "date" ? I18n.tr("Date", I18n.rev) : key === "period" ? I18n.tr("Period", I18n.rev)
            : key === "form" ? I18n.tr("Form", I18n.rev) : I18n.tr("Instrumentation", I18n.rev)
    }
    function decoded(row) { try { return JSON.parse(row || "{}") } catch (_) { return {} } }
    function escaped(text) { return String(text).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;") }
    function duration(ms) {
        const seconds = Math.floor((ms || 0) / 1000)
        if (seconds === 0) return ""
        const minutes = Math.floor(seconds / 60)
        const tail = String(seconds % 60).padStart(2, "0")
        return minutes < 60 ? minutes + ":" + tail
                          : Math.floor(minutes / 60) + ":" + String(minutes % 60).padStart(2, "0") + ":" + tail
    }
    function requestVisible() {
        if (!visible || !dataSource || total === 0) return
        // A screen more on each side: rows are there before they come in.
        dataSource.seek(Math.max(0, Math.floor((rows.contentY - rows.height) / Metrics.rowRich)), Math.ceil((rows.contentY + rows.height * 2) / Metrics.rowRich) + 1)
    }
    onTotalChanged: Qt.callLater(requestVisible)
    onVisibleChanged: if (visible) Qt.callLater(requestVisible)

    Row {
        id: header
        width: parent.width; height: Metrics.rowCompact
        Text {
            width: table.nameWidth; height: header.height; verticalAlignment: Text.AlignVCenter
            leftPadding: table.inset * 2 + table.coverSize; rightPadding: table.inset // derived: align after the cover and both insets
            text: table.recordings ? I18n.tr("Recording", I18n.rev) : I18n.tr("Composition", I18n.rev)
            elide: Text.ElideRight; color: Theme.color.textSecondary; font.pointSize: Type.meta; font.weight: Type.semibold
        }
        Repeater {
            model: table.cells
            Text {
                required property var modelData
                required property int index
                width: modelData.wide; height: header.height; verticalAlignment: Text.AlignVCenter
                leftPadding: index === 0 ? table.inset : Metrics.gap4; rightPadding: index === 0 ? table.inset : Metrics.gap4
                horizontalAlignment: modelData.count ? Text.AlignHCenter : Text.AlignLeft
                text: modelData.title; elide: Text.ElideRight; color: Theme.color.textSecondary; font.pointSize: Type.meta; font.weight: Type.semibold
            }
        }
    }
    ListView {
        id: rows
        objectName: "discoveryEntries"
        anchors.left: parent.left; anchors.right: parent.right; anchors.top: header.bottom; anchors.bottom: parent.bottom
        anchors.bottomMargin: Metrics.gap12
        model: table.total; clip: true; reuseItems: true
        cacheBuffer: Metrics.rowRich * 2
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ViewportScrollBar { objectName: "discoveryScrollbar"; gutter: Metrics.pageGutter; overlayParent: table.scrollbarOverlay }
        onContentYChanged: table.requestVisible()
        onHeightChanged: Qt.callLater(table.requestVisible)
        delegate: Button {
            id: row
            required property int index
            readonly property var modelData: table.dataSource ? table.decoded(table.dataSource.entry(index, table.dataSource.revision)) : table.entries[index] || ({})
            // The row that heads the works of a composer, an album or a form.
            readonly property bool group: modelData.kind === "group"
            // Not read yet: only its place is drawn.
            readonly property bool waiting: !modelData.kind
            readonly property bool actionable: !!modelData.kind && !group
            readonly property var composers: modelData.composers || []
            readonly property var performers: modelData.performers || []
            readonly property var structuredCredits: table.recordings ? (modelData.conductors || []).map(name => ({kind: "conductor", name: name}))
                .concat((modelData.ensembles || []).map(name => ({kind: "ensemble", name: name})))
                .concat((modelData.soloists || []).map(name => ({kind: "performer", name: name}))) : []
            property bool namesOpen: false
            readonly property string credit: table.recordings ? modelData.artist || ""
                : composers.join(" · ") || I18n.tr("Composer not tagged", I18n.rev)
            readonly property string length: table.duration(modelData.duration)
            readonly property var sourceList: modelData.sources || []
            readonly property string sources: sourceList.map(source => source.label).join(", ")
            readonly property string quantity: table.recordings
                ? I18n.trCount("{} part", "{} parts", modelData.tracks || 0, I18n.rev)
                : I18n.trCount("{} recording", "{} recordings", modelData.recordings || 0, I18n.rev)
            readonly property string releaseYear: table.recordings && modelData.year > 0 ? String(modelData.year) : ""
            // Facts not shown in a column of their own go to the details line.
            readonly property string folded: table.recordings || table.facts ? ""
                : ["date", "period", "form", "instrumentation"].map(key => (modelData[key] || {}).label || "").filter(Boolean).join(" · ")
            // The rows made ahead of the view draw their covers before they come in.
            readonly property bool inViewport: table.visible && row.y + row.height > rows.contentY - rows.cacheBuffer && row.y < rows.contentY + rows.height + rows.cacheBuffer
            readonly property string title: modelData.name || (!group ? "" : modelData.group === "album" ? I18n.tr("No album tracks", I18n.rev) : modelData.group === "form" ? I18n.tr("Form not known", I18n.rev) : I18n.tr("Composer not tagged", I18n.rev))
            readonly property string groupDetails: group ? [modelData.detail || "", I18n.trCount("{} composition", "{} compositions", modelData.count || 0, I18n.rev)].filter(Boolean).join(" · ") : ""
            function value(key) {
                return key === "sources" ? "" : key === "parts" ? String(modelData.tracks || 0) : key === "length" ? length
                    : key === "recordings" ? String(modelData.recordings || 0) : (modelData[key] || {}).label || ""
            }
            objectName: (group ? "discoveryGroup:" : "discoveryEntry:") + (modelData.name || "")
            enabled: actionable || group && modelData.group !== "form" && !!modelData.name
            width: rows.width; height: Metrics.rowRich; padding: 0
            hoverEnabled: true
            Accessible.name: waiting ? I18n.tr("Loading…", I18n.rev) : title
            Accessible.description: waiting ? "" : group ? groupDetails : [credit, releaseYear, folded, quantity, length, sources,
                table.recordings ? "" : I18n.trCount("{} track", "{} tracks", modelData.tracks || 0, I18n.rev)].filter(Boolean).join(" · ")
            onClicked: table.activated(modelData)
            Keys.onReturnPressed: clicked()
            Keys.onEnterPressed: clicked()
            Keys.onMenuPressed: if (actionable) { const at = row.mapToItem(table, row.width / 2, row.height / 2); contextMenu.show(modelData, table.recordings, table.workSelection, at.x, at.y) }
            Item { anchors.fill: parent; z: 2; TapHandler { acceptedButtons: Qt.RightButton; enabled: row.actionable; onTapped: point => { const at = row.mapToItem(table, point.position.x, point.position.y); contextMenu.show(row.modelData, table.recordings, table.workSelection, at.x, at.y) } } }
            background: Rectangle {
                objectName: "discoveryWorkStripe"
                radius: Metrics.radiusRow
                color: row.down ? Theme.color.stateSelected : row.hovered ? Theme.color.stateHover
                    : row.index % 2 && !row.group ? Theme.color.surfacePanel : "transparent"
                FocusRing { visible: row.activeFocus }
            }
            WorkRowSkeleton { anchors.fill: parent; active: row.waiting; inset: table.inset; coverSize: table.coverSize; nameWidth: table.nameWidth; creditWidth: table.creditWidth }
            contentItem: Row {
                visible: !row.waiting
                Item {
                    width: table.nameWidth
                    height: row.height
                    ArtTile {
                        objectName: "discoveryWorkArt"
                        x: table.inset
                        width: table.coverSize; height: width
                        anchors.verticalCenter: parent.verticalCenter
                        radius: row.group && row.modelData.group === "composer" ? width / 2 : Metrics.radiusRow // derived: a person's picture is a circle
                        source: row.inViewport ? row.modelData.artwork || "" : ""
                        fallbackGlyph: row.group && row.modelData.group === "composer" ? Icons.user : table.recordings || row.group && row.modelData.group !== "form" ? Icons.disc : Icons.music
                    }
                    Column {
                        x: table.inset * 2 + table.coverSize
                        width: Math.max(0, parent.width - x - table.inset)
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: Metrics.gap4
                        Text {
                            objectName: "discoveryWorkTitle"
                            width: parent.width
                            text: row.title; textFormat: Text.PlainText; elide: Text.ElideRight
                            color: Theme.color.textPrimary; font.pointSize: row.group ? Type.bestResult : Type.body; font.weight: row.group ? Type.bold : Type.semibold
                        }
                        Text {
                            objectName: "discoveryWorkDetails"
                            width: parent.width
                            visible: text !== ""
                            text: row.group ? row.groupDetails : [table.counts ? "" : row.credit, row.releaseYear, row.folded, table.counts ? "" : row.sources,
                                !table.counts || !table.recordings ? row.length : "",
                                table.counts ? "" : row.quantity].filter(Boolean).join(" · ")
                            textFormat: Text.PlainText; elide: Text.ElideRight
                            color: Theme.color.textSecondary; font.pointSize: Type.meta
                        }
                    }
                }
                Repeater {
                    model: table.cells
                    Text {
                        required property var modelData
                        required property int index
                        readonly property bool composerLinks: modelData.key === "credit" && !table.recordings && row.composers.length > 0
                        readonly property bool roleLinks: modelData.key === "credit" && table.recordings && row.structuredCredits.length > 0
                        readonly property bool links: composerLinks || roleLinks
                        objectName: "discoveryWorkCell:" + modelData.key
                        width: modelData.wide
                        height: row.height; verticalAlignment: Text.AlignVCenter
                        leftPadding: table.inset; rightPadding: table.inset
                        horizontalAlignment: modelData.count ? Text.AlignHCenter : Text.AlignLeft
                        // Composers and structured recording roles open their own pages.
                        text: row.group ? "" : composerLinks ? row.composers.map((name, at) => "<a href=\"" + at + "\">" + table.escaped(name) + "</a>").join(" / ")
                            : roleLinks ? row.structuredCredits.map((credit, at) => "<a href=\"" + at + "\">" + table.escaped(credit.name) + "</a>").join(" · ")
                            : modelData.key === "credit" ? row.credit : row.value(modelData.key)
                        textFormat: links ? Text.StyledText : Text.PlainText; elide: Text.ElideRight
                        linkColor: hoveredLink !== "" ? Theme.color.accentHover : Theme.color.accent
                        color: Theme.color.textSecondary; font.pointSize: Type.body
                        onLinkActivated: link => {
                            if (composerLinks) table.activated({kind: "composer", name: row.composers[Number(link)] || ""})
                            else if (roleLinks) { const chosen = row.structuredCredits[Number(link)]; if (chosen) table.activated(chosen) }
                        }
                        Row {
                            anchors.centerIn: parent
                            spacing: Metrics.gap4
                            Repeater {
                                model: modelData.key === "sources" ? row.sourceList.slice(0, row.sourceList.length > 4 ? 3 : 4) : []
                                SourceIcon {
                                    required property var modelData
                                    objectName: "discoveryWorkSource"
                                    anchors.verticalCenter: parent.verticalCenter
                                    sourceInfo: modelData
                                }
                            }
                            Text {
                                visible: modelData.key === "sources" && row.sourceList.length > 4
                                anchors.verticalCenter: parent.verticalCenter
                                text: "+" + (row.sourceList.length - 3)
                                font.pointSize: Type.meta; color: Theme.color.textSecondary
                            }
                        }
                        HoverHandler { cursorShape: parent.hoveredLink !== "" ? Qt.PointingHandCursor : Qt.ArrowCursor }
                        // A recording's performers, all of them when the line is cut short.
                        CutNamesTip {
                            names: modelData.key === "credit" && table.recordings ? (row.structuredCredits.length > 0 ? row.structuredCredits.map(credit => credit.name) : row.performers) : []
                            onOpenedChanged: if (modelData.key === "credit") row.namesOpen = opened
                            onChosen: name => {
                                const match = row.structuredCredits.find(credit => credit.name === name)
                                table.activated(match || {kind: "performer", name: name})
                            }
                        }
                    }
                }
                Item {
                    width: table.arrowWidth; height: row.height
                    Icon { anchors.centerIn: parent; visible: row.enabled; glyph: Icons.chevronRight; size: Metrics.iconSm; color: Theme.color.textTertiary }
                }
            }
            ToolTip.visible: hovered && !namesOpen && (modelData.name || "").length > 0
            ToolTip.text: title + "\n" + Accessible.description
        }
    }
    WorkContextMenu {
        id: contextMenu
        objectName: "workContextMenu"
        excludedSources: table.excludedSources
        onOpenRequested: entry => table.activated(entry)
        onQueueRequested: (key, action, label) => table.queueRequested(key, action, label)
    }
}
