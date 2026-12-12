#!/usr/bin/env python3
"""Build individual documentation PDFs and the ordered NEA PDF."""
import argparse
import hashlib
import json
import os
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / 'docs'
OUT = ROOT / 'compiled'
KEY = DOCS / 'pdf-key.toml'
MMDC = ROOT / 'tools/pdf/node_modules/.bin/mmdc'


def run(args, **kwargs):
    try:
        return subprocess.run([str(x) for x in args], check=True, **kwargs)
    except FileNotFoundError as exc:
        raise ValueError(f'Missing command: {exc.filename}. See tools/pdf/README.md.') from exc
    except subprocess.CalledProcessError as exc:
        raise ValueError(f'Command failed ({exc.returncode}): {args[0]}') from exc


def source_path(name):
    path = (DOCS / name).resolve()
    if not path.is_relative_to(DOCS.resolve()) or path.is_relative_to(OUT.resolve()):
        raise ValueError(f'Invalid source path in key: {name}')
    if path.suffix.lower() != '.md' or not path.is_file():
        raise ValueError(f'Markdown file not found: {name}')
    return path


def read_document(path):
    result = run(['pandoc', '--from=gfm+tex_math_dollars', '--to=json', path], capture_output=True, text=True)
    return json.loads(result.stdout)


def walk(value, fn):
    if isinstance(value, dict):
        for key, child in list(value.items()):
            value[key] = walk(child, fn)
        return fn(value)
    if isinstance(value, list):
        return [walk(item, fn) for item in value]
    return value


def build(paths, destination, combined, temp):
    documents = [(p, read_document(p)) for p in paths]
    prefixes = {p: 'doc-' + hashlib.sha256(str(p.relative_to(ROOT)).encode()).hexdigest()[:12] for p in paths}
    headings = {}
    for path, doc in documents:
        ids = set()
        def collect(node):
            if node.get('t') == 'Header':
                ids.add(node['c'][1][0])
            return node
        walk(doc['blocks'], collect)
        headings[path] = ids
    warnings = set()
    # Pandoc emits the table of contents before the document body.
    blocks = [{'t': 'RawBlock', 'c': ['latex', r'\clearpage']}] if combined else []
    for path, doc in documents:
        prefix = prefixes[path]
        blocks.append({'t': 'Div', 'c': [[prefix, [], []], []]})
        def transform(node):
            kind = node.get('t')
            if kind == 'Header':
                node['c'][1][0] = prefix + '-' + node['c'][1][0]
            elif kind == 'Table' and len(node['c'][2]) >= 6:
                # Wide tables do not fit an A4 page: show each row as labelled fields.
                table = node['c']
                header_rows = table[3][1]
                if table[1] != [None, []] or len(header_rows) != 1 or table[5][1]:
                    raise ValueError(f'{path.relative_to(ROOT)}: unsupported wide table structure')
                headers = header_rows[0][1]
                result = []
                for body in table[4]:
                    if body[1] or body[2]:
                        raise ValueError(f'{path.relative_to(ROOT)}: unsupported wide table structure')
                    for row in body[3]:
                        cells = row[1]
                        if len(cells) != len(headers) or any(c[2] != 1 or c[3] != 1 for c in cells + headers):
                            raise ValueError(f'{path.relative_to(ROOT)}: unsupported wide table spans')
                        for header, cell in zip(headers, cells):
                            if len(header[4]) != 1 or header[4][0]['t'] not in ('Plain', 'Para'):
                                raise ValueError(f'{path.relative_to(ROOT)}: unsupported wide table header')
                            label = header[4][0]['c']
                            result.append({'t': 'Para', 'c': [{'t': 'Strong', 'c': label}, {'t': 'Str', 'c': ':'}, {'t': 'Space'}] + (cell[4][0]['c'] if len(cell[4]) == 1 and cell[4][0]['t'] in ('Plain', 'Para') else [])})
                            if len(cell[4]) != 1 or cell[4][0]['t'] not in ('Plain', 'Para'):
                                raise ValueError(f'{path.relative_to(ROOT)}: unsupported wide table cell')
                return {'t': 'Div', 'c': [['', [], []], result]}
            elif kind == 'CodeBlock' and 'mermaid' in node['c'][0][1]:
                if not MMDC.is_file():
                    raise ValueError('Mermaid renderer missing. Run npm ci --prefix tools/pdf.')
                digest = hashlib.sha256(node['c'][1].encode()).hexdigest()
                diagram = temp / (digest + '.mmd')
                image = temp / (digest + '.png')
                if not image.exists():
                    diagram.write_text(node['c'][1], encoding='utf-8')
                    run([MMDC, '-i', diagram, '-o', image, '-b', 'white', '-s', '2'], stdout=subprocess.DEVNULL)
                return {'t': 'Para', 'c': [{'t': 'Image', 'c': [['', [], []], [{'t': 'Str', 'c': 'Mermaid diagram'}], [str(image), '']]}]}
            elif kind == 'Table':
                # GFM leaves widths unspecified, so LaTeX otherwise puts each cell on one line.
                columns = node['c'][2]
                if columns and all(width['t'] == 'ColWidthDefault' for _, width in columns):
                    for column in columns:
                        column[1] = {'t': 'ColWidth', 'c': 1 / len(columns)}
            elif kind in ('Link', 'Image'):
                target = node['c'][2][0]
                parts = urlsplit(target)
                if parts.scheme or parts.netloc or target.startswith('//'):
                    return node
                if not parts.path:
                    resolved = path
                elif parts.path.startswith('/'):
                    resolved = (ROOT / unquote(parts.path).lstrip('/')).resolve()
                else:
                    resolved = (path.parent / unquote(parts.path)).resolve()
                if not resolved.is_file():
                    raise ValueError(f'{path.relative_to(ROOT)}: missing local target {target}')
                if kind == 'Image':
                    node['c'][2][0] = str(resolved)
                elif resolved in prefixes:
                    if parts.fragment and parts.fragment not in headings[resolved]:
                        raise ValueError(f'{path.relative_to(ROOT)}: missing heading in {target}')
                    node['c'][2][0] = '#' + prefixes[resolved] + ('-' + parts.fragment if parts.fragment else '')
                else:
                    warnings.add(f'{path.relative_to(ROOT)}: {target}')
                    # Preserve the label and the path visibly without a broken local PDF link.
                    return {'t': 'Span', 'c': [['', [], []], node['c'][1] + [{'t': 'Space'}, {'t': 'Str', 'c': f'({target})'}]]}
            return node
        content = walk(doc['blocks'], transform)
        if not content:
            content = [{'t': 'Para', 'c': [{'t': 'Str', 'c': '(This document is empty.)'}]}]
        blocks.extend(content)
    document = {'pandoc-api-version': documents[0][1]['pandoc-api-version'], 'meta': {}, 'blocks': blocks}
    destination.parent.mkdir(parents=True, exist_ok=True)
    temporary_pdf = temp / 'result.pdf'
    command = ['pandoc', '--from=json', '--pdf-engine=xelatex', '--standalone', '--variable=geometry:margin=8mm', '--variable=fontsize:10pt', '--variable=linkcolor:blue', '--variable=urlcolor:blue', '--variable=mainfont:DejaVu Sans', '--variable=monofont:DejaVu Sans Mono', '--include-in-header', ROOT / 'tools/pdf/header.tex', '--output', temporary_pdf]
    if combined:
        command += ['--toc', '--toc-depth=3', '--metadata=title:Vayu — Computer Science NEA']
    run(command, input=json.dumps(document), text=True)
    # Stage next to the destination so replacement works across filesystems.
    staged = None
    try:
        with tempfile.NamedTemporaryFile(dir=destination.parent, suffix='.pdf', delete=False) as file:
            staged = Path(file.name)
            with temporary_pdf.open('rb') as source:
                shutil.copyfileobj(source, file)
        os.replace(staged, destination)
    finally:
        if staged is not None:
            staged.unlink(missing_ok=True)
    print(f'Built {destination.relative_to(ROOT)}', flush=True)
    for warning in sorted(warnings):
        print(f'  Reference outside this PDF (shown as text): {warning}', file=sys.stderr)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('target', nargs='?', choices=['all', 'individual', 'combined'], default='all')
    args = parser.parse_args()
    try:
        with KEY.open('rb') as file:
            key = tomllib.load(file)
        names = key.get('files')
        if not isinstance(names, list) or not names or not all(isinstance(x, str) for x in names):
            raise ValueError('The key must contain a non-empty files list of paths relative to docs/.')
        selected = [source_path(x) for x in names]
        if len(set(selected)) != len(selected):
            raise ValueError('The key contains duplicate files.')
        with tempfile.TemporaryDirectory(prefix='nea-pdf-') as name:
            temp = Path(name)
            if args.target in ('all', 'individual'):
                sources = sorted(p for p in DOCS.rglob('*.md') if not p.is_relative_to(OUT) and p.is_file())
                for path in sources:
                    build([path.resolve()], OUT / path.relative_to(DOCS).with_suffix('.pdf'), False, temp)
            if args.target in ('all', 'combined'):
                build(selected, OUT / 'NEA.pdf', True, temp)
    except (ValueError, OSError, tomllib.TOMLDecodeError) as exc:
        print(f'PDF build failed: {exc}', file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
