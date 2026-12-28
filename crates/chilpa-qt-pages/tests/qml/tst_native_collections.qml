import QtQuick
import QtTest
import app.chilpa
import app.chilpa.sources
import app.chilpa.pages
import app.chilpa.kit as Kit
import "../../qml/Screens"
import "../../qml/Components"
import "../../qml/Patterns"
import "../../qml" as PageHosts
import "qrc:/qt/qml/app/chilpa/kit/qml/Components" as KitUi
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns" as KitPatterns
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives" as KitPrimitives
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme" as KitTheme

TestCase {
    id: test
    name: "NativeCollections"
    when: windowShown
    width: 1000; height: 800
    visible: true
    Component { id: collectionFactory; SourceCollectionScreen { width: test.width; height: test.height; source: "fixture native:saved:all" } }
    Component {
        id: watchedFactory
        SourceCollectionScreen {
            width: test.width; height: test.height; source: "fixture native:saved:all"
            // Each view the screen builds, by its type.
            property var built: []
            onScrollViewChanged: if (scrollView) built=built.concat([viewType(scrollView)])
            // The list or the grid that holds the view, past the rows' clip.
            function viewType(view) {
                for (let item=view.parent; item; item=item.parent) {
                    const type=String(item).split("_QMLTYPE")[0]
                    if (type.startsWith("Collection")) return type
                }
                return ""
            }
            // Each mode the screen shows, in order.
            property var modes: []
            onShownModeChanged: modes=modes.concat([shownMode])
        }
    }
    Component { id: controlsFactory; CollectionControls { width: test.width; source: "fixture native:saved:all" } }
    Component { id: hostFactory; PageHosts.NativeSourceHost { width:test.width; height:test.height; source:"fixture native:saved:all" } }
    Component { id: tileFactory; CollectionTile { width:200; height:250; plugin:"fixture"; entry:({rowToken:"row:1",kind:"track",ref:"track:1",title:"Song"}) } }
    Component {
        id: scrollHostFactory
        Item {
            width:test.width;height:test.height
            property alias page:nativeHost.item
            PageHosts.NativeSourceHost { id:nativeHost;anchors.fill:parent;source:"fixture native:saved:all";presentation:({layout:"collection"});scrollMemory:memory }
            KitUi.ScrollMemory { id:memory;viewport:nativeHost.scrollView;key:"fixture-native-scroll" }
        }
    }
    Component {
        id: routedHostFactory
        KitPatterns.PageTransition {
            width:test.width;height:test.height
            route:"fixture\u001fsource\u001f0\u001fnative-collection-router-scroll"
            sourceComponent: Component { PageHosts.NativeSourceHost { source:"fixture native:saved:all";presentation:({layout:"collection"});scrollMemory:parent?.scroll || null } }
        }
    }
    Component { id: treeFactory; SourceNavigationTree { width:240; pluginId:"fixture"; controller:treeController; entries:[{id:"view:library",title:"Collection",route:"fixture native:saved:all",children:[{id:"view:library/artists",title:"Artists",route:"fixture native:saved:artists"}]}] } }
    QtObject { id:treeController; property var expandedSources:({}); property var sourceView:({}) }
    SignalSpy { id: menus; signalName:"menuRequested" }
    Component { id: spyFactory; SignalSpy {} }
    SignalSpy { id: reads; target: Sources; signalName: "pageRequested" }
    SignalSpy { id: scrollPointers; signalName:"scrollViewChanged" }
    function document(extra) {
        return JSON.stringify(Object.assign({layout:"collection",plugin:"fixture",title:"Collection",items:[
            {rowToken:"row:0",kind:"album",ref:"album:1",title:"Record",_host:{card_id:-1,track_row:-1}},
            {rowToken:"row:1",kind:"track",ref:"track:1",title:"First song",_host:{track_row:0}},
            {rowToken:"row:2",kind:"artist",ref:"artist:1",title:"Artist",_host:{card_id:-2,track_row:-1}},
            {rowToken:"row:3",kind:"track",ref:"track:2",title:"Second song",_host:{track_row:1}}
        ]},extra || {}))
    }
    function collection(page) { return page ? findChild(page,"nativeCollectionModel") : null }
    function findItem(item, predicate) {
        if (predicate(item)) return item
        for (const child of item.children || []) { const found=findItem(child,predicate);if(found)return found }
        return null
    }
    function countNamed(item,name) {
        let count=item.objectName === name ? 1 : 0
        for (const child of item.children || []) count+=countNamed(child,name)
        return count
    }
    function actions(page) { return findItem(page,item=>typeof item.requestAction === "function") }
    function grid(page) { return findItem(page,item=>item.scrollView === page.scrollView && item.windowCount !== undefined) }
    function init() {
        Kit.I18n.choose("en")
        failOnWarning(/Binding loop detected|Cannot assign|is not a function|ReferenceError|TypeError/)
        KitPrimitives.Visit.kept={};SettingsModel.quickViewClick=false;Navigation.routeKey=""
        Sources.pages = {"fixture native:saved:all":document()}
        Sources.revision++
        NativePages.requests=[]; NativePages.revalidations=[]
        Navigation.went=[]; Navigation.selectedId=0; SettingsModel.preferences={};treeController.expandedSources={};Sources.asked=[]
    }
    function test_hidden_dispatcher_uses_the_initial_snapshot_and_keeps_outgoing_layout() {
        const host=createTemporaryObject(hostFactory,test,{visible:false,presentation:{layout:"collection"}})
        verify(host);compare(host.about.layout,"collection")
        verify(host.item && actions(host.item) !== null)
        reads.clear();Library.remoteRev++;wait(30);compare(reads.count,0)
        host.visible=true;wait(30);reads.clear()
        Library.remoteRev++;wait(30);compare(reads.count,0,"the collection owns its window instead of rereading the catalog document")
        host.leaving=true;host.presentation={layout:"mixed"}
        compare(host.about.layout,"collection")
        verify(host.item && actions(host.item) !== null)
    }
    function test_context_menu_is_available_without_album_overlay() {
        const tile=createTemporaryObject(tileFactory,test)
        menus.target=tile;menus.clear()
        mouseClick(tile,50,50,Qt.RightButton)
        compare(menus.count,1)
        menus.target=null
    }
    function test_a_dragged_track_keeps_its_row_prepared_until_it_is_let_go() {
        const page=createTemporaryObject(collectionFactory,test)
        const window=findChild(page,"nativeCollectionModel"),held=actions(page)
        const spy=createTemporaryObject(spyFactory,test,{target:held,signalName:"carried"})
        held.requestAction({rowToken:"row:3",kind:"track"},"drag",0,0,false,3)
        tryCompare(spy,"count",1)
        compare(spy.signalArguments[0][1],1,"the row of the track in its own list")
        wait(20)
        verify(window.action !== "{}","the lease is held while it is dragged")
        held.endDrag()
        tryCompare(window,"action","{}")
        held.requestAction({rowToken:"row:0",kind:"album"},"drag",0,0,false,0)
        wait(20)
        compare(spy.count,1,"a record is not a track")
        compare(window.action,"{}")
    }
    // The row a list shows, found by what its drag area says.
    function dragArea(page,title) { return findItem(page,item=>item.tapped !== undefined && item.title === title && item.row !== undefined) }
    function lift(area) {
        mousePress(area,200,8)
        mouseMove(area,240,10,-1,Qt.LeftButton)
        mouseMove(area,280,30,-1,Qt.LeftButton)
    }
    function trackList() {
        Sources.pages={"fixture native:saved:all":document({kinds:["track"],items:[
            {rowToken:"row:0",kind:"track",ref:"track:1",title:"First song",artist:"Singer",_host:{track_row:0}},
            {rowToken:"row:1",kind:"track",ref:"track:2",title:"Second song",artist:"Singer",_host:{track_row:1}}]})}
        Sources.revision++
        const page=createTemporaryObject(collectionFactory,test)
        tryVerify(()=>dragArea(page,"Second song") !== null)
        return page
    }
    function test_a_row_of_the_list_lifts_with_its_own_ghost() {
        const page=trackList(),window=findChild(page,"nativeCollectionModel"),area=dragArea(page,"Second song")
        const ghost=findChild(page,"collectionDragGhost")
        lift(area)
        tryCompare(ghost,"visible",true)
        compare(ghost.title,"Second song")
        tryCompare(ghost,"tracks","[42,43]")
        verify(window.action !== "{}")
        mouseRelease(area,280,30)
        verify(!ghost.visible)
        tryCompare(window,"action","{}")
    }
    function test_a_row_let_go_before_it_was_prepared_leaves_nothing_held() {
        const page=trackList(),window=findChild(page,"nativeCollectionModel"),held=actions(page)
        held.requestAction({rowToken:"row:1",kind:"track"},"drag",0,0,false,1)
        held.endDrag() // before the answer is taken in
        wait(30)
        compare(window.action,"{}")
        compare(held.pendingAction,null)
        verify(!held.carrying)
    }
    function test_an_article_opens_its_typed_route_without_a_music_lease() {
        const page=createTemporaryObject(collectionFactory,test)
        const window=findChild(page,"nativeCollectionModel")
        window.resolved={"row:0":{kind:"article",navigationKey:"fixture native:typed-article"}}
        actions(page).openItem({rowToken:"row:0",kind:"article"})
        tryCompare(Navigation,"went",["source","fixture native:typed-article"])
        compare(actions(page).pendingAction,null)
    }
    function test_navigation_parent_expands_and_children_use_their_routes() {
        const tree=createTemporaryObject(treeFactory,test)
        const parent=findChild(tree,"sourceChild")
        verify(parent)
        mouseClick(parent)
        compare(Navigation.went,["source","fixture native:saved:all"])
        tryVerify(()=>treeController.expandedSources["fixture/view:library"]===true)
        function child(node) {
            if(node.objectName==="sourceChild"&&node.text==="Artists")return node
            for(const entry of node.children||[]){const found=child(entry);if(found)return found}
            return null
        }
        tryVerify(()=>child(tree)!==null)
        tryVerify(()=>child(tree).mapToItem(test,0,0).y>=parent.height)
        mouseClick(child(tree),child(tree).width/2,child(tree).height/2)
        compare(Navigation.went,["source","fixture native:saved:artists"])
        Navigation.routeKey="fixture native:saved:artists:filtered"
        verify(child(tree).active)
    }
    function test_mixed_positions_play_the_corresponding_track() {
        const page=createTemporaryObject(collectionFactory,test)
        verify(page)
        const model=findChild(page,"collectionTracks")
        verify(model)
        const items=JSON.parse(document()).items
        actions(page).openItem(items[3])
        tryCompare(model,"lastAction","play");compare(model.lastRow,1)
        model.lastAction=""
        actions(page).openItem(Object.assign({},items[3],{available:false}))
        wait(30);compare(model.lastAction,"")
        model.ready=false;actions(page).openItem(items[1]);wait(30);compare(model.lastAction,"")
        model.ready=true;tryCompare(model,"lastAction","play");compare(model.lastRow,0)
        actions(page).openItem(items[0]);tryCompare(Navigation,"selectedId",-1)
        actions(page).openItem(items[2]);tryCompare(Navigation,"went",["source","fixture native:artist:1"])
    }

    function test_queries_keep_filters_and_order_and_drop_exclusions() {
        const controls=createTemporaryObject(controlsFactory,test,{about:{base_key:"fixture native:saved:all",filters:{hide_purchases:true,text:"kept"},order:"title",filter_controls:[]}})
        controls.applyField("membership","purchased",["hide_purchases"])
        compare(NativePages.requests[0],["fixture native:saved:all",{filters:{hide_purchases:false,text:"kept",membership:"purchased"},order:"title"}])
        compare(Navigation.went,["source","fixture native:saved:all:filtered"])
        compare(SettingsModel.kept("ui.source.collection.fixture native:saved:all"),Navigation.went[1])
    }
    function test_initial_sync_polls_but_hidden_pages_do_no_work() {
        Sources.pages={"fixture native:saved:all":document({loading:true,updating:true,refresh_after_ms:250})}
        const page=createTemporaryObject(collectionFactory,test)
        tryVerify(()=>NativePages.revalidations.length>0)
        page.visible=false;wait(30)
        reads.clear();NativePages.revalidations=[]
        Sources.revision++;Library.remoteRev++;wait(350)
        compare(reads.count,0);compare(NativePages.revalidations.length,0)
        page.visible=true;tryVerify(()=>reads.count>0)
    }
    function test_pending_requests_do_not_queue_more_polls() {
        Sources.pages={"fixture native:saved:all":document({loading:true,updating:true,request_pending:true,refresh_after_ms:250})}
        const page=createTemporaryObject(collectionFactory,test)
        wait(350);compare(NativePages.revalidations.length,0)
    }
    function test_a_new_collection_shows_its_header_and_filters_above_the_first_row() {
        Sources.pages={"fixture native:saved:all":document({knownCount:100,filters:{membership:"all"},filter_controls:[
            {key:"membership",type:"choice",label:"Membership",options:[{value:"all",label:"All"},{value:"saved",label:"Saved"}]}
        ]})}
        const router=createTemporaryObject(routedHostFactory,test,{route:"fixture\u001fsource\u001f0\u001ffresh-collection-header"})
        tryCompare(router,"phase","content")
        tryVerify(()=>collection(router.item?.item)?.count === 100)
        const page=router.item.item
        tryCompare(page,"restorePending",false)
        wait(80)
        verify(page.scrollView.headerItem.mapToItem(page,0,0).y>=0,"a fresh collection must show its title and filters before its first row")
    }
    function test_the_collection_header_keeps_its_top_margin_and_scrolls_away_with_its_rows() {
        Sources.pages={"fixture native:saved:all":document({knownCount:100})}
        const router=createTemporaryObject(routedHostFactory,test,{route:"fixture\u001fsource\u001f0\u001fscrolling-collection-header"})
        tryCompare(router,"phase","content")
        tryVerify(()=>collection(router.item?.item)?.count === 100)
        const page=router.item.item
        tryCompare(page,"restorePending",false)
        wait(80)
        const view=page.scrollView
        const header=view.headerItem
        compare(Math.round(header.mapToItem(view,0,0).y),view.topMargin,"the header starts under the page's top margin")
        view.contentY+=header.height+view.topMargin+200
        tryVerify(()=>header.mapToItem(view,0,header.height).y<=0,1000,"the header must leave with the rows instead of staying over them")
    }
    function controlsOf(page) { return findItem(page,item=>typeof item.applyField === "function") }
    function firstCard(page) { return findItem(page,item=>item.entry !== undefined && item.expandable !== undefined && item.at === 0 && item.visible) }
    function test_the_first_card_sits_below_the_controls() {
        Sources.pages={"fixture native:saved:all":document({knownCount:100,kinds:["album"]})}
        const page=createTemporaryObject(collectionFactory,test)
        tryCompare(collection(page),"count",100)
        tryCompare(page,"restorePending",false)
        tryVerify(()=>firstCard(page) !== null)
        wait(80)
        const controls=controlsOf(page),card=firstCard(page)
        verify(controls)
        const bottom=controls.mapToItem(page,0,controls.height).y
        const top=card.mapToItem(page,0,0).y
        compare(Math.round(top-bottom),KitTheme.Metrics.gap12+KitTheme.Metrics.cardRing,"the first card must leave the same space under the controls as the albums grid")
    }
    function test_the_view_toggle_shows_only_where_both_fit() {
        function toggleFor(header) {
            Sources.pages={"fixture native:saved:all":document(header)}
            const page=createTemporaryObject(collectionFactory,test)
            tryCompare(collection(page),"count",header.knownCount)
            wait(40)
            const toggle=findChild(page,"collectionViewToggle")
            verify(toggle,"the toggle object must exist")
            return toggle
        }
        const albums=toggleFor({knownCount:100,kinds:["album"]})
        verify(albums.visible,"albums fit both shapes")
        compare(albums.current,1,"the grid is the current view")
        const refresh=findChild(albums.parent.parent,"collectionRefresh")
        compare(albums.mapToItem(null,0,albums.height/2).y,refresh.mapToItem(null,0,refresh.height/2).y,"the toggle is centered on the other controls")
        verify(!toggleFor({knownCount:100,kinds:["track"]}).visible,"tracks only fit a list")
        verify(!toggleFor({knownCount:100,kinds:["artist"]}).visible,"artists only fit a grid")
    }
    function test_the_view_toggle_waits_for_a_resolved_header() {
        Sources.pages={"fixture native:saved:all":JSON.stringify({layout:"collection",title:"Collection",knownCount:4,items:[]})}
        const page=createTemporaryObject(collectionFactory,test)
        wait(80)
        const toggle=findChild(page,"collectionViewToggle")
        verify(toggle,"the toggle object must exist")
        verify(!toggle.visible,"a header with no plugin and no kinds must not show the toggle")
    }
    function test_a_saved_offset_in_the_first_row_survives_collection_activation() {
        Sources.pages={"fixture native:saved:all":document({knownCount:100})}
        const route="fixture\u001fsource\u001f0\u001ffirst-row-saved-offset\u001f1"
        // A collection keeps its place per visit, under its route without the tab.
        KitPrimitives.Visit.keep(route.split("\u001f").slice(1).join("\u001f"),40)
        const router=createTemporaryObject(routedHostFactory,test,{route:route})
        tryCompare(router,"phase","content")
        tryVerify(()=>collection(router.item?.item)?.count === 100)
        const page=router.item.item
        wait(80)
        verify(Math.abs(page.scrollView.contentY-page.scrollView.originY+page.scrollView.topMargin-40)<1,"restoring the first row must preserve the router's saved pixel offset")
    }
    function test_empty_collections_keep_their_header_and_filters_visible() {
        Sources.pages={"fixture native:saved:all":document({knownCount:0,items:[],filters:{text:"no match"},filter_controls:[{key:"text",type:"search",label:"Search"}]})}
        const router=createTemporaryObject(routedHostFactory,test,{route:"fixture\u001fsource\u001f0\u001fempty-collection-header"})
        tryCompare(router,"phase","content")
        tryVerify(()=>router.item?.item !== null)
        const page=router.item.item
        wait(80)
        compare(collection(page).count,0)
        verify(page.scrollView.headerItem.mapToItem(page,0,0).y>=0)
    }
    function test_million_row_grid_creates_only_viewport_delegates() {
        Sources.pages={"fixture native:saved:all":document({knownCount:1000000})}
        const page=createTemporaryObject(collectionFactory,test)
        tryCompare(collection(page),"count",1000000)
        compare(findChild(page,"collectionNextPage"),null)
        function cells(item) { let count=item.entry !== undefined && item.expandable !== undefined ? 1 : 0;for (const child of item.children || []) count+=cells(child);return count }
        wait(80);verify(cells(page)<100)
        page.scrollView.positionViewAtIndex(Math.floor(900000/grid(page).columns),ListView.Beginning);wait(80)
        verify(cells(page)<100)
        const window=findChild(page,"nativeCollectionModel")
        verify(window.calls.some(call=>call[0] === "seek" && call[1]>800000))
    }
    function test_old_page_action_uses_its_frozen_track_page_after_eviction() {
        Sources.pages={"fixture native:saved:all":document({knownCount:1000})}
        const page=createTemporaryObject(collectionFactory,test)
        const window=findChild(page,"nativeCollectionModel"),tracks=findChild(page,"collectionTracks")
        const old=JSON.parse(window.entry(0,window.revision))
        window.seek(800,899)
        compare(window.entry(0,window.revision),"{}")
        window.resolved={"row:0":{lease:7,key:"fixture original-page|tracks",kind:"track",trackRow:0}}
        tracks.ready=false;actions(page).openItem(Object.assign({},old,{kind:"track"}))
        wait(30);compare(tracks.lastAction,"")
        tryCompare(tracks,"key","fixture original-page|tracks")
        tracks.ready=true;tryCompare(tracks,"lastAction","play");compare(tracks.lastRow,0)
        verify(window.calls.some(call=>call[0] === "action" && call[1] === "row:0"))
    }
    function test_leaving_retires_work_while_preserving_the_outgoing_projection() {
        const page=createTemporaryObject(collectionFactory,test)
        const window=findChild(page,"nativeCollectionModel")
        compare(collection(page).count,4)
        page.leaving=true
        compare(window.key,"");compare(collection(page).count,4)
        const calls=window.calls.length
        page.scrollView.contentY=1000;Sources.revision++;Library.remoteRev++;wait(350)
        compare(window.calls.length,calls)
        page.visible=false;compare(collection(page).count,0)
    }
    function test_return_restores_the_saved_window_without_reading_all_previous_rows() {
        Sources.pages={"fixture native:saved:all":document({knownCount:1000000,anchorIndex:800000})}
        const page=createTemporaryObject(collectionFactory,test)
        const window=findChild(page,"nativeCollectionModel")
        tryVerify(()=>window.calls.some(call=>call[0] === "seek" && call[1]>=799990))
        verify(window.calls.length<10)
        verify(page.scrollView.contentY>1000000)
    }
    function test_a_failed_occurrence_action_does_not_use_the_previous_track_model() {
        const page=createTemporaryObject(collectionFactory,test)
        const window=findChild(page,"nativeCollectionModel"),tracks=findChild(page,"collectionTracks")
        window.resolved={"row:1":{failed:true,error:"The item changed."}}
        actions(page).openItem(JSON.parse(document()).items[1])
        tryCompare(actions(page),"actionError","The item changed.")
        compare(tracks.lastAction,"");compare(actions(page).pendingAction,null)
    }
    function test_a_failed_action_says_so_in_the_readers_language() {
        Kit.I18n.choose("es")
        const page=createTemporaryObject(collectionFactory,test),window=findChild(page,"nativeCollectionModel")
        const error="The collection changed while it was being read."
        window.resolved={"row:1":{failed:true,error:error}}
        actions(page).openItem(JSON.parse(document()).items[1])
        tryCompare(actions(page),"actionError",error)
        const said="Esta página cambió mientras se leía."
        const drawn=item=>item.visible && item.text===said || Array.from(item.children || []).some(drawn)
        tryVerify(()=>drawn(page),1000,said)
    }
    function test_favorite_resolves_the_opaque_occurrence_before_sending_its_reference() {
        const page=createTemporaryObject(collectionFactory,test)
        const window=findChild(page,"nativeCollectionModel")
        window.resolved={"row:3":{lease:8,kind:"track",ref:"opaque:original-song"}}
        actions(page).requestAction({rowToken:"row:3",kind:"track"},"favorite",0,0,true)
        tryVerify(()=>Sources.asked.length>0)
        compare(Sources.asked[0],["native","fixture",JSON.stringify({action:"favorite",ref:"opaque:original-song",on:true})])
        Sources.revision++;tryCompare(actions(page),"favoriteAction",null)
        tryVerify(()=>window.calls.some(call=>call[0] === "refresh" && call[1] === false))
    }
    function test_multiple_query_changes_share_the_sidebar_preference_key() {
        const base="fixture native:saved:all"
        const controls=createTemporaryObject(controlsFactory,test,{source:base+":filtered",about:{base_key:base,filters:{text:"one"},order:"added"}})
        controls.navigate({filters:{text:"two"},order:"added"})
        controls.source=base+":another-query"
        controls.navigate({filters:{text:"two"},order:"title"})
        compare(Object.keys(SettingsModel.preferences),["ui.source.collection."+base])
        const tree=createTemporaryObject(treeFactory,test)
        mouseClick(findChild(tree,"sourceChild"))
        compare(Navigation.went,["source",SettingsModel.kept("ui.source.collection."+base)])
    }
    function test_background_revalidation_stays_quiet_and_explicit_refresh_waits_for_it() {
        const page=createTemporaryObject(collectionFactory,test)
        const window=findChild(page,"nativeCollectionModel")
        wait(50)
        const retained=page.scrollView.itemAtIndex(0)
        window.simulateAsync=true
        actions(page).refreshQuietly()
        compare(window.busy,true);compare(actions(page).silentWork,true)
        compare(findChild(page,"collectionLoadingFeedback").visible,false)
        compare(findChild(page,"collectionPagingFeedback").visible,false)
        const refresh=findChild(page,"collectionRefresh")
        compare(refresh.enabled,true);compare(page.scrollView.itemAtIndex(0),retained)
        refresh.clicked()
        compare(actions(page).manualRefreshPending,true)
        compare(window.calls.filter(call=>call[0] === "refresh" && call[1] === true).length,0)
        window.busy=false
        tryVerify(()=>window.calls.some(call=>call[0] === "refresh" && call[1] === true))
        compare(window.calls.filter(call=>call[0] === "refresh" && call[1] === true).length,1)
        compare(actions(page).silentWork,false);compare(findChild(page,"collectionLoadingFeedback").visible,true)
    }
    // While the source updates, the page's quiet reads wait for an action asked of a row and
    // for an open menu, as a catalog change does.
    function test_the_heartbeat_waits_for_an_action_on_a_row() {
        Sources.pages={"fixture native:saved:all":document({updating:true,refresh_after_ms:250})}
        const page=createTemporaryObject(collectionFactory,test)
        const window=collection(page)
        tryVerify(()=>page.scrollView.count>0)
        const quiet=()=>window.calls.filter(call=>call[0] === "revalidate").length
        tryVerify(()=>quiet()>0,1000,"the page reads its updating source again")
        actions(page).pendingAction={token:"row:1",purpose:"open"}
        let asked=quiet()
        wait(700)
        compare(quiet(),asked,"no quiet read while an action on a row waits")
        actions(page).pendingAction=null
        tryVerify(()=>quiet()>asked,1000,"the quiet reads resume once the action is done")
        const menu=findChild(page,"collectionTrackMenu")
        menu.open()
        tryCompare(menu,"visible",true)
        asked=quiet()
        wait(700)
        compare(quiet(),asked,"no quiet read while a menu is open")
        menu.close()
        tryVerify(()=>quiet()>asked,1000,"the quiet reads resume once the menu closes")
    }
    function test_collection_scroll_survives_the_router_scroll_memory() {
        Sources.pages={"fixture native:saved:all":document({knownCount:1000})}
        const wrapper=createTemporaryObject(scrollHostFactory,test)
        tryVerify(()=>wrapper.page && collection(wrapper.page).count === 1000)
        wait(80)
        wrapper.page.scrollView.positionViewAtEnd()
        wait(80)
        verify(wrapper.page.scrollView.contentY>1000,"the router must not reset the requested collection position")
    }
    function test_collection_scroll_survives_the_complete_page_transition() {
        Sources.pages={"fixture native:saved:all":document({knownCount:1000})}
        const router=createTemporaryObject(routedHostFactory,test)
        tryCompare(router,"phase","content")
        tryVerify(()=>collection(router.item?.item)?.count === 1000)
        const page=router.item.item
        wait(80);page.scrollView.positionViewAtEnd();wait(80)
        verify(page.scrollView.contentY>1000,"the integrated page must keep the requested collection position")
    }
    function test_scrolling_does_not_publish_a_new_viewport_identity() {
        Sources.pages={"fixture native:saved:all":document({knownCount:1000})}
        const host=createTemporaryObject(hostFactory,test,{presentation:{layout:"collection"}})
        tryVerify(()=>collection(host.item)?.count === 1000)
        wait(80);scrollPointers.target=host;scrollPointers.clear()
        host.item.scrollView.positionViewAtEnd();wait(80)
        compare(scrollPointers.count,0,"scrolling keeps the same viewport QObject")
        scrollPointers.target=null
    }
    function test_collection_tabs_keep_the_saved_query_and_hide_when_not_requested() {
        const kinds=["all","playlists","tracks","albums","artists","labels","awards"]
        const titles=["All","Playlists","Tracks","Releases","Artists","Labels","Awards"]
        const entries=kinds.map((kind,at)=>({key:"fixture native:saved:"+kind,title:titles[at],active:at===0}))
        Sources.pages={"fixture native:saved:all":document({show_tabs:true,tabs:entries})}
        const router=createTemporaryObject(routedHostFactory,test,{route:"fixture\u001fsource\u001f0\u001fcollection-tabs"})
        tryCompare(router,"phase","content")
        tryVerify(()=>collection(router.item?.item)?.count === 4)
        const page=router.item.item
        wait(80)
        const tabs=findChild(page,"collectionTabs")
        compare(tabs.model.map(tab=>tab.title),titles)
        const target=entries[4].key, saved=target+":filtered"
        SettingsModel.keep("ui.source.collection."+target,saved)
        const button=findItem(tabs,item=>item.text === "Artists" && typeof item.clicked === "function")
        verify(button)
        mouseClick(button,button.width/2,button.height/2)
        compare(Navigation.went,["source",saved])
        const model=collection(page),state=JSON.parse(model.document)
        state.header.show_tabs=false;model.document=JSON.stringify(state)
        compare(tabs.model.length,0);compare(tabs.visible,false)
    }
    function test_refresh_is_unique_and_belongs_to_the_header_controls() {
        const page=createTemporaryObject(collectionFactory,test)
        const refresh=findChild(page,"collectionRefresh")
        verify(refresh)
        compare(countNamed(page,"collectionRefresh"),1)
        compare(refresh.parent,findItem(page,item=>typeof item.applyField === "function"))
        refresh.clicked()
        compare(collection(page).calls.filter(call=>call[0] === "refresh" && call[1] === true).length,1)
    }
    function test_quick_view_builds_only_the_visible_track_bodies_and_keeps_the_scroll_range() {
        const page=createTemporaryObject(collectionFactory,test)
        const tile=()=>findItem(page,item=>item.entry?.rowToken === "row:0" && item.expandable === true)
        tryVerify(()=>tile() !== null)
        tile().quickRequested()
        tryCompare(actions(page),"quickIndex",0)
        const preview=findChild(page,"albumQuickLoader").item
        const list=findItem(preview,item=>item.viTrackList === true)
        verify(list !== null)
        compare(list.viewport,page.scrollView)
        compare(list.model.kind,"album")
        const control=findChild(page,"collectionTracks")
        compare(control.kind,"")
        compare(control.key,"")
        const rows=list.model
        for (let at=0;at<100;at++) {
            rows.append({trackId:at+1,rowKind:0,number:at+1,title:"Track "+at,artist:"Band",album:"Record",
                duration:"3:00",plays:0,quality:"",tier:0,playing:false,selected:false,headerLabel:"",headerMeta:"",art:"",available:true})
        }
        tryVerify(()=>list.rows.itemAtIndex(50) !== null && page.scrollView.contentHeight > page.scrollView.height * 3)
        const slot=list.rows.itemAtIndex(50)
        compare(slot.creditedTitle,null)
        const fullHeight=list.height
        const top=page.scrollView.contentY
        const center=slot.mapToItem(page.scrollView,0,0).y-page.scrollView.height/2
        page.scrollView.contentY=top+center
        tryVerify(()=>slot.creditedTitle !== null)
        compare(list.rows.itemAtIndex(50),slot)
        compare(list.height,fullHeight)
        page.scrollView.contentY=top
        tryCompare(slot,"creditedTitle",null)
        compare(list.rows.itemAtIndex(50),slot)
        preview.close()
        tryCompare(actions(page),"quickIndex",-1)
    }

    function test_standard_quick_view_pins_the_album_and_releases_on_close_and_leave() {
        const page=createTemporaryObject(collectionFactory,test)
        const window=collection(page),control=actions(page)
        function albumTile() { return findItem(page,item=>item.entry?.rowToken === "row:0" && item.expandable === true) }
        tryVerify(()=>albumTile() !== null)
        albumTile().quickRequested()
        tryCompare(control,"quickIndex",0)
        compare(control.quickAction.cardId,-1)
        compare(JSON.parse(window.preview).cardId,-1)
        function preview() { return findItem(page,item=>item.albumId === -1 && item.notchX !== undefined && typeof item.close === "function") }
        tryVerify(()=>preview() !== null)
        preview().close()
        tryCompare(control,"quickIndex",-1)
        compare(window.preview,"{}");compare(window.previewsReleased,1)
        albumTile().quickRequested()
        tryCompare(control,"quickIndex",0)
        page.leaving=true
        compare(control.quickIndex,-1);compare(window.preview,"{}");compare(window.previewsReleased,2)
    }

    readonly property string viewKey: "ui.source.fixture.collection.view fixture native:saved:all"
    function listOf(page) { return findItem(page,item=>item.selectedIndex !== undefined && item.viewMode !== undefined) }
    // Every visible item of a QML type, by the name Qt gives its instances.
    function rowsOf(page,type) {
        const found=[]
        function walk(item) {
            if (item.visible && String(item).indexOf(type+"_QMLTYPE") === 0) found.push(item)
            for (const child of item.children || []) walk(child)
        }
        walk(page)
        return found
    }
    function listRow(page,at) { const list=listOf(page);return list ? list.scrollView.itemAtIndex(at) : null }
    function labelOf(cell) { return findItem(cell,item=>typeof item.text === "string" && item.text !== "").text }
    function openList(header) {
        Sources.pages={"fixture native:saved:all":document(header)}
        const page=createTemporaryObject(collectionFactory,test)
        tryCompare(collection(page),"count",header.knownCount)
        tryVerify(()=>listOf(page) !== null,1000,"the collection must show as a list")
        if (header.knownCount > 0) tryCompare(page,"restorePending",false)
        return page
    }
    function opens(page) { return collection(page).calls.filter(call=>call[0] === "open").length }
    function test_a_track_collection_opens_as_a_list() {
        const page=openList({knownCount:100,kinds:["track"],items:[],actions:{favorite:true}})
        compare(grid(page),null,"a collection of tracks is never a grid")
        compare(page.scrollView,listOf(page).scrollView)
        tryVerify(()=>rowsOf(page,"CollectionTrackRow").length > 0)
        for (const field of ["index","title","artist","album","time","quality","favorite"]) {
            const cell=findChild(page,"collectionColumn-"+field)
            verify(cell && cell.visible,"the Tracks sheet header shows its "+field+" column")
        }
        const row=listRow(page,0),title=findChild(page,"collectionColumn-title")
        compare(row.width,title.parent.width,"rows and their header share the columns")
        verify(!findChild(page,"collectionViewToggle").visible,"a list of tracks has no view toggle")
    }
    function test_a_list_starts_its_rows_where_tracks_does_data() {
        return [{tag:"track",kinds:["track"],cell:"collectionColumn-title"},{tag:"release",kinds:["album"],cell:"collectionColumn-item"},
                {tag:"feed",kinds:["album","track"],cell:"collectionColumn-item"},{tag:"playlist",kinds:["playlist"],cell:""}]
    }
    function test_a_list_starts_its_rows_where_tracks_does(data) {
        SettingsModel.keep(viewKey,"list")
        const page=openList({knownCount:100,kinds:data.kinds,items:[]})
        tryVerify(()=>listRow(page,0) !== null)
        wait(80)
        const controls=controlsOf(page),bottom=controls.mapToItem(page,0,controls.height).y
        const first=listRow(page,0).mapToItem(page,0,0).y
        if (!data.cell) {
            compare(Math.round(first-bottom),KitTheme.Metrics.gap12,"without column names the first row sits one gap under the controls")
            return
        }
        // Tracks: 12 px from its last control to its sheet header, and 48 px to its first row.
        const head=findChild(page,data.cell).parent
        compare(Math.round(head.mapToItem(page,0,0).y-bottom),KitTheme.Metrics.gap12,"the column names sit where Tracks puts its own")
        compare(Math.round(first-bottom),KitTheme.Metrics.gap12+KitTheme.Metrics.rowHeader+KitTheme.Metrics.gap12,"the first row sits where Tracks puts its first row")
    }
    function test_the_toggle_switches_and_is_kept() {
        Sources.pages={"fixture native:saved:all":document({knownCount:100,kinds:["album"],items:[]})}
        const page=createTemporaryObject(collectionFactory,test)
        tryCompare(collection(page),"count",100)
        tryCompare(page,"restorePending",false)
        verify(grid(page) !== null,"records open as a grid")
        compare(opens(page),1)
        const toggle=findChild(page,"collectionViewToggle")
        tryVerify(()=>toggle.visible)
        mouseClick(toggle,toggle.width/4,toggle.height/2)
        tryVerify(()=>listOf(page) !== null,1000,"the list segment shows the records as a list")
        tryVerify(()=>rowsOf(page,"CollectionReleaseRow").length > 0)
        compare(["item","label","quality","year"].map(field=>labelOf(findChild(page,"collectionColumn-"+field))),["Item","Label","Quality","Year"])
        wait(80)
        compare(Math.round(page.scrollView.headerItem.mapToItem(page,0,0).y),KitTheme.Metrics.contentTop,"switched at the top, the list starts at its header")
        compare(SettingsModel.kept(viewKey),"list")
        compare(opens(page),1,"switching the view does not open the collection again")
        const again=createTemporaryObject(collectionFactory,test)
        tryCompare(collection(again),"count",100)
        tryVerify(()=>listOf(again) !== null,1000,"the page opens as the list it was left as")
        compare(grid(again),null)
    }
    function test_switching_the_view_keeps_the_row_at_the_top() {
        Sources.pages={"fixture native:saved:all":document({knownCount:1000,kinds:["album"],items:[]})}
        const router=createTemporaryObject(routedHostFactory,test,{route:"fixture\u001fsource\u001f0\u001fswitch-keeps-row"})
        tryCompare(router,"phase","content")
        tryVerify(()=>collection(router.item?.item)?.count === 1000)
        const page=router.item.item
        tryCompare(page,"restorePending",false)
        wait(80)
        const columns=grid(page).columns
        page.scrollView.positionViewAtIndex(20,ListView.Beginning)
        wait(80)
        // The first entry clear of the list's column names, when they stay in view.
        function topIndex() { const view=page.scrollView,under=listOf(page)?.overlap || 0;return view.indexAt(0,view.contentY+under+view.spacing+1) }
        compare(topIndex(),20)
        // The toggle scrolled away with the header; its mode is what it switches.
        controlsOf(page).viewMode.toggle()
        tryVerify(()=>listOf(page) !== null)
        wait(150)
        verify(topIndex() >= 20*columns && topIndex() < 21*columns,"the list starts at a record the grid showed at its top: "+topIndex())
        const names=findChild(page,"collectionColumnNames"),shown=listRow(page,topIndex())
        verify(shown.mapToItem(page,0,0).y >= names.mapToItem(page,0,names.height).y-1,"that record is not under the column names")
        page.scrollView.positionViewAtIndex(20*columns+columns+1,ListView.Beginning)
        wait(80)
        controlsOf(page).viewMode.toggle()
        tryVerify(()=>grid(page) !== null)
        wait(150)
        compare(topIndex(),21,"the grid comes back to the row that holds the list's top record")
        compare(opens(page),1,"switching the view does not open the collection again")
    }
    function test_a_double_clicked_track_row_plays_it() {
        const page=openList({knownCount:20,kinds:["track"],items:[]})
        tryVerify(()=>listRow(page,2) !== null)
        const row=listRow(page,2)
        mouseDoubleClickSequence(row,row.width/2,row.height/2)
        tryVerify(()=>collection(page).calls.some(call=>call[0] === "action" && call[1] === "row:2"),1000,"the double click asks for that row's action")
        const tracks=findChild(page,"collectionTracks")
        tryCompare(tracks,"lastAction","play")
        compare(tracks.lastRow,2)
    }
    function test_a_single_click_on_a_track_only_selects_it() {
        const page=openList({knownCount:20,kinds:["track"],items:[]})
        tryVerify(()=>listRow(page,2) !== null)
        const row=listRow(page,2)
        mouseClick(row,row.width/2,row.height/2)
        wait(50)
        compare(collection(page).calls.filter(call=>call[0] === "action").length,0,"a click on a track asks for nothing")
        compare(findChild(page,"collectionTracks").lastAction,"")
        compare(listOf(page).selectedIndex,2)
        verify(row.selected,"the clicked row shows it is selected")
        verify(!listRow(page,1).selected)
    }
    function test_a_record_row_opens_on_a_click_even_with_quick_view_on() {
        SettingsModel.quickViewClick=true
        SettingsModel.keep(viewKey,"list")
        const page=openList({knownCount:4,kinds:["album"]})
        tryVerify(()=>listRow(page,0) !== null)
        const row=listRow(page,0)
        mouseClick(row,row.width/2,row.height/2)
        tryCompare(Navigation,"selectedId",-1)
        compare(actions(page).quickIndex,-1,"a list has no quick view to pin")
        compare(listOf(page).selectedIndex,0)
    }
    function test_an_empty_list_says_so() {
        const page=openList({knownCount:0,kinds:["track"],items:[]})
        compare(collection(page).busy,false)
        verify(findChild(page,"collectionEmpty").visible,"an empty list says there are no results")
        verify(!findChild(page,"collectionSkeleton").active,"nothing is loading")
    }
    function test_an_error_shows_in_the_list_too() {
        const page=openList({knownCount:0,kinds:["track"],items:[]})
        const model=collection(page),state=JSON.parse(model.document)
        state.error="The source could not be read.";state.stale=true
        model.document=JSON.stringify(state)
        const error=findItem(page,item=>item.text === "The source could not be read.")
        verify(error && error.visible,"the list shows the error")
        const reload=findItem(page,item=>item.text === "Reload" && typeof item.clicked === "function")
        verify(reload && reload.visible,"a stale list offers to reload")
        verify(!findChild(page,"collectionEmpty").visible,"an error is not an empty result")
    }
    function test_a_loading_collection_shows_its_skeleton_where_rows_go_data() {
        return [{tag:"list",kinds:["track"],tracks:true},{tag:"grid",kinds:["album"],tracks:false}]
    }
    function test_a_loading_collection_shows_its_skeleton_where_rows_go(data) {
        Sources.pages={"fixture native:saved:all":document({knownCount:0,kinds:data.kinds,items:[],updating:true,request_pending:true})}
        const page=createTemporaryObject(collectionFactory,test)
        tryVerify(()=>findChild(page,"collectionSkeleton")?.item !== null)
        wait(80)
        const loader=findChild(page,"collectionSkeleton"),skeleton=loader.item
        compare(skeleton.tracks,data.tracks)
        if (data.tracks) compare(skeleton.trackRowHeight,KitTheme.Metrics.rowCompact,"the skeleton rows are as tall as the rows")
        verify(!findChild(page,"collectionEmpty").visible,"a loading list is not empty")
        const controls=controlsOf(page),bottom=controls.mapToItem(page,0,controls.height).y
        const top=skeleton.mapToItem(page,0,0).y-bottom
        if (data.tracks) compare(Math.round(top),KitTheme.Metrics.gap12+KitTheme.Metrics.rowHeader+KitTheme.Metrics.gap12,"skeleton rows start where rows start")
        else compare(Math.round(top+KitTheme.Metrics.cardRing),KitTheme.Metrics.gap12+KitTheme.Metrics.cardRing,"skeleton cards start where cards start")
        const state=JSON.parse(collection(page).document)
        state.header.updating=false;collection(page).document=JSON.stringify(state)
        tryCompare(loader,"active",false)
    }
    function test_another_collection_decides_its_own_shape() {
        const tracks="fixture native:saved:tracks",records="fixture native:saved:albums"
        const album=at=>({rowToken:"row:"+at,kind:"album",ref:"album:"+at,title:"Record "+at})
        Sources.pages={}
        Sources.pages[tracks]=document({base_key:tracks,knownCount:4,items:[]})
        // The records' header arrives before any of their rows.
        Sources.pages[records]=document({base_key:records,knownCount:0,items:[]})
        const page=createTemporaryObject(collectionFactory,test,{source:tracks})
        tryVerify(()=>listOf(page) !== null,1000,"rows of tracks make a list")
        compare(SettingsModel.kept("ui.source.fixture.collection.shape "+tracks),"track")
        page.source=records
        wait(50)
        compare(page.shownMode,"grid","the tracks read before must not shape the records before their rows arrive")
        compare(SettingsModel.kept("ui.source.fixture.collection.shape "+records),"","the tracks read before must not decide the records' shape")
        const model=collection(page)
        model.originals=[album(0),album(1),album(2),album(3)];model.count=4;model.seek(0,3)
        tryVerify(()=>grid(page) !== null,1000,"rows of records make a grid")
        compare(SettingsModel.kept("ui.source.fixture.collection.shape "+records),"album","the records' own rows decide their shape")
    }
    function test_the_list_keeps_its_place_when_rows_arrive() {
        const page=openList({knownCount:100,kinds:["track"],items:[]})
        tryVerify(()=>page.scrollView.count>0)
        const view=page.scrollView
        view.contentY=view.originY-view.topMargin+1500
        wait(50)
        collection(page).count=200
        wait(100)
        const offset=view.contentY-view.originY+view.topMargin
        verify(Math.abs(offset-1500)<1,"the next page of rows must not send the list back to the top: "+offset)
    }
    function test_an_untouched_view_keeps_its_top_margin_when_rows_arrive_data() {
        return [{tag:"list-header-first",kinds:["track"],from:0},{tag:"list-more-rows",kinds:["track"],from:100},
                {tag:"grid-header-first",kinds:["album"],from:0},{tag:"grid-more-rows",kinds:["album"],from:100}]
    }
    function test_an_untouched_view_keeps_its_top_margin_when_rows_arrive(data) {
        // A first visit: the header comes with no rows, and the skeleton stands where they go.
        Sources.pages={"fixture native:saved:all":document({knownCount:data.from,kinds:data.kinds,items:[],updating:data.from === 0})}
        const page=createTemporaryObject(collectionFactory,test)
        tryVerify(()=>page.scrollView !== null && page.scrollView.headerItem !== null)
        wait(80)
        compare(findChild(page,"collectionSkeleton").active,data.from === 0)
        const view=page.scrollView
        compare(Math.round(view.headerItem.mapToItem(page,0,0).y),KitTheme.Metrics.contentTop)
        collection(page).count=data.from+100
        wait(80)
        collection(page).count=data.from+200
        wait(80)
        compare(Math.round(view.contentY-view.originY+view.topMargin),0,"nobody scrolled: the view stays at its start")
        compare(Math.round(view.headerItem.mapToItem(page,0,0).y),KitTheme.Metrics.contentTop,"the header keeps the page's top margin")
    }
    function test_a_grid_made_by_a_switch_keeps_its_place_when_rows_arrive() {
        SettingsModel.keep(viewKey,"list")
        const page=openList({knownCount:100,kinds:["album"],items:[]})
        controlsOf(page).viewMode.toggle()
        tryVerify(()=>grid(page) !== null)
        wait(150)
        const view=page.scrollView
        view.contentY=view.originY-view.topMargin+900
        wait(50)
        collection(page).count=200
        wait(100)
        const offset=view.contentY-view.originY+view.topMargin
        verify(Math.abs(offset-900)<1,"the next page of rows must not send the grid back to the top: "+offset)
    }
    function test_a_list_collection_never_builds_a_grid() {
        Sources.pages={"fixture native:saved:all":document({knownCount:20,kinds:["track"],items:[]})}
        const page=createTemporaryObject(watchedFactory,test)
        tryVerify(()=>listOf(page) !== null)
        wait(80)
        compare(page.built,["CollectionList"],"the view waits for the header that says what it holds")
    }
    function test_the_playing_track_is_marked_data() {
        return [{tag:"track list",kinds:["track"],kind:"track"},{tag:"feed list",kinds:["album","track"],kind:"track"}]
    }
    function test_the_playing_track_is_marked(data) {
        SettingsModel.keep(viewKey,"list")
        const items=[0,1,2].map(at=>({kind:at === 1 ? "track" : data.kinds[0],ref:"item:"+at,title:"Item "+at,path:"p:"+(at+1)}))
        const page=openList({knownCount:3,kinds:data.kinds,items:items})
        tryVerify(()=>listRow(page,2) !== null)
        const marks=()=>[0,1,2].map(at=>listRow(page,at).playing)
        Player.path="p:2"
        tryCompare(listRow(page,1),"playing",true)
        compare(marks().filter(on=>on).length,1,"only the playing track is marked")
        Player.path="p:3"
        if (data.tag === "track list") { tryCompare(listRow(page,2),"playing",true); compare(marks(),[false,false,true]) }
        else compare(marks(),[false,false,false],"a row of another kind is never playing")
        Player.path=""
        tryCompare(listRow(page,1),"playing",false)
        compare(marks(),[false,false,false])
    }
    function test_the_column_names_stay_in_view_while_the_rows_scroll_data() {
        return [{tag:"track",kinds:["track"],cell:"collectionColumn-title"},{tag:"release",kinds:["album"],cell:"collectionColumn-item"},
                {tag:"feed",kinds:["album","track"],cell:"collectionColumn-item"}]
    }
    function test_the_column_names_stay_in_view_while_the_rows_scroll(data) {
        SettingsModel.keep(viewKey,"list")
        const page=openList({knownCount:200,kinds:data.kinds,items:[]})
        tryVerify(()=>listRow(page,0) !== null)
        const view=page.scrollView,top=view.mapToItem(page,0,0).y
        const start=view.originY-view.topMargin,headerHeight=view.headerItem.height,pitch=listOf(page).rowHeight
        view.contentY=start+headerHeight+pitch*5
        wait(80)
        const cell=()=>findChild(page,data.cell),place=()=>Math.round(cell().mapToItem(page,0,0).y)
        const pinned=place()
        verify(cell().visible && pinned >= Math.round(top),"the column names stay in the list's viewport: "+pinned+" under "+top)
        verify(pinned < top+KitTheme.Metrics.rowHeader+KitTheme.Metrics.gap12,"the column names sit at the viewport's top: "+pinned)
        view.contentY=start+headerHeight+pitch*9
        wait(80)
        compare(place(),pinned,"scrolling more rows leaves the column names where they are")
    }
    function test_the_pinned_column_names_take_the_clicks_over_the_rows_data() {
        return [{tag:"release",kinds:["album"],cell:"collectionColumn-item"},{tag:"track",kinds:["track"],cell:"collectionColumn-index"}]
    }
    function test_the_pinned_column_names_take_the_clicks_over_the_rows(data) {
        SettingsModel.keep(viewKey,"list")
        const page=openList({knownCount:200,kinds:data.kinds,items:[]})
        tryVerify(()=>listRow(page,0) !== null)
        const view=page.scrollView,list=listOf(page)
        view.contentY=view.originY-view.topMargin+view.headerItem.height+list.rowHeight*5
        wait(80)
        const names=findChild(page,"collectionColumnNames")
        compare(Math.round(names.mapToItem(view,0,0).y),0,"the column names are pinned")
        const before=list.selectedIndex
        // The strip's right end, past every cell, and a cell that filters nothing.
        mouseClick(names,names.width-KitTheme.Metrics.gap4,names.height/2)
        const cell=findChild(page,data.cell),inside=cell.mapToItem(names,cell.width/2,cell.height/2)
        mouseDoubleClickSequence(names,inside.x,inside.y)
        wait(80)
        compare(collection(page).calls.filter(call=>call[0] === "action"),[],"no row under the strip answers")
        compare(list.selectedIndex,before,"no row under the strip is selected")
    }
    function test_a_pinned_filter_cell_still_takes_its_tap() {
        SettingsModel.keep(viewKey,"list")
        const page=openList({knownCount:200,kinds:["track"],items:[]})
        tryVerify(()=>listRow(page,0) !== null)
        const view=page.scrollView
        view.contentY=view.originY-view.topMargin+view.headerItem.height+listOf(page).rowHeight*5
        wait(80)
        const head=findItem(page,item=>item.cells !== undefined && typeof item.requested === "function" && item.filters !== undefined)
        const asked=createTemporaryObject(spyFactory,test,{target:head,signalName:"requested"})
        const title=findChild(page,"collectionColumn-title")
        mouseClick(title,title.width/2,title.height/2)
        tryCompare(asked,"count",1)
    }
    function test_a_list_row_opens_its_artist_page_data() {
        return [{tag:"track",kinds:["track"]},{tag:"feed",kinds:["album","track"]}]
    }
    function test_a_list_row_opens_its_artist_page(data) {
        SettingsModel.keep(viewKey,"list")
        const page=openList({knownCount:1,kinds:data.kinds,items:[
            {rowToken:"row:0",kind:"track",ref:"track:1",title:"First song",artist:"Singer",artist_ref:"artist:9"}]})
        tryVerify(()=>listRow(page,0) !== null)
        const artist=findChild(listRow(page,0),"collectionArtist")
        mouseClick(artist,2,artist.height/2)
        compare(Navigation.went,["source","fixture native:artist:9"])
    }
    function test_a_list_row_opens_its_album_page() {
        SettingsModel.keep(viewKey,"list")
        Navigation.page=""
        const page=openList({knownCount:2,kinds:["track"],items:[
            {rowToken:"row:0",kind:"track",ref:"track:1",title:"First song",album:"First record",album_ref:"album:4"},
            {rowToken:"row:1",kind:"track",ref:"track:2",title:"Second song",album:"Second record"}]})
        tryVerify(()=>listRow(page,1) !== null)
        const plain=findChild(listRow(page,1),"collectionAlbum")
        mouseClick(plain,2,plain.height/2)
        tryCompare(listOf(page),"selectedIndex",1,1000,"an album without a page picks its row")
        compare(Navigation.page,"","and opens nothing")
        const album=findChild(listRow(page,0),"collectionAlbum")
        mouseClick(album,2,album.height/2)
        // The record's card, as the record's own row opens it; the fixture's card is -7.
        compare(Navigation.page,"album")
        compare(Navigation.selectedId,-7)
        compare(Navigation.went,[],"a record does not open as a source page")
        compare(listOf(page).selectedIndex,1,"following the album does not pick its row")
    }
    function test_a_first_visit_shows_its_skeleton_before_any_view() {
        Sources.pages={"fixture native:saved:all":document({knownCount:20,kinds:["track"],items:[]})}
        const page=createTemporaryObject(watchedFactory,test,{visible:false})
        const model=collection(page)
        model.headerLater=true
        page.visible=true
        tryCompare(model,"busy",true)
        tryVerify(()=>findChild(page,"collectionSkeleton")?.item?.visible === true,1000,"the page shows its skeleton while the header is on its way")
        verify(controlsOf(page) !== null,"and its controls")
        compare(page.scrollView,null,"no view is built before the header says what the collection holds")
        compare(page.built,[])
        model.answer(model.key)
        tryVerify(()=>listOf(page) !== null)
        wait(80)
        compare(page.built,["CollectionList"],"the header builds only the view it decides")
    }
    function test_a_hidden_list_comes_back_without_building_a_grid() {
        Sources.pages={"fixture native:saved:all":document({knownCount:20,kinds:["track"],items:[]})}
        const page=createTemporaryObject(watchedFactory,test)
        tryVerify(()=>listOf(page) !== null)
        wait(80)
        page.visible=false
        wait(80)
        compare(page.shownMode,"list","a hidden list keeps its mode while its header is gone")
        page.visible=true
        tryCompare(collection(page),"count",20)
        tryVerify(()=>listOf(page) !== null)
        wait(80)
        compare(page.built,["CollectionList"],"showing the list again builds no grid")
        compare(page.modes,["list"],"the list is the only mode shown")
    }
    function test_a_new_query_on_a_list_never_builds_a_grid() {
        const base="fixture native:saved:all",filtered=base+":filtered"
        Sources.pages={}
        Sources.pages[base]=document({base_key:base,knownCount:20,kinds:["track"],items:[]})
        Sources.pages[filtered]=document({base_key:base,knownCount:10,kinds:["track"],items:[]})
        const page=createTemporaryObject(watchedFactory,test)
        tryVerify(()=>listOf(page) !== null)
        wait(80)
        page.source=filtered
        tryCompare(collection(page),"count",10)
        wait(80)
        compare(page.built,["CollectionList"],"a new query on a list builds no grid")
        compare(page.modes,["list"],"the list is the only mode shown")
    }
    readonly property string shapeKey: "ui.source.fixture.collection.shape fixture native:saved:all"
    function songs(count) { const out=[];for (let at=0;at<count;++at) out.push({rowToken:"row:"+at,kind:"track",ref:"track:"+at,title:"Song "+at});return out }
    function test_an_active_filter_leaves_the_shape_undecided_data() {
        return [{tag:"toggle on",filters:{favorites:true,text:""}},{tag:"text",filters:{favorites:false,text:"song"}},{tag:"choice",filters:{membership:"saved"}}]
    }
    function test_an_active_filter_leaves_the_shape_undecided(data) {
        const base="fixture native:saved:all",filtered=base+":active"
        Sources.pages={}
        Sources.pages[filtered]=document({base_key:base,filters:data.filters,order:"added",knownCount:4,items:songs(4)})
        Sources.pages[base]=document({base_key:base,knownCount:4})
        const page=createTemporaryObject(collectionFactory,test,{source:filtered})
        tryCompare(collection(page),"count",4)
        wait(80)
        compare(SettingsModel.kept(shapeKey),"","an active filter does not decide the shape")
        compare(page.shownMode,"grid","an undecided filtered page stays on the default, never on track columns")
        verify(findChild(page,"collectionViewToggle").visible,"the toggle is still offered")
        page.source=base
        tryCompare(collection(page),"count",4)
        tryVerify(()=>SettingsModel.kept(shapeKey) === "album,track,artist",1000,"the page without filters decides: "+SettingsModel.kept(shapeKey))
        verify(findChild(page,"collectionViewToggle").visible,"mixed rows keep the toggle")
    }
    function test_a_kept_route_with_its_filters_cleared_decides_the_shape() {
        // The form CollectionControls.navigate() keeps: every filter cleared, and an order.
        const base="fixture native:saved:all",kept=base+":filtered"
        Sources.pages={}
        Sources.pages[kept]=document({base_key:base,filters:{favorites:false,text:""},order:"title",knownCount:4,items:songs(4)})
        const page=createTemporaryObject(collectionFactory,test,{source:kept})
        tryCompare(collection(page),"count",4)
        tryVerify(()=>SettingsModel.kept(shapeKey) === "track",1000,"cleared filters decide, whatever the order: "+SettingsModel.kept(shapeKey))
        tryVerify(()=>listOf(page) !== null,1000,"a collection of tracks shows as a list")
        verify(!findChild(page,"collectionViewToggle").visible,"and offers no toggle")
    }
    function test_clearing_the_filter_in_the_same_visit_decides_the_shape() {
        const base="fixture native:saved:all",active=base+":active"
        Sources.pages={}
        Sources.pages[active]=document({base_key:base,filters:{favorites:true},order:"added",knownCount:4,items:songs(4),
            filter_controls:[{key:"favorites",type:"toggle",label:"Favorites"}]})
        Sources.pages[base+":filtered"]=document({base_key:base,filters:{favorites:false},order:"added",knownCount:4,items:songs(4)})
        const page=createTemporaryObject(collectionFactory,test,{source:active})
        tryCompare(collection(page),"count",4)
        wait(80)
        compare(SettingsModel.kept(shapeKey),"")
        controlsOf(page).applyField("favorites",false,[])
        compare(NativePages.requests[NativePages.requests.length-1][1].filters,{favorites:false})
        // The router opens the route the controls went to.
        page.source=Navigation.went[1]
        tryCompare(collection(page),"count",4)
        tryVerify(()=>SettingsModel.kept(shapeKey) === "track",1000,"clearing the filter lets the rows decide: "+SettingsModel.kept(shapeKey))
    }
    function test_a_pending_favorite_shows_on_its_list_row() {
        const page=openList({knownCount:20,kinds:["track"],items:[],actions:{favorite:true}})
        tryVerify(()=>listRow(page,2) !== null)
        const rowActions=actions(page)
        compare(listRow(page,2).favoriteBusy,false)
        rowActions.pendingAction={purpose:"favorite",token:"row:1",x:0,y:0,on:true,at:1}
        tryCompare(listRow(page,1),"favoriteBusy",true)
        compare(listRow(page,2).favoriteBusy,false,"only the asked row waits")
        rowActions.pendingAction=null
        rowActions.favoriteAction={token:"row:2",ref:"track:2"}
        tryCompare(listRow(page,2),"favoriteBusy",true)
        compare(listRow(page,1).favoriteBusy,false)
        rowActions.favoriteAction=null
        tryCompare(listRow(page,2),"favoriteBusy",false)
    }
    function test_the_feed_rows_know_whether_favorites_exist_data() {
        return [{tag:"with favorites",actions:{favorite:true},on:true},{tag:"without",actions:{},on:false}]
    }
    function test_the_feed_rows_know_whether_favorites_exist(data) {
        SettingsModel.keep(viewKey,"list")
        const page=openList({knownCount:4,kinds:["album","track"],actions:data.actions})
        tryVerify(()=>listRow(page,1) !== null)
        compare(listRow(page,1).favorites,data.on)
    }
}
