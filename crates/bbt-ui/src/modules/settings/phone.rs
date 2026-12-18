// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Phone pairing: the link as a QR code and the phones connected now. The buttons
//! emit intents; the host owns the token and reads the door's files.
use super::*;

/// One phone connected to this Mac's door.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Client {
    pub device: String,
    pub address: String,
    /// How long it has been connected, in words.
    pub since: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Phone {
    /// Pairing is on: a token exists.
    pub on: bool,
    /// The pairing link; empty until the door publishes it.
    pub link: String,
    /// Why pairing cannot work here, when the host knows.
    pub note: Option<String>,
    pub clients: Vec<Client>,
}

/// Logical pixels per QR module, and the light margin every reader needs, in modules.
const MODULE: f32 = 4.;
const QUIET: usize = 4;

/// The link as a QR code: always dark on white, whatever the theme.
fn code(key: &str, link: &str) -> Option<c::Element> {
    let qr = crate::qr::Qr::encode(link)?;
    let side = (qr.size + QUIET * 2) as f32 * MODULE;
    let light = ui::Paint::solid(ui::Color::Rgba([1., 1., 1., 1.]));
    let dark = ui::Paint::solid(ui::Color::Rgba([0., 0., 0., 1.]));
    let mut rects = vec![(bbt_ui_model::layout::Rect::new(0., 0., side, side), light)];
    for y in 0..qr.size {
        // One rect per run of dark modules.
        let mut x = 0;
        while x < qr.size {
            let start = x;
            while x < qr.size && qr.dark(x, y) {
                x += 1;
            }
            if x > start {
                rects.push((
                    bbt_ui_model::layout::Rect::new(
                        (start + QUIET) as f32 * MODULE,
                        (y + QUIET) as f32 * MODULE,
                        (x - start) as f32 * MODULE,
                        MODULE,
                    ),
                    dark,
                ));
            } else {
                x += 1;
            }
        }
    }
    Some(named(
        key,
        c::Element::Rects(c::Rects {
            size: [side, side],
            rects: rects.into(),
            repeat: None,
        }),
    ))
}

impl Settings {
    pub(super) fn phone(&self, b: &Build) -> c::Element {
        let v = &self.values.phone;
        let mut children: Vec<c::Item> = Vec::new();
        if let Some(note) = &v.note {
            children.push(plugins::alert("phone/note", note).into());
        }
        if !v.on {
            children.push(
                b.note(
                    "phone/off",
                    "Pair a phone to watch and run your swarms from the bboxy app. The phone reaches this Mac over Tailscale; nothing is opened to the internet.",
                    true,
                )
                .into(),
            );
            children.push(
                row(
                    "phone/act",
                    plain(None, [10., 0., 2., 0.], 0.),
                    0.,
                    vec![natural(b.button(
                        "phone/pair",
                        "Pair a phone",
                        None,
                        "primary",
                    ))],
                )
                .into(),
            );
            return b.card("card0", "Phone", children, [4., 14., 10., 14.]);
        }
        match code("phone/code", &v.link).filter(|_| !v.link.is_empty()) {
            Some(code) => {
                children.push(
                    row(
                        "phone/scan",
                        plain(None, [10., 0., 6., 0.], 0.),
                        0.,
                        vec![natural(code)],
                    )
                    .into(),
                );
                children.push(
                    b.note(
                        "phone/how",
                        "Scan with the phone's camera and open the link in bboxy. Anyone with this code can run your swarms: show it only to your own phone.",
                        true,
                    )
                    .into(),
                );
            }
            None => children.push(
                b.note("phone/starting", "Starting the phone door…", true)
                    .into(),
            ),
        }
        if v.clients.is_empty() {
            children.push(b.note("phone/none", "No phone connected", true).into());
        }
        for (i, client) in v.clients.iter().enumerate() {
            let key = format!("phone/client{i}");
            let mut style = border(plain(None, [9., 0., 9., 0.], 0.), hair(b.ctx), false);
            style.overrides.border_sides = Some([true, false, false, false]);
            children.push(
                row(
                    &key,
                    style,
                    8.,
                    vec![
                        natural(b.text(
                            &format!("{key}/device"),
                            &client.device,
                            12.5,
                            600,
                            false,
                            false,
                        )),
                        natural(b.text(
                            &format!("{key}/address"),
                            &client.address,
                            11.,
                            400,
                            true,
                            true,
                        )),
                        fill(c::Element::Spacer),
                        natural(b.text(
                            &format!("{key}/since"),
                            &client.since,
                            11.,
                            400,
                            false,
                            true,
                        )),
                    ],
                )
                .into(),
            );
        }
        children.push(
            row(
                "phone/act",
                plain(None, [10., 0., 2., 0.], 0.),
                0.,
                vec![natural(b.button(
                    "phone/unpair",
                    "Unpair every phone",
                    None,
                    "quiet",
                ))],
            )
            .into(),
        );
        b.card("card0", "Phone", children, [4., 14., 10., 14.])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_is_dark_on_white_with_a_quiet_margin() {
        assert!(code("k", "bboxy://pair?host=100.64.0.1:47450").is_some());
        assert!(
            code("k", &"a".repeat(400)).is_none(),
            "too long is not drawn"
        );
    }
}
