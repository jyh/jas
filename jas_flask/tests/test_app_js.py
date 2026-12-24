"""The page's own script, run by Node.

app.js runs the effects of every widget in the browser, and no Python test can
see it. tests/js/test_app_effects.mjs cuts its functions out of the file and
runs them; this runs that file, so the Flask job of CI asks it on every push.

The other files of tests/js/ are the engine's and are run by hand
(static/js/engine/README.md).
"""

import os
import re
import shutil
import subprocess

import pytest

JS_TEST = os.path.join(os.path.dirname(__file__), "js", "test_app_effects.mjs")


def test_app_js_runs_effects_as_the_reference_does():
    node = shutil.which("node")
    if node is None:
        # Here the reason is printed; on CI a missing Node is a fault of the
        # job, never a pass.
        if os.environ.get("CI"):
            pytest.fail("Node is not on this runner: app.js was not asked")
        pytest.skip("Node is not installed: app.js was not asked")
    run = subprocess.run(
        [node, "--test", "--test-reporter=tap", JS_TEST],
        capture_output=True, text=True, encoding="utf-8", timeout=60)
    assert run.returncode == 0, run.stdout + run.stderr
    # A file with no test in it passes too.
    counted = re.search(r"^# pass (\d+)$", run.stdout, re.MULTILINE)
    assert counted and int(counted.group(1)) > 0, run.stdout
