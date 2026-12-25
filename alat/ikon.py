"""Buat ulang assets/ikon.ttf dan ikon-isi.ttf: hanya ikon yang dipakai di kode.
Jalankan lagi kalau menambah ikon baru. Butuh: pip install fonttools
Pakai: python3 alat/ikon.py <folder crate egui-phosphor>"""
import glob, re, subprocess, sys
crate = sys.argv[1]
code = "".join(open(f, encoding="utf8").read() for f in glob.glob("src/**/*.rs", recursive=True))
for pre, var, font, out in [("ic", "regular", "Phosphor.ttf", "ikon.ttf"), ("fi", "fill", "Phosphor-Fill.ttf", "ikon-isi.ttf")]:
    table = dict(re.findall(r'pub const (\w+): &str = "\\u\{(\w+)\}"', open(f"{crate}/src/variants/{var}.rs").read()))
    used = sorted(set(re.findall(rf"\b{pre}::([A-Z][A-Z0-9_]*)", code)))
    missing = [u for u in used if u not in table]
    assert not missing, missing
    subprocess.run(["pyftsubset", f"{crate}/res/{font}", "--unicodes=" + ",".join(table[u] for u in used), f"--output-file=assets/{out}", "--no-hinting", "--notdef-outline"], check=True)
    print(out, len(used))
