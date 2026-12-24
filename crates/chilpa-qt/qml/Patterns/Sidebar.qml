import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/sources/qml/Components" as Presentation
import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import app.chilpa.slop.lists
import "qrc:/qt/qml/app/chilpa/discovery/qml/Components"
import "qrc:/qt/qml/app/chilpa/controls/qml/Primitives" as Driving
import "qrc:/qt/qml/app/chilpa/playlists/qml/Components" as Lists
import "qrc:/qt/qml/app/chilpa/about/qml/Components" as AboutUi
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"
import "qrc:/qt/qml/app/chilpa/pages/qml/Components"

// The floating left panel (design/02 2): search, the main destinations and
// the playlists. Collapsed, a column of icons.
Rectangle {
    id: side

    // Its column of icons. The frame says so while a drag shows it.
    property var router: null
    property bool refreshPending: false
    readonly property alias queuedSource: tasks.queued
    property var expandedSources: ({})
    property bool collapsed: SettingsModel.sidebarMode === "collapsed"
    // The plugins that asked for an entry of their own, once approved.
    readonly property var sourceView: JSON.parse(Sources.snapshot || "{}")
    readonly property var panels: sourceView.panels || []
    // A plugin with a display is a view of the library, so it goes with the
    // library's own pages. The rest are sources.
    readonly property var views: panels.filter(isView)
    readonly property var streaming: panels.filter(panel => !isView(panel))
    readonly property var downloadPlugins: (sourceView.download_plugins || []).filter(plugin => plugin.access === "sidebar")
    LibraryDestinations { id: destinations; extra: ({ slopLists: Sources.revision >= 0 && SlopLists.available() }) }
    readonly property var localPages: destinations.entries

    Component.onCompleted: refreshSources()
    Timer { interval: Motion.poll; repeat: true; running: side.sourceView.starting === true; onTriggered: side.refreshSources() }
    Connections {
        target: Navigation
        function onPendingChanged() { if (!Navigation.pending) side.refreshSources() }
    }
    // The host is free again each time the catalog finishes asking it.
    Connections { target: Library; function onRemoteRevChanged() { side.refreshSources() } function onRevChanged() { side.refreshSources() } }

    function isView(panel) { return String(Sources.display(panel.id, Sources.revision)) !== "" }
    function panelEntry(p) { return { screen: "source", key: p.id, view: isView(p), glyph: SourceGlyphs.of(p.icon) || Icons[p.icon] || Icons.letterX, family: SourceGlyphs.of(p.icon) ? SourceGlyphs.font : "", image: p.icon_image || "", tint: p.icon_tint || false, text: p.name, music: p.music === true, children: p.children || [] } }
    function refreshSources() {
        if (router?.phase === "acknowledging") { refreshPending = true; return }
        refreshPending = false
        Sources.refresh()
    }
    function deferNavigation(action) { tasks.deferNavigation(action) }
    function openSource(action, id, text) {
        if (String(Sources.display(id, Sources.revision)) !== "") { Presentation.DisplayMode.ask(id, "enter"); return }
        Navigation.goKey("source", id)
        if (!router) return
        deferNavigation(function() { Sources.command(action, id, text); side.refreshPending = false })
    }
    Driving.NavigationTasks {
        id: tasks
        router: side.router
        onPrepared: if (side.refreshPending) side.refreshSources()
    }

    radius: Metrics.radiusPanel
    // Half alpha over the dynamic background, so the field shows through.
    color: Theme.ambient ? Theme.color.ambientSidebar : Theme.color.surfaceSidebar

    Edge {}

    Column {
        anchors.fill: parent
        anchors.topMargin: Metrics.sidebarPadV
        anchors.leftMargin: Metrics.sidebarPadH
        anchors.rightMargin: Metrics.sidebarPadH
        spacing: Metrics.sidebarGap

        // Beside the sidebar, whatever its width (design/02 8).
        SearchBox {
            id: searchBox
            visible: !side.collapsed
            width: parent.width
            active: SettingsModel.sidebarMode !== "closed"
            compact: side.collapsed
            flyoutX: side.width - Metrics.sidebarPadH + Metrics.gap8 // derived: past the sidebar's edge
            flyoutY: -Metrics.sidebarPadV // derived: level with the sidebar's top
            room: side.height
        }

        IconButton {
            visible: side.collapsed
            x: (parent.width - width) / 2 // derived: centered
            tip: I18n.tr("Search", I18n.rev)
            glyph: Icons.search
            onClicked: searchBox.focusSearch()
        }

        Flickable {
            objectName: "sidebarNavigation"
            width: parent.width
            // Reserve two playlist rows below navigation when it grows, and
            // never less than the playlists' head and filter above the
            // bottom padding; the label alone while they are folded.
            height: Math.min(contentHeight, Math.max(0, parent.height - y - (!playlists.item ? 0 : playlists.item.folded ? Metrics.button24 : Math.max(Metrics.navItemHeight * 2, playlists.item.least + Metrics.sidebarPadV)) - Metrics.sidebarGap - (onboarding.visible ? onboarding.height + Metrics.sidebarGap : 0))) // derived: the rows or the label, and their gap
            contentWidth: width
            contentHeight: navigation.height
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ViewportScrollBar { gutter: -Metrics.gap8;}

            Column {
                id: navigation
                width: parent.width

                Repeater {
                    model: side.localPages.concat(side.views.map(side.panelEntry), [Object.assign({ collapsedOnly: true }, destinations.playlists)], side.streaming.map(side.panelEntry))
                        .concat(side.downloadPlugins.map(p => ({ screen: "pluginDownloads", key: p.id, glyph: Icons.download, image: p.icon || "", text: p.name, tint: true, download: true })))

                    Column {
                        id: group
                        required property var modelData
                        required property int index
                        width: parent.width; visible: !group.modelData.collapsedOnly || (side.collapsed && Prefs.playlistsInSidebar && !destinations.playlistsShown) // open, the playlists have their own section

                        Text {
                            visible: group.index === side.localPages.length + side.views.length + 1 && side.streaming.length > 0 && !side.collapsed // derived: after the playlists entry
                            height: visible ? Metrics.navItemHeight : 0
                            x: Metrics.navItemPadding
                            text: I18n.tr("Streaming", I18n.rev)
                            font.pointSize: Type.small; font.weight: Type.semibold
                            color: Theme.color.textTertiary; verticalAlignment: Text.AlignVCenter
                        }
                        Text {
                            visible: group.modelData.download === true && group.index === side.localPages.length + 1 + side.panels.length && !side.collapsed // derived: after the playlists entry
                            height: visible ? Metrics.navItemHeight : 0
                            x: Metrics.navItemPadding
                            text: I18n.tr("Downloads", I18n.rev)
                            font.pointSize: Type.small; font.weight: Type.semibold
                            color: Theme.color.textTertiary; verticalAlignment: Text.AlignVCenter
                        }
                        NavItem {
                            objectName: group.modelData.screen === "deviceSync" ? "deviceNavigation" : group.modelData.key ? "sourceParent" : "navigationParent"
                            width: parent.width
                            expandable: !!group.modelData.key && group.modelData.screen === "source" && !group.modelData.view
                            expanded: side.expandedSources[group.modelData.key] === true
                            onExpansionClicked: { const copy = Object.assign({}, side.expandedSources); copy[group.modelData.key] = !expanded; side.expandedSources = copy }
                            text: group.modelData.text
                            glyph: group.modelData.glyph; iconFamily: group.modelData.family || ""
                            tintIcon: group.modelData.tint || false
                            iconSource: group.modelData.image || ""
                            collapsed: side.collapsed
                            active: (Navigation.screen === group.modelData.screen || ({ conductors: "composers", ensembles: "composers", soloists: "composers", periods: "composers", instruments: "compositions" })[Navigation.screen] === group.modelData.screen) && (!group.modelData.key || Navigation.routeKey === group.modelData.key)
                            onClicked: {
                                if (!group.modelData.key) Navigation.go(group.modelData.screen, 0)
                                else if (group.modelData.download) Navigation.goKey("pluginDownloads", group.modelData.key)
                                else {
                                    // A tree starts over from its root; music opens its own page.
                                    if (!group.modelData.music) side.openSource("home", group.modelData.key, "")
                                    else Navigation.goKey(group.modelData.screen, group.modelData.key)
                                }
                            }
                            onMiddleClicked: group.modelData.key ? clicked() : SettingsModel.middleClickTabs ? Navigation.open(group.modelData.screen, 0) : Navigation.go(group.modelData.screen, 0)
                        }
                        Loader {
                            width: parent.width
                            active: side.expandedSources[group.modelData.key] === true || item !== null
                            visible: !side.collapsed && side.expandedSources[group.modelData.key] === true
                            sourceComponent: Component { SourceNavigationTree {
                                width: parent.width
                                controller: side
                                pluginId: group.modelData.key || ""
                                entries: group.modelData.children || []
                                onEntryClicked: entry => side.openSource("child", group.modelData.key, entry.id)
                            } }
                        }
                    }
                }
            }
        }

        // Whatever height is left, down to the sidebar's bottom padding. Off
        // in Settings it is only room, and nothing is read for it.
        Loader {
            id: playlists
            objectName: "sidebarPlaylistsPlace"
            active: Prefs.playlistsInSidebar
            sourceComponent: Lists.SidebarPlaylists {}
            visible: !side.collapsed
            width: parent.width
            height: Math.max(0, parent.height - y - Metrics.sidebarPadV - (onboarding.visible ? onboarding.height + Metrics.sidebarGap : 0)) // derived: the rest of the column
        }
        AboutUi.OnboardingNotice { id: onboarding; width: parent.width; visible: !side.collapsed && onboarding.shown }
    }
}
