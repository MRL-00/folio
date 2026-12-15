use rune::{El, NativeView, Tx, col, el, text};
use wry::{NewWindowResponse, WebView, WebViewBuilder};

use crate::shared::{AppState, Tokens};

#[derive(Default)]
pub(super) struct Preview {
    web: Option<WebView>,
    slot: NativeView,
    loaded: String,
    error: Option<String>,
}

// Standalone design exports unpack their own inline scripts and blob assets. Keep them
// in an opaque origin, with no file base URL, remote resources or top-level navigation.
fn document(source: &str) -> String {
    let escaped = source.replace('&', "&amp;").replace('"', "&quot;");
    format!(r#"<!doctype html><meta charset="utf-8">
        <meta http-equiv="Content-Security-Policy" content="default-src 'none'; frame-src about: blob:; script-src 'unsafe-inline' 'unsafe-eval' blob: data:; style-src 'unsafe-inline' blob: data:; img-src blob: data:; font-src blob: data:; media-src blob: data:; connect-src blob: data:; form-action 'none'; base-uri 'none'">
        <style>body{{margin:0}}iframe{{display:block;width:100%;height:100vh;border:0}}</style>
        <iframe sandbox="allow-scripts" srcdoc="{escaped}"></iframe>"#)
}

impl Preview {
    pub(super) fn update(&mut self, source: &str, tx: &mut Tx) -> bool {
        if self.error.is_some() || (self.web.is_some() && source == self.loaded) {
            return false;
        }
        if !self.slot.in_window() {
            if self.slot.is_backed() {
                tx.wake_after(std::time::Duration::from_millis(32));
            }
            return false;
        }
        let html = document(source);
        let result = if let Some(web) = &self.web {
            web.load_html(&html)
        } else {
            WebViewBuilder::new()
                .with_incognito(true)
                .with_devtools(false)
                .with_navigation_handler(|url| {
                    matches!(url.split('#').next(), Some("about:blank" | "about:srcdoc")) || url.starts_with("blob:")
                })
                .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
                .with_html(html)
                .build_as_child(&self.slot)
                .map(|web| self.web = Some(web))
        };
        match result {
            Ok(()) => source.clone_into(&mut self.loaded),
            Err(error) => self.error = Some(format!("Cannot preview HTML: {error}")),
        }
        true
    }

    pub(super) fn view(&self, s: &AppState, t: Tokens) -> El {
        let pane = col().key("html-preview").w_full().h_full().min_h(0.0).pb(super::reserved_bottom(s));
        if let Some(error) = &self.error {
            return pane.center().child(text(error.as_str()).color(t.muted));
        }
        pane.child(el().w_full().grow(1.0).native_view(&self.slot))
    }
}
