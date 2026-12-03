use winbox_pe::MACHINE_AMD64;

fn put_u16(buf: &mut [u8], at: usize, v: u16) {
    buf[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn put_u32(buf: &mut [u8], at: usize, v: u32) {
    buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn put_u64(buf: &mut [u8], at: usize, v: u64) {
    buf[at..at + 8].copy_from_slice(&v.to_le_bytes());
}

/// Minimal valid PE32+ (AMD64) image with a single `.text` section.
pub fn minimal_pe64(is_dll: bool) -> Vec<u8> {
    let mut d = vec![0u8; 0x400];
    d[0..2].copy_from_slice(b"MZ");
    put_u32(&mut d, 0x3C, 0x40);
    d[0x40..0x44].copy_from_slice(b"PE\0\0");
    put_u16(&mut d, 0x44, MACHINE_AMD64);
    put_u16(&mut d, 0x46, 1); // NumberOfSections
    put_u16(&mut d, 0x54, 240); // SizeOfOptionalHeader
    let chars: u16 = if is_dll { 0x2022 } else { 0x0022 };
    put_u16(&mut d, 0x56, chars);

    let opt = 0x58;
    put_u16(&mut d, opt, 0x20B); // PE32+
    put_u32(&mut d, opt + 16, 0x1000); // AddressOfEntryPoint
    put_u64(&mut d, opt + 24, 0x1_4000_0000); // ImageBase
    put_u32(&mut d, opt + 32, 0x1000); // SectionAlignment
    put_u32(&mut d, opt + 36, 0x200); // FileAlignment
    put_u32(&mut d, opt + 56, 0x2000); // SizeOfImage
    put_u32(&mut d, opt + 60, 0x200); // SizeOfHeaders
    put_u16(&mut d, opt + 68, 3); // Console subsystem
    put_u64(&mut d, opt + 72, 0x10_0000); // SizeOfStackReserve
    put_u64(&mut d, opt + 80, 0x1000); // SizeOfStackCommit
    put_u32(&mut d, opt + 108, 16); // NumberOfRvaAndSizes

    let sec = opt + 240;
    d[sec..sec + 5].copy_from_slice(b".text");
    put_u32(&mut d, sec + 8, 0x200); // VirtualSize
    put_u32(&mut d, sec + 12, 0x1000); // VirtualAddress
    put_u32(&mut d, sec + 16, 0x200); // SizeOfRawData
    put_u32(&mut d, sec + 20, 0x200); // PointerToRawData
    put_u32(&mut d, sec + 36, 0x6000_0020); // CODE | EXECUTE | READ
    d[0x200] = 0xC3; // ret
    d
}

/// Valid PE32+ DLL image containing `.text`, `.edata` (1 export `e2e_ping`),
/// and `.idata` (importing `xgameruntime.dll!XGameRuntimeInitialize` and
/// `kernel32.dll!GetCurrentProcessId`).
pub fn pe64_with_exports_and_imports() -> Vec<u8> {
    let mut d = vec![0u8; 0x800];
    d[0..2].copy_from_slice(b"MZ");
    put_u32(&mut d, 0x3C, 0x40);
    d[0x40..0x44].copy_from_slice(b"PE\0\0");
    put_u16(&mut d, 0x44, MACHINE_AMD64);
    put_u16(&mut d, 0x46, 3); // 3 sections: .text, .edata, .idata
    put_u16(&mut d, 0x54, 240);
    put_u16(&mut d, 0x56, 0x2022); // DLL | LARGE_ADDRESS_AWARE | EXECUTABLE_IMAGE

    let opt = 0x58;
    put_u16(&mut d, opt, 0x20B);
    put_u32(&mut d, opt + 16, 0x1000); // EntryPoint
    put_u64(&mut d, opt + 24, 0x1_8000_0000);
    put_u32(&mut d, opt + 32, 0x1000);
    put_u32(&mut d, opt + 36, 0x200);
    put_u32(&mut d, opt + 56, 0x4000); // SizeOfImage
    put_u32(&mut d, opt + 60, 0x200);
    put_u16(&mut d, opt + 68, 3);
    put_u64(&mut d, opt + 72, 0x10_0000);
    put_u64(&mut d, opt + 80, 0x1000);
    put_u32(&mut d, opt + 108, 16);
    // Export directory (dir 0) at RVA 0x2000, size 0x80
    put_u32(&mut d, opt + 112, 0x2000);
    put_u32(&mut d, opt + 116, 0x80);
    // Import directory (dir 1) at RVA 0x3000, size 60 (2 DLLs + null)
    put_u32(&mut d, opt + 120, 0x3000);
    put_u32(&mut d, opt + 124, 60);

    let sec0 = opt + 240;
    d[sec0..sec0 + 5].copy_from_slice(b".text");
    put_u32(&mut d, sec0 + 8, 0x200);
    put_u32(&mut d, sec0 + 12, 0x1000);
    put_u32(&mut d, sec0 + 16, 0x200);
    put_u32(&mut d, sec0 + 20, 0x200);
    put_u32(&mut d, sec0 + 36, 0x6000_0020);
    d[0x200] = 0xC3;

    let sec1 = sec0 + 40;
    d[sec1..sec1 + 6].copy_from_slice(b".edata");
    put_u32(&mut d, sec1 + 8, 0x200);
    put_u32(&mut d, sec1 + 12, 0x2000);
    put_u32(&mut d, sec1 + 16, 0x200);
    put_u32(&mut d, sec1 + 20, 0x400);
    put_u32(&mut d, sec1 + 36, 0x4000_0040);

    // Export directory at file offset 0x400 (RVA 0x2000)
    let ed = 0x400;
    put_u32(&mut d, ed + 12, 0x2040); // Name RVA
    put_u32(&mut d, ed + 16, 1); // OrdinalBase
    put_u32(&mut d, ed + 20, 1); // NumberOfFunctions
    put_u32(&mut d, ed + 24, 1); // NumberOfNames
    put_u32(&mut d, ed + 28, 0x2028); // AddressOfFunctions
    put_u32(&mut d, ed + 32, 0x202C); // AddressOfNames
    put_u32(&mut d, ed + 36, 0x2030); // AddressOfNameOrdinals
    put_u32(&mut d, ed + 0x28, 0x1000); // func RVA
    put_u32(&mut d, ed + 0x2C, 0x204C); // name RVA
    put_u16(&mut d, ed + 0x30, 0);
    d[ed + 0x40..ed + 0x4B].copy_from_slice(b"e2e.dll\0\0\0\0");
    d[ed + 0x4C..ed + 0x55].copy_from_slice(b"e2e_ping\0");

    let sec2 = sec1 + 40;
    d[sec2..sec2 + 6].copy_from_slice(b".idata");
    put_u32(&mut d, sec2 + 8, 0x200);
    put_u32(&mut d, sec2 + 12, 0x3000);
    put_u32(&mut d, sec2 + 16, 0x200);
    put_u32(&mut d, sec2 + 20, 0x600);
    put_u32(&mut d, sec2 + 36, 0xC000_0040); // INITIALIZED_DATA | READ | WRITE

    // Import directory at file offset 0x600 (RVA 0x3000)
    let id = 0x600;
    // Descriptor 0: xgameruntime.dll
    put_u32(&mut d, id, 0x3040); // OriginalFirstThunk
    put_u32(&mut d, id + 12, 0x3080); // Name RVA
    put_u32(&mut d, id + 16, 0x3060); // FirstThunk (IAT)
    // Descriptor 1: kernel32.dll
    put_u32(&mut d, id + 20, 0x3050); // OriginalFirstThunk
    put_u32(&mut d, id + 32, 0x3098); // Name RVA
    put_u32(&mut d, id + 36, 0x3070); // FirstThunk (IAT)
    // ILT + IAT
    put_u64(&mut d, id + 0x40, 0x30B0);
    put_u64(&mut d, id + 0x50, 0x30CE);
    put_u64(&mut d, id + 0x60, 0x30B0);
    put_u64(&mut d, id + 0x70, 0x30CE);
    // DLL names
    d[id + 0x80..id + 0x91].copy_from_slice(b"xgameruntime.dll\0");
    d[id + 0x98..id + 0xA5].copy_from_slice(b"kernel32.dll\0");
    // Hint/Name entries (2-byte hint + NUL-terminated name)
    put_u16(&mut d, id + 0xB0, 0);
    d[id + 0xB2..id + 0xC9].copy_from_slice(b"XGameRuntimeInitialize\0");
    put_u16(&mut d, id + 0xCE, 0);
    d[id + 0xD0..id + 0xE4].copy_from_slice(b"GetCurrentProcessId\0");

    d
}

/// Builds a COFF short-format import library (`!<arch>\n`) from `(dll, symbol, import_type, name_type)` entries.
pub fn coff_import_lib(entries: &[(&str, &str, u16, u16)]) -> Vec<u8> {
    let mut out = b"!<arch>\n".to_vec();
    for (dll, symbol, import_type, name_type) in entries {
        let mut strings = Vec::new();
        strings.extend_from_slice(symbol.as_bytes());
        strings.push(0);
        strings.extend_from_slice(dll.as_bytes());
        strings.push(0);

        let mut obj = Vec::new();
        obj.extend_from_slice(&0u16.to_le_bytes()); // Sig1
        obj.extend_from_slice(&0xFFFFu16.to_le_bytes()); // Sig2
        obj.extend_from_slice(&0u16.to_le_bytes()); // Version
        obj.extend_from_slice(&MACHINE_AMD64.to_le_bytes());
        obj.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
        obj.extend_from_slice(&(strings.len() as u32).to_le_bytes());
        obj.extend_from_slice(&0u16.to_le_bytes()); // Ordinal/Hint
        obj.extend_from_slice(&(import_type | (name_type << 2)).to_le_bytes());
        obj.extend_from_slice(&strings);

        let mut hdr = [b' '; 60];
        let member_name = format!("{dll}/");
        let name_bytes = &member_name.as_bytes()[..member_name.len().min(16)];
        hdr[..name_bytes.len()].copy_from_slice(name_bytes);
        let size_s = obj.len().to_string();
        hdr[48..48 + size_s.len()].copy_from_slice(size_s.as_bytes());
        hdr[58] = b'`';
        hdr[59] = b'\n';

        out.extend_from_slice(&hdr);
        out.extend_from_slice(&obj);
        if obj.len() % 2 == 1 {
            out.push(b'\n');
        }
    }
    out
}
