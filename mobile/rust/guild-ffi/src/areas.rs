//! The pure doors of their own (pure_route.rs), one per area, tried in
//! turn before pure.rs's own methods.

/// One of the areas' methods, answered; None for every other method.
pub(crate) fn route(request: &str) -> Option<String> {
    let doors: [fn(&str) -> Option<String>; 32] = [
        crate::poll_words::route,
        crate::attach_menu::route,
        crate::search_words::route,
        crate::debug_log_words::route,
        crate::thread_words::route,
        crate::automod_mentions::route,
        crate::story_compose::route,
        crate::present::route,
        crate::copied::route,
        crate::map_share_editor::route,
        crate::map_stage::route,
        crate::app_words::route,
        crate::entry::route,
        crate::notify_buttons::route,
        crate::notify_menu::route,
        crate::dm_words::route,
        crate::channel_icon::route,
        crate::chat_words::route,
        crate::screen_words::route,
        crate::admin_words::route,
        crate::app_lock::route,
        crate::scheduled::route,
        crate::server_folders::route,
        crate::data_settings::route,
        crate::share_contact::route,
        crate::spoken::route,
        crate::chat_style::route,
        crate::pictures::route,
        crate::language::route,
        crate::chat_pages::route,
        crate::app_pages::route,
        crate::server_words::route,
    ];
    doors.iter().find_map(|d| d(request))
}
