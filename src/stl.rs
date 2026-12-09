//! Read the meshes the app sends: binary STL (or ASCII STL, for hand-made test files).

use crate::threemf::Mesh;

/// Triangles of an STL file, vertices welded where they coincide exactly.
pub fn read(data: &[u8]) -> Result<Mesh, String> {
    let tris = if is_binary(data) { binary(data)? } else { ascii(data)? };
    let mut mesh = Mesh::default();
    let mut index = std::collections::HashMap::new();
    for t in tris {
        let mut ids = [0u32; 3];
        for (i, v) in t.iter().enumerate() {
            let key = v.map(f32::to_bits);
            ids[i] = *index.entry(key).or_insert_with(|| {
                mesh.vertices.push(v.map(f64::from));
                (mesh.vertices.len() - 1) as u32
            });
        }
        if ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2] {
            mesh.triangles.push(ids);
        }
    }
    if mesh.triangles.is_empty() {
        return Err("the mesh has no triangles".into());
    }
    Ok(mesh)
}

fn is_binary(data: &[u8]) -> bool {
    data.len() >= 84 && {
        let n = u32::from_le_bytes([data[80], data[81], data[82], data[83]]) as usize;
        84 + n * 50 == data.len()
    }
}

fn binary(data: &[u8]) -> Result<Vec<[[f32; 3]; 3]>, String> {
    let n = u32::from_le_bytes([data[80], data[81], data[82], data[83]]) as usize;
    let f = |o: usize| f32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
    Ok((0..n)
        .map(|i| {
            let b = 84 + i * 50 + 12;
            [0, 1, 2].map(|v| [0, 1, 2].map(|c| f(b + v * 12 + c * 4)))
        })
        .collect())
}

fn ascii(data: &[u8]) -> Result<Vec<[[f32; 3]; 3]>, String> {
    let text = std::str::from_utf8(data).map_err(|_| "not an STL file".to_string())?;
    let mut verts = vec![];
    for line in text.lines() {
        let mut w = line.split_whitespace();
        if w.next() == Some("vertex") {
            let c: Vec<f32> = w.filter_map(|x| x.parse().ok()).collect();
            if c.len() != 3 {
                return Err(format!("bad vertex line: {line}"));
            }
            verts.push([c[0], c[1], c[2]]);
        }
    }
    if verts.is_empty() || verts.len() % 3 != 0 {
        return Err("not an STL file".into());
    }
    Ok(verts.chunks(3).map(|c| [c[0], c[1], c[2]]).collect())
}
