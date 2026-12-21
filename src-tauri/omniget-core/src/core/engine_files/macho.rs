use std::{
    fs::File,
    mem::{size_of, size_of_val},
    path::Path,
};

use object::{
    macho::{self, FatArch32, FatArch64, FatHeader, MachHeader64},
    read::{
        macho::{FatArch, MachHeader, MachOFatFile},
        ReadCache, ReadCacheRange, ReadRef,
    },
    BigEndian, LittleEndian,
};

const LIMIT: u64 = 256 * 1024;
const INVALID: &str = "ENGINE_METADATA_INVALID";
const NATIVE: macho::CpuType = if cfg!(target_arch = "aarch64") {
    macho::CPU_TYPE_ARM64
} else {
    macho::CPU_TYPE_X86_64
};

#[derive(Clone, Debug)]
pub(super) struct Metadata {
    pub(super) cpu: macho::CpuType,
    pub(super) dylibs: Vec<String>,
    pub(super) rpaths: Vec<String>,
}

pub(super) fn metadata(path: &Path, required: Option<macho::CpuType>) -> Result<Metadata, String> {
    let file = File::open(path).map_err(|_| "ENGINE_METADATA_UNAVAILABLE")?;
    let data = &ReadCache::new(file);
    let prefix = data.read_at::<FatHeader>(0).map_err(|_| INVALID)?;
    let count = prefix.nfat_arch.get(BigEndian);
    match prefix.magic.get(BigEndian) {
        macho::FAT_MAGIC => universal::<FatArch32>(data, count, required),
        macho::FAT_MAGIC_64 => universal::<FatArch64>(data, count, required),
        macho::MH_CIGAM_64 => {
            let len = data.len().map_err(|_| INVALID)?;
            parse_image(data.range(0, len), required, size_of::<FatHeader>() as u64)
        }
        _ => Err(INVALID.into()),
    }
}

fn compatible(cpu: macho::CpuType, required: Option<macho::CpuType>) -> bool {
    matches!(cpu, macho::CPU_TYPE_ARM64 | macho::CPU_TYPE_X86_64)
        && required.is_none_or(|expected| cpu == expected)
}

fn universal<A: FatArch>(
    data: &ReadCache<File>,
    count: u32,
    required: Option<macho::CpuType>,
) -> Result<Metadata, String> {
    let table = size_of::<FatHeader>() as u64 + u64::from(count) * size_of::<A>() as u64;
    if table + size_of::<MachHeader64<LittleEndian>>() as u64 > LIMIT {
        return Err("ENGINE_METADATA_LIMIT".into());
    }
    let fat = MachOFatFile::<A>::parse(data).map_err(|_| INVALID)?;
    let arch = fat
        .arches()
        .iter()
        .filter(|arch| compatible(arch.cputype(), required))
        .min_by_key(|arch| arch.cputype() != NATIVE)
        .ok_or(INVALID)?;
    let (offset, size) = arch.file_range();
    let align = 1u64.checked_shl(arch.align()).ok_or(INVALID)?;
    if offset < table
        || !offset.is_multiple_of(align)
        || offset.checked_add(size).ok_or(INVALID)? > data.len().map_err(|_| INVALID)?
    {
        return Err(INVALID.into());
    }
    parse_image(data.range(offset, size), Some(arch.cputype()), table)
}

fn parse_image(
    data: ReadCacheRange<'_, File>,
    expected: Option<macho::CpuType>,
    overhead: u64,
) -> Result<Metadata, String> {
    let header = MachHeader64::<LittleEndian>::parse(data, 0).map_err(|_| INVALID)?;
    let endian = header.endian().map_err(|_| INVALID)?;
    let cpu = header.cputype(endian);
    if !compatible(cpu, expected)
        || !matches!(
            header.filetype(endian),
            macho::MH_EXECUTE | macho::MH_DYLIB | macho::MH_BUNDLE
        )
        || header.ncmds(endian) == 0
    {
        return Err(INVALID.into());
    }
    let size = u64::from(header.sizeofcmds(endian));
    if overhead + size_of_val(header) as u64 + size > LIMIT {
        return Err("ENGINE_METADATA_LIMIT".into());
    }
    let mut metadata = Metadata {
        cpu,
        dylibs: Vec::new(),
        rpaths: Vec::new(),
    };
    let mut consumed = 0;
    for command in header.load_commands(endian, data, 0).map_err(|_| INVALID)? {
        let command = command.map_err(|_| INVALID)?;
        if !command.cmdsize().is_multiple_of(8) {
            return Err(INVALID.into());
        }
        consumed += u64::from(command.cmdsize());
        let (paths, name, min_offset) = if let Some(lib) = command.dylib().map_err(|_| INVALID)? {
            (&mut metadata.dylibs, lib.dylib.name, size_of_val(lib))
        } else if command.cmd() == macho::LC_RPATH {
            let rpath = command
                .data::<macho::RpathCommand<_>>()
                .map_err(|_| INVALID)?;
            (&mut metadata.rpaths, rpath.path, size_of_val(rpath))
        } else {
            continue;
        };
        if (name.offset.get(endian) as usize) < min_offset {
            return Err(INVALID.into());
        }
        let bytes = command.string(endian, name).map_err(|_| INVALID)?;
        if bytes.is_empty() {
            return Err(INVALID.into());
        }
        paths.push(std::str::from_utf8(bytes).map_err(|_| INVALID)?.to_owned());
    }
    if consumed != size {
        return Err(INVALID.into());
    }
    Ok(metadata)
}

#[cfg(test)]
mod tests {
    use super::*;
    use object::macho::*;
    use std::io::Write;

    #[cfg(target_arch = "aarch64")]
    const CPUS: [CpuType; 2] = [CPU_TYPE_X86_64, CPU_TYPE_ARM64];
    #[cfg(target_arch = "x86_64")]
    const CPUS: [CpuType; 2] = [CPU_TYPE_ARM64, CPU_TYPE_X86_64];

    fn image(cpu: CpuType, commands: &[(LoadCommandType, &str)]) -> Vec<u8> {
        let mut bytes = vec![0; 32];
        for &(kind, name) in commands {
            let offset = if kind == LC_RPATH { 12 } else { 24 };
            let size = (offset + name.len() + 1).next_multiple_of(8);
            let start = bytes.len();
            bytes.extend(kind.0.to_le_bytes());
            bytes.extend((size as u32).to_le_bytes());
            bytes.extend((offset as u32).to_le_bytes());
            bytes.resize(start + offset, 0);
            bytes.extend(name.as_bytes());
            bytes.resize(start + size, 0);
        }
        let size = (bytes.len() - 32) as u32;
        bytes[..4].copy_from_slice(&MH_MAGIC_64.to_le_bytes());
        bytes[4..8].copy_from_slice(&cpu.0.to_le_bytes());
        bytes[12..16].copy_from_slice(&MH_DYLIB.0.to_le_bytes());
        bytes[16..20].copy_from_slice(&(commands.len() as u32).to_le_bytes());
        bytes[20..24].copy_from_slice(&size.to_le_bytes());
        bytes
    }

    fn read(bytes: &[u8]) -> Result<Metadata, String> {
        read_for(bytes, None)
    }

    fn read_for(bytes: &[u8], required: Option<CpuType>) -> Result<Metadata, String> {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(bytes).unwrap();
        metadata(file.path(), required)
    }

    #[test]
    fn accepts_a_non_native_root_but_requires_its_cpu_for_dependencies() {
        let other = image(CPUS[0], &[(LC_LOAD_DYLIB, "/other.dylib")]);
        let native = image(CPUS[1], &[(LC_LOAD_DYLIB, "/native.dylib")]);
        let root = read(&other).unwrap();
        assert_eq!(root.cpu, CPUS[0]);
        assert_eq!(read_for(&other, Some(root.cpu)).unwrap().cpu, root.cpu);
        assert!(read_for(&native, Some(root.cpu)).is_err());
        assert!(read_for(&other, Some(CPUS[1])).is_err());
    }

    #[test]
    fn reads_dylibs_and_rpaths_in_order_without_the_library_id() {
        let data = image(
            CPUS[1],
            &[
                (LC_ID_DYLIB, "@rpath/self.dylib"),
                (LC_LOAD_DYLIB, "@rpath/video.dylib"),
                (LC_RPATH, "@loader_path"),
                (LC_LOAD_WEAK_DYLIB, "/usr/lib/optional.dylib"),
                (LC_RPATH, "@executable_path/lib dir"),
            ],
        );
        let info = read(&data).unwrap();
        assert_eq!(
            info.dylibs,
            ["@rpath/video.dylib", "/usr/lib/optional.dylib"]
        );
        assert_eq!(info.rpaths, ["@loader_path", "@executable_path/lib dir"]);
    }

    #[test]
    fn universal_images_prefer_the_process_cpu_unless_a_root_requires_another() {
        for magic in [FAT_MAGIC, FAT_MAGIC_64] {
            let mut fat = magic.to_be_bytes().to_vec();
            fat.extend(2u32.to_be_bytes());
            let mut images = Vec::new();
            for (i, cpu) in CPUS.into_iter().enumerate() {
                let offset = (i + 1) * 4096;
                let name = ["/other.dylib", "/native.dylib"][i];
                let data = image(cpu, &[(LC_LOAD_DYLIB, name)]);
                fat.extend(cpu.0.to_be_bytes());
                fat.extend(0u32.to_be_bytes());
                if magic == FAT_MAGIC {
                    fat.extend((offset as u32).to_be_bytes());
                    fat.extend((data.len() as u32).to_be_bytes());
                    fat.extend(12u32.to_be_bytes());
                } else {
                    fat.extend((offset as u64).to_be_bytes());
                    fat.extend((data.len() as u64).to_be_bytes());
                    fat.extend(12u32.to_be_bytes());
                    fat.extend(0u32.to_be_bytes());
                }
                images.push((offset, data));
            }
            for (offset, data) in images {
                fat.resize(offset, 0);
                fat.extend(data);
            }
            assert_eq!(read(&fat).unwrap().dylibs, ["/native.dylib"]);
            let selected = read_for(&fat, Some(CPUS[0])).unwrap();
            assert_eq!(selected.cpu, CPUS[0]);
            assert_eq!(selected.dylibs, ["/other.dylib"]);
            assert!(read_for(&fat, Some(CPU_TYPE_POWERPC64)).is_err());
            fat[4100..4104].copy_from_slice(&CPUS[1].0.to_le_bytes());
            assert!(read_for(&fat, Some(CPUS[0])).is_err());
            fat.pop();
            assert!(read(&fat).is_err());
        }
    }

    #[test]
    fn rejects_corrupt_or_incompatible_metadata() {
        let data = image(CPUS[1], &[(LC_RPATH, "@loader_path")]);
        assert!(read(&data[..31]).is_err());
        assert!(read(&data[..data.len() - 1]).is_err());
        for (offset, value) in [
            (4, CPU_TYPE_POWERPC64.0),
            (16, 0),
            (36, 0),
            (40, 4),
            (40, 64),
        ] {
            let mut corrupt = data.clone();
            corrupt[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            assert!(read(&corrupt).is_err(), "field at {offset}");
        }
        let mut unterminated = data;
        unterminated[44..].fill(b'a');
        assert!(read(&unterminated).is_err());
    }

    #[test]
    fn rejects_oversized_commands_and_universal_tables_before_allocating() {
        let mut data = image(CPUS[1], &[(LC_LOAD_DYLIB, "/foo")]);
        data[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(read(&data).unwrap_err(), "ENGINE_METADATA_LIMIT");
        let mut fat = FAT_MAGIC_64.to_be_bytes().to_vec();
        fat.extend(u32::MAX.to_be_bytes());
        assert_eq!(read(&fat).unwrap_err(), "ENGINE_METADATA_LIMIT");
    }

    #[test]
    fn reads_the_native_test_executable() {
        let info = metadata(&std::env::current_exe().unwrap(), None).unwrap();
        assert!(!info.dylibs.is_empty());
    }
}
