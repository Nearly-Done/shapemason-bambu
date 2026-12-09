#!/usr/bin/env python3
"""Write a Bambu Studio project 3MF from scratch: no template, no existing 3MF.

Settings are built the way Bambu Studio builds a project: the printer, process and
filament presets (flattened by flatten_presets.py) are combined, filament settings are
laid out slot after slot, the user's changes go on top and are listed in
different_settings_to_system. Simple shapes (box, cylinder) stand in for the user's models.

Purge volumes between filaments are worked out from the filament colours with purge_volumes.py,
a port of Bambu Studio's own calculation, when the Bambu flush data folder is given.

Usage: make_scratch_3mf.py <flattened presets dir> <settings dictionary .json> <recipe .json> <out .3mf> [<flush data dir>]
       make_scratch_3mf.py <flattened presets dir> <settings dictionary .json> --merge-only <recipe .json>
"""
import json, math, sys, uuid, zipfile, datetime
from pathlib import Path
from xml.sax.saxutils import escape
sys.path.insert(0, str(Path(__file__).resolve().parent))
import purge_volumes

BAMBU_VERSION = '02.09.02.62'
SKIP = {'_inherits_chain', 'name', 'type', 'from', 'instantiation', 'inherits', 'include', 'setting_id',
        'description', 'filament_id', 'compatible_printers', 'compatible_printers_condition',
        'compatible_prints', 'compatible_prints_condition', 'renamed_from'}

def load_presets(root):
    out = {}
    for kind in ('machine', 'process', 'filament'):
        for p in (root / kind).glob('*.json'):
            d = json.loads(p.read_text())
            out[(kind, d['_inherits_chain'][0])] = d
    return out

def cpp_default(row):
    """A setting's built-in default (PrintConfig.cpp), written the way Bambu writes it."""
    v = (row or {}).get('default_cpp')
    if v is None:
        return ''
    v = {'true': '1', 'false': '0'}.get(v, v)
    try:
        f = float(v)
        return str(int(f)) if f == int(f) else repr(f)
    except ValueError:
        return v.strip('"')

def build_settings(presets, known, r, flush_dir=None):
    """Combine presets into project_settings.config the way Bambu Studio does."""
    mach = presets[('machine', r['printer'])]
    proc = presets[('process', r['process'])]
    fils = [presets[('filament', f['preset'])] for f in r['filaments']]
    keep = lambda d: {k: v for k, v in d.items() if k not in SKIP and k in known}
    s = {}
    s.update(keep(mach))
    s.update(keep(proc))
    # filament settings: each slot's list, one slot after another
    fil_keys = set().union(*(keep(f).keys() for f in fils))
    for k in fil_keys:
        vals = []
        for f in fils:
            # a filament preset without this key gets Bambu's built-in default, as Bambu does
            v = f[k] if k in f else [cpp_default(known.get(k))]
            vals += v if isinstance(v, list) else [v]
        s[k] = vals
    n = len(fils)
    variants = [len(f['filament_extruder_variant']) for f in fils]
    s['filament_self_index'] = [str(i + 1) for i, v in enumerate(variants) for _ in range(v)]
    # identity
    s.update({
        'name': 'project_settings', 'from': 'project', 'version': BAMBU_VERSION,
        'print_settings_id': r['process'], 'printer_settings_id': r['printer'],
        'filament_settings_id': [f['preset'] for f in r['filaments']],
        'filament_ids': [f.get('filament_id', '') for f in fils],
        'filament_colour': [f['colour'] for f in r['filaments']],
        'curr_bed_type': r.get('bed', 'Textured PEI Plate'),
        'print_compatible_printers': [r['printer']],
    })
    # project-level values that no preset holds
    s.update({
        'filament_map': ['1'] * n, 'filament_map_mode': 'Auto For Flush',
        'filament_nozzle_map': ['0'] * n, 'filament_volume_map': ['0'] * n,
        'flush_volumes_matrix': purge_matrix(mach, fils, r, flush_dir) if flush_dir else
                                [('0' if i == j else '280') for i in range(n) for j in range(n)],
        'flush_volumes_vector': ['140', '140'] * n,
        'wipe_tower_x': ['165'], 'wipe_tower_y': ['220'],
        'nozzle_volume_type': ['Standard'],
    })
    # the user's changes, listed so Bambu keeps them
    diff = [set() for _ in range(n + 2)]
    for k, v in r.get('process_changes', {}).items():
        s[k] = v; diff[0].add(k)
    for slot, ch in r.get('filament_changes', {}).items():
        i = int(slot) - 1
        for k, v in ch.items():
            per = len(s[k]) // n
            s[k] = s[k][:i * per] + [v] * per + s[k][(i + 1) * per:]
            diff[i + 1].add(k)
    for k, v in r.get('printer_changes', {}).items():
        s[k] = v; diff[n + 1].add(k)
    s['different_settings_to_system'] = [';'.join(sorted(d)) for d in diff]
    return s

def purge_matrix(mach, fils, r, flush_dir):
    """Bambu's automatic purge volumes for this printer, these filaments and these colours."""
    first = lambda v, d=None: (v[0] if isinstance(v, list) and v else v) if v is not None else d
    dataset = int(first(mach.get('nozzle_flush_dataset'), 0))
    nozzle_volume = float(first(mach.get('nozzle_volume'), 0))
    level = int(mach.get('enable_long_retraction_when_cut', 0) or 0)
    machine_on = first(mach.get('long_retractions_when_cut'), '0') == '1'
    printer_len = float(first(mach.get('retraction_distances_when_cut'), 18))
    mins = []
    for f in fils:   # get_min_flush_volumes (Plater.cpp), for the first nozzle variant
        retract = printer_len if level and machine_on else 0
        f_on = first(f.get('filament_long_retractions_when_cut'), 'nil')
        f_len = first(f.get('filament_retraction_distances_when_cut'), 'nil')
        if f_on == '0':
            retract = 0
        elif f_on == '1' and level == 2:
            retract = float(f_len) if f_len not in (None, 'nil') else printer_len
        mins.append(purge_volumes.min_flush_volume(nozzle_volume, float(first(f.get('filament_diameter'), 1.75)), retract))
    tables, pairs = purge_volumes.load_data(flush_dir)
    colours = [x['colour'] for x in r['filaments']]
    ids = [f.get('filament_id', '') for f in fils]
    support = [first(f.get('filament_is_support'), '0') == '1' for f in fils]
    mat = purge_volumes.flush_matrix(colours, ids, mins, dataset, tables, pairs, support)
    return [str(int(v)) for v in mat]

def mesh(shape):
    """Vertices and triangles of a simple shape, centred on the origin (mm)."""
    if shape['shape'] == 'box':
        x, y, z = (v / 2 for v in shape['size'])
        V = [(-x, -y, -z), (x, -y, -z), (x, y, -z), (-x, y, -z), (-x, -y, z), (x, -y, z), (x, y, z), (-x, y, z)]
        T = [(0, 2, 1), (0, 3, 2), (4, 5, 6), (4, 6, 7), (0, 1, 5), (0, 5, 4), (1, 2, 6), (1, 6, 5),
             (2, 3, 7), (2, 7, 6), (3, 0, 4), (3, 4, 7)]
        return V, T, shape['size'][2]
    if shape['shape'] == 'cylinder':
        r, h, seg = shape['d'] / 2, shape['h'], shape.get('segments', 64)
        V = [(0, 0, -h / 2), (0, 0, h / 2)]
        for i in range(seg):
            a = 2 * math.pi * i / seg
            V += [(r * math.cos(a), r * math.sin(a), -h / 2), (r * math.cos(a), r * math.sin(a), h / 2)]
        T = []
        for i in range(seg):
            b0, t0 = 2 + 2 * i, 3 + 2 * i
            b1, t1 = 2 + 2 * ((i + 1) % seg), 3 + 2 * ((i + 1) % seg)
            T += [(0, b1, b0), (1, t0, t1), (b0, b1, t1), (b0, t1, t0)]
        return V, T, h
    raise ValueError(shape['shape'])

def model_xml(objects, bed_center):
    res, build, meta_objs, inst = [], [], [], []
    next_id, x = 1, bed_center[0] - (sum(o.get('size', [o.get('d', 0)])[0] for o in objects) + 10 * max(len(objects) - 1, 0)) / 2
    for o in objects:
        V, T, h = mesh(o)
        mid, wid = next_id, next_id + 1
        next_id += 2
        res.append(f'  <object id="{mid}" type="model">\n   <mesh>\n    <vertices>\n' +
                   ''.join(f'     <vertex x="{a:.6g}" y="{b:.6g}" z="{c:.6g}"/>\n' for a, b, c in V) +
                   '    </vertices>\n    <triangles>\n' +
                   ''.join(f'     <triangle v1="{a}" v2="{b}" v3="{c}"/>\n' for a, b, c in T) +
                   '    </triangles>\n   </mesh>\n  </object>\n')
        res.append(f'  <object id="{wid}" type="model">\n   <components>\n    <component objectid="{mid}" transform="1 0 0 0 1 0 0 0 1 0 0 0"/>\n   </components>\n  </object>\n')
        w = o.get('size', [o.get('d', 0)])[0]
        cx = x + w / 2; x += w + 10
        build.append(f'  <item objectid="{wid}" transform="1 0 0 0 1 0 0 0 1 {cx:.6g} {bed_center[1]:.6g} {h / 2:.6g}" printable="1"/>\n')
        overrides = ''.join(f'    <metadata key="{escape(k)}" value="{escape(v)}"/>\n' for k, v in o.get('overrides', {}).items())
        meta_objs.append(f'  <object id="{wid}">\n    <metadata key="name" value="{escape(o["name"])}"/>\n'
                         f'    <metadata key="extruder" value="{o.get("filament", 1)}"/>\n{overrides}'
                         f'    <metadata face_count="{len(T)}"/>\n'
                         f'    <part id="{mid}" subtype="normal_part" uuid="{uuid.uuid4()}">\n'
                         f'      <metadata key="name" value="{escape(o["name"])}"/>\n'
                         f'      <metadata key="matrix" value="1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1"/>\n'
                         f'      <mesh_stat face_count="{len(T)}" edges_fixed="0" degenerate_facets="0" facets_removed="0" facets_reversed="0" backwards_edges="0"/>\n'
                         f'    </part>\n  </object>\n')
        inst.append(f'    <model_instance>\n      <metadata key="object_id" value="{wid}"/>\n      <metadata key="instance_id" value="0"/>\n    </model_instance>\n')
    return res, build, meta_objs, inst

def write(presets_dir, dict_path, recipe_path, out_path, flush_dir=None):
    presets = load_presets(Path(presets_dir))
    known = {d['key']: d for d in json.load(open(dict_path))['settings']}
    r = json.load(open(recipe_path))
    s = build_settings(presets, known, r, flush_dir)
    mach = presets[('machine', r['printer'])]
    xs = [float(p.split('x')[0]) for p in mach['printable_area']]; ys = [float(p.split('x')[1]) for p in mach['printable_area']]
    res, build, meta_objs, inst = model_xml(r.get('objects', []), ((min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2))
    today = datetime.date.today().isoformat()
    model = ('<?xml version="1.0" encoding="UTF-8"?>\n'
             '<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:BambuStudio="http://schemas.bambulab.com/package/2021">\n'
             f' <metadata name="Application">BambuStudio-{BAMBU_VERSION}</metadata>\n'
             ' <metadata name="BambuStudio:3mfVersion">1</metadata>\n'
             f' <metadata name="CreationDate">{today}</metadata>\n <metadata name="ModificationDate">{today}</metadata>\n'
             f' <metadata name="Title">{escape(r.get("title", ""))}</metadata>\n'
             ' <resources>\n' + ''.join(res) + ' </resources>\n <build>\n' + ''.join(build) + ' </build>\n</model>\n')
    plate = ('  <plate>\n    <metadata key="plater_id" value="1"/>\n'
             f'    <metadata key="plater_name" value="{escape(r.get("plate_name", ""))}"/>\n'
             '    <metadata key="locked" value="false"/>\n    <metadata key="filament_map_mode" value="Auto For Flush"/>\n'
             + ''.join(inst) + '  </plate>\n')
    model_settings = '<?xml version="1.0" encoding="UTF-8"?>\n<config>\n' + ''.join(meta_objs) + plate + '</config>\n'
    files = {
        '[Content_Types].xml': '<?xml version="1.0" encoding="UTF-8"?>\n<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">\n <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>\n <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>\n <Default Extension="png" ContentType="image/png"/>\n <Default Extension="gcode" ContentType="text/x.gcode"/>\n</Types>\n',
        '_rels/.rels': '<?xml version="1.0" encoding="UTF-8"?>\n<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">\n <Relationship Target="/3D/3dmodel.model" Id="rel-1" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>\n</Relationships>\n',
        '3D/3dmodel.model': model,
        'Metadata/project_settings.config': json.dumps(s, indent=4, ensure_ascii=False),
        'Metadata/model_settings.config': model_settings,
        'Metadata/slice_info.config': f'<?xml version="1.0" encoding="UTF-8"?>\n<config>\n  <header>\n    <header_item key="X-BBL-Client-Type" value="slicer"/>\n    <header_item key="X-BBL-Client-Version" value="{BAMBU_VERSION}"/>\n  </header>\n</config>\n',
    }
    with zipfile.ZipFile(out_path, 'w', zipfile.ZIP_DEFLATED) as z:
        for n in files:
            z.writestr(n, files[n])
    print(f'{out_path}: {len(s)} settings, {len(r.get("objects", []))} objects, purge {s["flush_volumes_matrix"]}, changes {s["different_settings_to_system"]}')

if __name__ == '__main__':
    if sys.argv[3] == '--merge-only':
        presets = load_presets(Path(sys.argv[1])); known = {d['key']: d for d in json.load(open(sys.argv[2]))['settings']}
        print(json.dumps(build_settings(presets, known, json.load(open(sys.argv[4]))), indent=1))
    else:
        write(*sys.argv[1:6])
