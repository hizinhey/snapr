use crate::shapes::Shape;
use crate::types::Image;

pub struct Document {
    pub base: Image,
    pub scale: f32,
    pub shapes: Vec<Shape>,
}

impl Document {
    pub fn new(base: Image, scale: f32) -> Document {
        Document { base, scale, shapes: Vec::new() }
    }

    /// Logical size: base pixel size divided by scale.
    pub fn size_points(&self) -> (f32, f32) {
        (self.base.width as f32 / self.scale, self.base.height as f32 / self.scale)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Add(Shape),
    Remove(u64),
    Move { id: u64, dx: f32, dy: f32 },
}

/// A command that has been applied, with whatever is needed to invert it.
#[derive(Debug, Clone)]
enum Entry {
    Added(Shape),
    Removed { shape: Shape, index: usize },
    Moved { id: u64, dx: f32, dy: f32 },
}

#[derive(Default)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
}

fn move_shape(doc: &mut Document, id: u64, dx: f32, dy: f32) {
    if let Some(s) = doc.shapes.iter_mut().find(|s| s.id == id) {
        s.translate(dx, dy);
    }
}

fn remove_shape(doc: &mut Document, id: u64) {
    doc.shapes.retain(|s| s.id != id);
}

impl History {
    pub fn apply(&mut self, doc: &mut Document, cmd: Command) {
        let entry = match cmd {
            Command::Add(shape) => {
                doc.shapes.push(shape.clone());
                Entry::Added(shape)
            }
            Command::Remove(id) => {
                let Some(index) = doc.shapes.iter().position(|s| s.id == id) else {
                    return;
                };
                Entry::Removed { shape: doc.shapes.remove(index), index }
            }
            Command::Move { id, dx, dy } => {
                if !doc.shapes.iter().any(|s| s.id == id) {
                    return;
                }
                move_shape(doc, id, dx, dy);
                Entry::Moved { id, dx, dy }
            }
        };
        self.undo.push(entry);
        self.redo.clear();
    }

    pub fn undo(&mut self, doc: &mut Document) -> bool {
        let Some(entry) = self.undo.pop() else {
            return false;
        };
        match &entry {
            Entry::Added(s) => remove_shape(doc, s.id),
            Entry::Removed { shape, index } => {
                let at = (*index).min(doc.shapes.len());
                doc.shapes.insert(at, shape.clone());
            }
            Entry::Moved { id, dx, dy } => move_shape(doc, *id, -dx, -dy),
        }
        self.redo.push(entry);
        true
    }

    pub fn redo(&mut self, doc: &mut Document) -> bool {
        let Some(entry) = self.redo.pop() else {
            return false;
        };
        match &entry {
            Entry::Added(s) => doc.shapes.push(s.clone()),
            Entry::Removed { shape, .. } => remove_shape(doc, shape.id),
            Entry::Moved { id, dx, dy } => move_shape(doc, *id, *dx, *dy),
        }
        self.undo.push(entry);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::ShapeKind;
    use crate::types::{Point, Rect, Rgba};

    fn doc() -> Document {
        Document::new(Image { width: 200, height: 100, rgba: vec![0; 200 * 100 * 4] }, 2.0)
    }

    fn rect_shape(id: u64) -> Shape {
        Shape {
            id,
            kind: ShapeKind::Rect(Rect { x: 10.0, y: 10.0, w: 20.0, h: 20.0 }),
            color: Rgba(1, 2, 3, 255),
            stroke: 2.0,
        }
    }

    #[test]
    fn document_size_points_divides_by_scale() {
        assert_eq!(doc().size_points(), (100.0, 50.0));
    }

    #[test]
    fn undo_redo_add_remove_move_roundtrip() {
        let mut d = doc();
        let mut h = History::default();
        h.apply(&mut d, Command::Add(rect_shape(1)));
        h.apply(&mut d, Command::Add(rect_shape(2)));
        h.apply(&mut d, Command::Move { id: 1, dx: 5.0, dy: -3.0 });
        h.apply(&mut d, Command::Remove(2));
        assert_eq!(d.shapes.len(), 1);
        assert_eq!(d.shapes[0].kind, ShapeKind::Rect(Rect { x: 15.0, y: 7.0, w: 20.0, h: 20.0 }));

        assert!(h.undo(&mut d)); // un-remove, restores at index 1
        assert_eq!(d.shapes.iter().map(|s| s.id).collect::<Vec<_>>(), vec![1, 2]);
        assert!(h.undo(&mut d)); // un-move
        assert_eq!(d.shapes[0].kind, ShapeKind::Rect(Rect { x: 10.0, y: 10.0, w: 20.0, h: 20.0 }));
        assert!(h.undo(&mut d));
        assert!(h.undo(&mut d));
        assert!(d.shapes.is_empty());
        assert!(!h.undo(&mut d));

        assert!(h.redo(&mut d));
        assert!(h.redo(&mut d));
        assert!(h.redo(&mut d));
        assert!(h.redo(&mut d));
        assert_eq!(d.shapes.len(), 1);
        assert_eq!(d.shapes[0].id, 1);
        assert_eq!(d.shapes[0].kind, ShapeKind::Rect(Rect { x: 15.0, y: 7.0, w: 20.0, h: 20.0 }));
        assert!(!h.redo(&mut d));
    }

    #[test]
    fn new_apply_clears_redo() {
        let mut d = doc();
        let mut h = History::default();
        h.apply(&mut d, Command::Add(rect_shape(1)));
        assert!(h.undo(&mut d));
        h.apply(&mut d, Command::Add(rect_shape(2)));
        assert!(!h.redo(&mut d));
        assert_eq!(d.shapes.len(), 1);
        assert_eq!(d.shapes[0].id, 2);
    }

    #[test]
    fn pen_move_translates_points() {
        let mut d = doc();
        let mut h = History::default();
        let pen = Shape {
            id: 1,
            kind: ShapeKind::Pen(vec![Point { x: 0.0, y: 0.0 }, Point { x: 4.0, y: 4.0 }]),
            color: Rgba(0, 0, 0, 255),
            stroke: 2.0,
        };
        h.apply(&mut d, Command::Add(pen));
        h.apply(&mut d, Command::Move { id: 1, dx: 1.0, dy: 2.0 });
        assert_eq!(
            d.shapes[0].kind,
            ShapeKind::Pen(vec![Point { x: 1.0, y: 2.0 }, Point { x: 5.0, y: 6.0 }])
        );
    }

    #[test]
    fn remove_missing_id_is_noop_without_history() {
        let mut d = doc();
        let mut h = History::default();
        h.apply(&mut d, Command::Remove(42));
        assert!(!h.undo(&mut d));
    }
}
