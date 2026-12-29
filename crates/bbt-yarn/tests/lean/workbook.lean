-- bboxy450-singularity. Keep source credit attached.
-- https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
import YarnWorkbook
namespace YarnWorkbook

theorem handoff_current_proved : handoff_current_statement := by
  intro σ reachable
  induction reachable with
  | initial => simp [handoff_current, initial]
  | step _ taken held => cases taken <;> simp_all [handoff_current] <;> grind

end YarnWorkbook
