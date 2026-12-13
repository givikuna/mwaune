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

  homeDir = lib.removeSuffix "/" config.home.homeDirectory;
  defaultDataDir = "${homeDir}/.mwaune";

  stripTrailingSlashes =
    path:
    let
      stripped = lib.removeSuffix "/" path;
    in
    if path == "/" || stripped == path then path else stripTrailingSlashes stripped;

  rawDataDir = stripTrailingSlashes cfg.dataDir;

  resolvedDataDir =
    if rawDataDir == "~" then
      homeDir
    else if lib.hasPrefix "~/" rawDataDir then
      "${homeDir}/${lib.removePrefix "~/" rawDataDir}"
    else if lib.hasPrefix "/" rawDataDir then
      rawDataDir
    else
      "${homeDir}/${rawDataDir}";

  isUnderHome = lib.hasPrefix "${homeDir}/" resolvedDataDir;
  relDataDir = lib.removePrefix "${homeDir}/" resolvedDataDir;

  configJson = pkgs.writeText "mwaune-config.json" (
    builtins.toJSON (shared.mkConfigAttrs (cfg // { dataDir = resolvedDataDir; }))
  );

  wrappedPackage = pkgs.symlinkJoin {
    name = "${cfg.package.pname or "mwaune"}-configured-${cfg.package.version or "0.1.0"}";
    paths = [ cfg.package ];
    nativeBuildInputs = [ pkgs.makeWrapper ];
    postBuild = ''
      rm -f $out/bin/mwaune
      makeWrapper ${cfg.package}/bin/mwaune $out/bin/mwaune \
        --set-default MWAUNE_DATA_DIR "${resolvedDataDir}"
    '';
  };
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
    home.packages = [ wrappedPackage ];

    home.sessionVariables = {
      MWAUNE_DATA_DIR = resolvedDataDir;
    };

    home.file = lib.mkIf (cfg.manageConfig && isUnderHome) {
      "${relDataDir}/config.json".source = configJson;
    };

    home.activation = lib.mkIf (cfg.manageConfig && !isUnderHome) {
      mwauneExternalConfig = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
        if run mkdir -p "${resolvedDataDir}" 2>/dev/null; then
          run ln -sfn "${configJson}" "${resolvedDataDir}/config.json"
        else
          echo "[mwaune] warning: unable to create ${resolvedDataDir} (is the drive mounted?); skipping config.json symlink"
        fi
      '';
    };
  };
}
