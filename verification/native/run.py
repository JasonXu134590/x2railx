#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
import argparse, json, subprocess
from pathlib import Path
parser=argparse.ArgumentParser()
parser.add_argument('--editor',type=Path,required=True,help='Explicit local editor source checkout for interoperability tests')
args=parser.parse_args()
root=Path(__file__).resolve().parents[2]
work=root/'target/editor-verification'; work.mkdir(parents=True,exist_ok=True)
# This optional GPL test executable links both projects to compare file handling.
# Neither release build depends on this manifest, which is generated only on request.
quote=lambda p: json.dumps(str(p.resolve()))
(work/'Cargo.toml').write_text(f'''[package]
name="x2railx-editor-verification"
version="0.0.0"
edition="2021"
license="GPL-3.0-only"
[dependencies]
x2railx={{path={quote(root)}}}
railability={{path={quote(args.editor)}}}
anyhow="1"
serde_json={{version="1",features=["float_roundtrip"]}}
[[test]]
name="interop"
path={quote(root/'verification/native/import.rs')}
[[example]]
name="audit"
path={quote(root/'verification/native/audit.rs')}
''')
subprocess.run(['cargo','test','--manifest-path',str(work/'Cargo.toml'),'--test','interop','--offline'],check=True)
