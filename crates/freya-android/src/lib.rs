#![cfg(target_os = "android")]

use freya_components::theming::{hooks::use_init_theme, themes::light_theme};
use freya_core::{integration::*, prelude::*};
use freya_winit::{
    integration::{is_ime_role, wants_platform_keyboard},
    plugins::{FreyaPlugin, PluginEvent, PluginHandle},
};
use winit::platform::android::activity::AndroidApp;

mod clipboard;
mod keyboard;
mod status_bar;
mod url;

/// Extension trait for [`Platform`] providing Android-specific APIs.
pub trait AndroidExt {
    /// Set whether the Android status bar uses light appearance (dark icons for light backgrounds).
    fn set_status_bar_light(&self, light: bool) -> Result<(), jni::errors::Error>;

    /// Show the Android soft keyboard.
    fn show_keyboard(&self) -> Result<(), jni::errors::Error>;

    /// Hide the Android soft keyboard.
    fn hide_keyboard(&self) -> Result<(), jni::errors::Error>;
}

impl AndroidExt for Platform {
    fn set_status_bar_light(&self, light: bool) -> Result<(), jni::errors::Error> {
        if let Some(app) = GlobalContexts::get().try_get_context::<AndroidApp>() {
            status_bar::set_status_bar_light(&app, light)
        } else {
            Ok(())
        }
    }

    fn show_keyboard(&self) -> Result<(), jni::errors::Error> {
        if let Some(app) = GlobalContexts::get().try_get_context::<AndroidApp>() {
            keyboard::show_keyboard(&app)
        } else {
            Ok(())
        }
    }

    fn hide_keyboard(&self) -> Result<(), jni::errors::Error> {
        if let Some(app) = GlobalContexts::get().try_get_context::<AndroidApp>() {
            keyboard::hide_keyboard(&app)
        } else {
            Ok(())
        }
    }
}

/// Freya plugin for Android integration.
///
/// Stores the [`AndroidApp`] handle, provides it as root context,
/// and registers a root component that syncs the status bar
/// appearance with the app theme and manages the soft keyboard.
pub struct AndroidPlugin {
    app: AndroidApp,
}

impl AndroidPlugin {
    pub fn new(app: AndroidApp) -> Self {
        Self { app }
    }
}

impl FreyaPlugin for AndroidPlugin {
    fn plugin_id(&self) -> &'static str {
        "android"
    }

    fn on_event(&mut self, event: &mut PluginEvent, _handle: PluginHandle) {
        if let PluginEvent::RunnerCreated { .. } = event {
            GlobalContexts::get().insert_context(self.app.clone());
            // `open` has no Android backend: links open through an intent.
            let app = self.app.clone();
            GlobalContexts::get().insert_context(UrlOpener(std::rc::Rc::new(move |link: &str| {
                if let Err(err) = url::open_url(&app, link) {
                    tracing::error!("Failed to open URL: {err:?}");
                }
            })));
            // Replaces the default clipboard, which has no Android backend.
            GlobalContexts::get().insert_context(freya_clipboard::prelude::Clipboard::create(Some(
                Box::new(clipboard::AndroidClipboard {
                    app: self.app.clone(),
                }),
            )));
        }
    }

    fn root_component(&self, root: Element) -> Element {
        AndroidRoot { inner: root }.into_element()
    }
}

/// Who shows the soft keyboard for the focused node.
#[derive(Clone, Copy, PartialEq)]
enum Keyboard {
    /// Not a text field: hidden.
    None,
    Platform,
    /// A text field showing its own (`a11y_app_keyboard`).
    App,
}

/// Root component that manages Android platform integration.
#[derive(Clone)]
struct AndroidRoot {
    inner: Element,
}

impl PartialEq for AndroidRoot {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Component for AndroidRoot {
    fn render(&self) -> impl IntoElement {
        let theme = use_init_theme(light_theme);

        // Sync status bar appearance with theme
        use_side_effect(move || {
            let platform = Platform::get();
            let is_light = theme.read().name == "light";
            if let Err(err) = platform.set_status_bar_light(is_light) {
                tracing::error!("Failed to set status bar appearance: {err:?}");
            }
        });

        // Show/hide keyboard based on focused node type. Only when that changes:
        // the effect re-runs whenever the focused node is updated, and each
        // call is a JNI round trip that also resets the keyboard.
        let shown = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(None::<Keyboard>)));
        use_side_effect(move || {
            let platform = Platform::get();
            let window = platform.current_window();
            let focused_node = window.focused_accessibility_node.read();
            let keyboard = if !is_ime_role(focused_node.role()) {
                Keyboard::None
            } else if wants_platform_keyboard(&focused_node) {
                Keyboard::Platform
            } else {
                Keyboard::App
            };
            if shown.replace(Some(keyboard)) == Some(keyboard) {
                return;
            }
            let result = match keyboard {
                Keyboard::Platform => platform.show_keyboard(),
                Keyboard::None => platform.hide_keyboard(),
                // Shown by the app: a show here would race it.
                Keyboard::App => Ok(()),
            };
            if let Err(err) = result {
                tracing::error!("Failed to toggle soft keyboard: {err:?}");
            }
        });

        self.inner.clone()
    }
}
