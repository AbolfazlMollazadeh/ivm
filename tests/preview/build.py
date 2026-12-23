#!/usr/bin/env python3
"""Build the interactive preview: one HTML file that needs no server.

It holds the production dashboard and sign-in page, byte for byte except for
the lines listed in NAV (a file cannot navigate between addresses), plus
mock.js (synthetic answers) and bar.js (the preview control).

usage: tests/preview/build.py OUT.html
"""
import base64, json, pathlib, re, sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
PANEL, ASSETS, HERE = ROOT / "src/web/panel", ROOT / "src/web/assets", pathlib.Path(__file__).parent
NAV = [("location.replace('login')", "IVMPreview.nav('login')"), ("location.replace('./')", "IVMPreview.nav('home')"), ("here=r=>pages[r]&&FILES[r].every(f=>got.get(f)===true)", "here=r=>!!pages[r]")]


def read(p):
    return p.read_text(encoding="utf-8")


def page(html, folder, name):
    if name == "panel":  # the scripts that the dashboard loads when a page is opened
        more = [p.name for p in sorted(PANEL.glob("*.js")) if f'src="{p.name}"' not in html]
        html = html.replace("</head>", "".join(f'<script defer src="{f}"></script>' for f in more) + "</head>")
    data = lambda p, mime: f"data:{mime};base64," + base64.b64encode(p.read_bytes()).decode()
    last = []

    def script(m):
        src, js = m[1], read(folder(m[1]))
        if name == "login":
            js = js.replace("/\\/login$/.test(location.pathname)", "true")
        for a, b in NAV:
            js = js.replace(a, b)
        js = js.replace("</script", "<\\/script")
        tag = f"<script>/* {src} */\n{js}</script>"
        if "defer" in m[0]:  # inline scripts cannot be deferred: they go last
            last.append(tag)
            return ""
        return tag

    html = re.sub(r'<link rel="stylesheet" href="([^"]+)">', lambda m: f"<style>/* {m[1]} */\n{read(folder(m[1]))}</style>", html)
    html = re.sub(r'<script[^>]*?src="([^"]+)"[^>]*></script>', script, html)
    html = re.sub(r'(href|src)="(assets/[^"]+\.svg)"', lambda m: m[1] + '="' + data(ROOT / "assets/logo.svg", "image/svg+xml") + '"', html)
    left = re.findall(r'(?:src|href)="(?!https://|data:|#)([^"]+)"', re.sub(r"<script>.*?</script>", "", html, flags=re.S))
    if left:
        sys.exit(f"not embedded: {left}")
    mock, bar = read(HERE / "mock.js"), read(HERE / "bar.js")
    first = f"<script>window.IVMPreviewPage='{name}';</script><script>{mock}</script><script>{bar}</script>"
    policy = "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval'; style-src 'unsafe-inline'; img-src data:; font-src data:; frame-src 'self' file:\">"
    html = re.sub(r"(<meta charset=[^>]+>)", lambda m: m[1] + policy + first, html, count=1, flags=re.I)
    return html.replace("</body>", "".join(last) + "</body>")


pages = {
    "panel": page(read(PANEL / "index.html"), lambda s: ASSETS / s[7:] if s.startswith("assets/") else PANEL / s, "panel"),
    "login": page(read(ASSETS / "index.html"), lambda s: ASSETS / s.removeprefix("assets/"), "login"),
}
text = json.dumps(pages).replace("</", "<\\/")
out = pathlib.Path(sys.argv[1])
out.write_text(
    "<!doctype html><meta charset=\"UTF-8\"><title>IVM v1.0.7 preview (synthetic data)</title>\n"
    "<!-- Interactive preview of IVM v1.0.7. Synthetic data only; nothing is measured and no request leaves this file. Built by tests/preview/build.py. -->\n"
    f"<script>const p={text};document.open();document.write(p[location.hash==='#login'?'login':'panel']);document.close()</script>\n",
    encoding="utf-8",
)
print(f"{out} {out.stat().st_size / 1024:.0f} KB")
