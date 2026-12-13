import QtQuick
import QtTest
import app.chilpa.devices
import app.chilpa.kit
import "../../qml/Screens"
import "../../qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The Device section at a phone's size, 360x558: what folds, what scrolls with the list, and
// what stays in sight for the finger, the wheel and the keyboard.
TestCase {
    id: test
    name: "DevicePhone"
    when: windowShown
    visible: true
    width: 1280
    height: 900
    property var page: null
    Component { id: surface; DeviceSyncScreen { Rectangle { anchors.fill: parent; color: Theme.color.surfaceWindow; z: -1 } } }
    readonly property var player: ({id:"storage",name:"Player · Memory card",player:"Player",storage:"Memory card",capacity:"64 GiB",available:"40 GiB",detail:"40 GiB available of 64 GiB",writable:true,kind:"player",profile:"profile"})
    function init() {
        DeviceSync.status = {phase:"idle",busy:false,profile:"profile",destination:"storage",label:"Choose music for this storage",remove_unselected:false,plan:"",removals:0,error:null}
        DeviceSync.data = {has_profiles:true,loaded:true,can_review:true,profile_folder:"Chilpa",storage_notice:"",profile_enabled:[true],profiles:[{id:"profile",name:"Player SD",connected:true,detail:"Player · Memory card",folder:"Chilpa",kind:"player"}],destinations:[test.player],options:[],selected:"",selection_total:0,change_count:3,page_count:2}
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
    function albums(count) {
        const rows = []
        for (let at = 0; at < count; at++) rows.push({id:"album:" + at,kind:"album",title:"Record " + at,detail:"Artist · 2 tracks",origin:"foreign",origin_label:"Not from Chilpa",origin_tag:"",cover:"none",art:"",size:"20 MiB",checked:false,stageable:true,open:true})
        return rows
    }
    function child(name) { const item = findChild(page,name); verify(item !== null,name); return item }
    function bounds(item) {
        const origin = item.mapToItem(page,0,0)
        verify(item.width > 0 && item.height > 0,item.objectName + " has a viewport: " + item.width + "x" + item.height)
        verify(origin.x >= 0 && origin.y >= 0,item.objectName + " starts inside the page")
        verify(origin.x + item.width <= page.width + 1,item.objectName + " fits horizontally")
        verify(origin.y + item.height <= page.height,item.objectName + " fits vertically")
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
    // An empty list cannot scroll, so on a phone the drawing steps away over it and the note shows at
    // rest, under the bar and the search it answers.
    function test_an_empty_view_says_so_where_the_music_would_be() {
        page.width = 360; page.height = 558
        for (const checked of [0,3]) {
            DeviceSync.setDevice({rows:[],total:0,pages:1,query:"Nothing like this",unstaged_count:checked,checked_count:checked,checked_bytes:checked ? "1.9 GiB" : "0 B"})
            wait(40)
            const where = checked ? "with files checked" : "without"
            const items = child("devicePlayerItems"), head = child("devicePlayerHead"), note = child("devicePlayerEmpty"), search = child("devicePlayerSearch")
            verify(child("devicePlayerView").folded,where)
            compare(note.text,"No matching music.")
            const inSight = item => { const top = item.mapToItem(items,0,0).y; return top >= -0.5 && top + item.height <= items.height + 0.5 }
            tryVerify(() => inSight(note),1000,where + ": the note is in sight at rest")
            verify(inSight(search),where + ": with the search it answers")
            verify(note.mapToItem(items,0,0).y >= head.mapToItem(items,0,head.height).y - 0.5,where + ": under the bar")
            verify(child("devicePaneHead").mapToItem(page,0,child("devicePaneHead").height).y <= child("deviceBody").y + 0.5,where + ": the drawing stepped away over it")
        }
        page.width = 1000; page.height = 758
        wait(40)
        const items = child("devicePlayerItems"), note = child("devicePlayerEmpty")
        verify(!child("devicePlayerView").folded)
        const top = note.mapToItem(items,0,0).y
        verify(top >= 0 && top + note.height <= items.height,"a desktop keeps it in the middle of the list")
        fuzzyCompare(top + note.height / 2,items.height / 2,2)
    }
    // A search typed on a phone that empties the list: the field being typed in and the note that
    // answers it both stay in sight once the view restarts on the new rows.
    function test_a_search_that_empties_the_list_keeps_the_field_and_the_note_in_sight() {
        DeviceSync.setDevice({rows:albums(40),total:40,pages:3,unstaged_count:3,checked_count:3,checked_bytes:"1.9 GiB"})
        wait(40)
        page.width = 360; page.height = 558
        wait(40)
        const items = child("devicePlayerItems"), search = child("devicePlayerSearch")
        verify(child("devicePlayerView").folded)
        const inSight = item => { const top = item.mapToItem(items,0,0).y; return top >= -0.5 && top + item.height <= items.height + 0.5 }
        search.forceActiveFocus()
        tryVerify(() => inSight(search),1000,"the search is in sight while typed in")
        // Each keystroke's results restart the view at its top: the field stays in sight.
        DeviceSync.setDevice({query:"Rec",rows:albums(5),total:5,pages:1})
        wait(40)
        tryVerify(() => inSight(search),1000,"the search is in sight once its results arrive")
        DeviceSync.setDevice({query:"Nothing like this",rows:[],total:0,pages:1})
        tryVerify(() => findChild(page,"devicePlayerEmpty") !== null && child("devicePlayerEmpty").visible,1000)
        wait(40)
        tryVerify(() => inSight(child("devicePlayerEmpty")),1000,"the note that answers the search is in sight")
        verify(inSight(search),"and so is the field the search is typed in")
        verify(search.mapToItem(items,0,search.height).y <= child("devicePlayerEmpty").mapToItem(items,0,0).y,"the note under the field")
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
        const view = child("devicePlayerView"), items = child("devicePlayerItems"), head = child("devicePlayerHead")
        const rest = () => { items.cancelFlick(); items.contentY = items.originY - items.topMargin; wait(20); compare(view.scrolled,0) }
        const count = child("devicePlayerCount"), songs = child("devicePlayerView_songs"), art = child("deviceHeroArt")
        const pager = child("devicePlayerNextPage")
        // A wide pane at the desktop's least height folds too, and the phone last, where the drags below run.
        for (const size of [[900,480],[360,558]]) {
            page.width = size[0]; page.height = size[1]
            wait(40)
            verify(view.folded, size + " folds the pane")
            rest()
            verify(count.mapToItem(items,0,0).y >= -0.5 && count.mapToItem(items,0,count.height).y <= items.height + 0.5
                   && count.mapToItem(page,0,count.height).y <= pager.mapToItem(page,0,0).y,
                   "at rest at " + size + " the count line is whole in the list's view, over the foot")
        }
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
}
