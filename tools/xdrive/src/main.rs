//! `xdrive`: screenshots, clicks, drags and keys on an X11 display.
//!
//! Made for running another editor under Wine in its own Xephyr display
//! (`DISPLAY=:5`) and working it from a script, while `openmodx relay`
//! records what it says to the MODX. On Wayland, made-up input doesn't
//! reach XWayland windows and screenshots can come back empty; inside
//! Xephyr both work. Input goes through the XTEST extension, screenshots
//! through GetImage on the root window. Pure Rust: it talks the X protocol
//! itself, with no X libraries or tools installed.
//!
//! Coordinates are the root window's, or a window's own with `--window`.

use std::error::Error;
use std::fs::File;
use std::io::BufWriter;
use std::thread::sleep;
use std::time::Duration;

use clap::{Parser, Subcommand};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt as _, EventMask, ImageFormat,
    MapState, Window, BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, KEY_PRESS_EVENT, KEY_RELEASE_EVENT,
    MOTION_NOTIFY_EVENT,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Parser)]
#[command(about)]
struct Cli {
    /// Work in this window's coordinates: part of its title.
    #[arg(long, global = true)]
    window: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List the windows on the display that have a title.
    Windows,
    /// Save a screenshot as PNG: the window (with --window) or the screen.
    Shot {
        output: String,
        /// Only this part: x,y,width,height.
        #[arg(long)]
        crop: Option<String>,
    },
    /// Click at x y.
    Click {
        x: i16,
        y: i16,
        /// 1 left, 2 middle, 3 right.
        #[arg(long, default_value = "1")]
        button: u8,
        #[arg(long)]
        double: bool,
    },
    /// Press at x1 y1, move to x2 y2 in steps, release: for knobs and sliders.
    Drag {
        x1: i16,
        y1: i16,
        x2: i16,
        y2: i16,
        #[arg(long, default_value = "20")]
        steps: u32,
        #[arg(long, default_value = "1")]
        button: u8,
    },
    /// Turn the wheel at x y: positive is up.
    Scroll {
        x: i16,
        y: i16,
        #[arg(allow_negative_numbers = true)]
        clicks: i32,
    },
    /// Move the pointer to x y.
    Move { x: i16, y: i16 },
    /// Press keys: "Return", "Down", "ctrl+s", "a".
    Key { keys: Vec<String> },
    /// Type text.
    Type { text: String },
    /// Close the --window window the way a title bar's close button does
    /// (WM_DELETE_WINDOW). Only that window: refuses if the title matches
    /// more than one.
    Close,
    /// Move the --window window to x y on the screen. Wine doesn't notice a
    /// move made this way when there's no window manager, and goes on
    /// reading clicks against where the window was.
    Place { x: i16, y: i16 },
    /// Compare two screenshots of the same size: where they differ.
    Diff {
        a: String,
        b: String,
        /// Ignore differences up to this much per colour channel.
        #[arg(long, default_value = "16")]
        tolerance: u8,
    },
}

fn main() {
    if let Err(e) = run(Cli::parse()) {
        eprintln!("xdrive: {e}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    if let Command::Diff { a, b, tolerance } = &cli.command {
        return diff(a, b, *tolerance);
    }
    let x = X::connect()?;
    let origin = match &cli.window {
        Some(name) => {
            let w = x.find(name)?;
            (w.x, w.y)
        }
        None => (0, 0),
    };
    let at = |px: i16, py: i16| (px + origin.0, py + origin.1);

    match cli.command {
        Command::Windows => {
            for w in x.windows()? {
                println!(
                    "{:#010x}  {:>5},{:<5} {:>5}x{:<5} {}",
                    w.id, w.x, w.y, w.width, w.height, w.title
                );
            }
        }
        Command::Shot { output, crop } => {
            let (wx, wy, ww, wh) = match &cli.window {
                Some(name) => {
                    let w = x.find(name)?;
                    (w.x, w.y, w.width, w.height)
                }
                None => (0, 0, x.screen_width, x.screen_height),
            };
            let (cx, cy, cw, ch) = match crop {
                Some(c) => parse_rect(&c)?,
                None => (0, 0, ww, wh),
            };
            let (w, h, rgb) = x.capture(wx + cx, wy + cy, cw, ch)?;
            save_png(&output, w, h, &rgb)?;
            println!("{output}: {w}x{h}");
        }
        Command::Click {
            x: px,
            y: py,
            button,
            double,
        } => {
            let (rx, ry) = at(px, py);
            x.motion(rx, ry)?;
            for _ in 0..if double { 2 } else { 1 } {
                x.button(button, true)?;
                x.button(button, false)?;
            }
        }
        Command::Drag {
            x1,
            y1,
            x2,
            y2,
            steps,
            button,
        } => {
            let (ax, ay) = at(x1, y1);
            let (bx, by) = at(x2, y2);
            x.motion(ax, ay)?;
            x.button(button, true)?;
            let steps = steps.max(1) as i32;
            for i in 1..=steps {
                let px = ax as i32 + (bx as i32 - ax as i32) * i / steps;
                let py = ay as i32 + (by as i32 - ay as i32) * i / steps;
                x.motion(px as i16, py as i16)?;
                sleep(Duration::from_millis(15));
            }
            x.button(button, false)?;
        }
        Command::Scroll {
            x: px,
            y: py,
            clicks,
        } => {
            let (rx, ry) = at(px, py);
            x.motion(rx, ry)?;
            let button = if clicks >= 0 { 4 } else { 5 };
            for _ in 0..clicks.unsigned_abs() {
                x.button(button, true)?;
                x.button(button, false)?;
            }
        }
        Command::Close => {
            let name = cli.window.as_deref().ok_or("close needs --window")?;
            let w = x.find_one(name)?;
            x.close(w.id)?;
            println!("closed {:#010x} {}", w.id, w.title);
        }
        Command::Place { x: px, y: py } => {
            let name = cli.window.as_deref().ok_or("place needs --window")?;
            let w = x.find_one(name)?;
            x.conn
                .configure_window(w.id, &ConfigureWindowAux::new().x(px as i32).y(py as i32))?;
            x.sync()?;
        }
        Command::Move { x: px, y: py } => {
            let (rx, ry) = at(px, py);
            x.motion(rx, ry)?;
        }
        Command::Key { keys } => {
            for k in keys {
                x.combo(&k)?;
            }
        }
        Command::Type { text } => {
            for c in text.chars() {
                x.combo(&c.to_string())?;
            }
        }
        Command::Diff { .. } => unreachable!(),
    }
    Ok(())
}

struct Win {
    id: Window,
    title: String,
    x: i16,
    y: i16,
    width: u16,
    height: u16,
}

struct X {
    conn: RustConnection,
    root: Window,
    screen_width: u16,
    screen_height: u16,
}

impl X {
    fn connect() -> Result<X> {
        let (conn, n) = x11rb::connect(None).map_err(|e| {
            format!(
                "can't open the display (DISPLAY is {:?}): {e}",
                std::env::var("DISPLAY").ok()
            )
        })?;
        let screen = &conn.setup().roots[n];
        let (root, screen_width, screen_height) =
            (screen.root, screen.width_in_pixels, screen.height_in_pixels);
        conn.xtest_get_version(2, 2)?
            .reply()
            .map_err(|_| "the display has no XTEST extension")?;
        Ok(X {
            conn,
            root,
            screen_width,
            screen_height,
        })
    }

    /// Every viewable window with a title, with its place on the screen.
    fn windows(&self) -> Result<Vec<Win>> {
        let mut out = Vec::new();
        let mut stack = vec![self.root];
        while let Some(w) = stack.pop() {
            for child in self.conn.query_tree(w)?.reply()?.children {
                let attrs = self.conn.get_window_attributes(child)?.reply()?;
                if attrs.map_state != MapState::VIEWABLE {
                    continue;
                }
                stack.push(child);
                let title = self.title(child)?;
                if title.is_empty() {
                    continue;
                }
                let g = self.conn.get_geometry(child)?.reply()?;
                let t = self
                    .conn
                    .translate_coordinates(child, self.root, 0, 0)?
                    .reply()?;
                out.push(Win {
                    id: child,
                    title,
                    x: t.dst_x,
                    y: t.dst_y,
                    width: g.width,
                    height: g.height,
                });
            }
        }
        Ok(out)
    }

    fn title(&self, w: Window) -> Result<String> {
        let net_name = self.conn.intern_atom(true, b"_NET_WM_NAME")?.reply()?.atom;
        let utf8 = self.conn.intern_atom(true, b"UTF8_STRING")?.reply()?.atom;
        if net_name != 0 && utf8 != 0 {
            let p = self
                .conn
                .get_property(false, w, net_name, utf8, 0, 1024)?
                .reply()?;
            if !p.value.is_empty() {
                return Ok(String::from_utf8_lossy(&p.value).into_owned());
            }
        }
        let p = self
            .conn
            .get_property(false, w, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 1024)?
            .reply()?;
        Ok(String::from_utf8_lossy(&p.value).into_owned())
    }

    /// The largest window whose title contains `name`, ignoring case.
    fn find(&self, name: &str) -> Result<Win> {
        let n = name.to_lowercase();
        self.windows()?
            .into_iter()
            .filter(|w| w.title.to_lowercase().contains(&n))
            .max_by_key(|w| w.width as u32 * w.height as u32)
            .ok_or_else(|| format!("no window titled like \"{name}\"").into())
    }

    /// RGB pixels of part of the screen, clipped to it.
    fn capture(&self, x: i16, y: i16, w: u16, h: u16) -> Result<(u32, u32, Vec<u8>)> {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x as i32 + w as i32).min(self.screen_width as i32);
        let y1 = (y as i32 + h as i32).min(self.screen_height as i32);
        if x1 <= x0 as i32 || y1 <= y0 as i32 {
            return Err("that part is off the screen".into());
        }
        let (w, h) = ((x1 - x0 as i32) as u16, (y1 - y0 as i32) as u16);
        let img = self
            .conn
            .get_image(ImageFormat::Z_PIXMAP, self.root, x0, y0, w, h, !0)?
            .reply()?;
        let bpp = self
            .conn
            .setup()
            .pixmap_formats
            .iter()
            .find(|f| f.depth == img.depth)
            .map(|f| f.bits_per_pixel)
            .unwrap_or(0);
        if bpp != 32 {
            return Err(format!("only 24/32-bit displays are handled (this one is {bpp})").into());
        }
        let stride = img.data.len() / h as usize;
        let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
        for row in img.data.chunks(stride).take(h as usize) {
            for px in row.chunks(4).take(w as usize) {
                // Little-endian BGRX.
                rgb.extend_from_slice(&[px[2], px[1], px[0]]);
            }
        }
        Ok((w as u32, h as u32, rgb))
    }

    /// The one window whose title contains `name`, ignoring case.
    fn find_one(&self, name: &str) -> Result<Win> {
        let n = name.to_lowercase();
        let mut hits: Vec<Win> = self
            .windows()?
            .into_iter()
            .filter(|w| w.title.to_lowercase().contains(&n))
            .collect();
        match hits.len() {
            0 => Err(format!("no window titled like \"{name}\"").into()),
            1 => Ok(hits.remove(0)),
            _ => Err(format!(
                "\"{name}\" matches more than one window: {}",
                hits.iter()
                    .map(|w| w.title.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
            .into()),
        }
    }

    fn close(&self, w: Window) -> Result<()> {
        let protocols = self.conn.intern_atom(false, b"WM_PROTOCOLS")?.reply()?.atom;
        let delete = self
            .conn
            .intern_atom(false, b"WM_DELETE_WINDOW")?
            .reply()?
            .atom;
        let ev = ClientMessageEvent::new(32, w, protocols, [delete, 0, 0, 0, 0]);
        self.conn.send_event(false, w, EventMask::NO_EVENT, ev)?;
        self.sync()
    }

    fn sync(&self) -> Result<()> {
        self.conn.get_input_focus()?.reply()?;
        Ok(())
    }

    fn motion(&self, x: i16, y: i16) -> Result<()> {
        self.conn
            .xtest_fake_input(MOTION_NOTIFY_EVENT, 0, 0, self.root, x, y, 0)?;
        self.sync()?;
        sleep(Duration::from_millis(20));
        Ok(())
    }

    fn button(&self, button: u8, down: bool) -> Result<()> {
        let kind = if down {
            BUTTON_PRESS_EVENT
        } else {
            BUTTON_RELEASE_EVENT
        };
        self.conn
            .xtest_fake_input(kind, button, 0, self.root, 0, 0, 0)?;
        self.sync()?;
        sleep(Duration::from_millis(40));
        Ok(())
    }

    fn key(&self, keycode: u8, down: bool) -> Result<()> {
        let kind = if down {
            KEY_PRESS_EVENT
        } else {
            KEY_RELEASE_EVENT
        };
        self.conn
            .xtest_fake_input(kind, keycode, 0, self.root, 0, 0, 0)?;
        self.sync()?;
        sleep(Duration::from_millis(20));
        Ok(())
    }

    /// The keycode for a keysym, and whether it needs Shift.
    fn keycode(&self, keysym: u32) -> Result<(u8, bool)> {
        let setup = self.conn.setup();
        let (min, max) = (setup.min_keycode, setup.max_keycode);
        let map = self
            .conn
            .get_keyboard_mapping(min, max - min + 1)?
            .reply()?;
        let per = map.keysyms_per_keycode as usize;
        for (i, syms) in map.keysyms.chunks(per).enumerate() {
            if let Some(col) = syms.iter().take(2).position(|&s| s == keysym) {
                return Ok((min + i as u8, col == 1));
            }
        }
        Err(format!("no key gives keysym {keysym:#x} on this display").into())
    }

    /// "ctrl+shift+s", "Return", "a".
    fn combo(&self, spec: &str) -> Result<()> {
        let parts: Vec<&str> = if spec == "+" {
            vec!["+"]
        } else {
            spec.split('+').collect()
        };
        let (mods, key) = parts.split_at(parts.len() - 1);
        let mut held = Vec::new();
        for m in mods {
            let sym = match m.to_lowercase().as_str() {
                "ctrl" | "control" => 0xffe3,
                "shift" => 0xffe1,
                "alt" => 0xffe9,
                "super" => 0xffeb,
                other => return Err(format!("unknown modifier {other}").into()),
            };
            held.push(self.keycode(sym)?.0);
        }
        let (code, shift) = self.keycode(keysym(key[0])?)?;
        if shift {
            held.push(self.keycode(0xffe1)?.0);
        }
        for &k in &held {
            self.key(k, true)?;
        }
        self.key(code, true)?;
        self.key(code, false)?;
        for &k in held.iter().rev() {
            self.key(k, false)?;
        }
        Ok(())
    }
}

fn keysym(name: &str) -> Result<u32> {
    let named = match name {
        "Return" | "Enter" => 0xff0d,
        "Escape" | "Esc" => 0xff1b,
        "Tab" => 0xff09,
        "BackSpace" => 0xff08,
        "Delete" => 0xffff,
        "Home" => 0xff50,
        "Left" => 0xff51,
        "Up" => 0xff52,
        "Right" => 0xff53,
        "Down" => 0xff54,
        "Page_Up" | "PageUp" => 0xff55,
        "Page_Down" | "PageDown" => 0xff56,
        "End" => 0xff57,
        "space" | "Space" => 0x20,
        _ => 0,
    };
    if named != 0 {
        return Ok(named);
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        if (1..=12).contains(&n) {
            return Ok(0xffbe + n - 1);
        }
    }
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if (' '..='~').contains(&c) => Ok(c as u32),
        _ => Err(format!("unknown key {name}").into()),
    }
}

fn parse_rect(s: &str) -> Result<(i16, i16, u16, u16)> {
    let n: Vec<i32> = s
        .split(',')
        .map(|p| p.trim().parse::<i32>())
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| format!("a rectangle is x,y,width,height: {s}"))?;
    match n[..] {
        [x, y, w, h] if w > 0 && h > 0 => Ok((x as i16, y as i16, w as u16, h as u16)),
        _ => Err(format!("a rectangle is x,y,width,height: {s}").into()),
    }
}

fn save_png(path: &str, w: u32, h: u32, rgb: &[u8]) -> Result<()> {
    let mut enc = png::Encoder::new(BufWriter::new(File::create(path)?), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(rgb)?;
    Ok(())
}

/// Width, height and RGB pixels of a PNG.
fn load_png(path: &str) -> Result<(u32, u32, Vec<u8>)> {
    let mut dec = png::Decoder::new(File::open(path)?);
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf)?;
    let channels = info.color_type.samples();
    let rgb = buf[..info.buffer_size()]
        .chunks(channels)
        .flat_map(|p| match channels {
            1 | 2 => [p[0], p[0], p[0]],
            _ => [p[0], p[1], p[2]],
        })
        .collect();
    Ok((info.width, info.height, rgb))
}

/// Print the box around everything that changed between two screenshots.
fn diff(a: &str, b: &str, tolerance: u8) -> Result<()> {
    let (wa, ha, pa) = load_png(a)?;
    let (wb, hb, pb) = load_png(b)?;
    if (wa, ha) != (wb, hb) {
        return Err(format!("{a} is {wa}x{ha} and {b} is {wb}x{hb}").into());
    }
    let (mut x0, mut y0, mut x1, mut y1, mut n) = (u32::MAX, u32::MAX, 0, 0, 0u64);
    for (i, (p, q)) in pa.chunks(3).zip(pb.chunks(3)).enumerate() {
        if p.iter().zip(q).any(|(c, d)| c.abs_diff(*d) > tolerance) {
            let (x, y) = (i as u32 % wa, i as u32 / wa);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
            n += 1;
        }
    }
    if n == 0 {
        println!("same");
    } else {
        println!(
            "changed: {n} pixels in {x0},{y0},{},{}",
            x1 - x0 + 1,
            y1 - y0 + 1
        );
    }
    Ok(())
}
