"""Run opt-in GTK measurements in identical fresh app profiles, within a private compositor."""

from __future__ import annotations

import json
import os
import re
import selectors
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def sample(binary: str, page: str, output: Path) -> dict[str, object]:
    env = dict(os.environ, EXILE_LOOM_TIMING="1")
    out = bytearray()
    profile_base = str(Path(env["XDG_RUNTIME_DIR"]).parent)
    with tempfile.TemporaryDirectory(dir=profile_base) as profile:
        for folder in ("config", "cache", "data", "state"):
            path = Path(profile) / folder
            path.mkdir()
            env[f"XDG_{folder.upper()}_HOME"] = str(path)
        # GLib/GTK still use the isolated session's known portal; each app
        # launch gets fresh build/caches/state paths.
        start = time.monotonic()
        with (
            subprocess.Popen(
                [binary, f"--page={page}"],
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                env=env,
            ) as process,
            selectors.DefaultSelector() as selector,
        ):
            assert process.stdout is not None
            selector.register(process.stdout, selectors.EVENT_READ)
            expected = f"event=first_gtk_after_paint page={page}".encode()
            try:
                while process.poll() is None and (time.monotonic() - start) < 20:
                    if selector.select(0.1):
                        part = os.read(process.stdout.fileno(), 65_536)
                        if not part:
                            break
                        out.extend(part)
                        if re.search(expected + rb" at_ms=[\d.]+ request_ms=[\d.]+\n", out):
                            break
                if expected not in out:
                    msg = f"{page} did not emit matching first GTK frame: {binary}"
                    raise RuntimeError(msg)
            finally:
                if process.poll() is None:
                    process.terminate()
                    try:
                        process.wait(2)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()
                output.write_bytes(out)
    rows: dict[str, object] = {}
    for line in out.decode(errors="replace").splitlines():
        if line.startswith("EXILE_TIMING "):
            fields = dict(piece.split("=", 1) for piece in line.split()[1:])
            if fields["event"] == "first_gtk_after_paint":
                rows["first_gtk_after_paint_ms"] = float(fields["at_ms"])
            elif fields["event"] == "phase":
                rows[fields["name"]] = float(fields["duration_ms"])
    return rows


def main() -> None:
    out, before, after, count = sys.argv[1:]
    destination = Path(out)
    pairs = [("baseline", before), ("candidate", after)] if after else [("baseline", before)]
    records: dict[str, list[dict[str, object]]] = {}
    for page in ("builds", "crafting", "codex"):
        # Warm shared page/driver caches. No attempt to clear host or OS caches.
        for mode, binary in pairs:
            sample(binary, page, destination / f"warmup-{mode}-{page}.log")
        for run in range(int(count)):
            # Swap pair order across repeats to control monotonic drift.
            for mode, binary in (pairs if run % 2 == 0 else list(reversed(pairs))):
                prefix = f"{mode}-{page}"
                rows = sample(binary, page, destination / f"{prefix}-{run + 1}.log")
                records.setdefault(prefix, []).append(rows)
    medians: dict[str, dict[str, float]] = {}
    for group, trials in records.items():
        medians[group] = {
            key: round(statistics.median(float(str(trial[key])) for trial in trials if key in trial), 3)
            for key in sorted({k for trial in trials for k in trial})
        }
    (destination / "results.json").write_text(
        json.dumps({"measurements": records, "median_ms": medians}, indent=2) + "\n",
        encoding="utf-8",
    )


if __name__ == "__main__":
    main()
