pragma Singleton
import QtQuick

QtObject {
    property var status: ({phase:"idle",busy:false,profile:"profile",destination:"storage",label:"Choose music for this storage",remove_unselected:false,plan:"",removals:0,error:null})
    property var data: ({has_profiles:true,profile_folder:"Chilpa",storage_detail:"40 GiB available of 64 GiB",profile_names:["Player SD"],profile_values:["profile"],destination_names:["Player · Memory card"],destination_values:["storage"],destination_enabled:[true],destination_details:["40 GiB available"],options:[],selected:"1 selection",can_review:true,change_count:3,page_count:2})
    property string snapshot: JSON.stringify(status)
    property string catalog: JSON.stringify(data)
    property string pageRows: '[{"path":"Music/a.flac","action":"Copy","title":"A song","artist":"Artist","album":"Album","size":"24 MiB"}]'
    property var music: ({})
    property string browser: JSON.stringify(music)
    property var deviceData: ({loaded:true,loading:false,error:null,kind:"player",view:"albums",origin:"all",query:"",page:0,pages:1,total:0,location:"",can_back:false,complete:true,rows:[],checked_count:0,checked_bytes:"0 B",staged_count:0,staged_bytes:"0 B",staged:[],bytes:0,bytes_text:"0 B",no_cover:0,space:{capacity:0,available:0,"this":0,other:0,foreign:0,complete:true,labels:{}}})
    property string device: JSON.stringify(deviceData)
    property int reads: 0
    readonly property bool busy: status.busy
    property int page: 0
    property bool hasConnected: true
    property int polls: 0
    property int enters: 0
    property int leaves: 0
    property var lastAction: []
    signal profileCreated()
    signal selectionStaged()
    // As the bridge does: music staged while no screen is open waits for the next screen's enter().
    property bool selectionWaiting: false
    function enter() { enters++; if (selectionWaiting) { selectionWaiting = false; selectionStaged() } }
    function staged() { if (enters > leaves) selectionStaged(); else selectionWaiting = true }
    function leave() { leaves++ }
    function poll() { polls++ }
    function connectionsChanged() { lastAction = ["connectionsChanged"] }
    function refresh() { lastAction = ["refresh"] }
    function releasePlayer() { lastAction = ["release"] }
    // As the facade does: another profile aligns its own storage, or none while that one is not connected.
    function selectProfile(id) {
        lastAction = ["profile",id]
        if (id === status.profile) return
        const own = (data.destinations || []).find(row => row.profile === id)
        setStatus({profile:id,destination:own ? own.id : ""})
    }
    // As the facade does: the choice published before the call returns, the status keeping only an
    // error that offers to release a held player, and the catalog parsed anew. Every storage asked
    // for is logged; one the facade refuses leaves the status's error and keeps the old storage.
    property var chosenDestinations: []
    property var destinationRefusal: null
    function selectDestination(id) {
        lastAction = ["destination",id]
        chosenDestinations = chosenDestinations.concat([id])
        if (destinationRefusal) { setStatus({error:destinationRefusal}); return }
        setStatus({destination:id,error:status.error && status.error.release ? status.error : null})
        data = JSON.parse(JSON.stringify(Object.assign({},data,{storage_detail:"after " + id})))
    }
    function createProfile(name,folder) { lastAction = ["create",name,folder] }
    function forgetProfile(id) { lastAction = ["forget",id] }
    function toggle(id) { lastAction = ["toggle",id] }
    function useEpisode(source,id) { lastAction = ["episode",source,id]; staged(); return true }
    function usePlaylist(id) { lastAction = ["playlist",id]; staged(); return true }
    function useTracks(ids) { data = Object.assign({},data,{filter:""}); lastAction = ["tracks",ids]; staged(); return true }
    function filter(text) { data = Object.assign({},data,{filter:text}); lastAction = ["filter",text] }
    function selectionKind(kind) { data = Object.assign({},data,{selection_kind:kind,selection_page:0}); lastAction = ["selectionKind",kind] }
    function selectionPage(page) { data = Object.assign({},data,{selection_page:page}); lastAction = ["selectionPage",page] }
    function browserView(view) { music = Object.assign({},music,{view:view,album:null,query:"",page:0}); lastAction = ["browserView",view] }
    function removals(enabled) { lastAction = ["removals",enabled] }
    function preview(recover) { lastAction = ["preview",recover] }
    function apply(token,managed,other,foreign,verifyCopies) { lastAction = ["apply",token,managed,other,foreign,verifyCopies] }
    function cancel() { lastAction = ["cancel"] }
    function changePage(at) { page = at; lastAction = ["page",at] }
    function showChanges(kind) { lastAction = ["show",kind] }
    function eject() { lastAction = ["eject"] }
    function browse(source) {
        lastAction = ["browse",source]
        music = {source:source,title:source === "recorded" ? "Player SD" : "Evening music",recorded:source === "recorded",notice:source === "recorded" ? "Last synced with Chilpa. Files changed elsewhere may differ." : "",can_back:source !== "recorded",level:"albums",rows:[{id:"album:0",title:"Record",detail:"Artist · 2 tracks",kind:"album",open:true}],page:0,pages:1}
    }
    function openBrowserAlbum(id) {
        lastAction = ["album",id]
        music = Object.assign({},music,{album:"Record",can_back:true,level:"tracks",rows:[{id:"track:0",title:"First song",detail:"Artist · Disc 1",kind:"track",open:false},{id:"track:1",title:"Second song",detail:"Artist · Disc 2",kind:"track",open:false}]})
    }
    function browserBack() { lastAction = ["browserBack"]; if (music.album) music = Object.assign({},music,{album:null,level:"albums",rows:[{id:"album:0",title:"Record",detail:"Artist · 2 tracks",kind:"album",open:true}],can_back:!music.recorded}); else music = ({}) }
    function filterBrowser(text) { lastAction = ["browserFilter",text] }
    function browserPage(at) { lastAction = ["browserPage",at] }
    function closeBrowser() { music = ({}) }
    function reloadBrowser() { lastAction = ["browse",music.source] }
    function readDevice() { reads++; lastAction = ["readDevice"] }
    function deviceView(view) { lastAction = ["deviceView",view] }
    function deviceOrigin(origin) { lastAction = ["deviceOrigin",origin] }
    function deviceSearch(text) { lastAction = ["deviceSearch",text] }
    function devicePage(page) { lastAction = ["devicePage",page] }
    function deviceOpen(id) { lastAction = ["deviceOpen",id] }
    function deviceBack() { lastAction = ["deviceBack"] }
    function deviceToggle(id) { lastAction = ["deviceToggle",id] }
    function clearDeviceChecks() { lastAction = ["clearDeviceChecks"] }
    // As the facade does, synchronously: the checked files join Changes, or the status says why not.
    property var stageRefusal: null
    function stageDeviceRemovals() {
        lastAction = ["stageDeviceRemovals"]
        if (stageRefusal) setStatus({error:stageRefusal})
        else setDevice({staged_count:(deviceData.staged_count || 0) + (deviceData.unstaged_count || 0),unstaged_count:0})
    }
    function unstageDeviceRemoval(path, storage) { lastAction = ["unstageDeviceRemoval",path,storage] }
    function clearStagedRemovals() { lastAction = ["clearStagedRemovals"] }
    function discardReview() { lastAction = ["discardReview"] }
    function setDevicePicture(source) { lastAction = ["setDevicePicture",source] }
    function clearDevicePicture() { lastAction = ["clearDevicePicture"] }
    function setDevice(value) { deviceData = Object.assign({},deviceData,value) }
    function setStatus(value) { status = Object.assign({},status,value) }
}
