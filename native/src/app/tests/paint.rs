//! The paint editor in its tab.
use super::*;
use crate::canvas::{Pixels, Px, WHITE};
use crate::paint::Tool;
use crate::picture;

const RED: Px = [255, 0, 0, 255];
const BLUE: Px = [0, 0, 255, 255];

impl Rig {
    /// Saves a picture and opens it: small enough to show at 100%.
    fn open_picture(&mut self, name: &str, w: usize, h: usize, c: Px) -> PathBuf {
        let p = self.dir.0.join(name);
        fs::write(&p, picture::encode(&Pixels::filled(w, h, c), &Default::default(), picture::is_jpeg(&p)).unwrap()).unwrap();
        self.open(&p);
        self.app.tools.color = RED;
        p
    }

    fn paint(&mut self) -> &mut crate::paint::Paint {
        let Doc::Picture(p) = &mut self.app.tabs[self.app.active].doc else { panic!("not a picture") };
        p
    }

    fn px(&mut self, x: usize, y: usize) -> Px {
        let p = self.paint().canvas.pixels();
        p.px[y * p.w + x]
    }

    /// Where a picture pixel's middle is on screen: the canvas area is 900 - 48 wide and
    /// 600 - 80 high, and the picture sits in its middle.
    fn spot(&mut self, x: f32, y: f32) -> Pos2 {
        let (w, h) = (self.paint().canvas.pixels().w as f32, self.paint().canvas.pixels().h as f32);
        let corner = pos2(48.0 + 852.0 / 2.0 - w / 2.0, 80.0 + 520.0 / 2.0 - h / 2.0);
        corner.round() + vec2(x + 0.5, y + 0.5)
    }

    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        let (a, b) = (self.spot(from.0, from.1), self.spot(to.0, to.1));
        self.drag_on_screen(a, b);
    }

    fn drag_on_screen(&mut self, a: Pos2, b: Pos2) {
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NONE };
        self.time += 1.0;
        self.frame(vec![Event::PointerMoved(a)]);
        self.frame(vec![button(a, true)]);
        self.frame(vec![Event::PointerMoved(a.lerp(b, 0.5)), Event::PointerMoved(b)]);
        self.frame(vec![button(b, false)]);
        self.frame(vec![]);
    }
}

#[test]
fn painting_saving_and_undoing() {
    let mut r = Rig::new("paint");
    let p = r.open_picture("a.png", 200, 100, WHITE);
    r.drag((20.0, 50.0), (180.0, 50.0));
    assert_eq!((r.px(100, 50), r.px(100, 60)), (RED, WHITE));
    // Pressed and released within one frame.
    let (tap, button) = (r.spot(30.0, 80.0), PointerButton::Primary);
    let press = |pressed| Event::PointerButton { pos: tap, button, pressed, modifiers: NONE };
    r.frame(vec![Event::PointerMoved(tap), press(true), press(false)]);
    assert_eq!(r.px(30, 80), RED);
    r.key(Key::Z, CTRL);
    assert_eq!((r.px(30, 80), r.px(100, 50)), (WHITE, RED));
    r.key(Key::S, CTRL);
    assert!(r.app.dialog.is_none() && !r.app.tabs[0].dirty());
    assert_eq!(picture::decode(&fs::read(&p).unwrap()).unwrap().0, *r.paint().canvas.pixels());
    r.key(Key::Z, CTRL);
    assert_eq!(r.px(100, 50), WHITE);
    assert!(r.app.tabs[0].dirty(), "the file still has the line");
    r.key(Key::Y, CTRL);
    assert!(!r.app.tabs[0].dirty());
    r.app.tools.tool = Tool::Eraser;
    r.drag((100.0, 50.0), (100.0, 50.0));
    assert_eq!(r.px(100, 50)[3], 0, "PNG can be see-through");
    r.app.tools.tool = Tool::Rect;
    r.app.tools.filled = true;
    r.drag((10.0, 10.0), (40.0, 30.0));
    assert_eq!((r.px(25, 20), r.px(45, 20)), (RED, WHITE));
}

#[test]
fn moving_a_selection_leaves_one_hole_however_often_it_moves() {
    let mut r = Rig::new("move");
    r.open_picture("a.png", 200, 100, BLUE);
    r.app.tools.tool = Tool::Select;
    r.drag((10.0, 10.0), (29.0, 29.0));
    assert!(r.paint().has_selection());
    r.drag((20.0, 20.0), (80.0, 20.0));
    r.drag((80.0, 20.0), (150.0, 60.0));
    assert_eq!((r.px(20, 20)[3], r.px(80, 20), r.px(150, 60)), (0, BLUE, BLUE));
    r.key(Key::ArrowRight, NONE);
    r.key(Key::Escape, NONE);
    r.key(Key::Z, CTRL);
    assert!(r.paint().canvas.pixels().px.iter().all(|&p| p == BLUE), "one undo takes the whole move back");
    r.drag((10.0, 10.0), (29.0, 29.0));
    r.key(Key::Delete, NONE);
    assert_eq!((r.px(20, 20)[3], r.px(40, 20)), (0, BLUE));
}

#[test]
fn pasting_pictures() {
    let mut r = Rig::new("paste");
    let image = std::sync::Arc::new(ColorImage::filled([300, 50], Color32::RED));
    r.frame(vec![Event::PasteImage(image.clone())]); // into the empty text tab
    r.frame(vec![]);
    assert_eq!((r.app.tabs.len(), r.px(299, 49)), (1, RED));
    assert!(r.app.tabs[0].dirty(), "nothing has saved it yet");

    r.open_picture("a.png", 200, 100, BLUE);
    r.frame(vec![Event::PasteImage(image)]);
    r.frame(vec![]);
    let size = (r.paint().canvas.pixels().w, r.paint().canvas.pixels().h);
    assert_eq!(size, (300, 100), "the canvas makes room");
    assert!(r.app.tools.tool == Tool::Select && r.paint().has_selection());
    r.drag((150.0, 25.0), (150.0, 75.0));
    assert_eq!((r.px(10, 25), r.px(10, 75)), (BLUE, RED), "no trace where it was pasted first");
}

#[test]
fn text_lands_in_the_picture_when_the_box_is_left() {
    let mut r = Rig::new("text");
    r.open_picture("a.jpg", 300, 200, WHITE);
    r.app.tools.tool = Tool::Text;
    r.app.tools.font = 2; // one that has to be loaded first
    let count = |r: &mut Rig| r.paint().canvas.pixels().px.iter().filter(|p| p[1] < 128).count();
    r.drag((40.0, 60.0), (40.0, 60.0));
    r.frame(vec![]);
    r.type_text("Hi");
    assert_eq!(count(&mut r), 0, "still only in the box");
    assert!(r.app.tabs[0].dirty(), "text being typed is work too");
    r.drag((250.0, 180.0), (250.0, 180.0)); // a click elsewhere
    let ink = count(&mut r);
    assert!((50..800).contains(&ink), "{ink} red pixels");
    let first = r.paint().canvas.pixels().px.iter().position(|p| p[1] < 128).unwrap();
    assert!((60..80).contains(&(first / 300)), "starts at row {}", first / 300);
    r.drag((40.0, 120.0), (40.0, 120.0));
    r.frame(vec![]);
    r.type_text("gone");
    r.key(Key::Escape, NONE);
    assert_eq!(count(&mut r), ink, "Escape drops it");
}

#[test]
fn formats_we_only_read_are_never_overwritten() {
    let mut r = Rig::new("gif");
    let p = r.dir.0.join("a.bmp");
    image::RgbImage::from_pixel(20, 20, image::Rgb([9, 9, 9])).save(&p).unwrap();
    let before = fs::read(&p).unwrap();
    r.open(&p);
    assert_eq!(r.px(5, 5), [9, 9, 9, 255]);
    assert!(!picture::can_write(&p)); // so saving asks for a name, which needs a person
    let q = r.file("b.png", b"not a picture");
    r.app.dialog = None;
    r.open(&q);
    assert!(matches!(r.app.dialog, Some(Dialog::Error(_))));
    assert_eq!(fs::read(&p).unwrap(), before);
}

#[test]
fn an_unchanged_jpeg_is_not_packed_again() {
    let mut r = Rig::new("jpeg");
    let p = r.open_picture("a.jpg", 64, 64, BLUE);
    let mut bytes = fs::read(&p).unwrap();
    bytes.extend(b"trailing bytes no encoder would write");
    fs::write(&p, &bytes).unwrap();
    r.open(&p); // newer on disk: read again
    r.key(Key::S, CTRL);
    assert!(r.app.dialog.is_none());
    assert_eq!(fs::read(&p).unwrap(), bytes);
}

#[test]
fn pictures_survive_a_crash() {
    let mut r = Rig::new("picrash");
    r.open_picture("a.png", 80, 60, WHITE);
    r.drag((10.0, 30.0), (70.0, 30.0));
    r.time += 31.0;
    r.frame(vec![]);
    r.app = new_app(&r.ctx, r.dir.0.join("data"));
    let Some(Dialog::Recover(docs)) = r.app.dialog.take() else { panic!("nothing kept") };
    r.app.restore(docs);
    r.frame(vec![]);
    assert_eq!((r.px(40, 30), r.px(40, 5)), (RED, WHITE));
    assert!(r.app.tabs[0].dirty());
}

#[test]
fn keys_choose_tools_but_not_while_writing() {
    let mut r = Rig::new("tool-keys");
    r.open_picture("a.png", 200, 100, WHITE);
    r.key(Key::A, NONE);
    assert_eq!(r.app.tools.tool, Tool::Arrow);
    r.key(Key::CloseBracket, NONE);
    r.key(Key::CloseBracket, NONE);
    r.key(Key::OpenBracket, NONE);
    assert_eq!(r.app.tools.size, 5.0);
    r.key(Key::A, CTRL);
    assert_eq!(r.app.tools.tool, Tool::Select, "Ctrl+A still selects everything");
    r.key(Key::T, NONE);
    r.drag((20.0, 20.0), (20.0, 20.0));
    r.key(Key::B, NONE);
    r.type_text("b");
    assert_eq!(r.app.tools.tool, Tool::Text);
    assert!(r.app.tabs[0].dirty(), "the letter is in the text box");
}

#[test]
fn the_corner_handle_leaves_the_picture_alone() {
    let mut r = Rig::new("handle");
    r.open_picture("a.png", 200, 100, WHITE);
    let size = |r: &mut Rig| (r.paint().canvas.pixels().w, r.paint().canvas.pixels().h);
    r.drag((199.0, 99.0), (199.0, 99.0));
    assert_eq!((r.px(199, 99), size(&mut r)), (RED, (200, 100)), "the last pixel can be painted");
    r.drag((204.0, 104.0), (224.0, 114.0));
    assert_eq!(size(&mut r), (225, 115), "just outside it is the handle");
}

#[test]
fn sizes_have_a_slider_only_where_there_is_room() {
    let mut r = Rig::new("size");
    r.open_picture("a.png", 200, 100, WHITE);
    // Behind "Size": the knob goes where the mouse goes, up to the most there is.
    r.drag_on_screen(pos2(100.0, 60.0), pos2(300.0, 60.0));
    assert_eq!(r.app.tools.size, crate::paint::MAX_SIZE);
    r.app.tools.size = 4.0;
    r.width = 460.0;
    r.frame(vec![]);
    r.drag_on_screen(pos2(30.0, 60.0), pos2(50.0, 60.0));
    let size = r.app.tools.size;
    assert!((18.0..=26.0).contains(&size), "{size}: the number is first, and goes up by one per pixel");
}

#[test]
fn colours_are_remembered_once_used() {
    let mut r = Rig::new("recent-colours");
    r.open_picture("a.png", 200, 100, WHITE);
    let odd = [1, 2, 3, 255];
    r.app.tools.color = odd;
    assert!(r.app.tools.recent.is_empty());
    r.drag((20.0, 20.0), (20.0, 20.0));
    r.app.tools.color = crate::paint::SWATCHES[4];
    r.drag((20.0, 20.0), (20.0, 20.0));
    assert_eq!(r.app.tools.recent, [odd], "swatches are always there anyway");
}
