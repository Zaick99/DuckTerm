"""Linux smoke test: xvfb-run -a python3 scripts/quality_cli.py target/debug/DuckTerm [previous DuckTerm].

With a previous version, the new one must also bring back the tabs that version left open."""
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time


def launch(binary, home, args, expected):
    tabs = home / 'tabs.json'
    previous = tabs.stat().st_ino if tabs.exists() else None
    env = {k: os.environ[k] for k in ('DISPLAY', 'XAUTHORITY', 'PATH') if k in os.environ}
    env.update(HOME=str(home), DUCKTERM_HOME=str(home), SHELL='/bin/sh', LIBGL_ALWAYS_SOFTWARE='1')
    proc = subprocess.Popen([binary, *args], env=env, cwd=home, start_new_session=True)
    try:
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            if proc.poll() is not None:
                raise RuntimeError(f'early exit: {proc.returncode}')
            if tabs.exists() and tabs.stat().st_ino != previous:
                saved = json.loads(tabs.read_text())['tabs']
                kinds = [t['page']['Term']['profile']['kind'] for t in saved]
                if kinds != expected:
                    raise RuntimeError(f'expected {expected}, got {kinds}')
                print(f'{args or "no arguments"} → {kinds}')
                return
            time.sleep(0.1)
        raise RuntimeError('no new tab snapshot')
    finally:
        if proc.poll() is None:
            os.killpg(proc.pid, signal.SIGTERM)
        proc.wait(timeout=5)


def main(binary, previous=None):
    with tempfile.TemporaryDirectory() as folder:
        home = Path(folder)
        (home / 'settings.json').write_text(json.dumps({'update': False, 'reopen': True}))
        launch(binary, home, [], [])
        launch(previous or binary, home, ['--local'], ['Local'])
        launch(binary, home, [], ['Local'])


if __name__ == '__main__':
    main(*(Path(a).resolve(strict=True) for a in sys.argv[1:]))
