#![cfg_attr(windows, windows_subsystem = "windows")]
mod art;
mod bar;
mod controls;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod device;
mod dock;
#[cfg_attr(not(windows), allow(dead_code))]
mod prefs;
#[cfg_attr(not(windows), allow(dead_code))]
mod reveal;
mod search;
mod wall;
#[cfg(windows)]
fn main() {
    desktop::run()
}

// Render through the same Rust drawing code as the Windows executable.
#[cfg(not(windows))]
fn main() {
    use art::Canvas;
    let sw = 1440;
    let sh = 900;
    let mut desktop = Canvas::new(sw, sh, 1., 0, 0, sw, sh);
    for (i, p) in desktop
        .pix
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let rgb = art::wallpaper(
            (i % sw as usize) as f32,
            (i / sw as usize) as f32,
            sw as f32,
            sh as f32,
        );
        p[..3].copy_from_slice(&rgb);
        p[3] = 255;
    }
    let mut window = |w, h, x, y, f: &dyn Fn(&mut Canvas)| {
        let mut canvas = Canvas::new(w, h, 1., x, y, sw, sh);
        f(&mut canvas);
        desktop.pix.draw_pixmap(
            x,
            y,
            canvas.pix.as_ref(),
            &Default::default(),
            tiny_skia::Transform::identity(),
            None,
        );
    };
    use reveal::Edge;
    let has = |flag: &str| std::env::args().any(|s| s == flag);
    window(bar::LEFT, bar::H, 8, 8, &bar::left);
    window(bar::RIGHT, bar::H, sw - bar::RIGHT - 8, 8, &|c| {
        bar::right(c, "7:23 PM", Some(78))
    });
    let active = if has("--windows") {
        Some(Edge::Left)
    } else if has("--controls") || has("--search") || has("--clean") {
        None
    } else {
        Some(Edge::Bottom)
    };
    let settings = prefs::Preferences {
        bottom: !has("--hide-bottom"),
        left: !has("--hide-left"),
        ..Default::default()
    };
    for edge in [Edge::Left, Edge::Bottom] {
        if Some(edge) == active {
            let mut switch = dock::sample(edge == Edge::Left, sw, sh);
            if has("--group") {
                switch.click(80, 36);
            }
            let (w, h) = switch.size();
            let (x, y) = edge.at(sw, sh, (w, h));
            window(w, h, x, y, &|c| switch.draw(c));
        } else if settings.line(edge, true, false) {
            let (w, h) = edge.grip();
            let (x, y) = edge.at(sw, sh, (w, h));
            window(w, h, x, y, &|c| bar::grip(c, edge == Edge::Left, true));
        }
    }
    if has("--search") {
        let mut s = search::Search::new();
        s.reset();
        window(
            search::W,
            search::H,
            (sw - search::W) / 2,
            (sh - search::H) / 3,
            &|c| s.draw(c),
        );
    } else if has("--controls") {
        window(
            controls::W,
            controls::H,
            sw - controls::W - 6,
            bar::H + 6,
            &|c| {
                controls::draw(
                    c,
                    &controls::State {
                        volume: 62,
                        brightness: 89,
                        brightness_available: true,
                        playing: true,
                        title: "Sunset Lover".into(),
                        artist: "Petit Biscuit".into(),
                        ..Default::default()
                    },
                    None,
                )
            },
        );
    }
    desktop.pix.save_png("Tide-preview.png").unwrap();
    if std::env::args().any(|x| x == "--wallpaper") {
        std::fs::write("Tide.bmp", wall::bmp(2560, 1600)).unwrap();
    }
}

#[cfg(test)]
mod integration {
    use super::*;
    use art::Canvas;
    fn verify(c: &Canvas) {
        assert!(c
            .pix
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[..3].iter().all(|&v| v <= p[3])));
        assert!(c.pix.data().as_chunks::<4>().0.iter().any(|p| p[3] > 150));
    }
    #[test]
    fn desktop_surfaces_at_laptop_scaling() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            for side in [true, false] {
                let mut switch = dock::sample(side, 1440, 900);
                let (w, h) = switch.size();
                let mut c = Canvas::new(w, h, scale, 0, 0, 1440, 900);
                switch.hover(80, 36);
                switch.draw(&mut c);
                verify(&c);
                if !side {
                    assert_eq!(switch.click(80, 36), dock::Outcome::Redraw);
                    let mut c = Canvas::new(w, h, scale, 0, 0, 1440, 900);
                    switch.draw(&mut c);
                    verify(&c);
                }
            }
            let mut p = Canvas::new(controls::W, controls::H, scale, 1104, 36, 1440, 900);
            controls::draw(
                &mut p,
                &controls::State {
                    brightness_available: true,
                    brightness: 75,
                    volume: 22,
                    ..Default::default()
                },
                Some(controls::Action::Play),
            );
            verify(&p);
            let mut s = Canvas::new(search::W, search::H, scale, 436, 168, 1440, 900);
            let mut index = search::Search::new();
            index.input('s');
            index.draw(&mut s);
            verify(&s);
        }
    }
}
