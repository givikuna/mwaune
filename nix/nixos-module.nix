{ self }:
{
  config,
  lib,
  pkgs,
  ...
}:

let
  cfg = config.programs.mwaune;
  shared = import ./options.nix { inherit lib; };

  configJson = pkgs.writeText "mwaune-config.json" (builtins.toJSON (shared.mkConfigAttrs cfg));
in
{
  options.programs.mwaune = {
    enable = lib.mkEnableOption "mwaune local book and paper manager";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "inputs.mwaune.packages.\${pkgs.stdenv.hostPlatform.system}.default";
      description = "The mwaune package to install system-wide.";
    };

    manageSystemConfig = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = ''
        Symlink config.json into dataDir via systemd-tmpfiles and export
        MWAUNE_DATA_DIR globally. Useful for a shared or mounted library path
        such as /mnt/gdrive/mwaune. For per-user ~/.mwaune libraries, use the
        Home Manager module instead.
      '';
    };

    user = lib.mkOption {
      type = lib.types.str;
      default = "root";
      description = "Owner for the tmpfiles-created dataDir when manageSystemConfig is enabled.";
    };

    group = lib.mkOption {
      type = lib.types.str;
      default = "users";
      description = "Group for the tmpfiles-created dataDir when manageSystemConfig is enabled.";
    };
  }
  // shared.mkSettingsOptions { defaultDataDir = "/var/lib/mwaune"; };

  config = lib.mkIf cfg.enable {
    environment.systemPackages = [ cfg.package ];

    environment.sessionVariables = lib.mkIf cfg.manageSystemConfig {
      MWAUNE_DATA_DIR = cfg.dataDir;
    };

    systemd.tmpfiles.rules = lib.mkIf cfg.manageSystemConfig [
      "d ${cfg.dataDir} 0750 ${cfg.user} ${cfg.group} -"
      "L+ ${cfg.dataDir}/config.json - - - - ${configJson}"
    ];
  };
}
