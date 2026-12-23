import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.ambient
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Components"
import "../../qml/Patterns"
import "../../qml/Theme"

// The dynamic background: which look mounts for which mode, when a track
// is needed, the veil by theme, the drift and the pulse it holds.
TestCase {
    id: test
    name: "Ambient"
    when: windowShown
    visible: true
    width: 640
    height: 400

    Component { id: maker; AppBackground { anchors.fill: parent; plane: Qt.rect(100, 40, 400, 360) } }
    property var made: null
    function init() { Player.playing = true; Player.paused = false; Pulse.automatic = false }

    function mount(mode, path) {
        Ambient.mode = mode
        Ambient.on = false
        Player.path = path
        made = maker.createObject(test)
        waitForRendering(made)
    }
    function cleanup() {
        if (made)
            made.destroy()
        made = null
        Pulse.held = 0
        Pulse.ms = 0
        Pulse.automatic = true
        ThemeModel.dark = true
        Player.art = ""
        Ambient.followed = []
        Ambient.demands = ({})
        Ambient.refreshes = 0
        Ambient.reloads = 0
    }
    function field(type) {
        for (let i = 0; i < made.children.length; ++i)
            if (made.children[i].toString().indexOf(type) === 0)
                return made.children[i]
        return null
    }
    function fields(type) {
        const found = []
        for (let i = 0; i < made.children.length; ++i)
            if (made.children[i].toString().indexOf(type) === 0)
                found.push(made.children[i])
        return found
    }

    function test_the_plane_sits_on_the_panels_tone_and_reads_darker_than_them() {
        mount(1, "/a.flac")
        const base = findChild(made, "planeBase"), plane = findChild(made, "plane")
        verify(base.visible && plane.visible)
        compare(base.color, Theme.color.ambientSidebar, "the panels' tone at their alpha, as QBZ's frame")
        compare(Qt.rect(base.x, base.y, base.width, base.height), Qt.rect(plane.x, plane.y, plane.width, plane.height))
        let under = -1, over = -1
        for (let i = 0; i < made.children.length; ++i) {
            if (made.children[i] === base) under = i
            if (made.children[i] === plane) over = i
        }
        verify(under >= 0 && under < over, "the content's tint lies over the panels' tone, not beside it")
    }

    function test_off_mounts_nothing_and_says_so() {
        mount(0, "/a.flac")
        compare(made.on, false)
        compare(Ambient.on, false)
        verify(!field("AmbientField").visible)
        verify(!field("WallpaperField").visible)
        const canvas = findChild(made, "ambientCanvas")
        compare(canvas.item, null, "no image as large as the window is kept for it")
        Ambient.mode = 1
        verify(canvas.item !== null, "without shaders the canvas draws the field")
        compare(Qt.size(canvas.item.width, canvas.item.height), Qt.size(made.width, made.height))
        Ambient.mode = 0
        compare(canvas.item, null)
    }

    function test_the_field_waits_for_a_track() {
        mount(1, "")
        compare(made.on, false, "no track, no field")
        Player.path = "/a.flac"
        compare(made.on, true)
        compare(Ambient.on, true, "the theme is told")
        verify(field("AmbientField").visible)
        verify(field("AmbientField").running)
        compare(Ambient.followed.length, 1, "I request colors when the field gains a track")
    }

    function test_off_and_blurred_backgrounds_do_not_extract_cover_colors() {
        mount(0, "/a.flac")
        Player.art = "file:///first.png"
        compare(Ambient.followed.length, 0)
        Ambient.mode = 2
        Player.art = "file:///second.png"
        compare(Ambient.followed.length, 0)
        Ambient.mode = 1
        compare(Ambient.followed.length, 1)
        compare(Ambient.demands.main, "file:///second.png")
        made.visible = false
        compare(Ambient.demands.main, undefined)
    }

    Component { id: layerMaker; AtmosphereLayers { width: 640; height: 400; shown: false; fallbackSource: "qrc:/qt/qml/app/chilpa/kit/assets/logo.png" } }
    function test_hidden_atmosphere_releases_its_fallback_image() {
        const layers = createTemporaryObject(layerMaker, test)
        const fallback = layers.children.find(item => item.sourceSize !== undefined)
        verify(fallback !== undefined)
        compare(fallback.source.toString(), "")
        layers.shown = true
        verify(fallback.source.toString() !== "")
        verify(fallback.sourceSize.width <= layers.width + Field.staticGrow)
        layers.shown = false
        compare(fallback.source.toString(), "", "I release the decoded fallback when hidden")
    }

    Component { id: miniColors; CoverColors { consumer: "mini"; active: true; art: "file:///mini.png" } }
    function test_the_mini_keeps_its_colors_with_the_main_background_off() {
        mount(0, "/a.flac")
        const mini = createTemporaryObject(miniColors, test)
        compare(Ambient.demands.main, undefined)
        compare(Ambient.demands.mini, "file:///mini.png")
        mini.active = false
        compare(Ambient.demands.mini, undefined)
    }

    function test_the_wallpaper_modes_do_not_wait() {
        mount(3, "")
        compare(made.on, true)
        verify(field("WallpaperField").visible)
        verify(Ambient.refreshes >= 1, "the wallpaper was resolved on mount")
        Ambient.mode = 4
        verify(!field("WallpaperField").visible)
        const atmospheres = fields("AtmosphereField")
        compare(atmospheres.length, 2)
        verify(atmospheres[1].visible, "the second atmosphere is the wallpaper's")
        verify(!atmospheres[0].visible)
    }

    function test_the_veil_is_dark_at_the_dim_or_light_a_notch_stronger() {
        mount(1, "/a.flac")
        compare(made.veilStrength, Metrics.ambientDim)
        compare(made.innerDim, Metrics.ambientDim)
        ThemeModel.dark = false
        compare(made.veilStrength, Metrics.ambientVeilLight)
        compare(made.innerDim, 0, "a light theme does not darken inside the field")
    }

    function test_the_field_holds_the_pulse_while_it_moves_and_lets_go() {
        mount(1, "/a.flac")
        compare(Pulse.held, 1)
        made.visible = false
        compare(Pulse.held, 0)
        made.visible = true
        compare(Pulse.held, 1)
        Player.path = ""
        compare(Pulse.held, 0, "no track, no field, no pulse")
    }

    // QBZ's schedule (shell/AmbientField.qml, tickMs 33): one period of the
    // pulse per edge, paused or not (its AppBackground runs mode 1 whenever
    // it paints); only a field nobody can see keeps its pose.
    function test_the_field_moves_a_period_per_edge_and_rests_only_hidden() {
        mount(1, "/a.flac")
        const ambient = field("AmbientField")
        const before = ambient.t
        Pulse.ms += 99
        fuzzyCompare(ambient.t - before, Pulse.period / 1000, 0.00001)
        Player.paused = true
        compare(Pulse.held, 1, "a paused track still moves the field")
        const paused = ambient.t
        Pulse.ms += 33
        fuzzyCompare(ambient.t - paused, Pulse.period / 1000, 0.00001)
        Player.paused = false
        made.visible = false
        compare(Pulse.held, 0)
        const hidden = ambient.t
        Pulse.ms += 99
        compare(ambient.t, hidden)
    }

    function test_the_atmosphere_drifts_on_the_pulse_and_rests_at_zero() {
        mount(2, "/a.flac")
        const atmosphere = fields("AtmosphereField")[0]
        Player.playing = true
        Player.paused = false
        compare(Pulse.held, 1)
        Pulse.ms += 33
        Pulse.ms += 33
        compare(atmosphere.tick, 2 * Field.atmosphereTick)
        Player.paused = true
        compare(atmosphere.tick, 0, "the still pose is always the same one")
        compare(Pulse.held, 0)
        Player.paused = false
    }

    function test_a_kept_preference_is_read_again() {
        mount(1, "/a.flac")
        Prefs.changed()
        compare(Ambient.reloads, 1)
    }

    function test_the_blur_follows_the_slider_before_it_is_kept() {
        mount(3, "")
        compare(made.blur, 0.75)
        Prefs.preview("appearance.wallpaperBlur", "20")
        compare(made.blur, 0.2)
        Prefs.preview("", "")
        compare(made.blur, 0.75)
    }

    Component { id: wallpaperMaker; WallpaperField { width: 300; height: 200; isWayland: true } }

    function test_the_compositor_rectangle_is_the_one_our_size() {
        const field = wallpaperMaker.createObject(test)
        const rects = [{ x: 0, y: 0, w: 500, h: 500 }, { x: 640, y: 120, w: 310, h: 190 }]
        compare(field.pickRect(rects, 300, 200).x, 640)
        compare(field.pickRect(rects, 1000, 900), null, "nothing within tolerance is nothing")
        compare(field.pickRect([{ x: 1 }], 300, 200), null, "a rectangle without a size is skipped")
        field.destroy()
    }

    Component { id: atmosphereMaker; AtmosphereField { width: 320; height: 200; animated: false } }

    function test_atmosphere_crossfades_on_source_change_and_releases_previous_bitmap() {
        Motion.reduced = false
        const atm = createTemporaryObject(atmosphereMaker, test, { source: "qrc:/qt/qml/app/chilpa/kit/assets/logo.png" })
        waitForRendering(atm)
        compare(atm.blend, 1)
        compare(atm.prevSource.toString(), "")

        atm.source = "qrc:/qt/qml/app/chilpa/kit/assets/logo.png?next=1"
        compare(atm.prevSource.toString(), "qrc:/qt/qml/app/chilpa/kit/assets/logo.png")
        verify(atm.blend < 1, "a cover change starts a smooth crossfade")
        tryCompare(atm, "blend", 1, 2500)
        compare(atm.prevSource.toString(), "", "the outgoing texture is released once settled")
    }

    function test_atmosphere_cancels_crossfade_when_hidden_or_reduced_motion() {
        Motion.reduced = false
        const atm = createTemporaryObject(atmosphereMaker, test, { source: "qrc:/qt/qml/app/chilpa/kit/assets/logo.png" })
        waitForRendering(atm)
        atm.source = "qrc:/qt/qml/app/chilpa/kit/assets/logo.png?next=2"
        verify(atm.blending)
        atm.visible = false
        compare(atm.blend, 1)
        compare(atm.prevSource.toString(), "")
        compare(atm.shownSource.toString(), "", "hiding stops the crossfade and releases both textures")

        Motion.reduced = true
        atm.visible = true
        atm.source = "qrc:/qt/qml/app/chilpa/kit/assets/logo.png?next=3"
        compare(atm.blend, 1, "reduced motion swaps immediately")
        compare(atm.prevSource.toString(), "")
        Motion.reduced = false
    }
}
