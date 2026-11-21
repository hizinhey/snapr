//! Floating editor toolbar: pure placement/layout plus the AppKit child window.
//!
//! The toolbar is a borderless child window of the editor window. Its buttons are plain
//! borderless `NSButton`s; the content view draws the rounded background, the color and
//! stroke swatches, and the highlight of the active tool/color/stroke. Button clicks go to
//! a target object that holds no references and hands the item to
//! `editor::dispatch_item` — the same dispatch the editor's key handling uses.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBezierPath, NSButton, NSColor, NSImage, NSResponder, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowLevel, NSWindowStyleMask,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::NSString;
use snapr_core::{Rect, Rgba, Tool};

/// Gap between the region and a toolbar placed outside it, in points.
pub const GAP: f32 = 8.0;
/// Inset from the region's bottom edge when the toolbar has to sit inside it.
pub const INSET: f32 = 8.0;

/// Where a `toolbar_size` toolbar goes for `region` on `screen` (all display-local,
/// top-left-origin points; `screen` is the usable area, normally the display's visible
/// frame so the toolbar avoids the Dock and menu bar): below the region when it fits, else
/// above, else inside at the region's bottom edge. Horizontally centered on the region,
/// then shifted to stay on screen (left-aligned if wider than the screen).
pub fn place(region: Rect, toolbar_size: (f32, f32), screen: Rect) -> Rect {
    let (w, h) = toolbar_size;
    let (left, top) = (screen.x, screen.y);
    let (right, bottom) = (screen.x + screen.w, screen.y + screen.h);
    let x = (region.x + (region.w - w) / 2.0).min(right - w).max(left);
    let below = region.y + region.h + GAP;
    let above = region.y - GAP - h;
    let y = if below + h <= bottom {
        below
    } else if above >= top {
        above
    } else {
        (region.y + region.h - INSET - h).min(bottom - h).max(top)
    };
    Rect { x, y, w, h }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { x: 0.0, y: 0.0, w: 1440.0, h: 900.0 };
    const SIZE: (f32, f32) = (600.0, 40.0);

    fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn below_when_it_fits() {
        assert_eq!(place(r(400.0, 100.0, 400.0, 300.0), SIZE, SCREEN), r(300.0, 408.0, 600.0, 40.0));
    }

    #[test]
    fn below_when_it_exactly_fits() {
        // 852 + 8 + 40 = 900
        let t = place(r(400.0, 452.0, 400.0, 400.0), SIZE, SCREEN);
        assert_eq!(t.y, 860.0);
    }

    #[test]
    fn above_when_region_near_bottom() {
        assert_eq!(place(r(400.0, 700.0, 400.0, 180.0), SIZE, SCREEN), r(300.0, 652.0, 600.0, 40.0));
    }

    #[test]
    fn inside_when_region_taller_than_screen_minus_toolbar() {
        assert_eq!(place(r(400.0, 20.0, 400.0, 860.0), SIZE, SCREEN), r(300.0, 832.0, 600.0, 40.0));
        // Full-screen region.
        assert_eq!(place(SCREEN, SIZE, SCREEN), r(420.0, 852.0, 600.0, 40.0));
    }

    #[test]
    fn clamped_at_left_edge() {
        assert_eq!(place(r(0.0, 100.0, 100.0, 100.0), SIZE, SCREEN).x, 0.0);
    }

    #[test]
    fn clamped_at_right_edge() {
        assert_eq!(place(r(1400.0, 100.0, 40.0, 100.0), SIZE, SCREEN).x, 840.0);
    }

    #[test]
    fn region_ending_at_dock_edge_never_puts_toolbar_under_the_dock() {
        // Visible frame of a 900 pt display with an 80 pt Dock: bottom edge at 820.
        let visible = r(0.0, 0.0, 1440.0, 820.0);
        for top in [100.0, 500.0, 700.0, 0.0] {
            let region = r(400.0, top, 400.0, 820.0 - top);
            let t = place(region, SIZE, visible);
            assert!(t.y + t.h <= 820.0, "region top {top}: toolbar {t:?} under the Dock");
            assert!(t.y >= 0.0);
        }
        // Region ending at the Dock edge with room above: toolbar goes above it.
        assert_eq!(place(r(400.0, 500.0, 400.0, 320.0), SIZE, visible).y, 452.0);
    }

    #[test]
    fn wider_than_screen_left_aligned() {
        let t = place(r(500.0, 100.0, 100.0, 100.0), (2000.0, 40.0), SCREEN);
        assert_eq!((t.x, t.w), (0.0, 2000.0));
    }
}

// ---------------------------------------------------------------------------------------
// Items and layout (pure).

/// One toolbar control.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Item {
    Tool(Tool),
    Color(Rgba),
    Stroke(f32),
    Undo,
    Redo,
    Copy,
    Save,
    SaveAs,
}

/// Preset colors, left to right.
pub const COLORS: [Rgba; 6] = [
    Rgba(0xFF, 0x3B, 0x30, 0xFF),
    Rgba(0xFF, 0x95, 0x00, 0xFF),
    Rgba(0xFF, 0xCC, 0x00, 0xFF),
    Rgba(0x34, 0xC7, 0x59, 0xFF),
    Rgba(0x00, 0x7A, 0xFF, 0xFF),
    Rgba(0x00, 0x00, 0x00, 0xFF),
];
/// Preset stroke widths in points.
pub const STROKES: [f32; 3] = [3.0, 5.0, 8.0];

/// Toolbar items in display order, grouped (a wider gap separates groups).
pub const GROUPS: [&[Item]; 4] = [
    &[
        Item::Tool(Tool::Select),
        Item::Tool(Tool::Arrow),
        Item::Tool(Tool::Rect),
        Item::Tool(Tool::Ellipse),
        Item::Tool(Tool::Pen),
        Item::Tool(Tool::Highlight),
        Item::Tool(Tool::Text),
        Item::Tool(Tool::Blur),
    ],
    &[
        Item::Color(COLORS[0]),
        Item::Color(COLORS[1]),
        Item::Color(COLORS[2]),
        Item::Color(COLORS[3]),
        Item::Color(COLORS[4]),
        Item::Color(COLORS[5]),
    ],
    &[Item::Stroke(STROKES[0]), Item::Stroke(STROKES[1]), Item::Stroke(STROKES[2])],
    &[Item::Undo, Item::Redo, Item::Copy, Item::Save, Item::SaveAs],
];

const BUTTON: f32 = 28.0;
const SPACING: f32 = 2.0;
const GROUP_GAP: f32 = 12.0;
const PADDING: f32 = 6.0;

/// Every item with its frame (toolbar-local, top-left origin), plus the toolbar size.
pub fn layout() -> (Vec<(Item, Rect)>, (f32, f32)) {
    let mut out = Vec::new();
    let mut x = PADDING;
    for (g, group) in GROUPS.iter().enumerate() {
        if g > 0 {
            x += GROUP_GAP - SPACING;
        }
        for item in group.iter() {
            out.push((*item, Rect { x, y: PADDING, w: BUTTON, h: BUTTON }));
            x += BUTTON + SPACING;
        }
    }
    let width = x - SPACING + PADDING;
    (out, (width, BUTTON + 2.0 * PADDING))
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn layout_has_every_item_inside_the_toolbar_without_overlap() {
        let (items, (w, h)) = layout();
        assert_eq!(items.len(), 8 + 6 + 3 + 5);
        for (_, r) in &items {
            assert!(r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= w && r.y + r.h <= h);
        }
        for pair in items.windows(2) {
            assert!(pair[0].1.x + pair[0].1.w <= pair[1].1.x);
        }
        assert!(items.iter().any(|(i, _)| *i == Item::Tool(Tool::Select)));
        assert!(items.iter().any(|(i, _)| *i == Item::SaveAs));
    }
}

// ---------------------------------------------------------------------------------------
// AppKit.

const CORNER_RADIUS: f64 = 9.0;
const BG_WHITE: f64 = 0.12;
const BG_ALPHA: f64 = 0.88;
const ACTIVE_ALPHA: f64 = 0.28;
const SWATCH_INSET: f64 = 6.0;

/// What the toolbar highlights; `None` until the first refresh from the controller.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Active {
    pub tool: Option<Tool>,
    pub color: Option<Rgba>,
    pub stroke: Option<f32>,
}

pub struct ToolbarIvars {
    active: RefCell<Active>,
    items: Vec<(Item, Rect)>,
}

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SnaprToolbarView"]
    #[ivars = ToolbarIvars]
    pub struct ToolbarView;

    impl ToolbarView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// Clicks on the toolbar must work even though its window never becomes key.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&AnyObject>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: CGRect) {
            self.draw();
        }
    }
);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SnaprToolbarTarget"]
    struct ToolbarTarget;

    impl ToolbarTarget {
        #[unsafe(method(itemClicked:))]
        fn item_clicked(&self, sender: Option<&NSButton>) {
            let Some(sender) = sender else { return };
            let (items, _) = layout();
            let Ok(index) = usize::try_from(sender.tag()) else { return };
            if let Some((item, _)) = items.get(index) {
                crate::editor::dispatch_item(*item);
            }
        }
    }
);

impl ToolbarTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        // SAFETY: NSObject's designated initializer on a fresh allocation.
        unsafe { msg_send![super(this), init] }
    }
}

fn cg(r: Rect) -> CGRect {
    CGRect::new(CGPoint::new(r.x.into(), r.y.into()), CGSize::new(r.w.into(), r.h.into()))
}

fn inset(r: CGRect, d: f64) -> CGRect {
    CGRect::new(
        CGPoint::new(r.origin.x + d, r.origin.y + d),
        CGSize::new((r.size.width - 2.0 * d).max(0.0), (r.size.height - 2.0 * d).max(0.0)),
    )
}

fn ns_color(c: Rgba) -> Retained<NSColor> {
    let f = |v: u8| f64::from(v) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(f(c.0), f(c.1), f(c.2), f(c.3))
}

impl ToolbarView {
    fn new(mtm: MainThreadMarker, size: (f32, f32), items: Vec<(Item, Rect)>) -> Retained<Self> {
        let frame = CGRect::new(CGPoint::ZERO, CGSize::new(size.0.into(), size.1.into()));
        let this = mtm.alloc::<Self>().set_ivars(ToolbarIvars {
            active: RefCell::new(Active::default()),
            items,
        });
        // SAFETY: NSView's designated initializer on a fresh allocation.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    fn draw(&self) {
        let bounds = self.bounds();
        NSColor::colorWithWhite_alpha(BG_WHITE, BG_ALPHA).setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bounds, CORNER_RADIUS, CORNER_RADIUS)
            .fill();
        let active = *self.ivars().active.borrow();
        for (item, r) in &self.ivars().items {
            let r = cg(*r);
            let is_active = match item {
                Item::Tool(t) => active.tool == Some(*t),
                Item::Color(c) => active.color == Some(*c),
                Item::Stroke(w) => active.stroke == Some(*w),
                _ => false,
            };
            if is_active {
                NSColor::colorWithWhite_alpha(1.0, ACTIVE_ALPHA).setFill();
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, 6.0, 6.0).fill();
            }
            match item {
                Item::Color(c) => {
                    let dot = inset(r, SWATCH_INSET);
                    ns_color(*c).setFill();
                    NSBezierPath::bezierPathWithOvalInRect(dot).fill();
                    NSColor::colorWithWhite_alpha(1.0, 0.6).setStroke();
                    let ring = NSBezierPath::bezierPathWithOvalInRect(dot);
                    ring.setLineWidth(1.0);
                    ring.stroke();
                }
                Item::Stroke(w) => {
                    let mid = r.origin.y + r.size.height / 2.0;
                    let line = NSBezierPath::bezierPath();
                    line.moveToPoint(CGPoint::new(r.origin.x + SWATCH_INSET, mid));
                    line.lineToPoint(CGPoint::new(r.origin.x + r.size.width - SWATCH_INSET, mid));
                    line.setLineWidth(f64::from(*w));
                    NSColor::whiteColor().setStroke();
                    line.stroke();
                }
                _ => {}
            }
        }
    }

    pub fn set_active(&self, active: Active) {
        let changed = {
            let mut a = self.ivars().active.borrow_mut();
            let changed = *a != active;
            *a = active;
            changed
        };
        if changed {
            self.setNeedsDisplay(true);
        }
    }
}

/// SF Symbol name and tooltip for an item.
fn symbol_and_tip(item: Item) -> (&'static str, String) {
    match item {
        Item::Tool(Tool::Select) => ("cursorarrow", "Select / move (V)".into()),
        Item::Tool(Tool::Arrow) => ("arrow.up.right", "Arrow (A)".into()),
        Item::Tool(Tool::Rect) => ("rectangle", "Rectangle (R), Shift = square".into()),
        Item::Tool(Tool::Ellipse) => ("circle", "Ellipse (E), Shift = circle".into()),
        Item::Tool(Tool::Pen) => ("pencil", "Pen (P)".into()),
        Item::Tool(Tool::Highlight) => ("highlighter", "Highlight (H)".into()),
        Item::Tool(Tool::Text) => ("textformat", "Text (T)".into()),
        Item::Tool(Tool::Blur) => ("square.grid.3x3.fill", "Pixelate (B)".into()),
        Item::Color(c) => ("", format!("Color #{:02X}{:02X}{:02X}", c.0, c.1, c.2)),
        Item::Stroke(w) => ("", format!("Stroke {w} pt")),
        Item::Undo => ("arrow.uturn.backward", "Undo (Cmd+Z)".into()),
        Item::Redo => ("arrow.uturn.forward", "Redo (Cmd+Shift+Z)".into()),
        Item::Copy => ("doc.on.doc", "Copy and close (Ctrl+C / Cmd+C)".into()),
        Item::Save => ("square.and.arrow.down", "Save to folder and close (Cmd+S)".into()),
        Item::SaveAs => ("square.and.arrow.down.on.square", "Save As... (Cmd+Shift+S)".into()),
    }
}

fn make_button(
    mtm: MainThreadMarker,
    item: Item,
    index: usize,
    frame: Rect,
    target: &ToolbarTarget,
) -> Retained<NSButton> {
    let (symbol, tip) = symbol_and_tip(item);
    let tip = NSString::from_str(&tip);
    let image = if symbol.is_empty() {
        None
    } else {
        NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(symbol),
            Some(&tip),
        )
    };
    let action = Some(sel!(itemClicked:));
    let button = match &image {
        // SAFETY: `target` implements `itemClicked:` taking the sending button.
        Some(image) => unsafe { NSButton::buttonWithImage_target_action(image, Some(target), action, mtm) },
        // Swatches are drawn by the toolbar view behind a transparent button.
        // SAFETY: as above.
        None => unsafe {
            NSButton::buttonWithTitle_target_action(&NSString::from_str(""), Some(target), action, mtm)
        },
    };
    button.setBordered(false);
    if image.is_some() {
        button.setContentTintColor(Some(&NSColor::whiteColor()));
    } else {
        button.setTransparent(true);
    }
    button.setFrame(cg(frame));
    button.setTag(isize::try_from(index).unwrap_or(-1));
    button.setToolTip(Some(&tip));
    button
}

/// The toolbar child window. Dropping it closes the window.
pub struct Toolbar {
    window: Retained<NSWindow>,
    view: Retained<ToolbarView>,
    /// Buttons keep only an unretained pointer to their target, so the toolbar owns it.
    _target: Retained<ToolbarTarget>,
}

impl Toolbar {
    /// Builds the (not yet shown) toolbar window. `frame` is in AppKit global coordinates.
    pub fn new(mtm: MainThreadMarker, level: NSWindowLevel) -> Toolbar {
        let (items, size) = layout();
        let frame = CGRect::new(CGPoint::ZERO, CGSize::new(size.0.into(), size.1.into()));
        let target = ToolbarTarget::new(mtm);
        let view = ToolbarView::new(mtm, size, items.clone());
        for (index, (item, r)) in items.iter().enumerate() {
            let button = make_button(mtm, *item, index, *r, &target);
            view.addSubview(&button);
        }
        // SAFETY: NSWindow's designated initializer on a fresh allocation.
        let window: Retained<NSWindow> = unsafe {
            msg_send![
                mtm.alloc::<NSWindow>(),
                initWithContentRect: frame,
                styleMask: NSWindowStyleMask::Borderless,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ]
        };
        // SAFETY: we own the window through `Retained`, so AppKit must not release it on close.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setLevel(level);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(true);
        window.setContentView(Some(&view));
        Toolbar { window, view, _target: target }
    }

    pub fn size() -> (f32, f32) {
        layout().1
    }

    pub fn window(&self) -> &NSWindow {
        &self.window
    }

    /// Moves the toolbar to `frame` (AppKit global coordinates).
    pub fn set_frame(&self, frame: Rect) {
        self.window.setFrame_display(cg(frame), true);
    }

    pub fn view(&self) -> &Retained<ToolbarView> {
        &self.view
    }

    pub fn close(&self) {
        self.window.orderOut(None);
        self.window.close();
    }
}

impl Drop for Toolbar {
    fn drop(&mut self) {
        self.close();
    }
}
