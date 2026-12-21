use crate::art::Canvas;
pub const H: i32 = 30;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Item {
    Menu,
    Search,
    Files,
    View,
    Controls,
    Clock,
    Battery,
}
pub fn hit(x: i32, w: i32) -> Item {
    if x >= w - 141 {
        Item::Clock
    } else if x >= w - 190 {
        Item::Controls
    } else if x >= w - 227 {
        Item::Battery
    } else if x >= w - 266 {
        Item::Search
    } else {
        match x {
            0..=84 => Item::Menu,
            85..=145 => Item::Search,
            146..=195 => Item::Files,
            196..=245 => Item::View,
            _ => Item::Menu,
        }
    }
}
pub fn draw(c: &mut Canvas, w: i32, date: &str, battery: Option<u8>) {
    let white = 0xffffffff;
    let r = w as f32;
    c.rect(0., 0., r, 30., 0., 0x041527ac);
    c.rect(0., 29., r, 1., 0., 0xffffff22);
    for i in 0..3 {
        let x = 15. + 5. * i as f32;
        c.line(x, 19., x + 4., 11., 2.8, white);
    }
    for (x, t) in [
        (42., "Tide"),
        (89., "Search"),
        (152., "Files"),
        (205., "View"),
    ] {
        c.text(x, 14., 13., t, white);
    }
    let x = r - 248.;
    c.rect(x - 6., 8., 12., 12., 6., white);
    c.rect(x - 4.2, 9.8, 8.4, 8.4, 4.2, 0x213744ff);
    c.line(x + 4., 18., x + 8., 22., 1.9, white);
    if let Some(n) = battery {
        c.rect(r - 222., 9., 23., 12., 3., 0xffffff88);
        c.rect(r - 221., 10., 21., 10., 2., 0x0d2135ff);
        c.rect(
            r - 220.,
            11.,
            (19. * n as f32 / 100.).max(1.),
            8.,
            1.6,
            if n < 15 { 0xff7766ff } else { white },
        );
        c.rect(r - 198., 13., 1.6, 4., 0.8, white);
    }
    for (y, d) in [(8., 2.), (16., 10.)] {
        c.rect(r - 175., y, 18., 6., 3., white);
        c.rect(r - 175. + d, y + 1., 4., 4., 2., 0x14283aff);
    }
    c.text(r - 14. - c.measure(12.5, date), 14., 12.5, date, white);
}
#[test]
fn control_icon_opens_panel() {
    for w in [672, 1280, 1920] {
        assert_eq!(hit(w - 166, w), Item::Controls);
        assert_eq!(hit(w - 249, w), Item::Search);
    }
}
