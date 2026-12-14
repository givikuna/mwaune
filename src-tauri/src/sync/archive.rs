use std::collections::HashSet;
use std::fs::{self, DirEntry, File};
use std::io::{Cursor, Read, Write};
use std::path::{Component, Path, PathBuf};

use tar::{Archive, Builder, EntryType, Header};
use zstd::stream::read::Decoder as ZstdDecoder;
use zstd::stream::write::Encoder as ZstdEncoder;

use crate::sync::crypto::{
    object_chunk_aad, open_blob, seal_blob, GCM_TAG_LEN, KEY_LEN, NONCE_LEN,
};
use crate::sync::manifest::{
    is_safe_chunk_filename, verify_blob_checksum, ChunkEntry, IndexedObject,
    VaultStateIndex, STATE_INDEX_FILENAME,
};
use crate::sync::SyncError;

pub const MAX_CHUNK_BYTES: usize = 89 * 1024 * 1024;
pub const MAX_OBJECT_PLAINTEXT_CHUNK: usize =
    MAX_CHUNK_BYTES - NONCE_LEN - GCM_TAG_LEN;
pub const SINGLE_VAULT_FILENAME: &str = "vault.mwaune";
pub const ZSTD_LEVEL: i32 = 3;

const ALLOWED_TOP_ENTRIES: [&str; 4] =
    ["metadata.json", "books", "covers", "notes"];
const ALLOWED_STATE_ENTRIES: [&str; 3] =
    ["metadata.json", "notes", STATE_INDEX_FILENAME];
const ALLOWED_OBJECT_DIRS: [&str; 2] = ["books", "covers"];

pub fn compute_chunk_ranges(
    total_len: usize,
    max_chunk_bytes: usize,
) -> Vec<(usize, usize)> {
    assert!(max_chunk_bytes > 0, "max_chunk_bytes must be > 0");

    if total_len == 0 {
        return vec![(0, 0)];
    }

    if total_len <= max_chunk_bytes {
        return vec![(0, total_len)];
    }

    let num_chunks: usize = total_len.div_ceil(max_chunk_bytes);
    let base_size: usize = total_len / num_chunks;
    let remainder: usize = total_len % num_chunks;

    let mut ranges: Vec<(usize, usize)> = Vec::with_capacity(num_chunks);
    let mut offset: usize = 0;

    for idx in 0..num_chunks {
        let extra: usize = if idx < remainder { 1 } else { 0 };
        let chunk_len: usize = base_size + extra;
        let end: usize = offset + chunk_len;
        ranges.push((offset, end));
        offset = end;
    }

    ranges
}

pub fn compute_chunk_ranges_u64(
    total_len: u64,
    max_chunk_bytes: u64,
) -> Vec<(u64, u64)> {
    assert!(max_chunk_bytes > 0, "max_chunk_bytes must be > 0");

    if total_len == 0 {
        return vec![(0, 0)];
    }

    if total_len <= max_chunk_bytes {
        return vec![(0, total_len)];
    }

    let num_chunks: u64 = total_len.div_ceil(max_chunk_bytes);
    let base_size: u64 = total_len / num_chunks;
    let remainder: u64 = total_len % num_chunks;

    let mut ranges: Vec<(u64, u64)> = Vec::with_capacity(num_chunks as usize);
    let mut offset: u64 = 0;

    for idx in 0..num_chunks {
        let extra: u64 = if idx < remainder { 1 } else { 0 };
        let chunk_len: u64 = base_size + extra;
        let end: u64 = offset + chunk_len;
        ranges.push((offset, end));
        offset = end;
    }

    ranges
}

pub fn is_safe_library_rel_path(rel: &Path) -> bool {
    let mut comps: std::path::Components<'_> = rel.components();

    let first_name: &str = match comps.next() {
        | Some(Component::Normal(part)) => match part.to_str() {
            | Some(s) => s,
            | None => return false,
        },
        | _ => return false,
    };

    if !ALLOWED_TOP_ENTRIES.contains(&first_name) {
        return false;
    }

    for comp in comps {
        if !matches!(comp, Component::Normal(_)) {
            return false;
        }
    }

    true
}

pub fn is_safe_state_rel_path(rel: &Path) -> bool {
    let mut comps: std::path::Components<'_> = rel.components();

    let first_name: &str = match comps.next() {
        | Some(Component::Normal(part)) => match part.to_str() {
            | Some(s) => s,
            | None => return false,
        },
        | _ => return false,
    };

    if !ALLOWED_STATE_ENTRIES.contains(&first_name) {
        return false;
    }

    for comp in comps {
        if !matches!(comp, Component::Normal(_)) {
            return false;
        }
    }

    true
}

pub fn is_safe_object_rel_path(rel: &Path) -> bool {
    let mut comps: std::path::Components<'_> = rel.components();

    let first_name: &str = match comps.next() {
        | Some(Component::Normal(part)) => match part.to_str() {
            | Some(s) => s,
            | None => return false,
        },
        | _ => return false,
    };

    if !ALLOWED_OBJECT_DIRS.contains(&first_name) {
        return false;
    }

    let mut depth: usize = 0;
    for comp in comps {
        if !matches!(comp, Component::Normal(_)) {
            return false;
        }
        depth += 1;
    }

    depth >= 1
}

pub fn normalize_rel_path_string(rel: &Path) -> Result<String, SyncError> {
    let mut parts: Vec<&str> = Vec::new();
    for comp in rel.components() {
        match comp {
            | Component::Normal(part) => {
                let s: &str = part.to_str().ok_or_else(|| -> SyncError {
                    SyncError::Archive(format!(
                        "Non-UTF-8 path in library: {}",
                        rel.display()
                    ))
                })?;
                parts.push(s);
            },
            | _ => {
                return Err(SyncError::Archive(format!(
                    "Unsafe relative path: {}",
                    rel.display()
                )));
            },
        }
    }
    Ok(parts.join("/"))
}

fn collect_sorted_files(
    dir: &Path,
    out: &mut Vec<PathBuf>,
) -> Result<(), SyncError> {
    if !dir.exists() {
        return Ok(());
    }

    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Failed reading {}: {e}", dir.display()))
        })?
        .collect::<Result<Vec<DirEntry>, std::io::Error>>()
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Directory entry error: {e}"))
        })?
        .into_iter()
        .map(|entry: DirEntry| -> PathBuf { entry.path() })
        .collect();

    entries.sort();

    for path in entries {
        let meta: fs::Metadata = fs::symlink_metadata(&path).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!(
                    "Failed inspecting {}: {e}",
                    path.display()
                ))
            },
        )?;

        if meta.file_type().is_symlink() {
            continue;
        }

        if meta.is_dir() {
            collect_sorted_files(&path, out)?;
        } else if meta.is_file() {
            out.push(path);
        }
    }

    Ok(())
}

pub fn collect_object_files(
    data_dir: &Path,
) -> Result<Vec<(String, PathBuf, u64)>, SyncError> {
    let mut raw_paths: Vec<PathBuf> = Vec::new();
    for subdir in ALLOWED_OBJECT_DIRS {
        collect_sorted_files(&data_dir.join(subdir), &mut raw_paths)?;
    }

    let mut out: Vec<(String, PathBuf, u64)> =
        Vec::with_capacity(raw_paths.len());
    for abs_path in raw_paths {
        let rel_path: &Path = abs_path.strip_prefix(data_dir).map_err(
            |e: std::path::StripPrefixError| -> SyncError {
                SyncError::Archive(format!("Path prefix error: {e}"))
            },
        )?;
        if !is_safe_object_rel_path(rel_path) {
            continue;
        }
        let meta: fs::Metadata = fs::metadata(&abs_path).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!(
                    "Failed reading metadata for {}: {e}",
                    abs_path.display()
                ))
            },
        )?;
        let rel_str: String = normalize_rel_path_string(rel_path)?;
        out.push((rel_str, abs_path, meta.len()));
    }

    out.sort_by(
        |a: &(String, PathBuf, u64), b: &(String, PathBuf, u64)| a.0.cmp(&b.0),
    );
    Ok(out)
}

pub fn compute_state_fingerprint(
    data_dir: &Path,
    objects: &[IndexedObject],
) -> Result<String, SyncError> {
    let mut hasher: blake3::Hasher = blake3::Hasher::new();
    let _: &mut blake3::Hasher = hasher.update(b"mwaune-state-fp-v2\0");

    let metadata_file: PathBuf = data_dir.join("metadata.json");
    if metadata_file.is_file() {
        let bytes: Vec<u8> = fs::read(&metadata_file).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!("Failed reading metadata.json: {e}"))
            },
        )?;
        let _: &mut blake3::Hasher = hasher.update(b"M\0");
        let _: &mut blake3::Hasher =
            hasher.update(&(bytes.len() as u64).to_le_bytes());
        let _: &mut blake3::Hasher = hasher.update(&bytes);
    } else {
        let _: &mut blake3::Hasher = hasher.update(b"M0\0");
    }

    let mut note_files: Vec<PathBuf> = Vec::new();
    collect_sorted_files(&data_dir.join("notes"), &mut note_files)?;
    let _: &mut blake3::Hasher = hasher.update(b"N\0");
    let _: &mut blake3::Hasher =
        hasher.update(&(note_files.len() as u64).to_le_bytes());

    for abs_path in note_files {
        let rel_path: &Path = abs_path.strip_prefix(data_dir).map_err(
            |e: std::path::StripPrefixError| -> SyncError {
                SyncError::Archive(format!("Path prefix error: {e}"))
            },
        )?;
        let rel_str: String = normalize_rel_path_string(rel_path)?;
        let bytes: Vec<u8> =
            fs::read(&abs_path).map_err(|e: std::io::Error| -> SyncError {
                SyncError::Archive(format!(
                    "Failed reading {}: {e}",
                    abs_path.display()
                ))
            })?;
        let _: &mut blake3::Hasher =
            hasher.update(&(rel_str.len() as u64).to_le_bytes());
        let _: &mut blake3::Hasher = hasher.update(rel_str.as_bytes());
        let _: &mut blake3::Hasher =
            hasher.update(&(bytes.len() as u64).to_le_bytes());
        let _: &mut blake3::Hasher = hasher.update(&bytes);
    }

    let mut sorted_objs: Vec<&IndexedObject> = objects.iter().collect();
    sorted_objs.sort_by(|a: &&IndexedObject, b: &&IndexedObject| {
        a.rel_path.cmp(&b.rel_path)
    });

    let _: &mut blake3::Hasher = hasher.update(b"O\0");
    let _: &mut blake3::Hasher =
        hasher.update(&(sorted_objs.len() as u64).to_le_bytes());
    for obj in sorted_objs {
        let _: &mut blake3::Hasher =
            hasher.update(&(obj.rel_path.len() as u64).to_le_bytes());
        let _: &mut blake3::Hasher = hasher.update(obj.rel_path.as_bytes());
        let _: &mut blake3::Hasher =
            hasher.update(&(obj.object_id.len() as u64).to_le_bytes());
        let _: &mut blake3::Hasher = hasher.update(obj.object_id.as_bytes());
        let _: &mut blake3::Hasher =
            hasher.update(&obj.plain_size.to_le_bytes());
    }

    Ok(hasher.finalize().to_hex().to_string())
}

pub fn pack_state_tar_zstd(
    data_dir: &Path,
    state_index: &VaultStateIndex,
) -> Result<Vec<u8>, SyncError> {
    let index_bytes: Vec<u8> = serde_json::to_vec_pretty(state_index).map_err(
        |e: serde_json::Error| -> SyncError {
            SyncError::InvalidManifest(format!(
                "Failed serializing state index: {e}"
            ))
        },
    )?;

    let mut files: Vec<PathBuf> = Vec::new();
    let metadata_file: PathBuf = data_dir.join("metadata.json");
    if metadata_file.is_file() {
        files.push(metadata_file);
    }
    collect_sorted_files(&data_dir.join("notes"), &mut files)?;

    let encoder: ZstdEncoder<'_, Vec<u8>> =
        ZstdEncoder::new(Vec::new(), ZSTD_LEVEL).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!("Failed initializing zstd: {e}"))
            },
        )?;

    let mut tar_builder: Builder<ZstdEncoder<'_, Vec<u8>>> =
        Builder::new(encoder);

    let mut header: Header = Header::new_gnu();
    header.set_size(index_bytes.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar_builder
        .append_data(
            &mut header,
            STATE_INDEX_FILENAME,
            Cursor::new(&index_bytes),
        )
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Failed archiving state index: {e}"))
        })?;

    for abs_path in files {
        let rel_path: &Path = abs_path.strip_prefix(data_dir).map_err(
            |e: std::path::StripPrefixError| -> SyncError {
                SyncError::Archive(format!("Path prefix error: {e}"))
            },
        )?;

        if !is_safe_state_rel_path(rel_path) {
            continue;
        }

        let mut file: File = File::open(&abs_path).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!(
                    "Failed opening {}: {e}",
                    abs_path.display()
                ))
            },
        )?;

        tar_builder.append_file(rel_path, &mut file).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!(
                    "Failed archiving {}: {e}",
                    rel_path.display()
                ))
            },
        )?;
    }

    let encoder_finished: ZstdEncoder<'_, Vec<u8>> =
        tar_builder
            .into_inner()
            .map_err(|e: std::io::Error| -> SyncError {
                SyncError::Archive(format!("Failed finishing state tar: {e}"))
            })?;

    encoder_finished
        .finish()
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Failed finishing state zstd: {e}"))
        })
}

pub fn read_state_index_from_tar_zstd(
    archive_bytes: &[u8],
) -> Result<VaultStateIndex, SyncError> {
    let cursor: Cursor<&[u8]> = Cursor::new(archive_bytes);
    let decoder: ZstdDecoder<'_, std::io::BufReader<Cursor<&[u8]>>> =
        ZstdDecoder::new(cursor).map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Failed opening state zstd stream: {e}"))
        })?;

    let mut archive: Archive<
        ZstdDecoder<'_, std::io::BufReader<Cursor<&[u8]>>>,
    > = Archive::new(decoder);

    let entries: tar::Entries<
        '_,
        ZstdDecoder<'_, std::io::BufReader<Cursor<&[u8]>>>,
    > = archive
        .entries()
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Failed reading state tar entries: {e}"))
        })?;

    for entry_res in entries {
        let mut entry: tar::Entry<
            '_,
            ZstdDecoder<'_, std::io::BufReader<Cursor<&[u8]>>>,
        > = entry_res.map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Corrupt state tar entry: {e}"))
        })?;

        let rel_path: PathBuf = entry
            .path()
            .map_err(|e: std::io::Error| -> SyncError {
                SyncError::Archive(format!("Invalid state tar path: {e}"))
            })?
            .into_owned();

        if rel_path == Path::new(STATE_INDEX_FILENAME) {
            let mut raw: String = String::new();
            let _: usize = entry.read_to_string(&mut raw).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::InvalidManifest(format!(
                        "Failed reading {STATE_INDEX_FILENAME}: {e}"
                    ))
                },
            )?;
            return serde_json::from_str(&raw).map_err(
                |e: serde_json::Error| -> SyncError {
                    SyncError::InvalidManifest(format!(
                        "Malformed {STATE_INDEX_FILENAME}: {e}"
                    ))
                },
            );
        }
    }

    Err(SyncError::InvalidManifest(format!(
        "State archive missing {STATE_INDEX_FILENAME}"
    )))
}

pub fn unpack_state_tar_zstd(
    archive_bytes: &[u8],
    staging_dir: &Path,
) -> Result<VaultStateIndex, SyncError> {
    let cursor: Cursor<&[u8]> = Cursor::new(archive_bytes);
    let decoder: ZstdDecoder<'_, std::io::BufReader<Cursor<&[u8]>>> =
        ZstdDecoder::new(cursor).map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Failed opening state zstd stream: {e}"))
        })?;

    let mut archive: Archive<
        ZstdDecoder<'_, std::io::BufReader<Cursor<&[u8]>>>,
    > = Archive::new(decoder);

    let entries: tar::Entries<
        '_,
        ZstdDecoder<'_, std::io::BufReader<Cursor<&[u8]>>>,
    > = archive
        .entries()
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Failed reading state tar entries: {e}"))
        })?;

    for entry_res in entries {
        let mut entry: tar::Entry<
            '_,
            ZstdDecoder<'_, std::io::BufReader<Cursor<&[u8]>>>,
        > = entry_res.map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Corrupt state tar entry: {e}"))
        })?;

        let entry_type: EntryType = entry.header().entry_type();
        if !entry_type.is_file() && !entry_type.is_dir() {
            return Err(SyncError::Archive(
                "Refusing to extract non-regular entry from state archive"
                    .to_string(),
            ));
        }

        let rel_path: PathBuf = entry
            .path()
            .map_err(|e: std::io::Error| -> SyncError {
                SyncError::Archive(format!("Invalid state tar path: {e}"))
            })?
            .into_owned();

        if !is_safe_state_rel_path(&rel_path) {
            return Err(SyncError::Archive(format!(
                "Refusing disallowed state archive path: {}",
                rel_path.display()
            )));
        }

        let dest_path: PathBuf = staging_dir.join(&rel_path);
        if entry_type.is_dir() {
            fs::create_dir_all(&dest_path).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Archive(format!(
                        "Failed creating dir {}: {e}",
                        dest_path.display()
                    ))
                },
            )?;
        } else {
            if let Some(parent) = dest_path.parent() {
                fs::create_dir_all(parent).map_err(
                    |e: std::io::Error| -> SyncError {
                        SyncError::Archive(format!(
                            "Failed creating parent {}: {e}",
                            parent.display()
                        ))
                    },
                )?;
            }

            let mut out_file: File = File::create(&dest_path).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Archive(format!(
                        "Failed creating {}: {e}",
                        dest_path.display()
                    ))
                },
            )?;

            let mut buf: Vec<u8> = Vec::new();
            let _: usize = entry.read_to_end(&mut buf).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Archive(format!(
                        "Failed reading archived {}: {e}",
                        rel_path.display()
                    ))
                },
            )?;

            out_file.write_all(&buf).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Archive(format!(
                        "Failed writing {}: {e}",
                        dest_path.display()
                    ))
                },
            )?;
        }
    }

    let index_path: PathBuf = staging_dir.join(STATE_INDEX_FILENAME);
    let raw: String = fs::read_to_string(&index_path).map_err(
        |e: std::io::Error| -> SyncError {
            SyncError::InvalidManifest(format!(
                "Missing {STATE_INDEX_FILENAME} in state archive: {e}"
            ))
        },
    )?;

    serde_json::from_str(&raw).map_err(|e: serde_json::Error| -> SyncError {
        SyncError::InvalidManifest(format!(
            "Malformed {STATE_INDEX_FILENAME}: {e}"
        ))
    })
}

pub fn write_object_chunks(
    src_file: &Path,
    object_id: &str,
    plain_size: u64,
    dest_objects_dir: &Path,
    enc_key: Option<&[u8; KEY_LEN]>,
) -> Result<Vec<ChunkEntry>, SyncError> {
    fs::create_dir_all(dest_objects_dir).map_err(
        |e: std::io::Error| -> SyncError {
            SyncError::Archive(format!(
                "Failed creating objects dir {}: {e}",
                dest_objects_dir.display()
            ))
        },
    )?;

    let max_plain: u64 = if enc_key.is_some() {
        MAX_OBJECT_PLAINTEXT_CHUNK as u64
    } else {
        MAX_CHUNK_BYTES as u64
    };
    let ranges: Vec<(u64, u64)> =
        compute_chunk_ranges_u64(plain_size, max_plain);
    let chunk_count: usize = ranges.len();
    let ext: &str = if enc_key.is_some() { "enc" } else { "bin" };

    let mut file: File =
        File::open(src_file).map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!(
                "Failed opening {}: {e}",
                src_file.display()
            ))
        })?;

    let mut entries: Vec<ChunkEntry> = Vec::with_capacity(chunk_count);

    for (idx, (start, end)) in ranges.into_iter().enumerate() {
        let chunk_len: usize = (end - start) as usize;
        let mut plain_buf: Vec<u8> = vec![0u8; chunk_len];
        if chunk_len > 0 {
            file.read_exact(&mut plain_buf).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Archive(format!(
                        "Failed reading chunk {} of {}: {e}",
                        idx + 1,
                        src_file.display()
                    ))
                },
            )?;
        }

        let stored_bytes: Vec<u8> = match enc_key {
            | Some(key) => {
                let aad: Vec<u8> =
                    object_chunk_aad(object_id, idx, chunk_count);
                seal_blob(&plain_buf, key, &aad)?
            },
            | None => plain_buf,
        };

        let filename: String = if chunk_count == 1 {
            format!("{object_id}.{ext}")
        } else {
            format!("{object_id}.part{:03}.{ext}", idx + 1)
        };

        let chunk_hash: String =
            blake3::hash(&stored_bytes).to_hex().to_string();
        let size_bytes: usize = stored_bytes.len();

        fs::write(dest_objects_dir.join(&filename), &stored_bytes).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!(
                    "Failed writing object chunk {filename}: {e}"
                ))
            },
        )?;

        entries.push(ChunkEntry {
            filename,
            size_bytes,
            blake3: chunk_hash,
        });
    }

    Ok(entries)
}

pub fn materialize_object_from_chunks(
    obj: &IndexedObject,
    repo_objects_dir: &Path,
    dest_file: &Path,
    enc_key: Option<&[u8; KEY_LEN]>,
    obj_id_key: Option<&[u8; KEY_LEN]>,
) -> Result<usize, SyncError> {
    if obj.chunks.is_empty() {
        return Err(SyncError::InvalidManifest(format!(
            "Object {} has no chunks",
            obj.rel_path
        )));
    }

    if let Some(parent) = dest_file.parent() {
        fs::create_dir_all(parent).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!(
                    "Failed creating parent {}: {e}",
                    parent.display()
                ))
            },
        )?;
    }

    let mut out_file: File =
        File::create(dest_file).map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!(
                "Failed creating {}: {e}",
                dest_file.display()
            ))
        })?;

    let mut plain_hasher: blake3::Hasher = match obj_id_key {
        | Some(key) => blake3::Hasher::new_keyed(key),
        | None => blake3::Hasher::new(),
    };

    let chunk_count: usize = obj.chunks.len();
    let mut total_plain_written: u64 = 0;
    let mut total_stored_bytes: usize = 0;

    for (idx, chunk) in obj.chunks.iter().enumerate() {
        if !is_safe_chunk_filename(&chunk.filename) {
            return Err(SyncError::InvalidManifest(format!(
                "Unsafe chunk filename: {}",
                chunk.filename
            )));
        }

        let raw: Vec<u8> = fs::read(repo_objects_dir.join(&chunk.filename))
            .map_err(|e: std::io::Error| -> SyncError {
                SyncError::Git(format!(
                    "Missing object chunk {}: {e}",
                    chunk.filename
                ))
            })?;

        verify_blob_checksum(
            &raw,
            chunk.size_bytes,
            &chunk.blake3,
            &format!("Object chunk {}", chunk.filename),
        )?;
        total_stored_bytes += raw.len();

        let plain_chunk: Vec<u8> = match enc_key {
            | Some(key) => {
                let aad: Vec<u8> =
                    object_chunk_aad(&obj.object_id, idx, chunk_count);
                open_blob(&raw, key, &aad)?
            },
            | None => raw,
        };

        let _: &mut blake3::Hasher = plain_hasher.update(&plain_chunk);
        total_plain_written += plain_chunk.len() as u64;

        out_file.write_all(&plain_chunk).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!(
                    "Failed writing {}: {e}",
                    dest_file.display()
                ))
            },
        )?;
    }

    out_file.flush().map_err(|e: std::io::Error| -> SyncError {
        SyncError::Archive(format!(
            "Failed flushing {}: {e}",
            dest_file.display()
        ))
    })?;

    if total_plain_written != obj.plain_size {
        return Err(SyncError::IntegrityFailure(format!(
            "Reconstructed {} size mismatch: expected {}, got {total_plain_written}",
            obj.rel_path, obj.plain_size
        )));
    }

    let actual_id: String = plain_hasher.finalize().to_hex().to_string();
    if actual_id != obj.object_id {
        return Err(SyncError::IntegrityFailure(format!(
            "Reconstructed {} object ID mismatch",
            obj.rel_path
        )));
    }

    Ok(total_stored_bytes)
}

pub fn commit_v2_staging(
    staging_dir: &Path,
    data_dir: &Path,
    desired_object_paths: &HashSet<String>,
    materialized_rel_paths: &[String],
) -> Result<(), SyncError> {
    let objects_out: PathBuf = staging_dir.join("objects-out");

    for rel in materialized_rel_paths {
        let src: PathBuf = objects_out.join(rel);
        let dst: PathBuf = data_dir.join(rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Archive(format!(
                        "Failed creating {}: {e}",
                        parent.display()
                    ))
                },
            )?;
        }
        fs::rename(&src, &dst).map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!(
                "Failed moving staged object {rel}: {e}"
            ))
        })?;
    }

    let existing_local: Vec<(String, PathBuf, u64)> =
        collect_object_files(data_dir)?;
    for (rel, abs_path, _) in existing_local {
        if !desired_object_paths.contains(&rel) {
            fs::remove_file(&abs_path).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Archive(format!(
                        "Failed removing stale {rel}: {e}"
                    ))
                },
            )?;
        }
    }

    let target_notes: PathBuf = data_dir.join("notes");
    let staged_notes: PathBuf = staging_dir.join("notes");
    if target_notes.exists() {
        fs::remove_dir_all(&target_notes).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!(
                    "Failed replacing {}: {e}",
                    target_notes.display()
                ))
            },
        )?;
    }
    if staged_notes.exists() {
        fs::rename(&staged_notes, &target_notes).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!("Failed moving staged notes: {e}"))
            },
        )?;
    }

    let staged_meta: PathBuf = staging_dir.join("metadata.json");
    let target_meta: PathBuf = data_dir.join("metadata.json");
    if staged_meta.is_file() {
        fs::rename(&staged_meta, &target_meta).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!(
                    "Failed moving staged metadata.json: {e}"
                ))
            },
        )?;
    }

    let _: Result<(), std::io::Error> = fs::remove_dir_all(staging_dir);
    Ok(())
}

// ---------- V1 & plain-dir pull helpers ----------

pub fn unpack_library_tar_zstd(
    archive_bytes: &[u8],
    data_dir: &Path,
) -> Result<(), SyncError> {
    fs::create_dir_all(data_dir).map_err(|e: std::io::Error| -> SyncError {
        SyncError::Archive(format!(
            "Failed creating library dir {}: {e}",
            data_dir.display()
        ))
    })?;

    let staging_name: String =
        format!(".mwaune-unpack-{}", uuid::Uuid::new_v4());
    let staging_dir: PathBuf = data_dir.join(staging_name);
    fs::create_dir_all(&staging_dir).map_err(
        |e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Failed creating staging dir: {e}"))
        },
    )?;

    let unpack_result: Result<(), SyncError> =
        extract_into_staging(archive_bytes, &staging_dir);

    if let Err(err) = unpack_result {
        let _: Result<(), std::io::Error> = fs::remove_dir_all(&staging_dir);
        return Err(err);
    }

    let managed_dirs: [&str; 3] = ["books", "covers", "notes"];
    for subdir in managed_dirs {
        let target: PathBuf = data_dir.join(subdir);
        let staged: PathBuf = staging_dir.join(subdir);

        if target.exists() {
            fs::remove_dir_all(&target).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Archive(format!(
                        "Failed replacing {}: {e}",
                        target.display()
                    ))
                },
            )?;
        }

        if staged.exists() {
            fs::rename(&staged, &target).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Archive(format!(
                        "Failed moving staged {subdir}: {e}"
                    ))
                },
            )?;
        }
    }

    let staged_meta: PathBuf = staging_dir.join("metadata.json");
    let target_meta: PathBuf = data_dir.join("metadata.json");
    if staged_meta.is_file() {
        fs::rename(&staged_meta, &target_meta).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!(
                    "Failed moving staged metadata.json: {e}"
                ))
            },
        )?;
    }

    let _: Result<(), std::io::Error> = fs::remove_dir_all(&staging_dir);
    Ok(())
}

fn extract_into_staging(
    archive_bytes: &[u8],
    staging_dir: &Path,
) -> Result<(), SyncError> {
    let cursor: Cursor<&[u8]> = Cursor::new(archive_bytes);
    let decoder: ZstdDecoder<'_, std::io::BufReader<Cursor<&[u8]>>> =
        ZstdDecoder::new(cursor).map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Failed opening zstd stream: {e}"))
        })?;

    let mut archive: Archive<
        ZstdDecoder<'_, std::io::BufReader<Cursor<&[u8]>>>,
    > = Archive::new(decoder);

    let entries: tar::Entries<
        '_,
        ZstdDecoder<'_, std::io::BufReader<Cursor<&[u8]>>>,
    > = archive
        .entries()
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Failed reading tar entries: {e}"))
        })?;

    for entry_res in entries {
        let mut entry: tar::Entry<
            '_,
            ZstdDecoder<'_, std::io::BufReader<Cursor<&[u8]>>>,
        > = entry_res.map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Corrupt tar entry: {e}"))
        })?;

        let entry_type: EntryType = entry.header().entry_type();
        if !entry_type.is_file() && !entry_type.is_dir() {
            return Err(SyncError::Archive(
                "Refusing to extract non-regular entry (symlink/special file)"
                    .to_string(),
            ));
        }

        let rel_path: PathBuf = entry
            .path()
            .map_err(|e: std::io::Error| -> SyncError {
                SyncError::Archive(format!("Invalid tar path: {e}"))
            })?
            .into_owned();

        if !is_safe_library_rel_path(&rel_path) {
            return Err(SyncError::Archive(format!(
                "Refusing unsafe or disallowed archive path: {}",
                rel_path.display()
            )));
        }

        let dest_path: PathBuf = staging_dir.join(&rel_path);
        if entry_type.is_dir() {
            fs::create_dir_all(&dest_path).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Archive(format!(
                        "Failed creating dir {}: {e}",
                        dest_path.display()
                    ))
                },
            )?;
        } else {
            if let Some(parent) = dest_path.parent() {
                fs::create_dir_all(parent).map_err(
                    |e: std::io::Error| -> SyncError {
                        SyncError::Archive(format!(
                            "Failed creating parent {}: {e}",
                            parent.display()
                        ))
                    },
                )?;
            }

            let mut out_file: File = File::create(&dest_path).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Archive(format!(
                        "Failed creating {}: {e}",
                        dest_path.display()
                    ))
                },
            )?;

            let mut buf: Vec<u8> = Vec::new();
            let _: usize = entry.read_to_end(&mut buf).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Archive(format!(
                        "Failed reading archived {}: {e}",
                        rel_path.display()
                    ))
                },
            )?;

            out_file.write_all(&buf).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Archive(format!(
                        "Failed writing {}: {e}",
                        dest_path.display()
                    ))
                },
            )?;
        }
    }

    Ok(())
}

pub fn copy_plain_library_dir(
    source_dir: &Path,
    data_dir: &Path,
) -> Result<usize, SyncError> {
    fs::create_dir_all(data_dir).map_err(|e: std::io::Error| -> SyncError {
        SyncError::Archive(format!(
            "Failed creating library dir {}: {e}",
            data_dir.display()
        ))
    })?;

    let mut files: Vec<PathBuf> = Vec::new();
    let meta_file: PathBuf = source_dir.join("metadata.json");
    if meta_file.is_file() {
        files.push(meta_file);
    }

    let managed_dirs: [&str; 3] = ["books", "covers", "notes"];
    for subdir in managed_dirs {
        collect_sorted_files(&source_dir.join(subdir), &mut files)?;
    }

    let staging_name: String =
        format!(".mwaune-unpack-{}", uuid::Uuid::new_v4());
    let staging_dir: PathBuf = data_dir.join(staging_name);
    fs::create_dir_all(&staging_dir).map_err(
        |e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Failed creating staging dir: {e}"))
        },
    )?;

    let mut total_bytes: usize = 0;
    for abs_path in files {
        let rel_path: &Path = abs_path.strip_prefix(source_dir).map_err(
            |e: std::path::StripPrefixError| -> SyncError {
                SyncError::Archive(format!("Path prefix error: {e}"))
            },
        )?;
        if !is_safe_library_rel_path(rel_path) {
            continue;
        }
        let dest_path: PathBuf = staging_dir.join(rel_path);
        if let Some(parent) = dest_path.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                let _: Result<(), std::io::Error> =
                    fs::remove_dir_all(&staging_dir);
                return Err(SyncError::Archive(format!(
                    "Failed creating parent {}: {e}",
                    parent.display()
                )));
            }
        }
        match fs::copy(&abs_path, &dest_path) {
            | Ok(copied) => {
                total_bytes += copied as usize;
            },
            | Err(e) => {
                let _: Result<(), std::io::Error> =
                    fs::remove_dir_all(&staging_dir);
                return Err(SyncError::Archive(format!(
                    "Failed copying {}: {e}",
                    rel_path.display()
                )));
            },
        }
    }

    for subdir in managed_dirs {
        let target: PathBuf = data_dir.join(subdir);
        let staged: PathBuf = staging_dir.join(subdir);

        if target.exists() {
            fs::remove_dir_all(&target).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Archive(format!(
                        "Failed replacing {}: {e}",
                        target.display()
                    ))
                },
            )?;
        }

        if staged.exists() {
            fs::rename(&staged, &target).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Archive(format!(
                        "Failed moving staged {subdir}: {e}"
                    ))
                },
            )?;
        }
    }

    let staged_meta: PathBuf = staging_dir.join("metadata.json");
    let target_meta: PathBuf = data_dir.join("metadata.json");
    if staged_meta.is_file() {
        fs::rename(&staged_meta, &target_meta).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!(
                    "Failed moving staged metadata.json: {e}"
                ))
            },
        )?;
    }

    let _: Result<(), std::io::Error> = fs::remove_dir_all(&staging_dir);
    Ok(total_bytes)
}
