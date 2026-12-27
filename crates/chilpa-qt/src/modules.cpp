// I register the shell modules and set the bundled icon before creating windows.

#include <QtCore/QtPlugin>

extern const QStaticPlugin qt_static_plugin_app_chilpa_kit_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_ambient_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_mini_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_dsp_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_immersive_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_waveform_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_drag_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_player_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_themes_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_graphics_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_link_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_repertoire_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_details_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_backdrops_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_cover_maker_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_query_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_playlists_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_wizard_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_artwork_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_about_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_stats_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_tags_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_blacklist_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_queues_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_smart_lists_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_slop_lists_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_sources_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_pages_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_discovery_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_controls_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_folders_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_devices_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_offline_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_server_playback_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_servers_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_gallery_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_lyrics_plugin();
extern const QStaticPlugin qt_static_plugin_app_chilpa_metadata_plugin();

extern "C" void chilpa_kit_register_qml_types();
extern "C" void chilpa_pages_register_qml_types();
extern "C" void chilpa_storage_events_register_qml_type();
extern "C" void chilpa_waveform_bars_register_qml_type();
extern "C" void chilpa_install_application_icon();
extern "C" void chilpa_install_window_frame();

extern "C" void chilpa_install_shell()
{
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_kit_plugin());
    chilpa_kit_register_qml_types();
    chilpa_storage_events_register_qml_type();
    chilpa_waveform_bars_register_qml_type();
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_ambient_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_mini_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_dsp_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_immersive_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_waveform_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_drag_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_player_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_themes_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_graphics_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_link_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_repertoire_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_details_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_backdrops_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_cover_maker_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_query_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_playlists_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_wizard_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_artwork_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_about_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_stats_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_tags_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_blacklist_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_queues_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_smart_lists_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_slop_lists_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_sources_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_pages_plugin());
    chilpa_pages_register_qml_types();
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_discovery_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_controls_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_folders_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_devices_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_offline_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_server_playback_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_servers_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_gallery_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_lyrics_plugin());
    qRegisterStaticPluginFunction(qt_static_plugin_app_chilpa_metadata_plugin());
    chilpa_install_application_icon();
    chilpa_install_window_frame();
}
