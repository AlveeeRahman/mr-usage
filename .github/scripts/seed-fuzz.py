#!/usr/bin/env python3
"""Start the parser fuzzers from the documented replies.

Random bytes seldom get past the JSON reader. A real reply does, and the fuzzer
then changes it from the inside. Writes one file per reply and parser into
fuzz/corpus/, which git ignores.
"""
import pathlib
import re

root = pathlib.Path(__file__).resolve().parents[2]
source = (root / "crates/core/src/fuzz.rs").read_text(encoding="utf-8")
parsers = re.findall(r"^    (\w+)::parse,$", source, re.MULTILINE)
assert parsers, "no parsers found in fuzz.rs"

folder = root / "fuzz/corpus/provider_parse"
errors = root / "fuzz/corpus/error_message"
folder.mkdir(parents=True, exist_ok=True)
errors.mkdir(parents=True, exist_ok=True)
seeds = 0
for reply in sorted((root / "crates/core/tests/fixtures").iterdir()):
    provider = reply.name.split("_")[0].split(".")[0]
    body = reply.read_bytes()
    (errors / f"seed-{reply.name}").write_bytes(body)
    if provider in parsers:
        # The first byte picks the parser, the second the HTTP status (0 is 200).
        (folder / f"seed-{reply.name}").write_bytes(bytes([parsers.index(provider), 0]) + body)
        seeds += 1
assert seeds >= len(parsers) - 2, f"only {seeds} seeds for {len(parsers)} parsers"
print(f"{seeds} replies for {len(parsers)} parsers")
