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

  homeDir = config.home.homeDirectory;
  defaultDataDir = "${homeDir}/.mwaune";
  isUnderHome = lib.hasPrefix "${homeDir}/" cfg.dataDir;
  relDataDir = lib.removePrefix "${homeDir}/" cfg.dataDir;

  configJson = pkgs.writeText "mwaune-config.json" (builtins.toJSON (shared.mkConfigAttrs cfg));
in
{
  options.programs.mwaune = {
    enable = lib.mkEnableOption "mwaune local book and paper manager";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "inputs.mwaune.packages.\${pkgs.stdenv.hostPlatform.system}.default";
      description = "The mwaune package to install.";
    };

    manageConfig = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Symlink a declarative config.json into dataDir.";
    };
  }
  // shared.mkSettingsOptions { inherit defaultDataDir; };

  config = lib.mkIf cfg.enable {
    home.packages = [ cfg.package ];

    home.sessionVariables = {
      MWAUNE_DATA_DIR = cfg.dataDir;
    };

    home.file = lib.mkIf (cfg.manageConfig && isUnderHome) {
      "${relDataDir}/config.json".source = configJson;
    };

    home.activation = lib.mkIf (cfg.manageConfig && !isUnderHome) {
      mwauneExternalConfig = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
        if [ -d "${dirOf cfg.dataDir}" ]; then
          run mkdir -p "${cfg.dataDir}"
          run ln -sfn "${configJson}" "${cfg.dataDir}/config.json"
        else
          echo "[mwaune] warning: parent directory of ${cfg.dataDir} is not mounted; skipping config.json symlink"
        fi
      '';
    };
  };
}
