#!/usr/bin/env python3
"""Draws docs/images/funzioni/*.svg, the pictures of docs/FUNZIONI.md's tables,
and writes how many features it lists in its title and in the README.

    scripts/feature-pictures.py            draws those that changed
    scripts/feature-pictures.py --check    changes nothing; exits 1 when one
                                           is older than its table, or the
                                           number isn't the rows'

Each picture's file and title are the ones its `<img>` in FUNZIONI.md names,
and its rows those of the table under it. A feature is a row whose name is in
bold with asterisks, in any table. The news of the version at the top repeats
rows of the list, so its names are in <b> and aren't counted.
"""

import html
import re
import sys
import textwrap
from pathlib import Path

DOCS = Path(__file__).resolve().parent.parent / "docs"
LIST = DOCS / "FUNZIONI.md"
PICTURES = DOCS / "images" / "funzioni"
README = DOCS.parent / "README.md"

# How many characters of a name and of what it does fit in a line, and how
# tall a line is.
NAME, WORDS, LINE = 24, 86, 23


def tables(text):
    """Each picture's file with its title and rows."""
    found, rows = {}, None
    for line in text.splitlines():
        picture = re.search(
            r'images/funzioni/([^"/]+\.svg)" width="1200" alt="([^"]+)"', line
        )
        if picture:
            rows = []
            found[picture[1]] = (html.unescape(picture[2]), rows)
        elif line.startswith("## "):
            rows = None
        elif rows is not None:
            row = re.match(r"^\| \*\*(.+?)\*\* \| (.*) \|$", line)
            if row:
                rows.append((row[1], row[2].replace("\\|", "|")))
    return found


def counted():
    """The list and the README, each with its bytes and those with the number
    of features the list has now. Bytes, so the line ends stay as they are."""
    listed = LIST.read_bytes()
    count = str(len(re.findall(rb"^\| \*\*", listed, re.M))).encode()
    readme = README.read_bytes()
    return [
        (
            LIST,
            listed,
            re.sub(
                rb"\A(# Tutte le funzioni \()\d+", rb"\g<1>" + count, listed
            ),
        ),
        (
            README,
            readme,
            re.sub(
                rb'(docs/FUNZIONI\.md">[^\n\d]*)\d+(?= funzioni)',
                rb"\g<1>" + count,
                readme,
            ),
        ),
    ]


def esc(text):
    return html.escape(text, quote=False).replace('"', "&quot;")


def render(title, rows):
    """The picture of a table, as its whole file."""
    body, embers, seps = [], [], []
    y = 132
    for i, (n, d) in enumerate(rows):
        nl = textwrap.wrap(n, NAME)
        dl = textwrap.wrap(d, WORDS)
        k = max(len(nl), len(dl))
        h = max(78, LINE * k + 32)
        last = i == len(rows) - 1
        fill = '#100d0e' if i % 2 == 0 else '#171112'
        body.append(f'  <rect x="12" y="{y}" width="1176" height="{h+3 if last else h}" fill="{fill}"/>')
        b0 = y + (h - LINE * k) // 2 + 17
        cy = b0 - 6
        embers.append(f'    <path d="M31 {cy} l5 -8 l5 8 l-5 8Z"/>')
        txt = ''.join(f'<text x="52" y="{b0+LINE*j}" class="n">{esc(t)}</text>' for j, t in enumerate(nl))
        txt += ''.join(f'<text x="362" y="{b0+LINE*j}" class="d">{esc(t)}</text>' for j, t in enumerate(dl))
        body.append('  '+txt)
        y += h
        if not last:
            seps.append(f'M12 {y} H1188')
    end = y            # rows end (without the last row's +3)
    H = end + 15
    s = H - 615
    cnt = f'{len(rows)} funzion' + ('e' if len(rows) == 1 else 'i')
    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="{H}" viewBox="0 0 1200 {H}">
<defs>
  <linearGradient id="header" x1="0" y1="0" x2="1" y2="0">
    <stop offset="0" stop-color="#8f0710"/>
    <stop offset=".48" stop-color="#df160d"/>
    <stop offset="1" stop-color="#ff6500"/>
  </linearGradient>
  <linearGradient id="edge" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="#ff3b22"/>
    <stop offset=".55" stop-color="#a80b13"/>
    <stop offset="1" stop-color="#ff7a12"/>
  </linearGradient>
  <linearGradient id="flame" x1="0" y1="1" x2="0" y2="0">
    <stop offset="0" stop-color="#ff2600" stop-opacity="0"/>
    <stop offset=".55" stop-color="#ff3b00" stop-opacity=".42"/>
    <stop offset="1" stop-color="#ffb000" stop-opacity="0"/>
  </linearGradient>
  <linearGradient id="gold" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="#ffcc58"/>
    <stop offset=".5" stop-color="#ff5a16"/>
    <stop offset="1" stop-color="#b30c12"/>
  </linearGradient>
  <filter id="glow" x="-60%" y="-60%" width="220%" height="220%">
    <feGaussianBlur stdDeviation="7" result="b"/>
    <feMerge><feMergeNode in="b"/><feMergeNode in="SourceGraphic"/></feMerge>
  </filter>
  <filter id="soft" x="-20%" y="-60%" width="140%" height="220%">
    <feGaussianBlur stdDeviation="3" result="b"/>
    <feMerge><feMergeNode in="b"/><feMergeNode in="SourceGraphic"/></feMerge>
  </filter>
  <pattern id="grain" width="38" height="38" patternUnits="userSpaceOnUse">
    <circle cx="4" cy="8" r="1" fill="#ff6a24" opacity=".14"/>
    <circle cx="27" cy="29" r=".8" fill="#ffb34a" opacity=".12"/>
  </pattern>
  <clipPath id="clip"><rect x="10" y="10" width="1180" height="{H-20}" rx="20"/></clipPath>
  <style>text{{font-family:"Segoe UI","Helvetica Neue",Arial,sans-serif}}.h{{font-size:30px;font-weight:800;fill:#fff;letter-spacing:1px}}.c{{font-size:18px;font-weight:700;fill:#ffe3c8}}.th{{font-size:14px;font-weight:700;fill:#ff9a6a;letter-spacing:2px}}.n{{font-size:19px;font-weight:700;fill:#ff5a3c}}.d{{font-size:17px;fill:#ece4e1}}</style>
</defs>

<g clip-path="url(#clip)">
<g opacity=".65" filter="url(#glow)">
  <path d="M0 180 C35 130 12 95 58 45 C54 115 102 117 87 180 C127 130 116 84 158 20 C157 100 195 118 177 180Z" fill="url(#flame)"/>
  <path d="M1040 180 C1082 120 1050 86 1104 22 C1097 108 1150 119 1133 180 C1170 130 1168 82 1200 48 L1200 200Z" fill="url(#flame)"/>
  <path d="M0 {615+s} C35 {550+s} 15 {510+s} 65 {465+s} C57 {540+s} 105 {552+s} 88 {615+s}Z" fill="url(#flame)"/>
  <path d="M1110 {615+s} C1148 {545+s} 1120 {510+s} 1175 {458+s} C1166 {540+s} 1200 {554+s} 1200 {615+s}Z" fill="url(#flame)"/>
</g>
</g>

<g clip-path="url(#clip)">
  <rect x="10" y="10" width="1180" height="{H-20}" rx="20" fill="#0b090a"/>
  <rect x="10" y="10" width="1180" height="76" fill="url(#header)"/>
  <rect x="10" y="10" width="1180" height="{H-20}" fill="url(#grain)" opacity=".7"/>
  <path d="M34 28 H1165" stroke="#ffb15c" stroke-opacity=".28" stroke-width="1"/>
  <path d="M34 68 H1165" stroke="#ffb15c" stroke-opacity=".25" stroke-width="1"/>
  <text x="40" y="59" class="h" filter="url(#soft)">{esc(title.upper())}</text><text x="1160" y="57" class="c" text-anchor="end">{cnt}</text>
  <rect x="12" y="86" width="1176" height="46" fill="#19090b"/>
  <text x="52" y="115" class="th">FUNZIONE</text><text x="362" y="115" class="th">COSA FA</text>
{chr(10).join(body)}
  <path d="M340 86 V{H-10}" stroke="#70201b" stroke-opacity=".55" stroke-width="1.5"/>
  <path d="M12 132 H1188" stroke="#b52a1c" stroke-opacity=".45"/>
  <g stroke="#64201b" stroke-opacity=".35" stroke-width="1">
    <path d="{' '.join(seps)}"/>
  </g>
  <g fill="url(#gold)" opacity=".85" filter="url(#glow)">
{chr(10).join(embers)}
  </g>
  <path d="M0 {604+s} C160 {580+s} 220 {620+s} 365 {600+s} S620 {580+s} 770 {603+s} S1030 {625+s} 1200 {590+s}" fill="none" stroke="#ff3c16" stroke-opacity=".35" stroke-width="3" filter="url(#glow)"/>
</g>

<rect x="10" y="10" width="1180" height="{H-20}" rx="20" fill="none" stroke="#5d1013" stroke-width="9"/>
<rect x="10" y="10" width="1180" height="{H-20}" rx="20" fill="none" stroke="url(#edge)" stroke-width="2.8"/>
<rect x="17" y="17" width="1166" height="{H-34}" rx="15" fill="none" stroke="#ff7a32" stroke-opacity=".28" stroke-width="1"/>

<g fill="#ffb33f" filter="url(#glow)">
  <circle cx="27" cy="27" r="2.5"/><circle cx="1173" cy="27" r="2.5"/>
  <circle cx="27" cy="{H-27}" r="2.5"/><circle cx="1173" cy="{H-27}" r="2.5"/>
</g>
</svg>
'''


def main():
    check = sys.argv[1:] == ["--check"]
    if sys.argv[1:] and not check:
        sys.exit(__doc__)
    old = []
    for path, kept, now in counted():
        if kept == now:
            continue
        old.append(path.name)
        if not check:
            path.write_bytes(now)
    for name, (title, rows) in tables(LIST.read_text(encoding="utf-8")).items():
        picture = PICTURES / name
        drawn = render(title, rows).encode()
        # Git may have written it with Windows' line ends.
        kept = picture.read_bytes().replace(b"\r\n", b"\n") if picture.exists() else None
        if kept == drawn:
            continue
        old.append(name)
        if not check:
            picture.write_bytes(drawn)
    for name in old:
        print(f"{name}: {'older than its table' if check else 'written'}")
    if check and old:
        sys.exit("Run scripts/feature-pictures.py")


if __name__ == "__main__":
    main()
