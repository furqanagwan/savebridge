"""Writes the license texts of the Rust libraries that are compiled into the app.

    python licenses.py <output file>

They come from the sources cargo downloaded to build it, so run it after a build.
"""
import json
import re
import subprocess
import sys
from pathlib import Path

MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""


def libraries() -> list[dict]:
    """What the app links to, directly or through another library. Build tools don't count."""
    command = ['cargo', 'metadata', '--format-version', '1', '--locked',
               '--filter-platform', 'x86_64-pc-windows-msvc']
    done = subprocess.run(command, cwd=Path(__file__).parent, capture_output=True, check=True)
    data = json.loads(done.stdout)
    packages = {p['id']: p for p in data['packages']}
    needs = {n['id']: [d['pkg'] for d in n['deps'] if any(k['kind'] is None for k in d['dep_kinds'])]
             for n in data['resolve']['nodes']}
    app = data['resolve']['root']
    found, left = {app}, [app]
    while left:
        new = set(needs[left.pop()]) - found
        found |= new
        left += new
    return sorted((packages[i] for i in found - {app}), key=lambda p: (p['name'], p['version']))


def texts(package: dict) -> list[str]:
    """The license files of a library. MIT is the one we pick where there is a choice."""
    folder = Path(package['manifest_path']).parent
    files = [f for f in sorted(folder.iterdir())
             if f.is_file() and re.match(r'(un)?licen[sc]e|copying|copyright|notice', f.name, re.I)]
    mit = [f for f in files if 'MIT' in f.name.upper()]
    if mit and re.search(r'\bOR\b|/', package['license'] or ''):
        files = [f for f in files if f in mit or re.match(r'copyright|notice', f.name, re.I)]
    found = [f.read_text('utf-8', 'replace').replace('\r\n', '\n').strip() for f in files]
    if found:
        return found
    if 'MIT' not in (package['license'] or ''):
        raise SystemExit(f'{package["name"]} {package["version"]} has no license text: {package["license"]}')
    # Only named in its Cargo.toml: the standard text, for its authors.
    who = ', '.join(re.sub(r'\s*<.*?>', '', a) for a in package['authors']) or f'the {package["name"]} authors'
    return [f'MIT License\n\nCopyright (c) {who}\n\n{MIT}']


def main() -> None:
    users: dict[str, list[str]] = {}
    found = libraries()
    for package in found:
        for text in texts(package):
            users.setdefault(text, []).append(f'{package["name"]} {package["version"]}')
    line = '=' * 80
    out = ['The Savebridge app is built with these open source libraries.\n']
    out += [f'  {p["name"]} {p["version"]}, {p["license"]}, {p["repository"] or "crates.io"}' for p in found]
    for text, names in users.items():
        out += ['', line, *names, line, '', text]
    Path(sys.argv[1]).write_text('\n'.join(out) + '\n', 'utf-8')
    print(f'{len(found)} libraries, {len(users)} license texts')


if __name__ == '__main__':
    main()
