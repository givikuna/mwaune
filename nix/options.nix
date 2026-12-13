{ lib }:

let
  inherit (lib) mkOption types;

  gitRemoteSubmodule = types.submodule {
    options = {
      provider = mkOption {
        type = types.enum [
          "github"
          "gitlab"
          "codeberg"
        ];
        default = "github";
        description = "Git hosting provider for encrypted library backups.";
      };

      url = mkOption {
        type = types.str;
        example = "https://github.com/user/mwaune-vault.git";
        description = "Remote Git repository URL.";
      };

      encrypted = mkOption {
        type = types.bool;
        default = true;
        description = "Encrypt compressed archive with AES-256 before pushing.";
      };

      passwordFile = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "/run/secrets/mwaune_password";
        description = "Runtime path to a file containing the encryption password (e.g. ynternals or sops-nix or agenix). Never pass plaintext passwords.";
      };

      autoPull = mkOption {
        type = types.nullOr types.bool;
        default = null;
        description = ''
          Automatically pull updates from this Git remote when new commits appear.
          When null, defaults to true for unencrypted secondary libraries and false otherwise.
        '';
      };
    };
  };

  secondaryLibrarySubmodule = types.submodule (
    { name, ... }:
    {
      options = {
        id = mkOption {
          type = types.str;
          default = name;
          description = "Unique identifier for this secondary library.";
        };

        name = mkOption {
          type = types.str;
          default = name;
          description = "Display name for this secondary library.";
        };

        localPath = mkOption {
          type = types.nullOr types.str;
          default = null;
          description = ''
            Local directory where this library is stored or pulled.
            When null, mwaune manages it automatically under ~/.local/share/mwaune/libraries/<id>.
          '';
        };

        gitRemote = mkOption {
          type = types.nullOr gitRemoteSubmodule;
          default = null;
          description = "Optional Git remote backing this secondary library.";
        };
      };
    }
  );

  serializeGitRemote =
    remote:
    if remote == null then
      null
    else
      {
        provider = remote.provider;
        url = remote.url;
        encrypted = remote.encrypted;
        password_file = remote.passwordFile;
        auto_pull = remote.autoPull;
      };
in
{
  mkSettingsOptions =
    { defaultDataDir }:
    {
      dataDir = mkOption {
        type = types.str;
        default = defaultDataDir;
        example = "/mnt/gdrive/mwaune";
        description = "Absolute path to the mwaune library directory.";
      };

      theme = mkOption {
        type = types.enum [
          "gruvbox"
          "adwaita"
          "catppuccin-latte"
          "catppuccin-frappe"
          "catppuccin-macchiato"
          "catppuccin-mocha"
          "nordic"
          "tokyo-night"
        ];
        default = "gruvbox";
        description = "GUI color theme.";
      };

      customGenres = mkOption {
        type = types.listOf types.str;
        default = [ ];
        example = [
          "distributed-systems"
          "philosophy"
        ];
        description = "Declarative custom genres available across the library.";
      };

      customTypes = mkOption {
        type = types.listOf types.str;
        default = [ ];
        example = [
          "thesis"
          "manual"
          "zine"
        ];
        description = "Declarative custom item types beyond book, paper, and academic-paper.";
      };

      calmModeDefault = mkOption {
        type = types.bool;
        default = false;
        description = "Open PDFs in themed Calm Mode by default.";
      };

      autoExtractMetadata = mkOption {
        type = types.bool;
        default = false;
        description = "Opt-in automatic metadata extraction when uploading files.";
      };

      gitRemote = mkOption {
        type = types.nullOr gitRemoteSubmodule;
        default = null;
        description = "Optional Git repository remote for the primary library.";
      };

      libraries = mkOption {
        type = types.attrsOf secondaryLibrarySubmodule;
        default = { };
        description = "Additional libraries managed alongside the primary library.";
      };
    };

  mkConfigAttrs = cfg: {
    theme = cfg.theme;
    custom_genres = cfg.customGenres;
    custom_types = cfg.customTypes;
    calm_mode_default = cfg.calmModeDefault;
    auto_extract_metadata = cfg.autoExtractMetadata;
    data_dir = cfg.dataDir;
    git_remote = serializeGitRemote cfg.gitRemote;
    libraries = lib.mapAttrsToList (_key: libCfg: {
      id = libCfg.id;
      name = libCfg.name;
      local_path = libCfg.localPath;
      git_remote = serializeGitRemote libCfg.gitRemote;
    }) cfg.libraries;
  };
}
