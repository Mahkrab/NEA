# Building the NEA PDFs

The Markdown files in `docs/` are the sources. `docs/pdf-key.toml` lists the files included in `docs/compiled/NEA.pdf`, in order, using paths relative to `docs/`. Edit the list when adding or rearranging evidence. It currently contains work in progress, including a plan; it is not a finished submission.

## Setup

Install Python 3.11 or later, Pandoc, XeLaTeX and a LaTeX installation with Pandoc's usual dependencies, including `fvextra`, plus the DejaVu Sans and DejaVu Sans Mono fonts. Install Node.js and npm, then from the repository root run:

```sh
npm ci --prefix tools/pdf
```

This installs the locked Mermaid CLI and its browser, which requires network access on installation. On Ubuntu, the TeX Live packages `texlive-xetex`, `texlive-latex-extra`, `texlive-fonts-recommended` and `fonts-dejavu` provide the LaTeX components and fonts. Browser system libraries may also be required. The build uses the installed Pandoc and TeX versions; those are not locked, so layout can differ between machines.

## Build

From anywhere, run the script using its path; for example, from the repository root:

```sh
python3 tools/pdf/build.py             # individual PDFs and NEA.pdf
python3 tools/pdf/build.py individual  # all Markdown under docs/
python3 tools/pdf/build.py combined    # only the ordered NEA.pdf
```

Each `docs/.../name.md` becomes `docs/compiled/.../name.pdf`. Empty Markdown files get a page identifying them as empty. Generated PDFs are ignored by Git and are replaced on successful builds. PDFs for deleted or renamed source files are not automatically removed; delete obsolete outputs manually. Keep a copy of the exact final PDF supplied to the teacher and record its Git commit separately.

Pandoc generates the combined PDF contents from the selected documents’ headings; it is not stored as a separate file. The project starts on a new page after the contents, which may itself span multiple pages. The combined PDF also has bookmarks and page numbers. Local links to included documents and headings are converted to PDF links; local links outside the current PDF appair as readable paths and are reported during the build. Missing local files, missing linked headings in included documents, invalid key entries and Mermaid rendering failures stop the build. Web links remain links. Mermaid diagrams are rendered as embedded images. Tables with six or more columns are presented as labelled fields per row so they remain readable on a page; complex wide tables are rejected rather than silently losing content.

Inspect the generated PDFs before use, especially diagrams, tables, code and cross-references. A PDF is not proof that the project is complete. Agree the final evidence and any separate files with the teacher.
