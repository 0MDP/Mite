//! Makes the file that installs Mite: `pack <mite.exe> <mite.icons> <setup.exe>`.
//! It is the program itself, followed by a packed copy of both files. The copy is
//! separate so that it can have a signature of its own. Without the icons, `-` stands
//! for them. See `src/setup.rs`.

use windows::Win32::Storage::Compression::{
    COMPRESS_ALGORITHM_LZMS, COMPRESSOR_HANDLE, CloseCompressor, Compress, CreateCompressor,
};

fn main() {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let [program, icons, to] = all.as_slice() else {
        eprintln!("usage: pack <mite.exe> <mite.icons> <setup.exe>");
        std::process::exit(2);
    };
    let read = |path: &str| std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let program = read(program);
    let icons = if icons == "-" { Vec::new() } else { read(icons) };
    let mut load = (program.len() as u32).to_le_bytes().to_vec();
    load.extend(&program);
    load.extend(&icons);
    let packed = pack(&load).expect("Windows can pack this");
    // A signature at the end would be in the way, and so would be what tells of it.
    let mut setup = program[..end_of_program(&program)].to_vec();
    let at = place_of_signature(&program);
    setup[at..at + 8].fill(0);
    setup.extend(b"MITEPACK");
    setup.extend((packed.len() as u32).to_le_bytes());
    setup.extend((load.len() as u32).to_le_bytes());
    setup.extend(packed);
    std::fs::write(to, &setup).unwrap_or_else(|e| panic!("{to}: {e}"));
    println!("{to}: {:.1} MB", setup.len() as f64 / 1e6);
}

/// Where a 64-bit program says at which place its signature is, and how long.
fn place_of_signature(all: &[u8]) -> usize {
    let pe = u32::from_le_bytes(*all[0x3c..].first_chunk().unwrap()) as usize;
    let optional = pe + 24;
    assert_eq!(all[optional..optional + 2], [0x0b, 0x02], "a 64-bit program");
    // The fifth of the directories.
    optional + 112 + 4 * 8
}

/// Where the last section ends.
fn end_of_program(all: &[u8]) -> usize {
    let four = |at: usize| u32::from_le_bytes(*all[at..].first_chunk().unwrap()) as usize;
    let two = |at: usize| u16::from_le_bytes(*all[at..].first_chunk().unwrap()) as usize;
    let pe = four(0x3c);
    let sections = pe + 24 + two(pe + 20);
    let ends = (0..two(pe + 6)).map(|n| sections + n * 40).map(|at| four(at + 16) + four(at + 20));
    ends.max().expect("a program with sections")
}

fn pack(load: &[u8]) -> windows::core::Result<Vec<u8>> {
    let mut out = vec![0u8; load.len() + 4096];
    let mut size = 0;
    let mut handle = COMPRESSOR_HANDLE::default();
    // SAFETY: both buffers are as long as is said; the handle is closed afterwards.
    unsafe {
        CreateCompressor(COMPRESS_ALGORITHM_LZMS, None, &mut handle)?;
        let from = Some(load.as_ptr().cast());
        let to = Some(out.as_mut_ptr().cast());
        let result = Compress(handle, from, load.len(), to, out.len(), &mut size);
        let _ = CloseCompressor(handle);
        result?;
    }
    out.truncate(size);
    Ok(out)
}
