//! Static backdrop refraction for the native new tab. Each lens samples only
//! the local wallpaper and keeps its raster until the layout changes.
use gtk::{
    gdk::prelude::{GdkContextExt, GdkPixbufExt},
    gdk_pixbuf::{Colorspace, Pixbuf},
    prelude::*,
};
use std::{cell::RefCell, sync::OnceLock};

// GdkPixbuf may copy a mutable image each time read_pixel_bytes is called.
// Keep one immutable buffer shared across all lenses, tabs and windows.
struct Wallpaper {
    data: glib::Bytes,
    width: i32,
    height: i32,
    stride: i32,
    alpha: bool,
}
fn wallpaper() -> &'static Wallpaper {
    static IMAGE: OnceLock<Wallpaper> = OnceLock::new();
    IMAGE.get_or_init(|| {
        let sky = Pixbuf::from_read(std::io::Cursor::new(include_bytes!(
            "../assets/moonrise.png"
        )))
        .expect("bundled wallpaper");
        Wallpaper {
            data: sky.read_pixel_bytes(),
            width: sky.width(),
            height: sky.height(),
            stride: sky.rowstride(),
            alpha: sky.has_alpha(),
        }
    })
}

pub fn prepare() {
    // Decode alongside GTK startup. A tab can still initialize this synchronously.
    let _ = std::thread::Builder::new()
        .name("wallpaper".into())
        .spawn(wallpaper);
}

thread_local! {
    static SURFACE: Option<gtk::cairo::Surface> = SKY.with(|src|src.create_surface(1,None::<&gtk::gdk::Window>));
    static SKY: Pixbuf = {
        let w=wallpaper();
        Pixbuf::from_bytes(&w.data,Colorspace::Rgb,w.alpha,8,w.width,w.height,w.stride)
    };
}

#[derive(Clone, Copy, PartialEq)]
struct Crop {
    scale: f64,
    x: f64,
    y: f64,
}
fn crop(src: &Pixbuf, w: i32, h: i32) -> Crop {
    let (sw, sh) = (src.width() as f64, src.height() as f64);
    let scale = (w as f64 / sw).max(h as f64 / sh);
    Crop {
        scale,
        x: (w as f64 - sw * scale) * 0.68,
        y: (h as f64 - sh * scale) * 0.43,
    }
}

pub fn background(home: &gtk::Box) {
    let src = SKY.with(Clone::clone);
    home.connect_draw(move |area, cr| {
        let c = crop(&src, area.allocated_width(), area.allocated_height());
        let _ = cr.save();
        cr.translate(c.x, c.y);
        cr.scale(c.scale, c.scale);
        SURFACE.with(|surf| {
            if let Some(surface) = surf {
                let _ = cr.set_source_surface(surface, 0., 0.);
            } else {
                cr.set_source_pixbuf(&src, 0., 0.)
            }
        });
        let _ = cr.paint();
        let _ = cr.restore();
        glib::Propagation::Proceed
    });
}

// Treat the lens as a capsule. The refraction gradient is strongest just
// inside its edge. Sample a small Gaussian kernel to soften the transmitted sky.
fn render(src: &Pixbuf, c: Crop, x: i32, y: i32, w: i32, h: i32) -> Pixbuf {
    let bytes = &wallpaper().data;
    let stride = src.rowstride() as usize;
    let channels = src.n_channels() as usize;
    let mut dst = Vec::with_capacity((w * h * 4) as usize);
    let r = (h.min(w) as f64) * 0.5;
    let radius = (2.7 / c.scale).round().max(1.) as i32;
    for j in 0..h {
        for i in 0..w {
            let px = i as f64 + 0.5;
            let py = j as f64 + 0.5;
            let dx = px - px.clamp(r, w as f64 - r);
            let dy = py - py.clamp(r, h as f64 - r);
            let d = dx.hypot(dy);
            let inset = r - d;
            if inset < 0. {
                dst.extend([0; 4]);
                continue;
            }
            let edge = (1. - inset / 9.).max(0.).powi(2);
            let bend = edge * 13. / r;
            let sx = ((x as f64 + px - dx * bend - c.x) / c.scale) as i32;
            let sy = ((y as f64 + py - dy * bend - c.y) / c.scale) as i32;
            let mut rgb = [0u32; 3];
            for v in -1i32..=1 {
                for u in -1i32..=1 {
                    let col = (sx + u * radius).clamp(0, src.width() - 1) as usize;
                    let row = (sy + v * radius).clamp(0, src.height() - 1) as usize;
                    let offset = row * stride + col * channels;
                    let weight = (2 - u.unsigned_abs()) * (2 - v.unsigned_abs());
                    for k in 0..3 {
                        rgb[k] += bytes[offset + k] as u32 * weight;
                    }
                }
            }
            let rim = (-0.55 * dx - 0.83 * dy) / r;
            let highlight = (1.4 - inset).clamp(0., 1.) * (0.15 + 0.43 * rim.abs().powi(3));
            let sheen = 0.075 + 0.08 * (1. - py / h as f64) + edge * 0.12 * rim.max(0.);
            for (k, color) in rgb.into_iter().enumerate() {
                let transmitted = color as f64 / 16. * 0.83 + sheen * [212., 219., 245.][k];
                dst.push((transmitted + (255. - transmitted) * highlight) as u8);
            }
            dst.push((255. * (inset + 0.3).min(1.)) as u8);
        }
    }
    Pixbuf::from_mut_slice(dst, Colorspace::Rgb, true, 8, w, h, w * 4)
}

pub fn lens(home: &gtk::Box, widget: &impl IsA<gtk::Widget>) {
    let source = SKY.with(Clone::clone);
    let home = home.downgrade();
    let cache = RefCell::new(None::<(_, Pixbuf)>);
    widget.connect_draw(move |widget, cr| {
        let Some(home) = home.upgrade() else {
            return glib::Propagation::Proceed;
        };
        let Some((x, y)) = widget.translate_coordinates(&home, 0, 0) else {
            return glib::Propagation::Proceed;
        };
        let (w, h) = (widget.allocated_width(), widget.allocated_height());
        let c = crop(&source, home.allocated_width(), home.allocated_height());
        let key = (c, x, y, w, h);
        let mut cached = cache.borrow_mut();
        if cached.as_ref().is_none_or(|(k, _)| *k != key) {
            *cached = Some((key, render(&source, c, x, y, w, h)));
        }
        let _ = cr.save();
        cr.set_source_pixbuf(&cached.as_ref().unwrap().1, 0., 0.);
        let _ = cr.paint();
        let _ = cr.restore();
        glib::Propagation::Proceed
    });
}
