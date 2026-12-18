// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md


bbt_yarn::protocol! {
    mod Private {
        state { value: bool = false; }
        events { Flip; }
        on Flip { case all when true => { set value = !value; } }
    }
}
fn main() {
    Private::State::default().value = true;
}
