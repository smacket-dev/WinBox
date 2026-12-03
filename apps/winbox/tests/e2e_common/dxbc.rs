/// Builds a valid DXBC container from `(fourcc, payload)` parts.
pub fn build_dxbc(parts: &[([u8; 4], &[u8])]) -> Vec<u8> {
    let header_size = 0x20;
    let table = header_size + 4 * parts.len();
    let total = table + parts.iter().map(|(_, d)| 8 + d.len()).sum::<usize>();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"DXBC");
    out.extend_from_slice(&[0u8; 16]);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(parts.len() as u32).to_le_bytes());
    let mut offset = table;
    for (_, d) in parts {
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += 8 + d.len();
    }
    for (fourcc, d) in parts {
        out.extend_from_slice(fourcc);
        out.extend_from_slice(&(d.len() as u32).to_le_bytes());
        out.extend_from_slice(d);
    }
    out
}

/// Builds a DXIL program part payload with optional `prefix` (`XDAT...`) and `trailer` (`xbop...`).
pub fn build_dxil_part(kind: u16, sm: (u8, u8), prefix: &[u8], trailer: &[u8]) -> Vec<u8> {
    let bitcode: [u8; 16] = [
        0x42, 0x43, 0xC0, 0xDE, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B,
        0x0C,
    ];
    let body_len = prefix.len() + bitcode.len() + trailer.len();
    let padded_body = body_len.next_multiple_of(4);
    let size_dwords = (24 + padded_body) / 4;
    let version = (u32::from(kind) << 16) | (u32::from(sm.0) << 4) | u32::from(sm.1);
    let bitcode_offset = 16u32 + prefix.len() as u32;

    let mut out = Vec::with_capacity(24 + padded_body);
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(&(size_dwords as u32).to_le_bytes());
    out.extend_from_slice(b"DXIL");
    out.extend_from_slice(&0x106u32.to_le_bytes());
    out.extend_from_slice(&bitcode_offset.to_le_bytes());
    out.extend_from_slice(&(bitcode.len() as u32).to_le_bytes());
    out.extend_from_slice(prefix);
    out.extend_from_slice(&bitcode);
    out.extend_from_slice(trailer);
    out.resize(24 + padded_body, 0);
    out
}
