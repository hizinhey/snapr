use crate::config::Config;
use crate::history::{Command, Document, History};
use crate::shapes::{Shape, ShapeKind};
use crate::types::{Point, Rect, Rgba};

/// Minimum drag distance (points) for a gesture to create or move anything.
const MIN_DRAG: f32 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Arrow,
    Rect,
    Ellipse,
    Pen,
    Highlight,
    Text,
    Blur,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
}

enum Drag {
    /// Drawing a new shape: start point plus collected points (Pen/Highlight).
    Draw { start: Point, points: Vec<Point> },
    /// Moving a shape: id and the drag's start point.
    Move { id: u64, start: Point },
}

struct PendingText {
    origin: Point,
    text: String,
}

pub struct EditorController {
    doc: Document,
    history: History,
    tool: Tool,
    color: Rgba,
    stroke: f32,
    next_id: u64,
    drag: Option<Drag>,
    preview: Option<Shape>,
    selected: Option<u64>,
    text: Option<PendingText>,
    /// IME marked (uncommitted) text, shown after the pending text but never committed.
    composition: String,
}

fn dist(a: Point, b: Point) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

/// Constrains `to` so the box from `from` is square (larger side wins).
fn square_end(from: Point, to: Point) -> Point {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let side = dx.abs().max(dy.abs());
    let sx = if dx < 0.0 { -1.0 } else { 1.0 };
    let sy = if dy < 0.0 { -1.0 } else { 1.0 };
    Point { x: from.x + sx * side, y: from.y + sy * side }
}

impl EditorController {
    pub fn new(doc: Document, cfg: &Config) -> EditorController {
        EditorController {
            doc,
            history: History::default(),
            tool: Tool::Select,
            color: cfg.default_color,
            stroke: cfg.default_stroke,
            next_id: 1,
            drag: None,
            preview: None,
            selected: None,
            text: None,
            composition: String::new(),
        }
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.commit_text();
        self.drag = None;
        self.preview = None;
        self.tool = tool;
    }

    pub fn set_color(&mut self, color: Rgba) {
        self.color = color;
    }

    pub fn set_stroke(&mut self, stroke: f32) {
        self.stroke = stroke;
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn color(&self) -> Rgba {
        self.color
    }

    pub fn stroke(&self) -> f32 {
        self.stroke
    }

    /// True while a Text shape is pending (placed but not yet committed).
    pub fn is_editing_text(&self) -> bool {
        self.text.is_some()
    }

    /// Sets the IME composition (marked text) shown after the pending text. Ignored when
    /// no text is pending; `""` clears it. Composition is never committed by itself.
    pub fn set_composition(&mut self, s: &str) {
        if self.text.is_none() {
            return;
        }
        self.composition.clear();
        self.composition.push_str(s);
        self.refresh_text_preview();
    }

    pub fn document(&self) -> &Document {
        &self.doc
    }

    pub fn preview_shape(&self) -> Option<&Shape> {
        self.preview.as_ref()
    }

    pub fn selected(&self) -> Option<u64> {
        self.selected
    }

    pub fn undo(&mut self) -> bool {
        self.selected = None;
        self.history.undo(&mut self.doc)
    }

    pub fn redo(&mut self) -> bool {
        self.selected = None;
        self.history.redo(&mut self.doc)
    }

    pub fn delete_selected(&mut self) {
        if let Some(id) = self.selected.take() {
            self.history.apply(&mut self.doc, Command::Remove(id));
        }
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn text_size(&self) -> f32 {
        6.0 * self.stroke + 8.0
    }

    pub fn pointer_down(&mut self, p: Point, _m: Modifiers) {
        match self.tool {
            Tool::Select => {
                self.selected = self.doc.shapes.iter().rev().find(|s| s.hit(p)).map(|s| s.id);
                self.drag = self.selected.map(|id| Drag::Move { id, start: p });
            }
            Tool::Text => {
                self.commit_text();
                self.text = Some(PendingText { origin: p, text: String::new() });
                self.refresh_text_preview();
            }
            _ => {
                self.drag = Some(Drag::Draw { start: p, points: vec![p] });
            }
        }
    }

    pub fn pointer_move(&mut self, p: Point, m: Modifiers) {
        match &mut self.drag {
            Some(Drag::Move { id, start }) => {
                let (dx, dy) = (p.x - start.x, p.y - start.y);
                let id = *id;
                self.preview = self.doc.shapes.iter().find(|s| s.id == id).map(|s| {
                    let mut moved = s.clone();
                    moved.translate(dx, dy);
                    moved
                });
            }
            Some(Drag::Draw { start, points }) => {
                if matches!(self.tool, Tool::Pen | Tool::Highlight) {
                    points.push(p);
                }
                self.preview = build_shape(self.tool, self.color, self.stroke, *start, points, p, m);
            }
            None => {}
        }
    }

    pub fn pointer_up(&mut self, p: Point, m: Modifiers) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        self.preview = None;
        match drag {
            Drag::Move { id, start } => {
                if dist(start, p) >= MIN_DRAG {
                    let cmd = Command::Move { id, dx: p.x - start.x, dy: p.y - start.y };
                    self.history.apply(&mut self.doc, cmd);
                }
            }
            Drag::Draw { start, mut points } => {
                let freehand = matches!(self.tool, Tool::Pen | Tool::Highlight);
                if freehand {
                    if points.last() != Some(&p) {
                        points.push(p);
                    }
                    if points.iter().all(|q| dist(start, *q) < MIN_DRAG) {
                        return;
                    }
                } else if dist(start, p) < MIN_DRAG {
                    return;
                }
                if let Some(mut shape) =
                    build_shape(self.tool, self.color, self.stroke, start, &points, p, m)
                {
                    shape.id = self.alloc_id();
                    self.history.apply(&mut self.doc, Command::Add(shape));
                }
            }
        }
    }

    pub fn text_input(&mut self, s: &str) {
        self.composition.clear();
        if let Some(t) = &mut self.text {
            t.text.push_str(s);
            self.refresh_text_preview();
        }
    }

    /// Removes the last char of the pending text. No-op while an IME composition is shown
    /// (the IME owns that key) or when no text is pending; never touches committed shapes.
    pub fn backspace(&mut self) {
        if !self.composition.is_empty() {
            return;
        }
        if let Some(t) = &mut self.text {
            t.text.pop();
            self.refresh_text_preview();
        }
    }

    pub fn commit_text(&mut self) {
        self.preview = None;
        self.composition.clear();
        let Some(t) = self.text.take() else {
            return;
        };
        if t.text.trim().is_empty() {
            return;
        }
        let shape = Shape {
            id: self.alloc_id(),
            kind: ShapeKind::Text { origin: t.origin, text: t.text, size: self.text_size() },
            color: self.color,
            stroke: self.stroke,
        };
        self.history.apply(&mut self.doc, Command::Add(shape));
    }

    fn refresh_text_preview(&mut self) {
        self.preview = self.text.as_ref().map(|t| Shape {
            id: 0,
            kind: ShapeKind::Text {
                origin: t.origin,
                text: format!("{}{}", t.text, self.composition),
                size: self.text_size(),
            },
            color: self.color,
            stroke: self.stroke,
        });
    }
}

/// Builds the shape for a drag (id 0; the caller assigns a real id on commit).
fn build_shape(
    tool: Tool,
    color: Rgba,
    stroke: f32,
    start: Point,
    points: &[Point],
    p: Point,
    m: Modifiers,
) -> Option<Shape> {
    let end = if m.shift { square_end(start, p) } else { p };
    let mut shape_color = color;
    let mut shape_stroke = stroke;
    let kind = match tool {
        Tool::Arrow => ShapeKind::Arrow { from: start, to: p },
        Tool::Rect => ShapeKind::Rect(Rect::from_points(start, end)),
        Tool::Ellipse => ShapeKind::Ellipse(Rect::from_points(start, end)),
        Tool::Blur => ShapeKind::Blur(Rect::from_points(start, p)),
        Tool::Pen if points.len() >= 2 => ShapeKind::Pen(points.to_vec()),
        Tool::Highlight if points.len() >= 2 => {
            shape_color = Rgba(color.0, color.1, color.2, 90);
            shape_stroke = stroke * 4.0;
            ShapeKind::Highlight(points.to_vec())
        }
        _ => return None,
    };
    Some(Shape { id: 0, kind, color: shape_color, stroke: shape_stroke })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Document;
    use crate::shapes::ShapeKind;
    use crate::types::Image;

    fn p(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    fn ctl() -> EditorController {
        let doc = Document::new(Image { width: 400, height: 300, rgba: vec![0; 400 * 300 * 4] }, 2.0);
        EditorController::new(doc, &Config::default())
    }

    fn drag(c: &mut EditorController, a: Point, b: Point, m: Modifiers) {
        c.pointer_down(a, m);
        c.pointer_move(b, m);
        c.pointer_up(b, m);
    }

    const NO: Modifiers = Modifiers { shift: false };
    const SHIFT: Modifiers = Modifiers { shift: true };

    #[test]
    fn rect_tool_with_shift_makes_square() {
        let mut c = ctl();
        c.set_tool(Tool::Rect);
        drag(&mut c, p(0.0, 0.0), p(30.0, 10.0), SHIFT);
        match &c.document().shapes[0].kind {
            ShapeKind::Rect(r) => assert_eq!((r.x, r.y, r.w, r.h), (0.0, 0.0, 30.0, 30.0)),
            k => panic!("unexpected {k:?}"),
        }
    }

    #[test]
    fn rect_tool_shift_preserves_drag_direction() {
        let mut c = ctl();
        c.set_tool(Tool::Rect);
        drag(&mut c, p(50.0, 50.0), p(40.0, 10.0), SHIFT);
        match &c.document().shapes[0].kind {
            ShapeKind::Rect(r) => assert_eq!((r.x, r.y, r.w, r.h), (10.0, 10.0, 40.0, 40.0)),
            k => panic!("unexpected {k:?}"),
        }
    }

    #[test]
    fn ellipse_tool_with_shift_makes_circle() {
        let mut c = ctl();
        c.set_tool(Tool::Ellipse);
        drag(&mut c, p(10.0, 10.0), p(20.0, 50.0), SHIFT);
        match &c.document().shapes[0].kind {
            ShapeKind::Ellipse(r) => assert_eq!((r.w, r.h), (40.0, 40.0)),
            k => panic!("unexpected {k:?}"),
        }
    }

    #[test]
    fn new_controller_uses_config_color_and_stroke() {
        let mut c = ctl();
        c.set_tool(Tool::Arrow);
        drag(&mut c, p(0.0, 0.0), p(20.0, 20.0), NO);
        let s = &c.document().shapes[0];
        assert_eq!(s.color, Rgba(255, 59, 48, 255));
        assert_eq!(s.stroke, 3.0);
    }

    #[test]
    fn preview_shape_present_during_drag_only() {
        let mut c = ctl();
        c.set_tool(Tool::Rect);
        c.pointer_down(p(0.0, 0.0), NO);
        c.pointer_move(p(20.0, 20.0), NO);
        assert!(c.preview_shape().is_some());
        assert!(c.document().shapes.is_empty());
        c.pointer_up(p(20.0, 20.0), NO);
        assert!(c.preview_shape().is_none());
        assert_eq!(c.document().shapes.len(), 1);
    }

    #[test]
    fn click_without_drag_adds_no_shape_and_no_history() {
        let mut c = ctl();
        for t in [Tool::Arrow, Tool::Rect, Tool::Ellipse, Tool::Blur, Tool::Highlight, Tool::Pen] {
            c.set_tool(t);
            c.pointer_down(p(10.0, 10.0), NO);
            c.pointer_up(p(11.0, 10.0), NO);
        }
        assert!(c.document().shapes.is_empty());
        assert!(!c.undo());
    }

    #[test]
    fn pen_single_point_adds_no_shape() {
        let mut c = ctl();
        c.set_tool(Tool::Pen);
        c.pointer_down(p(5.0, 5.0), NO);
        c.pointer_up(p(5.0, 5.0), NO);
        assert!(c.document().shapes.is_empty());
        assert!(!c.undo());
    }

    #[test]
    fn pen_collects_points() {
        let mut c = ctl();
        c.set_tool(Tool::Pen);
        c.pointer_down(p(0.0, 0.0), NO);
        c.pointer_move(p(5.0, 5.0), NO);
        c.pointer_move(p(10.0, 5.0), NO);
        c.pointer_up(p(10.0, 5.0), NO);
        match &c.document().shapes[0].kind {
            ShapeKind::Pen(pts) => assert_eq!(pts, &vec![p(0.0, 0.0), p(5.0, 5.0), p(10.0, 5.0)]),
            k => panic!("unexpected {k:?}"),
        }
    }

    #[test]
    fn highlight_uses_alpha_90_and_stroke_x4() {
        let mut c = ctl();
        c.set_tool(Tool::Highlight);
        drag(&mut c, p(0.0, 0.0), p(30.0, 0.0), NO);
        let s = &c.document().shapes[0];
        assert_eq!(s.color, Rgba(255, 59, 48, 90));
        assert_eq!(s.stroke, 12.0);
        assert!(matches!(s.kind, ShapeKind::Highlight(_)));
    }

    #[test]
    fn blur_tool_adds_normalised_blur_rect() {
        let mut c = ctl();
        c.set_tool(Tool::Blur);
        drag(&mut c, p(30.0, 30.0), p(10.0, 20.0), NO);
        match &c.document().shapes[0].kind {
            ShapeKind::Blur(r) => assert_eq!((r.x, r.y, r.w, r.h), (10.0, 20.0, 20.0, 10.0)),
            k => panic!("unexpected {k:?}"),
        }
    }

    #[test]
    fn text_tool_commits_multiline_with_default_size() {
        let mut c = ctl();
        c.set_tool(Tool::Text);
        c.pointer_down(p(10.0, 10.0), NO);
        c.pointer_up(p(10.0, 10.0), NO);
        c.text_input("hi");
        c.text_input("\nyo");
        c.commit_text();
        match &c.document().shapes[0].kind {
            ShapeKind::Text { origin, text, size } => {
                assert_eq!(*origin, p(10.0, 10.0));
                assert_eq!(text, "hi\nyo");
                assert_eq!(*size, 26.0); // 6 * 3 + 8
            }
            k => panic!("unexpected {k:?}"),
        }
        assert!(c.undo());
        assert!(c.document().shapes.is_empty());
    }

    #[test]
    fn empty_text_not_committed() {
        let mut c = ctl();
        c.set_tool(Tool::Text);
        c.pointer_down(p(10.0, 10.0), NO);
        c.text_input("  \n ");
        c.commit_text();
        assert!(c.document().shapes.is_empty());
        assert!(!c.undo());
    }

    #[test]
    fn select_tool_moves_shape_and_is_undoable() {
        let mut c = ctl();
        c.set_tool(Tool::Blur);
        drag(&mut c, p(10.0, 10.0), p(50.0, 50.0), NO);
        c.set_tool(Tool::Select);
        c.pointer_down(p(30.0, 30.0), NO);
        assert_eq!(c.selected(), Some(c.document().shapes[0].id));
        c.pointer_move(p(35.0, 32.0), NO);
        assert!(c.preview_shape().is_some());
        c.pointer_move(p(40.0, 40.0), NO);
        c.pointer_up(p(40.0, 40.0), NO);
        match &c.document().shapes[0].kind {
            ShapeKind::Blur(r) => assert_eq!((r.x, r.y, r.w, r.h), (20.0, 20.0, 40.0, 40.0)),
            k => panic!("unexpected {k:?}"),
        }
        assert!(c.undo()); // a single undo reverts the whole drag
        match &c.document().shapes[0].kind {
            ShapeKind::Blur(r) => assert_eq!((r.x, r.y), (10.0, 10.0)),
            k => panic!("unexpected {k:?}"),
        }
        assert!(c.redo());
        match &c.document().shapes[0].kind {
            ShapeKind::Blur(r) => assert_eq!((r.x, r.y), (20.0, 20.0)),
            k => panic!("unexpected {k:?}"),
        }
    }

    #[test]
    fn select_click_on_empty_clears_selection() {
        let mut c = ctl();
        c.set_tool(Tool::Blur);
        drag(&mut c, p(10.0, 10.0), p(50.0, 50.0), NO);
        c.set_tool(Tool::Select);
        c.pointer_down(p(30.0, 30.0), NO);
        c.pointer_up(p(30.0, 30.0), NO);
        assert!(c.selected().is_some());
        c.pointer_down(p(300.0, 200.0), NO);
        c.pointer_up(p(300.0, 200.0), NO);
        assert_eq!(c.selected(), None);
        assert!(c.undo()); // only the blur add is in history, click-select made no move
        assert!(c.document().shapes.is_empty());
    }

    #[test]
    fn delete_selected_removes_and_is_undoable() {
        let mut c = ctl();
        c.set_tool(Tool::Blur);
        drag(&mut c, p(10.0, 10.0), p(50.0, 50.0), NO);
        c.set_tool(Tool::Select);
        c.pointer_down(p(30.0, 30.0), NO);
        c.pointer_up(p(30.0, 30.0), NO);
        c.delete_selected();
        assert!(c.document().shapes.is_empty());
        assert_eq!(c.selected(), None);
        assert!(c.undo());
        assert_eq!(c.document().shapes.len(), 1);
    }

    #[test]
    fn ids_are_unique_and_increasing() {
        let mut c = ctl();
        c.set_tool(Tool::Rect);
        drag(&mut c, p(0.0, 0.0), p(20.0, 20.0), NO);
        drag(&mut c, p(30.0, 30.0), p(60.0, 60.0), NO);
        let ids: Vec<u64> = c.document().shapes.iter().map(|s| s.id).collect();
        assert!(ids[0] < ids[1]);
    }

    #[test]
    fn getters_report_tool_color_stroke() {
        let mut c = ctl();
        assert_eq!(c.tool(), Tool::Select);
        assert_eq!(c.color(), Rgba(255, 59, 48, 255));
        assert_eq!(c.stroke(), 3.0);
        c.set_tool(Tool::Pen);
        c.set_color(Rgba(0, 122, 255, 255));
        c.set_stroke(8.0);
        assert_eq!(c.tool(), Tool::Pen);
        assert_eq!(c.color(), Rgba(0, 122, 255, 255));
        assert_eq!(c.stroke(), 8.0);
    }

    #[test]
    fn is_editing_text_tracks_pending_text() {
        let mut c = ctl();
        assert!(!c.is_editing_text());
        c.set_tool(Tool::Text);
        assert!(!c.is_editing_text());
        c.pointer_down(p(10.0, 10.0), NO);
        assert!(c.is_editing_text());
        c.commit_text();
        assert!(!c.is_editing_text());
        c.pointer_down(p(10.0, 10.0), NO);
        c.set_tool(Tool::Rect); // switching tools commits
        assert!(!c.is_editing_text());
    }

    fn preview_text(c: &EditorController) -> Option<String> {
        match &c.preview_shape()?.kind {
            ShapeKind::Text { text, .. } => Some(text.clone()),
            _ => None,
        }
    }

    #[test]
    fn composition_shown_in_preview_after_pending_text() {
        let mut c = ctl();
        c.set_tool(Tool::Text);
        c.pointer_down(p(10.0, 10.0), NO);
        c.text_input("Ti");
        c.set_composition("ế");
        assert_eq!(preview_text(&c).as_deref(), Some("Tiế"));
        c.set_composition("ến");
        assert_eq!(preview_text(&c).as_deref(), Some("Tiến"));
    }

    #[test]
    fn text_input_replaces_composition() {
        let mut c = ctl();
        c.set_tool(Tool::Text);
        c.pointer_down(p(10.0, 10.0), NO);
        c.set_composition("tieesng");
        c.text_input("tiếng");
        assert_eq!(preview_text(&c).as_deref(), Some("tiếng"));
        c.commit_text();
        match &c.document().shapes[0].kind {
            ShapeKind::Text { text, .. } => assert_eq!(text, "tiếng"),
            k => panic!("unexpected {k:?}"),
        }
    }

    #[test]
    fn empty_composition_clears_it() {
        let mut c = ctl();
        c.set_tool(Tool::Text);
        c.pointer_down(p(10.0, 10.0), NO);
        c.text_input("a");
        c.set_composition("b");
        c.set_composition("");
        assert_eq!(preview_text(&c).as_deref(), Some("a"));
    }

    #[test]
    fn composition_is_never_committed() {
        let mut c = ctl();
        c.set_tool(Tool::Text);
        c.pointer_down(p(10.0, 10.0), NO);
        c.text_input("ok");
        c.set_composition("xyz");
        c.commit_text();
        match &c.document().shapes[0].kind {
            ShapeKind::Text { text, .. } => assert_eq!(text, "ok"),
            k => panic!("unexpected {k:?}"),
        }
        // Composition alone never becomes a shape, and does not leak into the next text.
        c.pointer_down(p(50.0, 50.0), NO);
        assert_eq!(preview_text(&c).as_deref(), Some(""));
        c.set_composition("zz");
        c.commit_text();
        assert_eq!(c.document().shapes.len(), 1);
        assert!(c.preview_shape().is_none());
    }

    #[test]
    fn composition_ignored_without_pending_text() {
        let mut c = ctl();
        c.set_tool(Tool::Text);
        c.set_composition("abc");
        assert!(c.preview_shape().is_none());
        c.pointer_down(p(10.0, 10.0), NO);
        assert_eq!(preview_text(&c).as_deref(), Some(""));
    }

    #[test]
    fn backspace_removes_last_char_of_pending_text() {
        let mut c = ctl();
        c.set_tool(Tool::Text);
        c.pointer_down(p(10.0, 10.0), NO);
        c.text_input("ab");
        c.backspace();
        assert_eq!(preview_text(&c).as_deref(), Some("a"));
    }

    #[test]
    fn backspace_removes_multibyte_char_whole() {
        let mut c = ctl();
        c.set_tool(Tool::Text);
        c.pointer_down(p(10.0, 10.0), NO);
        c.text_input("tiế");
        c.backspace();
        assert_eq!(preview_text(&c).as_deref(), Some("ti"));
    }

    #[test]
    fn backspace_on_empty_pending_is_noop_without_history() {
        let mut c = ctl();
        c.set_tool(Tool::Text);
        c.pointer_down(p(10.0, 10.0), NO);
        c.backspace();
        assert_eq!(preview_text(&c).as_deref(), Some(""));
        assert!(!c.undo());
    }

    #[test]
    fn backspace_without_pending_text_never_deletes_shapes() {
        let mut c = ctl();
        c.set_tool(Tool::Text);
        c.pointer_down(p(10.0, 10.0), NO);
        c.text_input("keep");
        c.commit_text();
        c.backspace();
        assert_eq!(c.document().shapes.len(), 1);
        assert!(c.preview_shape().is_none());
    }

    #[test]
    fn backspace_with_composition_leaves_pending_text() {
        let mut c = ctl();
        c.set_tool(Tool::Text);
        c.pointer_down(p(10.0, 10.0), NO);
        c.text_input("ab");
        c.set_composition("x");
        c.backspace();
        assert_eq!(preview_text(&c).as_deref(), Some("abx"));
    }

    #[test]
    fn backspace_to_empty_then_commit_adds_no_shape() {
        let mut c = ctl();
        c.set_tool(Tool::Text);
        c.pointer_down(p(10.0, 10.0), NO);
        c.text_input("a");
        c.backspace();
        c.commit_text();
        assert!(c.document().shapes.is_empty());
        assert!(!c.undo());
    }
}
