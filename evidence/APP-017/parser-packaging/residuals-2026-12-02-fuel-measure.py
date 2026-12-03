#!/usr/bin/env python3
"""APP-087 fuel measurement: parser-host (operator form, demo profile) over generated CSV/XLSX."""
import io, json, subprocess, sys, zipfile
from pathlib import Path
target = Path(sys.argv[1]); work = Path(sys.argv[2])
host, wasm = target / "release/parser-host", target / "wasm32-unknown-unknown/release/parser_guest.wasm"
def csv(records, columns, length):
    cell = lambda r, c: (str(r * columns + c) + "x" * length)[-length:] if length > 1 else "7"
    lines = [",".join("c%d" % c for c in range(columns))]
    lines += [",".join(cell(r, c) for c in range(columns)) for r in range(records)]
    return ("\n".join(lines) + "\n").encode()
def northstar(records):
    lines = ["event_id,occurred_on,customer,category,amount"]
    lines += ["EV-%06d,2026-%02d-%02d,Northstar Outfitters %d,Field service,%d.%02d" % (r, r % 12 + 1, r % 28 + 1, r % 97, 100 + r % 900, r % 100) for r in range(records)]
    return ("\n".join(lines) + "\n").encode()
def col(n):
    s = ""
    while True:
        s = chr(65 + n % 26) + s; n = n // 26 - 1
        if n < 0: return s
def xlsx(rows, columns, length):
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml", '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>')
        z.writestr("_rels/.rels", '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>')
        z.writestr("xl/workbook.xml", '<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>')
        z.writestr("xl/_rels/workbook.xml.rels", '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>')
        body = ['<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>']
        for r in range(1, rows + 1):
            body.append('<row r="%d">' % r + "".join('<c r="%s%d" t="inlineStr"><is><t>%s</t></is></c>' % (col(c), r, ("v%d" % (r * columns + c) + "x" * length)[:max(length, 1)]) for c in range(columns)) + "</row>")
        body.append("</sheetData></worksheet>")
        z.writestr("xl/worksheets/sheet1.xml", "".join(body))
    return out.getvalue()
def xlsx_export(rows, columns, length, mixed):
    """The shape a spreadsheet program writes: a shared-string table, a style sheet, and (mixed) typed number and date cells."""
    types = '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>'
    rels = '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>'
    styles = '<?xml version="1.0" encoding="UTF-8"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs></styleSheet>'
    strings, body = [], ['<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>']
    for r in range(1, rows + 1):
        cells = []
        for c in range(columns):
            if mixed and c % 5 == 2:
                cells.append('<c r="%s%d"><v>%d.%02d</v></c>' % (col(c), r, 100 + r % 900, r % 100))
            elif mixed and c % 5 == 3:
                cells.append('<c r="%s%d" s="1"><v>%d</v></c>' % (col(c), r, 45000 + r % 1000))
            else:
                cells.append('<c r="%s%d" t="s"><v>%d</v></c>' % (col(c), r, len(strings)))
                strings.append(("v%d" % (r * columns + c) + "x" * length)[:max(length, 1)])
        body.append('<row r="%d">' % r + "".join(cells) + "</row>")
    body.append("</sheetData></worksheet>")
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml", types)
        z.writestr("_rels/.rels", '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>')
        z.writestr("xl/workbook.xml", '<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>')
        z.writestr("xl/_rels/workbook.xml.rels", rels)
        z.writestr("xl/styles.xml", styles)
        z.writestr("xl/sharedStrings.xml", '<?xml version="1.0" encoding="UTF-8"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="%d" uniqueCount="%d">' % (len(strings), len(strings)) + "".join("<si><t>%s</t></si>" % text for text in strings) + "</sst>")
        z.writestr("xl/worksheets/sheet1.xml", "".join(body))
    return out.getvalue()
def run(label, data, fmt, cells):
    source = work / ("input." + fmt); source.write_bytes(data)
    config = work / "config.json"; config.write_text(json.dumps({"profile": "demo", "format": fmt, **({"sheet": "Data"} if fmt == "xlsx" else {})}))
    done = subprocess.run([str(host), str(wasm), str(source), str(config)], capture_output=True, env={}, timeout=300)
    try:
        report = json.loads(done.stdout)
        result = report["result"]
        outcome = result["status"] if result["status"] == "parsed" else result.get("reason")
    except (ValueError, KeyError, TypeError):
        report, outcome = {}, done.stderr.decode().strip().removeprefix("Error: ") or "undecodable"
    fuel = report.get("fuel_consumed")
    spent = "-" if not fuel else "all" if outcome == "fuel_exhausted" else "%.2fe9, %d per cell, %d%%" % (fuel / 1e9, fuel // cells, fuel * 100 // 5_000_000_000)
    print("| %s | %s | %.1f MB | %s | %s |" % (label, format(cells, ","), len(data) / 1e6, outcome, spent), flush=True)
    return report
print("| Input | Cells | Size | Outcome | Fuel of 5e9 |\n| --- | --- | --- | --- | --- |")
run("CSV 10,000 x 5 Northstar-shaped", northstar(10000), "csv", 50000)
run("CSV 16,000 x 5 Northstar-shaped", northstar(16000), "csv", 80000)
run("CSV 15,000 x 5 Northstar-shaped", northstar(15000), "csv", 75000)
run("CSV 32,000 x 5 Northstar-shaped", northstar(32000), "csv", 160000)
for records, columns in ((10000, 5), (16000, 5), (1562, 32)):
    for length in (1, 8, 16, 32, 64, 128, 256):
        run("CSV %d x %d, %d-character cells" % (records, columns, length), csv(records, columns, length), "csv", records * columns)
for rows, columns, length in ((10000, 5, 8), (10000, 5, 32), (10000, 5, 48), (10000, 5, 64), (8000, 5, 64), (8000, 5, 128), (1562, 32, 8), (10000, 32, 8)):
    run("XLSX %d x %d, %d-character cells" % (rows, columns, length), xlsx(rows, columns, length), "xlsx", rows * columns)
# Review fix (2026-12-02): the export shape, a shared-string table with every string distinct, and with typed cells.
for rows, columns, length, mixed in ((8000, 5, 32, False), (8000, 5, 128, False), (8000, 5, 32, True), (8000, 5, 128, True), (10000, 5, 128, True)):
    run("XLSX %d x %d, shared strings%s, %d-character text" % (rows, columns, ", number and date columns" if mixed else "", length), xlsx_export(rows, columns, length, mixed), "xlsx", rows * columns)
