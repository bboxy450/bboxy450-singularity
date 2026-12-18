-- Copyright 2026 Boxy (bboxy450) and contributors.
-- SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
-- Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
-- License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
-- Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
-- Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

-- Adapted from Anneal's scalar execution proof pattern (see ANNEAL-MIT.txt):
-- https://github.com/google/anneal/blob/anneal-v0.2.0-alpha.16/tests/corpora/scalar_specs/unannotated_id/Proof.lean

prelude
import Expected
import Anneal.MirWp.Execution
import Anneal.MirWp.Scalars

namespace FrameLimitProof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp FrameLimitSpec

private theorem executes_limit (bits : BitVec 128)
    (truncated : truncateBits .isize bits = bits) :
    Executes Captured.body_0
      (mkState 0 0 (initLocalsLoop Captured.body_0
        (lengthArgs bits) 0 Captured.body_0.locals))
      (.bool (allowed bits)) := by
  let value := Val.scalar ⟨.isize, false, bits⟩
  let output := Val.bool (allowed bits)
  let before : List LocalSlot := [.immediate none, .immediate (some value), .dead]
  let live : List LocalSlot := [.immediate none, .immediate (some value), .immediate none]
  let copied : List LocalSlot :=
    [.immediate none, .immediate (some value), .immediate (some value)]
  let compared : List LocalSlot :=
    [.immediate (some output), .immediate (some value), .immediate none]
  let finished : List LocalSlot := [.immediate (some output), .immediate (some value), .dead]
  have initial : initLocalsLoop Captured.body_0 (lengthArgs bits) 0
      Captured.body_0.locals = before := rfl
  have checked : checkVal value (.int .isize false) = true :=
    checkVal_int_iff.mpr ⟨bits, rfl, truncated⟩
  have copyValue : writePlace live entryMemory 2 (.int .isize false) value =
      .ok (copied, entryMemory) := by
    unfold writePlace
    rw [ite_bool_false (by rw [checked]; rfl)]
    rfl
  have copyStep : evalStep (bodyProg Captured.body_0) 0 (mkState 0 1 live) =
      .step (mkState 0 2 copied) := by
    change (match writePlace live entryMemory 2 (.int .isize false) value with
      | .error k => StepResult.fault k
      | .ok (slots, mem) => StepResult.step ({
          frames := [{ defId := 0, blockIdx := 0, stmtIdx := 2, locals := slots }]
          callerMem := ⟨[]⟩
          mem := mem } : State)) = _
    rw [copyValue]
    rfl
  have compareValue : evalBinOp .le value (.scalar ⟨.isize, false, BitVec.ofNat 128 1048576⟩) =
      .ok output := by
    change Except.ok (Val.bool (decide
      (decodeScalar ⟨.isize, false, bits⟩ ≤
       decodeScalar ⟨.isize, false, BitVec.ofNat 128 1048576⟩))) = _
    unfold decodeScalar
    rw [truncated]
    rfl
  have calculate : evalRvalue [.bool, .int .isize false, .int .isize false]
      copied entryMemory .bool
      (.binaryOp .le (.move ⟨2, []⟩)
        (.constant ⟨.int .isize false, .scalar (BitVec.ofNat 128 1048576)⟩)) =
      .ok (output, live, entryMemory) := by
    unfold evalRvalue
    change (match evalBinOp .le value (.scalar ⟨.isize, false, BitVec.ofNat 128 1048576⟩) with
      | .error k => Except.error k
      | .ok result => Except.ok (result, live, entryMemory)) = _
    rw [compareValue]
  have compareStep : evalStep (bodyProg Captured.body_0) 0 (mkState 0 2 copied) =
      .step (mkState 0 3 compared) := by
    unfold evalStep bodyProg evalStatement activeFrameBody attachCallers
    dsimp only [Captured.body_0, Trusted.MirSemantics.getElem?, mkState]
    rw [ite_bool_false (rfl : (!([].isEmpty)) = false)]
    rw [calculate]
    rfl
  rw [initial]
  exact .next (show evalStep (bodyProg Captured.body_0) 0 (mkState 0 0 before) =
      .step (mkState 0 1 live) from rfl)
    (.next copyStep (.next compareStep (.next
      (show evalStep (bodyProg Captured.body_0) 0 (mkState 0 3 compared) =
        .step (mkState 0 4 finished) from rfl)
      (.ret rfl))))

theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, ?_⟩
  · intro id body found
    cases id with
    | zero =>
      injection found with equalBody
      subst equalBody
      refine bodyVerified_of_safe rfl rfl (fun args valid _ => ?_)
      unfold ValidEntryArgs at valid
      change checkArgsMatch args [.int .isize false] = true at valid
      rw [checkArgsMatch_cons_iff] at valid
      let ⟨v, rest, hCons, hv, hNil⟩ := valid
      rw [checkArgsMatch_nil_iff] at hNil
      subst hCons
      subst hNil
      rw [checkVal_int_iff] at hv
      let ⟨bits, hvEq, hTrunc⟩ := hv
      subst hvEq
      exact executes_safe (executes_limit bits hTrunc)
    | succ id => cases found
  · intro bits truncated
    have valid : ValidEntryArgs Captured.body_0 (lengthArgs bits) := by
      unfold ValidEntryArgs lengthArgs
      change checkArgsMatch [.scalar ⟨.isize, false, bits⟩] [.int .isize false] = true
      exact checkArgsMatch_cons_iff.mpr
        ⟨_, [], rfl, checkVal_int_iff.mpr ⟨bits, rfl, truncated⟩, rfl⟩
    exact behavior_of_returns rfl rfl valid (executes_returns (executes_limit bits truncated))

end FrameLimitProof
