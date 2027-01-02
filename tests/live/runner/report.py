# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 Margen67
"""results.json for programs, summary.md for people."""
import json

from . import judge


def write(out, mode, seed, results, chosen, failed, unstable, coverage, seconds, extra=()):
    passed = [n for n in chosen if n not in failed and n not in unstable]
    data = {
        "mode": mode,
        "seed": seed,
        "seconds": round(seconds),
        "passed": passed,
        "failed": {n: {"reasons": r, "again": f"python tests/live/run.py{' ' + mode if mode != 'quick' else ''} --only \"{n}\" --seed {seed}"}
                   for n, r in failed.items()},
        "unstable": unstable,
        "extra": list(extra),
        "starts": results.starts,
        "coverage": coverage,
        "measurements": {f"{n}#{i}": r["checks"] for (n, i), r in results.items() if n in chosen},
    }
    (out / "results.json").write_text(json.dumps(data, indent=1), "utf-8")
    lines = [f"# Live tests: {mode}", "", f"{len(passed)} passed, {len(failed)} failed, {len(unstable)} unstable, in "
             f"{seconds:.0f} s. Seed {seed}.", ""]
    for title, tests in (("Failed", failed), ("Unstable (failed, then passed again)", unstable)):
        if tests:
            lines += [f"## {title}", ""]
            for name, rounds in tests.items():
                lines += [f"- **{name}**"] + [f"  - {reason}" for reason in rounds[0][:10]]
                if len(rounds[0]) > 10:
                    lines.append(f"  - and {len(rounds[0]) - 10} more (results.json)")
            lines.append("")
    lines += [f"- {line}" for line in extra] + [""] * bool(extra)
    lines += ["## Starts of the game", ""]
    for start in results.starts:
        lines.append(f"- {start['map']}, {start['tests']} tests, {start['seconds']} s: {start['problem'] or 'fine'}")
        if "crash" in start:
            lines.append(f"  - {start['crash']['code']} at {start['crash']['at']}; on the stack: "
                         f"{', '.join(start['crash']['stack'][:6]) or 'nothing known'}")
        if start["active"]:
            lines.append(f"  - it was the active window in {start['active']} of {start['samples']} samples")
    if coverage:
        lines += ["", "## Coverage", "", "| | effect seen | tested | only set | no test |", "|---|---|---|---|---|"]
        states = ("effect seen", "tested", "only set", "no test")
        for kind, items in coverage.items():
            counts = [sum(s == state for s in items.values()) for state in states]
            lines.append(f"| {kind} | " + " | ".join(map(str, counts)) + " |")
        for kind, items in coverage.items():
            for state in states[2:]:
                names = [n for n, s in items.items() if s == state]
                if names:
                    lines += ["", f"{kind}, {state}: " + ", ".join(names)]
    (out / "summary.md").write_text("\n".join(lines) + "\n", "utf-8")
    return lines
