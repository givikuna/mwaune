# Git Vault Sync (v3)

## Repository Layout

```text
<git-repo>/
├── vault.manifest.json       # Root header (format version, wrapped DEK, tree checksum)
├── tree.enc                  # Index mapping logical entries -> object IDs (or tree.json if unencrypted)
└── objects/
    ├── 0a/
    │   └── 0a1b2c...enc      # Single-chunk object (fanout by first 2 hex chars of object_id)
    └── f4/
        ├── f49e8d...part001.enc
        └── f49e8d...part002.enc
```
