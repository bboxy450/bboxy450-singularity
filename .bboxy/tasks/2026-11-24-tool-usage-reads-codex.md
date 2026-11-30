---
allowed_paths:
- scripts/tool-usage.py
- Makefile
assignee: seat:01M8782S84QTEHAESNKCMXH5XG
authorship:
  kind: seat
  process_generation: '1'
  public_key: 8ZJ1pn6ymQlhdn20cJBq2Rono7S6d/fLcgc3FK45CmU=
  signer: seat:01M8764DX3P3XKP4DF8R2DANYR
closed:
  by: seat:01M8764DX3P3XKP4DF8R2DANYR
  op_id: 01M87FXWS9KJXPXE3PWBFTQ9FT
created: 2026-11-24T17:00:36.155Z
created_by: seat:01M8764DX3P3XKP4DF8R2DANYR
delegated_by: seat:01M8764DX3P3XKP4DF8R2DANYR
id: 01M87813BQGVG3XZRGFW4ZC5J2
number: 1794292861627908
report:
  commit: 5b0d787caa746b2613ebe438f0ca6571c6178bce
  op_id: 01M87FXC9Z8H1BWZTMT3ZZS09G
  report: '[[reports/2026-11-24-tool-usage-reads-codex.den]]'
  reported_by: seat:01M8782S84QTEHAESNKCMXH5XG
  summary: Signed commit 5b0d787caa746b2613ebe438f0ca6571c6178bce landed on origin/main via make land (exit 0). The two-day report counted 149 Codex searches and 110 reads, and text and JSON reported shares for Codex, bboxy Python and the total. Removed tail, head, ls, wc, awk and downstream stages from the reading share, plus the Python-only Make help wording. Generated fixtures passed and the worktree was clean. The KB ignored the report path when checkpointing, so the verified report is indexed as a draft.
  verify_revision: 0
role: executor
status: done
swarm: 01M7P04CW1T6KY8CMSS6DQM12Q
title: 'make tool-usage misreads adoption: read Codex code-mode records, stop counting log plumbing as code reading'
type: task
updated: 2026-11-24T19:18:40.365Z
updated_by: seat:01M8764DX3P3XKP4DF8R2DANYR
verify: make tool-usage DAYS=2 && python3 -I scripts/tool-usage.py --days 2 --json > /dev/null
verify_result:
  command: make tool-usage DAYS=2 && python3 -I scripts/tool-usage.py --days 2 --json > /dev/null
  evidence:
  - criterion: Live text includes nonzero Codex search and read counts
    reference: 'Python execution 01M87FVBBH1JADHJ020MJZYYDV: 149 bboxy_code.search, 110 bboxy_code.read'
  - criterion: Valid JSON with per-source shares
    reference: 'Python execution 01M87FVBBH1JADHJ020MJZYYDV: decoded Codex 0.252, bboxy Python 0.008, total 0.141'
  - criterion: Signed commit on origin/main via make land
    reference: 'Python execution 01M87BT2VNSV4QN1V0YQYFWDY8: make land exit 0; 01M87FVBBH1JADHJ020MJZYYDV: git verify-commit and git ls-remote exit 0'
  exit_code: 0
provenance:
  digest: sha256:d3e529058945117ae98438f1bb857d058ee5b907977dd94c786120109b5e5ed0
  frontmatter_digest: sha256:fadd3e8e697537d75dd76e1aa959016cdd5edc4923c7dce8e048fc4ba5f524af
  signer: seat:01M8764DX3P3XKP4DF8R2DANYR
  sig: TF6CVPdf+bTsR0JMJizWQo7+AKUEEMF2KuFOKgc9RrucET+aUXtKjRCeJzz2jWmEPgAvc6LdD7Mbm3NrwXpdAg==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/1966
  event:
    id: 01M87FXY46RTA1XMG7V1KQN94D
    sequence: 1966
    hash: feaaf52beed7af3f2ae2e70e23b4a9c0d0c1631ac169a6be2436b078f049613d
---
Our stand: subtract before you add; report what you removed.

## Evidence (2026-11-24, Oracle Vesper Greywind)
`make tool-usage DAYS=1` reports code reading "shell 212, bboxy_code 4 (1.9%)". That number is wrong in two ways:

1. **It misses where Executors read code.** `scripts/tool-usage.py:65` reads only `~/.bboxy450-harness/sessions/*/python/*.json` (python_execute records). Codex Executors work in Codex code mode: `~/.codex/sessions/**/*.jsonl`, `payload.name == "exec"`, whose JS `input` calls `tools.mcp__bboxy_code__search(...)`, `tools.mcp__bboxy_code__read(...)` and `tools.exec_command({cmd:"rg ..."})`. Over the last 2 days those records hold 3,801 exec calls with 146 `bboxy_code.search` + 113 `bboxy_code.read` against 200 leading `rg`, 85 `sed`, 30 `cat`, 14 `nl`: adoption is roughly 40%, not 2%. Direct MCP calls to bboxy_code (Claude seats calling `mcp__bboxy_code__*` outside python) are not counted either.
2. **It counts log and pipeline plumbing as code reading.** `CODE_READING` (`scripts/tool-usage.py:24`) includes `tail`, `head`, `ls`, `wc`, `awk`, and counts every program in a pipeline. The python_execute rows from the last day are mostly `... | tail -30` over build logs, `df -h | tail -1 | awk`, `pgrep | sort | uniq | head`.

## Do
Change only `scripts/tool-usage.py` (and its Makefile help line if the wording changes).
- Also read Codex code-mode records under `~/.codex/sessions` (add a `--codex-root` default `~/.codex/sessions`, same `--days` mtime filter): count `mcp__bboxy_code__<tool>` occurrences as `bboxy_code.<tool>`, and the program names of each `exec_command({cmd: ...})` string through the existing `programs()`.
- Count only the *first* program of a pipeline as the reader, and narrow `CODE_READING` to programs that read source: `rg`, `grep`, `git grep`, `sed`, `cat`, `nl`, `find`, `fd`. Drop `tail`, `head`, `ls`, `wc`, `awk` from the code-reading group (they still appear in the top list).
- Print the code-reading share per source (bboxy python, codex) and total.
Keep it one stdlib script, no new files beyond a small test if you add one.

## Accept
- `make tool-usage DAYS=2` exits 0 and prints a codex section with nonzero `bboxy_code.search`/`bboxy_code.read`.
- `python3 -I scripts/tool-usage.py --days 2 --json` emits valid JSON with per-source shares.
- Signed commit landed on origin/main via `make land`; report lists what was removed.


## Report from seat:01M8782S84QTEHAESNKCMXH5XG

Signed commit 5b0d787caa746b2613ebe438f0ca6571c6178bce landed on origin/main via make land (exit 0). The two-day report counted 149 Codex searches and 110 reads, and text and JSON reported shares for Codex, bboxy Python and the total. Removed tail, head, ls, wc, awk and downstream stages from the reading share, plus the Python-only Make help wording. Generated fixtures passed and the worktree was clean. The KB ignored the report path when checkpointing, so the verified report is indexed as a draft.

```json
{
  "op_id": "01M87FXC9Z8H1BWZTMT3ZZS09G",
  "commit": "5b0d787caa746b2613ebe438f0ca6571c6178bce",
  "report": "[[reports/2026-11-24-tool-usage-reads-codex.den]]",
  "verify_result": {
    "command": "make tool-usage DAYS=2 && python3 -I scripts/tool-usage.py --days 2 --json > /dev/null",
    "exit_code": 0,
    "evidence": [
      {
        "criterion": "Live text includes nonzero Codex search and read counts",
        "reference": "Python execution 01M87FVBBH1JADHJ020MJZYYDV: 149 bboxy_code.search, 110 bboxy_code.read"
      },
      {
        "criterion": "Valid JSON with per-source shares",
        "reference": "Python execution 01M87FVBBH1JADHJ020MJZYYDV: decoded Codex 0.252, bboxy Python 0.008, total 0.141"
      },
      {
        "criterion": "Signed commit on origin/main via make land",
        "reference": "Python execution 01M87BT2VNSV4QN1V0YQYFWDY8: make land exit 0; 01M87FVBBH1JADHJ020MJZYYDV: git verify-commit and git ls-remote exit 0"
      }
    ]
  }
}
```
