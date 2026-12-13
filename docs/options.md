# Nix Module Configuration

## Option Reference

All options live under `programs.mwaune`.

### Core & System Options

#### `programs.mwaune.enable`

- **Type:** `boolean`
- **Default:** `false`
- **Description:** Enables `mwaune` and installs `programs.mwaune.package` into `environment.systemPackages`.

#### `programs.mwaune.package`

- **Type:** `package`
- **Default:** `inputs.mwaune.packages.${pkgs.stdenv.hostPlatform.system}.default`
- **Description:** The `mwaune` package derivation to install system-wide.

#### `programs.mwaune.manageSystemConfig`

- **Type:** `boolean`
- **Default:** `false`
- **Description:** Symlinks a declaratively generated `config.json` into `dataDir` via `systemd-tmpfiles` and sets `MWAUNE_DATA_DIR` globally in `environment.sessionVariables`. Must be `true` for any of the library, theme, or sync options below to take effect.

#### `programs.mwaune.user`

- **Type:** `string`
- **Default:** `"root"`
- **Description:** Owner applied to `dataDir` by `systemd-tmpfiles` when `manageSystemConfig = true`.

#### `programs.mwaune.group`

- **Type:** `string`
- **Default:** `"users"`
- **Description:** Group applied to `dataDir` by `systemd-tmpfiles` when `manageSystemConfig = true`.

---

### Library & UI Options

_(Applied to `config.json` when `manageSystemConfig = true`.)_

#### `programs.mwaune.dataDir`

- **Type:** `string`
- **Default:** `"/var/lib/mwaune"`
- **Example:** `"/mnt/gdrive/mwaune"`
- **JSON key:** `data_dir`
- **Description:** Absolute path to the primary `mwaune` library directory (`metadata.json`, `books/`, `covers/`, `notes/`, and `config.json`). Also exported as `MWAUNE_DATA_DIR`.

#### `programs.mwaune.theme`

- **Type:** `enum`
- **Allowed values:**
    - `"gruvbox"`
    - `"adwaita"`
    - `"catppuccin-latte"`
    - `"catppuccin-frappe"`
    - `"catppuccin-macchiato"`
    - `"catppuccin-mocha"`
    - `"nordic"`
    - `"tokyo-night"`
- **Default:** `"gruvbox"`
- **JSON key:** `theme`
- **Description:** Color theme for the GUI and themed PDF dark mode.

#### `programs.mwaune.customGenres`

- **Type:** `list of string`
- **Default:** `[ ]`
- **Example:** `[ "distributed-systems" "philosophy" ]`
- **JSON key:** `custom_genres`
- **Description:** Declarative custom genres shown in filters and book creation/editing modals across the library.

#### `programs.mwaune.customTypes`

- **Type:** `list of string`
- **Default:** `[ ]`
- **Example:** `[ "thesis" "manual" "zine" ]`
- **JSON key:** `custom_types`
- **Description:** Declarative custom item types available in addition to the built-in `"book"`, `"paper"`, and `"academic-paper"` types.

#### `programs.mwaune.calmModeDefault`

- **Type:** `boolean`
- **Default:** `false`
- **JSON key:** `calm_mode_default`
- **Description:** Opens PDFs in themed Calm Mode by default when enabled.

#### `programs.mwaune.autoExtractMetadata`

- **Type:** `boolean`
- **Default:** `false`
- **JSON key:** `auto_extract_metadata`
- **Description:** Opt-in automatic metadata extraction (title, authors, year, and page count) when uploading new PDF, EPUB, or MOBI files.

---

### Primary Git Sync Options

#### `programs.mwaune.gitRemote`

- **Type:** `null or submodule`
- **Default:** `null`
- **JSON key:** `git_remote`
- **Description:** Optional Git repository remote for backing up and syncing the primary library. When non-null, configure the submodule options below:

#### `programs.mwaune.gitRemote.provider`

- **Type:** `enum` — `"github"`, `"gitlab"`, or `"codeberg"`
- **Default:** `"github"`
- **JSON key:** `provider`
- **Description:** Git hosting provider used for library backups and pull/merge request URL generation.

#### `programs.mwaune.gitRemote.url`

- **Type:** `string` _(required when `gitRemote` is set)_
- **Example:** `"https://github.com/user/mwaune-vault.git"`
- **JSON key:** `url`
- **Description:** Remote Git repository URL (HTTPS or SSH).

#### `programs.mwaune.gitRemote.encrypted`

- **Type:** `boolean`
- **Default:** `true`
- **JSON key:** `encrypted`
- **Description:** Encrypts the compressed `.tar.zst` library archive using AES-256-GCM (with Argon2id key derivation) before splitting and pushing to Git.

#### `programs.mwaune.gitRemote.passwordFile`

- **Type:** `null or string`
- **Default:** `null`
- **Example:** `"/run/secrets/mwaune_password"`
- **JSON key:** `password_file`
- **Description:** Runtime path to a file containing the vault encryption password (for example, provisioned by `sops-nix`, `agenix`, or `ynternals`). Never put plaintext passwords directly in your Nix configuration. If `null` while `encrypted = true`, `mwaune` falls back to the OS keyring (`mwaune-git-sync`).

---

### Secondary Libraries Options

#### `programs.mwaune.libraries`

- **Type:** `attribute set of submodules`
- **Default:** `{ }`
- **JSON key:** `libraries` _(serialized as a JSON array)_
- **Description:** Additional libraries managed alongside the primary library. Each attribute key `<name>` defines a secondary library entry:

#### `programs.mwaune.libraries.<name>.id`

- **Type:** `string`
- **Default:** `"<name>"` _(the attribute name)_
- **JSON key:** `id`
- **Description:** Unique identifier for this secondary library.

#### `programs.mwaune.libraries.<name>.name`

- **Type:** `string`
- **Default:** `"<name>"` _(the attribute name)_
- **JSON key:** `name`
- **Description:** Display name for this secondary library.

#### `programs.mwaune.libraries.<name
