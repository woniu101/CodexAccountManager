"""Exercise the installed Codex queue against disposable data, without a user account."""
import json
import os
from pathlib import Path
import shutil
import socket
import sqlite3
import subprocess
import tempfile
import time
import uuid


def verify(home: Path) -> None:
    cli = shutil.which("codex.exe")
    if not cli:
        raise RuntimeError("codex.exe missing from PATH")
    env = {k: v for k, v in os.environ.items()
           if k.upper() in ("SYSTEMROOT", "PATH", "TEMP", "TMP", "COMSPEC", "PATHEXT", "WINDIR")}
    env.update(CODEX_HOME=str(home), CODEX_SQLITE_HOME=str(home), USERPROFILE=str(home), HOME=str(home))
    (home / "config.toml").write_text('''cli_auth_credentials_store = "file"
model_provider = "localtest"
model = "test"
[model_providers.localtest]
name = "Queue test"
base_url = "http://127.0.0.1:1/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0
''', encoding="utf8")
    thread = str(uuid.uuid4())
    marker = "CAM-test-" + str(uuid.uuid4())
    args = [cli, "queue", "--thread", thread, "--message", marker]
    def queue(*extra):
        return subprocess.run(args + list(extra), cwd=home, env=env,
                              capture_output=True, timeout=25, text=True)

    # Initialize the native schema and verify that a missing thread is rejected.
    assert queue().returncode != 0
    assert (home / "state_5.sqlite").exists()
    stamp = "2026-01-01T00:00:00.000Z"
    rollout = home / "sessions/2026/01/01" / f"rollout-2026-01-01T00-00-00-{thread}.jsonl"
    rollout.parent.mkdir(parents=True, exist_ok=True)
    meta = dict(id=thread, timestamp=stamp, cwd=str(home), originator="Codex Desktop",
                cli_version="0.180.0", source="vscode", model_provider="localtest")
    rollout.write_text(json.dumps(dict(timestamp=stamp, type="session_meta", payload=meta)) + "\n",
                       encoding="utf8")
    now = int(time.time())
    state = sqlite3.connect(home / "state_5.sqlite")
    state.execute("""INSERT INTO threads(id,rollout_path,created_at,updated_at,source,model_provider,
                  cwd,title,sandbox_policy,approval_mode,thread_source,originator)
                  VALUES(?,?,?,?,?,?,?,?,?,?,?,?)""",
                  (thread, str(rollout), now, now, "vscode", "localtest", str(home), "Queue test",
                   '{"type":"read-only"}', "never", "user", "Codex Desktop"))
    state.commit()
    state.close()
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        addr = sock.getsockname()
    url = f"ws://127.0.0.1:{addr[1]}"
    server = subprocess.Popen([cli, "app-server", "--listen", url], cwd=home,
                              env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(100):
            with socket.socket() as probe:
                probe.settimeout(.1)
                if probe.connect_ex(addr) == 0:
                    break
            time.sleep(.1)
        else:
            raise RuntimeError("Isolated app server did not start")
        result = queue("--resume", "--remote", url)
        assert result.returncode == 0, result.stderr
        print("CLI:", result.stdout.strip(), result.stderr.strip())
        db = sqlite3.connect(home / "queue_1.sqlite")
        try:
            for _ in range(50):
                queued = db.execute("SELECT count(*) FROM queued_items WHERE thread_id=? AND instr(payload_json,?)>0",
                                    (thread, marker)).fetchone()[0]
                assert queued <= 1
                history = home / "thread_history_1.sqlite"
                if history.exists():
                    turns = sqlite3.connect(history.as_uri() + "?mode=ro", uri=True)
                    try:
                        count = turns.execute("""SELECT count(*) FROM thread_items WHERE thread_id=?
                            AND item_type='userMessage' AND instr(item_json,?)>0""", (thread,marker)).fetchone()[0]
                    finally:
                        turns.close()
                    if count == 1:
                        print("PASS: verified one continuation in the test thread")
                        return
                # Standalone CLI builds can persist JSONL without the desktop history projection.
                lines = rollout.read_text(encoding="utf8").splitlines()
                events = [json.loads(line)["payload"] for line in lines if line.endswith("}")]
                messages = [e for e in events if e.get("type") == "user_message" and marker in e.get("message","")]
                if messages and any(e.get("type") == "task_started" for e in events):
                    assert len(messages) == 1 and events[0]["id"] == thread
                    print("PASS: confirmed task_started and one matching user_message in the original rollout")
                    return
                time.sleep(.2)
            assert queued == 1, "Neither delivery nor queued marker verified"
            print("QUEUE ONLY: not confirmed as a running turn")
        finally:
            db.close()
    finally:
        server.terminate()
        server.wait(timeout=10)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="cam-check-",dir=str(Path.cwd())) as folder:
        verify(Path(folder))
