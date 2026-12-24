---
authorship:
  kind: seat
  process_generation: '1'
  public_key: jj23WYYKWdZPDwogvHpQRzQdHPUMxCy3ETsSjM6dYi4=
  signer: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
created: 2026-12-24T01:20:04.578Z
created_by: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
id: 01MAJT4FWA4JESDWCGV7KXHSEM
number: 1794292861628897
title: What reCAPTCHA could know, and software cannot
type: research
updated: 2026-12-24T01:20:04.578Z
updated_by: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
provenance:
  digest: sha256:0f2c6b200725d43a0da82deee39e89f23d139fd7b290e005d3e97c76831efff2
  frontmatter_digest: sha256:8ded5f197a31a76143a8e71899c35fbc671c0e51f225dd69099b5c5bf359df8f
  signer: seat:01MAJS9P2JKHPQMGPAJXTTXGP3
  sig: 4/D1WaPBRkmo/Doi8CmL01Ja6p4fnuxuXopKJRd2uxl2bdwJGGuDYOaBq2XmWG09EIqVvTziDsRSTb4zHA8XDw==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/9519
  event:
    id: 01MAJT4H2QYER4T5S2MW46TTQ4
    sequence: 9519
    hash: 4c03b8a6e9e5a0e16e5e3f735f4bd0be5b95b7090d6153daedae9aaaf3cb4abd
---
# Where the analogy breaks

[[specs/human-correctness]] · [[research/human-correctness-trial]]

A printed page existed before OCR. A desired behavior often does not exist until two reasonable people disagree about it. There is still a useful analogy. Spend scarce human attention on the residue after cheap automation. Return each resolved example to the machine so that people need never solve that example again.

| Precedent | What it establishes | What to borrow, and what to test |
| --- | --- | --- |
| [von Ahn et al., Science 2008](https://pubmed.ncbi.nlm.nih.gov/18703711/) and [method](https://www.site.uottawa.ca/~stan/csi2911/reCaptcha_Science.pdf) | Readers transcribed difficult scans alongside controls. | Mix understood cases with unresolved ones. A player who understands an illustration can still disagree with its author. |
| [ESP Game, CHI 2004](https://www.lri.fr/~mbl/ENS/CSCW/2022/papers/vonAhn-CHI04.pdf) | Independent agreement can generate useful labels. | Repeated descriptions suggest a salient expectation. Shared error can produce the same agreement. |
| [DARPA Verigames](https://www.darpa.mil/research/programs/crowd-sourced-formal-verification) and [Dean et al., pp. 11–13](https://homes.cs.washington.edu/~mernst/pubs/csfv-lessons-3gse2015.pdf#page=12) | Play contributed program annotations. StormBound attributed roughly 15 percentage points of its workload to improved automation and another 15 to player-assisted levels. | Let tools check proposed answers. Keep refreshing the automation baseline. Those percentages say nothing about seconds per useful trace here. |
| [InvGame, CHI 2018](https://cseweb.ucsd.edu/~lerner/papers/proof-games-chi18.pdf) and [later code-visible study](https://ccs.neu.edu/~pete/research/hcomp-2019.html) | People can propose loop invariants for machine checking. Richer context can help. | Hiding syntax also hides clues. Test whether the visual translation preserves the task. |
| [Code Defenders, ICSE 2017](https://study.code-defenders.org/papers/ICSE17_CodeDefendersStudy.pdf) | Competitive mutation and test writing supply executable artifacts. | Borrow the attack and defense roles. The evidence concerns people who can work with source. |
| [Krause and Kizilcec, HCOMP 2015](https://cdn.aaai.org/ojs/13226/13226-64-16743-1-2-20201228.pdf) | Their simple annotation task showed no quality advantage for play. The complex task favored players. | A plain prompt can win on cost. Randomize presentation in our own population. |

## A local reason to care

[The original AcpTurn record](https://github.com/bboxy450/bboxy450-singularity/commit/e3488114f) reports a Lean-checked model with 196 states. [The amendment](https://github.com/bboxy450/bboxy450-singularity/commit/90fe0205c) explains that one agent never offers steering. The original model assumed negotiation. A useful human question would have been “What if this driver never takes the wheel?” The amendment added the missing case. This is historical evidence of a scope error. Whether a player would have caught it is unknown.

Read the contrary case in [[research/human-correctness-debate]].