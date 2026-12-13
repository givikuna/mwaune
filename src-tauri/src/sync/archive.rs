use std::fs::{self, DirEntry, File};
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};

use tar::{Archive, Builder, EntryType};
use zstd::stream::read::Decoder as ZstdDecoder;
use zstd::stream::write::Encoder as ZstdEncoder;

use crate::sync::SyncError;

pub const MAX_CHUNK_BYTES: usize = 89 * 1024 * 1024;
pub const SINGLE_VAULT_FILENAME: &str = "vault.mwaune";
pub const ZSTD_LEVEL: i32 = 3;

const ALLOWED_TOP_ENTRIES: [&str; 4] =
    ["metadata.json", "books", "covers", "notes"];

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

pub fn split_payload_evenly(
    payload: &[u8],
    max_chunk_bytes: usize,
) -> Vec<(String, Vec<u8>)> {
    let ranges: Vec<(usize, usize)> =
        compute_chunk_ranges(payload.len(), max_chunk_bytes);

    if ranges.len() == 1 {
        let (start, end): (usize, usize) = ranges[0];
        return vec![(
            SINGLE_VAULT_FILENAME.to_string(),
            payload[start..end].to_vec(),
        )];
    }

    ranges
        .into_iter()
        .enumerate()
        .map(
            |(idx, (start, end)): (usize, (usize, usize))| -> (String, Vec<u8>) {
                let filename: String = format!("vault.part{:03}", idx + 1);
                (filename, payload[start..end].to_vec())
            },
        )
        .collect()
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

pub fn pack_library_tar_zstd(data_dir: &Path) -> Result<Vec<u8>, SyncError> {
    let mut files: Vec<PathBuf> = Vec::new();

    let metadata_file: PathBuf = data_dir.join("metadata.json");
    if metadata_file.is_file() {
        files.push(metadata_file);
    }

    let managed_dirs: [&str; 3] = ["books", "covers", "notes"];
    for subdir in managed_dirs {
        collect_sorted_files(&data_dir.join(subdir), &mut files)?;
    }

    let encoder: ZstdEncoder<'_, Vec<u8>> =
        ZstdEncoder::new(Vec::new(), ZSTD_LEVEL).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Archive(format!("Failed initializing zstd: {e}"))
            },
        )?;

    let mut tar_builder: Builder<ZstdEncoder<'_, Vec<u8>>> =
        Builder::new(encoder);

    for abs_path in files {
        let rel_path: &Path = abs_path.strip_prefix(data_dir).map_err(
            |e: std::path::StripPrefixError| -> SyncError {
                SyncError::Archive(format!("Path prefix error: {e}"))
            },
        )?;

        if !is_safe_library_rel_path(rel_path) {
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
                SyncError::Archive(format!("Failed finishing tar stream: {e}"))
            })?;

    encoder_finished
        .finish()
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Failed finishing zstd stream: {e}"))
        })
}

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

            std::io::Write::write_all(&mut out_file, &buf).map_err(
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
