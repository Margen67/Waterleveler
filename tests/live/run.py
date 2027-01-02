#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 Margen67
"""Live tests of Waterleveler in a copy of the game. See README.md."""
import argparse
import json
import pathlib
import random
import sys
import time
import traceback

from runner import coverage, install, report, session
from runner.faults import FAULTS, PROBES

OUT = install.REPO / "out" / "live"
PASSED, REGRESSION, BROKEN = 0, 1, 2


def quick(results, chosen, out, seed):
    """Every test once; what failed twice more, to tell a fault from chance."""
    session.run(results, chosen, out, seed)
    failed = session.failures(results, chosen)
    unstable = {}
    if failed:
        again = session.Results()
        again.convars = results.convars
        session.run(again, {n: chosen[n] for n in failed}, out, seed, rounds=2)
        still = session.failures(again, failed, rounds=2)
        unstable = {n: failed.pop(n) for n in list(failed) if len(still.get(n, [])) < 2}
        results.starts += again.starts
    return failed, unstable


def selftest(results, tests, out, seed):
    """Whether the runner and the tests notice what is wrong. Returns what they did not, and what was not checked."""
    missed, unchecked = [], []

    def start(names, **options):
        part = session.Results()
        part.convars = results.convars
        session.run(part, {n: tests[n] for n in names}, out, seed, **options)
        results.starts.extend(part.starts)
        return session.failures(part, names)

    failed = start(PROBES)
    for name, reason in PROBES.items():
        said = str(failed.get(name, ""))
        if name == "probe.crash" and "crashed" in said and not any("crash" in s for s in results.starts):
            unchecked.append("Windows wrote no dump of the crash, so reading one was not tried")
            continue
        if (reason or "") not in said or bool(reason) != bool(said):
            missed.append(f"{name}: expected {reason!r}, got {said!r}")
    names = [n for n in tests if n not in PROBES]
    guilty = {n for fault in FAULTS for n in fault["tests"]}
    failed = start([n for n in names if tests[n]["map"] == "gm_flatgrass" or n in guilty], faults=FAULTS)
    missed += [f"{n} did not notice: " + ", ".join(f["name"] for f in FAULTS if n in f["tests"])
               for n in sorted(guilty - set(failed))]
    missed += [f"{n} failed without a fault of its own: {failed[n][0][:2]}" for n in failed if n not in guilty]
    # These are the scripts' and stay without the module.
    module = [n for n in names if not n.startswith(("options.", "menu."))]
    failed = start(module, module=False)
    return missed + [f"{n} passed without the module" for n in module if n not in failed], unchecked


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", nargs="?", default="quick", choices=["quick", "render", "multi", "selftest"])
    parser.add_argument("--only", help="tests whose name has one of these in it, with commas between")
    parser.add_argument("--failed", action="store_true", help="the tests that failed the last time")
    parser.add_argument("--seed", type=int, default=random.randrange(10000))
    parser.add_argument("--no-build", action="store_true", help="with the modules of the last run")
    options = parser.parse_args()
    out = OUT / time.strftime("%Y-%m-%d-%H%M%S")
    began = time.monotonic()
    tests = coverage.tests()
    if options.mode == "render":
        tests = {n: t for n, t in tests.items() if n.startswith("render.")}
        if install.dx12():
            tests |= {n + session.DX12: t | {"renderer": session.DX12} for n, t in tests.items()}
        else:
            print("NOT TESTED: the DX12 renderer, which the game does not have (it is for the dev branch only)")
    elif options.mode == "multi":
        tests = {n: t for n, t in tests.items() if n.startswith("multi.")}
    elif options.mode == "quick":
        tests = {n: t for n, t in tests.items() if not n.startswith("multi.")}
    chosen = {n: t for n, t in tests.items() if n not in PROBES and any(part in n for part in (options.only or "").split(","))}
    if not install.dupe2() and chosen.pop("physics.dupe2", None):
        print("NOT TESTED: Advanced Duplicator 2, which the game does not have")
    if options.failed:
        last = max(OUT.glob("*/results.json"), default=None)
        names = json.loads(last.read_text("utf-8"))["failed"] if last else {}
        chosen = {n: t for n, t in chosen.items() if n in names}
    if not chosen:
        print("no such tests")
        return BROKEN
    results = session.Results()
    results.convars = coverage.convars()
    lock = None
    try:
        lock = install.lock()
        out.mkdir(parents=True)
        install.prepare(not options.no_build)
        if options.mode == "selftest":
            missed, unchecked = selftest(results, tests, out, options.seed)
            failed, unstable, table = {}, {}, {}
            chosen = {}
        else:
            missed, unchecked = [], []
            failed, unstable = quick(results, chosen, out, options.seed)
            table = coverage.table(results, [n for n in chosen if n not in failed and n not in unstable], chosen)
            if options.mode != "quick" or len(chosen) < len(tests) - len(PROBES):
                table = {}  # it would only tell what was not asked for
    except install.SetupError as error:
        print(f"the tests could not run: {error}")
        return BROKEN
    finally:
        if lock:
            install.close()
    lines = report.write(out, options.mode, options.seed, results, chosen, failed, unstable, table,
                         time.monotonic() - began, [f"NOT NOTICED: {m}" for m in missed]
                         + [f"NOT CHECKED: {u}" for u in unchecked]
                         + ["Every fault was noticed."] * (options.mode == "selftest" and not missed))
    sys.stdout.reconfigure(encoding="utf-8")
    print("\n".join(lines))
    print(f"\n{out.relative_to(pathlib.Path.cwd()) if out.is_relative_to(pathlib.Path.cwd()) else out}")
    return REGRESSION if failed or missed else PASSED


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception:
        traceback.print_exc()
        sys.exit(BROKEN)
