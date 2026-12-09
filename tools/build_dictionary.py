#!/usr/bin/env python3
"""Build a plain-language settings dictionary from Bambu Studio's source.

Reads PrintConfig.cpp (definitions), PrintConfig.hpp (which config class owns
each key, which decides object/modifier scope) and Tab.cpp (which UI tab,
page and group shows each key). Writes JSON and CSV.

Usage: build_dictionary.py <BambuStudio src dir> <out dir> [sample project_settings.config]
"""
import csv, json, re, sys
from pathlib import Path

src = Path(sys.argv[1]); out = Path(sys.argv[2]); out.mkdir(parents=True, exist_ok=True)
sample = json.load(open(sys.argv[3])) if len(sys.argv) > 3 else {}

STR = r'"((?:[^"\\]|\\.)*)"'

def unq(expr):
    """Join adjacent C string literals inside an expression, dropping L()/_L() wrappers."""
    parts = re.findall(STR, expr)
    s = ''.join(parts)
    return bytes(s, 'utf-8').decode('unicode_escape').encode('latin-1', 'ignore').decode('utf-8', 'ignore') if parts else None

# ---------- PrintConfig.cpp ----------
cpp = (src / 'libslic3r/PrintConfig.cpp').read_text(errors='ignore')
# statements end with ';' – split into statements but keep order
cpp_nc = re.sub(r'^\s*//.*$', '', cpp, flags=re.M)  # drop whole-line comments
stmts = re.split(r';\s*\n', cpp_nc)
defs, cur = {}, None
add_re = re.compile(r'def\s*=\s*this->add(?:_nullable)?\(\s*"([A-Za-z0-9_]+)"\s*,\s*(co[A-Za-z]+)\s*\)')
for st in stmts:
    m = add_re.search(st)
    if m:
        cur = {'key': m.group(1), 'type': m.group(2), 'nullable': 'add_nullable' in st,
               'enum_values': [], 'enum_labels': []}
        defs[cur['key']] = cur
        continue
    if cur is None:
        continue
    st = st.strip()
    if st.startswith('def = ') or re.match(r'(void|static|}|for|if)\b', st):
        if not st.startswith('def->'):
            cur = None if not st.startswith('def->') and ('def = ' in st or st.startswith('}')) else cur
    if not st.startswith('def->'):
        continue
    for prop in ('label', 'full_label', 'category', 'tooltip', 'sidetext'):
        if re.match(rf'def->{prop}\s*=', st):
            v = unq(st)
            if v is not None: cur[prop] = v
    m = re.match(r'def->(min|max)\s*=\s*(-?[0-9.]+(?:[eE][-+]?[0-9]+)?)\s*$', st)
    if m:
        try: cur[m.group(1)] = float(m.group(2))
        except ValueError: pass
    m = re.match(r'def->mode\s*=\s*(com\w+)', st)
    if m: cur['mode'] = {'comSimple': 'simple', 'comAdvanced': 'advanced', 'comDevelop': 'develop'}.get(m.group(1), m.group(1))
    m = re.match(r'def->enum_values\.(?:push_back|emplace_back)\((.*)\)\s*$', st, re.S)
    if m: cur['enum_values'].append(unq(m.group(1)))
    m = re.match(r'def->enum_labels\.(?:push_back|emplace_back)\((.*)\)\s*$', st, re.S)
    if m: cur['enum_labels'].append(unq(m.group(1)))
    m = re.match(r'def->set_default_value\(\s*new\s+(\w+(?:<[^>]*>)?)\s*[\(\{](.*)[\)\}]\s*\)\s*$', st, re.S)
    if m:
        raw = re.sub(r'\s+', ' ', m.group(2)).strip()
        cur['default_cpp'] = (unq(raw) if raw.startswith('"') or 'L(' in raw else raw)[:200]

# filament overrides of extruder options (generated in a loop from filament_extruder_override_keys)
ov = re.search(r'filament_extruder_override_keys\s*=\s*\{(.*?)\};', cpp, re.S)
for k in re.findall(STR, ov.group(1)) if ov else []:
    raw = k[len('filament_'):]
    if k not in defs and raw in defs:
        d = dict(defs[raw]); d['key'] = k; d['override_of'] = raw; d['nullable'] = True
        defs[k] = d
for k in sample:
    raw = k[len('filament_'):] if k.startswith('filament_') else None
    if k not in defs and raw in defs:
        d = dict(defs[raw]); d['key'] = k; d['override_of'] = raw; d['nullable'] = True
        defs[k] = d
# machine limits (generated per axis)
for kind, lab in (('speed', 'Maximum speed'), ('acceleration', 'Maximum acceleration'), ('jerk', 'Maximum jerk')):
    for ax in 'xyze':
        k = f'machine_max_{kind}_{ax}'
        defs.setdefault(k, {'key': k, 'type': 'coFloats', 'nullable': False, 'enum_values': [], 'enum_labels': [],
                            'label': f'{lab} {ax.upper()}', 'category': 'Machine limits',
                            'tooltip': f'{lab} of the {ax.upper()} axis (machine limit; two values: normal / silent mode)'})

# ---------- PrintConfig.hpp: config class membership ----------
hpp = (src / 'libslic3r/PrintConfig.hpp').read_text(errors='ignore')
owner = {}
hpp = hpp[hpp.rfind('#define PRINT_CONFIG_CLASS_DERIVED_DEFINE('):]
hpp = hpp[hpp.find('\n\n'):]  # skip the macro definitions themselves
for m in re.finditer(r'PRINT_CONFIG_CLASS_(?:DERIVED_)?DEFINE\(\s*(\w+)\s*,(.*?)\n\)', hpp, re.S):
    cls, body = m.group(1), m.group(2)
    for k in re.findall(r'\(\(\s*[\w<>:,\s]+?\s*,\s*(\w+)\s*\)\)', body):
        owner.setdefault(k, cls)
SCOPE = {
    'PrintRegionConfig': 'object+modifier',   # can be set per object, per modifier and per height range
    'PrintObjectConfig': 'object',            # per object (and height range), not per modifier
}

# ---------- Tab.cpp: where each key shows in the UI ----------
tab = (src / 'slic3r/GUI/Tab.cpp').read_text(errors='ignore').splitlines()
ui = {}
tab_name = page = group = None
for line in tab:
    m = re.match(r'void (Tab\w+)::build', line)
    if m: tab_name, page, group = m.group(1), None, None
    if re.match(r'void TabFilament::build_filament_page', line): page = 'Filament'
    m = re.search(r'add_options_page\(\s*L\("([^"]*)"\)', line)
    if m: page, group = m.group(1), None
    elif 'add_options_page(page_name' in line: page, group = 'Extruder', None
    m = re.search(r'new_optgroup\(\s*L\("([^"]*)"\)', line)
    if m: group = m.group(1)
    keys = []
    if 'append' in line or 'get_option' in line:
        keys = re.findall(r'(?:append_single_option_line|get_option|append_\w*option\w*|append_\w*line\w*)\(\s*(?:\w+\s*,\s*)?"([a-z0-9_#]+)"', line)
    for k in keys:
        k = k.split('#')[0]
        loc = {'tab': tab_name, 'page': page, 'group': group}
        ui.setdefault(k, [])
        if loc not in ui[k]: ui[k].append(loc)

TAB_LABEL = {'TabPrint': 'Process', 'TabFilament': 'Filament', 'TabPrinter': 'Printer',
             'TabPrintModel': 'Object (Frequent)', 'TabPrintPlate': 'Plate settings',
             'TabPrintObject': 'Object', 'TabPrintPart': 'Part/modifier', 'TabPrintLayer': 'Height range'}

rows = []
for k, d in defs.items():
    locs = ui.get(k, [])
    main = next((l for l in locs if l['tab'] in ('TabPrint', 'TabFilament', 'TabPrinter')), locs[0] if locs else None)
    enum = None
    if d['enum_values']:
        labels = d['enum_labels'] + [None] * (len(d['enum_values']) - len(d['enum_labels']))
        enum = [{'value': v, 'label': l} for v, l in zip(d['enum_values'], labels)]
    row = {
        'key': k,
        'label': d.get('label') or d.get('full_label'),
        'full_label': d.get('full_label'),
        'tooltip': d.get('tooltip'),
        'type': d['type'],
        'unit': d.get('sidetext'),
        'min': d.get('min'), 'max': d.get('max'),
        'options': enum,
        'default_cpp': d.get('default_cpp'),
        'mode': d.get('mode', 'simple'),
        'category': d.get('category'),
        'preset': {'TabPrint': 'process', 'TabFilament': 'filament', 'TabPrinter': 'printer'}.get(main['tab']) if main else None,
        'ui_page': main['page'] if main else None,
        'ui_group': main['group'] if main else None,
        'ui_locations': [{'where': TAB_LABEL.get(l['tab'], l['tab']), 'page': l['page'], 'group': l['group']} for l in locs],
        'config_class': owner.get(k),
        'per_object_scope': SCOPE.get(owner.get(k), 'global-only'),
        'override_of': d.get('override_of'),
        'ui_visible': bool(locs),
        'in_p2s_project': k in sample,
        'p2s_sample_value': sample.get(k),
    }
    rows.append(row)
rows.sort(key=lambda r: (r['preset'] or 'zz', r['ui_page'] or 'zz', r['ui_group'] or '', r['key']))

(out / 'bambu-settings-dictionary.json').write_text(json.dumps(
    {'source': 'bambulab/BambuStudio PrintConfig.cpp, PrintConfig.hpp, Tab.cpp',
     'note': 'default_cpp is the hard-coded fallback, NOT the P2S preset value; see p2s_sample_value',
     'settings': rows}, indent=1, ensure_ascii=False))
with open(out / 'bambu-settings-dictionary.csv', 'w', newline='') as f:
    w = csv.writer(f)
    cols = ['key', 'label', 'preset', 'ui_page', 'ui_group', 'per_object_scope', 'type', 'unit', 'min', 'max',
            'options', 'p2s_sample_value', 'default_cpp', 'mode', 'tooltip']
    w.writerow(cols)
    for r in rows:
        opts = '; '.join(f"{o['value']}={o['label']}" for o in r['options']) if r['options'] else ''
        w.writerow([r['key'], r['label'], r['preset'], r['ui_page'], r['ui_group'], r['per_object_scope'], r['type'],
                    r['unit'], r['min'], r['max'], opts,
                    json.dumps(r['p2s_sample_value']) if r['p2s_sample_value'] is not None else '',
                    r['default_cpp'], r['mode'], r['tooltip']])

# summary
from collections import Counter
print('definitions:', len(rows))
print('with UI location:', sum(1 for r in rows if r['ui_locations']))
print('in P2S project:', sum(1 for r in rows if r['in_p2s_project']), 'of', len(sample))
print('project keys with no definition:', sorted(set(sample) - set(defs))[:40])
print(Counter(r['per_object_scope'] for r in rows))
print(Counter((r['preset'], r['ui_page']) for r in rows if r['preset']).most_common(30))
