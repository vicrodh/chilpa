import QtQuick
import QtTest
import app.chilpa
import app.chilpa.servers
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/servers/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/servers/qml/Components"

// The servers' table, and the wizard that adds and edits one: its kind,
// its connection, the test, its music and a last look. The facade is the
// test double of `Servers`, which writes down what it was asked.
TestCase {
    id: test
    name: "MusicServers"
    when: windowShown
    visible: true
    width: 960
    height: 700
    property int backgroundPresses: 0
    MouseArea { anchors.fill: parent; onClicked: test.backgroundPresses++ }
    property var rows: []
    MusicServers { id: table; width: 650; height: 400; model: rows }
    ListModel { id: facadeRows }
    ServerWizard { id: dialog }
    ServerRemoveDialog { id: removal }
    SignalSpy { id: addSpy; target: table; signalName: "addRequested" }
    SignalSpy { id: actionSpy; target: table; signalName: "actionRequested" }
    readonly property string plexLocation: "http://192.168.0.69:32469/DeviceDescription.xml"
    function init() {
        test.width=960; test.height=700; backgroundPresses=0
        Servers.calls=[]; Servers.refreshes=0; Servers.show({step:"idle"})
        dialog.serverId=-1; dialog.preview=null
        addSpy.clear(); actionSpy.clear(); const fixture=[]
        for (let i=0;i<80;i++) fixture.push({key:"sources.server/"+i,title:"Server "+i,description:"Connection details",action:"Connected",value:JSON.stringify({icon:"navidrome",product:"Navidrome 0.64.2",tracks:i}),options:["Edit…","Disable","Sync now","Remove…"],optionValues:["edit","disable","sync","remove"]})
        rows=fixture
        table.model=rows
        SettingsModel.preferences = ({})
    }
    function test_the_global_offline_folder_can_be_chosen_and_restored() {
        const folder = findChild(table,"globalOfflineFolder")
        verify(folder)
        folder.chosen("file:///tmp/M%C3%BAsica%20offline")
        compare(SettingsModel.kept("offline.folder"),"file:///tmp/M%C3%BAsica%20offline")
        compare(folder.folder,"file:///tmp/M%C3%BAsica%20offline")
        compare(folder.error,"")
        findChild(folder,"defaultFolder").clicked()
        compare(folder.folder,"")
        compare(SettingsModel.kept("offline.folder"),"")
    }
    function cleanup() { findChild(table,"serverPlayback").close(); dialog.close(); removal.close(); tryCompare(dialog,"visible",false); tryCompare(removal,"visible",false) }
    function open() { dialog.open(); tryCompare(dialog,"opened",true); waitForRendering(dialog.contentItem) }
    function field(name) { return findChild(dialog.contentItem,name) }
    function last() { return Servers.calls[Servers.calls.length-1] }
    function press(name) { verify(field(name).enabled, name + " is enabled"); field(name).clicked(); waitForRendering(dialog.contentItem) }
    function choose(kind) {
        mouseClick(field("serverKind_" + kind))
        compare(dialog.chosenKind, kind)
        press("serverContinue")
        compare(last(), ["begin", kind])
        compare(dialog.page, 1)
    }

    function test_facade_roles_hide_group_and_add_rows() {
        facadeRows.clear()
        facadeRows.append({key:"",title:"Servers",description:"",action:"",value:""})
        facadeRows.append({key:"sources.server/7",title:"Fixture",description:"Address",action:"Connected",value:'{"icon":"plex","product":"Plex 1.42","tracks":7}'})
        facadeRows.append({key:"sources.addServer",title:"Add",description:"",action:"",value:""})
        table.model=facadeRows
        const list=findChild(table,"musicServerList")
        tryVerify(()=>list.itemAtIndex(1)!==null)
        compare(list.itemAtIndex(1).name,"Fixture")
        compare(list.itemAtIndex(1).server.tracks,7)
        compare(list.itemAtIndex(0).height,0)
        compare(list.itemAtIndex(2).height,0)
    }
    function test_table_scrolls_and_routes_actions() {
        const list=findChild(table,"musicServerList")
        tryVerify(()=>list.itemAtIndex(0)!==null)
        verify(list.contentHeight>list.height)
        compare(list.itemAtIndex(0).server.product,"Navidrome 0.64.2")
        compare(list.itemAtIndex(0).values[0],"edit")
        const selector=findChild(list.itemAtIndex(0),"serverActions")
        compare(selector.options[0],"Edit…")
        selector.picked("sync")
        compare(actionSpy.signalArguments[0][0],"sources.server/0")
        compare(actionSpy.signalArguments[0][1],"sync")
        mouseClick(findChild(table,"addMusicServer"))
        compare(addSpy.count,1)
        list.positionViewAtEnd()
        tryVerify(()=>list.itemAtIndex(79)!==null)
        verify(list.contentItem.children.length<80)
    }

    // It starts at the kind, fits the window and keeps the background out.
    function test_the_wizard_starts_with_the_kind_and_blocks_the_background() {
        open()
        compare(dialog.page, 0)
        verify(dialog.width<=test.width && dialog.height<=test.height)
        verify(field("serverFormViewport").height>0)
        verify(!field("serverContinue").enabled, "a kind first")
        compare(field("serverContinue").glyph, Lucide.circleArrowRight, "Next carries its arrow")
        verify(field("serverContinue").glyphAfter)
        for (const kind of ["jellyfin", "subsonic", "plex", "dlna"]) verify(field("serverKind_" + kind) !== null, kind)
        compare(findChild(field("serverKind_dlna"), "serverKindIcon").sourceInfo.icon, "dlna", "the source icon of its kind")
        mouseClick(dialog.contentItem,dialog.contentItem.width-5,5)
        compare(backgroundPresses,0)
        choose("jellyfin")
        compare(field("serverContinue").glyph, "", "testing the connection is no step on")
        compare(field("serverBack").glyph, Lucide.circleArrowLeft)
        press("serverBack")
        compare(dialog.page, 0)
        compare(last(), ["cancel"], "back to the kinds starts over")
        mouseClick(test,955,695)
        compare(backgroundPresses,0)
    }

    // A server that signs in is tested with what was typed: its address,
    // then its sign-in, then its libraries; the result says what answered.
    function test_a_server_that_signs_in_is_tested_then_its_libraries_chosen() {
        open(); choose("jellyfin")
        verify(!field("serverContinue").enabled, "an address and a user first")
        field("serverAddress").text="http://jf.lan:8096"
        field("serverUser").text="fixture-user"
        field("serverSecret").text="fixture-secret"
        press("serverContinue")
        compare(last(), ["address","http://jf.lan:8096"])
        compare(dialog.page, 2)
        Servers.show({step:"signin",kind:"jellyfin",busy:false,quickConnect:false})
        tryVerify(() => JSON.stringify(last()) === JSON.stringify(["signIn","fixture-user","fixture-secret",false]),1000,"signed in with what was typed, once")
        Servers.show({step:"libraries",kind:"jellyfin",label:"Living room",product:"Jellyfin 10.10.7",address:"http://jf.lan:8096",
            choices:[{id:"music",name:"Music",detail:""},{id:"books",name:"Audiobooks",detail:""}]})
        tryCompare(dialog, "connected", true)
        compare(field("serverResult").text, "Connected to Living room")
        compare(field("serverAdvice").text, "It offers 2 music libraries.")
        press("serverContinue")
        compare(dialog.page, 3)
        compare(dialog.chosen, ["music","books"], "every library, to begin with")
        field("serverLibrary_1").clicked()
        compare(dialog.chosen, ["music"])
        press("serverContinue")
        compare(dialog.page, 4)
        compare(field("serverLabel").text, "Living room", "the name the server gave itself")
        // Before it is added, the last look says how the first import goes.
        const note = field("serverNote")
        verify(note.visible, "a first import is explained before it starts")
        compare(note.variant, "info")
        compare(note.title, "Albums appear as they are read")
        verify(note.body.indexOf("first music source") > 0 && note.body.indexOf("plays meanwhile") > 0, note.body)
        press("serverContinue")
        compare(last()[0], "finish")
        compare(last()[1], {label:"Living room",libraries:["music"],offlineFolder:""})
        Servers.show({step:"done",kind:"jellyfin",product:"Living room"})
        tryCompare(dialog, "done", true)
        compare(field("serverContinue").text, "Close")
        compare(field("serverContinue").glyph, "")
        verify(field("serverAdded").visible)
        verify(!field("serverNote").visible, "once added it says so instead")
    }

    // A failed test says what the server answered and what to do, and tries
    // again from there.
    function test_a_failed_test_says_what_to_do_and_tries_again() {
        open(); choose("subsonic")
        field("serverAddress").text="music.lan:4533"
        field("serverUser").text="lab"
        press("serverContinue")
        Servers.show({step:"address",kind:"subsonic",busy:false,error:"that address does not answer like a Subsonic server (HTTP 404)"})
        tryCompare(dialog, "failed", true)
        compare(field("serverResult").text, "That address does not answer like a Subsonic server (HTTP 404)")
        verify(field("serverAdvice").text.indexOf("Check the address") === 0, field("serverAdvice").text)
        compare(field("serverContinue").text, "Try again")
        press("serverContinue")
        compare(last(), ["address","music.lan:4533"])
        // An API key on a server that takes none is said before anything goes out.
        press("serverBack")
        field("serverUseKey").clicked()
        field("serverSecret").text="key"
        press("serverContinue")
        const before = Servers.calls.length
        Servers.show({step:"signin",kind:"subsonic",busy:false,apiKey:false})
        tryCompare(dialog, "failed", true)
        compare(Servers.calls.length, before, "nothing sent")
        verify(field("serverResult").text.indexOf("does not take an API key") > 0)
    }
    // #79: with an API key the user is optional and goes with the key; a password typed before never goes as one.
    function test_an_api_key_goes_with_the_user_typed_beside_it() {
        open(); choose("subsonic"); field("serverAddress").text="http://koel.lan"; field("serverUser").text="me"; field("serverSecret").text="password"
        field("serverUseKey").clicked(); waitForRendering(dialog.contentItem); compare(field("serverSecret").text, "", "a password typed before is not a key")
        verify(field("serverUser").visible && field("serverUser").placeholder === "User (optional)" && !field("serverContinue").enabled, "the user stays, optional; the key is asked")
        field("serverSecret").text="k3y"; press("serverContinue"); Servers.show({step:"signin",kind:"subsonic",busy:false,apiKey:true})
        tryVerify(() => JSON.stringify(last()) === JSON.stringify(["signIn","me","k3y",true]),1000,"the key goes with the user typed, once")
    }
    // #79: some Subsonic servers check an app password and find the account
    // by its email; the fields say so, each in its own mode.
    function test_an_address_away_from_home_and_a_proxy_s_headers_go_before_the_address() {
        open(); choose("subsonic")
        verify(field("serverAway").visible && field("serverHeaders").visible)
        field("serverAddress").text="http://192.168.1.20:4533"
        field("serverAway").text="https://music.example.org"
        press("serverAddHeader"); press("serverAddHeader")
        compare(field("serverHeaders").rows.length, 2)
        const typed = (name, text) => { field(name).text = text; field(name).textEdited() }
        typed("serverHeaderName_0", "CF-Access-Client-Id"); typed("serverHeaderValue_0", "id.access")
        typed("serverHeaderName_1", "X-Gone"); typed("serverHeaderValue_1", "soon")
        verify(field("serverHeaderValue_0").secret, "a value is typed hidden, as a sign-in is")
        press("serverTakeOutHeader_1")
        compare(field("serverHeaders").rows, [{name:"CF-Access-Client-Id",value:"id.access"}], "the other row keeps what it holds")
        field("serverUser").text="lab"
        field("serverSecret").text="pw"
        press("serverContinue")
        compare(Servers.calls[Servers.calls.length-2], ["extras","https://music.example.org",[{name:"CF-Access-Client-Id",value:"id.access"}]])
        compare(last(), ["address","http://192.168.1.20:4533"])

        Servers.extrasTaken = false
        dialog.back(); Servers.calls = []
        press("serverContinue")
        compare(last()[0], "extras", "refused, the address is not tried")
        Servers.extrasTaken = true
    }
    function test_a_media_server_has_one_address_and_no_proxy() {
        open(); choose("dlna")
        verify(!field("serverAway").visible && !field("serverHeaders").visible)
    }
    function test_a_subsonic_sign_in_says_what_its_fields_may_want() {
        open(); choose("subsonic")
        const secretHelp = field("serverSecretHelp"), userHelp = field("serverUserHelp")
        verify(secretHelp.visible && !userHelp.visible, "a password: its help, under it")
        compare(secretHelp.text, "Some servers want an app password or API key here instead of your account password, and your email as the user.")
        verify(secretHelp.mapToItem(null, 0, 0).y > field("serverSecret").mapToItem(null, 0, 0).y, "under the password")
        field("serverUseKey").clicked(); waitForRendering(dialog.contentItem)
        verify(userHelp.visible && !secretHelp.visible, "a key: the note is the user's")
        compare(userHelp.text, "The name or email the server knows your account by.")
        verify(userHelp.mapToItem(null, 0, 0).y > field("serverUser").mapToItem(null, 0, 0).y
            && userHelp.mapToItem(null, 0, 0).y < field("serverSecret").mapToItem(null, 0, 0).y, "between the user and the key")
        press("serverBack"); choose("jellyfin")
        verify(!field("serverSecretHelp").visible && !field("serverUserHelp").visible, "Jellyfin takes the account's own password")
    }

    // A Jellyfin server that answered a search is chosen into the address,
    // and still asks who signs in; none answering says nothing.
    function test_a_jellyfin_server_found_on_this_network_fills_the_address() {
        open(); choose("jellyfin")
        Servers.show({step:"address",kind:"jellyfin",searching:false,choices:[]})
        waitForRendering(dialog.contentItem)
        compare(field("serverSearchAgain").text, "Search this network")
        verify(!field("serverNoneAnswered").visible, "a Jellyfin server is usually typed")
        press("serverSearchAgain")
        compare(last(), ["begin","search"])
        Servers.show({step:"address",kind:"jellyfin",searching:false,
            choices:[{id:"http://192.168.0.69:8096",name:"Lab",detail:"http://192.168.0.69:8096"}]})
        waitForRendering(dialog.contentItem)
        compare(field("serverSearchAgain").text, "Search again")
        mouseClick(field("serverFound_0"))
        compare(field("serverAddress").text, "http://192.168.0.69:8096")
        verify(field("serverUser").visible, "found is where it is, not who signs in")
    }

    // A media server is chosen from a search or typed, then its folders are
    // opened level by level and the ones that hold the music chosen.
    function test_a_media_server_is_found_and_its_music_folder_chosen_across_levels() {
        open(); choose("dlna")
        Servers.show({step:"address",kind:"dlna",searching:false,choices:[{id:test.plexLocation,name:"Plex Media Server: Lab",detail:"Plex Media Server 1.43.5"}]})
        verify(field("serverUser") === null || !field("serverUser").visible, "nothing to sign in to")
        press("serverSearchAgain")
        compare(last(), ["begin","search"])
        waitForRendering(dialog.contentItem)
        mouseClick(field("serverFound_0"))
        compare(field("serverAddress").text, test.plexLocation)
        press("serverContinue")
        compare(last(), ["address",test.plexLocation])
        Servers.show({step:"libraries",kind:"dlna",label:"Plex Media Server: Lab",address:test.plexLocation,crumbs:[{id:"0",name:""}],
            choices:[{id:"music",name:"Music",detail:""},{id:"video",name:"Video",detail:""}]})
        tryCompare(dialog, "connected", true)
        verify(field("serverAdvice").text.indexOf("It shows 2 folders at its top") === 0)
        press("serverContinue")
        compare(dialog.page, 3)
        verify(!field("serverContinue").enabled, "a folder first")
        press("serverOpenFolder_0")
        compare(last(), ["pick","music"])
        Servers.show({step:"libraries",kind:"dlna",address:test.plexLocation,crumbs:[{id:"0",name:""},{id:"music",name:"Music"}],
            choices:[{id:"byfolder",name:"By Folder",detail:""},{id:"byalbum",name:"By Album",detail:""}],views:true})
        verify(field("serverChosen").visible, "what comes in is kept in sight")
        compare(field("serverChosenTitle").text, "Nothing chosen yet. Choose at least one folder.")
        field("serverChooseFolder_0").clicked()
        compare(dialog.chosen, ["byfolder"])
        compare(dialog.names.byfolder, "Music › By Folder", "named by the way down to it")
        tryCompare(field("serverChosenTitle"), "text", "1 folder comes in:")
        const viewport = field("serverFormViewport"), tray = field("serverChosen")
        verify(viewport.mapToItem(null, 0, viewport.height).y <= tray.mapToItem(null, 0, 0).y, "the folders scroll above it, never under it")
        verify(!field("serverNote").visible, "one view is read once")
        field("serverChooseFolder_1").clicked()
        tryVerify(()=>field("serverNote").visible, 1000, "two views of one library read the same songs twice")
        compare(field("serverNote").title, "Several views of one library")
        compare(dialog.chosen, ["byfolder","byalbum"], "advised, not changed")
        field("serverChooseFolder_1").clicked()
        tryVerify(()=>!field("serverNote").visible)
        press("serverCrumb_0")
        compare(last(), ["pick","0"], "back up to the top")
        press("serverContinue")
        verify(field("serverNote").visible, "a media server's first import is explained too")
        press("serverContinue")
        compare(last()[1], {label:"Plex Media Server: Lab",libraries:["byfolder"],offlineFolder:""})
    }

    // A folder with no songs is shown, greyed, with why, and cannot be
    // chosen or opened; the server's quality is offered in its own words,
    // and changed only by Apply.
    function test_a_folder_without_songs_is_shown_but_not_chosen() {
        open(); choose("dlna")
        const why = "No songs in it: it holds other things, such as the server's own settings"
        Servers.show({step:"libraries",kind:"dlna",address:test.plexLocation,crumbs:[{id:"0",name:""},{id:"top",name:"Music"}],
            choices:[{id:"music",name:"Music",detail:""},{id:"prefs",name:"Preferences",detail:why}],
            noMusic:[{id:"prefs",why:why}],
            settings:[{id:"rate",title:"Music bitrate: 64 kbps",values:[{id:"r64",title:"64 kbps"},{id:"r320",title:"320 kbps"}]}]})
        dialog.page = 3
        waitForRendering(dialog.contentItem)
        const prefs = field("serverChooseFolder_1")
        verify(!prefs.enabled, "it cannot be chosen")
        verify(prefs.text.indexOf(why) > 0, prefs.text)
        verify(!field("serverOpenFolder_1").enabled, "nor opened")
        prefs.clicked()
        compare(dialog.chosen, [], "a click does nothing")
        verify(field("serverOnlyMusic").visible)
        compare(field("serverOnlyMusic").text, "Only Music holds songs at this level.")
        verify(field("serverSettings").visible)
        compare(field("serverSettingsNow").text, "Music bitrate: 64 kbps", "folded, it says what the server sends now")
        verify(!field("serverSettingValue_0").visible, "optional, and folded until opened")
        field("serverSettingsToggle").clicked()
        tryVerify(()=>field("serverSettingValue_0").visible)
        verify(!field("serverSettingApply_0").enabled, "nothing to apply before a value is picked")
        field("serverSettingValue_0").picked("r320")
        verify(field("serverSettingApply_0").enabled)
        field("serverSettingApply_0").clicked()
        compare(last(), ["begin", "choose/r320"], "one click, a value the server offers")
        // A folder chosen before that holds no songs is said.
        dialog.chosen = ["prefs"]
        tryVerify(()=>field("serverNote").visible)
        compare(field("serverNote").title, "A chosen folder holds no songs")
        compare(field("serverNote").variant, "warning")
    }

    // A container that holds several views of one library is pointed out
    // under the choice, which stays as it was made.
    function test_a_folder_that_holds_views_is_pointed_out_and_the_choice_kept() {
        open(); choose("dlna")
        Servers.show({step:"libraries",kind:"dlna",address:test.plexLocation,crumbs:[{id:"0",name:""},{id:"top",name:"Music"}],
            choices:[{id:"section",name:"Music",detail:""},{id:"shared",name:"Shared Music",detail:""}],viewRoots:["section"]})
        dialog.page = 3
        waitForRendering(dialog.contentItem)
        verify(!field("serverNote").visible)
        field("serverChooseFolder_0").clicked()
        compare(dialog.chosen, ["section"], "the choice is kept")
        tryVerify(()=>field("serverNote").visible)
        compare(field("serverNote").title, "Several views of one library")
        verify(field("serverNote").body.indexOf("we suggest By Folder") > 0, field("serverNote").body)
        field("serverChooseFolder_1").clicked()
        verify(field("serverNote").visible, "still there while it is chosen")
        field("serverChooseFolder_0").clicked()
        tryVerify(()=>!field("serverNote").visible)
    }

    // Editing starts at the connection with the saved sign-in, and the
    // address goes to the server as typed.
    function test_editing_starts_at_its_connection_and_keeps_its_sign_in() {
        dialog.show(42); tryCompare(dialog,"opened",true); waitForRendering(dialog.contentItem)
        compare(Servers.calls[0],["begin","edit/42"])
        compare(dialog.page, 1)
        verify(!field("serverBack").visible, "its kind is fixed")
        compare(field("serverAddress").text,"http://music.local")
        verify(!field("serverUser").visible, "the saved sign-in stays")
        field("serverAddress").text="http://updated.local"
        press("serverContinue")
        compare(last(),["address","http://updated.local"])
        mouseClick(test,955,695)
        compare(backgroundPresses,0)
    }
    function test_long_libraries_scroll_and_save_selection() {
        dialog.show(7); tryCompare(dialog,"opened",true)
        const choices=[]
        for (let i=0;i<40;i++) choices.push({id:"lib"+i,name:"Library "+i,detail:""})
        Servers.show({step:"libraries",kind:"jellyfin",label:"Saved server",address:"http://music.local",choices:choices,editing:true})
        dialog.page = 3; dialog.chosen = ["lib2"]
        tryVerify(()=>field("serverFormViewport").contentHeight>field("serverFormViewport").height)
        test.height=420
        tryVerify(()=>dialog.height<=test.height)
        verify(field("serverFormViewport").height>0)
        press("serverContinue")
        verify(!field("serverNote").visible, "an edit is not a first import")
        press("serverContinue")
        compare(last()[0],"finish")
        compare(last()[1],{label:"Saved server",libraries:["lib2"],offlineFolder:""})
        Servers.show({step:"done",kind:"jellyfin",product:"Saved server"})
        tryCompare(dialog,"visible",false, 2000, "an edit that was saved closes")
    }
    // #79: a server that takes the password itself over plain http offers
    // "Send the password only on this network", on to begin with, and says
    // when no network is known for it yet; one signed in to by token never
    // shows it.
    function test_the_network_switch_shows_only_for_a_password_kept_as_itself() {
        dialog.show(7); tryCompare(dialog,"opened",true)
        const shown = {step:"libraries",kind:"subsonic",label:"Saved server",address:"http://192.168.0.69:4533",
            choices:[{id:"music",name:"Music",detail:""}],editing:true}
        Servers.show(shown)
        dialog.page = 4; dialog.chosen = ["music"]; waitForRendering(dialog.contentItem)
        verify(!field("serverPasswordNetwork").visible, "a token server never shows it")
        press("serverContinue")
        compare(last()[1],{label:"Saved server",libraries:["music"],offlineFolder:""}, "nor sends it")
        Servers.show(Object.assign({}, shown, {passwordItself:true,passwordThisNetwork:true,passwordNetworks:0}))
        waitForRendering(dialog.contentItem)
        verify(field("serverPasswordNetwork").visible)
        const toggle = field("serverPasswordThisNetwork")
        verify(toggle.checked, "on to begin with")
        verify(field("serverPasswordNoNetwork").visible, "with no network known, it says the password will not go")
        Servers.show(Object.assign({}, shown, {passwordItself:true,passwordThisNetwork:true,passwordNetworks:1}))
        waitForRendering(dialog.contentItem)
        verify(!field("serverPasswordNoNetwork").visible)
        toggle.toggled(false)
        verify(!toggle.checked)
        press("serverContinue")
        compare(last()[1],{label:"Saved server",libraries:["music"],offlineFolder:"",passwordThisNetwork:false})
        // Other networks are forgotten only when there are some.
        toggle.toggled(true)
        verify(!field("serverForgetNetworks").visible, "one network, nothing else to forget")
        Servers.show(Object.assign({}, shown, {passwordItself:true,passwordThisNetwork:true,passwordNetworks:3}))
        waitForRendering(dialog.contentItem)
        verify(field("serverForgetNetworks").visible)
        field("serverForgetNetworks").clicked()
        compare(last(), ["begin","forget"])
    }
    // #79: a server that reads only the password itself is asked about
    // before it goes: where, how, and on which networks. Nothing is sent
    // until the user says so, and not where the network cannot be told.
    function test_the_password_itself_goes_only_once_the_user_says_so() {
        open(); choose("subsonic")
        field("serverAddress").text="http://192.168.0.69:4533"; field("serverUser").text="lab"; field("serverSecret").text="lab-password"
        press("serverContinue")
        const asked = {step:"password",kind:"subsonic",busy:false,address:"http://192.168.0.69:4533",passwordItself:true,passwordThisNetwork:true,passwordNetworks:0}
        Servers.show(asked)
        tryCompare(dialog, "asking", true)
        verify(field("serverPasswordAsked").visible)
        compare(field("serverPasswordAsked").text, "This server reads only the password itself.")
        verify(field("serverPasswordWhere").text.indexOf("http://192.168.0.69:4533") > 0 && field("serverPasswordWhere").text.indexOf("only if this is your own network") > 0, field("serverPasswordWhere").text)
        verify(field("serverPasswordNetworkSaid").text.indexOf("café") > 0, "adding this network says what a café could do")
        const sent = Servers.calls.length
        compare(field("serverContinue").text, "Send the password")
        verify(field("serverContinue").enabled)
        compare(Servers.calls.length, sent, "nothing went by itself")
        // A network that cannot be told: it does not go while the switch is on.
        Servers.show(Object.assign({}, asked, {networkUnknown:"this computer's network cannot be told"}))
        waitForRendering(dialog.contentItem)
        verify(!field("serverContinue").enabled, "held while the switch is on")
        field("serverPasswordOnlyHere").toggled(false)
        verify(field("serverContinue").enabled, "with the switch off it may go")
        press("serverContinue")
        compare(last(), ["sendPassword","lab","lab-password",false])
        // A server kept with a token says it no longer takes one, and what
        // that can mean.
        Servers.show(Object.assign({}, asked, {tokenKept:true,networkKnown:true}))
        waitForRendering(dialog.contentItem)
        compare(field("serverPasswordAsked").text, "This server no longer accepts the token sign-in.")
        verify(field("serverPasswordTokenBefore").visible && field("serverPasswordTokenBefore").text.indexOf("posing as yours") > 0, field("serverPasswordTokenBefore").text)
        verify(field("serverContinue").enabled, "from a network it was signed in from, it may go")
        // From one it never was, it does not go, whatever the switch says.
        Servers.show(Object.assign({}, asked, {tokenKept:true,networkKnown:false}))
        waitForRendering(dialog.contentItem)
        verify(field("serverPasswordWhere").text.indexOf("remove it and add it again") > 0, field("serverPasswordWhere").text)
        verify(!field("serverPasswordOnlyHere").visible, "no switch to turn")
        verify(!field("serverContinue").enabled, "nothing to send")
    }
    // #79: where this computer cannot tell its network (macOS, Windows),
    // neither switch nor what it says is shown: the password itself goes
    // over https or inside the LAN, and a server kept with a token is
    // warned about, then may get it.
    function test_where_the_network_cannot_be_read_no_switch_is_shown() {
        open(); choose("subsonic")
        field("serverAddress").text="http://192.168.0.69:4533"; field("serverUser").text="lab"; field("serverSecret").text="lab-password"
        press("serverContinue")
        const asked = {step:"password",kind:"subsonic",busy:false,address:"http://192.168.0.69:4533",networkReadable:false}
        Servers.show(asked)
        tryCompare(dialog, "asking", true)
        verify(!field("serverPasswordOnlyHere").visible, "no switch")
        verify(!field("serverPasswordNetworkSaid").visible, "nor what it says")
        verify(field("serverContinue").enabled)
        Servers.show(Object.assign({}, asked, {tokenKept:true,networkKnown:false}))
        waitForRendering(dialog.contentItem)
        verify(field("serverPasswordTokenBefore").visible, "warned")
        verify(field("serverPasswordWhere").text.indexOf("only if this is your own network") > 0, field("serverPasswordWhere").text)
        press("serverContinue")
        compare(last(), ["sendPassword","lab","lab-password",true])
        Servers.show({step:"libraries",kind:"subsonic",label:"Lab",address:"http://192.168.0.69:4533",choices:[{id:"music",name:"Music",detail:""}],
            passwordItself:true,passwordThisNetwork:true,passwordNetworks:3,networkReadable:false})
        dialog.page = 4; dialog.chosen = ["music"]; waitForRendering(dialog.contentItem)
        verify(!field("serverPasswordNetwork").visible && !field("serverForgetNetworks").visible, "nor on the last step")
    }
    // #79: an edit that moves a server whose sign-in sends the password
    // itself asks for that sign-in again, and never signs in with the
    // fields it hid; Save at another address says the same.
    function test_an_edit_that_moves_a_password_kept_as_itself_asks_for_the_sign_in_again() {
        dialog.show(7); tryCompare(dialog,"opened",true); waitForRendering(dialog.contentItem)
        const kept = {step:"address",kind:"subsonic",label:"Lab",address:"http://192.168.0.69:4533",editing:true}
        Servers.show(kept)
        verify(!field("serverUser").visible, "the saved sign-in stays")
        field("serverAddress").text="http://192.168.0.70:4533"
        press("serverContinue")
        compare(last(),["address","http://192.168.0.70:4533"])
        const moved = Object.assign({}, kept, {step:"signin",busy:false,address:"http://192.168.0.70:4533"})
        Servers.show(Object.assign({}, moved, {signInMoved:true}))
        tryCompare(dialog, "page", 1)
        verify(field("serverChangeSignIn").checked && field("serverUser").visible && field("serverSecret").visible, "the sign-in is asked for")
        verify(field("serverSignInMoved").visible)
        compare(field("serverSignInMoved").text, "The address changed, so sign in again.")
        verify(!Servers.calls.some(call => call[0] === "signIn"), "nothing was signed in with")
        field("serverUser").text="lab"; field("serverSecret").text="lab-password"
        press("serverContinue")
        compare(Servers.calls.slice(-3), [["begin","reauth"],["extras","",[]],["address","http://192.168.0.70:4533"]])
        Servers.show(Object.assign({}, moved, {busy:true}))
        Servers.show(moved)
        tryCompare(dialog, "sentSignIn", true)
        compare(last(), ["signIn","lab","lab-password",false])
        dialog.pages.connect.changeSignIn = false
        Servers.show(Object.assign({}, moved, {step:"libraries",choices:[{id:"music",name:"Music",detail:""}]}))
        dialog.page = 4; dialog.chosen = ["music"]; waitForRendering(dialog.contentItem)
        press("serverContinue")
        compare(last()[0], "finish")
        Servers.show(Object.assign({}, moved, {signInMoved:true,error:"The address changed, so sign in again."}))
        tryCompare(dialog, "page", 1)
        verify(field("serverChangeSignIn").checked && field("serverSignInMoved").visible)
    }
    // Removing a server keeps its dialog, covered and unanswerable, until
    // the removal ends; a failure stays readable, and success closes it.
    function test_removing_a_server_keeps_the_dialog_until_it_ends() {
        removal.serverId = 7
        removal.message = Servers.removal(7)
        removal.open(); tryCompare(removal, "opened", true)
        const find = name => findChild(removal.contentItem, name)
        compare(find("serverRemoveTitle").text, "Remove Lab?")
        const facts = find("serverRemoveFacts").text
        verify(facts.indexOf("12") >= 0 && facts.indexOf("826 albums") >= 0 && facts.indexOf("not touched") > 0, facts)
        verify(facts.indexOf("rating") < 0 && facts.indexOf("Your 3 plays of them are removed too.") >= 0, "no word of stars: " + facts)
        verify(facts.indexOf("collection") < 0, "nothing of it in a collection, nothing said: " + facts)
        const said = removal.message
        const collected = n => { removal.message = JSON.stringify(Object.assign(JSON.parse(said), {collected: n})); return find("serverRemoveFacts").text }
        verify(collected(1).indexOf(" 1 item leaves your collections. Your music files") > 0, collected(1))
        verify(collected(1234).indexOf(" " + Number(1234).toLocaleString(Qt.locale(), 'f', 0) + " items leave your collections. ") > 0, collected(1234))
        removal.message = said
        verify(!find("serverRemoving").visible)
        const before = Servers.calls.length
        find("serverRemoveConfirm").clicked()
        compare(Servers.calls.length,before)
        find("destructiveAcknowledgement").toggle()
        find("serverRemoveConfirm").clicked()
        compare(last(), ["remove", 7])
        tryVerify(()=>find("serverRemoving").visible, 1000, "at once, before the facade answers")
        Servers.show({step:"idle", removing:{id:7, name:"Lab", state:"removing"}})
        compare(find("serverRemoveTitle").text, "Removing Lab")
        verify(find("serverRemovingSpinner").visible, "a spinner says it is alive")
        verify(!find("serverRemoveFacts").visible, "one state at a time, never two drawn together")
        verify(!find("serverRemoveConfirm").visible && !find("serverRemoveCancel").visible, "nothing to press while it runs")
        keyClick(Qt.Key_Escape)
        mouseClick(test, 955, 695)
        verify(removal.opened, "neither Esc nor a click outside closes it")
        // It fails: what failed, what to do, and words to copy.
        Servers.show({step:"idle", removing:{id:7, name:"Lab", state:"failed", title:"Lab could not be removed",
            advice:"The library stayed busy with another task. Nothing more was taken out; try again in a moment.", detail:"database is locked"}})
        tryVerify(()=>find("serverRemoveFailed").visible)
        verify(!find("serverRemoving").visible)
        compare(find("serverRemoveTitle").text, "Lab could not be removed")
        compare(find("serverRemoveFailed").variant, "error")
        compare(find("serverRemoveDetail").text, "database is locked")
        verify(find("serverRemoveDetail").selectByMouse && find("serverRemoveDetail").readOnly)
        compare(find("serverRemoveConfirm").text, "Continue")
        find("serverRemoveConfirm").clicked()
        compare(find("serverRemoveConfirm").text,"Try again")
        find("destructiveAcknowledgement").toggle()
        find("serverRemoveConfirm").clicked()
        compare(last(), ["remove", 7], "tried again")
        Servers.show({step:"idle", removing:{id:7, name:"Lab", state:"removing"}})
        Servers.show({step:"idle", removing:{id:7, name:"Lab", state:"done"}, notice:{seq:1, text:"Lab was removed"}})
        tryCompare(removal, "visible", false)
    }

    function test_secrets_are_destroyed_and_polling_stops_on_close() {
        open(); choose("jellyfin")
        field("serverSecret").text="fixture-secret"
        field("serverUser").text="fixture-user"
        field("serverAddress").text="http://jf.lan:8096"
        press("serverContinue")
        Servers.show({step:"code",kind:"jellyfin",busy:false,code:"1234"})
        tryVerify(()=>Servers.refreshes>0)
        compare(field("serverCode").text, "1234")
        dialog.close(); tryCompare(dialog,"visible",false)
        const count=Servers.refreshes
        wait(300)
        compare(Servers.refreshes,count)
        compare(field("serverSecret"),null)
        open(); choose("jellyfin")
        compare(field("serverSecret").text,"")
    }

    // #51: a server's menu opens its playback settings here, not in Settings.
    function test_a_server_s_menu_opens_its_playback_settings() {
        const list = findChild(table,"musicServerList")
        tryVerify(() => list.itemAtIndex(3) !== null)
        list.itemAtIndex(3).actionRequested("playback")
        const playback = findChild(table,"serverPlayback")
        tryCompare(playback,"opened",true)
        compare(playback.serverId,3)
        compare(actionSpy.count,0,"the settings screen is not asked")
    }
}
