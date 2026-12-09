-- Copyright 2026 Boxy (bboxy450) and contributors.
-- SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
-- Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
-- License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
-- Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
-- Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

prelude
import Trusted.MirSemantics

namespace FrameLimitSpec

open Trusted.MirAst Trusted.MirSemantics

def lengthArgs (bits : BitVec 128) : List Val :=
  [.scalar ⟨.isize, false, bits⟩]

def allowed (bits : BitVec 128) : Bool :=
  decide (Int.ofNat bits.toNat ≤ 1048576)

noncomputable def matchesLimit (program : Program) : Prop :=
  ∀ bits : BitVec 128, truncateBits .isize bits = bits →
    Behavior (entryProgForBody program 0) { args := lengthArgs bits }
      (.returned ⟨.bool (allowed bits), ⟨[]⟩⟩)

noncomputable def specs : Specs := ⟨fun _ _ => True, matchesLimit⟩

end FrameLimitSpec
