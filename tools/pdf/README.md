# Building the Vayu submission

I build [the review PDF](/compiled/Vayu-draft.pdf) from the repository root with `uv` and the Lato font installed.

```sh
uv run tools/pdf/submission.py
```

The script uses the pinned Typst package and reads the entry point from [pdf-key.toml](/docs/pdf-key.toml). It stops on compilation errors or warnings.

## Adding a chapter

I put each chapter in [chapters](/docs/submission/chapters/) and include it in [main.typ](/docs/submission/main.typ) before the references. For example, a new chapter can start with the shared styles and a heading.

```typst
#import "../template.typ": *
#chapter[Chapter title]
#section[Section title]
```

I add a page break between chapters. Typst numbers the headings and builds the contents page from them. I keep the sources in [references.typ](/docs/submission/references.typ).
