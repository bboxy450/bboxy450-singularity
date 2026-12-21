// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// bboxy450-singularity. Keep credit attached.
// Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
// Two concrete presented revisions. expected is an observer, never a guard.
macro_rules! attention {
    ($name:ident, $source:expr, $late:expr, [$($fair:tt)*]) => {
        bbt_yarn::protocol! {
            pub mod $name {
                domain Picture { A, B }
                state {
                    live: Picture = Picture::A;
                    pending: Option<Picture> = None;
                    held: Option<Picture> = None;
                    expected: Option<Picture> = None;
                    quiet: bool = false;
                }
                events { ShowA; ShowB; Listen; Hold; Late; Cancel; Follow; Silence; Speak; }
                effects { }
                on ShowA {
                    case show_a when true => {
                        set live = Picture::A;
                        preserve pending, held, expected, quiet;
                    }
                }
                on ShowB {
                    case show_b when true => {
                        set live = Picture::B;
                        preserve pending, held, expected, quiet;
                    }
                }
                on Listen {
                    case begin when pending.is_none() => {
                        set pending = Some(live);
                        preserve live, held, expected, quiet;
                    }
                    case busy when !pending.is_none() => {
                        preserve live, pending, held, expected, quiet;
                        ignore Busy;
                    }
                }
                on Hold {
                    $($fair)*
                    case finish when !pending.is_none() => {
                        set held = $source;
                        set expected = pending;
                        set pending = None;
                        preserve live, quiet;
                    }
                    case duplicate when pending.is_none() => {
                        preserve live, pending, held, expected, quiet;
                        ignore Duplicate;
                    }
                }
                on Late {
                    case obsolete when true => {
                        set held = $late;
                        preserve live, pending, expected, quiet;
                    }
                }
                on Cancel {
                    case cancel when true => {
                        set pending = None;
                        preserve live, held, expected, quiet;
                    }
                }
                on Follow {
                    case release when true => {
                        set held = None;
                        set expected = None;
                        set pending = None;
                        preserve live, quiet;
                    }
                }
                on Silence {
                    case silence when true => {
                        set quiet = true;
                        preserve live, pending, held, expected;
                    }
                }
                on Speak {
                    case speak when true => {
                        set quiet = false;
                        preserve live, pending, held, expected;
                    }
                }
                #[invariant(id = "ATTENTION-001")]
                fn kept_the_reference() { held == expected }
                #[predicate]
                fn waiting() { !pending.is_none() }
                #[predicate]
                fn settled() { pending.is_none() }
                #[property(id = "ATTENTION-002", leads_to(waiting, settled))];
            }
        }
    };
}
attention!(SharedAttention, pending, held, [#[fair(weak)]]);
attention!(BrokenAttentionTarget, Some(live), held, [#[fair(weak)]]);
attention!(BrokenAttentionLate, pending, Some(live), [#[fair(weak)]]);
attention!(BrokenAttentionProgress, pending, held, []);

// Explicit selection is a (seat, generation) pair. A reading is a replacement,
// never a change to the held copy. Absence projects to an unavailable row.
macro_rules! room {
    ($name:ident, $matches:expr, $pin:expr) => {
        bbt_yarn::protocol! {
            pub mod $name {
                domain Generation { First, Second }
                state {
                    current: Generation = Generation::First;
                    selected: Option<Generation> = None;
                    visible: Option<Generation> = Some(Generation::First);
                    held: Option<Generation> = None;
                    saved: Option<Generation> = None;
                }
                events { Publish(next: Generation); Pick; Hold; Follow; }
                effects {}
                on Publish(next) {
                    case track when selected.is_none() || $matches => {
                        set current = next;
                        set visible = Some(next);
                        set held = $pin;
                        preserve selected, saved;
                    }
                    case gone when !(selected.is_none() || $matches) => {
                        set current = next;
                        set visible = None;
                        set held = $pin;
                        preserve selected, saved;
                    }
                }
                on Pick {
                    case select when true => {
                        set selected = Some(current);
                        set visible = Some(current);
                        preserve current, held, saved;
                    }
                }
                on Hold {
                    case pin when !visible.is_none() => {
                        set held = visible;
                        set saved = visible;
                        preserve current, selected, visible;
                    }
                    case missing when visible.is_none() => {
                        preserve current, selected, visible, held, saved;
                        ignore Missing;
                    }
                }
                on Follow {
                    case release when true => {
                        set visible = Some(current);
                        set selected = None;
                        set held = None;
                        set saved = None;
                        preserve current;
                    }
                }
                #[invariant(id = "ROOM-001")]
                fn same_generation() { visible.is_none() || selected.is_none() || visible == selected }
                #[invariant(id = "ROOM-002")]
                fn pin_is_independent() { held == saved }
                #[invariant(id = "ROOM-003")]
                fn follow_is_current() { !selected.is_none() || visible == Some(current) }
            }
        }
    };
}
room!(RoomSelection, selected == Some(next), held);
room!(BrokenRoomGeneration, true, held);
room!(BrokenRoomPin, selected == Some(next), None);
