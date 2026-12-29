#!/usr/bin/env python3
"""Makes the architecture sheet again from the code. It needs Python 3 and Chromium,
or Nix, which brings Chromium. From anywhere:

    python3 docs/architecture/source/refresh.py

writes docs/architecture (README.md, the HTML and the PDF) and the README's picture.
`--copy FOLDER` writes a private copy there instead, its links to this checkout.
template.html has the text, facts.json the numbers looked for in the code, and
names-en.json the English names of what docs/FUNZIONI.md lists."""
import argparse, base64, datetime, glob, html, json, os, pathlib, re, shutil, subprocess, tempfile
here = pathlib.Path(__file__).resolve().parent
repo = here.parents[2]
args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
args.add_argument("--copy", type=pathlib.Path, metavar="FOLDER")
args = args.parse_args()
out = args.copy.resolve() if args.copy else here.parent
SITE = "https://github.com/Spike848/BACKCORD/blob/main/"
def git(*a):
    # git.exe: under WSL, a worktree Windows made names its repository by a Windows path.
    for program in ("git", "git.exe"):
        try: r = subprocess.run([program, *a], cwd=repo, capture_output=True, text=True)
        except OSError: continue
        if r.returncode == 0: return r.stdout.strip()
    return None
commit = git("rev-parse", "--short=8", "HEAD") or "?"
if git("status", "--porcelain", "--untracked-files=no", "--", "src", "crates", "vendor", "scripts", "testing"): commit += " with changes"
read = lambda p: (repo / p).read_text(encoding="utf-8", errors="replace")
esc = lambda s: html.escape(s, quote=False)
warn = []
PK = [("backcord", "src", "Executable. Uses backcord-iced, backcord-core"),
      ("backcord-iced", "crates/backcord-iced/src", "Uses backcord-iced-kit, backcord-core"),
      ("backcord-iced-kit", "crates/backcord-iced-kit/src", "Knows nothing of the core"),
      ("backcord-core", "crates/backcord-core/src", "Uses backcord-discord. No UI framework"),
      ("backcord-discord", "crates/backcord-discord/src", "Everything Discord-specific")]
en = json.loads((here / "names-en.json").read_text(encoding="utf-8"))
NOTES = en["modules"]
# Credits are in THIRD_PARTY.md and in the files themselves, so the notes here name no other client.
OTHERS = re.compile(r"Phoenix|Vencord|Equicord|Testcord|Illegalcord|Vesktop|client mod|\bported\b|selfbot", re.I)
def lines(p):
    with open(p, "rb") as f: return sum(1 for _ in f)
def describe(text):
    d = []
    for l in text.splitlines()[:60]:
        if l.startswith("//!"):
            if not l[3:].strip() and d: break
            d.append(l[3:].strip())
        elif d: break
    s = re.sub(r"\[([^\]]+)\]\([^)]*\)", r"\1", " ".join(d))
    s = re.sub(r"\[?`([^`]+)`\]?", r"\1", s).strip()
    m = re.match(r"(.*?[.])(?=\s+[A-Z]|$)", s)
    return (m.group(1) if m else s).rstrip(":").strip()
mods, pk = {}, ""
for name, folder, note in PK:
    root = repo / folder
    names = sorted({p.stem if p.suffix == ".rs" else p.name for p in root.iterdir()
                    if p.suffix == ".rs" or p.is_dir()} - {"lib"})
    rows = []
    for n in names:
        fs = [root / (n + ".rs")] if (root / (n + ".rs")).exists() else []
        if (root / n).is_dir(): fs += (root / n).rglob("*.rs")
        first = next((p for p in (root / (n + ".rs"), root / n / "mod.rs") if p.exists()), root / n)
        rows.append((n, sum(map(lines, fs)), str(first.relative_to(repo)).replace("\\", "/"),
                     NOTES.get(f"{name}/{n}") or (describe(first.read_text(encoding="utf-8")) if first.is_file() else "")))
        # A large module's own files, so each can be found from here.
        inside = sorted(((lines(f), str(f.relative_to(root / n)).replace("\\", "/")[:-3]) for f in fs if f != first), reverse=True)
        if len(inside) > 1 and rows[-1][1] > 3000:
            rows[-1] = rows[-1][:3] + (rows[-1][3].rstrip(".") + ". Parts: " + ", ".join(f"{part} {count:,}" for count, part in inside[:16])
                                       + (f" and {len(inside) - 16} more" if len(inside) > 16 else ""),)
        if OTHERS.search(rows[-1][3]): warn.append(f"another client is named in the note of {name}/{n}: write one in modules in names-en.json")
        if not rows[-1][3]: warn.append(f"no note for the module {name}/{n}: add it to modules in names-en.json")
    mods[name] = rows
    every = list(root.rglob("*.rs"))
    big = sorted(rows, key=lambda r: -r[1])[:18]
    pk += (f'<div><h3>{name}</h3><p>{esc(note)}</p><p class="big">{sum(map(lines, every)):,} lines<span>{len(every)} files</span></p><ul>'
           + "".join(f"<li><code>{n}</code><b>{c:,}</b></li>" for n, c, _, _ in big) + "</ul></div>")
def variants(path, enum):
    m = re.search(r"pub enum " + enum + r" \{(.*?)\n\}", read(path), re.S)
    if not m: warn.append(f"enum {enum} is gone from {path}"); return []
    return re.findall(r"^    ([A-Z]\w+)", m.group(1), re.M)
say = lambda v: re.sub(r"(?<=[a-z])(?=[A-Z])", " ", v)
def named(path, pattern, vs):
    names = dict(re.findall(pattern, read(path)))
    for v in vs:
        if v not in names: warn.append(f"no title found for the page {v} in {path}")
    return [names.get(v, say(v)) for v in vs]
pages = named("crates/backcord-iced/src/settings/mod.rs", r'Section::(\w+) => backcord_iced_kit::i18n::tr\("(.+?)"\)', variants("crates/backcord-iced/src/settings/mod.rs", "Section"))
srv = named("crates/backcord-iced/src/server_settings/mod.rs", r'S::(\w+) => \("(.+?)", Icon', variants("crates/backcord-core/src/chat.rs", "SettingsSection"))
chan = [say(v) for v in variants("crates/backcord-core/src/application/channel_settings/mod.rs", "ChannelSection")]
tsv = {}
for l in read("crates/backcord-iced-kit/src/i18n.tsv").splitlines():
    a = l.split("\t")
    if len(a) == 2 and len(a[0]) < 60: tsv.setdefault(a[1].lower(), a[0]); tsv.setdefault(a[0].lower(), a[0])
groups, cur = [("Novità", [])], None
for l in read("docs/FUNZIONI.md").splitlines():
    if l.startswith("## Novità"): groups[0] = (l[3:].strip(), groups[0][1])
    m = re.search(r"<summary>(.*?)</summary>", l)
    if m:
        t = re.sub(r"^\S+ ", "", re.sub(r"<[^>]*>", "", m.group(1)).split(": testo")[0]).strip()
        groups.append((t, []))
    m = re.match(r"\| \*\*(.+?)\*\*", l)
    if m:
        n = m.group(1); e = en["functions"].get(f"{groups[-1][0]}/{n}") or en["functions"].get(n) or tsv.get(n.lower())
        if not e: warn.append(f"no English name for the function: {n}"); e = n
        # Some labels are headings, in capitals: here they're names.
        if e.isupper() and not n.isupper(): e = e.capitalize().replace(" dns", " DNS")
        groups[-1][1].append(e)
groups = [(en["groups"].get(t) or re.sub(r"^Novità della ", "New in ", t), f) for t, f in groups if f]
li = lambda xs: "".join(f"<li>{esc(x)}</li>" for x in xs)
fnh = "".join(f'<div class="g"><h3>{esc(t)}<span>{len(f)}</span></h3><ul>{li(f)}</ul></div>' for t, f in groups)
def modhtml(link):
    r = ""
    for name, rows in mods.items():
        r += f"<h3>{name}<span>{len(rows)}</span></h3><ul>"
        for n, c, p, d in rows:
            b = f'<a href="{link}{p}">{n}</a>' if link else n
            r += f"<li><b>{b}<i>{c:,}</i></b>{esc(d)}</li>"
        r += "</ul>"
    return r
tpl = (here / "template.html").read_text(encoding="utf-8")
tracked = [str(p.relative_to(repo)).replace("\\", "/") for d in ("src", "crates", "testing", "scripts", "docs", "vendor/deep_filter", "vendor/davey", "vendor/nnnoiseless")
           for p in [repo / d, *(repo / d).rglob("*")] if "/target/" not in str(p)]
for c in sorted({x.strip() for m in re.findall(r"<code>([^<@]+)</code>", tpl) for x in m.split(",")}):
    if re.search(r"\.(rs|c|cc|ts|md|tsv)$|/", c):
        c = c.rstrip("*").rstrip("/")
        if not any(t == c or t.endswith("/" + c) for t in tracked): warn.append(f"named on the sheet but gone: {c}")
for f in json.loads((here / "facts.json").read_text(encoding="utf-8")):
    p = repo / f["file"]
    if not p.exists() or not re.search(f["regex"], p.read_text(encoding="utf-8")): warn.append(f"check this number: {f['name']} ({f['file']})")
version = re.search(r'^version = "(.+?)"', read("Cargo.toml"), re.M).group(1)
d = datetime.date.today()
# Set by hand from the last full run: tests.json, beside this file.
tests = json.loads((here / "tests.json").read_text(encoding="utf-8"))
keep = {"TESTS": f"{tests['workspace']:,}", "FAKE": f"{tests['fake_discord']:,}", "PK": pk, "PAGES": li(pages), "SRV": li(srv), "CHAN": li(chan), "FN": fnh, "NP": len(pages), "NS": len(srv), "NC": len(chan),
        "NF": sum(len(f) for _, f in groups), "NM": sum(map(len, mods.values())), "VERSION": version, "COMMIT": commit,
        "DATE": f"{d.day} {d:%B %Y}", "DM": base64.b64encode((repo / "crates/backcord-iced-kit/fonts/DMSans[opsz,wght].ttf").read_bytes()).decode(),
        "MONO": base64.b64encode((here / "CascadiaMono.woff2").read_bytes()).decode()}
def page(height, link, extra=""):
    s = tpl
    for k, v in {**keep, "MOD": modhtml(link), "H": height}.items(): s = s.replace(f"@@{k}@@", str(v))
    return s.replace("</body>", extra + "</body>")
found = [p for p in map(shutil.which, ("chromium", "chromium-browser", "google-chrome")) if p] or sorted(glob.glob("/nix/store/*-chromium-*/bin/chromium"))
browser = [found[-1]] if found else ["nix", "run", "nixpkgs#chromium", "--"]
tmp = pathlib.Path(tempfile.mkdtemp())
def chrome(*a):
    return subprocess.run([*browser, "--headless", "--disable-gpu", "--no-first-run", "--hide-scrollbars", f"--user-data-dir={tmp}/p", *a],
                          capture_output=True, text=True, timeout=240).stdout
CHECK = """<script>document.fonts.ready.then(()=>{const r=[];document.querySelectorAll('.sheet *').forEach(b=>{if(b.clientWidth&&b.scrollWidth>b.clientWidth+2&&!b.closest('svg')&&!b.classList.contains('ar')&&getComputedStyle(b).display!=='inline')r.push(b.textContent.slice(0,40))});document.body.setAttribute('data-r',JSON.stringify({h:[...document.querySelectorAll('.sheet')].map(s=>Math.ceil(s.getBoundingClientRect().height)),over:r}))})</script>"""
(tmp / "m.html").write_text(page(0, "", CHECK), encoding="utf-8")
m = re.search(r'data-r="(.*?)"', chrome("--window-size=5000,3000", "--virtual-time-budget=5000", "--dump-dom", f"file://{tmp}/m.html#print"))
r = json.loads(html.unescape(m.group(1)))
warn += [f"text spills out: {x}" for x in r["over"]]
# GitHub shows no HTML: that one is downloaded and opened, so its links are whole addresses.
to = lambda folder: os.path.relpath(repo, folder).replace("\\", "/") + "/"
link = to(out) if args.copy else SITE
(out / "backcord-architecture.html").write_text(page(0, link), encoding="utf-8")
# A PDF page may be 200 inches (19,200 px) long at most: a longer sheet is printed smaller.
copies = out / "copies" if args.copy else out; copies.mkdir(parents=True, exist_ok=True)
H = r["h"][0] + 4; z = min(1, 19000 / H)
pdf = page(H, "").replace(f"size:5000px {H}px", f"size:{5000 * z:.0f}px {H * z + 2:.0f}px").replace("</style>", f"#s1{{zoom:{z};min-height:0}}body{{width:{5000 * z:.0f}px}}</style>")
if z < 1 and f"size:{5000 * z:.0f}px" not in pdf: warn.append("the PDF's page size wasn't set")
(tmp / "p.html").write_text(pdf, encoding="utf-8")
chrome("--no-pdf-header-footer", "--disable-pdf-tagging", f"--print-to-pdf={tmp}/a.pdf", f"file://{tmp}/p.html#print")
shutil.copyfile(tmp / "a.pdf", copies / "backcord-architecture.pdf")
# The README's picture: section 2 with its titles alone, large enough to read there.
picture = repo / "docs/images/readme/schema.png"
if not args.copy:
    css = """html,body{width:1760px}body{padding:44px 40px}.ov{grid-template-columns:1fr 118px 1fr 118px 1fr 118px 1fr 118px 1fr;gap:30px 0}
.cap{text-align:center}.cap h3{font-size:30px}.cap p,.nd p,.nd dl,.nd code{display:none}.nd{padding:18px 14px;justify-content:center;min-height:142px}
.nd h4{font-size:28px;margin:0;flex-direction:column;gap:9px;text-align:center}.nd h4 b{min-width:38px;height:38px;border-radius:19px;font-size:22px}.ar em{font-size:21px;bottom:18px}
.key{grid-template-columns:repeat(4,auto);justify-content:center;font-size:25px;margin-top:38px}"""
    s = page(0, "").replace("::", "::<wbr>")
    ov = re.search(r'<div class="ov">.*?</section>', s, re.S).group(0).replace("</section>", "")
    key = re.search(r'<div class="key">.*?</div>', s, re.S).group(0)
    (tmp / "o.html").write_text(s.split("</style>")[0] + css + "</style><body>" + ov + key, encoding="utf-8")
    chrome("--window-size=1760,722", "--virtual-time-budget=5000", f"--screenshot={tmp}/o.png", f"file://{tmp}/o.html")
    shutil.copyfile(tmp / "o.png", picture)
shutil.rmtree(tmp, ignore_errors=True)
# The same, as text.
plain = lambda s: re.sub(r"\s+", " ", html.unescape(re.sub(r"<[^>]+>", " ", s))).strip()
where = "" if copies == out else "../"
md = [f"""# BACKCORD internal architecture

![The overview of section 2: the ten steps of one action, from the window to Discord and back]({to(copies)}docs/images/readme/schema.png)

Version {version}, commit {commit}, {keep['DATE']}. The same on one large sheet: [PDF](backcord-architecture.pdf), or
[HTML]({where}backcord-architecture.html), which has a search: download it and open it in a browser. How each part works in detail is in
[the docs]({to(copies)}docs/architecture.md). Made by [source/refresh.py]({to(copies)}docs/architecture/source/refresh.py): don't edit it here.
"""]
body = page(0, "").split("<b>17</b><h2>")[0]
for sec in re.findall(r"<section.*?</section>", body, re.S):
    n, t, note = re.search(r"<b>(\d+)</b><h2>(.*?)</h2><p>(.*?)</p>", sec, re.S).groups()
    md.append(f"\n## {n}. {plain(t)}\n\n{plain(note)}\n")
    rest = sec.split("</header>", 1)[1]
    if n == "2": rest = re.sub(r"<h3[^>]*>.*?</h3>", "", rest, flags=re.S)
    for tok in re.finditer(r'<h3[^>]*>(.*?)</h3>|<div class="nd([^"]*)">(.*?)</div>|<table>(.*?)</table>|<p class="big">(.*?)</p>|<li>(.*?)</li>', rest, re.S):
        h3, k, nd, tb, big, item = tok.groups()
        if h3 is not None: md.append(f"\n### {plain(h3)}\n")
        elif nd is not None:
            q = plain(re.search(r"<h4>(.*?)</h4>", nd, re.S).group(1)); b = plain(re.search(r"<p>(.*?)</p>", nd, re.S).group(1))
            kv = "; ".join(f"{plain(a)}: {plain(c)}" for a, c in re.findall(r"<dt>(.*?)</dt><dd>(.*?)</dd>", nd, re.S))
            c = re.search(r"<code>(.*?)</code>", nd, re.S)
            md.append(f"- **{q}**: {b}" + (f" {kv}." if kv else "") + (f" (`{plain(c.group(1))}`)" if c else ""))
        elif tb is not None:
            rows = [[plain(c) for c in re.findall(r"<t[hd]>(.*?)</t[hd]>", r2, re.S)] for r2 in re.findall(r"<tr>(.*?)</tr>", tb, re.S)]
            md.append("\n| " + " | ".join(rows[0]) + " |\n|" + "---|" * len(rows[0]))
            md += ["| " + " | ".join(r2) + " |" for r2 in rows[1:]]
        elif big is not None: md.append(plain(big) + "\n")
        else:
            lead = re.match(r"<b>(.*?)</b>(?=\w)", item)
            md.append(f"- **{plain(lead.group(1))}.** {plain(item[lead.end():])}" if lead else f"- {plain(item)}")
steps = [i for i, x in enumerate(md) if re.match(r"- \*\*\d+ ", x)]  # section 2, in the order of its steps
for i, x in zip(steps, sorted((md[i] for i in steps), key=lambda x: int(re.search(r"\d+", x).group()))): md[i] = x
md.append(f"\n## 17. Function index\n\n{keep['NF']} functions.\n")
md += [f"- **{t}** ({len(f)}): {', '.join(f)}" for t, f in groups]
md.append(f"\n## 18. Module index\n\n{keep['NM']} modules, with their lines of Rust.\n")
for name, rows in mods.items():
    md.append(f"\n### {name}\n\n| Module | Lines | What it is |\n|---|---|---|")
    md += [f"| [{n}]({to(copies)}{p}) | {c:,} | {x.replace('|', '/')} |" for n, c, p, x in rows]
(copies / ("backcord-architecture.md" if args.copy else "README.md")).write_text("\n".join(md) + "\n", encoding="utf-8")
print("sheets", r["h"], "functions", keep["NF"], "modules", keep["NM"], "pages", len(pages), len(srv), len(chan))
print("\n".join("WARNING " + w for w in warn) or "Everything on the sheet still matches the code.")
