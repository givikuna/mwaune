use std::collections::HashSet;
use std::fs::{self, DirEntry, File};
use std::io::{Cursor, Read, Write};
use std::path::{Component, Path, PathBuf};

use crate::sync::crypto::{
    hash_bytes_object_id, object_chunk_aad, open_blob, seal_blob, GCM_TAG_LEN,
    KEY_LEN, NONCE_LEN,
};
use crate::sync::manifest::{
    is_safe_filename, object_chunk_path, verify_blob_checksum, ChunkEntry,
    EntryKind, VaultEntry,
};
use crate::sync::SyncError;

pub const MAX_CHUNK_BYTES: usize = 89 * 1024 * 1024;
pub const MAX_ENCRYPTED_CHUNK_PLAIN: usize =
    MAX_CHUNK_BYTES - NONCE_LEN - GCM_TAG_LEN;
pub const ZSTD_LEVEL: i32 = 3;

const MANAGED_FILE_DIRS: [&str; 3] = ["books", "covers", "notes"];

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
        let end: u64 = offset + base_size + extra;
        ranges.push((offset, end));
        offset = end;
    }

    ranges
}

pub fn expected_prefix(kind: EntryKind) -> &'static str {
    match kind {
        | EntryKind::Meta => "meta",
        | EntryKind::Note => "notes",
        | EntryKind::Book => "books",
        | EntryKind::Cover => "covers",
    }
}

pub fn is_safe_entry_rel_path(kind: EntryKind, rel: &Path) -> bool {
    let mut comps: std::path::Components<'_> = rel.components();

    let first_name: &str = match comps.next() {
        | Some(Component::Normal(part)) => match part.to_str() {
            | Some(s) => s,
            | None => return false,
        },
        | _ => return false,
    };

    if first_name != expected_prefix(kind) {
        return false;
    }

    let mut depth: usize = 0;
    for comp in comps {
        match comp {
            | Component::Normal(part) => {
                let Some(s) = part.to_str() else {
                    return false;
                };
                if !is_safe_filename(s) {
                    return false;
                }
                depth += 1;
            },
            | _ => return false,
        }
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

pub fn atomic_write_file(dest: &Path, bytes: &[u8]) -> Result<(), SyncError> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!(
                    "Failed creating dir {}: {e}",
                    parent.display()
                ))
            },
        )?;
    }

    let file_name: &str = dest
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or("blob");
    let tmp_path: PathBuf = dest.with_file_name(format!(
        ".{file_name}.tmp.{}",
        uuid::Uuid::new_v4()
    ));

    if let Err(e) = fs::write(&tmp_path, bytes) {
        let _: Result<(), std::io::Error> = fs::remove_file(&tmp_path);
        return Err(SyncError::Archive(format!(
            "Failed writing {}: {e}",
            dest.display()
        )));
    }

    fs::rename(&tmp_path, dest).map_err(|e: std::io::Error| -> SyncError {
        let _: Result<(), std::io::Error> = fs::remove_file(&tmp_path);
        SyncError::Archive(format!(
            "Failed committing {}: {e}",
            dest.display()
        ))
    })
}

pub fn compress_bytes(plain: &[u8]) -> Result<Vec<u8>, SyncError> {
    zstd::encode_all(Cursor::new(plain), ZSTD_LEVEL).map_err(
        |e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Failed zstd compression: {e}"))
        },
    )
}

pub fn decompress_bytes(encoded: &[u8]) -> Result<Vec<u8>, SyncError> {
    zstd::decode_all(Cursor::new(encoded)).map_err(
        |e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Failed zstd decompression: {e}"))
        },
    )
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

pub fn collect_dir_files(
    data_dir: &Path,
    kind: EntryKind,
) -> Result<Vec<(String, PathBuf, u64)>, SyncError> {
    let subdir: &str = expected_prefix(kind);
    let mut raw_paths: Vec<PathBuf> = Vec::new();
    collect_sorted_files(&data_dir.join(subdir), &mut raw_paths)?;

    let mut out: Vec<(String, PathBuf, u64)> =
        Vec::with_capacity(raw_paths.len());
    for abs_path in raw_paths {
        let rel_path: &Path = abs_path.strip_prefix(data_dir).map_err(
            |e: std::path::StripPrefixError| -> SyncError {
                SyncError::Archive(format!("Path prefix error: {e}"))
            },
        )?;
        if !is_safe_entry_rel_path(kind, rel_path) {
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

pub fn compute_tree_fingerprint(entries: &[VaultEntry]) -> String {
    let mut sorted: Vec<&VaultEntry> = entries.iter().collect();
    sorted.sort_by(|a: &&VaultEntry, b: &&VaultEntry| {
        (a.kind, &a.rel_path).cmp(&(b.kind, &b.rel_path))
    });

    let mut hasher: blake3::Hasher = blake3::Hasher::new();
    let _: &mut blake3::Hasher = hasher.update(b"mwaune-tree-fp-v3\0");
    let _: &mut blake3::Hasher =
        hasher.update(&(sorted.len() as u64).to_le_bytes());

    for entry in sorted {
        let tag: u8 = match entry.kind {
            | EntryKind::Meta => b'M',
            | EntryKind::Note => b'N',
            | EntryKind::Book => b'B',
            | EntryKind::Cover => b'C',
        };
        let _: &mut blake3::Hasher =
            hasher.update(&[tag, u8::from(entry.compressed)]);
        let _: &mut blake3::Hasher =
            hasher.update(&(entry.rel_path.len() as u64).to_le_bytes());
        let _: &mut blake3::Hasher = hasher.update(entry.rel_path.as_bytes());
        let _: &mut blake3::Hasher =
            hasher.update(&(entry.object_id.len() as u64).to_le_bytes());
        let _: &mut blake3::Hasher = hasher.update(entry.object_id.as_bytes());
        let _: &mut blake3::Hasher =
            hasher.update(&entry.plain_size.to_le_bytes());
    }

    hasher.finalize().to_hex().to_string()
}

fn chunk_filename(
    object_id: &str,
    idx: usize,
    chunk_count: usize,
    encrypted: bool,
) -> String {
    let ext: &str = if encrypted { "enc" } else { "obj" };
    if chunk_count == 1 {
        format!("{object_id}.{ext}")
    } else {
        format!("{object_id}.part{:03}.{ext}", idx + 1)
    }
}

pub fn write_bytes_chunks(
    plain_bytes: &[u8],
    object_id: &str,
    compress: bool,
    repo_dir: &Path,
    enc_key: Option<&[u8; KEY_LEN]>,
) -> Result<Vec<ChunkEntry>, SyncError> {
    let payload: Vec<u8> = if compress {
        compress_bytes(plain_bytes)?
    } else {
        plain_bytes.to_vec()
    };

    let encrypted: bool = enc_key.is_some();
    let max_plain: u64 = if encrypted {
        MAX_ENCRYPTED_CHUNK_PLAIN as u64
    } else {
        MAX_CHUNK_BYTES as u64
    };
    let ranges: Vec<(u64, u64)> =
        compute_chunk_ranges_u64(payload.len() as u64, max_plain);
    let chunk_count: usize = ranges.len();

    let mut entries: Vec<ChunkEntry> = Vec::with_capacity(chunk_count);

    for (idx, (start, end)) in ranges.into_iter().enumerate() {
        let slice: &[u8] = &payload[start as usize..end as usize];
        let stored_bytes: Vec<u8> = match enc_key {
            | Some(key) => {
                let aad: Vec<u8> =
                    object_chunk_aad(object_id, idx, chunk_count);
                seal_blob(slice, key, &aad)?
            },
            | None => slice.to_vec(),
        };

        let filename: String =
            chunk_filename(object_id, idx, chunk_count, encrypted);
        let dest: PathBuf = object_chunk_path(repo_dir, object_id, &filename)?;
        atomic_write_file(&dest, &stored_bytes)?;

        entries.push(ChunkEntry {
            filename,
            size_bytes: stored_bytes.len(),
            blake3: blake3::hash(&stored_bytes).to_hex().to_string(),
        });
    }

    Ok(entries)
}

pub fn write_file_chunks(
    src_file: &Path,
    object_id: &str,
    plain_size: u64,
    repo_dir: &Path,
    enc_key: Option<&[u8; KEY_LEN]>,
) -> Result<Vec<ChunkEntry>, SyncError> {
    let encrypted: bool = enc_key.is_some();
    let max_plain: u64 = if encrypted {
        MAX_ENCRYPTED_CHUNK_PLAIN as u64
    } else {
        MAX_CHUNK_BYTES as u64
    };
    let ranges: Vec<(u64, u64)> =
        compute_chunk_ranges_u64(plain_size, max_plain);
    let chunk_count: usize = ranges.len();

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

        let filename: String =
            chunk_filename(object_id, idx, chunk_count, encrypted);
        let dest: PathBuf = object_chunk_path(repo_dir, object_id, &filename)?;
        atomic_write_file(&dest, &stored_bytes)?;

        entries.push(ChunkEntry {
            filename,
            size_bytes: stored_bytes.len(),
            blake3: blake3::hash(&stored_bytes).to_hex().to_string(),
        });
    }

    Ok(entries)
}

pub fn read_entry_bytes(
    entry: &VaultEntry,
    repo_dir: &Path,
    enc_key: Option<&[u8; KEY_LEN]>,
    obj_id_key: Option<&[u8; KEY_LEN]>,
) -> Result<(Vec<u8>, usize), SyncError> {
    if entry.chunks.is_empty() {
        return Err(SyncError::InvalidManifest(format!(
            "Object {} has no chunks",
            entry.rel_path
        )));
    }

    let chunk_count: usize = entry.chunks.len();
    let mut assembled: Vec<u8> = Vec::new();
    let mut stored_read: usize = 0;

    for (idx, chunk) in entry.chunks.iter().enumerate() {
        let path: PathBuf =
            object_chunk_path(repo_dir, &entry.object_id, &chunk.filename)?;
        let raw: Vec<u8> =
            fs::read(&path).map_err(|e: std::io::Error| -> SyncError {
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
        stored_read += raw.len();

        let decrypted: Vec<u8> = match enc_key {
            | Some(key) => {
                let aad: Vec<u8> =
                    object_chunk_aad(&entry.object_id, idx, chunk_count);
                open_blob(&raw, key, &aad)?
            },
            | None => raw,
        };
        assembled.extend_from_slice(&decrypted);
    }

    let plain: Vec<u8> = if entry.compressed {
        decompress_bytes(&assembled)?
    } else {
        assembled
    };

    if plain.len() as u64 != entry.plain_size {
        return Err(SyncError::IntegrityFailure(format!(
            "Reconstructed {} size mismatch: expected {}, got {}",
            entry.rel_path,
            entry.plain_size,
            plain.len()
        )));
    }

    let actual_id: String = hash_bytes_object_id(&plain, obj_id_key);
    if actual_id != entry.object_id {
        return Err(SyncError::IntegrityFailure(format!(
            "Reconstructed {} object ID mismatch",
            entry.rel_path
        )));
    }

    Ok((plain, stored_read))
}

pub fn materialize_entry_to_file(
    entry: &VaultEntry,
    repo_dir: &Path,
    dest_file: &Path,
    enc_key: Option<&[u8; KEY_LEN]>,
    obj_id_key: Option<&[u8; KEY_LEN]>,
) -> Result<usize, SyncError> {
    if entry.compressed {
        let (plain, stored_read): (Vec<u8>, usize) =
            read_entry_bytes(entry, repo_dir, enc_key, obj_id_key)?;
        atomic_write_file(dest_file, &plain)?;
        return Ok(stored_read);
    }

    if entry.chunks.is_empty() {
        return Err(SyncError::InvalidManifest(format!(
            "Object {} has no chunks",
            entry.rel_path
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

    let chunk_count: usize = entry.chunks.len();
    let mut total_plain: u64 = 0;
    let mut stored_read: usize = 0;

    for (idx, chunk) in entry.chunks.iter().enumerate() {
        let path: PathBuf =
            object_chunk_path(repo_dir, &entry.object_id, &chunk.filename)?;
        let raw: Vec<u8> =
            fs::read(&path).map_err(|e: std::io::Error| -> SyncError {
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
        stored_read += raw.len();

        let plain_chunk: Vec<u8> = match enc_key {
            | Some(key) => {
                let aad: Vec<u8> =
                    object_chunk_aad(&entry.object_id, idx, chunk_count);
                open_blob(&raw, key, &aad)?
            },
            | None => raw,
        };

        let _: &mut blake3::Hasher = plain_hasher.update(&plain_chunk);
        total_plain += plain_chunk.len() as u64;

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

    if total_plain != entry.plain_size {
        return Err(SyncError::IntegrityFailure(format!(
            "Reconstructed {} size mismatch: expected {}, got {total_plain}",
            entry.rel_path, entry.plain_size
        )));
    }

    let actual_id: String = plain_hasher.finalize().to_hex().to_string();
    if actual_id != entry.object_id {
        return Err(SyncError::IntegrityFailure(format!(
            "Reconstructed {} object ID mismatch",
            entry.rel_path
        )));
    }

    Ok(stored_read)
}

pub fn commit_pull_staging(
    staging_dir: &Path,
    data_dir: &Path,
    desired_file_paths: &HashSet<String>,
    materialized_rel_paths: &[String],
) -> Result<(), SyncError> {
    let files_root: PathBuf = staging_dir.join("files");

    for rel in materialized_rel_paths {
        let src: PathBuf = files_root.join(rel);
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
            SyncError::Archive(format!("Failed moving staged {rel}: {e}"))
        })?;
    }

    for subdir in MANAGED_FILE_DIRS {
        let kind: EntryKind = match subdir {
            | "books" => EntryKind::Book,
            | "covers" => EntryKind::Cover,
            | _ => EntryKind::Note,
        };
        let existing: Vec<(String, PathBuf, u64)> =
            collect_dir_files(data_dir, kind)?;
        for (rel, abs_path, _) in existing {
            if !desired_file_paths.contains(&rel) {
                fs::remove_file(&abs_path).map_err(
                    |e: std::io::Error| -> SyncError {
                        SyncError::Archive(format!(
                            "Failed removing stale {rel}: {e}"
                        ))
                    },
                )?;
            }
        }
    }

    let staged_meta: PathBuf = staging_dir.join("metadata.json");
    let target_meta: PathBuf = data_dir.join("metadata.json");
    if staged_meta.is_file() {
        fs::rename(&staged_meta, &target_meta).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!(
                    "Failed committing metadata.json: {e}"
                ))
            },
        )?;
    }

    let _: Result<(), std::io::Error> = fs::remove_dir_all(staging_dir);
    Ok(())
}
