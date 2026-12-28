use super::*;

const RED: Px = [255, 0, 0, 255];

fn noise(w: usize, h: usize) -> Pixels {
    let mut seed = 1u32;
    let px = (0..w * h).map(|_| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed ^ seed >> 13).to_le_bytes()
    });
    Pixels::new(w, h, px.collect())
}

fn at(c: &Canvas, x: usize, y: usize) -> Px {
    c.pic.px[y * c.pic.w + x]
}

#[test]
fn undo_brings_back_every_pixel_exactly() {
    let first = noise(200, 150);
    let mut c = Canvas::new(first.clone());
    let mut seen = vec![first.clone()];
    let mut done = |c: &mut Canvas| {
        c.commit();
        seen.push(c.pic.clone());
    };
    c.line((-20.0, 10.0), (190.5, 140.2), 9.0, Ink::Color(RED));
    done(&mut c);
    c.line((5.0, 5.0), (60.0, 5.0), 30.0, Ink::Erase);
    c.line((60.0, 5.0), (60.0, 90.0), 30.0, Ink::Erase);
    done(&mut c);
    c.turn(Turn::Right);
    done(&mut c);
    c.ellipse((10.0, 10.0), (100.0, 180.0), 3.0, Ink::Color(RED), false);
    done(&mut c);
    c.crop(Area { x: 20, y: 30, w: 77, h: 65 });
    done(&mut c);
    c.resize(130, 40, WHITE);
    done(&mut c);
    c.turn(Turn::FlipAcross);
    done(&mut c);
    c.flood(100, 10, Ink::Color(RED), 0);
    done(&mut c);
    for want in seen.iter().rev().skip(1) {
        c.undo();
        assert!(c.pic == *want);
    }
    assert!(!c.can_undo() && !c.is_dirty());
    for want in &seen[1..] {
        c.redo();
        assert!(c.pic == *want);
    }
    assert!(!c.can_redo());
}

#[test]
fn a_drag_can_start_over_until_it_is_committed() {
    let first = noise(300, 300);
    let mut c = Canvas::new(first.clone());
    for x in 0..50 {
        c.rollback();
        c.rect((10.0, 10.0), (x as f32 * 5.0, 200.0), 4.0, Ink::Color(RED), x % 2 == 0);
    }
    assert!(c.is_dirty());
    c.rollback();
    assert!(c.pic == first && !c.is_dirty() && !c.can_undo());
}

#[test]
fn undo_only_keeps_what_was_touched() {
    let mut c = Canvas::new(Pixels::filled(3840, 2160, WHITE));
    c.line((0.0, 0.0), (3839.0, 2159.0), 6.0, Ink::Color(RED));
    c.commit();
    let kept = c.undo.iter().map(Step::bytes).sum::<usize>();
    assert!(kept < 2_500_000, "{kept} bytes for one line across a 33 MB picture");
}

#[test]
fn saved_state_is_recognised() {
    let mut c = Canvas::new(Pixels::filled(50, 50, WHITE));
    c.fill(Area { x: 0, y: 0, w: 5, h: 5 }, Ink::Color(RED));
    c.commit();
    c.mark_saved();
    c.turn(Turn::Left);
    assert!(c.is_dirty());
    c.undo();
    assert!(!c.is_dirty());
    c.undo();
    c.turn(Turn::Left); // the saved state is gone for good
    c.undo();
    assert!(c.is_dirty());
}

#[test]
fn shapes_land_where_they_should() {
    let mut c = Canvas::new(Pixels::filled(40, 40, WHITE));
    c.rect((10.0, 10.0), (20.0, 30.0), 1.0, Ink::Color(RED), true);
    let red = c.pic.px.iter().filter(|&&p| p == RED).count();
    assert_eq!(red, 200, "a filled rectangle on whole pixels has hard edges");
    c.rollback();
    c.ellipse((5.0, 5.0), (35.0, 35.0), 1.0, Ink::Color(RED), true);
    let ink: f32 = c.pic.px.iter().map(|p| (255 - p[1]) as f32 / 255.0).sum();
    assert!((ink - 15.0 * 15.0 * std::f32::consts::PI).abs() < 4.0, "circle area {ink}");
    c.rollback();
    // Going back over a soft edge does not harden it.
    c.line((5.3, 5.0), (30.0, 22.0), 5.0, Ink::Color(RED));
    let once = c.pic.clone();
    c.line((30.0, 22.0), (5.3, 5.0), 5.0, Ink::Color(RED));
    let worst = once.px.iter().zip(c.pic.px.iter()).map(|(a, b)| a[1].abs_diff(b[1])).max();
    assert!(worst <= Some(1));
}

#[test]
fn erasing_and_painting_on_clear_pixels() {
    let mut c = Canvas::new(Pixels::filled(10, 10, [1, 2, 3, 255]));
    c.fill(c.pic.bounds(), Ink::Erase);
    c.commit();
    assert_eq!(at(&c, 5, 5)[3], 0);
    // Half-covered ink on nothing keeps its own colour instead of darkening.
    c.draw(c.pic.bounds(), Ink::Color(RED), |_, _| 0.5);
    assert_eq!(at(&c, 5, 5), [255, 0, 0, 128]);
}

#[test]
fn flood_stops_at_edges_and_respects_tolerance() {
    let mut c = Canvas::new(Pixels::filled(100, 100, WHITE));
    c.rect((20.0, 20.0), (80.0, 80.0), 3.0, Ink::Color([0, 0, 0, 255]), false);
    c.commit();
    c.fill(Area { x: 40, y: 40, w: 5, h: 5 }, Ink::Color([240, 240, 240, 255]));
    c.commit();
    c.flood(50, 50, Ink::Color(RED), 0);
    c.commit();
    assert_eq!((at(&c, 30, 70), at(&c, 5, 5), at(&c, 42, 42)), (RED, WHITE, [240, 240, 240, 255]));
    c.undo();
    c.flood(50, 50, Ink::Color(RED), 16);
    assert_eq!((at(&c, 42, 42), at(&c, 5, 5)), (RED, WHITE));
    c.rollback();
    c.flood(-1, 200, Ink::Color(RED), 0); // outside: nothing happens
    assert_eq!(at(&c, 50, 50), WHITE);
}

#[test]
fn arrows_point_at_their_end() {
    let mut c = Canvas::new(Pixels::filled(200, 60, WHITE));
    c.arrow((10.0, 30.0), (150.0, 30.0), 4.0, Ink::Color(RED));
    let red = |x: usize, y: usize| c.pixels().px[y * 200 + x] == RED;
    assert!(red(20, 30) && red(145, 30) && !red(152, 30), "from start to tip");
    assert!(red(130, 24) && red(130, 35) && !red(100, 24), "wide only at the head");
    c.arrow((10.0, 10.0), (10.0, 10.0), 4.0, Ink::Color(RED));
    c.arrow((40.0, 10.0), (43.0, 10.0), 40.0, Ink::Color(RED)); // shorter than its head
}

#[test]
fn stamping_clips_and_keeps_see_through_parts() {
    let mut c = Canvas::new(Pixels::filled(20, 20, WHITE));
    let mut px = vec![RED; 100];
    px[99] = CLEAR;
    c.stamp((15, -5), &Pixels::new(10, 10, px));
    assert_eq!((at(&c, 15, 0), at(&c, 19, 4), at(&c, 14, 0), at(&c, 15, 5)), (RED, RED, WHITE, WHITE));
    c.rollback();
    let mut px = vec![RED; 100];
    px[0] = CLEAR;
    c.stamp((0, 0), &Pixels::new(10, 10, px));
    assert_eq!((at(&c, 0, 0), at(&c, 1, 0)), (WHITE, RED));
}

#[test]
fn turning() {
    let p = Pixels::new(2, 1, vec![RED, WHITE]);
    assert_eq!(*ops::turned(&p, Turn::Right).px, [RED, WHITE]);
    assert_eq!(*ops::turned(&p, Turn::Left).px, [WHITE, RED]);
    assert_eq!(*ops::turned(&p, Turn::FlipAcross).px, [WHITE, RED]);
}

/// Not a pass or fail matter; run with `--ignored --nocapture` after changing `draw`.
#[test]
#[ignore]
fn timing_on_a_4k_picture() {
    let mut c = Canvas::new(noise(3840, 2160));
    let time = |what: &str, f: &mut dyn FnMut()| {
        let t = std::time::Instant::now();
        f();
        println!("{what:<24} {:>7.2} ms", t.elapsed().as_secs_f64() * 1e3);
    };
    let red = Ink::Color(RED);
    time("brush dab", &mut || c.line((900.0, 900.0), (906.0, 903.0), 8.0, red));
    time("long line", &mut || c.line((0.0, 0.0), (3839.0, 2159.0), 8.0, red));
    time("roll back", &mut || c.rollback());
    time("big ellipse outline", &mut || c.ellipse((10.0, 10.0), (3800.0, 2100.0), 8.0, red, false));
    c.rollback();
    time("big ellipse filled", &mut || c.ellipse((10.0, 10.0), (3800.0, 2100.0), 8.0, red, true));
    c.rollback();
    time("flood everything", &mut || c.flood(5, 5, red, 255));
    time("commit", &mut || c.commit());
    time("undo", &mut || c.undo());
    time("rotate", &mut || c.turn(Turn::Right));
    let smooth = |x: usize, y: usize| [(x / 16) as u8, (y / 9) as u8, if (x + y) % 97 < 3 { 255 } else { 60 }, 255];
    let shot = Pixels::new(3840, 2160, (0..3840 * 2160).map(|i| smooth(i % 3840, i / 3840)).collect());
    let save = |jpeg| drop(crate::picture::encode(&shot, &Default::default(), jpeg));
    time("save PNG", &mut || save(false));
    time("save JPEG", &mut || save(true));
    time("recovery PNG", &mut || drop(crate::picture::encode_fast(c.pixels(), &Default::default())));
}
