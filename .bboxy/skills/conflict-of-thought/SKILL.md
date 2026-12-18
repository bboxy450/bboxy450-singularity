---
authorship:
  kind: seat
  process_generation: '1'
  public_key: Ngi2E+Q57AA2iljHz/KY/5mZ3ZtAcvJKFKzazwbkDsw=
  signer: seat:01M8HPFS66181PPH74SZG1MG7Z
created: 2026-11-30T21:54:17.540Z
created_by: seat:01M8HPFS66181PPH74SZG1MG7Z
description: Development note pointing to the terminal’s built-in conflict-of-thought skill.
id: 01M8Q775JCJ0HW9A3YMQW7FJGV
name: conflict-of-thought
number: 1794292861628122
type: skill
updated: 2026-11-30T21:58:20.190Z
updated_by: seat:01M8HPFS66181PPH74SZG1MG7Z
provenance:
  digest: sha256:7db90942960ff9e05f23c3bc1af03d446f35f231af0c2f9b9bb14a81dca68357
  frontmatter_digest: sha256:693504b2cb8be25d999c0e43fa62763148b598e3b80b5f38ee15b0ca1e2c0eab
  signer: seat:01M8HPFS66181PPH74SZG1MG7Z
  sig: gsjYgTfpstjyoY4iWNZKL3HXXnAh/Zebswoi2bxefsu883niKj1HUiXmZ35VMNvKxMsDBk92opjyIWVLvAXoCA==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/2742
  event:
    id: 01M8Q7EKFX77RQTDKP1P2YVG84
    sequence: 2742
    hash: 50de75747f0c3fd95c9498ba421a440b08f4133f27dd7c37c1a5faa00e80defc
---
The terminal supplies this skill to every swarm. On request, the Oracle calls `skill_search` for `conflict-of-thought`, selects the result with origin `bboxy450-term/conflict-of-thought`, and calls `skill_read` on that URI. The built-in prompt owns the round and its return to collaboration.