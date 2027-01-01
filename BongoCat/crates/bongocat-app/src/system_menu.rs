//! The system tray menu: its items, their labels and what each one does.
//!
//! The labels are read from the settings snapshot rather than translated here, so
//! the menu and the settings window cannot disagree about the product's language.

use super::*;

pub(crate) fn system_menu_presentation(snapshot: &SettingsSnapshot) -> SystemMenuPresentation {
    // `catalog_locale` is the protocol's own answer to "which catalog does this
    // resolved language read from". Restating that mapping here is what left the
    // tray menu in English for every language other than Chinese.
    let locale = snapshot.resolved_language.catalog_locale();
    let text = |key| bongocat_i18n::text(locale, key).to_owned();
    SystemMenuPresentation {
        title: text("system_menu.title"),
        tooltip: text("system_menu.title"),
        open_settings: text("system_menu.open_settings"),
        model_window: text("navigation.model_window.title"),
        #[cfg(target_os = "windows")]
        walk_right: text("system_menu.walk_right"),
        #[cfg(target_os = "windows")]
        walk_right_available: snapshot.overlay_visible && !snapshot.overlay.window_mode,
        #[cfg(target_os = "windows")]
        auto_walk_enabled: snapshot.overlay.auto_walk,
        #[cfg(target_os = "windows")]
        auto_sit_enabled: snapshot.model_settings.mutsumi_auto_sit,
        #[cfg(target_os = "windows")]
        radial: bongocat_platform::RadialLabels {
            outfit: text("system_menu.radial.outfit"),
            auto_sit: text("system_menu.radial.auto_sit"),
            guitar: text("system_menu.radial.guitar"),
            desk: text("system_menu.radial.desk"),
            juice: text("system_menu.radial.juice"),
            chat: text("system_menu.radial.chat"),
            right: text("system_menu.radial.right"),
            roam: text("system_menu.radial.roam"),
            pin: text("system_menu.radial.pin"),
            hide: text("system_menu.radial.hide"),
            settings: text("system_menu.radial.settings"),
            quit: text("system_menu.radial.quit"),
        },
        hide_overlay: text("settings.overlay.hide_model_window.label"),
        click_through: text("settings.overlay.click_through.label"),
        always_on_top: text("settings.overlay.always_on_top.label"),
        hide_on_pointer_hover: text("settings.overlay.hide_on_mouse_hover.label"),
        check_for_updates: text("update.about.label"),
        quit: text("system_menu.quit"),
        overlay_visible: snapshot.overlay_visible,
        click_through_enabled: snapshot.overlay.click_through,
        always_on_top_enabled: snapshot.overlay.always_on_top,
        hide_on_pointer_hover_enabled: snapshot.overlay.hide_on_pointer_hover,
        // A Production build stays gated on its channel and release signing key
        // (`bongocat_app::update_check_available`): without them a check can only fail.
        // A Development build can never update either, but the update window is where
        // that is *explained* (`Unavailable · DevelopmentBuild`), so its entry stays
        // clickable and clicking it shows the development-build explanation.
        update_check_available: bongocat_app::update_check_available()
            || matches!(
                bongocat_app::BUILD_ENVIRONMENT,
                bongocat_config::BuildEnvironment::Development
            ),
    }
}

pub(crate) async fn refresh_system_menu_presentation(
    client: &SettingsClient,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let snapshot = client
        .read_snapshot()
        .await
        .map_err(|error| error.to_string())?;
    let presentation = system_menu_presentation(&snapshot);
    cx.update(|cx| {
        if !cx.has_global::<ProductCoordinator>() {
            return Err("system menu owner is unavailable".to_owned());
        }
        cx.global_mut::<ProductCoordinator>()
            .system_menu
            .as_mut()
            .ok_or_else(|| "system menu owner is unavailable".to_owned())?
            .set_presentation(presentation)
            .map_err(|error| error.to_string())
    })
}

pub(crate) async fn apply_system_menu_overlay_action(
    client: SettingsClient,
    action: SystemMenuAction,
) -> Result<bool, String> {
    let snapshot = client
        .read_snapshot()
        .await
        .map_err(|error| error.to_string())?;
    let revision = snapshot
        .config_revision
        .ok_or_else(|| "system menu cannot update configuration during recovery".to_owned())?;
    match action {
        #[cfg(target_os = "windows")]
        SystemMenuAction::ToggleAutoSit => {
            let mut settings = snapshot.model_settings;
            settings.mutsumi_auto_sit = !settings.mutsumi_auto_sit;
            client.set_model_settings(revision, settings).await
        }
        #[cfg(target_os = "windows")]
        SystemMenuAction::ToggleOutfit => {
            let mut settings = snapshot.model_settings;
            settings.mutsumi_stage_outfit = !settings.mutsumi_stage_outfit;
            client.set_model_settings(revision, settings).await
        }
        #[cfg(target_os = "windows")]
        SystemMenuAction::ToggleAutoWalk => {
            client
                .set_overlay_settings(
                    revision,
                    SettingsOverlay {
                        auto_walk: !snapshot.overlay.auto_walk,
                        ..snapshot.overlay
                    },
                )
                .await
        }
        SystemMenuAction::ToggleOverlayVisibility => {
            client
                .set_overlay_visible(revision, !snapshot.overlay_visible)
                .await
        }
        SystemMenuAction::ToggleClickThrough => {
            client
                .set_overlay_settings(
                    revision,
                    SettingsOverlay {
                        click_through: !snapshot.overlay.click_through,
                        ..snapshot.overlay
                    },
                )
                .await
        }
        SystemMenuAction::ToggleAlwaysOnTop => {
            client
                .set_overlay_settings(
                    revision,
                    SettingsOverlay {
                        always_on_top: !snapshot.overlay.always_on_top,
                        ..snapshot.overlay
                    },
                )
                .await
        }
        SystemMenuAction::ToggleHideOnPointerHover => {
            client
                .set_overlay_settings(
                    revision,
                    SettingsOverlay {
                        hide_on_pointer_hover: !snapshot.overlay.hide_on_pointer_hover,
                        ..snapshot.overlay
                    },
                )
                .await
        }
        _ => return Err("invalid system menu overlay action".to_owned()),
    }
    .map(|_| true)
    .map_err(|error| error.to_string())
}
