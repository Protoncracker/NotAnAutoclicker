#![cfg(windows)]

use std::{
    fs,
    path::{Path, PathBuf},
};

const RT_GROUP_ICON: u32 = 14;
const RT_VERSION: u32 = 16;
const RT_MANIFEST: u32 = 24;

#[derive(Clone, Copy)]
struct Section {
    virtual_address: u32,
    virtual_size: u32,
    raw_offset: u32,
    raw_size: u32,
}

struct PeImage {
    bytes: Vec<u8>,
    sections: Vec<Section>,
    resource_size: u32,
    resource_offset: usize,
}

impl PeImage {
    fn read(path: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|error| format!("read {}: {error}", path.display()))?;
        if bytes.get(..2) != Some(b"MZ") {
            return Err("binary has no DOS MZ header".into());
        }
        let pe_offset = read_u32(&bytes, 0x3c)? as usize;
        if bytes.get(pe_offset..pe_offset + 4) != Some(b"PE\0\0") {
            return Err("binary has no PE signature".into());
        }

        let coff = pe_offset + 4;
        let section_count = read_u16(&bytes, coff + 2)? as usize;
        let optional_size = read_u16(&bytes, coff + 16)? as usize;
        let optional = coff + 20;
        let (directory_count_offset, directories_offset) = match read_u16(&bytes, optional)? {
            0x10b => (optional + 92, optional + 96),
            0x20b => (optional + 108, optional + 112),
            magic => {
                return Err(format!(
                    "unsupported PE optional-header magic 0x{magic:04x}"
                ))
            }
        };
        if read_u32(&bytes, directory_count_offset)? < 3 {
            return Err("PE optional header has no resource data-directory slot".into());
        }
        let resource_directory = directories_offset + 2 * 8;
        let resource_rva = read_u32(&bytes, resource_directory)?;
        let resource_size = read_u32(&bytes, resource_directory + 4)?;
        if resource_rva == 0 || resource_size == 0 {
            return Err("naac.exe has no PE resource directory".into());
        }

        let section_table = optional + optional_size;
        let mut sections = Vec::with_capacity(section_count);
        for index in 0..section_count {
            let entry = section_table + index * 40;
            sections.push(Section {
                virtual_size: read_u32(&bytes, entry + 8)?,
                virtual_address: read_u32(&bytes, entry + 12)?,
                raw_size: read_u32(&bytes, entry + 16)?,
                raw_offset: read_u32(&bytes, entry + 20)?,
            });
        }
        let resource_offset = map_rva(&bytes, &sections, resource_rva, 16)?;
        Ok(Self {
            bytes,
            sections,
            resource_size,
            resource_offset,
        })
    }

    fn resource(&self, type_id: u32) -> Result<&[u8], String> {
        let type_entry = self
            .directory_entries(0)?
            .into_iter()
            .find(|entry| entry.id == Some(type_id))
            .ok_or_else(|| format!("PE resource type {type_id} is missing"))?;
        if !type_entry.is_directory {
            return Err(format!(
                "PE resource type {type_id} does not lead to a directory"
            ));
        }

        let mut relative = type_entry.relative_offset;
        loop {
            let entry = self
                .directory_entries(relative)?
                .into_iter()
                .next()
                .ok_or_else(|| format!("PE resource type {type_id} has an empty directory"))?;
            if entry.is_directory {
                relative = entry.relative_offset;
                continue;
            }

            let data_entry = self.resource_file_offset(entry.relative_offset, 16)?;
            let data_rva = read_u32(&self.bytes, data_entry)?;
            let data_size = read_u32(&self.bytes, data_entry + 4)? as usize;
            let data_offset = map_rva(&self.bytes, &self.sections, data_rva, data_size)?;
            return self
                .bytes
                .get(data_offset..data_offset + data_size)
                .ok_or_else(|| format!("PE resource type {type_id} data is truncated"));
        }
    }

    fn directory_entries(&self, relative: u32) -> Result<Vec<ResourceEntry>, String> {
        let directory = self.resource_file_offset(relative, 16)?;
        let named = read_u16(&self.bytes, directory + 12)? as usize;
        let ids = read_u16(&self.bytes, directory + 14)? as usize;
        let count = named
            .checked_add(ids)
            .ok_or_else(|| "PE resource entry count overflowed".to_string())?;
        let byte_len = count
            .checked_mul(8)
            .ok_or_else(|| "PE resource directory size overflowed".to_string())?;
        let entries_offset = directory + 16;
        self.bytes
            .get(entries_offset..entries_offset + byte_len)
            .ok_or_else(|| "PE resource directory entries are truncated".to_string())?;

        let mut entries = Vec::with_capacity(count);
        for index in 0..count {
            let offset = entries_offset + index * 8;
            let name = read_u32(&self.bytes, offset)?;
            let target = read_u32(&self.bytes, offset + 4)?;
            entries.push(ResourceEntry {
                id: (name & 0x8000_0000 == 0).then_some(name & 0xffff),
                is_directory: target & 0x8000_0000 != 0,
                relative_offset: target & 0x7fff_ffff,
            });
        }
        Ok(entries)
    }

    fn resource_file_offset(&self, relative: u32, length: usize) -> Result<usize, String> {
        let relative_end = u64::from(relative)
            .checked_add(length as u64)
            .ok_or_else(|| "PE resource-relative offset overflowed".to_string())?;
        if relative_end > u64::from(self.resource_size) {
            return Err("PE resource-relative offset leaves the resource directory".into());
        }
        self.resource_offset
            .checked_add(relative as usize)
            .filter(|offset| {
                offset
                    .checked_add(length)
                    .is_some_and(|end| end <= self.bytes.len())
            })
            .ok_or_else(|| "PE resource-relative offset leaves the file".into())
    }
}

struct ResourceEntry {
    id: Option<u32>,
    is_directory: bool,
    relative_offset: u32,
}

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, String> {
    let value = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| format!("PE field at 0x{offset:x} is truncated"))?;
    Ok(u16::from_le_bytes([value[0], value[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let value = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| format!("PE field at 0x{offset:x} is truncated"))?;
    Ok(u32::from_le_bytes([value[0], value[1], value[2], value[3]]))
}

fn map_rva(bytes: &[u8], sections: &[Section], rva: u32, length: usize) -> Result<usize, String> {
    let length = u32::try_from(length).map_err(|_| "PE range is too large".to_string())?;
    for section in sections {
        let mapped_size = section.virtual_size.max(section.raw_size);
        let Some(section_end) = section.virtual_address.checked_add(mapped_size) else {
            continue;
        };
        let Some(range_end) = rva.checked_add(length) else {
            continue;
        };
        if rva >= section.virtual_address && range_end <= section_end {
            let relative = rva - section.virtual_address;
            let offset = section
                .raw_offset
                .checked_add(relative)
                .ok_or_else(|| "PE raw offset overflowed".to_string())?
                as usize;
            if offset
                .checked_add(length as usize)
                .is_some_and(|end| end <= bytes.len())
            {
                return Ok(offset);
            }
        }
    }
    Err(format!(
        "PE RVA 0x{rva:x} is not backed by a complete section"
    ))
}

fn manifest_text(bytes: &[u8]) -> Result<String, String> {
    if bytes.starts_with(&[0xff, 0xfe]) {
        let words: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16(&words).map_err(|error| format!("manifest is invalid UTF-16: {error}"))
    } else {
        let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
        String::from_utf8(bytes.to_vec())
            .map_err(|error| format!("manifest is invalid UTF-8: {error}"))
    }
}

#[test]
fn release_artifact_contains_icon_version_and_minimal_system_dpi_manifest() {
    let executable = std::env::var_os("NAAC_ARTIFACT_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_naac")));
    let executable = executable.as_path();
    assert_eq!(
        executable.file_name().and_then(|name| name.to_str()),
        Some("naac.exe")
    );

    let pe = PeImage::read(executable)
        .unwrap_or_else(|error| panic!("{}: {error}", executable.display()));
    let group_icon = pe.resource(RT_GROUP_ICON).expect("group-icon resource");
    assert!(group_icon.len() >= 6, "group-icon resource is truncated");
    assert!(read_u16(group_icon, 4).expect("group-icon frame count") >= 5);

    let version = pe.resource(RT_VERSION).expect("VERSIONINFO resource");
    let fixed_offset = version
        .windows(4)
        .position(|window| window == [0xbd, 0x04, 0xef, 0xfe])
        .expect("VS_FIXEDFILEINFO signature");
    assert_eq!(
        read_u32(version, fixed_offset + 8).expect("file version MS"),
        1
    );
    assert_eq!(
        read_u32(version, fixed_offset + 12).expect("file version LS"),
        0
    );
    assert_eq!(
        read_u32(version, fixed_offset + 16).expect("product version MS"),
        1
    );
    assert_eq!(
        read_u32(version, fixed_offset + 20).expect("product version LS"),
        0
    );
    let version_words: Vec<u16> = version
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let version_text = String::from_utf16_lossy(&version_words);
    for required in ["FileVersion", "ProductVersion", "0.1.0"] {
        assert!(
            version_text.contains(required),
            "VERSIONINFO is missing {required:?}"
        );
    }

    let manifest =
        manifest_text(pe.resource(RT_MANIFEST).expect("manifest resource")).expect("manifest text");
    for required in [
        "asInvoker",
        "uiAccess=\"false\"",
        "<dpiAware",
        ">true</dpiAware>",
    ] {
        assert!(
            manifest.contains(required),
            "manifest is missing {required:?}"
        );
    }
    for forbidden in [
        "PerMonitor",
        "Common-Controls",
        "activeCodePage",
        "supportedOS",
    ] {
        assert!(
            !manifest.contains(forbidden),
            "manifest unexpectedly enables {forbidden:?}"
        );
    }
}
