#!/usr/bin/env python3
"""Trich layout (toa do, nhan, kieu control) tu exe goc ra JSON cho winkit.

  python3 -I tools/extract_layout.py dfm hercules.exe crates/hercules/layout
  python3 -I tools/extract_layout.py rc  "STM32 ST-LINK Utility.exe" crates/stlink-utility/layout

Can goi pefile (apt install python3-pefile). Chi trich so lieu bo cuc va nhan chu,
khong trich ma may hay hinh anh.
"""
import json, os, re, struct, sys
import pefile

U16 = lambda b, o: struct.unpack_from('<H', b, o)[0]
I16 = lambda b, o: struct.unpack_from('<h', b, o)[0]
U32 = lambda b, o: struct.unpack_from('<I', b, o)[0]


def resources(path):
    pe = pefile.PE(path)
    for t in pe.DIRECTORY_ENTRY_RESOURCE.entries:
        for n in t.directory.entries:
            for l in n.directory.entries:
                s = l.data.struct
                yield t.id, n.id if n.name is None else str(n.name), pe.get_data(s.OffsetToData, s.Size)


# ---------------------------------------------------------------- Delphi DFM
class Dfm:
    def __init__(self, b):
        self.b, self.o = b, 4

    def s(self):
        n = self.b[self.o]; self.o += 1
        r = self.b[self.o:self.o + n]; self.o += n
        return r.decode('latin1')

    def val(self):
        b = self.b; t = b[self.o]; self.o += 1
        def take(n):
            r = b[self.o:self.o + n]; self.o += n; return r
        if t in (0, 13): return None
        if t == 1:
            r = []
            while b[self.o]: r.append(self.val())
            self.o += 1; return r
        if t == 2: return struct.unpack('b', take(1))[0]
        if t == 3: return struct.unpack('<h', take(2))[0]
        if t == 4: return struct.unpack('<i', take(4))[0]
        if t == 5: take(10); return 0
        if t in (6, 7): return self.s()
        if t == 8: return False
        if t == 9: return True
        if t == 10: n = U32(take(4), 0); take(n); return n
        if t == 11:
            r = []
            while True:
                x = self.s()
                if not x: return r
                r.append(x)
        if t == 12: n = U32(take(4), 0); return take(n).decode('cp1250')
        if t == 14:
            r = []
            while b[self.o]:
                if b[self.o] in (2, 3, 4): self.val()
                self.o += 1; p = {}
                while b[self.o]:
                    k = self.s(); p[k] = self.val()
                self.o += 1; r.append(p)
            self.o += 1; return r
        if t == 18: n = U32(take(4), 0); return take(2 * n).decode('utf-16le')
        raise ValueError('dfm type %d @%d' % (t, self.o))

    def obj(self):
        b = self.b
        if b[self.o] & 0xF0 == 0xF0:
            f = b[self.o]; self.o += 1
            if f & 2: self.val()
        c, n = self.s(), self.s(); p = {}
        while b[self.o]:
            k = self.s(); p[k] = self.val()
        self.o += 1; kids = []
        while b[self.o]: kids.append(self.obj())
        self.o += 1
        return c, n, p, kids


KIND = {'TLabel': 'label', 'TEdit': 'edit', 'TLabeledEdit': 'edit', 'TButton': 'button', 'TBitBtn': 'button',
        'TSpeedButton': 'button', 'TCheckBox': 'check', 'TNewCheckBox': 'check', 'TRadioButton': 'radio',
        'TGroupBox': 'group', 'TComboBox': 'combo', 'TRichEdit': 'memo', 'TMemo': 'memo', 'TListBox': 'list',
        'TPanel': 'panel', 'TImage': 'image', 'TProgressBar': 'progress', 'TPageControl': 'pages', 'TTabSheet': 'page',
        'TBevel': 'bevel', 'TForm1': 'form', 'TPropertiesForm': 'form', 'TLicenseForm': 'form', 'TConfirmForm': 'form',
        'TCSpinEdit': 'edit', 'TColorBox': 'combo'}


def conv(o):
    c, n, p, kids = o
    if c not in KIND:
        return []
    d = {'id': n, 'kind': KIND[c], 'x': p.get('Left', 0), 'y': p.get('Top', 0), 'w': p.get('Width', 0), 'h': p.get('Height', 0)}
    if c in ('TPropertiesForm', 'TLicenseForm'): d.update(w=p['ClientWidth'], h=p['ClientHeight'])
    text = str(p['Value']) if 'Value' in p else p.get('Text') if d['kind'] in ('edit', 'combo') else p.get('Caption')
    if text: d['text'] = text
    if d['kind'] == 'edit' and c == 'TEdit' and not p.get('Text'): d.pop('text', None)
    if p.get('Hint'): d['hint'] = p['Hint']
    if p.get('Enabled') is False: d['enabled'] = False
    if p.get('Visible') is False: d['visible'] = False
    if p.get('Checked'): d['checked'] = True
    if p.get('ReadOnly'): d['readonly'] = True
    if p.get('MaxLength'): d['maxlen'] = p['MaxLength']
    if 'Items.Strings' in p: d['items'] = p['Items.Strings']
    if 'ItemIndex' in p: d['sel'] = p['ItemIndex']
    if 'Glyph.Data' in p or 'Picture.Data' in p: d['glyph'] = n
    a = p.get('Anchors')
    if a: d['anchors'] = [x[2:].lower() for x in a]
    if p.get('Align') == 'alClient': d['anchors'] = ['left', 'top', 'right', 'bottom']
    if p.get('Align') == 'alTop': d['anchors'] = ['left', 'top', 'right']
    if p.get('BevelInner') == 'bvLowered': d['sunken'] = True
    if p.get('BevelOuter') == 'bvNone': d['flat'] = True
    if p.get('Alignment') == 'taCenter': d['align'] = 'center'
    if c == 'TTabSheet':
        d.update(x=4, y=24, w=613, h=486)
    out = [d]
    if c == 'TLabeledEdit' and p.get('EditLabel.Caption'):
        lw, lh, sp = p.get('EditLabel.Width', 40), p.get('EditLabel.Height', 13), p.get('LabelSpacing', 3)
        left = p.get('LabelPosition') == 'lpLeft'
        out.insert(0, {'id': n + 'Label', 'kind': 'label', 'text': p['EditLabel.Caption'], 'w': lw, 'h': lh,
                       'x': d['x'] - lw - sp if left else d['x'],
                       'y': d['y'] + (d['h'] - lh) // 2 if left else d['y'] - lh - sp})
        if a: out[0]['anchors'] = d['anchors']
    # Phim Tab di theo TabOrder, khong theo thu tu trong file: xep lai cac control co TabOrder vao dung cho cua chung
    slots = [i for i, k in enumerate(kids) if 'TabOrder' in k[2]]
    kids = list(kids)
    for i, k in zip(slots, sorted((kids[i] for i in slots), key=lambda k: k[2]['TabOrder'])): kids[i] = k
    ch = [y for k in kids for y in conv(k)]
    full = [k[2] for k in kids if k[2].get('Align') == 'alClient']
    if d['kind'] == 'form' and 'ClientWidth' not in p and full: d.update(w=full[0]['Width'], h=full[0]['Height'])
    if ch: d['children'] = ch
    return out


# ---------------------------------------------------------------- Win32 DIALOGEX
def sz(b, o):
    if U16(b, o) == 0xFFFF: return U16(b, o + 2), o + 4
    e = o
    while U16(b, e): e += 2
    return b[o:e].decode('utf-16le'), e + 2


CLS = {0x80: 'button', 0x81: 'edit', 0x82: 'label', 0x85: 'combo', 'SysListView32': 'list', 'MFCGridCtrl': 'grid',
       'SysTabControl32': 'tabs', 'RichEdit20A': 'memo', 'msctls_progress32': 'progress', 'SysLink': 'link'}
PX = lambda v: v * 6 // 4 if v % 2 == 0 else (v * 6 + 2) // 4
PY = lambda v: (v * 13 + 4) // 8


def dialog(b, name):
    ex = U16(b, 0) == 1 and U16(b, 2) == 0xFFFF
    style, n, g, o = (U32(b, 12), U16(b, 16), 18, 26) if ex else (U32(b, 0), U16(b, 8), 10, 18)
    w, h = I16(b, g + 4), I16(b, g + 6)
    _, o = sz(b, o); _, o = sz(b, o); title, o = sz(b, o)
    if style & 0x40:
        o += 6 if ex else 2
        _, o = sz(b, o)
    kids, seen = [], {}
    for _ in range(n):
        o = (o + 3) & ~3
        if ex: st, r, i, o = U32(b, o + 8), o + 12, U32(b, o + 20), o + 24
        else: st, r, i, o = U32(b, o), o + 8, U16(b, o + 16), o + 18
        x, y, cw, ch = [I16(b, r + 2 * k) for k in range(4)]
        c, o = sz(b, o); t, o = sz(b, o); o += 2 + U16(b, o)
        kind = CLS.get(c, 'custom'); i &= 0xFFFF
        key = 's%d' % len(kids) if i == 0xFFFF else str(i)
        d = {'id': key, 'kind': kind, 'x': PX(x), 'y': PY(y), 'w': PX(cw), 'h': PY(ch)}
        if isinstance(t, str) and t: d['text'] = t
        if kind == 'button':
            k = st & 0xF
            d['kind'] = {7: 'group', 2: 'check', 3: 'check', 5: 'check', 6: 'check', 4: 'radio', 9: 'radio'}.get(k, 'button')
            if k == 1: d['default'] = True
        if kind == 'combo': d['h'] = 21
        if kind == 'label' and st & 0x1F == 0xE: d['kind'], d['glyph'] = 'image', key
        if kind == 'label' and st & 3 in (1, 2) and st & 0x1F != 0xE: d['align'] = ['', 'center', 'right'][st & 3]
        if kind == 'edit':
            if st & 0x800: d['readonly'] = True
            if st & 1: d['align'] = 'center'
        if not st & 0x10000000: d['visible'] = False
        if st & 0x08000000: d['enabled'] = False
        if st & 0x20000: d['group'] = True
        kids.append(d)
    return {'id': name, 'kind': 'form', 'text': title if isinstance(title, str) else '', 'x': 0, 'y': 0, 'w': PX(w), 'h': PY(h), 'children': kids}


def dump(path, d):
    with open(path, 'w') as f: json.dump(d, f, indent=1, ensure_ascii=False); f.write('\n')
    print(path)


def main():
    mode, exe, out = sys.argv[1:4]
    os.makedirs(out, exist_ok=True)
    if mode == 'dfm':
        for t, n, b in resources(exe):
            if t == 10 and b[:4] == b'TPF0' and n in ('TFORM1', 'TPROPERTIESFORM', 'TLICENSEFORM'):
                name = {'TFORM1': 'main', 'TPROPERTIESFORM': 'properties', 'TLICENSEFORM': 'license'}[n]
                dump(os.path.join(out, name + '.json'), conv(Dfm(b).obj())[0])
    else:
        want = {100: 'about', 102: 'main', 138: 'download', 139: 'option_bytes', 141: 'mapping', 143: 'core', 145: 'address',
                147: 'settings', 153: 'automatic', 194: 'find', 195: 'fill', 198: 'ext_loader', 199: 'swv', 200: 'ext_range'}
        for t, n, b in resources(exe):
            if t == 5 and n in want: dump(os.path.join(out, want[n] + '.json'), dialog(b, want[n]))


main()
