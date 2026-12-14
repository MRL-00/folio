#!/usr/bin/env python3
"""Generate fixtures/Folio intake form.pdf, a small AcroForm fixture with known fields.

The PDF is written by hand (no dependencies) so the field names, types, options and
rects are deterministic for the forms and agent parts. Run from the repository root:

    python3 scripts/make-fillable-fixture.py
"""
from pathlib import Path

W, H = 595.0, 842.0  # A4 in PDF points


class Pdf:
    def __init__(self):
        self.objects = []

    def reserve(self):
        self.objects.append(None)
        return len(self.objects)

    def set(self, ref, body):
        self.objects[ref - 1] = body

    def add(self, body):
        self.objects.append(body)
        return len(self.objects)

    def stream(self, entries, data):
        if isinstance(data, str):
            data = data.encode("latin-1")
        body = f"<< {entries} /Length {len(data)} >>\nstream\n".encode("latin-1")
        return body + data + b"\nendstream"

    def write(self, path):
        out = bytearray(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n")
        offsets = [0]
        for i, body in enumerate(self.objects, 1):
            offsets.append(len(out))
            out += f"{i} 0 obj\n".encode("latin-1")
            if isinstance(body, str):
                body = body.encode("latin-1")
            out += body + b"\nendobj\n"
        xref = len(out)
        out += f"xref\n0 {len(self.objects) + 1}\n".encode("latin-1")
        out += b"0000000000 65535 f \n"
        for off in offsets[1:]:
            out += f"{off:010d} 00000 n \n".encode("latin-1")
        out += (
            f"trailer\n<< /Size {len(self.objects) + 1} /Root 1 0 R >>\n"
            f"startxref\n{xref}\n%%EOF\n"
        ).encode("latin-1")
        Path(path).write_bytes(out)


def esc(text):
    return text.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)")


def text_width(text, size):
    # Rough Helvetica widths, good enough for fixture labels.
    return len(text) * size * 0.52


def page_content(lines):
    parts = ["BT"]
    for x, y, text, font, size in lines:
        parts.append(f"/{font} {size} Tf 1 0 0 1 {x:.1f} {y:.1f} Tm ({esc(text)}) Tj")
    parts.append("ET")
    return "\n".join(parts)


def ap_text(w, h, value, font="Helv", size=11.0):
    baseline = max(1.0, h / 2.0 - size * 0.36)
    content = (
        f"/Tx BMC q 1 1 1 rg 0 0 {w:.2f} {h:.2f} re f "
        f"0.55 0.55 0.55 RG 0.6 w 0.3 0.3 {w - 0.6:.2f} {h - 0.6:.2f} re S Q "
        f"BT /{font} {size} Tf 0.12 0.12 0.12 rg 4 {baseline:.2f} Td ({esc(value)}) Tj ET EMC"
    )
    return f"/Type /XObject /Subtype /Form /BBox [0 0 {w:.2f} {h:.2f}] /Resources << /Font << /{font} << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >>", content


def ap_box(w, h, on, kind="check"):
    if kind == "check":
        if on:
            mark = (
                f"q 1 1 1 rg 0 0 {w:.2f} {h:.2f} re f "
                f"0.1 0.1 0.1 RG 1.8 w 3.0 {h * 0.48:.2f} m {w * 0.36:.2f} {h * 0.22:.2f} l {w * 0.86:.2f} {h * 0.78:.2f} l S Q"
            )
        else:
            mark = f"q 1 1 1 rg 0 0 {w:.2f} {h:.2f} re f Q"
        border = f"q 0.45 0.45 0.45 RG 0.7 w 0.35 0.35 {w - 0.7:.2f} {h - 0.7:.2f} re S Q"
    else:
        r = min(w, h) / 2.0 - 1.0
        cx, cy = w / 2.0, h / 2.0
        circle = (
            f"q 1 1 1 rg 0 0 {w:.2f} {h:.2f} re f "
            f"0.45 0.45 0.45 RG 0.7 w "
            f"{cx + r:.2f} {cy:.2f} m "
            f"{cx + r:.2f} {cy + r * 0.5523:.2f} {cx + r * 0.5523:.2f} {cy + r:.2f} {cx:.2f} {cy + r:.2f} c "
            f"{cx - r * 0.5523:.2f} {cy + r:.2f} {cx - r:.2f} {cy + r * 0.5523:.2f} {cx - r:.2f} {cy:.2f} c "
            f"{cx - r:.2f} {cy - r * 0.5523:.2f} {cx - r * 0.5523:.2f} {cy - r:.2f} {cx:.2f} {cy - r:.2f} c "
            f"{cx + r * 0.5523:.2f} {cy - r:.2f} {cx + r:.2f} {cy - r * 0.5523:.2f} {cx + r:.2f} {cy:.2f} c S "
        )
        border = ""
        if on:
            inner = r * 0.48
            circle += (
                f"q 0.35 0.35 0.75 rg "
                f"{cx + inner:.2f} {cy:.2f} m "
                f"{cx + inner:.2f} {cy + inner * 0.5523:.2f} {cx + inner * 0.5523:.2f} {cy + inner:.2f} {cx:.2f} {cy + inner:.2f} c "
                f"{cx - inner * 0.5523:.2f} {cy + inner:.2f} {cx - inner:.2f} {cy + inner * 0.5523:.2f} {cx - inner:.2f} {cy:.2f} c "
                f"{cx - inner:.2f} {cy - inner * 0.5523:.2f} {cx - inner * 0.5523:.2f} {cy - inner:.2f} {cx:.2f} {cy - inner:.2f} c "
                f"{cx + inner * 0.5523:.2f} {cy - inner:.2f} {cx + inner:.2f} {cy - inner * 0.5523:.2f} {cx + inner:.2f} {cy:.2f} c f "
            )
        mark = circle + "Q"
    return f"/Type /XObject /Subtype /Form /BBox [0 0 {w:.2f} {h:.2f}]", mark + " " + border


def build():
    pdf = Pdf()
    catalog = pdf.reserve()
    pages_ref = pdf.reserve()
    font_helv = pdf.reserve()
    font_bold = pdf.reserve()
    page1 = pdf.reserve()
    page2 = pdf.reserve()
    acro = pdf.reserve()

    pdf.set(font_helv, "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>")
    pdf.set(font_bold, "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>")

    fields = []

    def text_field(name, rect, value="", font_size=11.0, tooltip=None):
        x1, y1, x2, y2 = rect
        w, h = x2 - x1, y2 - y1
        ap_entries, ap_data = ap_text(w, h, value, size=font_size)
        ap = pdf.add(pdf.stream(ap_entries, ap_data))
        da = f"/Helv {font_size:g} Tf 0 g"
        tu = f"/TU ({esc(tooltip)}) " if tooltip else ""
        ref = pdf.add(
            f"<< /Type /Annot /Subtype /Widget /FT /Tx /T ({name}) {tu}/V ({esc(value)}) "
            f"/DA ({da}) /Q 0 /Rect [{x1:.1f} {y1:.1f} {x2:.1f} {y2:.1f}] /F 4 /Ff 0 "
            f"/AP << /N {ap} 0 R >> /P {page1} 0 R >>"
        )
        fields.append(ref)
        return ref

    def text_field_p2(name, rect, value="", tooltip=None):
        nonlocal page2
        x1, y1, x2, y2 = rect
        w, h = x2 - x1, y2 - y1
        ap_entries, ap_data = ap_text(w, h, value)
        ap = pdf.add(pdf.stream(ap_entries, ap_data))
        tu = f"/TU ({esc(tooltip)}) " if tooltip else ""
        ref = pdf.add(
            f"<< /Type /Annot /Subtype /Widget /FT /Tx /T ({name}) {tu}/V ({esc(value)}) "
            f"/DA (/Helv 11 Tf 0 g) /Q 0 /Rect [{x1:.1f} {y1:.1f} {x2:.1f} {y2:.1f}] /F 4 /Ff 0 "
            f"/AP << /N {ap} 0 R >> /P {page2} 0 R >>"
        )
        fields.append(ref)
        return ref

    def checkbox(name, rect, on=False):
        x1, y1, x2, y2 = rect
        w, h = x2 - x1, y2 - y1
        ap_on_entries, ap_on_data = ap_box(w, h, True)
        ap_off_entries, ap_off_data = ap_box(w, h, False)
        ap_on = pdf.add(pdf.stream(ap_on_entries, ap_on_data))
        ap_off = pdf.add(pdf.stream(ap_off_entries, ap_off_data))
        ref = pdf.add(
            f"<< /Type /Annot /Subtype /Widget /FT /Btn /T ({name}) /V /{'Yes' if on else 'Off'} "
            f"/AS /{'Yes' if on else 'Off'} /Rect [{x1:.1f} {y1:.1f} {x2:.1f} {y2:.1f}] /F 4 /Ff 0 "
            f"/AP << /N << /Yes {ap_on} 0 R /Off {ap_off} 0 R >> >> /P {page1} 0 R >>"
        )
        fields.append(ref)
        return ref

    def checkbox_p2(name, rect, on=False):
        x1, y1, x2, y2 = rect
        w, h = x2 - x1, y2 - y1
        ap_on_entries, ap_on_data = ap_box(w, h, True)
        ap_off_entries, ap_off_data = ap_box(w, h, False)
        ap_on = pdf.add(pdf.stream(ap_on_entries, ap_on_data))
        ap_off = pdf.add(pdf.stream(ap_off_entries, ap_off_data))
        ref = pdf.add(
            f"<< /Type /Annot /Subtype /Widget /FT /Btn /T ({name}) /V /{'Yes' if on else 'Off'} "
            f"/AS /{'Yes' if on else 'Off'} /Rect [{x1:.1f} {y1:.1f} {x2:.1f} {y2:.1f}] /F 4 /Ff 0 "
            f"/AP << /N << /Yes {ap_on} 0 R /Off {ap_off} 0 R >> >> /P {page2} 0 R >>"
        )
        fields.append(ref)
        return ref

    def dropdown(name, rect, options, value=""):
        x1, y1, x2, y2 = rect
        w, h = x2 - x1, y2 - y1
        ap_entries, ap_data = ap_text(w, h, value, size=11.0)
        ap = pdf.add(pdf.stream(ap_entries, ap_data))
        opts = " ".join(f"({esc(o)})" for o in options)
        ref = pdf.add(
            f"<< /Type /Annot /Subtype /Widget /FT /Ch /T ({name}) /V ({esc(value)}) "
            f"/Opt [{opts}] /DA (/Helv 11 Tf 0 g) /Q 0 "
            f"/Rect [{x1:.1f} {y1:.1f} {x2:.1f} {y2:.1f}] /F 4 /Ff 131072 "
            f"/AP << /N {ap} 0 R >> /P {page1} 0 R >>"
        )
        fields.append(ref)
        return ref

    def radio_group(name, options, rects):
        # One field dictionary with a widget kid per option.
        field_ref = pdf.reserve()
        kids = []
        for option, rect in zip(options, rects):
            x1, y1, x2, y2 = rect
            w, h = x2 - x1, y2 - y1
            on_entries, on_data = ap_box(w, h, True, kind="radio")
            off_entries, off_data = ap_box(w, h, False, kind="radio")
            ap_on = pdf.add(pdf.stream(on_entries, on_data))
            ap_off = pdf.add(pdf.stream(off_entries, off_data))
            kid = pdf.add(
                f"<< /Type /Annot /Subtype /Widget /Parent {field_ref} 0 R /Rect [{x1:.1f} {y1:.1f} {x2:.1f} {y2:.1f}] "
                f"/F 4 /AS /Off /AP << /N << /{option} {ap_on} 0 R /Off {ap_off} 0 R >> >> /P {page1} 0 R >>"
            )
            kids.append(kid)
        pdf.set(
            field_ref,
            f"<< /FT /Btn /Ff 49152 /T ({name}) /V /Off /Kids [{' '.join(f'{k} 0 R' for k in kids)}] >>",
        )
        fields.append(field_ref)
        return field_ref, kids

    full_name = text_field("full_name", (210, 680, 540, 704), tooltip="Contractor full name")
    email = text_field("email", (210, 640, 540, 664), tooltip="Email address")
    ird = text_field("ird_number", (210, 600, 540, 624))
    start = text_field("start_date", (210, 560, 540, 584))
    rate = text_field("hourly_rate", (210, 520, 540, 544))
    role = dropdown("role", (210, 470, 380, 494), ["Contractor", "Employee", "Intern"])
    payment_field, payment_widgets = radio_group(
        "payment_method",
        ["Bank", "Card", "Cheque"],
        [(250, 425, 266, 441), (360, 425, 376, 441), (470, 425, 486, 441)],
    )
    agree = checkbox("agree_terms", (64, 372, 80, 388))
    declaration_name = text_field_p2("declaration_name", (210, 700, 540, 724), tooltip="Printed name")
    declaration_ok = checkbox_p2("declaration_confirmed", (64, 660, 80, 676))

    p1_lines = [
        (64, 792, "FOLIO INTAKE FORM", "HeBo", 20),
        (64, 768, "Section 1 · Contractor details", "HeBo", 11),
        (64, 688, "Full name", "Helv", 11),
        (64, 648, "Email", "Helv", 11),
        (64, 608, "IRD number", "Helv", 11),
        (64, 568, "Start date", "Helv", 11),
        (64, 528, "Hourly rate", "Helv", 11),
        (64, 478, "Role", "Helv", 11),
        (64, 429, "Payment method", "Helv", 11),
        (272, 429, "Bank transfer", "Helv", 10),
        (382, 429, "Credit card", "Helv", 10),
        (492, 429, "Cheque", "Helv", 10),
        (92, 376, "I agree to the terms of engagement", "Helv", 11),
        (64, 320, "Complete all fields, add a signature, then save or export a flattened copy.", "Helv", 10),
    ]
    page1_content = pdf.add(pdf.stream("", page_content(p1_lines)))

    p2_lines = [
        (64, 792, "DECLARATION", "HeBo", 18),
        (64, 760, "Section 2 · Sign-off", "HeBo", 11),
        (64, 708, "Printed name", "Helv", 11),
        (92, 664, "I confirm the information above is correct", "Helv", 11),
        (64, 620, "Sign below using the Sign tool.", "Helv", 10),
    ]
    page2_content = pdf.add(pdf.stream("", page_content(p2_lines)))

    pdf.set(
        page1,
        f"<< /Type /Page /Parent {pages_ref} 0 R /MediaBox [0 0 {W:g} {H:g}] "
        f"/Resources << /Font << /Helv {font_helv} 0 R /HeBo {font_bold} 0 R >> >> "
        f"/Contents {page1_content} 0 R "
        f"/Annots [{' '.join(f'{r} 0 R' for r in [full_name, email, ird, start, rate, role, *payment_widgets, agree])}] >>",
    )
    pdf.set(
        page2,
        f"<< /Type /Page /Parent {pages_ref} 0 R /MediaBox [0 0 {W:g} {H:g}] "
        f"/Resources << /Font << /Helv {font_helv} 0 R /HeBo {font_bold} 0 R >> >> "
        f"/Contents {page2_content} 0 R "
        f"/Annots [{' '.join(f'{r} 0 R' for r in [declaration_name, declaration_ok])}] >>",
    )
    pdf.set(pages_ref, f"<< /Type /Pages /Kids [{page1} 0 R {page2} 0 R] /Count 2 >>")
    pdf.set(
        acro,
        f"<< /Fields [{' '.join(f'{r} 0 R' for r in fields)}] "
        f"/DR << /Font << /Helv {font_helv} 0 R /HeBo {font_bold} 0 R >> >> "
        f"/DA (/Helv 11 Tf 0 g) /NeedAppearances true >>",
    )
    pdf.set(catalog, f"<< /Type /Catalog /Pages {pages_ref} 0 R /AcroForm {acro} 0 R >>")
    return pdf


if __name__ == "__main__":
    root = Path(__file__).resolve().parent.parent
    out = root / "fixtures" / "Folio intake form.pdf"
    build().write(out)
    print(f"wrote {out} ({out.stat().st_size} bytes)")
