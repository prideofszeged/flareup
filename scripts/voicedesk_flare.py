"""Reference adapter for VoiceDesk's guarded Runner. No speech or shell parsing."""
from dataclasses import dataclass
import json


@dataclass(frozen=True)
class Outcome:
    state: str
    run_id: str | None = None


def dispatch(runner, phrase: str, bindings: dict[str, str]) -> Outcome:
    """Call after the voice client's lock and confirmation checks.

    Bindings are reviewed phrases mapped to IDs from 'flare command list'.
    The caller must not fall back to a second launch after an unknown outcome.
    """
    normalized = " ".join(phrase.casefold().split())
    ids = {value for key, value in bindings.items()
           if " ".join(key.casefold().split()) == normalized}
    if not normalized or len(ids) != 1:
        return Outcome("ambiguous" if ids else "unmatched")
    command = ids.pop()
    if not command.startswith(("desktop:", "automation:run:")):
        return Outcome("invalid_binding")
    if runner.dry:
        return Outcome("dry_run")

    result = runner.run(["/usr/bin/flare", "command", "run", command], timeout=8)
    if result.code == 125:
        return Outcome("cancelled")
    if result.code == 127:
        return Outcome("unavailable")
    try:
        reply = json.loads(result.out)
    except (ValueError, TypeError):
        return Outcome("unknown")
    if not isinstance(reply, dict) or reply.get("version") != 1:
        return Outcome("unknown")
    if not result.ok or reply.get("ok") is not True:
        if reply.get("error") in ("disabled", "not_approved", "run_rejected"):
            return Outcome("denied")
        return Outcome("unknown")
    data = reply.get("data")
    if not isinstance(data, dict) or data.get("id") != command:
        return Outcome("unknown")
    if command.startswith("desktop:") and data.get("status") == "dispatched":
        return Outcome("dispatched")
    if (command.startswith("automation:run:") and data.get("status") == "accepted"
            and isinstance(data.get("runId"), str) and data["runId"]):
        return Outcome("accepted", data["runId"])
    return Outcome("unknown")
