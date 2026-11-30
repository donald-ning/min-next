//! Page-area click capture regions shared with the CEF host view.
/// A page-area rectangle (window points, top-left origin) that keeps clicks in
/// GPUI instead of passing them to the CEF view below.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg(any(test, all(feature = "cef", target_os = "macos")))]
pub(crate) struct CaptureRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// What the page area may receive: everything (a GPUI surface is on top),
/// nothing (the CEF view owns it), or only the panel regions.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) enum PageCapture {
    /// Page-area clicks go to the CEF view.
    #[default]
    None,
    /// A GPUI surface covers the whole page area.
    All,
    /// Only these rectangles stay in GPUI; the rest goes to the page.
    Regions(Vec<CaptureRect>),
}

#[cfg(all(feature = "cef", target_os = "macos"))]
impl CaptureRect {
    pub(crate) fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

/// Regions owned by floating panels that do not block the rest of the page.
/// The find bar is a full-width strip under the title bar; the downloads panel
/// is a 304 px strip on the right.
#[cfg(any(test, all(feature = "cef", target_os = "macos")))]
pub(crate) fn page_capture_regions(
    find_open: bool,
    downloads_open: bool,
    width: f32,
    height: f32,
) -> Vec<CaptureRect> {
    let mut regions = Vec::new();
    if find_open {
        regions.push(CaptureRect {
            x: 0.0,
            y: crate::types::CHROME_HEIGHT,
            width: width.max(1.0),
            height: 36.0,
        });
    }
    if downloads_open {
        const PANEL_WIDTH: f32 = 304.0;
        let panel_width = PANEL_WIDTH.min(width.max(1.0));
        regions.push(CaptureRect {
            x: width - panel_width,
            y: crate::types::CHROME_HEIGHT,
            width: panel_width,
            height: (height - crate::types::CHROME_HEIGHT).max(1.0),
        });
    }
    regions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_regions_cover_only_open_panels() {
        assert!(page_capture_regions(false, false, 1000.0, 700.0).is_empty());
        assert_eq!(
            page_capture_regions(true, false, 1000.0, 700.0),
            vec![CaptureRect {
                x: 0.0,
                y: crate::types::CHROME_HEIGHT,
                width: 1000.0,
                height: 36.0,
            }]
        );
        assert_eq!(
            page_capture_regions(false, true, 1000.0, 700.0),
            vec![CaptureRect {
                x: 696.0,
                y: crate::types::CHROME_HEIGHT,
                width: 304.0,
                height: 664.0,
            }]
        );
        assert_eq!(page_capture_regions(true, true, 1000.0, 700.0).len(), 2);
    }
}
