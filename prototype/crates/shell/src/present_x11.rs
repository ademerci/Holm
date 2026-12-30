//! Linux presenter: the 32-bit visual winit chose for the transparent window, filled with
//! `PutImage`; the input region is an X Shape input rectangle (X11 and XWayland).
use x11rb::connection::Connection;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{self, ConnectionExt as _};
use x11rb::rust_connection::RustConnection;

pub struct Presenter {
    conn: RustConnection,
    window: u32,
    gc: u32,
    depth: u8,
    pub excluded: bool,
}

impl Presenter {
    pub fn new(window: u32) -> Result<Self, Box<dyn std::error::Error>> {
        let (conn, _) = x11rb::connect(None)?;
        let depth = conn.get_geometry(window)?.reply()?.depth;
        let gc = conn.generate_id()?;
        conn.create_gc(gc, window, &xproto::CreateGCAux::new())?;
        // X11 has no exclusion from capture (prototype.md A); nothing to check on Linux.
        Ok(Presenter { conn, window, gc, depth, excluded: false })
    }

    pub fn set_input_rect(&mut self, (x, y, w, h): (i32, i32, u32, u32)) -> bool {
        let rect = xproto::Rectangle { x: x as i16, y: y as i16, width: w as u16, height: h as u16 };
        let r = self.conn.shape_rectangles(shape::SO::SET, shape::SK::INPUT, xproto::ClipOrdering::UNSORTED, self.window, 0, 0, &[rect]);
        r.is_ok() && self.conn.flush().is_ok()
    }

    pub fn reassert_kinds(&self) {
        // winit sets the window level again; the dock type stays on the window.
    }

    /// Shows premultiplied `0xAARRGGBB` pixels, top row first (little-endian BGRA bytes).
    // shortcut: plain PutImage, not shared-memory images; switch to MIT-SHM before M2 measures.
    pub fn present(&mut self, pixels: &[u32], width: u32, height: u32) -> bool {
        let bytes: Vec<u8> = pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
        let r = self.conn.put_image(xproto::ImageFormat::Z_PIXMAP, self.window, self.gc, width as u16, height as u16, 0, 0, 0, self.depth, &bytes);
        r.is_ok() && self.conn.flush().is_ok()
    }

    /// Like `present`, but only the rectangles `(x, y, width, height)` changed: one PutImage each.
    pub fn present_rects(&mut self, pixels: &[u32], width: u32, _height: u32, rects: &[(u32, u32, u32, u32)]) -> bool {
        let sent = rects.iter().all(|&(x, y, w, h)| {
            let bytes: Vec<u8> = (y..y + h).flat_map(|row| &pixels[(row * width + x) as usize..][..w as usize]).flat_map(|p| p.to_le_bytes()).collect();
            let r = self.conn.put_image(xproto::ImageFormat::Z_PIXMAP, self.window, self.gc, w as u16, h as u16, x as i16, y as i16, 0, self.depth, &bytes);
            r.is_ok()
        });
        sent && self.conn.flush().is_ok()
    }

    pub fn backend(&self) -> &'static str {
        if self.depth == 32 { "x11-argb32" } else { "x11-no-alpha-visual" }
    }
}
