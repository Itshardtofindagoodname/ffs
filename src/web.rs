// Web pages and PDFs inside the window: WebView2 on Windows, WebKit on macOS.

#[cfg(any(windows, target_os = "macos"))]
mod view {
    use std::cell::RefCell;

    use winit::event_loop::EventLoopProxy;
    use winit::window::Window;
    use wry::dpi::{PhysicalPosition, PhysicalSize};
    use wry::{NewWindowResponse, PermissionResponse, WebContext, WebView, WebViewBuilder};

    use crate::UserEvent;
    use crate::config::Config;
    use crate::gpu::Rect;
    use crate::theme::{Theme, mix};

    pub const WORKS: bool = true;

    pub struct Web(WebView);

    fn bounds([x, y, w, h]: Rect) -> wry::Rect {
        wry::Rect {
            position: PhysicalPosition::new(x as f64, y as f64).into(),
            size: PhysicalSize::new(w as f64, h as f64).into(),
        }
    }

    fn allowed(url: &str, local: bool) -> bool {
        let scheme = url.split(':').next().unwrap_or_default().to_ascii_lowercase();
        // Other schemes start programs.
        matches!(scheme.as_str(), "http" | "https" | "about" | "blob" | "data") || (local && scheme == "file")
    }

    /// Scrollbars that are always there, both ways, and wide enough for the mouse. Pages with their own keep those.
    fn scrollbars(theme: &Theme) -> String {
        let color = |part| {
            let [r, g, b] = mix(theme.bg, theme.fg, part);
            format!("rgb({r},{g},{b})")
        };
        let (rest, near, held) = (color(0.28), color(0.45), color(0.6));
        format!(
            "try{{const s=new CSSStyleSheet();s.replaceSync(`::-webkit-scrollbar{{width:14px;height:14px}}\
::-webkit-scrollbar-track,::-webkit-scrollbar-corner{{background:transparent}}\
::-webkit-scrollbar-thumb{{background:{rest};border:3px solid transparent;border-radius:7px;background-clip:padding-box;\
min-width:36px;min-height:36px}}::-webkit-scrollbar-thumb:hover{{background-color:{near}}}\
::-webkit-scrollbar-thumb:active{{background-color:{held}}}`);\
document.adoptedStyleSheets=[s,...document.adoptedStyleSheets]}}catch{{}}"
        )
    }

    impl Web {
        pub fn open(
            window: &Window,
            place: Rect,
            url: &str,
            id: u64,
            proxy: &EventLoopProxy<UserEvent>,
        ) -> Result<Self, String> {
            thread_local! {
                static CONTEXT: RefCell<WebContext> =
                    RefCell::new(WebContext::new(Config::data_dir().map(|dir| dir.join("web"))));
            }
            let local = url.starts_with("file:");
            // shortcut: read once per page, a page open while the theme changes keeps the old one until reloaded.
            let theme = Config::load().unwrap_or_default().theme();
            let (titles, pages) = (proxy.clone(), proxy.clone());
            let view = CONTEXT.with_borrow_mut(|context| {
                let builder = WebViewBuilder::new_with_web_context(context)
                    .with_url(url)
                    .with_bounds(bounds(place))
                    .with_focused(false)
                    .with_devtools(false)
                    .with_initialization_script(scrollbars(theme))
                    .with_permission_handler(|_| PermissionResponse::Deny)
                    .with_download_started_handler(|_, _| false)
                    .with_navigation_handler(move |url| allowed(&url, local))
                    .with_document_title_changed_handler(move |title| {
                        let _ = titles.send_event(UserEvent::PageTitle(id, title));
                    })
                    .with_new_window_req_handler(move |url, _| {
                        if allowed(&url, false) {
                            let _ = pages.send_event(UserEvent::PageOpens(id, url));
                        }
                        NewWindowResponse::Deny
                    });
                #[cfg(windows)]
                let builder = {
                    use wry::WebViewBuilderExtWindows;
                    // Pages and the PDF viewer follow the theme, not the system.
                    // wry also turns off SmartScreen unless told otherwise.
                    builder
                        .with_additional_browser_args("--disable-features=msWebOOUI,msPdfOOUI")
                        .with_theme(if theme.is_light() { wry::Theme::Light } else { wry::Theme::Dark })
                };
                builder.build_as_child(window)
            });
            view.map(Self).map_err(|e| format!("The page cannot be shown: {e}"))
        }

        pub fn go(&self, url: &str) {
            let _ = self.0.load_url(url);
        }

        pub fn place(&self, place: Rect) {
            let _ = self.0.set_bounds(bounds(place));
        }

        pub fn show(&self, on: bool) {
            let _ = self.0.set_visible(on);
            if !on {
                self.release();
            }
        }

        /// The terminal gets the keys again.
        pub fn release(&self) {
            let _ = self.0.focus_parent();
        }

        pub fn back(&self) -> bool {
            self.0.can_go_back().unwrap_or(false) && self.0.go_back().is_ok()
        }

        pub fn reload(&self) {
            let _ = self.0.reload();
        }

        pub fn zoom(&self, factor: f32) {
            let _ = self.0.zoom(factor as f64);
        }

        /// Runs a script of ours. What it returns is text.
        pub fn run(&self, script: &str, done: impl Fn(String) + Send + 'static) {
            let done = move |said: String| done(serde_json::from_str(&said).unwrap_or(said));
            let _ = self.0.evaluate_script_with_callback(script, done);
        }

        pub fn url(&self) -> Option<String> {
            self.0.url().ok().filter(|url| url.starts_with("http"))
        }
    }

    /// A page that is closed would take the keyboard with it.
    impl Drop for Web {
        fn drop(&mut self) {
            self.release();
        }
    }

    #[cfg(test)]
    mod tests {
        use super::allowed;

        #[test]
        fn pages_cannot_start_programs() {
            for url in ["https://a.b", "HTTP://localhost:3000", "about:blank"] {
                assert!(allowed(url, false), "{url}");
            }
            for url in ["file:///C:/x.html", "ms-settings:", "mailto:a@b.c", "javascript:x", ""] {
                assert!(!allowed(url, false), "{url}");
            }
            assert!(allowed("file:///C:/x.html", true));
        }
    }
}

// shortcut: no web pages inside the window on Linux, WebKitGTK would have to be installed to start ffs at all.
#[cfg(not(any(windows, target_os = "macos")))]
mod view {
    use winit::event_loop::EventLoopProxy;
    use winit::window::Window;

    use crate::UserEvent;
    use crate::gpu::Rect;

    pub const WORKS: bool = false;

    pub enum Web {}

    impl Web {
        pub fn open(_: &Window, _: Rect, _: &str, _: u64, _: &EventLoopProxy<UserEvent>) -> Result<Self, String> {
            Err("Web pages open in the browser on Linux.".into())
        }

        pub fn go(&self, _: &str) {}
        pub fn place(&self, _: Rect) {}
        pub fn show(&self, _: bool) {}
        pub fn release(&self) {}
        pub fn reload(&self) {}
        pub fn zoom(&self, _: f32) {}

        pub fn run(&self, _: &str, _: impl Fn(String) + Send + 'static) {}

        pub fn back(&self) -> bool {
            false
        }

        pub fn url(&self) -> Option<String> {
            None
        }
    }
}

pub use view::{WORKS, Web};
