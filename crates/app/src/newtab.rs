//! Min-style new-tab page: the task name and the most visited sites.

use crate::Shell;
use crate::types::*;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, ObjectFit, div, img, px, rgb};

const AVATAR_COLORS: [u32; 6] = [0x7b9acc, 0x8fb98f, 0xcf9b6b, 0xa38bc4, 0x6fb3b8, 0xc98a8a];

impl Shell {
    pub(crate) fn new_tab_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let task_name = self.task().name.clone();
        let sites = self.new_tab_sites.clone();
        let mut tiles = Vec::with_capacity(sites.len());

        for site in &sites {
            let host = site_host(&site.url);
            let title = if site.title.trim().is_empty() {
                host.clone()
            } else {
                site.title.clone()
            };
            let letter = host
                .chars()
                .find(|ch| ch.is_alphanumeric())
                .unwrap_or('•')
                .to_uppercase()
                .next()
                .unwrap_or('•');
            let color = site_color(&host);
            let icon = self.favicon_for(&site.url);
            let avatar: AnyElement = if let Some(image) = icon {
                img(image)
                    .w(px(34.))
                    .h(px(34.))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element()
            } else {
                div()
                    .w(px(34.))
                    .h(px(34.))
                    .rounded(px(8.))
                    .bg(rgb(color))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(16.))
                    .text_color(rgb(0xffffff))
                    .child(letter.to_string())
                    .into_any_element()
            };
            let url = site.url.clone();
            tiles.push(
                div()
                    .id(format!("top-site-{url}"))
                    .flex()
                    .flex_col()
                    .gap(px(7.))
                    .w(px(152.))
                    .p(px(12.))
                    .rounded(px(10.))
                    .bg(rgb(tile_bg()))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(hover_bg())))
                    .on_click(
                        cx.listener(move |shell, _, _window, cx| shell.commit_location(&url, cx)),
                    )
                    .child(avatar)
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgb(text()))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(muted()))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(host),
                    ),
            );
        }

        let grid: AnyElement = if tiles.is_empty() {
            div()
                .text_size(px(13.))
                .text_color(rgb(muted()))
                .child("Pages you visit will appear here.")
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_wrap()
                .justify_center()
                .gap(px(12.))
                .max_w(px(680.))
                .children(tiles)
                .into_any_element()
        };

        div()
            .id("new-tab-page")
            .size_full()
            .bg(rgb(page_bg()))
            .flex()
            .flex_col()
            .items_center()
            .pt(px(96.))
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(20.))
                    .text_color(rgb(text()))
                    .child(task_name),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(muted()))
                    .child("Top sites"),
            )
            .child(div().mt(px(14.)).child(grid))
            .child(
                div()
                    .mt(px(24.))
                    .text_size(px(12.))
                    .text_color(rgb(faint()))
                    .child("Type a URL or search above"),
            )
            .into_any_element()
    }

    pub(crate) fn refresh_top_sites(&mut self) {
        let Some(storage) = self.storage.as_ref() else {
            return;
        };
        if let Ok(sites) = storage.top_sites(8) {
            tracing::debug!("new tab: {} top sites", sites.len());
            self.new_tab_sites = sites;
        }
    }

    pub(crate) fn active_tab_is_blank(&self) -> bool {
        let tab = self.active_tab();
        tab.url.is_empty() || tab.url == "about:blank"
    }
}

fn site_host(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|parsed| {
            parsed
                .host_str()
                .map(|host| host.trim_start_matches("www.").to_string())
        })
        .unwrap_or_else(|| url.to_string())
}

fn site_color(host: &str) -> u32 {
    let hash = host
        .bytes()
        .fold(0u32, |hash, byte| hash.wrapping_mul(31) + byte as u32);
    AVATAR_COLORS[hash as usize % AVATAR_COLORS.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_hosts_without_www() {
        assert_eq!(site_host("https://www.example.com/a"), "example.com");
        assert_eq!(site_host("https://sub.example.org/"), "sub.example.org");
        assert_eq!(site_host("not a url"), "not a url");
    }

    #[test]
    fn site_colors_are_stable() {
        assert_eq!(site_color("example.com"), site_color("example.com"));
        assert!(AVATAR_COLORS.contains(&site_color("example.com")));
    }
}
