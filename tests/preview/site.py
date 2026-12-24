#!/usr/bin/env python3
"""Build the live demo: a static website for GitHub Pages.

It holds the production dashboard and sign-in page. Their scripts and styles
are copied byte for byte; only the two HTML files get the lines in HEAD:
mock.js (synthetic answers), the Demo button and a content policy that lets
the browser refuse every network request.

usage: tests/preview/site.py OUT-DIR
"""
import pathlib, re, shutil, sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
PANEL, ASSETS, HERE = ROOT / "src/web/panel", ROOT / "src/web/assets", pathlib.Path(__file__).parent
URL = "https://abolfazlmollazadeh.github.io/ivm/"
ABOUT = "Interactive demo of IVM, a self-hosted monitor for servers, networks and VPN panels. Sample data only."
HEAD = f"""
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self' data:; connect-src 'none'; base-uri 'none'; form-action 'none'">
<meta name="description" content="{ABOUT}">
<link rel="canonical" href="{URL}">
<meta property="og:title" content="IVM live demo"><meta property="og:description" content="{ABOUT}">
<link rel="stylesheet" href="demo/demo.css">
<script src="demo/data.js"></script>
<script src="demo/mock.js"></script>
<script defer src="demo/demo.js"></script>"""

out = pathlib.Path(sys.argv[1])
if out.exists() and any(out.iterdir()):
    sys.exit(f"{out} is not empty")
(out / "assets").mkdir(parents=True)
(out / "demo").mkdir()


def refs(text):
    return {r for r in re.findall(r'(?:src|href)="([^"]+)"|url\(["\']?([^"\')]+)', text) for r in r if r and not re.match(r"https?:|data:|#|\./$", r)}


def source(name):
    name = name.split("?")[0].removeprefix("./")
    for p in (PANEL / name, ASSETS / name.removeprefix("assets/"), ROOT / "assets/logo.svg" if name == "assets/icon.svg" else None):
        if p and p.is_file():
            return p
    sys.exit(f"not found: {name}")


for page, name in ((PANEL / "index.html", "index.html"), (ASSETS / "index.html", "login.html")):
    html = page.read_text(encoding="utf-8")
    for r in refs(re.sub(r"<body.*", "", html, flags=re.S)):
        shutil.copyfile(source(r), out / r)
        if r.endswith(".css"):
            for f in refs(source(r).read_text(encoding="utf-8")):
                shutil.copyfile(source(f), (out / r).parent / f)
    html, n = re.subn(r"(<meta charset=[^>]+>)", lambda m: m[1] + HEAD, html, count=1, flags=re.I)
    if n != 1:
        sys.exit(f"no place for the demo in {page}")
    (out / name).write_text(html, encoding="utf-8")
for f in ("mock.js", "demo.js", "demo.css"):
    shutil.copyfile(HERE / f, out / "demo" / f)
(out / "demo/data.js").write_text(
    "window.IVMPreviewSite=true;window.IVMPreviewPage=/\\/login(\\.html)?$/.test(location.pathname)?'login':'panel';"
    f"window.IVMPreviewCatalog={(HERE / 'catalog.json').read_text(encoding='utf-8').strip()};\n", encoding="utf-8")
files = [p for p in out.rglob("*") if p.is_file()]
print(f"{out}: {len(files)} files, {sum(p.stat().st_size for p in files) / 1024:.0f} KB")
