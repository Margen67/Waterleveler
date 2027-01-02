# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 Margen67
"""Decides what the measurements mean. The game only measures: a broken script cannot report its own success."""
import math


def number(value):
    """Lua sends what JSON cannot hold (nan, inf) as text."""
    try:
        return float(value)
    except (TypeError, ValueError):
        return math.nan


def holds(check):
    got, want, tolerance = check.get("got"), check.get("want"), check.get("tolerance", 0)
    match check["op"]:
        case "equal":
            return got is not None and got == want
        case "near":
            return abs(number(got) - number(want)) <= tolerance
        case "above":
            return number(got) > number(want)
        case "below":
            return number(got) < number(want)
        case "effect":  # the same measurement with two values of an option
            return abs(number(got) - number(want)) > tolerance
    return False


def say(check):
    tolerance = f" ± {check['tolerance']}" if "tolerance" in check else ""
    return f"{check['name']}: {check.get('got')}, expected {check['op']} {check.get('want')}{tolerance}"


def verdict(result):
    """Why one round of a test failed, if it did."""
    reasons = [say(c) for c in result["checks"] if not holds(c)] + result["errors"]
    if not result["ended"]:
        reasons.append("it did not finish")
    elif all(c.get("after") for c in result["checks"]):
        reasons.append("it measured nothing")
    return reasons
