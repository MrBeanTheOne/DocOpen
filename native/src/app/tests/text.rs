//! The notepad: editing, saving, searching, closing.
use super::*;

#[test]
fn edit_and_save_touches_only_what_was_typed() {
    let mut r = Rig::new("save");
    let p = r.file("a.txt", b"caf\xe9\r\nmixed\nlast");
    r.open(&p);
    assert_eq!(r.app.tabs.len(), 1, "the empty tab makes room");
    r.key(Key::ArrowDown, NONE);
    r.type_text("x");
    r.key(Key::Enter, NONE);
    r.type_text("y");
    assert!(r.app.tabs[0].dirty());
    r.key(Key::S, CTRL);
    assert_eq!(fs::read(&p).unwrap(), b"caf\xe9\r\nx\r\nymixed\nlast");
    assert!(!r.app.tabs[0].dirty() && r.app.dialog.is_none());
    // A character the old encoding lacks: saved as UTF-8 rather than lost.
    r.type_text("☃");
    r.key(Key::S, CTRL);
    assert_eq!(fs::read(&p).unwrap(), "café\r\nx\r\ny☃mixed\nlast".as_bytes());
}

#[test]
fn a_file_changed_elsewhere_is_not_overwritten() {
    let mut r = Rig::new("changed");
    let p = r.file("a.log", b"one\n");
    r.open(&p);
    r.type_text("mine ");
    fs::write(&p, b"one\ntwo\n").unwrap();
    r.key(Key::S, CTRL);
    assert!(matches!(r.app.dialog, Some(Dialog::Changed(_))));
    assert_eq!(fs::read(&p).unwrap(), b"one\ntwo\n");
    let id = r.app.tabs[0].id;
    r.app.dialog = None;
    assert!(r.app.save(&r.ctx, id, false, true));
    assert_eq!(fs::read(&p).unwrap(), b"mine one\n");
}

#[test]
fn closing_unsaved_work_asks_first() {
    let mut r = Rig::new("close");
    let (a, b) = (r.file("a.txt", b"a"), r.file("b.txt", b"b"));
    r.open(&a);
    r.open(&b);
    r.type_text("new ");
    r.key(Key::Tab, CTRL);
    assert_eq!(r.app.active, 0);
    r.key(Key::W, CTRL);
    assert_eq!((r.app.tabs.len(), r.app.dialog.is_none()), (1, true), "clean tabs just close");
    r.key(Key::W, CTRL);
    assert!(matches!(r.app.dialog, Some(Dialog::Unsaved { .. })));
    r.type_text("ignored while asking");
    r.key(Key::Escape, NONE);
    assert!(r.app.dialog.is_none());
    assert_eq!(r.text(), "new b");
    r.key(Key::W, CTRL);
    r.key(Key::Enter, NONE); // Save
    assert_eq!(fs::read(&b).unwrap(), b"new b");
    assert!(r.app.tabs.len() == 1 && r.app.tabs[0].pristine());
}

#[test]
fn quitting_with_a_failed_save_keeps_the_window() {
    use std::os::windows::fs::OpenOptionsExt;
    let mut r = Rig::new("quit");
    let p = r.file("a.txt", b"a");
    r.open(&p);
    r.type_text("new ");
    let lock = fs::OpenOptions::new().read(true).share_mode(1).open(&p).unwrap();
    r.app.request_close(vec![r.app.tabs[0].id], true);
    r.frame(vec![]);
    r.key(Key::Enter, NONE); // Save, which fails
    assert!(!r.app.quitting && matches!(r.app.dialog, Some(Dialog::Error(_))));
    assert_eq!((r.text(), fs::read(&p).unwrap()), ("new a", b"a".to_vec()));
    drop(lock);
}

#[test]
fn unsaved_work_survives_a_crash() {
    let mut r = Rig::new("crash");
    let p = r.file("a.txt", b"disk");
    r.open(&p);
    r.type_text("typed ");
    r.time += 31.0;
    r.frame(vec![]);
    // Start again on the same data folder, as after a power cut.
    r.app = new_app(&r.ctx, r.dir.0.join("data"));
    r.frame(vec![]);
    assert!(matches!(&r.app.dialog, Some(Dialog::Recover(d)) if d.len() == 1));
    r.key(Key::Escape, NONE);
    let Some(Dialog::Recover(docs)) = r.app.dialog.take() else { panic!("Escape threw the copy away") };
    r.app.restore(docs);
    r.frame(vec![]);
    assert_eq!(r.text(), "typed disk");
    assert!(r.app.tabs[0].dirty());
    r.key(Key::S, CTRL); // the file may have moved on since, so this asks
    assert!(matches!(r.app.dialog, Some(Dialog::Changed(_))));
    r.key(Key::Escape, NONE);

    // A panic flushes at once, without waiting for the timer.
    r.type_text("last words ");
    assert_eq!(r.text(), "last words typed disk");
    let Rig { app, dir, .. } = r;
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _app = app;
        panic!("test panic, expected");
    }));
    assert_eq!(Recovery::new(&dir.0.join("data")).read()[0].bytes, b"last words typed disk");
}

#[test]
fn find_and_replace() {
    let mut r = Rig::new("find");
    let p = r.file("a.txt", b"One two\none\r\nONE");
    r.open(&p);
    r.key(Key::F, CTRL);
    r.type_text("one");
    assert_eq!(r.selection(), 0..3, "the first hit is selected while typing");
    r.key(Key::Enter, NONE);
    assert_eq!(r.selection(), 8..11);
    r.key(Key::F3, NONE);
    r.key(Key::F3, NONE);
    assert_eq!(r.selection(), 0..3, "wraps around");
    r.key(Key::F3, Modifiers::SHIFT);
    assert_eq!(r.selection(), 13..16);
    r.app.find.as_mut().unwrap().with = "1".into();
    r.app.replace_all();
    assert_eq!(r.text(), "1 two\n1\r\n1", "line endings in between stay as they were");
    r.key(Key::Escape, NONE);
    assert!(r.app.find.is_none());
    r.key(Key::Z, CTRL);
    assert_eq!(r.text(), "One two\none\r\nONE");
}

#[test]
fn refuses_what_is_not_text() {
    let mut r = Rig::new("binary");
    let p = r.file("a.xlsx", b"PK\x03\x04\0\0");
    r.open(&p);
    assert!(matches!(&r.app.dialog, Some(Dialog::Error(e)) if e.contains("opens text files")));
    assert!(r.app.settings.recent.is_empty());
}

#[test]
fn mouse_places_selects_and_scrolls() {
    let mut r = Rig::new("mouse");
    let body = "alpha beta\n".to_owned() + &"line\n".repeat(500);
    let p = r.file("a.txt", body.as_bytes());
    r.open(&p);
    let row = 20.0; // 14 pt text
    let at = |x: f32, line: usize| pos2(x, 46.0 + row * (line as f32 + 0.5));
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NONE };
    let sel = |r: &Rig| r.selection();

    r.frame(vec![Event::PointerMoved(at(23.0, 1))]);
    r.frame(vec![button(at(23.0, 1), true)]);
    r.frame(vec![button(at(23.0, 1), false)]);
    assert_eq!(sel(&r), 11..11);
    r.time += 1.0;
    // Double click on "beta".
    r.frame(vec![Event::PointerMoved(at(90.0, 0))]);
    for pressed in [true, false, true, false] {
        r.time -= 0.05;
        r.frame(vec![button(at(90.0, 0), pressed)]);
    }
    assert_eq!(sel(&r), 6..10);
    r.time += 1.0;
    // Drag from the start of line 1 to the start of line 3.
    r.frame(vec![Event::PointerMoved(at(22.0, 1)), button(at(22.0, 1), true)]);
    r.frame(vec![Event::PointerMoved(at(40.0, 2))]);
    r.frame(vec![Event::PointerMoved(at(22.0, 3))]);
    r.frame(vec![button(at(22.0, 3), false)]);
    assert_eq!(sel(&r), 11..21);

    // Typing far below brings the caret into view, and clicks land where the text now is.
    r.key(Key::End, CTRL);
    r.type_text("end");
    assert!(r.text().ends_with("line\nend"));
    r.frame(vec![button(at(22.0, 0), true)]);
    r.frame(vec![button(at(22.0, 0), false)]);
    assert!(sel(&r).start > 2000, "still scrolled down: {:?}", sel(&r));
}

// --- pictures ---

#[test]
fn tabs_can_be_dragged_and_closed_in_bulk() {
    let mut r = Rig::new("tabs");
    for n in ["a", "b", "c"] {
        let p = r.file(&format!("{n}.txt"), n.as_bytes());
        r.open(&p);
    }
    let titles = |r: &Rig| r.app.tabs.iter().map(|t| t.title.clone()).collect::<Vec<_>>().join(" ");
    let button = |x, pressed| Event::PointerButton { pos: pos2(x, 24.0), button: PointerButton::Primary, pressed, modifiers: NONE };
    r.frame(vec![Event::PointerMoved(pos2(25.0, 24.0))]);
    r.frame(vec![button(25.0, true)]);
    for x in [40.0, 90.0, 120.0, 180.0, 240.0] {
        r.frame(vec![Event::PointerMoved(pos2(x, 24.0))]);
        r.frame(vec![]);
    }
    r.frame(vec![button(240.0, false)]);
    assert_eq!(titles(&r), "b.txt c.txt a.txt");
    assert_eq!(r.app.active, 2, "the dragged one is in front");
    let ctx = r.ctx.clone();
    r.app.run(&ctx, Act::CloseOthers(1));
    assert_eq!(titles(&r), "c.txt");
}
