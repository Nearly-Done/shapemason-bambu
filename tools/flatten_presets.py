#!/usr/bin/env python3
"""Flatten Bambu Studio system presets for one printer.

Bambu's presets inherit from each other ("inherits") and pull in shared templates
("include"). This walks each chain, applies the includes, and
writes the fully resolved settings, so you can see the real starting values your
3MF changes sit on top of.

Usage: flatten_presets.py <BambuStudio>/resources/profiles/BBL <out dir> "Bambu Lab P2S 0.4 nozzle" "@BBL P2S"
"""
import csv, json, sys
from pathlib import Path

root, out, printer, tag = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3], sys.argv[4]
META = {'name', 'type', 'from', 'instantiation', 'inherits', 'include', 'setting_id', 'description'}
by_name = {}
for kind in ('machine', 'process', 'filament'):
    for p in (root / kind).glob('*.json'):
        try:
            d = json.loads(p.read_text())
        except Exception:
            continue
        if 'name' in d:
            by_name[(kind, d['name'])] = d

def resolve(kind, name, seen=()):
    d = by_name.get((kind, name))
    if d is None:
        return {}, [name + ' (missing)']
    chain = [name]
    base = {}
    if d.get('inherits'):
        base, parent_chain = resolve(kind, d['inherits'], seen + (name,))
        chain += parent_chain
    merged = dict(base)
    # Bambu applies a preset as: parent, then its "include" templates, then its own keys
    # (PresetBundle.cpp, load_vendor_configs_from_json).
    inc = d.get('include') or []
    for name_inc in ([inc] if isinstance(inc, str) else inc):
        t = by_name.get((kind, name_inc))
        if t is None:
            chain.append(name_inc + ' (missing include)')
            continue
        merged.update({k: v for k, v in t.items() if k not in META})
        chain.append('include: ' + name_inc)
    merged.update({k: v for k, v in d.items() if k not in ('inherits', 'include')})
    return merged, chain

def wanted(kind, d):
    if d.get('instantiation') != 'true':
        return False
    if kind == 'machine':
        return d['name'] == printer
    compat = d.get('compatible_printers', [])
    if compat:
        return printer in compat
    return d['name'].endswith(tag)

index = []
for kind in ('machine', 'process', 'filament'):
    (out / kind).mkdir(parents=True, exist_ok=True)
    for (k, name), d in sorted(by_name.items()):
        if k != kind or not wanted(kind, d):
            continue
        flat, chain = resolve(kind, name)
        flat['_inherits_chain'] = chain
        safe = name.replace('/', '-').replace('@', 'at ').replace('  ', ' ')
        (out / kind / f'{safe}.json').write_text(json.dumps(flat, indent=1, ensure_ascii=False))
        index.append((kind, name, ' > '.join(chain), len(flat)))

with open(out / 'index.csv', 'w', newline='') as f:
    w = csv.writer(f); w.writerow(['type', 'preset', 'inherits chain', 'keys']); w.writerows(index)

# side-by-side of the process (quality) presets on the settings people care about
KEYS = ['layer_height', 'initial_layer_print_height', 'wall_loops', 'top_shell_layers', 'bottom_shell_layers',
        'sparse_infill_density', 'sparse_infill_pattern', 'outer_wall_speed', 'inner_wall_speed',
        'sparse_infill_speed', 'top_surface_speed', 'default_acceleration', 'outer_wall_acceleration',
        'seam_position', 'support_type', 'ironing_type', 'brim_type']
procs = [(n, resolve('process', n)[0]) for k, n, _, _ in index if k == 'process']
first = lambda v: v[0] if isinstance(v, list) and v else v
with open(out / 'process-presets-compared.csv', 'w', newline='') as f:
    w = csv.writer(f); w.writerow(['setting'] + [n for n, _ in procs])
    for key in KEYS:
        w.writerow([key] + [first(c.get(key, '')) for _, c in procs])
print(len(index), 'presets;', sum(1 for i in index if i[0] == 'process'), 'process,',
      sum(1 for i in index if i[0] == 'filament'), 'filament')
