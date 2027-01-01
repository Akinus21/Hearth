#!/usr/bin/env python3
"""Update hearth.rb homebrew formula with a new version/sha.

Usage: VER=0.1.0 SOURCE_SHA=<sha256 of tarball> \
       ROOT_URL=https://github.com/Akinus21/Hearth/releases/download \
       python3 scripts/update_formula.py <path-to-hearth.rb>
"""
import re, sys, os

formula_path = sys.argv[1]
ver = os.environ['VER']
source_sha = os.environ['SOURCE_SHA']
root_url = os.environ['ROOT_URL']

with open(formula_path) as f:
    c = f.read()

c = re.sub(r'^  version "[^"]*"', f'  version "{ver}"', c, flags=re.MULTILINE)
url_new = f'{root_url}/v{ver}/hearth-v{ver}.x86_64_linux.tar.gz'
c = re.sub(r'^  url "[^"]*"', f'  url "{url_new}"', c, flags=re.MULTILINE)
c = re.sub(r'^  sha256 "[^"]*"', f'  sha256 "{source_sha}"', c, flags=re.MULTILINE)

with open(formula_path, 'w') as f:
    f.write(c)

print(f'Updated {formula_path} to version {ver}')
for line in c.split('\n'):
    if any(k in line for k in ['version', 'url', 'sha256']):
        print(f'  {line}')
