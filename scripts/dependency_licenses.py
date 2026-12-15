#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
import json, subprocess
from pathlib import Path
root = Path(__file__).resolve().parents[1]
metadata = json.loads(subprocess.check_output(['cargo', 'metadata', '--locked', '--offline', '--format-version', '1'], cwd=root))
text = ['# Rust dependency licenses\n\nGenerated from Cargo.lock and package source notices.\n']
for package in sorted(metadata['packages'], key=lambda p: (p['name'], p['version'])):
    if package['name'] == 'x2railx':
        continue
    text.append(f"\n{'=' * 72}\n{package['name']} {package['version']}\nLicense: {package['license'] or package.get('license_file') or 'REVIEW REQUIRED'}\n")
    folder = Path(package['manifest_path']).parent
    notices = sorted(p for p in folder.iterdir() if p.is_file() and p.name.upper().startswith(('LICENSE', 'LICENCE', 'COPYING', 'COPYRIGHT', 'NOTICE')))
    if not notices:
        raise SystemExit(f"Missing license texts: {package['name']} {package['version']}")
    for notice in notices:
        text.append(f'\n--- {notice.name} ---\n{notice.read_text(errors="replace")}\n')
(root / 'THIRD_PARTY_LICENSES.txt').write_text(''.join(text))
