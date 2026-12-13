# mwaune

Local, book and paper library app for PDF, EPUB, and MOBI repositories.

This is open source and GPLv3.0 licensed.
As such, you may take, modify, and distribute this code as long as you maintain this license.

You can also feel free to contribute to this or open issues regarding things that you want fixed or added.

## Installing with Nix Flakes

### Imperative

Run without installing:

```bash
nix run github:givikuna/mwaune
```

Install into your user Nix profile:

```bash
nix profile install github:givikuna/mwaune
```

Update or remove it later:

```bash
nix profile upgrade mwaune
nix profile remove mwaune
```

### Declarative

Add `mwaune` to your `flake.nix` inputs:

```nix
{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    home-manager.url = "github:nix-community/home-manager";
    mwaune.url = "github:givikuna/mwaune";
  };

  outputs = { self, nixpkgs, home-manager, mwaune, ... }: {
    # Home Manager (recommended)
    homeConfigurations."you@host" = home-manager.lib.homeManagerConfiguration {
      pkgs = nixpkgs.legacyPackages.x86_64-linux;
      modules = [
        mwaune.homeManagerModules.default
        ./home.nix
      ];
    };

    # NixOS module
    nixosConfigurations.host = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        mwaune.nixosModules.default
        ./configuration.nix
      ];
    };
  };
}
```

If you only want the package without a module, apply `mwaune.overlays.default` and add `pkgs.mwaune` to `home.packages` or `environment.systemPackages`.

---

## Nix Module

The Home Manager and NixOS modules install `mwaune`, export `MWAUNE_DATA_DIR`, and symlink a declarative `config.json` into your library directory.

- Nix manages only `config.json` (theme, genres, types, defaults, remotes, and secondary libraries). When `config.json` is a symlink, those settings are locked read-only in the GUI.
- The app manages everything else (`metadata.json`, `books/`, `covers/`, `notes/`).
- On Home Manager, `manageConfig` defaults to `true` and `dataDir` defaults to `~/.mwaune` (created automatically on switch).
- On NixOS, `manageSystemConfig` defaults to `false` and `dataDir` defaults to `/var/lib/mwaune`. Set `manageSystemConfig = true;` (plus `user` and `group`) if you want NixOS to symlink `config.json` for a shared or mounted directory.

### Docs

For an in-depth explanation go to <a href="./docs/options.md">./docs/options.md</a>

### Example Config (Home Manager)

```nix
{
  programs.mwaune = {
    enable = true;
    dataDir = "/home/you/.mwaune"; # or a mounted path like /mnt/gdrive/mwaune
    theme = "gruvbox"; # gruvbox | adwaita | catppuccin-{latte,frappe,macchiato,mocha} | nordic | tokyo-night

    customGenres = [
      "distributed-systems"
      "philosophy"
    ];
    customTypes = [
      "thesis"
      "manual"
    ];

    calmModeDefault = false;
    autoExtractMetadata = true;

    # Optional: primary library Git backup (encrypted)
    gitRemote = {
      provider = "github"; # github | gitlab | codeberg
      url = "git@github.com:you/mwaune-vault.git";
      encrypted = true;
      # Runtime secret path (e.g. sops-nix or agenix).
      # Leave null to set the password in the GUI (stored in your OS keyring).
      passwordFile = "/run/secrets/mwaune_password";
    };

    # optional
    libraries = {
      open-books = {
        name = "Open Books";
        # Omit localPath to let mwaune manage it under ~/.local/share/mwaune/libraries/open-books
        gitRemote = {
          provider = "github";
          url = "[https://github.com/you/mwaune-open-books.git](https://github.com/you/mwaune-open-books.git)";
          encrypted = false;
          # autoPull defaults to true for unencrypted secondary repos
        };
      };

      drive-archive = {
        name = "Drive Archive";
        localPath = "/mnt/gdrive/mwaune-archive";
      };
    };
  };
}
```

---

## Libraries

Every library is a self-contained folder:

```text
<library>/
├── config.json      # declarative (Nix symlink on primary library)
├── metadata.json    # book index, reading progress, per-PDF dark mode
├── books/           # <blake3-id>.{pdf,epub,mobi}
├── covers/          # <blake3-id>.<ext>
└── notes/           # <blake3-id>.json
```

- You have one **primary library** (`dataDir`) and any number of **secondary libraries** (local/mounted folders or external Git repositories).
- Any folder with this layout can be opened directly as a library.
- The GUI merges all configured libraries into an **All** view with library badges, and lets you filter down to a single library using the top library bar or `[` / `]`.

---

## Git Sync

`mwaune` supports backing up and pulling libraries via **GitHub**, **GitLab**, and **Codeberg**:

- **Vault format:** On push (`Shift+S` -> **Save & Push**), `mwaune` compresses `metadata.json`, `books/`, `covers/`, and `notes/` (excluding `config.json`) with `tar` + `zstd`, optionally encrypts the archive with **AES-256-GCM** (key derived via **Argon2id**), and splits archives over ~89 MiB evenly into chunks (`vault.part001`, etc.) with a BLAKE3-verified `vault.manifest.json`.
- **Branch & PR workflow:** Each push creates a new timestamped branch (`mwaune/sync-...`) and gives you the compare/PR URL to review and merge yourself.
- **Credentials:** Pushing uses your system's existing Git credentials (SSH key or credential helper). Encryption passwords come from `passwordFile` in Nix or your OS keyring (editable in the GUI even when `config.json` is Nix-managed).
- **Auto-pull:** Unencrypted secondary Git repos automatically check for new commits on startup and every 5 minutes, pulling updates when the remote HEAD changes. Both compressed vaults and plain-folder `mwaune` repos are supported on pull.
