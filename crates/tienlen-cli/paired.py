"""Build a standalone comparison CLI linking the original AI and current AI to one core."""
import subprocess as sp, sys
from pathlib import Path
root = Path(__file__).resolve().parents[2]
out = root / 'target' / 'paired'
base = out / 'baseline'
base.mkdir(parents=True,exist_ok=True)
prefix='crates/tienlen-ai/src/'
def git(*args):
    return sp.check_output(['git',*args],cwd=root)
for name in git('ls-tree','-r','--name-only','129adb1',prefix).decode().splitlines():
    (base/Path(name).name).write_bytes(git('show','129adb1:'+name))
def dep(name):
    return (root/'crates'/name).as_posix()
(base/'Cargo.toml').write_text(f"""[package]
name="control-ai"
version="0.1.0"
edition="2021"
[lib]
path="lib.rs"
[dependencies]
tienlen-core={{path="{dep('tienlen-core')}"}}
""")
(out/'Cargo.toml').write_text(f"""[workspace]
[package]
name="paired"
version="0.1.0"
edition="2021"
[[bin]]
name="paired"
path="{dep('tienlen-cli')}/paired.rs"
[dependencies]
control-ai={{path="baseline"}}
tienlen-ai={{path="{dep('tienlen-ai')}"}}
tienlen-core={{path="{dep('tienlen-core')}"}}
[profile.release]
panic="abort"
lto="thin"
codegen-units=1
""")
sp.run(['cargo','run','--release','--',*sys.argv[1:]],cwd=out,check=True)
