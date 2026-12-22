import QtQuick
import QtTest
import app.chilpa
import app.chilpa.controls
import "../../qml/Components"
import "../../qml/Patterns"
import "../../qml/Gallery"
import "qrc:/qt/qml/app/chilpa/qml/Components" as Shell

TestCase {
    id: test
    name: "AudioOutputDetails"
    when: windowShown
    visible: true
    width: 1100
    height: 850
    AudioCheck { id: check; width: 650; document: ({canCheck:true,playing:false,busy:false,name:"Fixture DAC"}) }
    SignalSpy { id: commands; target:check; signalName:"command" }
    WindowControls { id: controls; window: test.Window.window }
    Item { id: invoking; objectName: "invokingControl"; activeFocusOnTab: true }
    QtObject { id: owner; property bool visible: true; property int visibility: Window.Windowed }
    Component { id: galleryExample; GalleryAudioOutput {} }
    function test_gallery_states_and_panel_preview_never_request_real_equipment() {
        const gallery = createTemporaryObject(galleryExample,test)
        verify(gallery)
        findChild(gallery,"audioGalleryPreview").clicked()
        const panel = findChild(gallery,"audioOutputPanel")
        tryCompare(panel,"opened",true)
        verify(panel.width >= 740, "the panel is narrower than its content: " + panel.width)
        compare(findChild(panel,"audioOutputScroll").width, panel.width - 40, "the details are cut at the panel edge")
        compare(AudioOutput.commands.length,0)
        verify(!findChild(panel,"audioOutputRefresh").running)
        panel.close()
    }
    function init() {
        AudioOutput.commands = []
        commands.clear()
        check.document = ({canCheck:true,playing:false,busy:false,name:"Fixture DAC",selection:"fixture:target",inspection:{identity:{generation:"revision-1"}}})
    }
    function cleanup() { AudioOutput.shown = false; AudioOutput.watching = false; wait(0) }
    QtObject { id: audioRows; property int refreshes: 0; function refresh() { refreshes++ } }
    Component { id: watchExample; AudioSettingsWatch { rows: audioRows; ownerWindow: owner } }
    function test_the_audio_settings_watch_the_listing_only_while_seen() {
        const watch = createTemporaryObject(watchExample, test, {current: false})
        verify(watch)
        compare(AudioOutput.watching, false)
        const before = audioRows.refreshes
        AudioOutput.outputsListed()
        compare(audioRows.refreshes, before, "rows not shown were rebuilt")
        watch.current = true
        compare(AudioOutput.watching, true)
        AudioOutput.outputsListed()
        compare(audioRows.refreshes, before + 1)
        AudioOutput.outputSelected()
        compare(audioRows.refreshes, before + 2)
        owner.visibility = Window.Minimized
        compare(AudioOutput.watching, false, "a minimized window still watched")
        owner.visibility = Window.Windowed
        compare(AudioOutput.watching, true)
        watch.current = false
        compare(AudioOutput.watching, false, "a page left kept watching")
        watch.current = true
        watch.destroy(); wait(0)
        compare(AudioOutput.watching, false, "a page destroyed while shown kept watching")
    }
    function test_check_is_explicit_and_keeps_the_requested_tuple_and_mode() {
        compare(commands.count,0)
        findChild(check,"audioCheckFormat").picked("s24_in32")
        findChild(check,"audioCheckRate").picked("96000")
        findChild(check,"audioCheckChannels").picked("2")
        findChild(check,"audioCheckMode").picked("true")
        const start = findChild(check,"audioCheckStart")
        start.forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare(commands.count,1)
        const args = commands.signalArguments[0]
        compare(args[0],"check")
        const request = JSON.parse(args[1])
        compare(request.output,"fixture:target"); compare(request.generation,"revision-1")
        compare(request.format.sample_format,"s24_in32")
        compare(request.format.sample_rate_hz,96000)
        compare(request.format.channels,2)
        compare(request.exclusive,true)
    }
    QtObject { id: settingsPage; property var writes: []; function set(key, value) { writes = writes.concat([[key, value]]) } }
    Shell.SettingsRow { id: device; y: 700; width: 600; rowKind: 1; key: "audio.device"; title: "Output device"; description: ""; control: "device"; action: ""; value: "fixture:dac"; options: ["Fixture DAC", "Speakers"]; optionValues: ["fixture:dac", "fixture:speakers"]; marks: ["BP", ""]; page: settingsPage }
    Shell.SettingsRow { id: stack; y: 760; width: 600; rowKind: 1; key: "audio.backend"; title: "Audio stack"; description: ""; control: "select"; action: ""; value: "alsa"; options: ["ALSA"]; optionValues: ["alsa"]; marks: []; page: settingsPage }
    function test_the_output_device_lists_the_outputs_again_beside_its_select() {
        const refresh = findChild(device, "outputsRefresh"), select = findChild(device, "settingSelect.audio.device")
        verify(refresh && refresh.visible && refresh.mapToItem(device, 0, 0).x >= select.mapToItem(device, 0, 0).x + select.width, "no refresh button beside the output device")
        verify(refresh.mapToItem(device, refresh.width, 0).x <= device.width, "the button overflows the row")
        const asked = AudioOutput.refreshes
        mouseClick(refresh)
        compare(AudioOutput.refreshes, asked + 1)
        compare(settingsPage.writes.length, 0, "refreshing chose an output")
        select.picked("fixture:speakers")
        compare(settingsPage.writes[0], ["audio.device", "fixture:speakers"])
        verify(!findChild(stack, "outputsRefresh").visible, "a plain select grew the refresh button")
    }
    function test_an_explicit_output_selection_refreshes_the_existing_player_controls() {
        const reads = Player.switchReads
        const casts = Cast.refreshes
        AudioOutput.outputSelected()
        compare(Player.switchReads,reads + 1)
        compare(Cast.refreshes,casts + 1)
    }
    function test_playback_and_a_running_job_block_another_check() {
        check.document = ({canCheck:true,playing:true,busy:false})
        compare(findChild(check,"audioCheckStart").enabled,false)
        check.document = ({canCheck:true,playing:false,busy:true,checking:true})
        compare(findChild(check,"audioCheckStart").enabled,false)
        const cancel = findChild(check,"audioCheckCancel")
        verify(cancel.visible)
        cancel.clicked()
        compare(commands.signalArguments[0][0],"cancel")
    }
    function test_shared_panel_releases_its_loaded_view_and_stops_polling() {
        AudioOutput.snapshot = JSON.stringify({outputs:[],now:{available:false,summary:"Nothing playing"}})
        AudioOutput.show("now")
        const host = findChild(controls,"audioOutputHost")
        tryVerify(() => host.item !== null)
        tryCompare(host.item,"opened",true)
        compare(host.item.page,"now")
        host.item.close()
        tryCompare(AudioOutput,"shown",false)
        tryCompare(host,"item",null)
        const reads = AudioOutput.reads
        wait(600)
        compare(AudioOutput.reads,reads)
    }
    function test_a_hidden_or_minimized_owner_stops_visible_refresh_and_escape_returns_focus() {
        invoking.forceActiveFocus()
        AudioOutput.show("equipment")
        const host = findChild(controls,"audioOutputHost")
        tryVerify(() => host.item && host.item.opened)
        host.item.ownerWindow = owner
        owner.visible = true; owner.visibility = Window.Windowed
        const timer = findChild(host.item,"audioOutputRefresh")
        tryCompare(timer,"running",true)
        owner.visibility = Window.Minimized
        tryCompare(timer,"running",false)
        const reads = AudioOutput.reads; wait(600); compare(AudioOutput.reads,reads)
        owner.visibility = Window.Windowed; owner.visible = false
        tryCompare(timer,"running",false)
        owner.visible = true; tryCompare(timer,"running",true)
        keyClick(Qt.Key_Escape)
        tryCompare(AudioOutput,"shown",false)
        tryCompare(host,"item",null)
        verify(invoking.activeFocus)
    }
}
