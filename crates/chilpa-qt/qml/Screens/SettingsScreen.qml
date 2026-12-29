import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
// Qt 6.10 brings a SearchField of its own with QtQuick.Controls; this is the kit's.
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives" as Kit
import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import "qrc:/qt/qml/app/chilpa/player/qml/Patterns"
import app.chilpa.kit
import app.chilpa.sources
import app.chilpa.servers
import app.chilpa.controls
import app.chilpa.about
import "qrc:/qt/qml/app/chilpa/about/qml/Patterns" as AboutPatterns
import "qrc:/qt/qml/app/chilpa/controls/qml/Patterns" as Driving
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns"
import "../Components"
import "../Patterns"
import "qrc:/qt/qml/app/chilpa/sources/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/servers/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/sources/qml/Components/SettingsActions.js" as SettingsActions
import "qrc:/qt/qml/app/chilpa/wizard/qml/Patterns" as WizardPatterns
import "qrc:/qt/qml/app/chilpa/stats/qml/Patterns" as AnalysisUi
import "qrc:/qt/qml/app/chilpa/themes/qml/Patterns" as Themes
import "qrc:/qt/qml/app/chilpa/discovery/qml/Components"
import "qrc:/qt/qml/app/chilpa/metadata/qml/Patterns" as MetadataUi
import "qrc:/qt/qml/app/chilpa/sonic/qml/Patterns" as Sonic
// Settings rows follow the facade schema.
Item {
    id: page
    // The list the user scrolls: the settings, or the plugins', servers' or developer tools' own.
    readonly property var scrollView: section === "plugins" ? pluginManager.item?.scrollView ?? null : sectionPage.item?.scrollView ?? list
    readonly property string scrollScope: section === "plugins" ? pluginManager.item?.section ?? "" : ""
    property Component purchaseCard: null
    property string routeSection: ""
    property bool leaving: false
    readonly property string section: routeSection !== "" ? routeSection : SettingsModel.sections[0]
    onLeavingChanged: if (leaving && Navigation.section !== "sources" && actions.editingServerKey !== "") { Servers.cancel(); actions.editingServerKey = "" }
    // The page stays when its section changes: what was open in the one before leaves with it.
    onSectionChanged: {
        search.text = ""
        if (adding.opened) adding.close()
        if (editing.opened) editing.close()
    }
    property alias focusKey: seeking.key
    property alias focusRow: seeking.row
    function go(setting) { search.text = ""; seeking.go(setting) }
    Driving.SettingsFocus { id: seeking; section: page.section; leaving: page.leaving; viewport: list; model: rows; highlight: flash; onLocated: fade.restart() }
    SettingsPage {
        id: rows
        section: page.section
    }
    Connections { target: I18n; function onRevChanged() { rows.refresh() } }
    Connections { target: Prefs; function onRevChanged() { if (page.visible && page.section === "navigation") rows.refresh() } }
    Driving.AudioSettingsWatch { rows: rows; current: page.visible && !page.leaving && page.section === "audio" }
    Connections { target: Updates; function onSnapshotChanged() { if (page.visible && page.section === "updates") rows.refresh() } }
    MetadataUi.DiscogsSettings { rows: rows; current: page.visible && !page.leaving && page.section === "integrations" }
    Sonic.MoodsSettings { id: moods; rows: rows; current: page.visible && !page.leaving && page.section === "moods" }
    Text {
        id: title
        x: Metrics.contentX
        y: Metrics.contentTop
        text: I18n.tr("Settings", I18n.rev)
        font.pointSize: Type.title
        font.weight: Type.bold
        font.letterSpacing: Type.titleTracking
        color: Theme.color.textPrimary
    }
    Kit.SearchField {
        id: search
        objectName: "settingsSearch"
        x: Metrics.contentX
        anchors.top: title.bottom
        anchors.topMargin: Metrics.section
        width: Metrics.settingsNav
        placeholder: I18n.tr("Search settings", I18n.rev)
        onStepped: (by) => found.step(by)
        onAccepted: found.choose()
    }
    Column {
        id: nav
        x: Metrics.contentX
        anchors.top: search.bottom
        anchors.topMargin: Metrics.gap12
        width: Metrics.settingsNav
        Repeater {
            model: SettingsModel.sections
            NavItem {
                required property int index
                required property string modelData
                readonly property string sectionGlyph: SettingsModel.sectionIcons[index] || ""
                width: nav.width
                text: I18n.tr(SettingsModel.sectionLabels[index], I18n.rev)
                glyph: sectionGlyph.startsWith("lucide:") ? Lucide[sectionGlyph.substring(7)] || "" : Icons[sectionGlyph] || SourceGlyphs.of(sectionGlyph)
                iconFamily: sectionGlyph.startsWith("lucide:") ? Lucide.font : Icons[sectionGlyph] ? "" : SourceGlyphs.font
                active: modelData === page.section
                onClicked: Navigation.openSection(modelData)
            }
        }
        PluginSettingsNavigation { width: nav.width }
    }
    // The settings that say what was typed, as the facade orders them:
    // each with where it lives, and a click, or Enter on the one marked,
    // goes there.
    Driving.SettingsResults {
        id: found
        visible: search.text !== ""
        query: search.text
        anchors.top: title.bottom
        anchors.topMargin: Metrics.section
        anchors.bottom: parent.bottom
        anchors.left: nav.right
        anchors.leftMargin: Metrics.heroGap
        width: page.width - x - Metrics.contentX
        onChosen: setting => page.go(setting)
    }
    ListView {
        id: list
        visible: !["plugins", "sources", "developers"].includes(page.section) && search.text === ""
        anchors.top: title.bottom
        anchors.topMargin: Metrics.section - Metrics.settingsGroup + Metrics.gap12
        anchors.bottom: parent.bottom
        anchors.left: nav.right
        anchors.leftMargin: Metrics.heroGap
        // To the right edge, whatever the window's width: every row's control
        // sits on the right, its label and description on the left.
        width: page.width - x - Metrics.contentX
        clip: true
        model: visible ? rows : null
        bottomMargin: Metrics.contentBottom
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ViewportScrollBar { gutter: Metrics.pageGutter; bottomClearance: Metrics.floatingPlayerClearance }
        delegate: SettingsRow {
            id: settingRow; width: ListView.view.width - Metrics.gap12; page: actions
            pagePicker: settingRow.control === "entries" ? entriesPicker : themePicker
            themeOptions: settingRow.control === "swatches" ? accentPanel : themePanel
            Component { id: themePanel; Themes.ThemeOptionsPanel {} }
            Component { id: accentPanel; Themes.AccentPanel { onCommitted: (hex) => actions.set(settingRow.key, hex) } }
            Component { id: themePicker; Themes.ThemePicker { options: settingRow.options; values: settingRow.optionValues; value: settingRow.value; onPicked: (slug) => actions.set(settingRow.key, slug) } }
            Component { id: entriesPicker; SidebarEntryChoices { width: settingRow.width - Metrics.gap16; value: settingRow.value; onChanged: (value) => actions.set(settingRow.key, value) } }
        }
    }

    // The row a search went to, lit up behind it for a moment.
    Rectangle {
        id: flash
        property Item target: null
        parent: list.contentItem
        z: -1
        y: target ? target.y : 0
        width: list.width
        height: target ? target.height : 0
        radius: Metrics.radiusControl
        color: Theme.color.rowSelected
        opacity: 0
        NumberAnimation on opacity { id: fade; running: false; from: 1; to: 0; duration: Motion.arrival; easing.type: Easing.InQuad }
    }

    // Built when its section is opened, not with every other one.
    Loader {
        id: pluginManager
        active: page.section === "plugins"
        asynchronous: true
        visible: active && search.text === ""
        sourceComponent: PluginManager { purchaseCard: page.purchaseCard }
        anchors.top: title.bottom
        anchors.topMargin: Metrics.section
        anchors.bottom: parent.bottom
        anchors.left: nav.right
        anchors.leftMargin: Metrics.heroGap
        anchors.right: parent.right
        anchors.rightMargin: Metrics.contentX
    }

    Loader {
        id: sectionPage
        active: page.visible && !page.leaving && search.text === "" && ["sources", "developers"].includes(page.section)
        anchors.top: title.bottom
        anchors.topMargin: Metrics.section
        anchors.bottom: parent.bottom
        anchors.left: nav.right
        anchors.leftMargin: Metrics.heroGap
        anchors.right: parent.right
        anchors.rightMargin: Metrics.contentX
        sourceComponent: page.section === "sources" ? musicServers : developerTools
    }
    Component { id: musicServers; MusicServers { model: rows; onAddRequested: adding.open(); onActionRequested: (key, action) => actions.set(key, action) } }
    Component { id: developerTools; AboutPatterns.DeveloperSettings { active: page.visible && !page.leaving && page.section === "developers"; onCastRequested: anchor => casting.show(anchor) } }

    QtObject {
        id: actions
        property string editingServerKey: ""
        function set(key, value) {
            if (key.startsWith("sources.server/") && value === "edit") {
                editingServerKey = key
                editing.show(Number(key.substring("sources.server/".length)))
            } else SettingsActions.set(actions, rows, removing, Servers, I18n, key, value)
            if (key.startsWith("updates.") || key === "integrations.offline") Updates.refresh()
        }
        function press(key) {
            if (key === "updates.check") Updates.check(false)
            else if (key === "updates.changelog") Onboarding.command("whatsNew")
            else if (!storage.press(key) && !moods.press(key)) SettingsActions.press(actions, rows, casting, adding, diagnosis, inventory, Servers, key)
        }
    }

    CastPicker { id: casting }

    ServerWizard {
        id: adding
        onClosed: rows.refresh()
    }
    ServerWizard { id: editing; onClosed: { actions.editingServerKey = ""; rows.refresh() } }

    ServerRemoveDialog { id: removing; onClosed: { actions.editingServerKey = ""; rows.refresh() } }

    WizardPatterns.OutputDiagnosisDialog { id: diagnosis; settingsPage: rows }
    AnalysisUi.AnalysisInventoryDialog { id: inventory }
    StorageSettingsActions { id: storage; rows: rows; current: page.visible && !page.leaving && search.text === "" && page.section === "storage" }

    // A sync moving, a server coming back: its rows follow while shown.
    Timer {
        interval: Motion.refresh
        repeat: true
        running: page.visible && page.Window.visibility !== Window.Minimized && !page.leaving && search.text === "" && (rows.working || page.section === "sources" && actions.editingServerKey === "" && !adding.opened)
        onTriggered: { rows.refresh(); if (page.section === "sources") Sources.refresh() }
    }

    Text {
        visible: rows.pending && page.section !== "developers"
        anchors.left: nav.right
        anchors.leftMargin: Metrics.heroGap
        anchors.top: nav.top
        text: I18n.tr("This section is not built yet.", I18n.rev)
        font.pointSize: Type.body
        color: Theme.color.textSecondary
    }
}
