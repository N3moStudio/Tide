#![cfg_attr(windows, windows_subsystem = "windows")]
mod art;
mod bar;
mod controls;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod device;
mod dock;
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
    for (i, p) in desktop.pix.data_mut().chunks_exact_mut(4).enumerate() {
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
    window(sw, bar::H, 0, 0, &|c| {
        bar::draw(c, sw, "Sun Dec 20   5:41 PM", Some(82))
    });
    window(
        dock::W,
        dock::H,
        (sw - dock::W) / 2,
        sh - dock::H - 3,
        &|c| {
            dock::base(c);
            dock::draw(c, None, 0., &[true, false, true])
        },
    );
    if std::env::args().any(|x| x == "--search") {
        let mut s = search::Search::new();
        s.reset();
        window(search::W, search::H, (sw - search::W) / 2, 120, &|c| {
            s.draw(c)
        });
    } else {
        window(controls::W, controls::H, sw - controls::W - 8, 36, &|c| {
            controls::draw(
                c,
                &controls::State {
                    volume: 68,
                    brightness: 64,
                    brightness_available: true,
                    ..Default::default()
                },
                None,
            )
        });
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
            .chunks_exact(4)
            .all(|p| p[..3].iter().all(|&v| v <= p[3])));
        assert!(c.pix.data().chunks_exact(4).any(|p| p[3] > 150));
    }
    #[test]
    fn desktop_surfaces_at_laptop_scaling() {
        for scale in [1., 1.25, 1.5, 2.] {
            let mut c = Canvas::new(dock::W, dock::H, scale, 384, 765, 1440, 900);
            dock::base(&mut c);
            let background = c.pix.clone();
            for x in [90., 347., 578.] {
                c.pix.data_mut().copy_from_slice(background.data());
                dock::draw(&mut c, Some(x), 1., &[true; 10]);
                verify(&c);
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
