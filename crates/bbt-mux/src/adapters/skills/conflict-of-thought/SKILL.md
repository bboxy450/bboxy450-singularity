---
name: conflict-of-thought
description: On request, the Oracle steers a bounded swarm round of independent answers, competing predictions and evidence checks.
roles: [oracle]
---
# Conflict of thought

When the operator says “put the swarm into conflict of thought mode,” the Oracle opens one round on the current decision. State the question, the evidence everyone starts with and what decision the round will inform. “Return to collaboration” ends the round early. If the decision changes, close this round before opening another.

1. **Collect independent answers.** Send the same question and evidence to the participating seats through their existing task threads. Keep each seat’s role, scope and permissions. Ask for a claim, its strongest observation and a result that would change its mind. Collect first answers before sharing any of them. Prefer different models when available. With one seat, label its counterexample as a single-seat exercise.
2. **Find the consequential gap.** Compare the answers. Which assumption would lead the seats to take different actions? Put the competing predictions side by side. If the seats agree, test a premise they share. Agreement alone adds no evidence. Preserve any genuine disagreement.
3. **Test the predictions.** Have an owner run the smallest in-scope check that distinguishes them. Test the objection as carefully as the original claim. Record the observation, the claim it bears on and how far it changes confidence. If a check is unavailable or inconclusive, name the missing observation and keep the question open.
4. **Return to collaboration.** The Oracle sends the participating seats the outcome, the remaining uncertainty and the action their evidence supports. Close the round even when a seat was unavailable. A round ends inside its parent task. Use the existing task close-out, including `swarm.banish(task_path)`, only when the task itself is finished.

For example, two seats disagree about whether a setting affects running sessions. They identify different predictions for the same running session after a change. An owner changes the setting in a disposable session, compares the existing session with a newly opened one and reports which picked it up.

Inspired by the Money-Brain collision protocol, the Nexus ensemble notes and the treatment of doubt in *bboxs*. [Money-Brain, Protocol 5](https://github.com/bboxy450/dotagents/blob/f4b35186e9e39b5116a8e26446f6bb0e4d19e2c9/skills/money-brain-analysis/SKILL.md#protocol-5--collision-system) · [Nexus, ensemble subagent](https://github.com/Gonzih/nexus-research/blob/f18a9cd1e2871b70930d827ed70187821cfab3a7/NEXUS.md#integration-with-existing-nexus-architecture) · [bboxs, chapter 51](https://github.com/bboxy450/bboxs/blob/280d253783c87e8e021e78141fde149dec935fc4/books/lies.md#L1268)

Origin: bboxy450-singularity. [Attribution policy](https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md)
