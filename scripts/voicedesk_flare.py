"""Flare Local Commands v1 for a guarded VoiceDesk runner. Standard library only.

The client is also shipped as voicedesk/flare_client.py in VoiceDesk. Keep the
two copies identical. This module never starts a process outside its caller's
runner, retries dispatch or treats an acceptance receipt as completion.
"""
from dataclasses import dataclass
import json
import re

CLI = "/usr/bin/flare"
WORKFLOW = re.compile(r"automation:run:[A-Za-z0-9_.-]{1,100}")
DESKTOP = re.compile(r"desktop:[A-Za-z0-9_.+-]{1,240}\.desktop")
RECEIPT = re.compile(r"[a-zA-Z0-9][a-zA-Z0-9_.-]{0,99}")


@dataclass(frozen=True)
class Outcome:
    state: str
    run_id: str | None = None


class CommandError(Exception):
    """An outcome code without user data, output or transcripts."""


def request(runner, operation, *ids, cli=CLI):
    if runner.dry:
        raise CommandError("dry_run")
    if operation == "list":
        valid = not ids
    elif operation in ("describe", "run"):
        valid = len(ids) == 1 and isinstance(ids[0], str) and (
            WORKFLOW.fullmatch(ids[0]) or DESKTOP.fullmatch(ids[0]))
    else:
        valid = (operation == "status" and len(ids) == 1 and isinstance(ids[0], str)
                 and RECEIPT.fullmatch(ids[0]))
    if not valid:
        raise CommandError("invalid_binding")
    try:
        result = runner.run([cli, "command", operation, *ids], timeout=8)
        if result.code == 125:
            raise CommandError("cancelled")
        if result.code == 127:
            raise CommandError("unavailable")
        reply = json.loads(result.out)
    except (ValueError, TypeError, RecursionError, OSError):
        raise CommandError("unknown") from None
    if not isinstance(reply, dict) or type(reply.get("version")) is not int or reply["version"] != 1:
        raise CommandError("unknown")
    if not result.ok or reply.get("ok") is not True or "error" in reply:
        if reply.get("ok") is False and "data" not in reply:
            if reply.get("error") in ("disabled", "not_approved", "run_rejected"):
                raise CommandError("denied")
            if reply.get("error") == "service_unavailable":
                raise CommandError("unavailable")
        raise CommandError("unknown")
    data = reply.get("data")
    if not isinstance(data, dict):
        raise CommandError("unknown")
    if operation in ("run", "describe") and data.get("id") != ids[0]:
        raise CommandError("unknown")
    if operation == "status" and data.get("runId") != ids[0]:
        raise CommandError("unknown")
    return data


def dispatch_id(runner, command, *, cli=CLI):
    """Dispatch exactly once, after local approval and lock checks."""
    try:
        data = request(runner, "run", command, cli=cli)
    except CommandError as error:
        return Outcome(str(error))
    if command.startswith("desktop:") and data.get("status") == "dispatched":
        return Outcome("dispatched")
    rid = data.get("runId")
    if (command.startswith("automation:run:") and data.get("status") == "accepted"
            and isinstance(rid, str) and RECEIPT.fullmatch(rid)):
        return Outcome("accepted", rid)
    return Outcome("unknown")


def dispatch(runner, phrase: str, bindings: dict[str, str]) -> Outcome:
    """Match a complete reviewed phrase locally. Never send it to the CLI."""
    normalized = " ".join(phrase.casefold().split())
    ids = [value for key, value in bindings.items()
           if " ".join(key.casefold().split()) == normalized]
    if not normalized or len(ids) != 1:
        return Outcome("ambiguous" if ids else "unmatched")
    return dispatch_id(runner, ids[0])
