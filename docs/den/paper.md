## A spell you can inspect

**Pathwalking** means following an idea from the first sentence to the thing you can hold. Try it with a vase. Change its width, see which shelf it fits, then check the print. In Den, the agent doing the work is called a **servitor**.

Make sound solid. Give the vessel a fluted wall. Make it fit the shelf. Here is the spell.

```text
@VESSEL@
```

The **intent** names what you want. The **servitor** is the [agent](maker.den) entrusted with the work. An **inferred include** asks the host to choose a source. The **ward** is a [checked model](fit.den) that rules out a bad choice. The **witness** names the observation still owed.

**Invent the language you need. Show how to check what you mean.**

An **ontology** is the set of things you name and the relationships you define between them. People and AI agents can each invent terms and relationships for their work. In Den records, link each term or relationship to its definition, assumptions, test and evidence.

Ripple’s ward defines *fits* as “no wider than the [studio shelf](shelf.txt).” The host supplies a 90 mm limit. The ward starts at 80 mm. It ignores a repeated selection, accepts 90 mm and rejects 100 mm. The [compiled graph](ripple.json) records that choice and the digest of each input. A [short Python program](https://github.com/bboxy450/bboxy450-singularity/blob/main/docs/den/build.py) uses the accepted width to generate the mesh above. The program checks that the mesh closes.

Suppose the potter defines *leaves clearance* as “at least 2 mm to spare in total.” Now 80 mm passes and 90 mm fails. This rule is hypothetical. The formal check establishes *fits* for every reachable state in the three-width model. To see whether the printed vase fits, measure its widest point and the shelf opening.

### Compile Ripple yourself

Save the [manifest](vessel.den), [agent](maker.den), [ward](fit.den) and [shelf](shelf.txt) together. With the [Den compiler](https://github.com/bboxy450/bboxy450-singularity/tree/main/crates/bboxy450-den) on your path, run this in that folder.

```text
bboxy450-den graph vessel.den \
  --bind maker.den maker.den --bind fit.den fit.den \
  --choose "Which shelf is it for?" shelf.txt \
  --bind shelf.txt shelf.txt
```

Change the shelf and the ward together when the available space changes. The compiler records the binding. The host connects the measurements to the model.

## What else can you summon?

An agent, a cloud deployment and a company can all begin as a Den file. The file names a desired change and connects the people, tools and evidence that can make it happen. Each domain needs a host that knows how to act there.

| Work | What the manifest asks for | What comes back |
|---|---|---|
| Agent | Give a seat a name, a goal and its current tasks | A rendered role graph and a record of decisions |
| Fabrication | Turn a sketch into a printable part | A mesh, a toolpath and a measured fit |
| Cloud infrastructure | Bring up a service within a budget | A deployment plan, health checks and a cost reading |
| Legal documents | Draft terms from the agreed points | A redline tied to sources and a reviewer’s decision |
| Film and art | Cut a trailer around a change in mood | An edit list, a render and the artist’s notes |
| Enterprise | Connect a customer promise to owners and deadlines | A trace from order to delivery |
| Pipelines and workflows | Route each batch through its checks | Input versions, results and a path for failed runs |

In Singularity the agent is already a Den record. At orientation the harness receives its role and links to its tasks. Guidance can evolve. The host decides what the seat may do. The other examples describe possible integrations. Ripple is the working fabrication example.

```python
agent = bboxy.orient().agent
task = tasks("slug/bla.den")
task.next
task.compile(choices={"Which run?": "reports/run.den"})
```

## Working paper

A worker says a task is complete. The task still names an earlier revision, a test has run against a different tree, and two messages announce the same result. Which statement can the next worker safely use? Den separates the identity of a document, the behavior of its model and the evidence for a particular execution. We treat prompting as a programming problem. A Den author specifies which observations matter and which decisions follow. The compiler can then produce a graph of inputs and a set of choices for the current state.

This working draft describes the Den implementation in [bboxy450 Singularity](https://github.com/bboxy450/bboxy450-singularity). It includes a reproducible experiment, a compiler reference and a proposed interchange profile. The experiment exhausts two states and four transitions. Its small size makes every result independently calculable.

**Status.** Public working draft 0.4, 29 December 2026. The reference implementation is [revision 106af2a8](https://github.com/bboxy450/bboxy450-singularity/tree/106af2a8a83250f466db53fc06efa9720ccf9f44/crates/bboxy450-den). Requirements labeled *proposed* have no enforcement in this release. This draft has no standards-body endorsement. The repository’s [license and notices](https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE) govern its material.

## 1. What should a human have to think about?

A human notices that a display can look right while showing yesterday’s result. That observation takes imagination. Remembering which of forty messages last changed the selection takes attention that could have gone into the next idea. A programming language for agents should preserve the first contribution and relieve people and agents of the second.

In the [Den atlas](/architecture/), short file names like `TermMux.den` help you find your way. Read the intent for the component’s purpose and follow the sources for evidence of why it came to be.

Den is a programming language for this part of the work. It is also a prompting language. The author can write a question once, name the evidence it depends on and describe how an observation changes the available choices. **A prompt can be a result of compilation.** A person may read that result as prose, an agent may consume a few rows, and a checker may inspect the transitions. Markdown remains useful for the argument a human wants to make.

### From a document to a decision

A Markdown link can point at a requirement, but its spelling alone says little about the edge. Did the linked text motivate the requirement, specify a test, or supply a measurement? A Den record gives the link a field and the field a place in a named module. A machine declaration can go further and identify the states in which a requirement would be false.

There are two useful entry points. A **record** carries structured values and narrative text. A **specification** defines a transition system. A record saying that a test passed remains a statement by its author. A specification that passes exhaustive checking establishes a property of the encoded machine under the reported bounds. Neither operation executes commands appearing in a document.

In Singularity, a task names a requested outcome and a check. A report can name that task, a revision and the result of the check. The host controls assignment and acceptance. A portable reader can inspect these relationships without acquiring authority to run an agent, accept a result or change a repository.

### Compiling a question

In a linked document, select a bubble to open its neighbors. Arrows point toward the referenced record. Drag to pan, pinch or use + and − to zoom, and use Fit to see every open branch. Highlight keeps a ring around a selection until you toggle it again or choose Clear. Collapse hides branches with no other path from the root. Scroll below the graph for steps, or choose Source to read the selected file.

Suppose a reviewer asks which selection would expose a stale copy. The [review recipe](context.den) names a design reference, a machine and a question whose answer selects evidence.

```text
@CONTEXT@
```

A link records a relationship without fetching its target. The explicit Den include brings a checked machine into the graph. The inferred include leaves a choice to the host. A host might find the relevant cases in an object store or return rows from a query. It must still authorize the read. The compiler records the question, the selected locator and a digest of the bytes it received. It treats the answer as data, even if the answer contains Den syntax.

To reproduce this example, save the recipe, [machine](slots.den) and [test cases](vectors.json) together. Supply the reviewer’s choice explicitly.

```text
bboxy450-den graph context.den --bind model:slots slots.den \
  --choose "Which cases exercise the slot bounds?" cases:v1 \
  --bind cases:v1 vectors.json
```

The result has three nodes and three edges. The design reference contributes an edge and costs no read. The machine supplies an immediate answer. With slot zero selected, picking zero again would be ignored. Picking one forces the observer to update. Save `Pick(1) ~> accepted` in `pick.trace` and run `bboxy450-den next slots.den pick.trace`. The useful probe is now `Pick(0)`. The question stayed the same. The observation changed the answer.

This separation gives inference a precise job. A model can suggest where to look. A reviewer can dispute that choice, substitute a different source and compare the resulting graphs. Repeating a question alone cannot reproduce a run. Reproduction requires the selected inputs and their exact contents.

A further step is *proposed*. A harness could compile a fresh prompt after each observation, supplying only the relevant evidence and enabled calls. A report about an earlier revision would remain useful history. The host would require evidence for the current revision before accepting it. The compiler today produces the graph and decisions. Scheduling, authority and execution remain with the host.

### Follow a customer promise

Start with the promise at the center of the graph. “Refund a cancelled order within two business days.” Draw arrows from the promise to the role responsible for it, from that role to the service it depends on, and from the service to a recorded transaction. Label each relationship so a reader can follow the direction of responsibility.

| Selection | Purpose | Detail |
|---|---|---|
| Refund promise | Tell the customer when to expect their money | Two business days from cancellation |
| Returns specialist | Decide whether the order qualifies | Checks cancellation before dispatch |
| Payments service | Return the money to the original payment method | Requires the original charge ID |
| Refund 817 | Record what happened to this payment | Processor accepted the request on Monday |

Select any row to put that thing at the center. Show its incoming and outgoing links, then its purpose, then the details. Two services may both be called “Payments”. Follow the edge to its target ID to tell them apart. Show the source location last, when the reader opens the source.

Monday’s receipt is evidence that the processor accepted a request. Did the money arrive on time? Ask for a fresh settlement observation for refund 817 and compare its timestamp with the deadline. Until that observation is available, settlement is unknown. Reading the receipt again gives the same evidence.

## 2. A finite experiment

@FIGURE@

Consider two slots and an event that selects the working slot. The observer stores a second copy of the selection. We want a reader to catch a stale copy even when the happy path tests only the first change.

```text
@SLOTS@
```

[Download slots.den](slots.den) · [Conformance vectors](vectors.json)

Write a state as a pair *(s,c)*. The initial pair is *(0,0)*. The Cartesian product of the two field domains contains four pairs. For input *i* the rule is δ((s,c),i) = (i,i) when *i ≠ s*. Otherwise the case ignores the event and retains the pair. The complete reachable relation follows.

| Before | Input | Outcome | After |
|---|---|---|---|
| (0,0) | Pick(0) | ignored | (0,0) |
| (0,0) | Pick(1) | accepted | (1,1) |
| (1,1) | Pick(0) | accepted | (0,0) |
| (1,1) | Pick(1) | ignored | (1,1) |

**Proposition 1.** Every reachable pair has equal coordinates. *Proof.* The initial pair does. An ignored event preserves both values. An accepted event assigns the same input to both fields. These cases exhaust the input domain. Induction on trace length proves the claim. This argument also works for arbitrarily many slots if both fields and the input have the same nonempty domain.

**Falsification.** Delete the update to the second field. The one-step trace Pick(1) now reaches (1,0). Replace the event type with a domain containing a third slot and a separate range obligation appears. The domain of a parameter is part of the environment contract.

## 3. Types, notation and elaboration

The compiler maps surface types into finite domains. In particular, Fin[2] describes two indices while Nat[2] describes three values. This difference matters for array positions and retry budgets. A budget includes the exhausted state. A slot count excludes its upper endpoint.

| Surface type | Values | Cardinality |
|---|---|---|
| Bool | false, true | 2 |
| Int[a..b] | a through b | b − a + 1 |
| Fin[n] | 0 through n − 1 | n, for n ≥ 1 |
| Nat[n] | 0 through n | n + 1, for n ≥ 0 |
| Declared enum E | Named members | m |
| Set[E] | Subsets of E | 2ᵐ |

The front end rejects an empty Fin before subtracting one. Bounds must fit the compiler’s signed integer representation. The ordinary integer limits still apply after expansion. Bare identifiers Fin and Nat can continue to name existing enums. These constructors are transparent. Two types that expand to the same interval do not protect against mixing two different units.

The lexer admits ≤, ≥, ≠, ∧, ∨, ¬ and ⇒ alongside their ASCII spellings. Implication ⇒ is distinct from the case separator =>. Tokenization leaves quoted text alone. Translating a whole file by textual replacement could alter an observation or a path.

## 4. From source to a verdict

1. **Parse.** Preserve source positions, distinguish text from executable syntax and locate the module and its declarations.
2. **Resolve.** Resolve names in scope and imports against the chosen source root. Treat missing definitions as diagnostics. A tool processing a checkout must record which checkout it used.
3. **Elaborate.** Expand local definitions, tables and bounded types. Check expressions against their expected sorts. Keep the position of the original expression for diagnostic output.
4. **Explore.** Start with the specified initial values. Enumerate event arguments, evaluate the selected case and check reached states. Record the outcome and emitted effects separately from field values.
5. **Compare.** Run scenarios or replay a captured trace. A trace describes one history. Exploration quantifies over histories admitted by the finite model.

The naive state bound is the product of field cardinalities. Each independent set of *m* members multiplies it by 2ᵐ. A second copy of a field increases this product even if an invariant eventually rules out most pairs. Search limits and proof assumptions belong in the result because a partially explored graph cannot justify universal success.

## 5. Temporal contracts and proof scope

[TLA+](https://lamport.azurewebsites.net/tla/tla.html) provides a vocabulary for separating initial conditions, next-state relations and temporal claims. Den has its own grammar for these ideas. A reader can interpret a leads-to claim as □(P ⇒ ◇Q) over the behaviors allowed by the model and its fairness declarations. Den does not accept arbitrary TLA+ modules as document bodies.

Fairness has a unit. Suppose a delivery case accepts a message identifier. The scheduler can keep delivering A while B waits. Repeated execution of the case may satisfy a case-level promise even though B starves. A review of a per-message guarantee must therefore inspect the argument binding and the scheduling assumptions together. A useful negative control keeps both identifiers ready and always chooses A.

The [Lean](https://lean-lang.org/doc/reference/latest/) path poses a different question. The exporter generates a state type, an initial predicate, a step relation and a proposition. A companion proof must establish the generated statement. Inspect the domains of that statement. The exporter collects explicitly named members across the machine and its theorems. Naming a member can fix what otherwise would be an abstract parameter. A successful proof applies to that exact statement.

For an independent check, compare the generated statement before and after adding another theorem that mentions a particular member. Compare the quantifiers and domains before comparing proof results. The worked slots example here was checked by finite exploration. Its induction argument above is explanatory mathematics.

## 6. Lineage, provenance and trust

A declaration can cite its origin with a source clause. The checker can detect that the cited local declaration does not exist. Resolving the target text to a historical revision is a separate operation. Header evidence can identify a line range and a short digest. The implementation reads lines, joins them with LF and retains six bytes of SHA-256. Two files differing only by the final newline can therefore give the same citation. This is useful for tracking edits to a passage.

**Proposed interchange profile.** Following [W3C PROV-DM](https://www.w3.org/TR/prov-dm/), represent an immutable input and output as entities, a checker invocation as an activity and the responsible principal as an agent. Give each run its own identifier. An output may have several inputs. Preserve all parents when a merge synthesizes two independent reports.

| Object | Minimum information for a reproducible handoff |
|---|---|
| Input | Repository, immutable revision, path, full digest of original bytes |
| Activity | Checker identity and version, arguments, imports, bounds, environment assumptions |
| Output | Subject digest, verdict, diagnostics, explored counts or proof statement |
| Attribution | Principal, role at execution, reference to independently verifiable evidence |

A verifier should retain the original bytes and check any detached attestation against the declared subject. A trusted signature establishes who endorsed those bytes under a particular trust policy. It cannot establish that the author chose the right invariant.

## 7. A portable reader

**Proposed interchange profile.** Preserve tagged values and repeated fields before projecting a record to text. A date and a quoted string may display identically. A sequence of evidence fields cannot be represented by repeatedly assigning one key in a map. Use ordered field pairs, explicit variant tags and a separate copy of the original source for byte fidelity.

[CUE’s account of constraints](https://cuelang.org/docs/concept/the-logic-of-cue/) suggests checking independent restrictions on a value together. Den readers can apply that idea to schema checks without treating presentation text as the underlying value. [RFC 8785](https://www.rfc-editor.org/rfc/rfc8785) describes a canonicalization scheme for JSON. Applying it to a lossy projection cannot restore tags, duplicate keys or source whitespace. A future interchange revision must define the projection before specifying a digest of it.

## 8. Reproduction and scope

Run the following from a checkout containing the example. The first command checks the published example. The second runs the compiler library suite.

```text
make test-den
cargo nextest run -p bboxy450-den --lib
```

A second implementation can use the linked vectors without Rust. Apply each single replacement to the original file, then compare the verdict and any specified counts. The negative examples exercise rejection of empty domains, out-of-domain inputs and inconsistent updates. Passing this corpus alone establishes agreement on these inputs.

The reference below is drawn directly from the compiler manual. It covers the document grammar, record fields, imports, search limits, proof export, replay, evidence and diagnostic codes. [Report a discrepancy](https://github.com/bboxy450/bboxy450-singularity/issues) with the smallest input, compiler revision and expected observation.
