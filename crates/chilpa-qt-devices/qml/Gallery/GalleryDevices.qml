import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../Components"
import "../Patterns"
import "../Theme"

Item {
    id: gallery
    implicitHeight: samples.implicitHeight
    readonly property var space: ({ capacity: 256060514304, available: 61203283968, "this": 40265318400, other: 8053063680, foreign: 146538848256, complete: true, capacity_text: "238.5 GiB", available_text: "57.0 GiB", this_text: "37.5 GiB", other_text: "7.5 GiB", foreign_text: "136.5 GiB", labels: { "this": "This Chilpa", other: "Other Chilpa", foreign: "Not from Chilpa", free: "Free" } })
    readonly property var changes: [{path:"Music/a.flac",action:"Copy",title:"First song",artist:"Artist",album:"Album",size:"24 MiB",origin_label:"This Chilpa",approval:"",reason_label:""},{path:"Old/b.mp3",action:"Remove",title:"Old song",artist:"",album:"",size:"16 MiB",origin_label:"Not from Chilpa",approval:"foreign",reason_label:"Chosen in Device"}]
    readonly property var document: ({has_profiles: true, profile_enabled:[true,false], profiles:[{id:"demo",name:"Player SD",connected:true,detail:"Player · Memory card",folder:"Chilpa",kind:"player"},{id:"offline",name:"Reader card",connected:false,detail:"",folder:"/run/media/reader/Chilpa",kind:"card"}],
        destinations:[{id:"storage",name:"Player · Memory card",player:"Player",storage:"Memory card",capacity:"238.5 GiB",available:"57.0 GiB",detail:"57.0 GiB available of 238.5 GiB",writable:true,kind:"player",profile:"demo",managed:[{profile:"demo",name:"Player SD",folder:"Chilpa"}]},{id:"volume:car",name:"Car SD · Memory card",player:"Car SD",storage:"Memory card",capacity:"59.4 GiB",available:"21.0 GiB",detail:"21.0 GiB available of 59.4 GiB",writable:true,kind:"card",profile:""}],
        profile_folder:"Chilpa", device_picture:"", device_picture_version:0, selected: "2 selections", options:[{id:"one",name:"Evening music",description:"12 tracks",checked:true,kind:"playlist",art:""},{id:"two",name:"A saved query",description:"genre:Jazz year:1960..1969",checked:false,kind:"query",art:""}], selection_total: 2, can_review: true, change_count: 3, page_count: 2})
    readonly property var reviewed: ({phase:"review",label:"Ready to sync",profile:"demo",destination:"storage",plan:"demo-plan",summary:"2 to copy · 0 to update · 3 to remove · 20 unchanged",required:"80 MiB",copies:2,removals:3,removals_managed:1,removals_other:1,removals_foreign:1,can_sync:true,covers:4,duplicates:6,approval_labels:{managed:"I approve removing 1 managed file",other:"I approve removing 1 file from another Chilpa",foreign:"I approve removing 1 file not from Chilpa"},copy_bytes:3000000,copy_bytes_text:"2.9 MiB",available_after:61200000000,available_after_text:"57.0 GiB free after sync"})
    readonly property var rows: [{id:"album:0",kind:"album",title:"Kind of Blue",detail:"Miles Davis · 5 tracks",origin:"this",origin_label:"This Chilpa",origin_tag:"",cover:"embedded",art:"",size:"312.4 MiB",checked:false,stageable:false,open:true},
        {id:"album:1",kind:"album",title:"The Köln Concert",detail:"Keith Jarrett · 4 tracks",origin:"other",origin_label:"Other Chilpa · mini",origin_tag:"From other Chilpa instance",cover:"none",art:"",size:"1.4 GiB",checked:true,stageable:true,open:true}]
    readonly property var device: ({loaded:true,kind:"player",view:"albums",origin:"all",query:"",page:0,pages:3,total:48,location:"",can_back:false,complete:true,rows:gallery.rows,space:gallery.space,checked_count:4,checked_bytes:"1.4 GiB",unstaged_count:3,staged_count:1,staged_bytes:"40.1 MiB",staged:[{path:"Podcasts/old.mp3",storage:true,title:"old",origin:"foreign",origin_label:"Not from Chilpa",size:"40.1 MiB"}],bytes:1000,bytes_text:"146.2 GiB",no_cover:1})
    DeviceProfiles { id: profiles; rows: gallery.document.profiles; onForgetAsked: id => rows = rows.filter(row => row.id !== id) }
    Column {
        id: samples
        width: parent.width
        spacing: Metrics.gap16
        DeviceHeader { width: parent.width; document: gallery.document; status: gallery.reviewed; onProfilesAsked: profiles.open() }
        DeviceHeader { width: DeviceLayout.selectWidth + DeviceLayout.tileWidth; busy: true; document: Object.assign({}, gallery.document, {profile_enabled:[false]}); status: ({profile:"offline"}) } // derived: a width that wraps the tools under the title
        SubTabs { options: [{value:"albums",text:"Albums"},{value:"songs",text:"Songs"},{value:"folders",text:"Folders"}]; current: "albums" }
        SubTabs { small: true; options: [{value:"all",text:"All"},{value:"foreign",text:"Not from Chilpa"}]; current: "all" }
        OriginTag { tag: "From other Chilpa instance" }
        CapacityBar { width: Math.min(parent.width, DeviceLayout.capacityWidth); space: gallery.space; freeText: "57.0 GiB free" }
        CapacityBar { width: Math.min(parent.width, DeviceLayout.capacityWidth); space: gallery.space; adding: 3000000000; addingText: "+ 2.8 GiB"; freeText: "54.2 GiB free after sync"; low: true }
        Row { spacing: Metrics.gap16; DeviceArt { kind: "player" } DeviceArt { kind: "card"; dim: true } DeviceArt { kind: "folder" } }
        Row { spacing: Metrics.gap16; AlbumTile { width: DeviceLayout.tileWidth; title: "Kind of Blue"; detail: "Miles Davis"; cover: "none"; tag: "Not from Chilpa"; checkable: true; stageable: true } AlbumTile { width: DeviceLayout.tileWidth; title: "Evening music"; detail: "12 tracks"; glyph: Icons.playlist; checkable: true; stageable: true; checked: true } }
        DeviceItemRow { width: parent.width; entry: gallery.rows[1] }
        DeviceItemRow { width: parent.width; narrow: true; entry: gallery.rows[0] }
        DeviceViewBar { width: parent.width; tabs: [{value:"albums",text:"Albums"},{value:"songs",text:"Songs"}]; tab: "albums"; filters: [{value:"all",text:"All"},{value:"foreign",text:"Not from Chilpa"}]; filter: "all"; placeholder: "Search the player…"; reloadTip: "Read the player again" }
        DeviceViewBar { width: parent.width; narrow: true; tabs: [{value:"albums",text:"Albums"},{value:"songs",text:"Songs"}]; tab: "songs"; filters: [{value:"all",text:"All"},{value:"foreign",text:"Not from Chilpa"}]; filter: "foreign"; placeholder: "Search the player…" }
        Row { spacing: Metrics.gap8; BarIconButton { tip: "Show as a grid"; glyph: Icons.layoutGrid; choice: true; checked: true } BarIconButton { tip: "Show as a list"; glyph: Icons.layoutList; choice: true } BarIconButton { tip: "Read the player again"; glyph: Icons.refresh } }
        DeviceConnectedNow { width: parent.width; rows: gallery.document.destinations; profiles: gallery.document.profiles; current: "demo" }
        DeviceHero { width: parent.width; document: gallery.document; status: ({profile:"demo",destination:"storage"}); device: gallery.device }
        DeviceHero { width: parent.width; narrow: true; document: gallery.document; status: ({profile:"demo",destination:""}); device: ({loaded:false,kind:"card"}) }
        DevicePlayerCount { width: parent.width; device: Object.assign({}, gallery.device, {location:"Keith Jarrett", can_back:true, complete:false}); noun: "12 albums" }
        DevicePlayerView { width: parent.width; height: DeviceLayout.galleryHeight * 2; device: gallery.device } // derived: two sample heights for a grid
        DevicePlayerView { width: DeviceLayout.selectWidth + DeviceLayout.tileWidth; height: DeviceLayout.galleryHeight * 2; narrow: true; folded: true; device: gallery.device } // derived: a phone's width, folded
        DevicePlayerFoot { width: DeviceLayout.selectWidth + DeviceLayout.tileWidth; narrow: true; device: gallery.device; unstaged: 3 } // derived: a phone's width
        // A head riding a list's margin, as a folded view's bar does: a drag or the wheel over it moves the rows.
        Item {
            width: DeviceLayout.selectWidth + DeviceLayout.tileWidth // derived: a phone's width
            height: DeviceLayout.galleryHeight
            clip: true
            ListView { id: ridden; anchors.fill: parent; topMargin: riding.height; model: gallery.document.options.concat(gallery.document.options, gallery.document.options, gallery.document.options, gallery.document.options)
                delegate: Text { required property var modelData; height: DeviceLayout.rowHeight; verticalAlignment: Text.AlignVCenter; text: modelData.name; color: Theme.color.textPrimary } }
            Item { id: riding; width: parent.width; height: ridingTabs.height; y: -Math.max(0, ridden.contentY - ridden.originY + ridden.topMargin)
                SubTabs { id: ridingTabs; width: parent.width; options: [{value:"all",text:"All"},{value:"playlists",text:"Playlists"}]; current: "all" }
                ListRider { list: ridden; active: true } }
        }
        DevicePlayerFoot { width: parent.width; device: gallery.device; unstaged: 3 }
        DevicePlayerFoot { width: parent.width; device: gallery.device; unstaged: 2; stageFailed: true; error: ({message:"Choose at most 50,000 files to remove at once.",detail:"",recovery:false}) }
        DevicePane { width: parent.width; height: DeviceLayout.galleryHeight * 3; document: gallery.document; status: ({profile:"demo",destination:"storage"}); device: gallery.device } // derived: three sample heights for the whole section
        DevicePane { width: parent.width; height: DeviceLayout.galleryHeight * 3; document: Object.assign({}, gallery.document, {can_review:false}); device: ({loaded:false,kind:"player"}) // derived: three sample heights for a held player
            status: ({profile:"demo",destination:"",error:{message:"Another service is holding Player.",detail:"Releasing it closes that service.",recovery:false,release:{holder:{kind:"kde"},node:"/dev/bus/usb/003/025"}}})
            music: ({source:"recorded",title:"Player SD",recorded:true,notice:"Last synced with Chilpa. Files changed elsewhere may differ.",rows:[{id:"album:0",title:"An album",detail:"Artist · 12 tracks",kind:"album",open:true}],page:0,pages:1}) }
        DeviceSyncPane { width: parent.width; height: DeviceLayout.galleryHeight * 2; document: gallery.document; status: ({phase:"idle",remove_unselected:false}) } // derived: room for the list and its foot
        DeviceSyncPane { width: parent.width; height: DeviceLayout.galleryHeight * 2; document: Object.assign({}, gallery.document, {can_review:false,storage_notice:"The saved storage is not connected."}); status: ({phase:"idle",remove_unselected:true}) } // derived: room for the list and its foot
        DeviceSelection { width: parent.width; height: DeviceLayout.galleryHeight; rows: gallery.document.options }
        DeviceSelection { width: parent.width; height: DeviceLayout.galleryHeight; grid: false; rows: gallery.document.options }
        DeviceSelection { width: parent.width; height: DeviceLayout.galleryHeight; busy: true; waiting: "Loading device profiles…" }
        DevicePager { page:0; pages:3 }
        DevicePager { page:1; pages:3; busy:true }
        DevicePager { page:2; pages:3 }
        DeviceMusicRow { width: parent.width; entry: ({title:"An album",detail:"Artist · 12 tracks",kind:"album",open:true}) }
        DeviceMusicRow { width: parent.width; checkable:true; entry: ({title:"A selected album",detail:"Artist · 12 tracks",checked:true,open:true}) }
        DeviceMusicRow { width: parent.width; entry: ({title:"First song",detail:"Artist · Disc 1",number:1,kind:"track",open:false}) }
        DeviceMusicRow { width: parent.width; entry: ({title:"An artist",detail:"12 albums",kind:"artist",open:true}) }
        DeviceBrowser { width: parent.width; height: DeviceLayout.galleryHeight; document: ({source:"recorded",title:"Player SD",recorded:true,view:"artists",rows:[{id:"artist:0",title:"An artist",detail:"12 albums",kind:"artist",open:true}],page:0,pages:1}) }
        DeviceBrowser { width: parent.width; height: DeviceLayout.galleryHeight; document: ({source:"recorded",title:"Player SD",recorded:true,view:"playlists",rows:[{id:"playlist:0",title:"Evening music",path:"Playlists/Evening music.m3u8",kind:"playlist",open:true}],page:0,pages:1}) }
        DeviceBrowser { width: parent.width; height: DeviceLayout.galleryHeight; trail: "Sync › Queries"; document: ({source:"demo",title:"Evening music",can_back:true,rows:[{id:"album:0",title:"An album",detail:"Artist · 12 tracks",kind:"album",open:true}],page:0,pages:1}) }
        DeviceBrowser { width: parent.width; height: DeviceLayout.galleryHeight; document: ({source:"demo",title:"Evening music",album:"An album",can_back:true,rows:[{id:"track:0",title:"First song",detail:"Artist · Disc 1",number:1,kind:"track",open:false}],page:0,pages:2}) }
        DeviceBrowser { width: parent.width; height: DeviceLayout.galleryHeight; document: ({source:"recorded",title:"Player SD",recorded:true,notice:"Last synced with Chilpa. Files changed elsewhere may differ.",rows:[],page:0,pages:1}) }
        DeviceBrowser { width: parent.width; height: DeviceLayout.galleryHeight; document: ({source:"demo",title:"Evening music",query:"Missing song",rows:[],page:0,pages:1}) }
        DeviceBrowser { width: parent.width; height: DeviceLayout.galleryHeight; busy:true; document: ({source:"demo",title:"Evening music",loading:true,rows:[],page:0,pages:1}) }
        DeviceBrowser { width: parent.width; height: DeviceLayout.galleryHeight; document: ({source:"recorded",title:"Player SD",recorded:true,error:{message:"I could not read the last synced music for this storage.",detail:"The saved history is unavailable.",recovery:false},rows:[],page:0,pages:1}) }
        DeviceChanges { width: parent.width; height: DeviceLayout.galleryHeight; pages: 2; rows: gallery.changes }
        DeviceChanges { width: parent.width; height: DeviceLayout.galleryHeight; narrow: true; rows: gallery.changes }
        DeviceChanges { width: parent.width; height: DeviceLayout.galleryHeight }
        ChangesReview { width: parent.width; height: DeviceLayout.galleryHeight; status: ({phase:"preparing",busy:true,label:"Reviewing changes…",review_stage:"registry",review_stage_label:"Reading the player's list of synced files",total:90,completed:14,review_progress_text:"14 of 90",selected_bytes:"11 GiB",current:"Music/Album/Track.dff"}) }
        ChangeTotals { width: parent.width; copies: 120; updates: 0; removals: 6; shown: "copy" }
        SyncEnding { width: parent.width; ending: ({copied:"3.1 GiB copied",next:"You can disconnect the storage now. If the player does not show the new music, update its music library."}) }
        ChangesReady { width: parent.width; height: DeviceLayout.galleryHeight * 2; document: gallery.document; status: gallery.reviewed; device: gallery.device; rows: gallery.changes } // derived: room for the list under its summary
        ChangesProgress { width: parent.width; height: DeviceLayout.galleryHeight * 2; document: gallery.document; rows: gallery.changes; busy: true; status: ({busy:true,phase:"transferring",label:"Syncing music…",total:10,completed:4,progress:0.4,progress_text:"4 of 10 files · 1.2 GiB",current:"First song"}) } // derived: room for the list under its head
        ChangesProgress { width: parent.width; height: DeviceLayout.galleryHeight * 2; document: gallery.document; status: ({phase:"error",label:"Sync needs attention",error:{message:"The player is not responding. Reconnect it and try again.",detail:"transport: mtp\nproblem: timeout",recovery:true},total:131,completed:62,progress:0.47,progress_text:"62 of 131 files · 1.6 GiB"}) } // derived: room for the notice and its details
        ChangesProgress { width: parent.width; height: DeviceLayout.galleryHeight * 2; document: gallery.document; rows: gallery.changes; status: ({phase:"done",label:"Sync complete",summary:"2 copied · 0 updated · 1 removed · 20 unchanged",ending:({copied:"40 MiB copied",skipped:"1 file was not copied. The next review tries it again.",next:"Eject the storage before you disconnect it. If the player does not show the new music, update its music library.",can_eject:true}),skipped:[{title:"First song · An artist",reason:"The copy did not match the original.",path:"Music/a.flac"}],skipped_count:1,covers:4,total:3,completed:3,progress:1,progress_text:"3 of 3 files · 40 MiB"}) } // derived: room for the list under its head
        ChangesBefore { width: parent.width; height: DeviceLayout.galleryHeight; document: gallery.document; device: gallery.device }
        DeviceChangesPane { width: parent.width; height: DeviceLayout.galleryHeight * 2; document: gallery.document; status: gallery.reviewed; device: gallery.device; rows: gallery.changes } // derived: room for the ready list under its summary
        DeviceNotice { width: parent.width; error: ({message:"The player is not responding. Reconnect it and try again.",detail:"A transport stopped responding.",recovery:false}) }
        DeviceNotice { width: parent.width; error: ({message:"An interrupted sync needs recovery before reviewing new changes.",detail:"",recovery:true}) }
        DevicePairing { width: parent.width; height: DeviceLayout.galleryHeight * 2; document: gallery.document; choice: "storage" } // derived: the wizard's two steps
        DevicePairing { width: parent.width; height: DeviceLayout.galleryHeight * 2; choice: "mounted" // derived: the wizard's two steps
            document: Object.assign({}, gallery.document, {removable_notice: "Chilpa's sandbox hides memory cards and USB drives. Choose a folder on one.", destinations: gallery.document.destinations.concat([{id:"mounted",name:"Mounted storage",storage:"A folder you choose, on this computer or on a drive",detail:"",writable:true,kind:"folder",profile:""}])}) }
    }
}
