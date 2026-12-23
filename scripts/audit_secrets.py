#!/usr/bin/env python3
"""Audit source files for leaked secrets, tokens, archive passwords, or personal local paths."""

import pathlib
import re
import sys

PATTERNS = [
    ("openai_key", re.compile(r"sk-[A-Za-z0-9]{20,}")),
    ("google_api_key", re.compile(r"AIza[0-9A-Za-z\-_]{35}")),
    ("github_token", re.compile(r"gh[pousr]_[A-Za-z0-9]{30,}")),
    ("private_key_block", re.compile(r"-----BEGIN [A-Z ]*PRIVATE KEY-----")),
    ("windows_user_path", re.compile(r"C:\\Users\\[A-Za-z0-9._-]+\\", re.IGNORECASE)),
    ("unix_home_path", re.compile(r"/home/[a-z0-9._-]+/(?!runner|spark)", re.IGNORECASE)),
    ("hardcoded_bearer", re.compile(r"Bearer\s+[A-Za-z0-9\-._~+/]{24,}", re.IGNORECASE)),
]

SKIP_DIRS = {".git", "target", "node_modules", "__pycache__"}
SKIP_EXTS = {".png", ".jpg", ".jpeg", ".gif", ".zip", ".pdf", ".7z", ".iso", ".rvz"}


def scan_root(root: pathlib.Path) -> list[str]:
    hits: list[str] = []
    for path in root.rglob("*"):
        if not path.is_file():
            continue
        if any(part in SKIP_DIRS for part in path.parts):
            continue
        if path.suffix.lower() in SKIP_EXTS:
            continue
        if path.name == "audit_secrets.py":
            continue
        try:
            text = path.read_text(encoding="utf-8", errors="ignore")
        except OSError:
            continue
        for lineno, line in enumerate(text.splitlines(), 1):
            for label, rx in PATTERNS:
                if rx.search(line):
                    hits.append(f"{path.relative_to(root)}:{lineno}: [{label}]")
    return hits


def main() -> int:
    root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else ".").resolve()
    hits = scan_root(root)
    if hits:
        print("SECRET/PATH AUDIT FAILED:")
        for hit in hits:
            print(f"  - {hit}")
        return 1
    print(f"SECRET/PATH AUDIT PASSED (0 hits under {root})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
