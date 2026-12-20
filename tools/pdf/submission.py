# /// script
# requires-python = ">=3.11"
# dependencies = ["typst==0.15.2"]
# ///
"""Build the Typst review copy without replacing the original NEA PDF."""
import tomllib
from pathlib import Path

import typst

root = Path(__file__).resolve().parents[2]
docs = root / "docs"
entry = tomllib.loads((docs / "pdf-key.toml").read_text())["submission"]["entry"]
if "Lato" not in typst.Fonts().families():
    raise SystemExit("Install Lato before building the report.")

try:
    pdf, warnings = typst.compile_with_warnings(
        str(docs / entry), root=str(docs), timestamp=1797552000
    )
except typst.TypstError as error:
    raise SystemExit(error.diagnostic) from error
if warnings:
    raise SystemExit("\n".join(warning.diagnostic for warning in warnings))
output = root / "compiled/Vayu-draft.pdf"
output.parent.mkdir(exist_ok=True)
output.write_bytes(pdf)
print(output)
