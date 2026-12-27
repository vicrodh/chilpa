import QtQuick
import QtTest
import app.chilpa.devices
import app.chilpa.kit
import "../../qml/Screens"
import "../../qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

TestCase {
    id: test
    name: "DeviceSyncSection"
    when: windowShown
    visible: true
    width: 1280
    height: 900
    property var page: null
    Component { id: surface; DeviceSyncScreen { Rectangle { anchors.fill: parent; color: Theme.color.surfaceWindow; z: -1 } } }
    readonly property var player: ({id:"storage",name:"Player · Memory card",player:"Player",storage:"Memory card",capacity:"64 GiB",available:"40 GiB",detail:"",writable:true,kind:"player",profile:"profile"})
    function init() {
        DeviceSync.status = {phase:"idle",busy:false,profile:"profile",destination:"storage",label:"Choose music for this storage",remove_unselected:false,plan:"",removals:0,error:null}
        DeviceSync.data = {has_profiles:true,can_review:true,profile_folder:"Chilpa",storage_notice:"",profile_enabled:[true],profiles:[{id:"profile",name:"Player SD",connected:true,detail:"Player · Memory card",folder:"Chilpa",kind:"player"}],destinations:[test.player],options:selections(80),selected:"1 selection",selection_total:80,change_count:3,page_count:2}
        DeviceSync.deviceData = {loaded:true,loading:false,error:null,kind:"player",rows:[],staged:[],staged_count:0,space:{}}
        DeviceSync.lastAction = []
        DeviceSync.music = ({})
        ThemeModel.palette = {"surface.window":"#1b1e20","surface.panel":"#232629","text.primary":"#fcfcfc","text.secondary":"#a1a9b1","text.tertiary":"#6e767e","stroke.hairline":"#34373a","fill.field":"#2b2e30","state.selected":"#34373a","state.stripe":"#212426","row.selected":"#3d2225","accent":"#d8323a","text.onAccent":"#ffffff","status.negative":"#e5606d","status.positive":"#27ae60","overlay.button":"#202020","overlay.ink":"#f0f0f0"}
        ThemeModel.rev++
        page = createTemporaryObject(surface,test,{width:900,height:800})
        verify(page)
        wait(40)
        child("deviceSections").activated(1)
        wait(20)
    }
    function cleanup() { if (page) page.destroy(); page = null; wait(1) }
    function selections(count) {
        const rows = []
        for (let at = 0; at < count; at++) rows.push({id:"list-" + at,name:"Evening collection " + (at + 1),description:at % 2 ? "genre:Jazz year:1960..1989" : "24 tracks",checked:at === 0,kind:at % 2 ? "query" : "playlist",art:""})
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
    function cardAt(index) { const list = child("deviceSelections"); tryVerify(() => list.itemAtIndex(index) !== null); return list.itemAtIndex(index) }
    function showList() {
        click("deviceSelectionList")
        tryVerify(() => findChild(page,"deviceSelections") !== null && findChild(page,"deviceSelections").cellWidth === undefined,5000,"the list replaced the cards")
        const list = child("deviceSelections")
        tryVerify(() => list.itemAtIndex(1) !== null)
        return list
    }

    // The Library stages first and opens the screen after: a screen that did not exist yet still
    // opens on Sync, for an album and for an episode, and only the screen that follows the request.
    function test_music_sent_before_the_screen_exists_opens_it_on_sync() {
        for (const send of [() => DeviceSync.useTracks("[42,43]"), () => DeviceSync.useEpisode("feed","episode-1")]) {
            page.destroy()
            page = null
            tryVerify(() => DeviceSync.enters === DeviceSync.leaves,1000,"no screen is open")
            verify(send())
            page = createTemporaryObject(surface,test,{width:900,height:800})
            verify(page)
            wait(40)
            compare(page.section,"sync","the screen opens where the music was sent")
            verify(child("deviceSelections").visible)
        }
        page.destroy()
        page = null
        tryVerify(() => DeviceSync.enters === DeviceSync.leaves)
        page = createTemporaryObject(surface,test,{width:900,height:800})
        wait(40)
        compare(page.section,"device","the request opened one screen, not every screen after it")
    }
    function test_kinds_search_and_pages_use_the_facade_and_keep_the_selection() {
        const selected = DeviceSync.data.options[0].checked
        click("deviceSelectionView_playlists")
        compare(DeviceSync.lastAction,["selectionKind","playlists"])
        DeviceSync.data = Object.assign({},DeviceSync.data,{selection_kind:"playlists",selection_pages:3,selection_page:0})
        wait(20)
        verify(Qt.colorEqual(child("deviceSelectionView_playlists").color,Theme.color.textPrimary))
        click("deviceSelectionsNextPage")
        compare(DeviceSync.lastAction,["selectionPage",1])
        child("deviceSelectionSearch").text = "Evening"
        compare(DeviceSync.lastAction,["filter","Evening"])
        compare(DeviceSync.data.options[0].checked,selected)
        compare(child("deviceSelectionCount").text,"80 shown")
        DeviceSync.setStatus({busy:true,phase:"preparing"})
        compare(child("deviceSelectionView_playlists").enabled,false)
        compare(child("deviceSelectionsNextPage").enabled,false)
    }
    function test_cards_check_on_the_cover_and_open_with_their_trail() {
        const card = cardAt(0)
        mouseClick(findChild(card,"deviceTileCheck"))
        compare(DeviceSync.lastAction,["toggle","list-0"])
        mouseClick(card,card.width / 2,card.width / 2)
        compare(DeviceSync.lastAction,["browse","list-0"])
        compare(child("deviceBrowserTrail").text,"Sync › All › Evening music")
        const albums = child("deviceMusicList")
        tryCompare(albums,"count",1)
        tryVerify(() => albums.itemAtIndex(0) !== null)
        const album = findChild(albums.itemAtIndex(0),"deviceMusicOpen")
        album.forceActiveFocus()
        verify(findChild(album,"deviceMusicFocusRing").visible)
        keyClick(Qt.Key_Space)
        compare(DeviceSync.lastAction,["album","album:0"])
        tryCompare(albums,"count",2)
        DeviceSync.music = Object.assign({},DeviceSync.music,{rows:[{id:"track:0",title:"So What",detail:"Miles Davis · Kind of Blue",number:1,kind:"track",open:false}]})
        tryVerify(() => albums.itemAtIndex(0) !== null && albums.itemAtIndex(0).entry.id === "track:0")
        compare(findChild(albums.itemAtIndex(0),"deviceTrackNumber").font.pointSize,Type.section,"track numbers are large")
        click("deviceBrowserBack")
        click("deviceBrowserBack")
        bounds(child("deviceSelections"))
    }
    function test_selection_changes_keep_the_card_and_the_scroll_position() {
        const list = child("deviceSelections")
        list.contentY = 500
        wait(30)
        const at = list.indexAt(list.width / 2,list.contentY + list.height / 2)
        const card = list.itemAtIndex(at)
        verify(card)
        const position = list.contentY
        const rows = DeviceSync.data.options.slice()
        rows[at] = Object.assign({},rows[at],{checked:!rows[at].checked})
        DeviceSync.data = Object.assign({},DeviceSync.data,{options:rows})
        wait(30)
        compare(list.itemAtIndex(at),card)
        compare(list.contentY,position)
        compare(card.checked,rows[at].checked)
    }
    function test_the_list_keeps_rows_with_their_check() {
        click("deviceSelectionList")
        compare(page.syncGrid,false)
        tryVerify(() => findChild(page,"deviceSelections") !== null && findChild(page,"deviceSelections").cellWidth === undefined,5000,"the list replaced the cards")
        const list = child("deviceSelections")
        tryVerify(() => list.itemAtIndex(0) !== null)
        const check = findChild(list.itemAtIndex(0),"deviceSelectionCheck")
        mouseClick(check,check.width / 2,check.height / 2)
        compare(DeviceSync.lastAction,["toggle","list-0"])
        verify(check.checked,"the check waits for the facade instead of flipping by itself")
    }
    function test_cards_wear_the_library_cover_or_the_kind_s_glyph() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{options:[{id:"tracks:1",name:"Kind of Blue",description:"Miles Davis · 5 tracks",checked:true,kind:"tracks",art:"file:///covers/kind.jpg"},{id:"query:1",name:"Jazz",description:"genre:Jazz",checked:false,kind:"query",art:""}]})
        tryVerify(() => cardAt(0) && cardAt(0).art.toString() === "file:///covers/kind.jpg")
        tryVerify(() => cardAt(1) && cardAt(1).glyph === Icons.filter)
    }
    function test_review_from_sync_opens_changes() {
        click("devicePreview")
        compare(DeviceSync.lastAction,["preview",false])
        compare(page.section,"changes")
    }
    function test_connection_refresh_preserves_the_filter_and_the_scroll() {
        // A review kept from before: a reconnect that puts it back leaves the owner in Sync.
        DeviceSync.setStatus({phase:"review",plan:"prepared",label:"Ready to sync",can_sync:true})
        child("deviceSections").activated(1)
        wait(20)
        const search = child("deviceSelectionSearch"), list = child("deviceSelections")
        search.text = "Evening"
        list.contentY = 500
        wait(30)
        const position = list.contentY
        DeviceSync.setStatus({phase:"reconnecting",busy:true})
        DeviceSync.setStatus({phase:"review",busy:false})
        compare(page.section,"sync","a reconnect does not take the owner to Changes")
        compare(DeviceSync.status.plan,"prepared")
        compare(child("deviceSelectionSearch"),search)
        compare(search.text,"Evening")
        compare(child("deviceSelections"),list)
        compare(list.contentY,position)
        child("deviceSections").activated(2)
        verify(child("deviceSyncNow").visible,"the kept review still waits in Changes")
    }
    function test_a_missing_storage_keeps_review_off_and_says_why() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{can_review:false,storage_notice:"The saved storage is not connected.",destinations:[]})
        DeviceSync.setStatus({destination:""})
        wait(20)
        compare(child("devicePreview").enabled,false)
        compare(child("deviceSyncStorageNotice").text,"The saved storage is not connected.")
        DeviceSync.data = Object.assign({},DeviceSync.data,{can_review:true,storage_notice:"",destinations:[test.player]})
        DeviceSync.setStatus({destination:"storage"})
        wait(20)
        verify(child("devicePreview").enabled)
        verify(!child("deviceSyncStorageNotice").visible)
    }
    function test_also_removing_unselected_music_is_asked_with_its_reason() {
        const pruning = child("deviceRemoveUnselected")
        mouseClick(pruning,pruning.width / 2,pruning.height / 2)
        compare(DeviceSync.lastAction,["removals",true])
        compare(pruning.Accessible.description.indexOf("Unselected playlists"),0)
    }
    function test_the_sync_section_fits_from_a_phone_to_a_desktop() {
        for (const size of [[360,558],[660,558],[1000,758]]) {
            page.width = size[0]; page.height = size[1]; wait(20)
            bounds(child("deviceSelections")); bounds(child("devicePreview")); bounds(child("deviceSelectionSearch"))
        }
    }
    // The floor is what the screen promises a DAP: one whole card row in the grid, two rows in the list.
    // The bar and the count scroll away with the list to give it that height, and come back with it.
    function scrollsWithTheList(view, rowHeight) {
        const head = child("deviceSelectionHead")
        fuzzyCompare(head.mapToItem(view,0,0).y,0,0.5,"at the top the bar sits over the first row")
        view.contentY = view.originY
        wait(20)
        verify(head.mapToItem(view,0,head.height).y <= 0.5,"the bar and the count scroll away with the list")
        const first = view.itemAtIndex(0).mapToItem(view,0,0).y
        verify(first >= -0.5 && first + rowHeight <= view.height + 0.5,"a whole row in sight under them: " + first + " + " + rowHeight + " of " + view.height)
        const search = child("deviceSelectionSearch")
        search.forceActiveFocus()
        tryVerify(() => search.mapToItem(view,0,0).y >= -0.5 && search.mapToItem(view,0,search.height).y <= view.height + 0.5,1000,"the keyboard brings the search back")
    }
    function test_a_phone_keeps_one_card_row_in_sight() {
        page.width = 360; page.height = 558; wait(20)
        const grid = child("deviceSelections")
        bounds(grid); bounds(child("devicePreview")); bounds(child("deviceRemoveUnselected"))
        verify(grid.height >= grid.cellHeight,"the cards keep one row of height: " + grid.height + " of " + grid.cellHeight)
        scrollsWithTheList(grid,grid.cellHeight)
    }
    function test_a_phone_keeps_two_rows_of_the_list_in_sight() {
        page.width = 360; page.height = 558; wait(20)
        const list = showList()
        bounds(list); bounds(child("devicePreview")); bounds(child("deviceRemoveUnselected"))
        verify(list.height >= DeviceLayout.rowHeight * 2,"the rows keep two rows of height: " + list.height)
        scrollsWithTheList(list,DeviceLayout.rowHeight * 2)
    }
    // With more than a page of selections the pager joins the foot and the floor still holds.
    function test_a_phone_keeps_one_card_row_with_the_pager_in() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{selection_pages:2,selection_page:0})
        page.width = 360; page.height = 558; wait(20)
        const grid = child("deviceSelections")
        verify(child("deviceSelectionPager").visible)
        bounds(grid); bounds(child("devicePreview")); bounds(child("deviceSelectionsNextPage")); bounds(child("deviceRemoveUnselected"))
        verify(grid.height >= grid.cellHeight,"the cards keep one row of height: " + grid.height + " of " + grid.cellHeight)
        compare(child("deviceSelectionCount").text,"80 shown · 1 selection","the selected count goes over the list")
        scrollsWithTheList(grid,grid.cellHeight)
    }
    function test_the_keyboard_never_lands_out_of_sight_on_a_phone() {
        page.width = 360; page.height = 558; wait(20)
        for (const grid of [true,false]) {
            // The toggle is clicked where it can be seen: back at the top first.
            const cards = child("deviceSelections")
            cards.contentY = cards.originY - cards.topMargin
            wait(20)
            const view = grid ? cards : showList()
            view.contentY = view.originY - view.topMargin
            wait(20)
            const inSight = item => { const top = item.mapToItem(view,0,0).y; return top >= -0.5 && top + item.height <= view.height + 0.5 }
            view.forceActiveFocus()
            tryVerify(() => inSight(view.currentItem),1000,(grid ? "the current card" : "the current row") + " is in sight when the list takes the keyboard")
            child("deviceSelectionSearch").forceActiveFocus()
            tryVerify(() => inSight(child("deviceSelectionSearch")),1000,"and the search when it does")
        }
    }
    function test_a_drag_or_the_wheel_over_the_bar_scrolls_the_selections() {
        page.width = 360; page.height = 558; wait(20)
        const grid = child("deviceSelections"), head = child("deviceSelectionHead"), count = child("deviceSelectionCount"), word = child("deviceSelectionView_queries")
        const scrolled = () => grid.contentY - grid.originY + grid.topMargin
        const rest = () => { grid.cancelFlick(); grid.contentY = grid.originY - grid.topMargin; wait(20); compare(scrolled(),0) }
        const starts = [[head,head.width - 4,count.mapToItem(head,0,count.height / 2).y,"a blank part of the bar"],[word,word.width / 2,word.height / 2,"a kind's word"]]
        for (const [item, x, y, what] of starts) {
            rest()
            DeviceSync.lastAction = []
            mouseDrag(item,x,y,0,-100)
            tryVerify(() => scrolled() > 0,1000,"a drag on " + what + " scrolls the selections")
            compare(DeviceSync.lastAction,[],"and chooses nothing")
            rest()
            mouseWheel(item,x,y,0,-120)
            tryVerify(() => scrolled() > 0,1000,"the wheel over " + what + " scrolls them")
        }
    }
    // A click on a row while the keyboard is elsewhere opens that row, where it is: the list does not
    // jump to its current row on the press.
    function test_a_click_on_a_scrolled_row_opens_that_row() {
        page.width = 1000; page.height = 758; wait(20)
        const list = showList()
        child("deviceSelectionSearch").forceActiveFocus()
        list.contentY = list.originY + list.contentHeight - list.height
        wait(40)
        compare(list.currentIndex,0)
        const at = list.indexAt(list.width / 2,list.contentY + list.height / 2)
        verify(at > 10,"a row far from the current one: " + at)
        const row = list.itemAtIndex(at), title = findChild(row,"deviceMusicOpen")
        const before = list.contentY
        DeviceSync.lastAction = []
        mouseClick(title,title.width / 3,title.height / 2)
        compare(list.contentY,before,"the list stays where it was clicked")
        compare(DeviceSync.lastAction,["browse",DeviceSync.data.options[at].id],"the clicked row opens")
    }
    function test_a_desktop_keeps_the_bar_over_the_list() {
        page.width = 1000; page.height = 758; wait(20)
        for (const grid of [true,false]) {
            const view = grid ? child("deviceSelections") : showList()
            const head = child("deviceSelectionHead")
            verify(head.mapToItem(page,0,head.height).y <= view.mapToItem(page,0,0).y + 0.5,"the bar stays over the list, not on it")
            view.contentY = view.originY + DeviceLayout.rowHeight
            wait(20)
            verify(head.mapToItem(page,0,0).y >= child("deviceBody").y - 0.5,"and does not scroll with it")
        }
    }
    function test_a_wide_window_keeps_the_foot_on_one_line() {
        page.width = 1000; page.height = 758; wait(20)
        const pruning = child("deviceRemoveUnselected"), preview = child("devicePreview")
        const top = pruning.mapToItem(page,0,0).y, other = preview.mapToItem(page,0,0).y
        verify(top < other + preview.height && other < top + pruning.height,"a wide window keeps the foot on one line")
    }
    function test_holding_a_key_on_a_row_does_not_check_then_open() {
        const list = showList()
        list.forceActiveFocus()
        // QtTest cannot mark a press as an auto-repeat: this pins what the handler owns, the button never sees the key.
        keyPress(Qt.Key_Space)
        verify(!findChild(list.currentItem,"deviceMusicOpen").pressed,"the row's own button does not take the key")
        keyRelease(Qt.Key_Space)
        compare(DeviceSync.lastAction,["toggle","list-0"],"the held key checks once")
        verify(DeviceSync.music.source === undefined,"and does not open the selection")
    }
    function test_opening_a_selection_hands_the_keyboard_to_its_list_and_back_returns_it() {
        const grid = child("deviceSelections")
        grid.forceActiveFocus()
        keyClick(Qt.Key_Return)
        const albums = child("deviceMusicList")
        tryVerify(() => albums.activeFocus,5000,"the opened list has the keyboard")
        child("deviceBrowserBack").forceActiveFocus()
        keyClick(Qt.Key_Return)
        tryVerify(() => child("deviceSelections").activeFocus,5000,"the selections get the keyboard back")
        compare(child("deviceSelections").currentIndex,0,"on the row that was opened")
    }

    // What the brief left to the quality bar.
    function test_the_cards_are_one_tab_stop_that_open_with_enter_and_check_with_space() {
        const grid = child("deviceSelections")
        compare(grid.Accessible.role,Accessible.List)
        compare(grid.Accessible.name,"All · 80 shown")
        tryVerify(() => grid.itemAtIndex(1) !== null)
        verify(grid.activeFocusOnTab,"the cards are one Tab stop")
        verify(!grid.itemAtIndex(1).activeFocusOnTab,"a card is not")
        grid.forceActiveFocus()
        verify(grid.currentItem.activeFocus,"the current card draws the focus ring")
        keyClick(Qt.Key_Right)
        compare(grid.currentIndex,1)
        keyClick(Qt.Key_Space)
        compare(DeviceSync.lastAction,["toggle","list-1"])
        keyClick(Qt.Key_Down)
        compare(grid.currentIndex,1 + grid.columns)
        keyClick(Qt.Key_End)
        compare(grid.currentIndex,79)
        tryVerify(() => grid.currentItem.y >= grid.contentY - 0.5 && grid.currentItem.y + grid.currentItem.height <= grid.contentY + grid.height + 0.5,5000,"the last card is in sight")
        keyClick(Qt.Key_Home)
        compare(grid.currentIndex,0)
        keyClick(Qt.Key_Return)
        compare(DeviceSync.lastAction,["browse","list-0"])
        DeviceSync.closeBrowser()
        wait(20)
        grid.forceActiveFocus()
        mouseClick(findChild(cardAt(3),"deviceTileCheck"))
        compare(grid.currentIndex,3,"a card used with the mouse becomes the current one")
        keyClick(Qt.Key_Tab)
        verify(child("deviceRemoveUnselected").activeFocus,"one Tab leaves the cards for the foot")
        keyClick(Qt.Key_Tab,Qt.ShiftModifier)
        verify(grid.activeFocus,"and Shift+Tab comes back in one step")
    }
    function test_the_rows_are_one_tab_stop_that_open_with_enter_and_check_with_space() {
        const list = showList()
        compare(list.Accessible.role,Accessible.List)
        verify(list.activeFocusOnTab,"the rows are one Tab stop")
        verify(!findChild(list.itemAtIndex(1),"deviceMusicOpen").activeFocusOnTab,"a row is not")
        verify(!findChild(list.itemAtIndex(1),"deviceSelectionCheck").activeFocusOnTab,"nor its check")
        list.forceActiveFocus()
        verify(findChild(list.currentItem,"deviceMusicFocusRing").visible,"the current row draws the focus ring")
        keyClick(Qt.Key_Down)
        compare(list.currentIndex,1)
        verify(findChild(list.currentItem,"deviceMusicFocusRing").visible)
        keyClick(Qt.Key_Space)
        compare(DeviceSync.lastAction,["toggle","list-1"])
        keyClick(Qt.Key_End)
        compare(list.currentIndex,79)
        keyClick(Qt.Key_Home)
        compare(list.currentIndex,0)
        keyClick(Qt.Key_Return)
        compare(DeviceSync.lastAction,["browse","list-0"])
    }
    function test_cards_and_rows_say_their_check_syncs_them() {
        const card = cardAt(0)
        compare(card.Accessible.name,"Evening collection 1")
        verify(card.Accessible.checkable)
        verify(card.Accessible.checked)
        compare(card.Accessible.description,"Sync to the player")
        verify(!cardAt(1).Accessible.checked)
        const list = showList()
        const row = findChild(list.itemAtIndex(0),"deviceMusicOpen")
        compare(row.Accessible.role,Accessible.ListItem)
        compare(row.Accessible.name,"Evening collection 1")
        verify(row.Accessible.checkable)
        verify(row.Accessible.checked)
        compare(row.Accessible.description,"Sync to the player")
        verify(!findChild(list.itemAtIndex(1),"deviceMusicOpen").Accessible.checked)
    }
    function test_the_browser_works_from_the_keyboard_as_one_tab_stop() {
        mouseClick(cardAt(0),cardAt(0).width / 2,cardAt(0).width / 2)
        const albums = child("deviceMusicList")
        tryCompare(albums,"count",1)
        compare(albums.Accessible.role,Accessible.List)
        verify(albums.activeFocusOnTab,"the browser's list is one Tab stop")
        albums.forceActiveFocus()
        tryVerify(() => albums.currentItem !== null && findChild(albums.currentItem,"deviceMusicFocusRing").visible)
        keyClick(Qt.Key_Return)
        compare(DeviceSync.lastAction,["album","album:0"])
        tryCompare(albums,"count",2)
        tryVerify(() => albums.itemAtIndex(1) !== null)
        verify(!findChild(albums.itemAtIndex(0),"deviceMusicOpen").activeFocusOnTab,"its rows are not")
        verify(albums.activeFocus,"the list keeps the keyboard when it opens an album")
        compare(albums.currentIndex,0,"and starts at its first row")
        keyClick(Qt.Key_Down)
        compare(albums.currentIndex,1)
        verify(findChild(albums.currentItem,"deviceMusicRowRing").visible,"a track that opens nothing still shows where the keyboard is")
        const back = child("deviceBrowserBack"), reload = child("deviceBrowserReload")
        compare(back.Accessible.role,Accessible.Button)
        compare(back.Accessible.name,"Back")
        compare(reload.Accessible.name,"Refresh")
        verify(back.activeFocusOnTab && reload.activeFocusOnTab,"Back and Refresh take Tab")
        back.forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare(DeviceSync.lastAction,["browserBack"])
        reload.forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(DeviceSync.lastAction,["browse","list-0"])
    }
    function test_large_track_numbers_stay_in_their_column() {
        DeviceSync.browse("list-0")
        DeviceSync.music = Object.assign({},DeviceSync.music,{album:"Record",rows:[{id:"track:0",title:"So What",number:1,kind:"track",open:false},{id:"track:1",title:"Freddie",number:12,kind:"track",open:false},{id:"track:2",title:"Long",number:12345,kind:"track",open:false},{id:"track:3",title:"None",number:-3,kind:"track",open:false}]})
        const albums = child("deviceMusicList")
        tryCompare(albums,"count",4)
        for (let at = 0; at < 3; ++at) {
            tryVerify(() => albums.itemAtIndex(at) !== null)
            const number = findChild(albums.itemAtIndex(at),"deviceTrackNumber"), title = findChild(albums.itemAtIndex(at),"deviceMusicOpen")
            verify(number.visible)
            verify(number.contentWidth <= number.width + 0.5,"number " + number.text + " fits its column: " + number.contentWidth)
            verify(number.x + number.width <= title.x,"and stops before the title")
        }
        tryVerify(() => albums.itemAtIndex(3) !== null)
        verify(!findChild(albums.itemAtIndex(3),"deviceTrackNumber").visible,"a negative number is not shown")
    }
    function test_the_trail_names_the_kind_the_selection_came_from() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{selection_kind:"queries"})
        wait(20)
        mouseClick(cardAt(1),cardAt(1).width / 2,cardAt(1).width / 2)
        compare(child("deviceBrowserTrail").text,"Sync › Queries › Evening music")
        DeviceSync.music = Object.assign({},DeviceSync.music,{title:""})
        compare(child("deviceBrowserTrail").text,"Sync › Queries")
        verify(!child("deviceSelectionCount").visible,"the count belongs to the list, not to an opened selection")
        verify(!child("deviceSelectionSearch").visible)
        bounds(child("deviceBrowserTrail"))
    }
    function test_counts_and_pages_stay_whole_and_inside_their_line() {
        for (const [total,shown] of [[-5,"0 shown"],[null,"0 shown"],["many","0 shown"],[2.7,"2 shown"],[1e12,"1000000000000 shown"]]) {
            DeviceSync.data = Object.assign({},DeviceSync.data,{selection_total:total})
            compare(child("deviceSelectionCount").text,shown)
        }
        page.width = 360; wait(20)
        const count = child("deviceSelectionCount")
        verify(count.width <= child("deviceSelections").width + 0.5,"a huge count stays inside its line")
        page.width = 900; wait(20)
        const pager = child("deviceSelectionPager")
        for (const [pages,at,shownPage,shownPages] of [[0,0,0,1],[3,9,2,3],[3,-2,0,3],["x",1,0,1],[2.5,1,1,2]]) {
            DeviceSync.data = Object.assign({},DeviceSync.data,{selection_pages:pages,selection_page:at})
            compare(pager.page,shownPage,"page " + at + " of " + pages)
            compare(pager.pages,shownPages,"pages " + pages)
        }
        DeviceSync.data = Object.assign({},DeviceSync.data,{selection_pages:3,selection_page:9})
        wait(20)
        verify(child("deviceSelectionsPreviousPage").enabled)
        verify(!child("deviceSelectionsNextPage").enabled,"the last page has no next one")
    }
    function test_another_kind_page_or_search_starts_at_the_top() {
        for (const change of [{selection_pages:3,selection_page:1},{selection_kind:"queries"},{filter:"Evening"}]) {
            const grid = child("deviceSelections")
            grid.contentY = 500
            grid.currentIndex = 12
            wait(20)
            DeviceSync.data = Object.assign({},DeviceSync.data,change)
            tryCompare(grid,"contentY",0,5000,JSON.stringify(change) + " starts at the top")
            tryCompare(grid,"currentIndex",0)
        }
        const list = showList()
        list.contentY = 500
        list.currentIndex = 12
        wait(20)
        DeviceSync.data = Object.assign({},DeviceSync.data,{selection_page:2})
        tryCompare(list,"contentY",0)
        tryCompare(list,"currentIndex",0)
    }
    function test_entries_with_missing_or_huge_values_stay_inside_their_card() {
        const long = "A collection with a name far longer than any card can hold ".repeat(8)
        DeviceSync.data = Object.assign({},DeviceSync.data,{options:[{name:"No id",checked:true},{id:"long",name:long,description:long,checked:false,kind:"strange",art:""}]})
        wait(30)
        const bare = cardAt(0)
        verify(!findChild(bare,"deviceTileCheck").visible,"an entry without an id cannot be checked")
        mouseClick(bare,bare.width / 2,bare.width / 2)
        compare(DeviceSync.lastAction,[],"nor opened")
        const card = cardAt(1)
        compare(card.glyph,Icons.square)
        for (const name of ["deviceTileTitle","deviceTileDetail"]) {
            const line = findChild(card,name)
            verify(line.truncated,name + " is cut")
            verify(line.width <= card.width + 0.5,name + " stays inside the card")
        }
        DeviceSync.data = Object.assign({},DeviceSync.data,{options:null})
        wait(30)
        verify(child("deviceSelectionEmpty").visible)
    }
    function test_an_empty_list_says_why_and_a_running_task_says_what_it_waits_for() {
        DeviceSync.data = Object.assign({},DeviceSync.data,{options:[],selection_total:0})
        wait(30)
        const empty = child("deviceSelectionEmpty")
        verify(empty.visible)
        compare(empty.text,"No matching selections. Create a local playlist or save a query in Refine.")
        DeviceSync.setStatus({busy:true,phase:"loading",label:"Loading device profiles…"})
        compare(empty.text,"Loading device profiles…")
        DeviceSync.setStatus({label:""})
        compare(empty.text,"Loading…")
        DeviceSync.setStatus({busy:false,phase:"idle",label:"Choose music for this storage"})
        compare(empty.text,"No matching selections. Create a local playlist or save a query in Refine.")
    }
    function test_a_running_task_holds_the_cards_and_the_rows() {
        DeviceSync.setStatus({busy:true,phase:"preparing"})
        const card = cardAt(1), check = findChild(card,"deviceTileCheck")
        mouseClick(check)
        mouseClick(card,card.width / 2,card.width / 2)
        compare(DeviceSync.lastAction,[],"cards wait for the task")
        verify(check.opacity < 1,"and their check looks unavailable")
        for (const name of ["deviceSelectionGrid","deviceSelectionList","deviceSelectionSearch","deviceRemoveUnselected","devicePreview"])
            verify(!child(name).enabled,name + " waits for the task")
        DeviceSync.setStatus({busy:false,phase:"idle"})
        const list = showList()
        DeviceSync.setStatus({busy:true,phase:"preparing"})
        list.forceActiveFocus()
        keyClick(Qt.Key_Space)
        keyClick(Qt.Key_Return)
        compare(DeviceSync.lastAction,[],"rows wait for the task")
        verify(!findChild(list.itemAtIndex(0),"deviceSelectionCheck").enabled)
    }
    function test_the_layout_is_remembered_per_section_while_the_screen_lives() {
        compare(page.syncGrid,true,"Sync starts as cards")
        showList()
        child("deviceSections").activated(0); wait(20)
        compare(page.deviceGrid,true,"Device keeps its own layout")
        child("deviceSections").activated(1); wait(20)
        tryVerify(() => findChild(page,"deviceSelections") !== null && findChild(page,"deviceSelections").cellWidth === undefined,5000,"Sync comes back as a list")
        click("deviceSelectionGrid")
        tryVerify(() => findChild(page,"deviceSelections") !== null && findChild(page,"deviceSelections").cellWidth !== undefined,5000,"and back to cards")
        compare(page.syncGrid,true)
    }
}
