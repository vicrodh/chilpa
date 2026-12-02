import QtQuick
import QtTest
import app.chilpa.devices
import app.chilpa.kit
import "../../qml/Screens"
import "../../qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

TestCase {
    id: test
    name: "DeviceSyncSurface"
    when: windowShown
    visible: true
    width: 1280
    height: 900
    property var page: null
    property bool captureVisuals: false
    Component { id: surface; DeviceSyncScreen { Rectangle { anchors.fill: parent; color: Theme.color.surfaceWindow; z: -1 } } }
    readonly property var player: ({id:"storage",name:"Player · Memory card",player:"Player",storage:"Memory card",capacity:"64 GiB",available:"40 GiB",detail:"40 GiB available of 64 GiB",writable:true,kind:"player",profile:"profile"})
    function init() {
        DeviceSync.status = {phase:"idle",busy:false,profile:"profile",destination:"storage",label:"Choose music for this storage",remove_unselected:false,plan:"",removals:0,error:null}
        DeviceSync.data = {has_profiles:true,loaded:true,can_review:true,profile_folder:"Chilpa",storage_notice:"",profile_enabled:[true],profiles:[{id:"profile",name:"Player SD",connected:true,detail:"Player · Memory card",folder:"Chilpa",kind:"player"}],destinations:[test.player],options:selections(80),selected:"1 selection",selection_total:80,change_count:3,page_count:2}
        DeviceSync.deviceData = {loaded:true,loading:false,error:null,kind:"player",view:"albums",origin:"all",query:"",page:0,pages:1,total:1,location:"",can_back:false,complete:true,rows:[{id:"album:0",kind:"album",title:"Record",detail:"Artist · 2 tracks",origin:"this",origin_label:"This Chilpa",origin_tag:"",cover:"embedded",art:"",size:"20 MiB",checked:false,stageable:false,open:true}],checked_count:0,checked_bytes:"0 B",unstaged_count:0,staged_count:0,staged_bytes:"0 B",staged:[],bytes:20,bytes_text:"20 MiB",no_cover:0,space:{capacity:64,available:40,"this":20,other:0,foreign:4,complete:true,labels:{}}}
        DeviceSync.lastAction = []
        DeviceSync.reads = 0
        DeviceSync.stageRefusal = null
        DeviceSync.chosenDestinations = []
        DeviceSync.destinationRefusal = null
        DeviceSync.music = ({})
        ThemeModel.palette = {"surface.window":"#1b1e20","surface.pane":"#1b1e20","surface.panel":"#232629","surface.raised":"#31363b","text.primary":"#fcfcfc","text.secondary":"#a1a9b1","text.tertiary":"#6e767e","stroke.hairline":"#34373a","fill.field":"#2b2e30","state.selected":"#34373a","state.stripe":"#212426","row.selected":"#3d2225","accent":"#d8323a","text.onAccent":"#ffffff","status.negative":"#e5606d","status.positive":"#27ae60"}
        ThemeModel.rev++
        page = createTemporaryObject(surface,test,{width:900,height:800})
        verify(page)
        wait(40)
    }
    function cleanup() { if (page) page.destroy(); page = null; wait(1) }
    function selections(count) {
        const rows = []
        for (let at = 0; at < count; at++) rows.push({id:"list-" + at,name:"Evening collection " + (at + 1),description:at % 2 ? "genre:Jazz year:1960..1989" : "24 tracks",checked:at === 0,kind:at % 2 ? "query" : "playlist",art:""})
        return rows
    }
    function albums(count) {
        const rows = []
        for (let at = 0; at < count; at++) rows.push({id:"album:" + at,kind:"album",title:"Record " + at,detail:"Artist · 2 tracks",origin:"foreign",origin_label:"Not from Chilpa",origin_tag:"",cover:"none",art:"",size:"20 MiB",checked:false,stageable:true,open:true})
        return rows
    }
    function child(name) { const item = findChild(page,name); verify(item !== null,name); return item }
    // Positioners place a control that just appeared on the next frame: wait for it before aiming.
    function click(name) { wait(20); const item = child(name); verify(item.visible,name); mouseClick(item,item.width / 2,item.height / 2) }
    function bounds(item) {
        const origin = item.mapToItem(page,0,0)
        verify(item.width > 0 && item.height > 0,item.objectName + " has a viewport: " + item.width + "x" + item.height)
        verify(origin.x >= 0 && origin.y >= 0,item.objectName + " starts inside the page")
        verify(origin.x + item.width <= page.width + 1,item.objectName + " fits horizontally")
        verify(origin.y + item.height <= page.height,item.objectName + " fits vertically")
    }
    // How many items with this name are drawn: findChild stops at the first one.
    function shownCount(name) {
        let count = 0
        const walk = item => {
            if (!item) return
            if (item.objectName === name && item.visible) count++
            for (const kid of item.children || []) walk(kid)
        }
        walk(page)
        return count
    }
    // The profile's storage is gone: Device lists what this computer synced instead.
    function offline() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{can_review:false,storage_notice:"The saved storage is not connected.",destinations:[]})
        DeviceSync.setStatus({destination:""})
        tryVerify(() => DeviceSync.music.source === "recorded")
        wait(20)
    }
    readonly property var kde: ({message:"KDE's MTP service (used by Dolphin) is holding Player.",detail:"Releasing it closes kiod6.",recovery:false,release:{holder:{kind:"kde"},node:"/dev/bus/usb/003/025"}})

    function test_device_comes_first_and_the_sections_switch() {
        compare(page.section,"device")
        verify(child("devicePlayerView").visible)
        child("deviceSections").activated(1)
        compare(page.section,"sync")
        verify(child("deviceSelections").visible)
        child("deviceSections").activated(2)
        compare(page.section,"changes")
        verify(child("deviceBeforeReview").visible)
        DeviceSync.setDevice({staged_count:2,staged:[{path:"Old/a.mp3",title:"a",origin_label:"Not from Chilpa",size:"1 MiB"},{path:"Old/b.mp3",title:"b",origin_label:"Not from Chilpa",size:"1 MiB"}]})
        wait(20)
        compare(child("deviceSections").options[2].count,2,"Changes counts the removals that wait")
        DeviceSync.setStatus({busy:true,phase:"reading"})
        child("deviceSections").activated(1)
        compare(page.section,"sync","a running task does not lock the sections")
    }
    function test_device_reads_the_player_once_while_it_is_shown_and_connected() {
        compare(DeviceSync.reads,0,"a player already read is not read again")
        DeviceSync.setDevice({loaded:false,rows:[]})
        tryCompare(DeviceSync,"reads",1)
        wait(60)
        compare(DeviceSync.reads,1,"one read per request")
        DeviceSync.setDevice({loaded:true})
        page.visible = false
        DeviceSync.setDevice({loaded:false})
        wait(60)
        compare(DeviceSync.reads,1,"nothing reads while the screen is hidden")
        page.visible = true
        tryCompare(DeviceSync,"reads",2)
        DeviceSync.setDevice({loaded:true})
        child("deviceSections").activated(1)
        DeviceSync.setDevice({loaded:false})
        wait(60)
        compare(DeviceSync.reads,2,"only Device reads the player")
        child("deviceSections").activated(0)
        tryCompare(DeviceSync,"reads",3)
        DeviceSync.setDevice({loaded:true})
        DeviceSync.setDevice({loaded:false,error:{message:"The player stopped answering.",detail:"",recovery:false}})
        wait(60)
        compare(DeviceSync.reads,3,"a failed read waits for Read the player again")
    }
    function test_an_unreadable_player_lists_what_this_computer_synced() {
        offline()
        compare(DeviceSync.lastAction,["browse","recorded"])
        verify(child("deviceRecordedLabel").visible)
        compare(child("deviceMissingNotice").text,"The saved storage is not connected.")
        child("deviceSections").activated(1)
        compare(DeviceSync.music.source,undefined,"leaving Device closes what this computer synced")
    }
    function test_storage_events_follow_surface_visibility_without_idle_polling() {
        const watcher = child("deviceStorageEvents")
        verify(watcher.active)
        watcher.changed()
        compare(DeviceSync.lastAction,["connectionsChanged"])
        page.visible = false
        verify(!watcher.active)
        compare(child("deviceProgressPoll").running,false)
        page.visible = true
        verify(watcher.active)
        compare(child("deviceProgressPoll").running,false)
    }
    function test_reviewing_from_sync_opens_changes_and_cancelling_uses_the_same_task() {
        child("deviceSections").activated(1)
        click("devicePreview")
        compare(DeviceSync.lastAction,["preview",false])
        compare(page.section,"changes")
        DeviceSync.setStatus({busy:true,phase:"preparing",label:"Reviewing changes…",review_stage:"selection",review_stage_label:"Resolving selected music"})
        wait(20)
        compare(child("deviceProgressPoll").running,true)
        page.visible = false
        compare(child("deviceProgressPoll").running,false)
        const before = DeviceSync.polls
        wait(360)
        compare(DeviceSync.polls,before)
        page.visible = true
        tryVerify(() => DeviceSync.polls > before,800)
        click("deviceCancel")
        compare(DeviceSync.lastAction,["cancel"])
        DeviceSync.setStatus({busy:false,phase:"cancelled",label:"Sync cancelled",review_stage:""})
        compare(child("deviceProgressPoll").running,false)
        verify(child("deviceReviewAgain").visible)
        click("deviceReviewAgain")
        compare(DeviceSync.lastAction,["preview",false])
        DeviceSync.setStatus({busy:true,phase:"preparing",label:"Reviewing changes…",review_stage:"connecting",review_stage_label:"Connecting to the player"})
        tryVerify(() => findChild(page,"deviceReviewStep_0") !== null)
        compare(findChild(page,"deviceReviewStep_0").Accessible.name,"Connecting to the player")
        compare(findChild(page,"deviceReviewStep_1"),null,"a new review starts with no stages")
    }
    function test_a_review_opens_changes_but_reading_and_browsing_do_not() {
        DeviceSync.setStatus({phase:"reading",busy:true})
        DeviceSync.setStatus({phase:"review",busy:false,plan:"kept"})
        compare(page.section,"device","a read that ends on a kept review stays in Device")
        child("deviceSections").activated(1)
        DeviceSync.browse("list-0")
        DeviceSync.setStatus({phase:"browsing",busy:true})
        DeviceSync.setStatus({phase:"review",busy:false})
        compare(page.section,"sync")
        bounds(child("deviceMusicList"))
        compare(DeviceSync.status.plan,"kept")
        DeviceSync.setStatus({phase:"preparing",busy:true})
        DeviceSync.setStatus({phase:"review",busy:false,plan:"new",can_sync:true})
        compare(page.section,"changes")
        verify(child("deviceSyncNow").visible)
    }
    function test_re_entering_with_a_kept_review_stays_on_device() {
        page.destroy(); page = null; wait(1)
        // The window left while a review ran; coming back, the facade reloads the view and
        // restores the review it kept.
        DeviceSync.setStatus({phase:"preparing",busy:true,plan:""})
        page = createTemporaryObject(surface,test,{width:900,height:800})
        verify(page)
        wait(20)
        compare(page.section,"device")
        DeviceSync.setStatus({phase:"loading",busy:true})
        DeviceSync.setStatus({phase:"review",busy:false,plan:"kept",can_sync:true})
        compare(page.section,"device","Device comes first even with a review kept")
        child("deviceSections").activated(2)
        verify(child("deviceSyncNow").visible,"the kept review waits in Changes")
    }
    function test_errors_show_where_they_belong() {
        DeviceSync.setStatus({error:test.kde})
        wait(20)
        verify(!child("deviceHeaderNotice").visible,"Device shows its own holder")
        verify(child("deviceHeldNotice").visible)
        child("deviceSections").activated(1)
        verify(child("deviceHeaderNotice").visible)
        click("deviceReleasePlayer")
        compare(DeviceSync.lastAction,["release"])
        DeviceSync.setStatus({phase:"error",error:{message:"An interrupted sync needs recovery before reviewing new changes.",detail:"",recovery:true}})
        wait(20)
        compare(page.section,"changes","an interrupted sync goes where it is recovered")
        verify(!child("deviceHeaderNotice").visible)
        compare(shownCount("deviceRecover"),1)
        click("deviceRecover")
        compare(DeviceSync.lastAction,["preview",true])
        DeviceSync.setStatus({phase:"idle",error:{message:"A device operation is still running.",detail:"",recovery:false}})
        wait(20)
        verify(child("deviceHeaderNotice").visible,"any other error shows in the header")
    }
    function test_a_held_player_offers_release_only_for_desktop_services() {
        DeviceSync.setStatus({phase:"idle",error:test.kde})
        wait(20)
        compare(shownCount("deviceReleasePlayer"),1,"one Release the player, in Device")
        const held = child("deviceHeldNotice")
        verify(held.visible)
        const release = findChild(held,"deviceReleasePlayer")
        verify(release.visible)
        mouseClick(release,release.width / 2,release.height / 2)
        compare(DeviceSync.lastAction,["release"])
        DeviceSync.setStatus({phase:"idle",error:{message:"openmtp is using Player. Close it and refresh.",detail:"",recovery:false}})
        wait(20)
        verify(!child("deviceHeldNotice").visible,"a program Chilpa cannot release is not a held player")
        verify(child("deviceHeaderNotice").visible,"its message shows in the header")
        compare(shownCount("deviceReleasePlayer"),0,"no Release the player for a program")
    }
    function test_the_pairing_form_leaves_a_held_player_to_the_header() {
        DeviceSync.setStatus({phase:"idle",error:test.kde})
        click("deviceAddStorage")
        compare(page.section,"device")
        verify(page.creating)
        verify(child("deviceHeaderNotice").visible,"Device is not in view, so the header says it")
        compare(shownCount("deviceReleasePlayer"),1)
    }
    function test_a_refused_staging_shows_once_at_the_removal_bar() {
        DeviceSync.setDevice({unstaged_count:1,checked_count:1,checked_bytes:"4 MiB",rows:[{id:"album:1",kind:"album",title:"Other",detail:"Artist",origin:"foreign",origin_label:"Not from Chilpa",origin_tag:"Not from Chilpa",cover:"none",art:"",size:"4 MiB",checked:true,stageable:true,open:true}]})
        wait(20)
        DeviceSync.stageRefusal = {message:"Choose at most 50,000 files to remove at once.",detail:"",recovery:false}
        click("deviceStageRemovals")
        compare(DeviceSync.lastAction,["stageDeviceRemovals"])
        compare(page.section,"device","a refused staging stays in Device")
        verify(child("deviceStageError").visible)
        verify(!child("deviceHeaderNotice").visible,"the header does not repeat what the bar says")
        child("deviceSections").activated(1)
        verify(child("deviceHeaderNotice").visible,"Sync does not show it, so the header does")
    }
    function test_a_staging_that_took_effect_opens_changes() {
        DeviceSync.setDevice({unstaged_count:1,checked_count:1,checked_bytes:"4 MiB",rows:[{id:"album:1",kind:"album",title:"Other",detail:"Artist",origin:"foreign",origin_label:"Not from Chilpa",origin_tag:"Not from Chilpa",cover:"none",art:"",size:"4 MiB",checked:true,stageable:true,open:true}]})
        wait(20)
        click("deviceStageRemovals")
        compare(page.section,"changes")
        compare(child("deviceSections").options[2].count,1)
    }
    function test_the_selector_names_the_player_and_its_storage() {
        const selector = child("deviceProfile")
        compare(selector.options,["Player SD"])
        compare(selector.briefs,["Player · Memory card"])
        compare(selector.details,["Player · Memory card"])
        selector.picked("profile")
        compare(DeviceSync.lastAction,["profile","profile"])
        DeviceSync.data = Object.assign({},DeviceSync.data,{profile_enabled:[false],profiles:[{id:"profile",name:"Reader card",connected:false,detail:"",folder:"Chilpa",kind:"card"}]})
        wait(20)
        compare(selector.briefs,["Not connected · Reader card"])
        compare(selector.details,["Offline"])
        compare(selector.enabledOptions,[false])
    }
    function test_the_header_works_from_the_keyboard_and_names_its_controls() {
        const selector = child("deviceProfile"), add = child("deviceAddStorage"), manage = child("deviceManageProfiles"), refresh = child("deviceRefresh"), sections = child("deviceSections")
        compare(selector.Accessible.role,Accessible.ComboBox)
        compare(selector.Accessible.name,"Profile")
        compare(selector.Accessible.description,"Player · Memory card")
        for (const [item, name] of [[add,"Add storage"],[manage,"Manage profiles"],[refresh,"Refresh connected players"]]) {
            compare(item.Accessible.role,Accessible.Button,name)
            compare(item.Accessible.name,name)
        }
        compare(sections.Accessible.role,Accessible.PageTabList)
        compare(sections.Accessible.name,"Device")
        selector.forceActiveFocus()
        for (const next of [add,manage,refresh,sections]) {
            keyClick(Qt.Key_Tab)
            verify(next.activeFocus,next.objectName + " is the next Tab stop")
        }
        keyClick(Qt.Key_Right)
        compare(page.section,"sync")
        compare(sections.Accessible.name,"Sync")
        refresh.forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare(DeviceSync.lastAction,["refresh"])
        manage.forceActiveFocus()
        keyClick(Qt.Key_Space)
        tryCompare(child("deviceProfiles"),"opened",true)
        child("deviceProfiles").close()
        tryCompare(child("deviceProfiles"),"opened",false)
        add.forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare(page.creating,true)
        refresh.Accessible.pressAction()
        compare(DeviceSync.lastAction,["refresh"])
    }
    function test_a_running_task_keeps_the_sections_and_holds_the_header_actions() {
        DeviceSync.setStatus({busy:true,phase:"reading"})
        wait(20)
        verify(child("deviceSections").enabled,"the sections switch while a task runs")
        for (const name of ["deviceProfile","deviceAddStorage","deviceManageProfiles","deviceRefresh"]) compare(child(name).enabled,false,name + " waits for the task")
        child("deviceRefresh").Accessible.pressAction()
        compare(DeviceSync.lastAction,[],"a held action does nothing")
        DeviceSync.setStatus({busy:false,phase:"idle"})
        for (const name of ["deviceProfile","deviceAddStorage","deviceManageProfiles","deviceRefresh"]) compare(child(name).enabled,true,name)
    }
    function test_the_changes_count_stays_a_whole_number() {
        const sections = child("deviceSections")
        for (const [value, shown] of [[-4,0],["many",0],[null,0],[2.6,2],[123456,123456]]) {
            DeviceSync.setDevice({staged_count:value})
            compare(sections.options[2].count,shown,String(value))
        }
        page.width = 360
        wait(20)
        compare(sections.options[2].text,"","a narrow screen shows the icons")
        compare(sections.options[2].tip,"Changes · 123456","the count moves to the tip")
        bounds(sections)
    }
    function test_the_changes_count_reads_without_a_pointer_on_a_narrow_screen() {
        DeviceSync.setDevice({staged_count:3})
        page.width = 360
        wait(20)
        const sections = child("deviceSections")
        compare(sections.options[2].text,"","a narrow screen shows the icons")
        compare(sections.options[2].count,3,"and keeps the count")
        let chip = null
        const walk = item => { if (!item) return; if (item.objectName === "segmentCount" && item.visible) chip = item; for (const kid of item.children || []) walk(kid) }
        walk(sections)
        verify(chip !== null,"the count shows beside the icon, no pointer needed")
        compare(chip.children[0].text,"3")
        const at = chip.mapToItem(sections,0,0)
        verify(at.x >= 0 && at.x + chip.width <= sections.width + 0.5,"inside the control")
        compare(sections.Accessible.description,"Changes · 3","assistive tech hears it from the other sections")
        bounds(sections)
        // Icons sit on whole pixels, alone or beside a count.
        const icons = []
        const glyphs = item => { if (!item) return; if (item.glyph !== undefined && item.size !== undefined && item.visible) icons.push(item); for (const kid of item.children || []) glyphs(kid) }
        glyphs(sections)
        compare(icons.length,3)
        for (const icon of icons) { const x = icon.mapToItem(icon.parent.parent,0,0).x; compare(x,Math.floor(x),"an icon on a whole pixel") }
        sections.activated(2)
        wait(20)
        compare(sections.Accessible.name,"Changes · 3")
        compare(sections.Accessible.description,"","in Changes its name already says it")
        sections.activated(0)
        wait(20)
        DeviceSync.setDevice({staged_count:0})
        wait(20)
        chip = null
        walk(sections)
        compare(chip,null,"nothing waits, nothing shows")
        compare(sections.Accessible.description,"")
    }
    function test_compact_headers_scroll_without_consuming_the_body() {
        page.width = 360; page.height = 420
        DeviceSync.setStatus({phase:"idle",error:{message:"The player is not responding. Reconnect it and try again. Its recovery information is preserved, and nothing else on it changed.",detail:"A USB transfer timed out.",recovery:false}})
        const header = child("deviceHeaderViewport")
        tryVerify(() => header.contentHeight > header.height)
        verify(child("deviceBody").height >= page.minimumBodyHeight)
        header.contentY = header.contentHeight - header.height
        wait(20)
        verify(header.contentY > 0)
        verify(child("deviceBody").height >= page.minimumBodyHeight)
    }
    function test_geometry_keeps_the_header_and_sections_in_the_viewport() {
        for (const size of [[360,558],[660,558],[1000,758]]) {
            page.width = size[0]; page.height = size[1]; wait(20)
            bounds(child("deviceProfile")); bounds(child("deviceAddStorage")); bounds(child("deviceRefresh")); bounds(child("deviceSections"))
            child("deviceSections").activated(1); wait(20)
            bounds(child("devicePreview")); bounds(child("deviceSelections"))
            child("deviceSections").activated(0); wait(20)
        }
    }
    function test_a_narrow_window_keeps_each_section_usable() {
        page.width = 700
        wait(20)
        verify(page.narrow)
        verify(child("deviceHeroLine").visible)
        verify(!child("deviceHeroFacts").visible)
        compare(child("deviceHeroArt").width,DeviceLayout.artCompactWidth)
        verify(child("devicePlayerOriginMenu").visible)
        verify(!child("devicePlayerOrigin_foreign").visible)
        compare(child("devicePlayerSearch").width,child("devicePlayerView").width)
        child("deviceSections").activated(1)
        wait(20)
        compare(child("deviceSelectionSearch").width,child("deviceSelectionSearch").parent.width)
        DeviceSync.pageRows = JSON.stringify([{path:"Old/a.mp3",action:"Remove",title:"a",artist:"Artist",album:"Album",size:"1 MiB",origin_label:"Not from Chilpa",approval:"foreign",reason_label:""}])
        DeviceSync.setStatus({phase:"review",plan:"n",can_sync:true,removals:1,removals_foreign:1,approval_labels:{foreign:"I approve removing 1 file not from Chilpa"}})
        wait(20)
        compare(page.section,"changes")
        const list = child("deviceChangeList")
        tryVerify(() => list.itemAtIndex(0) !== null)
        const part = name => findChild(list.itemAtIndex(0),name)
        const centre = item => item.mapToItem(list.itemAtIndex(0),0,item.height / 2).y
        // The origin column folds into the music: its line under the action, whole.
        verify(list.itemAtIndex(0).stacked)
        verify(part("deviceChangeOrigin").visible && !part("deviceChangeOrigin").truncated)
        verify(centre(part("deviceChangeOrigin")) > centre(part("deviceChangeAction")) + 1,"the origin goes on the music's line")
        page.width = 1280
        wait(20)
        verify(!list.itemAtIndex(0).stacked)
        verify(part("deviceChangeOrigin").visible)
        fuzzyCompare(centre(part("deviceChangeOrigin")),centre(part("deviceChangeAction")),1,"a wide window keeps the origin in its own column")
        child("deviceSections").activated(0)
        wait(20)
        verify(!page.narrow)
        verify(child("deviceHeroFacts").visible)
        verify(child("devicePlayerOrigin_foreign").visible)
    }
    // The floor is what the screen promises a DAP: one whole card row in the grid, two rows in the list,
    // with files checked for removal or not. The bar and the count scroll away with the music to give it
    // that height, and the removal foot keeps to two lines.
    function test_a_phone_keeps_the_player_s_music_in_sight() {
        DeviceSync.setDevice({rows:albums(40),total:40,pages:3})
        wait(40)
        page.width = 360; page.height = 558
        for (const checked of [0,3]) {
            DeviceSync.setDevice({unstaged_count:checked,checked_count:checked,checked_bytes:checked ? "1.9 GiB" : "0 B"})
            for (const grid of [true,false]) {
                page.deviceGrid = grid
                tryVerify(() => findChild(page,"devicePlayerItems") !== null && (findChild(page,"devicePlayerItems").cellWidth === undefined) === !grid)
                wait(20)
                const where = (grid ? "cards" : "rows") + (checked ? " with files checked" : "")
                const items = child("devicePlayerItems"), view = child("devicePlayerView"), head = child("devicePlayerHead")
                const floor = grid ? items.cellHeight : DeviceLayout.rowHeight * 2
                verify(view.folded,where + ": the bar folds into the list")
                bounds(items); bounds(child("devicePlayerNextPage"))
                verify(items.height >= floor,where + " keep their floor: " + items.height + " of " + floor)
                const hero = child("devicePaneHead"), body = child("deviceBody")
                verify(child("devicePane").folded,where + ": the drawing folds into the list too")
                fuzzyCompare(hero.mapToItem(page,0,0).y,body.y,0.5,where + ": at the top the drawing comes first")
                compare(hero.height,hero.contentHeight,"whole, not a strip")
                if (checked) {
                    for (const name of ["devicePlayerCheckedCount","deviceStageRemovals","deviceClearChecks"]) bounds(child(name))
                    const line = item => item.mapToItem(page,0,item.height / 2).y
                    fuzzyCompare(line(child("devicePlayerCheckedCount")),line(child("devicePlayerNextPage")),1,"the count shares the pager's line")
                    fuzzyCompare(line(child("deviceStageRemovals")),line(child("deviceClearChecks")),1,"Remove and Clear share one line")
                    verify(!child("devicePlayerRemovalNote").visible,"the note leaves the phone's screen")
                    const remove = child("deviceStageRemovals")
                    compare(remove.Accessible.description,child("devicePlayerRemovalNote").text,"and stays with the button")
                    remove.forceActiveFocus()
                    verify(TipState.target === remove && TipState.text === child("devicePlayerRemovalNote").text,"the keyboard on Remove shows it too")
                    child("deviceClearChecks").forceActiveFocus()
                    verify(TipState.target !== remove,"and leaving Remove hides it")
                }
                items.contentY = items.originY
                wait(20)
                verify(head.mapToItem(items,0,head.height).y <= 0.5,where + ": the bar scrolls away with the music")
                verify(hero.mapToItem(page,0,hero.height).y <= body.y + 0.5,where + ": and so does the drawing")
                const first = items.itemAtIndex(0).mapToItem(items,0,0).y
                verify(first >= -0.5 && first + floor <= items.height + 0.5,where + ": the floor is in sight under them")
                const inSight = item => { const top = item.mapToItem(items,0,0).y; return top >= -0.5 && top + item.height <= items.height + 0.5 }
                child("devicePlayerSearch").forceActiveFocus()
                tryVerify(() => inSight(child("devicePlayerSearch")),1000,where + ": the keyboard brings the search back")
                items.contentY = items.originY
                child("deviceHeroArt").forceActiveFocus()
                tryVerify(() => inSight(child("deviceHeroArt")),1000,where + ": and the drawing")
                items.forceActiveFocus()
            }
        }
        page.width = 1000; page.height = 758
        for (const grid of [true,false]) {
            page.deviceGrid = grid
            tryVerify(() => findChild(page,"devicePlayerItems") !== null && (findChild(page,"devicePlayerItems").cellWidth === undefined) === !grid)
            wait(20)
            const items = child("devicePlayerItems"), head = child("devicePlayerHead")
            verify(!child("devicePlayerView").folded && !child("devicePane").folded,"a desktop keeps the bar over the list")
            verify(head.mapToItem(page,0,head.height).y <= items.mapToItem(page,0,0).y + 0.5)
            verify(items.height >= (grid ? items.cellHeight : DeviceLayout.rowHeight * 2))
            verify(child("devicePlayerRemovalNote").visible,"a desktop says the removals wait")
            compare(child("deviceStageRemovals").Accessible.description,"","once: the note on screen is read, not repeated by the button")
            bounds(child("deviceStageRemovals"))
        }
    }
    // The music's place at rest: under the drawing and the bar, scrolling with them.
    function test_an_empty_view_says_so_where_the_music_would_be() {
        page.width = 360; page.height = 558
        for (const checked of [0,3]) {
            DeviceSync.setDevice({rows:[],total:0,pages:1,query:"Nothing like this",unstaged_count:checked,checked_count:checked,checked_bytes:checked ? "1.9 GiB" : "0 B"})
            wait(40)
            const where = checked ? "with files checked" : "without"
            const items = child("devicePlayerItems"), head = child("devicePlayerHead"), note = child("devicePlayerEmpty")
            verify(child("devicePlayerView").folded,where)
            compare(note.text,"No matching music.")
            verify(note.mapToItem(items,0,0).y >= head.mapToItem(items,0,head.height).y - 0.5,where + ": under the bar, where the first card would be")
            const before = note.mapToItem(items,0,0).y
            items.contentY = items.originY + items.contentHeight + items.bottomMargin - items.height
            wait(20)
            const top = note.mapToItem(items,0,0).y
            verify(top < before - 1,where + ": it moves with the list")
            verify(top >= head.mapToItem(items,0,head.height).y - 0.5 && top + note.height <= items.height + 0.5,where + ": scrolled, the whole text is in sight: " + top + " + " + note.height + " of " + items.height)
        }
        page.width = 1000; page.height = 758
        wait(40)
        const items = child("devicePlayerItems"), note = child("devicePlayerEmpty")
        verify(!child("devicePlayerView").folded)
        const top = note.mapToItem(items,0,0).y
        verify(top >= 0 && top + note.height <= items.height,"a desktop keeps it in the middle of the list")
        fuzzyCompare(top + note.height / 2,items.height / 2,2)
    }
    // On a folded view the keyboard never lands on something out of sight: the list scrolls and the
    // drawing and the bar ride it.
    function test_the_keyboard_never_lands_out_of_sight_on_a_phone() {
        DeviceSync.setDevice({rows:albums(40),total:40,pages:3,location:"Artist",can_back:true,unstaged_count:3,checked_count:3,checked_bytes:"1.9 GiB"})
        wait(40)
        page.width = 360; page.height = 558
        wait(40)
        const items = child("devicePlayerItems")
        verify(child("devicePlayerView").folded)
        const inSight = item => { const top = item.mapToItem(items,0,0).y; return top >= -0.5 && top + item.height <= items.height + 0.5 }
        for (const name of ["devicePlayerBack","devicePlayerSearch","deviceHeroArt","devicePlayerReload","devicePlayerBack"]) {
            child(name).forceActiveFocus()
            tryVerify(() => inSight(child(name)),1000,name + " is in sight when it takes the keyboard")
        }
        keyClick(Qt.Key_Tab)
        verify(items.activeFocus,"Tab from Back reaches the cards")
        tryVerify(() => inSight(items.currentItem),1000,"and its current card is in sight")
        keyClick(Qt.Key_Tab,Qt.ShiftModifier)
        verify(child("devicePlayerBack").activeFocus)
        tryVerify(() => inSight(child("devicePlayerBack")),1000,"Back again on the way back")
    }
    // A touch screen's first gesture: at rest the drawing and the bar fill the list's view, and a drag
    // or the wheel that starts on them scrolls the music.
    function test_a_drag_or_the_wheel_over_the_drawing_or_the_bar_scrolls_the_music() {
        DeviceSync.setDevice({rows:albums(40),total:40,pages:3})
        wait(40)
        page.width = 360; page.height = 558
        wait(40)
        const view = child("devicePlayerView"), items = child("devicePlayerItems"), head = child("devicePlayerHead")
        verify(view.folded)
        const rest = () => { items.cancelFlick(); items.contentY = items.originY - items.topMargin; wait(20); compare(view.scrolled,0) }
        const count = child("devicePlayerCount"), songs = child("devicePlayerView_songs"), art = child("deviceHeroArt")
        const starts = [[art,art.width / 2,art.height / 2,"the drawing"],[head,head.width - 4,count.mapToItem(head,0,count.height / 2).y,"a blank part of the bar"],[songs,songs.width / 2,songs.height / 2,"a view's word"]]
        for (const [item, x, y, what] of starts) {
            rest()
            DeviceSync.lastAction = []
            mouseDrag(item,x,y,0,-120)
            tryVerify(() => view.scrolled > 0,1000,"a drag on " + what + " scrolls the music")
            compare(DeviceSync.lastAction,[],"and chooses nothing")
        }
        for (const [item, x, y, what] of starts) {
            rest()
            mouseWheel(item,x,y,0,-120)
            tryVerify(() => view.scrolled > 0,1000,"the wheel over " + what + " scrolls the music")
        }
    }
    function test_a_ready_review_keeps_its_list_approval_and_sync_in_view() {
        DeviceSync.setStatus({phase:"review",plan:"quick",label:"Ready to sync",can_sync:true,removals:1,removals_managed:1,approval_labels:{managed:"I approve removing 1 managed file"},summary:"2 to copy · 1 to remove · 12 already present",review_note:"Quick review by size"})
        compare(page.section,"changes")
        for (const size of [[360,558],[1000,758]]) {
            page.width = size[0]; page.height = size[1]; wait(20)
            bounds(child("deviceChangeList")); bounds(child("deviceApproveRemovals")); bounds(child("deviceSyncNow"))
            compare(child("deviceSyncNow").enabled,false,"Sync now waits for the approval")
        }
        click("deviceApproveRemovals")
        verify(child("deviceSyncNow").enabled)
        click("deviceSyncNow")
        compare(DeviceSync.lastAction,["apply","quick",true,false,false,false])
    }
    function test_profiles_show_where_each_one_lives_in_a_flat_table() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{profiles:[{id:"a",name:"M21 microSD",connected:true,detail:"FiiO M21 · SanDisk microSD",folder:"Chilpa"},{id:"b",name:"Old card",connected:false,detail:"",folder:"/run/media/me/OLD/Chilpa"}]})
        click("deviceManageProfiles")
        const manager = child("deviceProfiles")
        tryCompare(manager,"opened",true)
        const show = findChild(manager,"deviceShowOfflineProfiles")
        mouseClick(show,show.width/2,show.height/2)
        const list = findChild(manager,"deviceProfileList")
        tryCompare(list,"count",2)
        tryVerify(() => list.itemAtIndex(1) !== null)
        compare(findChild(list.itemAtIndex(0),"deviceProfileDetail").text,"FiiO M21 · SanDisk microSD · Chilpa")
        compare(findChild(list.itemAtIndex(1),"deviceProfileDetail").text,"/run/media/me/OLD/Chilpa")
        verify(Qt.colorEqual(findChild(list.itemAtIndex(0),"deviceProfileDot").color,Theme.color.statusPositive))
        verify(Qt.colorEqual(findChild(list.itemAtIndex(1),"deviceProfileDot").color,Theme.color.textTertiary))
        verify(findChild(manager,"deviceProfilesNote").visible)
        compare(findChild(manager,"deviceProfilesTable").border,undefined,"the table is flat, not a panel")
        manager.close()
    }
    function test_profile_rows_are_reachable_and_named_for_the_keyboard_and_assistive_tech() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{profiles:[{id:"a",name:"M21 microSD",connected:true,detail:"FiiO M21",folder:"Chilpa"},{id:"b",name:"",connected:false}]})
        click("deviceManageProfiles")
        const manager = child("deviceProfiles")
        tryCompare(manager,"opened",true)
        const show = findChild(manager,"deviceShowOfflineProfiles")
        verify(show.Accessible.checkable)
        compare(show.Accessible.checked,false)
        mouseClick(show,show.width/2,show.height/2)
        const list = findChild(manager,"deviceProfileList")
        tryCompare(list,"count",2)
        tryVerify(() => list.itemAtIndex(1) !== null)
        const remove = findChild(list.itemAtIndex(0),"deviceRemoveProfile")
        verify(remove.activeFocusOnTab)
        compare(remove.Accessible.role,Accessible.Button)
        verify(remove.Accessible.name.indexOf("M21 microSD") >= 0,"the button names its profile")
        compare(findChild(list.itemAtIndex(1),"deviceProfileDetail").visible,false,"an empty detail draws nothing")
        verify(findChild(list.itemAtIndex(1),"deviceRemoveProfile").Accessible.name !== "")
        manager.busy = true
        compare(remove.enabled,false)
        manager.busy = false
        remove.forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(DeviceSync.lastAction,["forget","a"])
        manager.close()
    }
    function test_offline_profiles_are_disabled_and_manageable_without_a_device() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{profile_enabled:[false],profiles:[{id:"profile",name:"Reader card",connected:false}],can_review:false})
        wait(20)
        compare(child("deviceProfile").enabledOptions,[false])
        click("deviceManageProfiles")
        const manager = child("deviceProfiles")
        tryCompare(manager,"visible",true)
        compare(manager.displayedRows.length,0)
        const show = findChild(manager,"deviceShowOfflineProfiles")
        mouseClick(show,show.width/2,show.height/2)
        compare(manager.displayedRows.length,1)
        const list = findChild(manager,"deviceProfileList")
        tryVerify(() => list.itemAtIndex(0) !== null)
        const remove = findChild(list.itemAtIndex(0),"deviceRemoveProfile")
        verify(remove !== null)
        mouseClick(remove,remove.width/2,remove.height/2)
        compare(DeviceSync.lastAction,["forget","profile"])
        verify(manager.visible)
        verify(show.checked)
        verify(findChild(manager,"deviceProfilesHeader") !== null)
        DeviceSync.data = Object.assign({},DeviceSync.data,{profiles:[],has_profiles:false})
        tryCompare(list,"count",0)
        verify(manager.visible)
        verify(manager.showOffline)
        verify(list.activeFocus)
        compare(findChild(page,"deviceForgetConfirmation"),null)
        manager.close()
    }
    function test_profile_removal_keeps_the_table_scroll_and_surviving_rows() {
        const rows = []
        for (let at = 0; at < 40; at++) rows.push({id:"profile-" + at,name:"Reader " + at,connected:at % 2 === 0})
        DeviceSync.data = Object.assign({},DeviceSync.data,{profiles:rows})
        click("deviceManageProfiles")
        const manager = child("deviceProfiles")
        tryCompare(manager,"opened",true)
        const show = findChild(manager,"deviceShowOfflineProfiles")
        mouseClick(show,show.width/2,show.height/2)
        const list = findChild(manager,"deviceProfileList")
        tryCompare(list,"count",40)
        list.contentY = 500
        wait(30)
        const at = list.indexAt(list.width/2,list.contentY + list.height/2)
        const row = list.itemAtIndex(at)
        const previous = list.itemAtIndex(at - 1)
        verify(row && previous)
        const top = list.contentY
        const remove = findChild(row,"deviceRemoveProfile")
        mouseClick(remove,remove.width/2,remove.height/2)
        compare(DeviceSync.lastAction,["forget","profile-" + at])
        DeviceSync.data = Object.assign({},DeviceSync.data,{profiles:rows.filter((entry,index) => index !== at)})
        tryCompare(list,"count",39)
        compare(list.itemAtIndex(at - 1),previous)
        compare(list.contentY,top)
        verify(list.activeFocus)
        verify(manager.opened && manager.showOffline && show.checked)
        manager.close()
    }
    function test_pairing_retains_inputs_until_creation_succeeds() {
        click("deviceAddStorage"); wait(20)
        const name = child("deviceProfileName"), folder = child("deviceManagedFolder")
        name.text = "Travel card"; folder.text = "My music"
        click("deviceCreateProfile")
        compare(DeviceSync.lastAction,["create","Travel card","My music"])
        DeviceSync.setStatus({phase:"error",error:{message:"The player disconnected.",detail:"",recovery:false}})
        compare(name.text,"Travel card"); compare(folder.text,"My music")
        DeviceSync.profileCreated(); wait(10)
        compare(page.creating,false)
        compare(page.section,"device")
    }
    function test_a_created_profile_shows_the_device_section_and_leaves_an_opened_selection() {
        child("deviceSections").activated(1); wait(20)
        DeviceSync.browse("list-0"); wait(20)
        verify(DeviceSync.music.source === "list-0")
        DeviceSync.profileCreated(); wait(10)
        compare(page.section,"device")
        verify(!DeviceSync.music.source,"the opened selection closed")
    }
    function test_detected_card_uses_the_relative_folder_without_a_folder_dialog() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[test.player,Object.assign({},test.card,{id:"volume:card-fixture"})]})
        DeviceSync.setStatus({destination:"volume:card-fixture"})
        page.creating = true
        wait(20)
        verify(child("deviceManagedFolder").visible)
        compare(child("deviceFolderNote").text,"Chilpa copies only into this folder. Files elsewhere leave only when you choose them and approve.")
        verify(!child("deviceChooseFolder").visible)
        child("deviceProfileName").text = "Reader card"
        click("deviceCreateProfile")
        compare(DeviceSync.lastAction,["create","Reader card","Chilpa"])
    }
    function test_a_sandbox_that_hides_cards_says_how_to_reach_one() {
        DeviceSync.setStatus({destination:"mounted"})
        page.creating = true
        wait(20)
        verify(child("deviceChooseFolder").visible)
        verify(!child("deviceRemovableNotice").visible)
        DeviceSync.data = Object.assign({},DeviceSync.data,{removable_notice:"Choose a folder on one."})
        wait(20)
        verify(child("deviceRemovableNotice").visible)
        compare(child("deviceRemovableNotice").text,"Choose a folder on one.")
    }
    function test_add_storage_lists_the_storages_connected_now_and_names_the_profile() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[test.player,
            {id:"volume:car",name:"Car SD · Memory card",player:"Car SD",storage:"Memory card",detail:"21 GiB available of 59 GiB",writable:false,kind:"card",profile:""},
            {id:"mounted",name:"Mounted storage · Choose a folder on a memory card or USB drive",player:"Mounted storage",storage:"",detail:"",writable:true,kind:"folder",profile:""}]})
        click("deviceAddStorage")
        wait(20)
        compare(child("devicePairingArt").kind,"player")
        const card = child("deviceStorageOption_volume:car")
        verify(card.opacity < 1,"a storage that cannot be written is shown but cannot be chosen")
        mouseClick(card,card.width / 2,card.height / 2)
        compare(DeviceSync.lastAction,[])
        const mounted = child("deviceStorageOption_mounted")
        mouseClick(mounted,mounted.width / 2,mounted.height / 2)
        compare(DeviceSync.chosenDestinations,[],"the choice stays in the form until Save")
        compare(child("devicePairing").choice,"mounted")
        wait(20)
        compare(child("devicePairingArt").kind,"folder")
        verify(child("deviceChooseFolder").visible)
        verify(!child("deviceManagedFolder").visible)
    }
    readonly property var card: ({id:"volume:car",name:"Car SD · Memory card",player:"Car SD",storage:"Memory card",capacity:"59 GiB",available:"21 GiB",detail:"21 GiB available of 59 GiB",writable:true,kind:"card",profile:""})
    readonly property var mountedFolder: ({id:"mounted",name:"Mounted storage · Choose a folder on a memory card or USB drive",player:"Mounted storage",storage:"A folder you choose, on this computer or on a drive",capacity:"",available:"",detail:"",writable:true,kind:"folder",profile:""})
    // How many buttons saying this are drawn, whatever their name: what a person counts.
    function buttonsSaying(words) {
        let count = 0
        const walk = item => {
            if (!item) return
            if (item.visible && item.text === words && typeof item.clicked === "function") count++
            for (const kid of item.children || []) walk(kid)
        }
        walk(page)
        return count
    }
    // A first run: no profile saved yet, a player, a card and the folder choice connected now.
    function firstRun() {
        page.destroy(); page = null; wait(1)
        DeviceSync.status = {phase:"idle",busy:false,profile:"",destination:"",label:"",remove_unselected:false,plan:"",removals:0,error:null}
        DeviceSync.data = {has_profiles:false,loaded:true,can_review:false,profile_folder:"",storage_notice:"",profile_enabled:[],profiles:[],options:[],selected:"",selection_total:0,change_count:0,page_count:1,
            destinations:[Object.assign({},test.player,{profile:""}),test.card,test.mountedFolder]}
        page = createTemporaryObject(surface,test,{width:900,height:800})
        verify(page)
        wait(40)
    }
    function test_a_first_run_pairs_each_kind_of_storage_and_lands_on_device_data() {
        return [{tag:"player storage",id:"storage",kind:"player",folder:"Chilpa"},
            {tag:"memory card",id:"volume:car",kind:"card",folder:"Chilpa"},
            {tag:"folder on this computer",id:"mounted",kind:"folder",folder:"/music/Chosen"}]
    }
    function test_a_first_run_pairs_each_kind_of_storage_and_lands_on_device(row) {
        firstRun()
        verify(page.setup,"with no profile the form is the screen")
        verify(child("devicePairing").visible)
        compare(buttonsSaying("Back"),0,"nothing to go back to")
        child("deviceProfileName").text = "First " + row.kind
        verify(!child("deviceCreateProfile").enabled,"no storage chosen yet")
        const option = child("deviceStorageOption_" + row.id)
        mouseClick(option,option.width / 2,option.height / 2)
        compare(DeviceSync.chosenDestinations,[],"the choice stays in the form until Save")
        wait(20)
        compare(child("devicePairingArt").kind,row.kind)
        verify(option.Accessible.checked)
        if (row.id === "mounted") {
            verify(!child("deviceCreateProfile").enabled,"a folder on this computer waits for its folder")
            SystemDialogs.answer = "/music/Chosen"
            compare(child("deviceFolderLabel").text,"Folder","the folder is anywhere, not on a memory card")
            click("deviceChooseFolder")
            compare(SystemDialogs.asked[SystemDialogs.asked.length - 1].asker,"devicePairing")
            compare(SystemDialogs.asked[SystemDialogs.asked.length - 1].title,"Choose a folder")
        }
        click("deviceCreateProfile")
        compare(DeviceSync.chosenDestinations,[row.id],"Save makes it the active storage, then pairs it")
        compare(DeviceSync.lastAction,["create","First " + row.kind,row.folder])
        DeviceSync.setStatus({phase:"pairing",busy:true,label:"Adding storage…"})
        wait(20)
        compare(buttonsSaying("Cancel"),1,"the task row's")
        // The facade saves the profile, selects it on its storage and says so.
        DeviceSync.data = Object.assign({},DeviceSync.data,{has_profiles:true,can_review:true,profile_enabled:[true],
            profiles:[{id:"new",name:"First " + row.kind,connected:true,detail:"",folder:row.folder,kind:row.kind}]})
        DeviceSync.setStatus({phase:"idle",busy:false,profile:"new",destination:row.id,label:""})
        DeviceSync.profileCreated()
        wait(20)
        verify(!page.setup)
        compare(page.section,"device")
        verify(child("deviceHero").visible,"Device shows the new profile")
    }
    function test_going_back_leaves_the_active_storage_where_the_form_opened() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[test.player,test.card,test.mountedFolder]})
        click("deviceAddStorage")
        wait(20)
        const card = child("deviceStorageOption_volume:car")
        mouseClick(card,card.width / 2,card.height / 2)
        verify(card.Accessible.checked)
        click("devicePairingBack")
        compare(DeviceSync.chosenDestinations,[],"nothing was selected, so nothing is put back")
        compare(DeviceSync.status.destination,"storage")
        compare(page.creating,false)
        // A profile that changes while the form is open, not from the header, keeps its own storage after Back.
        click("deviceAddStorage")
        DeviceSync.setStatus({profile:"other",destination:"usb-other/1"})
        click("devicePairingBack")
        compare(DeviceSync.chosenDestinations,[])
        compare(DeviceSync.status.destination,"usb-other/1")
        DeviceSync.setStatus({profile:"profile",destination:"storage"})
        // A Save that failed made the chosen storage the active one: Back puts the profile's storage back.
        const failedSave = () => {
            click("deviceAddStorage")
            wait(20)
            const chosen = child("deviceStorageOption_volume:car")
            mouseClick(chosen,chosen.width / 2,chosen.height / 2)
            child("deviceProfileName").text = "Travel card"
            click("deviceCreateProfile")
            DeviceSync.setStatus({phase:"pairing",busy:true,label:"Adding storage…"})
            DeviceSync.setStatus({phase:"error",busy:false,error:{message:"The player disconnected.",detail:"",recovery:false}})
            compare(DeviceSync.status.destination,"volume:car")
        }
        failedSave()
        click("devicePairingBack")
        compare(DeviceSync.chosenDestinations,["volume:car","storage"])
        compare(DeviceSync.status.destination,"storage")
        // The storage it opened on left meanwhile: nothing to put back.
        failedSave()
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[test.card,test.mountedFolder]})
        click("devicePairingBack")
        compare(DeviceSync.chosenDestinations,["volume:car","storage","volume:car"])
        compare(page.creating,false)
    }
    function test_a_profile_chosen_in_the_header_closes_the_form() {
        const other = Object.assign({},test.card,{id:"usb-other/1",name:"Other · Memory card",profile:"other"})
        DeviceSync.data = Object.assign({},DeviceSync.data,{profile_enabled:[true,true],profiles:DeviceSync.data.profiles.concat([{id:"other",name:"Other SD",connected:true,detail:"Other · Memory card",folder:"Chilpa",kind:"card"}]),destinations:[test.player,test.card,other]})
        click("deviceAddStorage")
        wait(20)
        const card = child("deviceStorageOption_volume:car")
        mouseClick(card,card.width / 2,card.height / 2)
        child("deviceProfile").picked("other")
        compare(DeviceSync.lastAction,["profile","other"])
        verify(!page.creating,"the form closes as Back would")
        tryVerify(() => findChild(page,"devicePairing") === null && findChild(page,"devicePane") !== null,1000,"Device shows again")
        compare(DeviceSync.status.profile,"other")
        compare(DeviceSync.status.destination,"usb-other/1","the new profile keeps its own storage")
        compare(DeviceSync.chosenDestinations,[],"the storage looked at in the form was never chosen")
        // A Save that failed made the card the active storage: Back's restore runs first, then the
        // profile chosen in the header takes its own storage.
        click("deviceAddStorage")
        wait(20)
        const again = child("deviceStorageOption_volume:car")
        mouseClick(again,again.width / 2,again.height / 2)
        child("deviceProfileName").text = "Travel card"
        click("deviceCreateProfile")
        DeviceSync.setStatus({phase:"error",busy:false,error:{message:"The player disconnected.",detail:"",recovery:false}})
        compare(DeviceSync.status.destination,"volume:car")
        child("deviceProfile").picked("profile")
        verify(!page.creating)
        compare(DeviceSync.status.profile,"profile")
        compare(DeviceSync.status.destination,"storage")
        compare(DeviceSync.chosenDestinations,["volume:car","usb-other/1"])
        // The profile already chosen, picked again, changes nothing: the form stays.
        click("deviceAddStorage")
        child("deviceProfile").picked("profile")
        verify(page.creating)
    }
    function test_add_as_storage_opens_the_form_on_that_storage_and_selects_nothing() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{can_review:false,storage_notice:"The saved storage is not connected.",destinations:[test.card,test.mountedFolder]})
        DeviceSync.setStatus({destination:""})
        wait(40)
        compare(child("deviceConnectedAction_0").text,"Add as storage")
        click("deviceConnectedAction_0")
        wait(20)
        verify(page.creating)
        compare(child("devicePairing").choice,"volume:car")
        verify(child("deviceStorageOption_volume:car").Accessible.checked)
        compare(child("devicePairingArt").kind,"card")
        compare(DeviceSync.chosenDestinations,[],"nothing is selected before Save")
        click("devicePairingBack")
        compare(DeviceSync.chosenDestinations,[])
        compare(DeviceSync.status.destination,"")
    }
    function test_looking_through_the_storages_keeps_a_ready_review() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[test.player,test.card,test.mountedFolder]})
        DeviceSync.setStatus({phase:"review",busy:false,plan:"kept",can_sync:true,label:"Ready to sync"})
        click("deviceAddStorage")
        wait(20)
        const form = child("devicePairing")
        child("deviceStorageOption_storage").forceActiveFocus()
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Up)
        compare(form.choice,"volume:car")
        const mounted = child("deviceStorageOption_mounted")
        mouseClick(mounted,mounted.width / 2,mounted.height / 2)
        compare(form.choice,"mounted")
        compare(DeviceSync.chosenDestinations,[],"looking through the storages asks the facade nothing")
        click("devicePairingBack")
        compare(DeviceSync.chosenDestinations,[])
        compare(DeviceSync.status.plan,"kept","the review is still there")
        compare(DeviceSync.status.destination,"storage")
        // Save pairs the storage chosen in the form, made the active one first.
        click("deviceAddStorage")
        wait(20)
        const card = child("deviceStorageOption_volume:car")
        mouseClick(card,card.width / 2,card.height / 2)
        child("deviceProfileName").text = "Travel card"
        click("deviceCreateProfile")
        compare(DeviceSync.chosenDestinations,["volume:car"])
        compare(DeviceSync.lastAction,["create","Travel card","Chilpa"])
        compare(DeviceSync.status.destination,"volume:car")
    }
    function test_a_storage_the_facade_refuses_is_not_paired() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[test.player,test.card]})
        DeviceSync.destinationRefusal = {message:"Choose an available writable storage.",detail:"",recovery:false}
        click("deviceAddStorage")
        wait(20)
        const card = child("deviceStorageOption_volume:car")
        mouseClick(card,card.width / 2,card.height / 2)
        child("deviceProfileName").text = "Travel card"
        click("deviceCreateProfile")
        compare(DeviceSync.chosenDestinations,["volume:car"])
        compare(DeviceSync.lastAction,["destination","volume:car"],"no pairing on a storage that did not become the active one")
        wait(20)
        verify(child("devicePairing").visible)
        verify(child("deviceHeaderNotice").visible,"the refusal is said over the form")
        compare(child("deviceProfileName").text,"Travel card")
    }
    function test_an_owner_of_profiles_lands_on_device_even_before_the_catalog_arrives() {
        const loaded = DeviceSync.data
        page.destroy(); page = null; wait(1)
        // The screen opens on the catalog the bridge cleared, with no task running yet.
        DeviceSync.data = ({})
        page = createTemporaryObject(surface,test,{width:900,height:800})
        verify(page)
        wait(20)
        verify(!page.setup && !page.creating,"an empty catalog is not a first run")
        // Then on one published before the profiles were read.
        DeviceSync.data = {has_profiles:false,loaded:false,profiles:[],destinations:[],options:[]}
        wait(20)
        verify(!page.setup && !page.creating,"nor is a catalog whose profiles were not read")
        DeviceSync.data = loaded
        wait(40)
        verify(!page.creating)
        compare(page.section,"device")
        verify(child("deviceHero").visible)
        compare(findChild(page,"devicePairing"),null,"no pairing form")
    }
    function test_the_storages_are_one_group_of_choices_from_the_keyboard() {
        const locked = Object.assign({},test.card,{id:"volume:locked",name:"Locked SD · Memory card",writable:false})
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[test.player,locked,test.card,test.mountedFolder]})
        click("deviceAddStorage")
        wait(20)
        const form = child("devicePairing")
        const player = child("deviceStorageOption_storage"), held = child("deviceStorageOption_volume:locked"), card = child("deviceStorageOption_volume:car"), mounted = child("deviceStorageOption_mounted")
        compare(child("deviceStorageOptions").Accessible.role,Accessible.Grouping)
        compare(child("deviceStorageOptions").Accessible.name,"1 · Choose the storage")
        for (const option of [player,held,card,mounted]) {
            compare(option.Accessible.role,Accessible.RadioButton,option.objectName)
            verify(option.Accessible.checkable,option.objectName)
        }
        verify(player.Accessible.checked)
        verify(!card.Accessible.checked)
        compare(player.Accessible.name,"Player · Memory card, 40 GiB available of 64 GiB, Player")
        compare(mounted.Accessible.name,"Folder on this computer, A folder you choose, on this computer or on a drive, Folder")
        verify(held.Accessible.name.indexOf("This storage is read-only.") >= 0,held.Accessible.name)
        verify(!held.enabled)
        verify(player.activeFocusOnTab,"one Tab stop: the storage chosen")
        for (const other of [held,card,mounted]) verify(!other.activeFocusOnTab,other.objectName)
        player.forceActiveFocus()
        keyClick(Qt.Key_Down)
        compare(form.choice,"volume:car","Down skips a storage that cannot be written")
        verify(card.activeFocus && card.Accessible.checked && card.activeFocusOnTab)
        keyClick(Qt.Key_Down)
        compare(form.choice,"mounted")
        verify(mounted.activeFocus)
        keyClick(Qt.Key_Down)
        compare(form.choice,"mounted","the last storage stays")
        keyClick(Qt.Key_Up)
        compare(form.choice,"volume:car")
        player.forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(form.choice,"storage")
        mounted.forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare(form.choice,"mounted","Enter chooses too")
        player.Accessible.pressAction()
        compare(form.choice,"storage")
        compare(DeviceSync.chosenDestinations,[],"none of it reaches the facade before Save")
        wait(20)
        // Tab goes on through the name, the folder, Save and Back.
        const name = child("deviceProfileName"), folder = child("deviceManagedFolder"), save = child("deviceCreateProfile"), back = child("devicePairingBack")
        name.text = "Travel card"
        player.forceActiveFocus()
        keyClick(Qt.Key_Tab)
        verify(name.editing,"the name is the next stop")
        keyClick(Qt.Key_Tab)
        verify(folder.editing,"then the folder")
        keyClick(Qt.Key_Tab)
        verify(save.activeFocus,"then Save")
        keyClick(Qt.Key_Tab)
        verify(back.activeFocus,"then Back")
        for (const [item, words] of [[save,"Save profile"],[back,"Back"]]) {
            compare(item.Accessible.role,Accessible.Button,words)
            compare(item.Accessible.name,words)
        }
        compare(name.Accessible.name,"Profile name")
        compare(folder.Accessible.name,"Music folder")
        DeviceSync.lastAction = []
        save.Accessible.pressAction()
        compare(DeviceSync.lastAction,["create","Travel card","Chilpa"])
        DeviceSync.setStatus({busy:true,phase:"discovering",label:"Looking for players…"})
        wait(20)
        verify(player.enabled && card.enabled,"choosing stays open while a task runs: it changes nothing until Save")
        verify(!save.enabled && !back.enabled)
    }
    function test_an_arrow_moves_the_one_tab_stop_with_the_choice() {
        failOnWarning(/activeFocusOnTab/)
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[test.player,test.card,test.mountedFolder]})
        click("deviceAddStorage")
        wait(20)
        const player = child("deviceStorageOption_storage"), card = child("deviceStorageOption_volume:car")
        player.forceActiveFocus()
        keyClick(Qt.Key_Down)
        compare(child("devicePairing").choice,"volume:car")
        verify(card.activeFocus && card.activeFocusOnTab)
        verify(!player.activeFocusOnTab,"one Tab stop")
    }
    function test_a_storage_with_a_profile_names_it_and_a_taken_folder_waits() {
        const owned = Object.assign({},test.player,{managed:[{profile:"profile",name:"Player SD",folder:"Chilpa"}]})
        const folders = Object.assign({},test.mountedFolder,{managed:[{profile:"car",name:"Car folder",folder:"/music/Chosen"}]})
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[owned,test.card,folders]})
        click("deviceAddStorage")
        const option = child("deviceStorageOption_storage")
        verify(findChild(option,"deviceStorageDetail").text.indexOf("Saved as Player SD") >= 0,findChild(option,"deviceStorageDetail").text)
        verify(option.Accessible.name.indexOf("Saved as Player SD") >= 0,option.Accessible.name)
        verify(option.enabled,"a storage with a profile can still be chosen")
        compare(findChild(child("deviceStorageOption_mounted"),"deviceStorageDetail").text.indexOf("Car folder"),-1,"the folder choice is not a storage a profile owns")
        child("deviceProfileName").text = "Second"
        // Opened on the profile's own storage and folder: Save waits and says why.
        const save = child("deviceCreateProfile"), taken = child("devicePairingTaken"), folder = child("deviceManagedFolder")
        verify(!save.enabled)
        verify(taken.visible)
        compare(taken.text,"Player SD already manages this folder.")
        compare(save.Accessible.description,taken.text)
        folder.text = " /Chilpa/ "
        verify(!save.enabled,"the same folder written another way is the same folder")
        folder.text = "chilpa"
        verify(!save.enabled,"a player compares names without case, as FAT and exFAT do")
        compare(taken.text,"Player SD already manages this folder.")
        folder.text = "CHILPA//"
        verify(!save.enabled)
        folder.text = "Chilpa 2"
        verify(save.enabled)
        verify(!taken.visible)
        click("deviceCreateProfile")
        compare(DeviceSync.lastAction,["create","Second","Chilpa 2"])
        // A folder on this computer that a profile keeps waits as well.
        const mounted = child("deviceStorageOption_mounted")
        mouseClick(mounted,mounted.width / 2,mounted.height / 2)
        wait(20)
        SystemDialogs.answer = "file:///music/Chosen"
        click("deviceChooseFolder")
        verify(!save.enabled)
        compare(taken.text,"Car folder already manages this folder.")
        SystemDialogs.answer = "/music/chosen"
        click("deviceChooseFolder")
        verify(save.enabled,"a path on this computer is compared as it is")
        SystemDialogs.answer = "/music/Other"
        click("deviceChooseFolder")
        verify(save.enabled)
        verify(!taken.visible)
    }
    function test_a_taken_folder_folds_case_like_the_engine() {
        const shared = Object.assign({},test.player,{managed:[{profile:"a",name:"Upper",folder:"Music"},{profile:"b",name:"Lower",folder:"music"},{profile:"c",name:"Accents",folder:"Ñandú/Álbumes"}]})
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[shared]})
        click("deviceAddStorage")
        wait(20)
        child("deviceProfileName").text = "Another"
        const save = child("deviceCreateProfile"), taken = child("devicePairingTaken"), folder = child("deviceManagedFolder")
        folder.text = "ñANDÚ/álbumes"
        verify(!save.enabled,"accented letters fold too")
        compare(taken.text,"Accents already manages this folder.")
        folder.text = "MUSIC"
        verify(save.enabled,"a name two profiles share in different case matches only exactly")
        folder.text = "music"
        verify(!save.enabled)
        compare(taken.text,"Lower already manages this folder.")
    }
    function test_a_first_run_keeps_what_was_typed_and_the_keyboard_through_every_task() {
        firstRun()
        const form = child("devicePairing")
        const option = child("deviceStorageOption_volume:car")
        mouseClick(option,option.width / 2,option.height / 2)
        const name = child("deviceProfileName"), folder = child("deviceManagedFolder")
        name.text = "Travel card"
        folder.text = "Music"
        name.focusInput()
        verify(name.editing)
        for (const [phase, label] of [["pairing","Adding storage…"],["discovering","Looking for players…"],["releasing","Releasing the player…"],["reconnecting","Looking for players…"]]) {
            DeviceSync.setStatus({phase:phase,busy:true,label:label})
            wait(20)
            compare(child("devicePairing"),form,phase + " keeps the same form")
            verify(form.visible,phase)
            compare(buttonsSaying("Cancel"),1,phase + " offers its Cancel")
            DeviceSync.setStatus({phase:"idle",busy:false,label:""})
            wait(20)
            compare(child("devicePairing"),form,phase)
            compare(name.text,"Travel card",phase)
            compare(folder.text,"Music",phase)
            verify(option.Accessible.checked,phase)
            verify(name.editing,phase + " gives the keyboard back to the name")
        }
        // A first pairing that fails keeps the form and what was typed.
        click("deviceCreateProfile")
        compare(DeviceSync.lastAction,["create","Travel card","Music"])
        DeviceSync.setStatus({phase:"pairing",busy:true,label:"Adding storage…"})
        DeviceSync.setStatus({phase:"error",busy:false,error:{message:"The player disconnected.",detail:"",recovery:false}})
        wait(20)
        compare(child("devicePairing"),form)
        compare(name.text,"Travel card")
        verify(child("deviceHeaderNotice").visible,"the failure is said over the form")
        // A player plugged in while the name is typed: the catalog comes back with one more storage.
        name.focusInput()
        keyClick(Qt.Key_End)
        DeviceSync.setStatus({phase:"reconnecting",busy:true,label:"Looking for players…",error:null})
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[{id:"9-1/65537",name:"New player · Internal",player:"New player",storage:"Internal",detail:"",writable:true,kind:"player",profile:"",managed:[]}].concat(DeviceSync.data.destinations)})
        DeviceSync.setStatus({phase:"idle",busy:false,label:""})
        wait(20)
        keyClick(Qt.Key_S)
        compare(name.text,"Travel cards")
        verify(name.editing)
        verify(child("deviceStorageOption_volume:car").Accessible.checked)
        verify(child("deviceStorageOption_9-1/65537").visible)
    }
    function test_choosing_a_storage_keeps_a_held_player_s_release() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[test.player,test.card,test.mountedFolder]})
        DeviceSync.setStatus({phase:"idle",error:test.kde})
        click("deviceAddStorage")
        wait(20)
        const card = child("deviceStorageOption_volume:car")
        mouseClick(card,card.width / 2,card.height / 2)
        wait(20)
        verify(child("deviceHeaderNotice").visible,"the held player's notice stays over the form")
        compare(shownCount("deviceReleasePlayer"),1)
        // Save makes the card the active storage; the facade keeps the release (it does, mocked here).
        child("deviceProfileName").text = "Travel card"
        click("deviceCreateProfile")
        compare(DeviceSync.status.destination,"volume:car")
        wait(20)
        compare(shownCount("deviceReleasePlayer"),1,"after Save")
        click("devicePairingBack")
        compare(DeviceSync.status.destination,"storage")
        wait(20)
        compare(shownCount("deviceReleasePlayer"),1,"and after Back")
    }
    function test_the_keyboard_stays_on_its_storage_across_each_republish() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[test.player,test.card,test.mountedFolder]})
        click("deviceAddStorage")
        wait(20)
        const form = child("devicePairing")
        const player = child("deviceStorageOption_storage"), card = child("deviceStorageOption_volume:car")
        player.forceActiveFocus()
        keyClick(Qt.Key_Down)
        verify(card.activeFocus)
        // A storage event republishes the catalog between two presses, then a new player comes first.
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[Object.assign({},test.player,{detail:"39 GiB available of 64 GiB"}),test.card,test.mountedFolder]})
        wait(20)
        compare(child("deviceStorageOption_volume:car"),card,"the same row, not a new one")
        verify(card.activeFocus)
        keyClick(Qt.Key_Down)
        compare(form.choice,"mounted")
        const mounted = child("deviceStorageOption_mounted")
        verify(mounted.activeFocus)
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[{id:"9-1/65537",name:"New player · Internal",player:"New player",storage:"Internal",detail:"",writable:true,kind:"player",profile:""},test.player,test.card,test.mountedFolder]})
        wait(20)
        compare(child("deviceStorageOption_mounted"),mounted)
        verify(mounted.activeFocus)
        keyClick(Qt.Key_Up)
        compare(form.choice,"volume:car","Up follows the order on screen")
        verify(card.activeFocus)
        verify(card.activeFocusOnTab && !mounted.activeFocusOnTab,"one Tab stop")
    }
    function test_pairing_without_a_storage_says_so_and_cannot_save() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[]})
        DeviceSync.setStatus({destination:""})
        click("deviceAddStorage")
        verify(child("devicePairingEmpty").visible,"no storage connected is said")
        child("deviceProfileName").text = "Travel card"
        verify(!child("deviceCreateProfile").enabled)
        compare(child("devicePairingArt").kind,"player")
        DeviceSync.setStatus({busy:true,phase:"discovering",label:"Looking for players…"})
        wait(20)
        verify(!child("devicePairingEmpty").visible,"while players are looked for, the task row speaks")
        DeviceSync.setStatus({busy:false,phase:"idle"})
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[test.card]})
        wait(20)
        const card = child("deviceStorageOption_volume:car")
        mouseClick(card,card.width / 2,card.height / 2)
        verify(child("deviceCreateProfile").enabled)
        // The card is unplugged: the choice it leaves cannot be saved to.
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[]})
        wait(20)
        verify(!child("deviceCreateProfile").enabled,"a storage the list does not have any more cannot be saved to")
    }
    function test_the_form_fits_a_phone_and_long_names_stay_in_their_row() {
        const long = Object.assign({},test.card,{name:"A memory card with a name far longer than any phone is wide · Memory card"})
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[test.player,long,test.mountedFolder]})
        page.width = 360; page.height = 558
        page.creating = true
        wait(40)
        const form = child("devicePairing")
        for (const id of ["storage","volume:car","mounted"]) {
            const option = child("deviceStorageOption_" + id)
            const at = option.mapToItem(page,0,0)
            verify(at.x >= 0 && at.x + option.width <= page.width,id + " fits across")
        }
        const title = findChild(child("deviceStorageOption_volume:car"),"deviceStorageTitle")
        verify(title.truncated,"a long name is cut, not drawn outside its row")
        verify(title.x + title.width <= child("deviceStorageOption_volume:car").width)
        compare(child("devicePairingArt").width,Metrics.deviceArtCompactWidth)
        verify(form.contentHeight > form.height,"the form scrolls on a phone")
        form.contentY = form.contentHeight - form.height
        wait(20)
        const save = child("deviceCreateProfile")
        const y = save.mapToItem(page,0,0).y
        verify(y >= 0 && y + save.height <= page.height,"Save is reachable")
        page.width = 900; page.height = 800
        wait(40)
        const art = child("devicePairingArt"), first = child("deviceStorageOption_storage")
        compare(art.width,Metrics.deviceArtWidth)
        verify(first.mapToItem(page,0,0).x > art.mapToItem(page,0,0).x + art.width,"a wide window keeps the art beside the steps")
    }
    function test_tab_keeps_the_pairing_form_s_focus_in_sight_on_a_phone() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{destinations:[test.player,test.card,test.mountedFolder]})
        page.width = 360; page.height = 558
        click("deviceAddStorage")
        wait(40)
        const form = child("devicePairing")
        verify(form.narrow)
        verify(form.contentHeight > form.height,"the form scrolls on a phone")
        child("deviceProfileName").text = "Travel card"
        const seen = name => { const item = child(name), top = item.mapToItem(form,0,0).y; return top >= -0.5 && top + item.height <= form.height + 0.5 }
        child("deviceStorageOption_storage").forceActiveFocus()
        for (const name of ["deviceProfileName","deviceManagedFolder","deviceCreateProfile","devicePairingBack"]) {
            keyClick(Qt.Key_Tab)
            verify(child(name).activeFocus || child(name).editing === true,name + " takes the keyboard")
            tryVerify(() => seen(name),1000,name + " is in sight when it takes the keyboard")
        }
        for (const name of ["deviceCreateProfile","deviceManagedFolder","deviceProfileName","deviceStorageOption_storage"]) {
            keyClick(Qt.Key_Tab,Qt.ShiftModifier)
            verify(child(name).activeFocus || child(name).editing === true,name + " takes the keyboard going back")
            tryVerify(() => seen(name),1000,name + " is in sight going back")
        }
    }
    function test_the_profiles_fit_a_phone_or_scroll() {
        const many = []
        for (let at = 0; at < 8; at++) many.push({id:"p" + at,name:"A profile with a rather long name " + at,connected:at % 2 === 0,detail:"FiiO M21 · SanDisk microSD",folder:"/run/media/me/CARD/Chilpa"})
        DeviceSync.data = Object.assign({},DeviceSync.data,{profiles:many,profile_enabled:many.map(() => true)})
        page.width = 360; page.height = 558
        wait(20)
        const manager = child("deviceProfiles")
        // The modal sizes to its window, not to the screen beside the sidebar: its own width decides.
        manager.parent = createTemporaryQmlObject("import QtQuick; Item { width: 1000; height: 758 }",test)
        verify(!manager.narrow,"a modal with room keeps the status column")
        // A phone's window.
        manager.parent = createTemporaryQmlObject("import QtQuick; Item { width: 360; height: 558 }",test)
        verify(manager.narrow)
        manager.open()
        tryCompare(manager,"opened",true)
        const show = findChild(manager,"deviceShowOfflineProfiles")
        mouseClick(show,show.width / 2,show.height / 2)
        verify(manager.x >= 0 && manager.y >= 0 && manager.x + manager.width <= 360 && manager.y + manager.height <= 558,"the modal fits the window")
        const list = findChild(manager,"deviceProfileList")
        tryVerify(() => list.itemAtIndex(1) !== null)
        for (const at of [0,1]) {
            const row = list.itemAtIndex(at)
            for (const name of ["deviceProfileDetail","deviceRemoveProfile","deviceProfileDot"]) {
                const item = findChild(row,name), x = item.mapToItem(row,0,0).x
                verify(item.width > 0 && x >= 0 && x + item.width <= row.width + 0.5,name + " fits its row")
            }
            verify(!findChild(row,"deviceProfileStatus").visible,"a narrow row keeps the dot")
        }
        compare(findChild(list.itemAtIndex(0),"deviceProfileDetail").text,"Connected · FiiO M21 · SanDisk microSD · /run/media/me/CARD/Chilpa","and says its status in words")
        compare(findChild(list.itemAtIndex(1),"deviceProfileDetail").text.indexOf("Offline · "),0)
        const viewport = manager.contentItem, close = child("deviceProfilesClose")
        if (viewport.contentHeight > viewport.height) {
            verify(viewport.interactive,"a modal taller than the window scrolls")
            viewport.contentY = viewport.contentHeight - viewport.height
            wait(20)
        }
        const top = close.mapToItem(viewport,0,0).y
        verify(top >= 0 && top + close.height <= viewport.height + 0.5,"Close is in reach")
        compare(close.Accessible.role,Accessible.Button)
        compare(close.Accessible.name,"Close")
        manager.close()
    }
    function test_an_incoming_album_opens_sync_and_clears_the_picker_filter() {
        compare(page.section,"device")
        DeviceSync.useTracks("[42,43]")
        compare(page.section,"sync")
        compare(child("deviceSelectionSearch").text,"")
        child("deviceSelectionSearch").text = "An older filter"
        DeviceSync.useTracks("[42,43]")
        compare(child("deviceSelectionSearch").text,"")
    }
    function test_incoming_music_while_this_computer_s_record_is_open_lands_in_sync() {
        offline()
        DeviceSync.setStatus({phase:"browsing",busy:true})
        DeviceSync.closeBrowser()
        DeviceSync.useTracks("[42,43]")
        DeviceSync.setStatus({phase:"reconnecting",busy:true})
        DeviceSync.setStatus({phase:"idle",busy:false})
        compare(page.section,"sync")
        bounds(child("deviceSelections"))
        compare(child("deviceSelectionSearch").text,"")
    }
    function test_this_computer_s_record_keeps_its_read_only_controls() {
        offline()
        DeviceSync.music = Object.assign({},DeviceSync.music,{pages:2,can_back:false,notice:"Last synced with Chilpa. Files changed elsewhere may differ."})
        wait(20)
        click("deviceMusicNextPage")
        compare(DeviceSync.lastAction,["browserPage",1])
        child("deviceBrowserSearch").text = "Record"
        compare(DeviceSync.lastAction,["browserFilter","Record"])
        click("deviceBrowserReload")
        compare(DeviceSync.lastAction,["browse","recorded"])
        for (const view of ["music","artists","albums","tracks","playlists"]) {
            child("deviceBrowserView").picked(view)
            compare(DeviceSync.lastAction,["browserView",view])
        }
        for (const size of [[360,558],[660,558],[1000,758]]) {
            page.width = size[0]; page.height = size[1]; wait(20)
            bounds(child("deviceMusicList")); bounds(child("deviceBrowserSearch"))
        }
    }
    function test_rows_of_this_computer_s_record_keep_their_id_when_reused() {
        offline()
        const list = child("deviceMusicList")
        for (let cycle = 0; cycle < 12; ++cycle) {
            for (const kind of ["artist","album","playlist"]) {
                const id = kind + ":" + cycle
                DeviceSync.music = {source:"recorded",title:"Card",recorded:true,view:"artists",rows:[{id:id,title:kind,detail:"A group",kind:kind,open:true}],page:0,pages:1}
                tryVerify(() => list.itemAtIndex(0) !== null && list.itemAtIndex(0).entry?.id === id)
                const button = findChild(list.itemAtIndex(0),"deviceMusicOpen")
                verify(button !== null)
                button.clicked()
                compare(DeviceSync.lastAction,["album",id])
            }
        }
    }
    // Every Cancel the screen draws: the task row's, the Device read's and Changes' own.
    function cancels() { return shownCount("deviceTaskCancel") + shownCount("deviceReadCancel") + shownCount("deviceCancel") }
    function test_every_task_offers_one_cancel_wherever_it_runs() {
        const cases = [["discovering","Looking for players…",0],["releasing","Releasing the player…",0],["loading","Loading device profiles…",0],
            ["browsing","Loading music…",1],["selecting","Reading Library selection…",1],["discovering","Looking for players…",1],["reading","Reading the player…",1],["discovering","Looking for players…",2]]
        for (const [phase, label, at] of cases) {
            child("deviceSections").activated(at)
            DeviceSync.setStatus({phase:phase,busy:true,label:label})
            wait(20)
            const where = phase + " in " + page.section
            compare(cancels(),1,where + " offers one Cancel")
            verify(child("deviceTaskRow").visible,where)
            compare(child("deviceTaskLabel").text,label)
            compare(child("deviceTaskRow").Accessible.name,label)
            compare(child("deviceTaskCancel").Accessible.role,Accessible.Button)
            DeviceSync.lastAction = []
            click("deviceTaskCancel")
            compare(DeviceSync.lastAction,["cancel"],where)
            DeviceSync.setStatus({phase:"cancelling",label:"Cancelling…"})
            wait(20)
            verify(!child("deviceTaskCancel").enabled,"a cancel already asked waits")
            DeviceSync.lastAction = []
            child("deviceTaskCancel").Accessible.pressAction()
            compare(DeviceSync.lastAction,[])
            DeviceSync.setStatus({phase:"idle",busy:false,label:"Choose music for this storage"})
            wait(20)
            compare(cancels(),0,"nothing to cancel once " + where + " ends")
            verify(!child("deviceTaskRow").visible)
        }
    }
    function test_a_task_with_its_own_cancel_gets_no_second_one() {
        DeviceSync.setDevice({loading:true})
        DeviceSync.setStatus({phase:"reading",busy:true,label:"Reading the player…"})
        wait(20)
        compare(cancels(),1,"the Device read offers its own")
        verify(child("deviceReadCancel").visible)
        verify(!child("deviceTaskRow").visible)
        DeviceSync.setDevice({loading:false})
        DeviceSync.setStatus({phase:"preparing",label:"Reviewing changes…",review_stage:"selection",review_stage_label:"Resolving selected music"})
        child("deviceSections").activated(2)
        wait(20)
        compare(cancels(),1,"the review offers its own")
        verify(!child("deviceTaskRow").visible)
        DeviceSync.setStatus({phase:"transferring",review_stage:"",label:"Syncing music…",total:3,completed:1,progress:0.3})
        wait(20)
        compare(cancels(),1,"the transfer offers its own")
        DeviceSync.setStatus({phase:"cancelling",label:"Cancelling…"})
        wait(20)
        compare(cancels(),1,"so does a transfer being cancelled")
        child("deviceSections").activated(1)
        wait(20)
        compare(cancels(),1,"Sync shows the task row for the transfer")
        verify(child("deviceTaskRow").visible)
    }
    function test_pairing_offers_cancel_and_keeps_the_form() {
        click("deviceAddStorage")
        compare(buttonsSaying("Cancel"),0,"the form leaves with Back, so Cancel only ever stops a task")
        compare(buttonsSaying("Back"),1)
        child("deviceProfileName").text = "Travel card"
        click("deviceCreateProfile")
        compare(DeviceSync.lastAction,["create","Travel card","Chilpa"],"today's default storage and folder")
        DeviceSync.setStatus({phase:"pairing",busy:true,label:"Adding storage…"})
        wait(20)
        verify(page.creating)
        compare(cancels(),1)
        compare(buttonsSaying("Cancel"),1,"one visible Cancel while the task runs: the task row's")
        verify(!child("devicePairingBack").enabled,"Back waits for the task")
        compare(child("deviceTaskLabel").text,"Adding storage…")
        click("deviceTaskCancel")
        compare(DeviceSync.lastAction,["cancel"])
        DeviceSync.setStatus({phase:"cancelled",busy:false,label:"Sync cancelled"})
        compare(child("deviceProfileName").text,"Travel card","the form keeps what was typed")
    }
    function test_re_entering_with_an_interrupted_sync_opens_changes_to_recover_it() {
        page.destroy(); page = null; wait(1)
        // Coming back, the facade reloads the view and restores the interrupted sync's error.
        DeviceSync.setStatus({phase:"loading",busy:true,error:null})
        page = createTemporaryObject(surface,test,{width:900,height:800})
        verify(page)
        wait(20)
        compare(page.section,"device")
        DeviceSync.setStatus({phase:"error",busy:false,error:{message:"An interrupted sync needs recovery before reviewing new changes.",detail:"",recovery:true}})
        compare(page.section,"changes","an interrupted sync goes where it is recovered")
        wait(20)
        compare(shownCount("deviceRecover"),1)
        verify(!child("deviceHeaderNotice").visible)
    }
    function test_cancelling_a_read_or_a_browse_ends_where_it_began() {
        DeviceSync.setStatus({phase:"loading",busy:true})
        DeviceSync.setStatus({phase:"review",busy:false,plan:"kept",can_sync:true})
        compare(page.section,"device")
        DeviceSync.setDevice({loaded:false,loading:true})
        DeviceSync.setStatus({phase:"reading",busy:true,label:"Reading the player…"})
        click("deviceReadCancel")
        compare(DeviceSync.lastAction,["cancel"])
        DeviceSync.setStatus({phase:"cancelling",label:"Cancelling…"})
        // The facade puts the review back and says the read was cancelled.
        DeviceSync.setDevice({loading:false,error:{message:"Reading the player was cancelled.",detail:"",recovery:false}})
        DeviceSync.setStatus({phase:"review",busy:false,label:"Ready to sync"})
        compare(page.section,"device","a cancelled read stays on Device")
        verify(child("deviceReadError").visible)
        child("deviceSections").activated(1)
        DeviceSync.browse("list-0")
        DeviceSync.setStatus({phase:"browsing",busy:true,label:"Loading music…"})
        DeviceSync.setStatus({phase:"cancelling",label:"Cancelling…"})
        DeviceSync.setStatus({phase:"review",busy:false,label:"Ready to sync"})
        compare(page.section,"sync","a cancelled browse stays on Sync")
        DeviceSync.setStatus({phase:"preparing",busy:true,label:"Reviewing changes…"})
        DeviceSync.setStatus({phase:"cancelling",label:"Cancelling…"})
        DeviceSync.setStatus({phase:"idle",busy:false})
        compare(page.section,"sync")
    }
    function test_visual_review() {
        if (!captureVisuals) return
        page.width = 900; page.height = 760
        wait(40)
        grabImage(page).save("/tmp/chilpa-dap-device-dark.png")
        child("deviceSections").activated(1); wait(40)
        grabImage(page).save("/tmp/chilpa-dap-sync-dark.png")
        DeviceSync.setStatus({phase:"review",plan:"review",label:"Ready to sync",summary:"2 to copy · 0 to update · 1 to remove",removals:1,removals_managed:1,can_sync:true,required:"24 MiB"})
        wait(40)
        grabImage(page).save("/tmp/chilpa-dap-changes-dark.png")
        ThemeModel.palette = Object.assign({},ThemeModel.palette,{"surface.window":"#fcfcfc","surface.pane":"#fcfcfc","surface.panel":"#f4f5f6","surface.raised":"#ffffff","text.primary":"#232629","text.secondary":"#707d8a","text.tertiary":"#9aa3ab","stroke.hairline":"#dddddd","fill.field":"#eeeeee","state.selected":"#e7e7e7","state.stripe":"#f4f4f4","row.selected":"#f3e5e6","accent":"#a3161f"})
        ThemeModel.rev++; wait(40)
        grabImage(page).save("/tmp/chilpa-dap-changes-light.png")
        child("deviceSections").activated(0); wait(40)
        grabImage(page).save("/tmp/chilpa-dap-device-light.png")
    }
}
