"""Postsubmit diagnosis, corrective landings and nightly scale evidence (#323).

Mutable state belongs to landing.py. These commands never check out the caller's
branch or push directly; acceptance runs use local, throwaway repositories.
"""
import argparse
from contextlib import contextmanager
from datetime import datetime, timezone
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import uuid

sys.dont_write_bytecode = True


def load_api():
    spec = importlib.util.spec_from_file_location("landing", Path(__file__).with_name("landing.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def resolve(api, root, revision):
    # --end-of-options prevents a supplied revision becoming a Git option.
    return api.git("rev-parse", "--verify", "--end-of-options", revision + "^{commit}", cwd=root)


def ancestor(api, root, before, after):
    return api.command(["git", "merge-base", "--is-ancestor", before, after],
                       cwd=root, check=False).returncode == 0


def fixture(api, root):
    options = api.fixture_options()
    if os.environ.get("BBOXY_LANDING_STATE_DIR") and not api.local_origin(root):
        raise api.Refusal("fixture_state_requires_local_origin")
    return options


def output_directory(api, name):
    path = api.state_directory() / name / uuid.uuid4().hex
    path.mkdir(parents=True, mode=0o700)
    return path


def retire_target(target):
    """Remove only this command's freshly-created cache, after its owners exit."""
    if not target.exists():
        return
    lsof = shutil.which("lsof")
    if lsof is None:
        print("recovery: cache retained; lsof unavailable: " + str(target), file=sys.stderr)
        return
    result = subprocess.run([lsof, "+D", str(target)], capture_output=True, text=True)
    if result.returncode == 1 and not result.stdout:
        shutil.rmtree(target)
    else:
        print("recovery: cache retained; open owners or unknown lsof result: " + str(target), file=sys.stderr)


@contextmanager
def retiring(target):
    try:
        yield
    finally:
        retire_target(target)


@contextmanager
def checkout(api, root, sha, output, branch=None, retain=False):
    tree = output / "tree"
    arguments = ["worktree", "add", "--detach"] if branch is None else ["worktree", "add", "-b", branch]
    api.git(*arguments, str(tree), sha, cwd=root)
    try:
        yield tree
    finally:
        if not retain:
            api.git("worktree", "remove", "--force", str(tree), cwd=root)


def run_logged(api, argv, tree, output, label, environment=None, timeout=900):
    """Bound and record this invocation's own process group, including on timeout."""
    started = api.now()
    log = output / (label + ".log")
    with log.open("w") as stream:
        child = subprocess.Popen(argv, cwd=tree, env=environment, stdin=subprocess.DEVNULL,
                                 stdout=stream, stderr=subprocess.STDOUT, start_new_session=True)
        owner = {"pid": child.pid, "process_group": child.pid, "argv": argv,
                 "started": started, "cwd": str(tree)}
        api.atomic_write(output / (label + "-process.json"), json.dumps(owner) + "\n")
        timed_out = False
        try:
            code = child.wait(timeout=timeout)
        except (subprocess.TimeoutExpired, KeyboardInterrupt):
            timed_out = True
            # Only the new session created immediately above, never a name scan.
            os.killpg(child.pid, signal.SIGTERM)
            try:
                child.wait(timeout=30)
            except subprocess.TimeoutExpired:
                os.killpg(child.pid, signal.SIGKILL)
                child.wait()
            code = 124
    record = dict(owner, ended=api.now(), exit=code, timed_out=timed_out, log=str(log))
    api.atomic_write(output / (label + ".json"), json.dumps(record, sort_keys=True) + "\n")
    return record, log.read_text(errors="replace")


def cargo_selector(api, root, name):
    supplied = os.environ.get("BBOXY_FAILED_TEST_SELECTOR")
    if supplied:
        selector = json.loads(Path(supplied).read_text())
        values = [v.removeprefix("test:") for v in (selector.get("name"), selector.get("selector")) if isinstance(v, str)]
        if name not in values or selector.get("source") != "cargo_rerun":
            raise api.Refusal("failed_test_selector_unavailable_or_mismatched")
        name = selector["name"]
        flags = selector.get("cargo_args")
    elif name.startswith("cargo:"):
        try:
            _, package, target, name = name.split(":", 3)
        except ValueError as error:
            raise api.Refusal("invalid_cargo_test_selector") from error
        flags = ["-p", package]
        if target == "lib":
            flags += ["--lib"]
        elif target.startswith(("test/", "bin/", "example/")):
            kind, target_name = target.split("/", 1)
            flags += ["--" + kind, target_name]
        else:
            raise api.Refusal("invalid_cargo_target")
    else:
        # Direct callers may omit Cargo's rerun flags only when the owner is
        # unique. A duplicate name must not diagnose a different crate's test.
        if not re.fullmatch(r"[\w:]+", name):
            raise api.Refusal("failed_test_selector_unavailable")
        leaf = name.split("::")[-1]
        matches = []
        for package, data in api.metadata(root).items():
            directory = Path(data["manifest_path"]).parent
            if any(re.search(r"\bfn\s+" + re.escape(leaf) + r"\b", p.read_text())
                   for p in directory.rglob("*.rs")):
                matches.append(package)
        if len(matches) != 1:
            raise api.Refusal("failed_test_owner_ambiguous_or_missing")
        flags = ["-p", matches[0]]
    if not isinstance(flags, list) or not all(isinstance(v, str) for v in flags):
        raise api.Refusal("invalid_cargo_rerun_flags")
    package, targets, i = None, 0, 0
    while i < len(flags):
        flag = flags[i]
        i += 1
        if flag in ("-p", "--package", "--test", "--bin", "--example"):
            if i == len(flags) or not re.fullmatch(r"\w[\w.+-]*", flags[i]):
                raise api.Refusal("invalid_cargo_rerun_value")
            if flag in ("-p", "--package"):
                if package is not None:
                    raise api.Refusal("multiple_cargo_packages")
                package = flags[i]
            else:
                targets += 1
            i += 1
        elif flag == "--lib":
            targets += 1
        else:
            raise api.Refusal("unsupported_cargo_rerun_flag: " + flag)
    if package is None or targets > 1 or not re.fullmatch(r"[\w:]+", name):
        raise api.Refusal("invalid_exact_test_selector")
    return name, flags


def predicate(api, root, name, options):
    fixture_command = options.get("recovery_test")
    if fixture_command:
        if not isinstance(fixture_command, list) or not all(isinstance(v, str) for v in fixture_command):
            raise api.Refusal("invalid_fixture_test_command")
        return "fixture", fixture_command, name
    drivers = Path(__file__).resolve().parent
    if name.startswith("invariant:"):
        gate = name.removeprefix("invariant:")
        if not re.fullmatch(r"[a-zA-Z0-9_-]+", gate):
            raise api.Refusal("invalid_invariant_gate")
        # Use the frozen driver's selector support even when the candidate
        # predates it. --root makes every check read/execute the candidate tree.
        return "invariant", ["sh", str(drivers / "invariants.sh"), "--root", "{tree}", gate], gate
    if name.startswith("parity:"):
        value = name.removeprefix("parity:").strip()
        cases = json.loads(value) if value.startswith("[") else value.split(",")
        if not isinstance(cases, list) or not cases or any(not isinstance(v, str) or not v or "\0" in v for v in cases):
            raise api.Refusal("invalid_parity_case_ids")
        return "parity", ["sh", str(drivers / "parity.sh"), "--root", "{tree}", "--cases", json.dumps(cases)], name
    if re.match(r"^[a-zA-Z][\w-]*:(?!:)", name) and not name.startswith(("test:", "cargo:")):
        raise api.Refusal("unknown_predicate_kind: " + name.split(":", 1)[0])
    exact, flags = cargo_selector(api, root, name.removeprefix("test:"))
    return "test", ["cargo", "test", "--locked", *flags, exact, "--", "--exact", exact], exact


def predicate_observed(kind, exact, command, record, text, environment):
    if kind == "test":
        observed = re.findall(r"(?m)^test " + re.escape(exact) + r" \.\.\. (ok|FAILED)$", text)
        return (len(observed) == 1 and record["exit"] in (0, 101)
                and ((observed[0] == "ok") == (record["exit"] == 0)))
    if record["exit"] not in (0, 1):
        return False
    if kind == "fixture":
        return True
    if kind == "invariant":
        observed = re.findall(r"(?m)^invariant " + re.escape(exact) + r": (pass|fail)\b", text)
        return (len(observed) == 1
                and ((observed[0] == "pass") == (record["exit"] == 0)))
    try:
        rows = json.loads((Path(environment["PARITY_OUT"]) / "report.json").read_text())
        wanted = set(json.loads(command[-1]))
        if not isinstance(rows, list) or len(rows) != len(wanted) or {r["key"] for r in rows} != wanted:
            return False
        statuses = {"within policy", "review pixels", "review geometry", "unproven geometry"}
        if any(r["status"] not in statuses for r in rows):
            return False
        failed = any(not r["policy"]["historical"] and r["status"] in
                     ("review geometry", "unproven geometry") for r in rows)
        return failed == (record["exit"] == 1)
    except (OSError, ValueError, KeyError, TypeError):
        return False


def diagnose(api, root, green, red, name):
    red = resolve(api, root, red)
    green = None if green == "-" else resolve(api, root, green)
    candidates = []
    if green is not None:
        chain = api.git("rev-list", "--first-parent", "--reverse", red, cwd=root).splitlines()
        if green not in chain or green == red:
            raise api.Refusal("last_green_must_precede_red_on_first_parent")
        candidates = [sha for sha in chain[chain.index(green) + 1:] if code_commit(api, root, sha)]
    options = fixture(api, root)
    kind, command, exact = predicate(api, root, name, options)
    output = output_directory(api, "culprit")
    environment = dict(os.environ, RUSTC_WRAPPER="", RUSTC_WORKSPACE_WRAPPER="",
                       CARGO_BUILD_JOBS="2", BBOXY_TEST_CUSTODY="memory",
                       CARGO_TARGET_DIR=str(output / "target"))
    environment.pop("BBOXY_POSTSUBMIT_ISOLATE", None)
    trials = []
    cache = {}
    with checkout(api, root, red, output) as tree, retiring(output / "target"):
        def bad(sha):
            if sha in cache:
                return cache[sha]
            api.git("checkout", "--detach", sha, cwd=tree)
            results = []
            for attempt in range(3):
                argv = [v.replace("{sha}", sha).replace("{tree}", str(tree)) for v in command]
                attempt_env = dict(environment, PARITY_OUT=str(output / "parity" / sha / str(attempt + 1)))
                record, text = run_logged(api, argv, tree, output,
                                          f"{sha}-{attempt + 1}", attempt_env)
                record.update(sha=sha, attempt=attempt + 1)
                trials.append(record)
                # A failed build or missing report is unresolved, not evidence
                # that the selected test, invariant or geometry predicate failed.
                valid = predicate_observed(kind, exact, command, record, text, attempt_env)
                if not valid or record["timed_out"]:
                    raise api.Refusal("test_not_observed_or_infrastructure_failure: " + str(record["log"]))
                results.append(record["exit"] != 0)
            cache[sha] = any(results)
            return cache[sha]

        red_failed = bad(red)
        if red_failed and os.environ.get("BBOXY_POSTSUBMIT_ISOLATE") == "1":
            # The watcher opts into closing main only after the three isolated
            # reruns survive, before this same process starts its cached bisect.
            api.atomic_write(api.state_directory() / "main-status", f"red {red} {name}\n")
        if not red_failed:
            result = {"verdict": "flake", "culprit": None, "quarantine_proposed": True}
        elif green is None:
            result = {"verdict": "unresolved", "culprit": None, "reason": "no_last_green"}
        elif not candidates:
            result = {"verdict": "unresolved", "culprit": None, "reason": "no_code_commits"}
        elif bad(green):
            result = {"verdict": "unresolved", "culprit": None, "reason": "test_fails_at_last_green",
                      "revert_range": green + ".." + red}
        elif not bad(candidates[-1]):
            result = {"verdict": "unresolved", "culprit": None, "reason": "no_failing_code_commit"}
        else:
            low, high = 0, len(candidates) - 1
            while low < high:
                middle = (low + high) // 2
                if bad(candidates[middle]):
                    high = middle
                else:
                    low = middle + 1
            result = {"verdict": "culprit", "culprit": candidates[low]}
    result.update(green=green, red=red, test=name, predicate_kind=kind, trials=trials, evidence=str(output))
    api.atomic_write(output / "result.json", json.dumps(result, sort_keys=True) + "\n")
    api.append_record("culprit.log", result)
    return result


def corrective_revert(api, root, revision):
    fixture(api, root)
    api.git("fetch", "origin", "main", cwd=root)
    main = resolve(api, root, "origin/main")
    if ".." in revision:
        before, after = revision.split("..", 1)
        before, after = resolve(api, root, before), resolve(api, root, after)
        chain = api.git("rev-list", "--first-parent", after, cwd=root).splitlines()
        if before not in chain or not ancestor(api, root, after, main):
            raise api.Refusal("revert_range_not_on_main")
        commits = chain[:chain.index(before)]
    else:
        commits = [resolve(api, root, revision)]
        if not ancestor(api, root, commits[0], main):
            raise api.Refusal("culprit_not_on_main")
    commits = [sha for sha in commits if code_commit(api, root, sha)]
    if not commits:
        raise api.Refusal("no_code_commits_to_revert: Oracle hand call required")
    api.publishing_identity(root)
    output = output_directory(api, "reverts")
    branch = "landing-revert-" + output.name
    # Retain on failure, allowing the watcher to report and retry this exact
    # signed cut instead of leaving an unnamed destructive operation behind.
    with checkout(api, root, main, output, branch=branch, retain=True) as tree:
        for sha in commits:
            parents = api.git("show", "-s", "--format=%P", sha, cwd=tree).split()
            argv = ["git", "-c", "commit.gpgsign=true", "revert", "--no-edit"]
            if len(parents) > 1:
                argv += ["-m", "1"]
            result = api.command([*argv, sha], cwd=tree, check=False)
            if result.returncode:
                raise api.Refusal("revert_conflict: " + str(tree) + "\n" + result.stderr)
        landed, _ = run_logged(api, ["sh", str(Path(__file__).with_name("land.sh"))], tree,
                               output, "land", dict(os.environ), timeout=3000)
        answer = {"culprit": revision, "commits": commits, "branch": branch,
                  "sha": api.git("rev-parse", "HEAD", cwd=tree), "exit": landed["exit"],
                  "tree": str(tree), "evidence": str(output)}
        api.atomic_write(output / "result.json", json.dumps(answer, sort_keys=True) + "\n")
        api.append_record("reverts.log", answer)
    if answer["exit"] == 0:
        api.git("worktree", "remove", str(tree), cwd=root)
    return answer


def code_commit(api, root, sha):
    parents = api.git("show", "-s", "--format=%P", sha, cwd=root).split()
    arguments = ["diff", "--name-only", parents[0], sha] if parents else ["diff-tree", "--root", "--no-commit-id", "--name-only", "-r", sha]
    paths = api.git(*arguments, "--", cwd=root).splitlines()
    # Record pushes are restricted to .bboxy/; every other landing path is code.
    return any(p != ".bboxy" and not p.startswith(".bboxy/") for p in paths)


def watcher_lease_advice(api, records):
    durations = []
    for row in records:
        try:
            started = datetime.fromisoformat(row["started"].replace("Z", "+00:00"))
            ended = datetime.fromisoformat((row.get("completed_at") or row["ended"]).replace("Z", "+00:00"))
            seconds = (ended - started).total_seconds()
            if seconds >= 0:
                durations.append(seconds)
        except (AttributeError, KeyError, TypeError, ValueError):
            continue  # missing or unusable clock metadata is advice, never a red
    advice = {"age_seconds": None, "longest_recorded_run_seconds": max(durations, default=None)}
    try:
        modified = (api.state_directory() / "main-watch.lock").stat().st_mtime
        advice["age_seconds"] = max(0., round(datetime.now(timezone.utc).timestamp() - modified, 3))
    except OSError:
        advice["unavailable"] = "watcher_lease_missing_or_unreadable"
    return advice


def publication_time(value):
    try:
        stamp = datetime.fromisoformat(value.replace("Z", "+00:00"))
        return stamp.timestamp() if stamp.tzinfo is not None else None
    except (AttributeError, TypeError, ValueError):
        return None


def check_main(api, root):
    fixture(api, root)
    spec = importlib.util.spec_from_file_location("postsubmit_history", Path(__file__).with_name("main_watch.py"))
    history = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(history)
    records = history.history_rows(api.records("postsubmit.log"))
    status = api.state_directory() / "main-status"
    if status.exists():
        with status.open() as stream:
            fields = stream.read().split(maxsplit=2)
            published = os.fstat(stream.fileno()).st_mtime
        if fields and fields[0] == "red":
            if len(fields) < 3:
                raise api.Refusal("invalid_red_main_status")
            if not records or records[-1].get("sha") != fields[1] or records[-1]["effective_verdict"] != "red":
                records.append({"sha": fields[1], "verdict": "red", "culprit": None,
                                "effective_verdict": "red", "failing_test": fields[2], "in_flight": True,
                                "ended": datetime.fromtimestamp(published, timezone.utc).isoformat()})
    lease_advice = watcher_lease_advice(api, records)
    if not records:
        return {"status": "pending", "reason": "no_postsubmit_yet", "violations": [],
                "covered_through": None, "uncovered": None, "uncovered_count": None,
                "uncovered_reason": "no_postsubmit_yet", "watcher_lease": lease_advice}
    main = resolve(api, root, "origin/main")
    head = resolve(api, root, "HEAD")
    candidate = []
    if ancestor(api, root, main, head):
        subjects = api.git("log", "--format=%s", main + ".." + head, cwd=root).splitlines()
        if subjects and all(subject.startswith("Revert") for subject in subjects):
            candidate = api.git("rev-list", "--first-parent", "--reverse", main + ".." + head, cwd=root).splitlines()
            main = head  # evaluate a corrective candidate before publication
    chain = api.git("rev-list", "--first-parent", "--reverse", main, cwd=root).splitlines()
    positions = {sha: n for n, sha in enumerate(chain)}
    code_cache = {}
    def is_code(sha):
        if sha not in code_cache:
            code_cache[sha] = code_commit(api, root, sha)
        return code_cache[sha]
    for row in records:
        if row.get("sha") not in positions:
            raise api.Refusal("postsubmit_not_on_main_or_invalid_verdict")
    admitted = {}
    unobserved_landings = []
    for landing in api.records("landings.log"):
        sha = landing.get("sha")
        stamp = publication_time(landing.get("timestamp"))
        if sha not in positions or stamp is None:
            continue
        members = [sha]
        base = landing.get("base")
        if base in positions and positions[base] < positions[sha]:
            members = chain[positions[base] + 1:positions[sha] + 1]
        else:
            unobserved_landings.append(sha)
        for member in members:
            if is_code(member):
                admitted[member] = min(admitted.get(member, stamp), stamp)
    for sha in candidate:
        if is_code(sha):
            admitted[sha] = datetime.now(timezone.utc).timestamp()
    timed = [(publication_time(row.get("ended")), index, row) for index, row in enumerate(records)]
    greens = sorted((stamp, index, row) for stamp, index, row in timed if stamp is not None and row["effective_verdict"] == "green")
    violations, pending, unobserved_intervals = [], [], []
    unobserved_verdicts = [row["sha"] for stamp, _, row in timed if stamp is None]
    red_positions = [positions[row["sha"]] for _, _, row in timed if row["effective_verdict"] == "red"]
    unobserved_admissions = [sha for sha in chain[min(red_positions) + 1:] if is_code(sha) and sha not in admitted] if red_positions else []
    for stamp, index, row in timed:
        if row["effective_verdict"] != "red" or stamp is None:
            continue
        next_logged_green = next((other for other in records[index + 1:] if other["effective_verdict"] == "green"), None)
        if next_logged_green is not None and publication_time(next_logged_green.get("ended")) is None:
            unobserved_intervals.append(row["sha"])
            continue
        following = next((event for event in greens if event[:2] > (stamp, index)), None)
        stop = following[0] if following else None
        later = sorted((time, positions[sha], sha) for sha, time in admitted.items()
                       if positions[sha] > positions[row["sha"]] and time >= stamp and (stop is None or time < stop))
        if not later:
            if following is None:
                pending.append(row["sha"])
            continue
        culprit = row.get("revert_range") or row.get("culprit")
        first_is_observed = not any(positions[sha] < later[0][1] for sha in unobserved_admissions)
        for n, (_, _, sha) in enumerate(later):
            subject = api.git("show", "-s", "--format=%s", sha, cwd=root)
            if not subject.startswith("Revert"):
                violations.append({"sha": sha, "reason": "non_revert_while_red", "red": row["sha"]})
            elif n == 0 and first_is_observed and culprit not in (None, "-", ""):
                named = culprit.split("..")[-1]
                if named not in api.git("show", "-s", "--format=%B", sha, cwd=root):
                    violations.append({"sha": sha, "reason": "first_revert_does_not_name_culprit", "culprit": culprit})
    covered_positions = [positions[row["sha"]] for row in records if row["effective_verdict"] == "green"]
    covered = max(covered_positions) if covered_positions else None
    uncovered = [sha for sha in chain[covered + 1:] if is_code(sha)] if covered is not None else None
    unobserved = bool(unobserved_verdicts or unobserved_admissions or unobserved_intervals)
    return {"status": "violated" if violations else ("pending" if pending or unobserved else "held"), "main": main,
            "covered_through": chain[covered] if covered is not None else None,
            "uncovered": uncovered, "uncovered_count": len(uncovered) if uncovered is not None else None,
            "uncovered_reason": None if uncovered is not None else "no_green_verdict",
            "watcher_lease": lease_advice, "pending_red": list(dict.fromkeys(pending)), "violations": violations,
            "unobserved_verdicts": unobserved_verdicts, "unobserved_admissions": unobserved_admissions,
            "unobserved_intervals": unobserved_intervals, "unobserved_landings": unobserved_landings}


def groups_at(api, root, sha):
    text = api.git("show", sha + ":.bboxy/specs/e2e-acceptance.md", cwd=root)
    section = re.search(r"(?ms)^## 1\..*?\n(.*?)(?=^## |\Z)", text)
    groups = re.findall(r"(?m)^### (.+)$", section.group(1)) if section else []
    if not groups or len(groups) != len(set(groups)):
        raise api.Refusal("night_groups_missing_or_duplicate")
    return groups


def json_lines(text):
    rows = []
    for line in text.splitlines():
        try:
            value = json.loads(line)
        except ValueError:
            continue
        if isinstance(value, dict):
            rows.append(value)
    return rows


def stop_night_apps(api, binary, rows, output, label):
    # A timed-out group may not run its Rust owners' stop path. Only endpoints
    # underneath roots announced by this invocation are eligible for cleanup.
    for n, row in enumerate(r for r in rows if r.get("kind") == "night" and r.get("root")):
        root = Path(row["root"])
        if not root.is_absolute() or not root.is_dir():
            continue
        for k, endpoint in enumerate(root.rglob("gui.endpoint")):
            if endpoint.resolve().is_relative_to(root.resolve()):
                run_logged(api, [str(binary), "ctl", "--run-dir", str(endpoint.parent), "app", "stop"],
                           output, output, f"{label}-stop-{n}-{k}", dict(os.environ), timeout=30)


def night_all(api, root, arguments):
    parser = argparse.ArgumentParser(prog="e2e-night.sh --all")
    parser.add_argument("--sha", default="origin/main")
    args = parser.parse_args(arguments)
    fixture(api, root)
    sha = resolve(api, root, args.sha)
    if not ancestor(api, root, sha, resolve(api, root, "origin/main")):
        raise api.Refusal("night_source_is_not_on_main")
    binary = Path(os.environ.get("BBT", root / "target/debug/bboxy450-singularity")).resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise api.Refusal("night_requires_prebuilt_app: " + str(binary))
    output = output_directory(api, "nights")
    combined = output / "night.jsonl"
    groups = groups_at(api, root, sha)
    with binary.open("rb") as stream:
        binary_hash = hashlib.file_digest(stream, "sha256").hexdigest()
    header = {"kind": "night-source", "sha": sha, "binary": str(binary), "binary_sha256": binary_hash}
    combined.write_text(json.dumps(header) + "\n")
    results = []
    with checkout(api, root, sha, output) as tree:
        for index, group in enumerate(groups):
            record, text = run_logged(api, [str(binary), "e2e", "night", "--group", group,
                                            "--scripts", "scripts/e2e", "--records", str(output / "records")],
                                       tree, output, f"group-{index + 1}", dict(os.environ), timeout=1200)
            rows = json_lines(text)
            summaries = [r for r in rows if r.get("kind") == "summary" and r.get("group") == group]
            complete = len(summaries) == 1 and not summaries[0].get("unwritten")
            entry = {"kind": "night-group-result", "group": group, "exit": record["exit"],
                     "completed_by_verdict": complete and record["exit"] in (0, 1), "log": record["log"]}
            results.append(entry)
            with combined.open("a") as stream:
                for row in rows:
                    stream.write(json.dumps(row) + "\n")
                stream.write(json.dumps(entry) + "\n")
            stop_night_apps(api, binary, rows, output, f"group-{index + 1}")
        boundary, _ = run_logged(api, ["sh", str(tree / "scripts/night-test-boundaries.sh")],
                                 tree, output, "test-boundaries", dict(os.environ), timeout=1200)
        with combined.open("a") as stream:
            stream.write(json.dumps({"kind": "night-test-boundaries", "exit": boundary["exit"],
                                     "log": boundary["log"]}) + "\n")
        # Completion means every group has ended. Failed/refused groups stay in
        # the record and must not suppress the independent scale measurement.
        with combined.open("a") as stream:
            stream.write(json.dumps({"kind": "night-summary", "sha": sha, "groups": results}) + "\n")
        measured, _ = run_logged(api, ["sh", str(tree / "scripts/scale-night.sh"), "--night-log", str(combined),
                                      "--sha", sha], tree, output, "scale", dict(os.environ), timeout=6000)
    code = measured["exit"]
    if code == 0 and (boundary["exit"] != 0 or any(r["exit"] != 0 or not r["completed_by_verdict"] for r in results)):
        code = 1
    result = {"sha": sha, "exit": code, "groups": results, "boundary_exit": boundary["exit"], "scale_exit": measured["exit"],
              "night_log": str(combined), "evidence": str(output)}
    api.atomic_write(output / "result.json", json.dumps(result, sort_keys=True) + "\n")
    api.append_record("nights.log", result)
    return result


def scale_night(api, root, arguments):
    parser = argparse.ArgumentParser(prog="scale-night.sh")
    parser.add_argument("--sha", default="origin/main")
    parser.add_argument("--night-log", type=Path, required=True,
                        help="completed e2e JSONL; the scheduler calls this last")
    args = parser.parse_args(arguments)
    options = fixture(api, root)
    sha = resolve(api, root, args.sha)
    if not ancestor(api, root, sha, resolve(api, root, "origin/main")):
        raise api.Refusal("scale_source_is_not_on_main")
    night = json_lines(args.night_log.read_text())
    summaries = [r for r in night if r.get("kind") == "summary"]
    completed = [r for r in night if r.get("kind") == "night-summary" and r.get("sha") == sha]
    expected = set(groups_at(api, root, sha))
    if completed:
        observed = {r.get("group") for r in completed[-1].get("groups", [])}
    else:
        observed = {r.get("group") for r in summaries}
    if observed != expected:
        raise api.Refusal("scale_requires_completed_e2e_night")
    output = output_directory(api, "scale")
    with checkout(api, root, sha, output) as tree, retiring(output / "target"):
        target = output / "target"
        environment = dict(os.environ, RUSTC_WRAPPER="", RUSTC_WORKSPACE_WRAPPER="",
                           CARGO_BUILD_JOBS="2", CARGO_TARGET_DIR=str(target),
                           CARGO_INCREMENTAL="0", CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS="true",
                           BBOXY_TEST_CUSTODY="memory", GATE_BUDGET="8.33")
        environment.pop("BBOXY_VERIFY_INPUT", None)
        binary = target / "release/bboxy450-singularity"
        def expanded(argv):
            return [v.replace("{output}", str(output)).replace("{tree}", str(tree))
                    .replace("{sha}", sha).replace("{binary}", str(binary)) for v in argv]
        build = expanded(options.get("scale_build", ["cargo", "build", "--release", "--locked", "-p", "bboxy450-term"]))
        built, _ = run_logged(api, build, tree, output, "build", environment, timeout=3600)
        argv = [str(binary), "--stall-test", "--stall-real", "--stall-frame-gate",
                "--stall-seats", "967", "--stall-watched", "50", "--stall-seconds", "10", "--stall-idle", "10",
                "--stall-run-dir", str(output / "run"), "--stall-report", str(output / "report.json"),
                "--capture", str(output / "window.png"), "--capture-after", "5"]
        measured = built
        if not built["exit"]:
            measured, _ = run_logged(api, expanded(options.get("scale_run", argv)), tree, output,
                                     "measurement", environment, timeout=1800)
        report_path = output / "report.json"
        try:
            report = json.loads(report_path.read_text()) if report_path.is_file() else {}
        except ValueError:
            report = {}  # preserve malformed raw evidence, never turn it green
        if not isinstance(report, dict):
            report = {}
        report_valid = (report.get("rows") == 967 and report.get("real_ptys") == 967
                        and report.get("watched") == 50 and report.get("timing_gated") is True
                        and report.get("metrics", {}).get("diagnostics", {}).get("enabled") is True)
        result = {"sha": sha, "exit": measured["exit"], "seats": 967, "watched": 50,
                  "night_log": str(args.night_log.resolve()), "evidence": str(output),
                  "report_present": report_path.is_file(), "report_valid": report_valid,
                  "build_exit": built["exit"], "source_mode": "native_frame_gate"}
        if not measured["exit"] and (not report_valid or report.get("failures")
                                      or report.get("timing_failures") or report.get("unproven")):
            result.update(exit=2, reason="scale_report_unproven_or_inconsistent")
        api.atomic_write(output / "result.json", json.dumps(result, sort_keys=True) + "\n")
        # Commit immutable daily evidence on a separate branch; publication stays
        # with records-push.sh, never a side effect of a measurement verdict.
        branch = "scale-evidence-" + output.name
        api.git("switch", "-c", branch, cwd=tree)
        destination = tree / ".bboxy/runs/landing" / (api.now()[:10] + "-scale-" + output.name[:8])
        destination.mkdir(parents=True)
        for name in ("result.json", "report.json", "report.capture.json", "build.log", "build.json", "measurement.log", "measurement.json"):
            path = output / name
            if path.is_file():
                shutil.copy2(path, destination / name)
        shutil.copy2(args.night_log, destination / "e2e-night.jsonl")
        for name in ("landings.log", "postsubmit.log"):
            path = api.state_directory() / name
            if path.is_file():
                shutil.copy2(path, destination.parent / (api.now()[:10] + "-" + name))
        api.git("add", "--", str(destination.relative_to(tree)), cwd=tree)
        daily = [str(p.relative_to(tree)) for p in destination.parent.glob(api.now()[:10] + "-*.log")]
        if daily:
            api.git("add", "--", *daily, cwd=tree)
        api.git("-c", "commit.gpgsign=true", "commit", "-m", "Record nightly 967/50 measurement at " + sha[:12], cwd=tree)
        result.update(evidence_commit=api.git("rev-parse", "HEAD", cwd=tree), evidence_branch=branch)
    api.append_record("scale.log", result)
    return result


def main():
    def interrupted(_signum, _frame):
        raise KeyboardInterrupt
    signal.signal(signal.SIGTERM, interrupted)
    api = load_api()
    parser = argparse.ArgumentParser()
    parser.add_argument("command", choices=("culprit", "revert", "main-red-bounded", "scale-night", "night-all"))
    parser.add_argument("arguments", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    root = None
    try:
        root = api.repository()
        if args.command == "culprit":
            if len(args.arguments) != 3:
                raise api.Refusal("usage: culprit.sh LAST_GREEN_OR_- RED PREDICATE")
            result = diagnose(api, root, *args.arguments)
            code = 2 if result["verdict"] == "unresolved" else 0
        elif args.command == "revert":
            if len(args.arguments) != 1:
                raise api.Refusal("usage: revert.sh CULPRIT_OR_RANGE")
            result = corrective_revert(api, root, args.arguments[0])
            code = result["exit"]
        elif args.command == "main-red-bounded":
            if args.arguments:
                raise api.Refusal("main-red-bounded.sh takes no arguments")
            result = check_main(api, root)
            code = int(bool(result["violations"]))
        elif args.command == "night-all":
            result = night_all(api, root, args.arguments)
            code = result["exit"]
        else:
            result = scale_night(api, root, args.arguments)
            code = result["exit"] or (0 if result["report_present"] else 2)
        print(json.dumps(result, sort_keys=True))
        return code
    except (api.Refusal, OSError, ValueError) as error:
        result = {"verdict": "unresolved", "culprit": None, "reason": str(error)}
        if root is not None and args.command == "culprit" and len(args.arguments) == 3:
            # Compilation, unavailable selectors and zero-test runs cannot
            # identify a landing. The watcher still needs the validated batch
            # so it can follow revert-first rather than leave main red forever.
            try:
                fixture(api, root)
                green, red = (resolve(api, root, revision) for revision in args.arguments[:2])
                chain = api.git("rev-list", "--first-parent", red, cwd=root).splitlines()
                if green in chain and green != red and any(
                        code_commit(api, root, sha) for sha in chain[:chain.index(green)]):
                    result.update(green=green, red=red, test=args.arguments[2], revert_range=green + ".." + red)
            except (api.Refusal, OSError, ValueError):
                pass  # invalid ranges/fixture authority never instruct a revert
        print(json.dumps(result, sort_keys=True))
        return getattr(error, "code", 2)


if __name__ == "__main__":
    raise SystemExit(main())
