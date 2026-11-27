//! Zero-dependency terminal pixel graphics transport (Kitty Graphics Protocol & iTerm2).
//!
//! For Kitty / Ghostty / WezTerm: splits the keyboard viewport into a fixed
//! grid of non-overlapping cell-aligned tiles (`TILE_COLS x TILE_ROWS`). Each
//! tile owns a permanent `(image_id, placement_id = 1)` slot, so pressing a key
//! transmits ONLY the 1–2 affected tiles (~20–35 KB) with zero flicker, zero
//! overlap artifacts, and 60fps smooth spring animation.
//!
//! For iTerm2 (`OSC 1337`): encodes a valid zero-dependency PNG (uncompressed
//! DEFLATE stored blocks + CRC32 + Adler32) and places it inline.

use std::io::{self, Write};
use std::time::{Duration, Instant};

use ratatui::layout::Rect;

use crate::raster::KeyboardCanvas;

/// Fixed non-overlapping tile grid dimensions in terminal cells.
const TILE_COLS: u16 = 12;
const TILE_ROWS: u16 = 4;

/// Base image ID for Kitty tiles (avoids colliding with probe ID 31).
const TILE_ID_BASE: u32 = 100;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GraphicsProto {
    None,
    Kitty,
    ITerm2,
}

impl GraphicsProto {
    pub fn badge(self) -> &'static str {
        match self {
            GraphicsProto::Kitty => "PIXEL·KITTY",
            GraphicsProto::ITerm2 => "PIXEL·ITERM",
            GraphicsProto::None => "UNICODE",
        }
    }
}

/// Detect likely graphics support from environment variables before the async
/// Kitty probe finishes.
pub fn detect_from_env() -> GraphicsProto {
    if std::env::var_os("KITTY_WINDOW_ID").is_some()
        || std::env::var_os("GHOSTTY_RESOURCES_DIR").is_some()
    {
        return GraphicsProto::Kitty;
    }
    if let Ok(prog) = std::env::var("TERM_PROGRAM") {
        let p = prog.to_ascii_lowercase();
        if p.contains("ghostty") || p.contains("kitty") || p.contains("wezterm") {
            return GraphicsProto::Kitty;
        }
        if p.contains("iterm") {
            return GraphicsProto::ITerm2;
        }
    }
    if let Ok(term) = std::env::var("TERM") {
        let t = term.to_ascii_lowercase();
        if t.contains("kitty") || t.contains("ghostty") {
            return GraphicsProto::Kitty;
        }
    }
    GraphicsProto::None
}

/// Query exact terminal cell pixel dimensions via `TIOCGWINSZ` (falls back to 10x20).
pub fn cell_pixel_size() -> (u16, u16) {
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    let ret = unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut ws) };
    if ret == 0 && ws.ws_col > 0 && ws.ws_row > 0 && ws.ws_xpixel > 0 && ws.ws_ypixel > 0 {
        let cw = (ws.ws_xpixel / ws.ws_col).clamp(6, 32);
        let ch = (ws.ws_ypixel / ws.ws_row).clamp(12, 64);
        (cw, ch)
    } else {
        (10, 20)
    }
}

pub struct GraphicsPresenter {
    last_iterm_flush: Instant,
    scratch_tile: Vec<u8>,
    scratch_b64: String,
    scratch_out: Vec<u8>,
}

impl GraphicsPresenter {
    pub fn new() -> Self {
        Self {
            last_iterm_flush: Instant::now() - Duration::from_secs(1),
            scratch_tile: Vec::with_capacity(128 * 128 * 3),
            scratch_b64: String::with_capacity(64 * 1024),
            scratch_out: Vec::with_capacity(64 * 1024),
        }
    }

    /// Clear all active Kitty graphics placements from the terminal.
    pub fn clear_all(&mut self, proto: GraphicsProto, out: &mut impl Write) -> io::Result<()> {
        if proto == GraphicsProto::Kitty {
            out.write_all(b"\x1b_Ga=d,d=A,q=2\x1b\\")?;
            out.flush()?;
        }
        Ok(())
    }

    /// Present dirty pixel rectangles of `canvas` at terminal viewport `viewport`.
    pub fn present(
        &mut self,
        proto: GraphicsProto,
        canvas: &KeyboardCanvas,
        viewport: Rect,
        dirty_rects: &[(usize, usize, usize, usize)],
        out: &mut impl Write,
    ) -> io::Result<()> {
        if dirty_rects.is_empty() || viewport.width == 0 || viewport.height == 0 {
            return Ok(());
        }
        match proto {
            GraphicsProto::Kitty => self.present_kitty_tiles(canvas, viewport, dirty_rects, out),
            GraphicsProto::ITerm2 => self.present_iterm2(canvas, viewport, out),
            GraphicsProto::None => Ok(()),
        }
    }

    fn present_kitty_tiles(
        &mut self,
        canvas: &KeyboardCanvas,
        viewport: Rect,
        dirty_rects: &[(usize, usize, usize, usize)],
        out: &mut impl Write,
    ) -> io::Result<()> {
        let grid_cols = viewport.width.div_ceil(TILE_COLS) as usize;
        let grid_rows = viewport.height.div_ceil(TILE_ROWS) as usize;
        let mut dirty_tiles = vec![false; grid_cols * grid_rows];

        let tile_w_px = usize::from(TILE_COLS) * canvas.tile_px_w;
        let tile_h_px = usize::from(TILE_ROWS) * canvas.tile_px_h;

        for &(dx, dy, dw, dh) in dirty_rects {
            if dw == 0 || dh == 0 {
                continue;
            }
            let tx0 = (dx / tile_w_px).min(grid_cols.saturating_sub(1));
            let ty0 = (dy / tile_h_px).min(grid_rows.saturating_sub(1));
            let tx1 = ((dx + dw - 1) / tile_w_px).min(grid_cols.saturating_sub(1));
            let ty1 = ((dy + dh - 1) / tile_h_px).min(grid_rows.saturating_sub(1));
            for ty in ty0..=ty1 {
                for tx in tx0..=tx1 {
                    dirty_tiles[ty * grid_cols + tx] = true;
                }
            }
        }

        self.scratch_out.clear();
        // Synchronized update keeps multi-tile redraws completely tear-free.
        self.scratch_out.extend_from_slice(b"\x1b[?2026h");

        for ty in 0..grid_rows {
            for tx in 0..grid_cols {
                let tile_idx = ty * grid_cols + tx;
                if !dirty_tiles[tile_idx] {
                    continue;
                }
                let cell_x = (tx as u16) * TILE_COLS;
                let cell_y = (ty as u16) * TILE_ROWS;
                let cell_w = TILE_COLS.min(viewport.width.saturating_sub(cell_x));
                let cell_h = TILE_ROWS.min(viewport.height.saturating_sub(cell_y));
                let px_x = usize::from(cell_x) * canvas.tile_px_w;
                let px_y = usize::from(cell_y) * canvas.tile_px_h;
                let px_w = usize::from(cell_w) * canvas.tile_px_w;
                let px_h = usize::from(cell_h) * canvas.tile_px_h;

                // Extract contiguous RGB24 pixels for this tile.
                self.scratch_tile.clear();
                self.scratch_tile.reserve(px_w * px_h * 3);
                for row in px_y..(px_y + px_h) {
                    let start = (row * canvas.width + px_x) * 3;
                    self.scratch_tile
                        .extend_from_slice(&canvas.rgb[start..start + px_w * 3]);
                }

                // Move cursor to tile's top-left cell (1-indexed ANSI CUP).
                let term_row = viewport.y + cell_y + 1;
                let term_col = viewport.x + cell_x + 1;
                let _ = write!(self.scratch_out, "\x1b[{term_row};{term_col}H");

                base64_encode(&self.scratch_tile, &mut self.scratch_b64);
                let img_id = TILE_ID_BASE + tile_idx as u32;
                let bytes = self.scratch_b64.as_bytes();
                const CHUNK: usize = 4096;

                let mut offset = 0usize;
                let mut first = true;
                while offset < bytes.len() {
                    let end = (offset + CHUNK).min(bytes.len());
                    let more = if end < bytes.len() { 1 } else { 0 };
                    if first {
                        let _ = write!(
                            self.scratch_out,
                            "\x1b_Ga=T,f=24,t=d,i={img_id},p=1,s={px_w},v={px_h},c={cell_w},r={cell_h},C=1,q=2,m={more};"
                        );
                        first = false;
                    } else {
                        let _ = write!(self.scratch_out, "\x1b_Gm={more},q=2;");
                    }
                    self.scratch_out.extend_from_slice(&bytes[offset..end]);
                    self.scratch_out.extend_from_slice(b"\x1b\\");
                    offset = end;
                }
            }
        }

        self.scratch_out.extend_from_slice(b"\x1b[?2026l");
        out.write_all(&self.scratch_out)?;
        out.flush()
    }

    fn present_iterm2(
        &mut self,
        canvas: &KeyboardCanvas,
        viewport: Rect,
        out: &mut impl Write,
    ) -> io::Result<()> {
        // Rate-limit full-frame PNG updates in iTerm2 to ~25fps to keep PTY snappy.
        if self.last_iterm_flush.elapsed() < Duration::from_millis(38) {
            return Ok(());
        }
        self.last_iterm_flush = Instant::now();

        let png = encode_png_rgb24(&canvas.rgb, canvas.width as u32, canvas.height as u32);
        base64_encode(&png, &mut self.scratch_b64);

        self.scratch_out.clear();
        let _ = write!(
            self.scratch_out,
            "\x1b[{};{}H\x1b]1337;File=inline=1;width={};height={};preserveAspectRatio=0:{}\x07",
            viewport.y + 1,
            viewport.x + 1,
            viewport.width,
            viewport.height,
            self.scratch_b64
        );
        out.write_all(&self.scratch_out)?;
        out.flush()
    }
}

// ---------------------------------------------------------------- pure-Rust Base64 & PNG

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(input: &[u8], out: &mut String) {
    out.clear();
    out.reserve(input.len().div_ceil(3) * 4);
    let mut chunks = input.chunks_exact(3);
    for c in &mut chunks {
        let n = (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2]);
        out.push(B64[((n >> 18) & 63) as usize] as char);
        out.push(B64[((n >> 12) & 63) as usize] as char);
        out.push(B64[((n >> 6) & 63) as usize] as char);
        out.push(B64[(n & 63) as usize] as char);
    }
    let rem = chunks.remainder();
    match rem.len() {
        1 => {
            let n = u32::from(rem[0]) << 16;
            out.push(B64[((n >> 18) & 63) as usize] as char);
            out.push(B64[((n >> 12) & 63) as usize] as char);
            out.push('=');
            out.push('=');
        }
        2 => {
            let n = (u32::from(rem[0]) << 16) | (u32::from(rem[1]) << 8);
            out.push(B64[((n >> 18) & 63) as usize] as char);
            out.push(B64[((n >> 12) & 63) as usize] as char);
            out.push(B64[((n >> 6) & 63) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
}

/// Minimal valid RGB24 PNG encoder using uncompressed zlib stored blocks.
pub fn encode_png_rgb24(rgb: &[u8], width: u32, height: u32) -> Vec<u8> {
    let row_bytes = width as usize * 3;
    let raw_len = (row_bytes + 1) * height as usize;

    // Build filtered scanlines (filter type 0 = None).
    let mut raw = Vec::with_capacity(raw_len);
    for y in 0..height as usize {
        raw.push(0);
        let start = y * row_bytes;
        raw.extend_from_slice(&rgb[start..start + row_bytes]);
    }

    // Wrap in zlib stream with uncompressed DEFLATE stored blocks (max 65535 bytes each).
    let mut zlib = Vec::with_capacity(raw.len() + (raw.len() / 65535 + 1) * 5 + 6);
    zlib.push(0x78); // CMF: deflate, 32K window
    zlib.push(0x01); // FLG: no dict, check bits
    let mut off = 0usize;
    while off < raw.len() {
        let len = (raw.len() - off).min(65535);
        let is_final = if off + len >= raw.len() { 1u8 } else { 0u8 };
        zlib.push(is_final);
        let l = len as u16;
        zlib.extend_from_slice(&l.to_le_bytes());
        zlib.extend_from_slice(&(!l).to_le_bytes());
        zlib.extend_from_slice(&raw[off..off + len]);
        off += len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit RGB
    write_png_chunk(&mut png, b"IHDR", &ihdr);
    write_png_chunk(&mut png, b"IDAT", &zlib);
    write_png_chunk(&mut png, b"IEND", &[]);
    png
}

fn write_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_and_png_encoding_produce_valid_headers() {
        let mut s = String::new();
        base64_encode(b"keycap", &mut s);
        assert_eq!(s, "a2V5Y2Fw");

        let png = encode_png_rgb24(&[255, 0, 128, 10, 20, 30, 0, 255, 0, 40, 50, 60], 2, 2);
        assert_eq!(&png[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
    }
}
