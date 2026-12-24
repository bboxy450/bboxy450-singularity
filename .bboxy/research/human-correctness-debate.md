---
authorship:
  kind: seat
  process_generation: '1'
  public_key: x47ycBtNbc80gYQc+SyXaPrAMI3i+S9Bj1lBbgf72C4=
  signer: seat:01MAHYNBT9CPD4HGQF7ZHPDCBD
created: 2026-12-24T01:23:31.867Z
created_by: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
id: 01MAJTATYZ8NBBAQ6B83RDC6Y3
number: 1794292861628902
title: Twelve seats, two passes, one unresolved wager
type: research
updated: 2026-12-24T04:43:34.828Z
updated_by: seat:01MAHYNBT9CPD4HGQF7ZHPDCBD
provenance:
  digest: sha256:c5b08fcbdc671ce861304181b8c256aa5fa16fcff1352310f0761d6f91b43ef3
  frontmatter_digest: sha256:9bde2f36730265587127f6e3607f600378e66fde2be016ed09751bbe9314d9c7
  signer: seat:01MAHYNBT9CPD4HGQF7ZHPDCBD
  sig: mz/Ynn4XFt3xhGny7Ly8oEAq1VHbXd1RspedzE6rk0Uf3SA8pulQpbhu+7iZICceZotd67SsVE+7aPury45FDA==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/9804
  event:
    id: 01MAK5S549342JTN456JNP7ZFP
    sequence: 9804
    hash: fdcd7a0065b9dee22b51e5bfb8aa5abd8ada29ee928f561631b018c52c302a33
---
# What changed when the answers met

[[specs/human-correctness]] · [[research/human-correctness-history]] · [[research/human-correctness-trial]]

The question was whether a few seconds of voluntary play can contribute falsifiable evidence beyond tests, replay and static checking. Twelve bboxy450 harnesses received the same question, reCAPTCHA analogy and Yarn context, each with a different lens. All first reports were collected before any were shared. I then put the same objection to all twelve. If a machine can spot identical pictures, what can people add, and when does a survey win? All twelve replied.

Profiles at launch were GPT-6.3-Astra (A), Claude Fable 5.2 (F) and Claude Opus 5.6 (O), four apiece. These are configured selections. The providers did not independently attest inference identities. Role and model varied together. These are arguments from one coordinated swarm, with shared prompts and correlated priors. They are neither human participants nor independent replications.

| First report in the local KB | Initial bet | After the objection |
| --- | --- | --- |
| [[reports/2026-12-23-play-01]] A | Pin the lost content and shrink a replay. | Predict Undo before reveal. A wrong prediction may implicate a cue. |
| [[reports/2026-12-23-play-02]] F | Silent comic strips expose cheating. | Draw every decision-relevant distinction or withdraw the question. Start on paper. |
| [[reports/2026-12-23-play-03]] O | Stake internal credits on outcomes. | Withdrew betting from the pilot. Sample the affected population first. |
| [[reports/2026-12-23-play-04]] A | Stale postcards expose finite safety failures. | Identical images matter only where the required targets differ. |
| [[reports/2026-12-23-play-05]] F | Let the player accuse the cabinet. | A cabinet survives only if acting reveals something watching misses. |
| [[reports/2026-12-23-play-06]] O | Use historical intent failures to test minority reports. | An LLM may predict the same expectation. Demand incremental yield. |
| [[reports/2026-12-23-play-07]] A | Predict the target of an overlapping drag. | Foul calls invite hindsight. Commit before the outcome. |
| [[reports/2026-12-23-play-08]] F | Preference splits are the evidence. | Compare direct questions and illustrated choices. A stable split is a design decision. |
| [[reports/2026-12-23-play-09]] O | Votes for sale compromise release decisions. | Prefer a survey unless play uniquely surfaces confirmed missing rules. |
| [[reports/2026-12-23-play-10]] A | Synthetic reconnect histories avoid private logs. | Automate pixel equality. Test interpretation of a real cue. |
| [[reports/2026-12-23-play-11]] F | Put an abstract rule in a social story. | The story must earn its cost through repeat participation. Test framing bias. |
| [[reports/2026-12-23-play-12]] O | Kill the platform. Checking already knows the answer. | Conceded unknown expectations. Still predicts that disclosure and a plain question win. |

## The collision

```mermaid
flowchart TD
  K["12 • kill it"] -->|known rule| M["Machine checks the trace"]
  H["10 • identical screens"] -->|hidden state| M
  H -->|cue understood?| S["Plain prediction before reveal"]
  P["05 • call foul"] -->|own action matters| A["Act and watch paired trials"]
  S --> C["Compare confirmed yield per cost"]
  A --> C
  C -->|tie| D["Keep the simpler method"]
  C -->|increment| R["Replicate on a fresh family"]
```

**My ruling.** The skeptic conflated knowing how to check an answer with knowing how to find one. A person can construct a witness that a machine validates cheaply but missed in search. The advocate conflated finding an interesting disagreement with finding a bug. Both errors are testable. Separate witness search, cue comprehension and preference discovery.

The objection also exposed a flaw in the proposed survey. If the survey reveals that an episode was replaced and the game hides it, the comparison changes information as well as format. Use equally informed arms for prediction. Reserve disclosure for a separate preference question.

**Still open.** Does personally moving something change what people notice? Can a puzzle outperform the best search procedure at fixed cost? Do people return when the experience has a natural ending? The swarm stays in conflict-of-thought mode under `tasks/2026-12-23-continuous-cot.den` until the operator stops it.