import "qrc:/qt/qml/app/chilpa/pages/qml/Components"
import "qrc:/qt/qml/app/chilpa/pages/qml/Patterns"
import QtQuick
import app.chilpa
import app.chilpa.pages
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/discovery/qml/Components"
import "qrc:/qt/qml/app/chilpa/discovery/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/sources/qml/Patterns"

TitledFlow {
    id: section
    title: "Discovery"
    AlbumGenreLine { width:Metrics.settingsMaxWidth; document:({items:[{name:"Progressive Metal",key:'{"kind":"genre","name":"Progressive Metal"}'}]}) }
    PillButton { text:"Album genres"; onClicked:{ browser.active = true; browser.item.open() } }
    PillButton { text:"Genre images"; onClicked:artwork.open() }
    GenreArtworkEditor { id:artwork; key:'{"kind":"genre","name":"Jazz"}' }
    // A credit cut short opens the whole list on a hover or a click; the button opens the same list.
    Text {
        width:Metrics.menuWidth; text:"Orchestra, Choir, First soloist, Second soloist"; elide:Text.ElideRight
        color:Theme.color.textSecondary; font.pointSize:Type.body
        CutNamesTip { names:["Orchestra","Choir","First soloist","Second soloist"] }
    }
    PillButton { id:namesButton; text:"Name list"; onClicked:sampleNames.open() }
    NameListTip { id:sampleNames; title:"Performers"; names:["Orchestra","Choir","First soloist"]; anchor:namesButton }
    Loader { id:browser; active:false; sourceComponent:AlbumGenreBrowser { albumId:1; onFinished:browser.active = false } }
    LibraryDestinations {}
    SidebarEntryChoices { width:Metrics.settingsMaxWidth; value:"home,-library,artists" }
    QtObject { id:sampleNavigation; property var expandedSources:({}); property var sourceView:({}) }
    SourceNavigationTree { width:Metrics.sidebarWidth; pluginId:"fixture"; controller:sampleNavigation; entries:[{id:"collection",title:"Collection",children:[{id:"all",title:"All"}]}] }
    CollectionControls { width:Metrics.settingsMaxWidth; source:""; about:({filters:{},filter_controls:[{key:"search",type:"search",label:"Search collection"},{key:"hidden",type:"toggle",label:"Hide purchases"}]}) }
    SourceEntityHeader { width:Metrics.settingsMaxWidth; currentPage:true; info:({kind:"award",title:"Award",image_fallback:"award"}) }
    CollectionViewMode { id:sampleMode; plugin:"fixture"; base:"collection"; kinds:["album"] }
    CollectionColumnState { id:sampleColumns; plugin:"fixture"; base:"collection" }
    NativeCollectionModel { id:collectionWindow; active:false }
    CollectionActions { id:sampleActions; window:collectionWindow; about:({}); activePage:false }
    Item {
        id:samplePage
        readonly property var about:({}); readonly property var state:({}); readonly property bool activePage:false
        readonly property bool loading:false; readonly property string shownMode:"list"
        function decode(text) { return ({}) } function seekViewport() {}
    }
    // Kept in memory only (no plugin, no base), with one filter so the bar shows its trail and status.
    CollectionFiltering {
        id:sampleFiltering; source:""; plugin:""; base:""; collection:collectionWindow; viewMode:sampleMode
        Component.onCompleted:columns.apply("artist",["Artist"],null)
    }
    CollectionFilterBar { width:Metrics.settingsMaxWidth; filtering:sampleFiltering; viewport:section }
    // A grid's heading, with the filter trail it carries over the cards.
    CollectionHeading {
        width:Metrics.settingsMaxWidth
        about:({title:"Collection",kinds:["album"]})
        shownMode:"grid"
        viewMode:sampleMode
        actions:sampleActions
        filtering:sampleFiltering
        viewport:section
    }
    CollectionColumnHeader {
        width:Metrics.settingsMaxWidth
        cells:[{field:"title",label:"Item",x:0,width:Metrics.discoveryEntryWidth},{field:"year",label:"Year",x:Metrics.discoveryEntryWidth,width:Metrics.colYear,center:true}]
    }
    CollectionDrag { list:section; actions:sampleActions }
    CollectionList { width:Metrics.settingsMaxWidth; height:Metrics.queueMin; page:samplePage; collection:collectionWindow; actions:sampleActions; viewMode:sampleMode; filtering:sampleFiltering }
    CollectionFooter { width:Metrics.settingsMaxWidth; page:samplePage; collection:collectionWindow; filtering:sampleFiltering }
    CollectionGrid { width:Metrics.settingsMaxWidth; height:Metrics.queueMin; page:samplePage; collection:collectionWindow; actions:sampleActions }
    AlbumGridRow {
        first:0; span:3; revision:0; group:""
        owner:({visible:true,width:Metrics.settingsMaxWidth,cardWidth:CardLayout.cardWidth,
            rowHeight:CardLayout.cardWidth+Metrics.cardTextGap+Metrics.cardTextHeight,
            visibleTop:0,viewport:null,shelf:false,list:false,technical:false,
            layoutWidth:Metrics.settingsMaxWidth,columns:3,scrollView:{height:Metrics.queueMin},
            model:{expanded:-1},viewportWidth:Metrics.settingsMaxWidth,viewportX:0})
        cardDelegate: Component {
            CollectionTile {
                required property int index
                width:CardLayout.cardWidth
                x:index*(width+Metrics.gridGap)
                plugin:"fixture"
                entry:({kind:["artist","label","award"][index],ref:"fixture:"+index,
                    title:["Artist","Label","Award"][index],image_fallback:["user-star","disc","award"][index]})
            }
        }
    }
    Column {
        width: Metrics.settingsMaxWidth
        CollectionFeedRow { width: parent.width; rowIndex: 0; plugin: "fixture"; entry: ({kind:"album",title:"Record",artist:"Artist",ref:"album:1",quality_tier:3,favorite:true}) }
        CollectionFeedRow { width: parent.width; rowIndex: 1; plugin: "fixture"; entry: ({kind:"artist",title:"Artist",ref:"artist:1",image_fallback:"user-star"}) }
        CollectionFeedRow { width: parent.width; rowIndex: 0; plugin: "fixture"; entry: ({kind:"track",title:"Track",artist:"Artist",album:"Record",ref:"track:1",duration_ms:225000}) }
        CollectionFeedRow { width: parent.width; rowIndex: 1; plugin: "fixture"; entry: ({kind:"playlist",title:"Playlist",artist:"Curator",tracks:12,ref:"playlist:1"}) }
        CollectionFeedRow { width: parent.width; rowIndex: 0; plugin: "fixture"; entry: ({kind:"label",title:"Label",ref:"label:1",image_fallback:"disc"}) }
        CollectionFeedRow { width: parent.width; rowIndex: 1; plugin: "fixture"; entry: ({kind:"album",title:"Unavailable record",artist:"Artist",ref:"album:2",available:false}) }
        CollectionReleaseRow { width: parent.width; rowIndex: 0; plugin: "fixture"; entry: ({kind:"album",title:"Record",artist:"Artist",label:"Label",year:1999,ref:"album:1",quality_tier:2,quality_label:"FLAC 16/44.1"}) }
        CollectionPlaylistRow { width: parent.width; rowIndex: 1; plugin: "fixture"; entry: ({kind:"playlist",title:"Playlist",artist:"Curator",tracks:12,ref:"playlist:1"}) }
        TrackColumns { id: collectionColumns; width: parent.width; showPlays: false; showRating: false; showSource: false }
        CollectionTrackRow { rowIndex: 0; plugin: "fixture"; cols: collectionColumns; entry: ({kind:"track",title:"Track",artist:"Artist",album:"Record",ref:"track:1",duration_ms:225000,quality_tier:3,quality_label:"FLAC 24/96",explicit:true}) }
        CollectionTrackRow { rowIndex: 1; playing: true; plugin: "fixture"; cols: collectionColumns; entry: ({kind:"track",title:"Track",artist:"Artist",album:"Record",ref:"track:2",duration_ms:225000,quality_tier:3,quality_label:"FLAC 24/96"}) }
        CollectionTrackRow { rowIndex: 0; selected: true; plugin: "fixture"; cols: collectionColumns; entry: ({kind:"track",title:"Track",artist:"Artist",album:"Record",ref:"track:3",duration_ms:225000,quality_tier:3,quality_label:"FLAC 24/96"}) }
    }
    Column {
        width: Metrics.confirmWidth
        PillButton { text: "Resize preceding section"; onClicked: sectionPreview.expanded = !sectionPreview.expanded }
        Flickable {
            id: sectionPreview
            property bool expanded: false
            width: parent.width; height: Metrics.artistPortrait; contentHeight: sectionColumn.height; clip: true
            Column {
                id: sectionColumn
                width: parent.width; spacing: Metrics.blockGap
                Repeater {
                    id: previewSections
                    model: 5
                    Item {
                        required property int index
                        readonly property var section: ({id:String(index)})
                        width: sectionColumn.width; height: Metrics.artistPortrait * (index === 0 && sectionPreview.expanded ? 2 : 1) // derived: double the first section to demonstrate anchoring
                        Text { text: "Section " + (parent.index + 1); color: Theme.color.textPrimary }
                    }
                }
            }
            ArtistSectionPosition { viewport: sectionPreview; column: sectionColumn; blocks: previewSections }
        }
    }
    ArtistContext { width: Metrics.settingsMaxWidth; info: ({title:"Artist",genres:["Jazz","Soul Jazz"],compositions:8}) }
    DiscoveryEntry { width: Metrics.discoveryEntryWidth; entry: ({kind:"genre",name:"Personal shelf"}); detail:"A genre without an image" }
    DiscoveryEntry { width: Metrics.sceneCardWidth; activeImages:false; entry: ({kind:"composer",name:"Composer"}); about:"1685–1750 · Baroque"; detail:"3 albums" }
    WorkFilters {
        periods: ["baroque"]
        offered: ({sources:[{key:"local:default",label:"Local"},{key:"server:x",label:"Attic"}],
            periods:[{value:"baroque",label:"Baroque",count:3},{value:"romantic",label:"Romantic",count:2}],
            forms:[{value:"suite",label:"Suite",count:1},{value:"sonata",label:"Sonata",count:4}]})
        onChosen: (chosenPeriods, chosenForms) => { periods = chosenPeriods; forms = chosenForms }
        onSourcesChosen: chosen => excluded = chosen
    }
    DiscoveryEntry { width: Metrics.discoveryEntryWidth; activeImages:false; entry: ({kind:"label",name:"Blue Note"}); detail:"5 albums" }
    LabelLogo { width: Metrics.discoveryLogoWidth; name: "Blue Note"; activeImages: false }
    DiscoveryMosaic { width: Metrics.discoveryEntryWidth; height: Metrics.discoveryGenreHeight; tint: 3 }
    DiscoveryActions { width:Metrics.settingsMaxWidth; selected:({kind:"genre",name:"Jazz"}); choices:["Overview","Albums","Artists","Tracks","Subgenres"]; overview:true }
    DiscoveryTools { width:Metrics.settingsMaxWidth; title:"Genres" }
    DiscoveryTools { width:Metrics.settingsMaxWidth; title:"Compositions"; mode:"compositions" }
    DiscoveryBreadcrumb { title:"Genres"; trail:["Rock","Metal"] }
    GenreSources { sources:[{key:"local:default",label:"Local library"},{key:"plugin:fixture",label:"Source"}] }
    CollectionHead { width:Metrics.settingsMaxWidth; title:"Artists" }
    ArtistPortrait { width:Metrics.artistPortrait; height:width; name:"Artist"; activeImages:false }
    DiscoveryIndex {
        width: Metrics.discoveryEntryWidth * 2; height: Metrics.discoveryGenreHeight * 2 // derived: two preview cards across and two rows tall
        entries: [{kind:"genre",name:"Jazz",albums:4},{kind:"genre",name:"Rock",albums:3}]
    }
    DiscoveryWorkTable {
        width: Metrics.settingsMaxWidth; height: Metrics.queueMin
        columns: ({date:true})
        entries: [{kind:"work",name:"Suite",composers:["Composer"],recordings:3,tracks:12,duration:2500000,sources:[{label:"Local",icon:"",local:true}],
                   form:{value:"suite",label:"Suite",source:"title"},period:{value:"baroque",label:"Baroque",source:"composers"},date:{value:"1720",label:"1720",source:"catalogue"}},
                  {kind:"work",name:"Overture",composers:["Composer","Second composer"],recordings:2,tracks:2,duration:450000,sources:[{label:"Local",icon:"",local:true},{label:"Source",icon:"",local:false}]}]
    }
    ComposerHeader { width:Metrics.settingsMaxWidth; name:"Composer"; about:({years:"1685–1750",period:"Baroque"}); works:12; activeImages:false }
    EntityPictureMenu { width:Metrics.discoveryEntryWidth; height:Metrics.rowRich }
    LabelHeader { width:Metrics.settingsMaxWidth; name:"Blue Note"; activeImages:false }
    DiscoveryRouteState { mode: "compositions" }
    DiscoveryFreshness { mode: "labels" }
    WorkContextMenu {}
    WorkRowSkeleton { width: Metrics.discoveryEntryWidth * 2; height: Metrics.rowRich; nameWidth: Metrics.discoveryEntryWidth; creditWidth: Metrics.discoveryEntryWidth } // derived: a name and a credit side by side
    GenreArtistShelf { width:Metrics.settingsMaxWidth; height:Metrics.queueMin; key:'{"kind":"genre","name":"Jazz"}'; cards: Component { ArtistCardGrid { anchors.fill:parent; artists:parent.artists } } }
    DiscoveryTracks { width: Metrics.discoveryEntryWidth * 2; height: Metrics.queueMin } // derived: the same two-card preview width
    DiscoveryAlbums { width:Metrics.settingsMaxWidth; height:Metrics.queueMin }
    DiscoveryArtists { width:Metrics.settingsMaxWidth; height:Metrics.queueMin; cards: Component { ArtistCardGrid { artists:parent.artists } } }
    // A tab that reads its own screen, with nothing to show.
    RepertoireTabs { id:repertoire; page:section; sample:({sections:[]}) }
    Loader { width:Metrics.settingsMaxWidth; height:Metrics.discoveryHeroHeight; sourceComponent:repertoire.periods }
    DiscoveryStatus { width:Metrics.settingsMaxWidth; height:Metrics.queueMin; loading:true }
    DiscoveryStatus { width:Metrics.settingsMaxWidth; height:Metrics.queueMin; failure:"A library read failed" }
    DiscoveryStatus { width:Metrics.settingsMaxWidth; height:Metrics.queueMin; empty:true; emptyText:"No albums in this selection" }
    // One read for both plugin sections; the overview places each where it was ordered.
    Column {
        width: Metrics.settingsMaxWidth; spacing: Metrics.gap24
        GenrePluginShelves {
            id: samplePlugins
            rows: [{id:"fixture", name:"Example source", newReleases:[{id:-1,name:"New album",credit:"Artist",image:""}],
                artists:[{key:"fixture native:artist:1",name:"New artist",image:""}]}]
        }
        Loader { width: parent.width; sourceComponent: samplePlugins.releases }
        Loader { width: parent.width; sourceComponent: samplePlugins.artists }
    }
    // A genre's sections in Customize: a toggle and the order, no count. The Gallery keeps its own choice.
    PillButton {
        text: "Genre sections"
        onClicked: sampleSections.customize()
        GenreSectionChoices { id: sampleSections; preference: "ui.gallery.genre.sections"; dialog: Component { SectionsCustomizer { sizeChoice: false } } }
    }
    GenreOverview { width:Metrics.settingsMaxWidth; height:Metrics.queueMin; name:"Jazz"; about:({summary:{albums:4,images:[]},items:[],total:0}) }
    ViewModeSwitch { viewMode: "sidebar" }
    EntitySidebarRow { width: Metrics.scenePanelRailWidth; heading: "B"; name: "Blue Note"; detail: "4 albums"; kind: "label"; selected: true; activeImages: false }
    EntitySidebarBrowser { width: Metrics.settingsMaxWidth; height: Metrics.queueMin; entityKind: "label"; total: 1; letters: [[0, "B"]]; entryAt: () => ({ name: "Blue Note", detail: "4 albums" }) }
    DiscoverySidebar { width: Metrics.settingsMaxWidth; height: Metrics.queueMin }
    EntityDetail { width: Metrics.settingsMaxWidth; height: Metrics.queueMin; name: "Blue Note" }
    ArtistSidebarView { width: Metrics.settingsMaxWidth; height: Metrics.queueMin }
}
