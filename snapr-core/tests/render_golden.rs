use snapr_core::render::render;
use snapr_core::{Document, Image, Point, Rect, Rgba, Shape, ShapeKind};
use std::path::PathBuf;

fn gradient(w: u32, h: u32) -> Image {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.extend_from_slice(&[
                (x * 255 / (w - 1)) as u8,
                (y * 255 / (h - 1)) as u8,
                128,
                255,
            ]);
        }
    }
    Image { width: w, height: h, rgba }
}

fn white(w: u32, h: u32) -> Image {
    Image { width: w, height: h, rgba: vec![255; (w * h * 4) as usize] }
}

fn p(x: f32, y: f32) -> Point {
    Point { x, y }
}

fn shape(id: u64, kind: ShapeKind, color: Rgba, stroke: f32) -> Shape {
    Shape { id, kind, color, stroke }
}

fn doc_with(base: Image, scale: f32, shapes: Vec<Shape>) -> Document {
    let mut d = Document::new(base, scale);
    d.shapes = shapes;
    d
}

const RED: Rgba = Rgba(255, 59, 48, 255);

fn golden_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(format!("{name}.png"))
}

fn write_png(path: &PathBuf, img: &Image) {
    let file = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(file, img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&img.rgba).unwrap();
}

fn read_png(path: &PathBuf) -> Image {
    let dec = png::Decoder::new(std::fs::File::open(path).unwrap_or_else(|_| {
        panic!("missing golden {path:?}; run with UPDATE_GOLDEN=1")
    }));
    let mut reader = dec.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    buf.truncate(info.buffer_size());
    Image { width: info.width, height: info.height, rgba: buf }
}

/// At most 1% of pixels may differ by more than 8 in any channel.
fn assert_golden(name: &str, got: &Image) {
    let path = golden_path(name);
    if std::env::var("UPDATE_GOLDEN").is_ok() {
        write_png(&path, got);
        return;
    }
    let want = read_png(&path);
    assert_eq!((got.width, got.height), (want.width, want.height), "{name}: size");
    let bad = got
        .rgba
        .chunks(4)
        .zip(want.rgba.chunks(4))
        .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 8))
        .count();
    let total = (got.width * got.height) as usize;
    assert!(bad * 100 <= total, "{name}: {bad}/{total} pixels differ");
}

fn render1(shapes: Vec<Shape>) -> Image {
    render(&doc_with(gradient(100, 100), 1.0, shapes), 1.0)
}

#[test]
fn golden_arrow() {
    let img = render1(vec![shape(1, ShapeKind::Arrow { from: p(15.0, 85.0), to: p(85.0, 20.0) }, RED, 4.0)]);
    assert_golden("arrow", &img);
}

#[test]
fn golden_rect() {
    let r = Rect { x: 20.0, y: 25.0, w: 60.0, h: 50.0 };
    assert_golden("rect", &render1(vec![shape(1, ShapeKind::Rect(r), RED, 4.0)]));
}

#[test]
fn golden_rect_scale2() {
    let r = Rect { x: 20.0, y: 25.0, w: 60.0, h: 50.0 };
    let doc = doc_with(gradient(200, 200), 2.0, vec![shape(1, ShapeKind::Rect(r), RED, 4.0)]);
    let img = render(&doc, 2.0);
    assert_eq!((img.width, img.height), (200, 200));
    assert_golden("rect_scale2", &img);
    // stroke is 8 px thick: row y=100 crosses the left edge (x 40 in px)
    let is_red = |x: usize| {
        let i = (100 * 200 + x) * 4;
        img.rgba[i] == 255 && img.rgba[i + 1] < 90
    };
    let thick = (30..60).filter(|&x| is_red(x)).count();
    assert!((7..=9).contains(&thick), "stroke thickness {thick}px");
}

#[test]
fn golden_ellipse() {
    let r = Rect { x: 15.0, y: 25.0, w: 70.0, h: 50.0 };
    assert_golden("ellipse", &render1(vec![shape(1, ShapeKind::Ellipse(r), Rgba(0, 122, 255, 255), 3.0)]));
}

#[test]
fn golden_pen() {
    let pts = vec![p(10.0, 80.0), p(30.0, 30.0), p(50.0, 70.0), p(70.0, 25.0), p(90.0, 60.0)];
    assert_golden("pen", &render1(vec![shape(1, ShapeKind::Pen(pts), Rgba(0, 0, 0, 255), 3.0)]));
}

#[test]
fn golden_highlight() {
    let pts = vec![p(15.0, 50.0), p(50.0, 45.0), p(85.0, 55.0)];
    assert_golden("highlight", &render1(vec![shape(1, ShapeKind::Highlight(pts), Rgba(255, 235, 0, 90), 16.0)]));
}

#[test]
fn golden_text() {
    let k = ShapeKind::Text { origin: p(8.0, 20.0), text: "Hello\nsnapr".into(), size: 20.0 };
    assert_golden("text", &render1(vec![shape(1, k, Rgba(255, 255, 255, 255), 3.0)]));
}

#[test]
fn golden_blur() {
    let r = Rect { x: 20.0, y: 20.0, w: 60.0, h: 60.0 };
    assert_golden("blur", &render1(vec![shape(1, ShapeKind::Blur(r), RED, 3.0)]));
}

#[test]
fn render_output_size_matches_scale() {
    let doc = Document::new(gradient(200, 200), 2.0);
    let a = render(&doc, 1.0);
    assert_eq!((a.width, a.height, a.rgba.len()), (100, 100, 100 * 100 * 4));
    let b = render(&doc, 2.0);
    assert_eq!((b.width, b.height), (200, 200));
    assert_eq!(b.rgba, doc.base.rgba, "base used as-is at native scale");
}

#[test]
fn blur_shape_samples_base_not_other_shapes() {
    let pen = shape(
        1,
        ShapeKind::Pen(vec![p(25.0, 25.0), p(75.0, 75.0)]),
        Rgba(0, 0, 0, 255),
        8.0,
    );
    let blur = shape(2, ShapeKind::Blur(Rect { x: 20.0, y: 20.0, w: 60.0, h: 60.0 }), RED, 3.0);
    let with_pen = render1(vec![pen.clone(), blur.clone()]);
    let blur_only = render1(vec![blur]);
    let pen_only = render1(vec![pen]);
    let base = gradient(100, 100);
    let mut compared = 0;
    for i in 0..100 * 100 {
        let (a, b) = (&with_pen.rgba[i * 4..i * 4 + 4], &blur_only.rgba[i * 4..i * 4 + 4]);
        let on_pen = pen_only.rgba[i * 4..i * 4 + 4]
            .iter()
            .zip(&base.rgba[i * 4..i * 4 + 4])
            .any(|(x, y)| x.abs_diff(*y) > 8);
        if on_pen {
            continue;
        }
        compared += 1;
        assert!(
            a.iter().zip(b).all(|(x, y)| x.abs_diff(*y) <= 2),
            "pixel {} differs: pen leaked into blur",
            i
        );
    }
    assert!(compared > 9000);
}

fn text_doc(text: &str) -> Document {
    doc_with(
        white(300, 60),
        1.0,
        vec![shape(
            1,
            ShapeKind::Text { origin: p(5.0, 5.0), text: text.into(), size: 24.0 },
            Rgba(0, 0, 0, 255),
            3.0,
        )],
    )
}

#[test]
fn text_vietnamese_renders_nonblank() {
    let viet = render(&text_doc("Tiếng Việt ơ ư đ"), 1.0);
    let plain = render(&text_doc("Tieng Viet o u d"), 1.0);
    let dark = |img: &Image| img.rgba.chunks(4).filter(|px| px[0] < 128).count();
    assert!(dark(&viet) > 200, "glyph pixels present: {}", dark(&viet));
    assert!(dark(&plain) > 200);
    assert_ne!(viet.rgba, plain.rgba, "diacritics must change the rendering");
}

#[test]
fn text_with_emoji_does_not_panic() {
    let img = render(&text_doc("Hi 😀 ok"), 1.0);
    assert!(img.rgba.chunks(4).any(|px| px[0] < 128));
}
