//! Requests from outside: screenshots, the tray, other launches.
use super::*;

#[test]
fn a_screenshot_opens_as_unsaved_work() {
    let mut r = Rig::new("shot");
    let bgra = [[10, 20, 30, 0], [40, 50, 60, 0]].concat();
    r.app.post.send(Message::Shot(Some(snip::Shot { w: 2, h: 1, bgra })));
    r.frame(vec![]);
    assert_eq!(r.app.tabs.len(), 1, "it takes the empty tab's place");
    let t = &r.app.tabs[0];
    assert!(t.dirty() && t.title.starts_with("Screenshot 20"), "{}", t.title);
    let Doc::Picture(p) = &t.doc else { panic!("not a picture") };
    assert_eq!(p.canvas.pixels().px[..], [[30, 20, 10, 255], [60, 50, 40, 255]]);
    r.app.post.send(Message::Shot(None));
    r.frame(vec![]);
    assert!(!r.app.quitting && r.app.tabs.len() == 1, "cancelling another changes nothing");
}

#[test]
fn a_cancelled_screenshot_leaves_no_window_behind() {
    let mut r = Rig::new("shot-cancel");
    r.app.hidden = true;
    r.app.post.send(Message::Shot(None));
    r.frame(vec![]);
    assert!(r.app.quitting);

    let mut r = Rig::new("shot-cancel-open");
    r.app.hidden = true;
    r.app.post.send(Message::Open(vec![]));
    r.app.post.send(Message::Shot(None));
    r.frame(vec![]);
    assert!(!r.app.quitting && !r.app.hidden, "someone opened the window meanwhile");
}

#[test]
fn quitting_from_the_tray_asks_first() {
    let mut r = Rig::new("tray-quit");
    r.type_text("x");
    r.app.post.send(Message::Quit);
    r.frame(vec![]);
    assert!(!r.app.quitting && r.app.quit_tray && matches!(r.app.dialog, Some(Dialog::Unsaved { quit: true, .. })));
    r.key(Key::Escape, NONE);
    assert!(!r.app.quitting && !r.app.quit_tray, "staying keeps the tray too");
    r.key(Key::Z, CTRL);
    r.app.post.send(Message::Quit);
    r.frame(vec![]);
    assert!(r.app.quitting && r.app.quit_tray);
}

#[test]
fn command_lines() {
    let parse = |s: &str| Message::parse(s.split_whitespace().map(Into::into).collect());
    assert!(matches!(parse("--snip all"), Message::Snip(snip::Mode::All)));
    assert!(matches!(parse("--snip"), Message::Snip(snip::Mode::Region)));
    assert!(matches!(parse("--what"), Message::Open(f) if f.is_empty()));
    assert!(matches!(parse("C:\\a.txt C:\\b.txt"), Message::Open(f) if f.len() == 2));
    assert!(matches!(parse("--quit"), Message::Quit));
}
