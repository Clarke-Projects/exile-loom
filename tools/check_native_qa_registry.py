"""Check ignored desktop tests have an explicit runnable/native or special QA path."""

import argparse
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
NAME = re.compile(r"\b[A-Za-z_][A-Za-z0-9_]*\b")
IGNORED = re.compile(
    r'#\[ignore(?:\s*=\s*"[^"]*")?\]\s*(?:#\[[^\]]+\]\s*)*fn\s+(\w+)\('
)


def registered(path: Path) -> set[str]:
    names: set[str] = set()
    for line in path.read_text().splitlines():
        content = line.partition("#")[0].strip()
        if not content:
            continue
        if not NAME.fullmatch(content) or content in names:
            raise ValueError(f"{path}: invalid or duplicate case {content!r}")
        names.add(content)
    return names


def check(root: Path, compiler_listing: Path | None = None) -> str:
    tests: set[str] = set()
    for path in (root / "crates/desktop/src").rglob("*.rs"):
        found = set(IGNORED.findall(path.read_text()))
        if tests & found:
            raise ValueError(f"Ambiguous duplicate ignored test names: {tests & found}")
        tests.update(found)
    if compiler_listing is not None:
        compiled = {
            line.removesuffix(": test").rsplit("::", 1)[-1]
            for line in compiler_listing.read_text().splitlines()
            if line.endswith(": test")
        }
        if compiled != tests:
            raise ValueError(
                f"Compiler/source ignored test mismatch: missing={sorted(tests - compiled)} "
                f"extra={sorted(compiled - tests)}"
            )
    if not tests:
        raise ValueError("No ignored desktop tests found.")
    # X11 references cannot satisfy the mandatory native Wayland matrix.
    # X11 remains an optional compatibility gate, not a coverage substitute.
    ordinary_script_names = set(NAME.findall((root / "tools/wayland_qa.sh").read_text()))
    ordinary = tests & ordinary_script_names
    extended = registered(root / "tools/qa/wayland_extended_cases.txt")
    specialized = registered(root / "tools/qa/wayland_special_cases.txt")
    stale = (extended | specialized) - tests
    overlap = (extended & specialized) | (ordinary & (extended | specialized))
    unassigned = tests - ordinary - extended - specialized
    if stale or overlap or unassigned:
        raise ValueError(
            f"Display regression registration incomplete: unassigned={sorted(unassigned)} "
            f"stale={sorted(stale)} overlap={sorted(overlap)}"
        )
    return (
        f"{len(tests)} ignored desktop tests assigned: {len(ordinary)} mandatory Wayland, "
        f"{len(extended)} extended private Wayland, {len(specialized)} explicit special harnesses."
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler-listing", type=Path)
    args = parser.parse_args()
    try:
        print(check(ROOT, args.compiler_listing))
    except ValueError as exc:
        parser.exit(1, f"{exc}\n")


if __name__ == "__main__":
    main()
