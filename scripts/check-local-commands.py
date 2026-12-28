"""Exercise installed Flare on an isolated Xvfb display and session bus in CI."""
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timedelta, timezone
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time
from types import SimpleNamespace

from voicedesk_flare import dispatch, request


def wait_for(check, label, seconds=15):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if check():
            return
        time.sleep(0.1)
    raise AssertionError(f"Timed out waiting for {label}")


def check(profile):
    data = profile / "data"
    runtime = profile / "run"
    runtime.mkdir(mode=0o700)
    home = profile / "home"
    (home / "Downloads").mkdir(parents=True)
    env = dict(os.environ, HOME=str(home), XDG_RUNTIME_DIR=str(runtime),
               XDG_DATA_HOME=str(data), XDG_CONFIG_HOME=str(profile / "config"),
               XDG_CACHE_HOME=str(profile / "cache"), GDK_BACKEND="x11",
               WEBKIT_DISABLE_DMABUF_RENDERER="1")
    store = data / "dev.byteatatime.flare"
    entry = data / "applications/fixture.desktop"
    entry.parent.mkdir(parents=True)
    marker = profile / "launched"
    blocked_marker = profile / "unexpected-shell"
    entry.write_text("[Desktop Entry]\nType=Application\nName=Fixture\n"
                     f"Exec=/usr/bin/touch {marker}\n")
    original = entry.read_bytes()
    digest = hashlib.sha256(os.fsencode(entry) + b"\0" + entry.read_bytes()).hexdigest()
    app = "desktop:fixture.desktop"
    workflow = "automation:run:demo"
    clash = "automation:run:clash"
    group = "automation:run:group"

    def cli(*args, error=None):
        result = subprocess.run(["/usr/bin/flare", "command", *args], env=env,
                                text=True, capture_output=True, timeout=8)
        assert result.returncode == (1 if error else 0), (args, result)
        reply = json.loads(result.stdout)
        assert reply["version"] == 1 and reply["ok"] == (error is None), reply
        assert reply.get("error") == error, reply
        return reply.get("data")

    class Client:
        dry = False
        count = 0

        def run(self, argv, timeout):
            self.count += 1
            result = subprocess.run(argv, env=env, text=True, capture_output=True, timeout=timeout)
            return SimpleNamespace(code=result.returncode, ok=result.returncode == 0, out=result.stdout)

    def start():
        child = subprocess.Popen(["/usr/bin/flare"], env=env, stdout=subprocess.DEVNULL)
        try:
            def ready():
                assert child.poll() is None, f"Flare exited with {child.returncode}"
                if not (runtime / "flare-command.sock").is_socket():
                    return False
                try:
                    cli("list", error="disabled")
                    return True
                except AssertionError as e:
                    if "service_unavailable" not in str(e):
                        raise
                    return False
            wait_for(ready, "Flare socket", 30)
            return child
        except BaseException:
            stop(child)
            raise

    def stop(child):
        child.terminate()
        try:
            child.wait(4)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait(4)

    cli("list", error="service_unavailable")
    child = start()
    try:
        assert (store / "flareup.db").is_file()
        assert (store / "automations.sqlite").is_file()
        with sqlite3.connect(store / "automations.sqlite") as db:
            simultaneous = {"schedule": {"schedule": {"interval": {"seconds": 300}}}}
            due = (datetime.now(timezone.utc) + timedelta(seconds=9)).isoformat()
            for key, trigger in [
                ("demo", "manual"),
                ("group", "manual"),
                ("clash", {"hotkey": {"hotkey": "Ctrl+Alt+L", "modifiers": 3, "key": "KeyL"}}),
                ("same-time-a", simultaneous),
                ("same-time-b", simultaneous),
                ("needs-approval", simultaneous),
                ("download", {"hotkey": {"hotkey": "Ctrl+Alt+D", "modifiers": 3, "key": "KeyD"}}),
                ("shortcut", {"hotkey": {"hotkey": "Ctrl+Alt+J", "modifiers": 3, "key": "KeyJ"}}),
            ]:
                actions = [{"id": "s", "actionType": {"delay": {"milliseconds": 25}}}]
                if key == "download":
                    actions = [
                        {"id": "copy", "actionType": {"clipboardSet": {"text": "{download.latest.path}"}}},
                        {"id": "notify", "actionType": {"hud": {"title": "Latest download path copied"}}},
                    ]
                if key == "needs-approval":
                    command = "{shell:/usr/bin/touch " + str(blocked_marker) + "}"
                    actions.append({"id": "unapproved", "actionType": {"hud": {"title": command}}})
                if key == "group":
                    actions = [
                        {"id": "pause", "actionType": {"delay": {"milliseconds": 1500}}},
                        {"id": "launch", "actionType": {"open": {"target": app, "targetType": "app"}}},
                    ]
                db.execute("""INSERT INTO automations
                    (id, name, enabled, trusted, trigger_type, trigger_config_json, actions_json,
                     variables_json, failure_policy, created_at, updated_at)
                    VALUES (?,?,1,1,?,?,?,'[]','stop','v1','v1')""",
                           (key, key, "manual" if trigger == "manual" else next(iter(trigger)),
                            json.dumps(trigger), json.dumps(actions)))
                if trigger == simultaneous:
                    db.execute("INSERT INTO automation_schedule_state VALUES (?,?,NULL)", (key, due))
        with sqlite3.connect(store / "hotkeys.db") as hotkeys:
            assert hotkeys.execute("SELECT command_id FROM hotkeys WHERE modifiers=3 AND key='KeyL'").fetchone() == ("builtin:lock-screen",)
        with sqlite3.connect(store / "flareup.db") as settings:
            settings.execute("INSERT OR REPLACE INTO app_settings VALUES ('app_settings',?,0)",
                             (json.dumps({"localCommandApprovals": {clash: "v1"}}),))
    finally:
        stop(child)

    # Leave the stale socket. Restart must restore the shortcut once.
    child = start()
    try:
        with sqlite3.connect(store / "flareup.db") as settings:
            policy = json.loads(settings.execute("SELECT value FROM app_settings WHERE key='app_settings'").fetchone()[0])
            policy["localCommandsEnabled"] = True
            policy["localCommandApprovals"].update({app: digest, workflow: "v1"})
            settings.execute("INSERT OR REPLACE INTO app_settings VALUES ('app_settings',?,0)",
                             (json.dumps(policy),))
        assert {c["id"] for c in cli("list")["commands"]} == {app, workflow, clash}
        assert cli("describe", app)["kind"] == "application"
        assert cli("describe", clash)["kind"] == "workflow"
        cli("run", "/bin/true", error="not_approved")
        assert not marker.exists()
        client = Client()
        bindings = {"open fixture": app, "start morning": workflow}
        assert dispatch(client, "open", bindings).state == "unmatched"
        assert dispatch(client, "open fixture", {**bindings, "Open Fixture": workflow}).state == "ambiguous"
        client.dry = True
        assert dispatch(client, "open fixture", bindings).state == "dry_run"
        client.dry = False
        assert client.count == 0
        assert request(client, "describe", app)["kind"] == "application"
        assert any(item["id"] == workflow for item in request(client, "list")["commands"])
        assert client.count == 2
        assert dispatch(client, "Open Fixture", bindings).state == "dispatched"
        assert client.count == 3
        wait_for(marker.exists, "harmless desktop fixture")
        entry.write_text(entry.read_text().replace("Fixture", "Changed"))
        cli("run", app, error="not_approved")
        receipt = dispatch(client, "start morning", bindings)
        assert receipt.state == "accepted" and client.count == 4

        def verified_receipt():
            outcome = request(client, "status", receipt.run_id)
            return outcome["id"] == workflow and outcome["status"] == "succeeded"

        wait_for(verified_receipt, "VoiceDesk workflow receipt")
        print("PASS: shared VoiceDesk client checked approved IDs, dispatch and completion")
        print("PASS: opt-in, desktop dispatch, changed entry, workflow receipt and status")
        with sqlite3.connect(store / "automations.sqlite") as db:
            def runs():
                return db.execute("SELECT trigger_source,status FROM automation_runs WHERE automation_id IN ('demo','shortcut') ORDER BY started_at").fetchall()
            subprocess.run(["xdotool", "key", "ctrl+alt+j"], check=True, env=env)
            expected = [("command", "Succeeded"), ("hotkey", "Succeeded")]
            wait_for(lambda: runs() == expected, "hotkey source")
            hotkey_run = db.execute("SELECT id FROM automation_runs WHERE trigger_source='hotkey'").fetchone()[0]
            cli("status", hotkey_run, error="run_unavailable")
            db.execute("UPDATE automations SET updated_at='v2' WHERE id='demo'")
            db.execute("UPDATE automations SET enabled=0 WHERE id='shortcut'")
            db.commit()
            cli("run", workflow, error="not_approved")
            subprocess.run(["xdotool", "key", "ctrl+alt+j"], check=True, env=env)
            time.sleep(0.5)
            assert runs() == expected
            print("PASS: restart, single hotkey callback, private history, expired approval, disabled trigger")

            assert db.execute("SELECT enabled,updated_at FROM automations WHERE id='clash'").fetchone() == (1, "v1")
            with ThreadPoolExecutor(max_workers=4) as pool:
                ids = {result["runId"] for result in pool.map(lambda _: cli("run", clash), range(4))}
            assert len(ids) == 4
            wait_for(lambda: all(cli("status", run)["status"] == "succeeded" for run in ids),
                     "concurrent local runs on a workflow with a busy hotkey")
            print("PASS: startup clash preserves approval, enabled state and four concurrent CLI runs")

            def schedules_finished():
                rows = db.execute("SELECT automation_id,status FROM automation_runs WHERE trigger_source='schedule' ORDER BY automation_id").fetchall()
                return rows == [("needs-approval", "Failed"), ("same-time-a", "Succeeded"),
                                ("same-time-b", "Succeeded")]

            wait_for(schedules_finished, "two simultaneous successes and one blocked schedule")
            steps = db.execute("""SELECT s.action_id,s.status FROM automation_run_steps s
                                  JOIN automation_runs r ON r.id=s.run_id
                                  WHERE r.automation_id='needs-approval'""").fetchall()
            assert steps == [("unapproved", "Failed")], steps
            assert not blocked_marker.exists()
            print("PASS: scheduled shell variable blocked before execution with one failed step")
            print("PASS: simultaneous schedules each produced one successful run")

            # Exercise the editable download starter with a real X11 clipboard.
            def clipboard():
                return subprocess.check_output(["xclip", "-selection", "clipboard", "-out"],
                                               env=env, text=True, timeout=3)

            def copy_latest(expected):
                subprocess.run(["xdotool", "key", "ctrl+alt+d"], check=True, env=env)

                def outcomes():
                    return db.execute("""SELECT status FROM automation_runs
                                         WHERE automation_id='download' AND trigger_source='hotkey'
                                         ORDER BY rowid""").fetchall()

                wait_for(lambda: outcomes() == [(s,) for s in expected], "one download run per keypress")

            subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=b"keep me",
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True,
                           timeout=3, env=env)
            wait_for(lambda: clipboard() == "keep me", "initial clipboard")
            copy_latest(["Failed"])
            assert clipboard() == "keep me"
            sample = profile / "sample download.txt"
            sample.write_text("test")
            with sqlite3.connect(store / "downloads.sqlite") as downloads:
                downloads.execute("""INSERT INTO downloads
                                  (path, name, extension, file_type, size_bytes, created_at)
                                  VALUES (?, ?, 'txt', 'file', 4, ?)""",
                                  (str(sample), sample.name, datetime.now(timezone.utc).isoformat()))
            copy_latest(["Failed", "Succeeded"])
            assert clipboard() == str(sample)
            sample.unlink()
            copy_latest(["Failed", "Succeeded", "Failed"])
            assert clipboard() == str(sample)
            print("PASS: download starter copied the path once and preserved the clipboard on missing files")

            # Approve the group alone. Changing a nested app must invalidate it,
            # even when the change happens after acceptance and before launch.
            entry.write_bytes(original)
            snapshot = json.dumps(["v1", {app: digest}], separators=(",", ":")).encode()
            policy = {"localCommandsEnabled": True, "automationConfirmProcessByDefault": True,
                      "localCommandApprovals": {group: hashlib.sha256(snapshot).hexdigest()}}
            with sqlite3.connect(store / "flareup.db") as settings:
                settings.execute("INSERT OR REPLACE INTO app_settings VALUES ('app_settings',?,0)",
                                 (json.dumps(policy),))
            cli("run", app, error="not_approved")
            marker.unlink()
            # Approval of the group cannot waive an interactive desktop prompt.
            blocked = cli("run", group)["runId"]
            wait_for(lambda: cli("status", blocked)["status"] == "failed", "required app prompt")
            steps = db.execute("SELECT action_id,status FROM automation_run_steps WHERE run_id=?",
                               (blocked,)).fetchall()
            assert steps == [("launch", "Failed")], steps
            assert not marker.exists()
            print("PASS: local command requiring approval blocked before even the initial delay")

            policy["automationConfirmProcessByDefault"] = False
            with sqlite3.connect(store / "flareup.db") as settings:
                settings.execute("INSERT OR REPLACE INTO app_settings VALUES ('app_settings',?,0)",
                                 (json.dumps(policy),))
            approved = cli("run", group)["runId"]
            wait_for(lambda: cli("status", approved)["status"] == "succeeded", "approved group")
            wait_for(marker.exists, "approved group launch")
            marker.unlink()
            pending = cli("run", group)["runId"]
            entry.write_bytes(original.replace(b"Fixture", b"Replacement"))
            cli("run", group, error="not_approved")

            def refused():
                row = db.execute("SELECT status,error_message FROM automation_runs WHERE id=?",
                                 (pending,)).fetchone()
                return row[0] == "Failed" and "Desktop entry changed" in (row[1] or "")

            wait_for(refused, "app replacement during a delay")
            assert not marker.exists()
            print("PASS: workflow approval pins nested app entries through delayed launch")
    finally:
        stop(child)


if __name__ == "__main__":
    if os.environ.get("FLARE_ISOLATED_TEST") != "1":
        raise SystemExit("Requires a dedicated Xvfb display and a private session bus.")
    with tempfile.TemporaryDirectory(prefix="flare-ci-") as tmp:
        check(Path(tmp))
