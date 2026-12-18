# ACP tool analysis

Run `make tool-analysis` for seven days, `make tool-analysis DAYS=0` for all history or
`make tool-analysis DAYS=7 END_MS=1797610436000 JSON=1` for a fixed machine-readable window.
Use `make tool-usage` for program frequencies, including standalone Codex.
Test both with `make test-tool-usage`. Only Python's standard library is needed.

The reader streams local ~/.bboxy450-harness/sessions/*.jsonl files, skipping files
last modified before the window. It includes tool completions in [start, end) by
event timestamp under the active codex or claude profile. A session switching profiles
can contribute to both. Other profiles are counted separately. No raw text is emitted.
Use --root with scripts/tool-analysis.py to replay private fixtures. Missing files,
log rotation and incomplete sessions can censor results. Keep raw data local.

## Reading the table

* Bboxy share uses names containing bboxy. Failure means an explicit failed
  completion among those calls. A tool completion says nothing about task acceptance.
* Status checks are python_execution_get calls among all tools. Repeat means
  the previous tool completion in this turn checked the same execution ID.
  After pending means the same session previously returned completion_wake pending
  for that ID in this window. This does not prove delivery or wasted effort.
* Next Python completed divides failed python_execute calls immediately followed
  by a completed python_execute in that turn by all failed Python calls. The second
  call can do different work. Missing turns and last calls cannot show recovery.
* Nested commands and MCP calls come only from matched Python execution files,
  once per execution per session. Never sum these with outer calls. Missing exit
  codes and truncation flags are excluded from their respective denominators.
  Nonzero includes expected probes. Terminal is the literal ACP label.
* Rates pool calls. Median weights each contributing session equally. Drop top
  removes the session with the largest denominator. n counts sessions with a
  denominator. JSON includes its largest share and missing ID and turn counts
  when observed. Intervals are empirical percentiles (50th and 1950th ordered
  draws of 2,000, seed 450), resampling whole contributing sessions with
  replacement. Below five sessions intervals are omitted. Constant samples
  can give zero width. Shared tasks, role and workload differences limit
  generalization. No inference about relative model quality follows.

## First experiment

Randomize by task within profile on unseen work. Compare existing long-run replies
with a concise completion receipt indicating who will resume and when manual status
is useful. Retain manual recovery. Test lost, late and duplicate wakes headlessly.
Compare same-ID checks per long run, completion delivery delay, verified task success,
wall time and tokens per verified task. Reject savings that lose completions.
