// bboxy450-singularity · Keep credit attached.
// https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
//! Swarm Room. The host supplies observations as a data segment, never executable text.
#![no_std]
use bboxy450_servitor::{RawInput, input, key, rect, text};

bboxy450_servitor::meta!(
    r#"{"title":"Swarm Room","w":720,"h":480,"job":"Explore swarm activity with Boxy","watch":"Choose a seat, hold a reading and compare","dismiss":"Close or dock the player"}"#
);
const BG: u32 = 0x101625;
const PANEL: u32 = 0x1b2539;
const INK: u32 = 0xecf3ff;
const SOFT: u32 = 0xa5b8d3;
const BLUE: u32 = 0x70bcff;
const MINT: u32 = 0x6aecd2;
const GOLD: u32 = 0xffcd78;
type Row = [u8; 256];
const EMPTY: Row = [0; 256];
const FOX: &[u8] = include_bytes!(env!("ROOM_FOX"));
#[used]
#[unsafe(no_mangle)]
static mut READING: [Row; 13] = {
    let mut data = [[46; 256]; 13];
    let mut i = 0;
    while i < 16 {
        data[0][i] = b"BBOXY-ROOM-V1!!!"[i];
        i += 1;
    }
    data
};

#[repr(C)]
#[derive(Copy, Clone)]
struct Room {
    selected: [u8; 46],
    held: Row,
    held_at: [u8; 22],
    page: u32,
    quiet: u32,
    last: u32,
    still: u32,
    lesson: u32,
}
static mut ROOM: Room = Room {
    selected: [0; 46],
    held: EMPTY,
    held_at: [0; 22],
    page: 0,
    quiet: 0,
    last: 0,
    still: 0,
    lesson: 0,
};
bboxy450_servitor::state!(ROOM);

fn label(bytes: &[u8]) -> &str {
    let n = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    core::str::from_utf8(&bytes[..n]).unwrap_or("?")
}

fn line(x: f32, y: f32, width: f32, s: &str, size: f32, color: u32) {
    let cap = (width / (6. * size)) as usize;
    if s.len() <= cap {
        text(x, y, s, size, color)
    } else if cap > 3 {
        text(x, y, s.get(..cap - 3).unwrap_or("?"), size, color);
        text(x + (cap - 3) as f32 * 6. * size, y, "...", size, color);
    }
}

fn fox(x: f32, y: f32, w: f32, blink: bool) {
    // The project portrait, sampled from lab/web/bboxy.png in the Make target.
    let d = w / 64.;
    for (n, p) in FOX.chunks_exact(4).enumerate() {
        let (u, v) = (n % 64, n / 64);
        let closed = blink
            && (((20..30).contains(&u) && (26..33).contains(&v))
                || ((39..48).contains(&u) && (30..37).contains(&v)));
        let color = if closed {
            if v == 29 || v == 34 {
                0x132541
            } else {
                0x2664ae
            }
        } else {
            u32::from_be_bytes([0, p[0], p[1], p[2]])
        };
        rect(
            x + u as f32 * d,
            y + v as f32 * d,
            d + 0.05,
            d + 0.05,
            color,
            p[3] as f32 / 255.,
        );
    }
}

fn tap(i: &RawInput, x: f32, y: f32, w: f32, h: f32) -> bool {
    i.tap != 0 && i.x >= x && i.x < x + w && i.y >= y && i.y < y + h
}

fn detail(row: &Row, x: f32, y: f32, w: f32, tag: &str, color: u32, stamp: &str) {
    rect(x, y, w, 130., PANEL, 1.);
    rect(x, y, 3., 130., color, 1.);
    line(x + 12., y + 11., 61., tag, 1.3, color);
    line(x + 77., y + 11., w - 84., stamp, 1.15, SOFT);
    line(x + 12., y + 32., w - 24., label(&row[46..76]), 1.7, INK);
    line(x + 12., y + 54., w - 24., label(&row[92..168]), 1.3, INK);
    line(x + 12., y + 76., w - 24., label(&row[168..208]), 1.25, SOFT);
    line(x + 12., y + 97., w - 24., label(&row[208..255]), 1.25, MINT);
    line(x + 12., y + 114., w - 24., label(&row[76..92]), 1.1, color);
}

// The rehearsal is a read-only lens over voice.py's trace. Never replace the live pin.
fn lesson(room: &mut Room, i: &RawInput, w: f32, h: f32, k: u8, blink: bool) {
    let trace = include_bytes!(env!("ROOM_REPLAY"));
    let count = trace.len() / 320;
    let bottom = h - 52.;
    let back = tap(i, 14., bottom, w * 0.3, 38.) || k == b'p';
    let next = tap(i, w * 0.34, bottom, w * 0.32, 38.) || k == b'n';
    if back {
        room.lesson = room.lesson.saturating_sub(1).max(1);
    }
    if next {
        room.lesson = room.lesson % count as u32 + 1;
    }
    let at = (room.lesson as usize - 1) % count * 320;
    let part = |n: usize| label(&trace[at + n * 64..at + (n + 1) * 64]);
    let x = 20.;
    let width = w - 40.;
    fox(x, 16., 64., blink);
    line(100., 25., w - 116., "Voice rehearsal", 1.9, INK);
    line(100., 53., w - 116., part(1), 1.25, MINT);
    for n in 0..count {
        let step = width / count as f32;
        rect(
            x + step * n as f32,
            94.,
            step - 3.,
            3.,
            if n + 1 == room.lesson as usize {
                MINT
            } else {
                PANEL
            },
            1.,
        );
    }
    line(x, 118., width, part(0), 1.65, INK);
    for n in 0..2 {
        let left = x + n as f32 * (width * 0.5);
        let color = if n == 0 { BLUE } else { GOLD };
        rect(left, 150., width * 0.5 - 4., 64., PANEL, 1.);
        line(
            left + 10.,
            163.,
            width * 0.5 - 20.,
            part(2 + n),
            1.35,
            color,
        );
        let size = if part(2 + n).ends_with('4') {
            176.
        } else if part(2 + n).ends_with('6') {
            240.
        } else {
            0.
        };
        rect(
            left + 10.,
            190.,
            (width * 0.5 - 26.) * size / 240.,
            7.,
            color,
            1.,
        );
    }
    let spoken = part(4);
    let cap = ((width / 7.8) as usize).min(spoken.len());
    let len = if cap == spoken.len() {
        cap
    } else {
        spoken[..cap].rfind(' ').unwrap_or(cap)
    };
    line(x, 237., width, &spoken[..len], 1.3, SOFT);
    line(x, 255., width, spoken[len..].trim_start(), 1.3, SOFT);
    if bottom > 308. {
        line(
            x,
            290.,
            width,
            "Scripted example / microphone off",
            1.2,
            BLUE,
        );
    }
    for (n, s) in ["Back", "Next", "Swarm"].iter().enumerate() {
        let bx = 14. + n as f32 * ((w - 28.) / 3.);
        rect(
            bx,
            bottom,
            (w - 28.) / 3. - 4.,
            38.,
            if n == 1 { MINT } else { PANEL },
            1.,
        );
        text(
            bx + 14.,
            bottom + 13.,
            s,
            1.5,
            if n == 1 { BG } else { INK },
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn frame(_dt: f32) {
    let room = unsafe { &mut *core::ptr::addr_of_mut!(ROOM) };
    let data = unsafe { &*core::ptr::addr_of!(READING) };
    let head = &data[0];
    let count = if head[16] <= 12 { head[16] as usize } else { 0 };
    let mut i = input();
    let w = if i.w > 0. { i.w } else { 720. };
    let h = if i.h > 0. { i.h } else { 480. };
    rect(0., 0., w, h, BG, 1.);
    if w < 300. || h < 360. {
        line(12., 14., w - 24., "Zoom to explore the swarm", 1.4, INK);
        return;
    }
    let wide = w >= 600.;
    let pad = 14.;
    let mut pressed = 0;
    for ch in [b'h', b'f', b'q', b'm', b'n', b'p'] {
        if key(ch as u32) {
            pressed = ch as u32;
        }
    }
    let k = if room.last == pressed {
        0
    } else {
        pressed as u8
    };
    room.last = pressed;
    let button = (w - 2. * pad) / 4.;
    let by = h - 46.;

    let blink = room.still == 0 && i.t % 5.3 > 5.15;
    if tap(&i, pad, 12., 56., 56.) {
        room.lesson = if room.lesson == 0 { 1 } else { 0 };
    }
    if room.lesson > 0 {
        if tap(
            &i,
            14. + 2. * ((w - 28.) / 3.),
            h - 52.,
            (w - 28.) / 3.,
            38.,
        ) {
            room.lesson = 0;
            i.tap = 0;
        } else {
            lesson(room, &i, w, h, k, blink);
            return;
        }
    }
    fox(pad, 12., 56., blink);
    let hit = |n: u8| tap(&i, pad + n as f32 * button, by, button, 34.);
    if hit(2) || k == b'q' {
        room.quiet ^= 1;
    }
    if hit(3) || k == b'm' {
        room.still ^= 1;
    }

    line(82., 16., w - 96., "Swarm Room", 2.4, INK);
    if w >= 490. {
        // One mark per visible seat. Active work glows green, unknown stays neutral.
        for n in 0..count {
            let color = match label(&data[1 + n][76..92]) {
                "active" => MINT,
                "waiting" => GOLD,
                "idle" => BLUE,
                _ => SOFT,
            };
            rect(w - pad - (count - n) as f32 * 10., 22., 6., 12., color, 1.);
        }
    }
    let stamp = label(&head[18..40]);
    line(
        82.,
        42.,
        w - 96.,
        if stamp.is_empty() {
            "No reading yet"
        } else {
            stamp
        },
        1.25,
        SOFT,
    );
    line(82., 58., w - 96., label(&head[40..104]), 1.1, MINT);
    let list_w = if wide {
        (w * 0.4).min(360.)
    } else {
        w - 2. * pad
    };
    let top = 110.;
    let dual = room.held[0] != 0;
    let stacked = !wide && dual && h >= 590.;
    let height = if wide {
        by - top - 10.
    } else {
        by - top - if stacked { 278. } else { 144. }
    };
    let per = ((height / 42.) as usize).clamp(1, 12);
    let pages = count.div_ceil(per).max(1);
    if k == b'n' || tap(&i, pad + list_w - 61., 76., 61., 32.) {
        room.page = (room.page + 1) % pages as u32;
    }
    if k == b'p' {
        room.page = (room.page + pages as u32 - 1) % pages as u32;
    }
    let start = if hit(1) || k == b'f' {
        0
    } else {
        room.page as usize % pages * per
    };
    let rows = &data[1..1 + count];
    let pointed = rows.iter().position(|r| r[..26] == head[104..130]);
    let mut selected = rows.iter().position(|r| r[..46] == room.selected);
    if room.selected[0] == 0 {
        selected = pointed.or((count > 0).then_some(0));
    }
    for n in start..(start + per).min(count) {
        if tap(&i, pad, top + (n - start) as f32 * 42., list_w, 40.) {
            room.selected.copy_from_slice(&rows[n][..46]);
            selected = Some(n);
        }
    }
    if hit(1) || k == b'f' {
        room.held = EMPTY;
        room.selected = [0; 46];
        room.page = 0;
        selected = pointed.or((count > 0).then_some(0));
    }
    if (hit(0) || k == b'h')
        && let Some(n) = selected
    {
        room.held = rows[n];
        room.held_at.copy_from_slice(&head[18..40]);
    }
    let title = if head[17] == 1 {
        "Partial reading"
    } else if count == 0 {
        "No open seats"
    } else {
        "Open seats"
    };
    line(pad, 87., list_w - 62., title, 1.4, SOFT);
    if pages > 1 {
        text(pad + list_w - 55., 87., "Next >", 1.3, BLUE);
    }
    for n in start..(start + per).min(count) {
        let y = top + (n - start) as f32 * 42.;
        let row = &rows[n];
        let active = Some(n) == selected;
        let agent = Some(n) == pointed;
        rect(
            pad,
            y,
            list_w,
            39.,
            if active { 0x253f63 } else { PANEL },
            1.,
        );
        if active {
            rect(pad, y, 3., 39., BLUE, 1.);
        }
        let bars = row[255].min(6);
        for j in 0..bars {
            rect(
                pad + list_w - 13. - j as f32 * 7.,
                y + 23.,
                4.,
                9.,
                MINT,
                1.,
            );
        }
        if agent {
            for j in 0..32 {
                let angle = j as f32 * 0.125;
                let x = angle % 2. - 1.;
                let dy = (1. - x.abs() * x.abs()) * if angle < 2. { 1. } else { -1. };
                rect(pad + 15. + x * 8., y + 18. + dy * 8., 2., 2., GOLD, 1.);
            }
            text(pad + 13., y + 15., ">", 1., GOLD);
        }
        line(
            pad + 30.,
            y + 6.,
            list_w - 36.,
            label(&row[46..76]),
            1.45,
            INK,
        );
        line(
            pad + 30.,
            y + 23.,
            list_w - 36.,
            label(&row[76..92]),
            1.15,
            if agent { GOLD } else { MINT },
        );
    }
    let x = if wide { pad + list_w + 12. } else { pad };
    let width = w - pad - x;
    let y = if wide {
        top
    } else {
        top + (count - start).min(per) as f32 * 42. + 8.
    };
    if wide {
        let note = if room.quiet == 0 {
            label(&head[130..240])
        } else {
            "Quiet / updates continue"
        };
        line(
            x,
            87.,
            width,
            if note.is_empty() {
                "Select a seat to inspect its work"
            } else {
                note
            },
            1.3,
            GOLD,
        );
    }
    let held = room.held[0] != 0;
    if held && (wide || stacked) && by - y >= 268. {
        detail(&room.held, x, y, width, "Held", GOLD, label(&room.held_at));
    }
    let offset = if held && (wide || stacked) && by - y >= 268. {
        136.
    } else {
        0.
    };
    if held && offset == 0. {
        detail(&room.held, x, y, width, "Held", GOLD, label(&room.held_at));
    } else if let Some(n) = selected {
        detail(&rows[n], x, y + offset, width, "Current", BLUE, stamp);
    } else {
        line(
            x,
            y + offset + 12.,
            width,
            "Seat unavailable / Follow to reset",
            1.35,
            SOFT,
        );
    }
    if let Some(n) = selected
        && pointed == Some(n)
        && (!held || offset > 0.)
    {
        // Trace the selected seat to the exact field the speaker refers to.
        let field = match head[240] {
            1 => 58.,
            2 => 80.,
            3 => 101.,
            _ => 37.,
        };
        let target = y + offset + field;
        if wide && n >= start && n < start + per {
            let from = top + (n - start) as f32 * 42. + 19.;
            rect(
                x - 8.,
                from.min(target),
                2.,
                (from - target).abs() + 2.,
                GOLD,
                1.,
            );
            rect(x - 12., from, 6., 2., GOLD, 1.);
            rect(x - 8., target, 10., 2., GOLD, 1.);
        }
        if head[240] != 0 {
            rect(x + 8., target + 8., width - 16., 1.5, GOLD, 1.);
        }
    }
    if room.quiet == 0 && !held && by - y > 194. {
        line(
            x,
            y + 151.,
            width,
            "Hold this reading, then select another seat.",
            1.25,
            SOFT,
        );
        line(
            x,
            y + 173.,
            width,
            "Tap the fox to rehearse an interruption.",
            1.25,
            SOFT,
        );
    }
    if !wide && room.quiet == 0 && !label(&head[130..240]).is_empty() && pages == 1 {
        rect(pad, 77., list_w, 28., BG, 1.);
        line(pad, 87., list_w, label(&head[130..240]), 1.2, GOLD);
    }
    for (n, s) in [
        "Hold",
        "Follow",
        if room.quiet == 0 { "Quiet" } else { "Speak" },
        if room.still == 0 { "Still" } else { "Blink" },
    ]
    .iter()
    .enumerate()
    {
        let bx = pad + n as f32 * button;
        rect(
            bx,
            by,
            button - 5.,
            34.,
            if n == 0 { MINT } else { PANEL },
            1.,
        );
        text(bx + 10., by + 12., s, 1.4, if n == 0 { BG } else { INK });
    }
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    core::arch::wasm32::unreachable()
}
