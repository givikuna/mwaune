{
  description = "mwaune - local book and paper management platform";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    mk-script.url = "github:givikuna/nix-mkScript";
    naersk.url = "github:nix-community/naersk";
  };

  outputs =
    {
      self,
      nixpkgs,
      flake-utils,
      naersk,
      mk-script,
    }:
    let
      nixScripts = ./nix/scripts;

      perSystem = flake-utils.lib.eachDefaultSystem (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};

          nu = "${pkgs.nushell}/bin/nu --no-config-file";
          naersk' = pkgs.callPackage naersk { };
          mkScript = mk-script.lib.mkScript pkgs { };

          mwauneVersion = pkgs.lib.strings.trim (builtins.readFile ./.version);

          gstPlugins = with pkgs.gst_all_1; [
            gstreamer
            gst-plugins-base
            gst-plugins-good
            gst-plugins-bad
            gst-libav
          ];

          runtimeLibs =
            with pkgs;
            [
              xz
              gtk3
              webkitgtk_4_1
              libsoup_3
              glib
              gdk-pixbuf
              librsvg
              openssl
              dbus
              libxkbcommon
              cairo
              pango
              atk
            ]
            ++ pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux [
              pkgs.stdenv.cc.cc.lib
            ];

          desktopItem = pkgs.makeDesktopItem {
            name = "mwaune";
            desktopName = "mwaune";
            genericName = "Book & Paper Manager";
            comment = "Local TUI-inspired book and paper reader & library manager";
            exec = "mwaune %U";
            icon = "mwaune";
            terminal = false;
            categories = [
              "Office"
              "Literature"
              "Utility"
            ];
            mimeTypes = [
              "application/pdf"
              "application/epub+zip"
              "application/x-mobipocket-ebook"
            ];
          };

          frontend = pkgs.buildNpmPackage {
            pname = "mwaune-frontend";
            version = mwauneVersion;
            src = ./.;
            nodejs = pkgs.nodejs_latest;

            npmDepsHash = "sha256-ukLR0DJDiC1/aU6/xwuPOV+Op5NC+Jcia8GzIAh6IC8=";
            npmFlags = [ "--legacy-peer-deps" ];

            buildPhase = ''
              runHook preBuild
              ${nu} ${nixScripts}/frontend.nu build
              runHook postBuild
            '';

            installPhase = ''
              runHook preInstall
              ${nu} ${nixScripts}/frontend.nu install
              runHook postInstall
            '';
          };

          mwauneCli = pkgs.stdenv.mkDerivation {
            pname = "mwaune-cli";
            version = mwauneVersion;
            src = ./cli;

            nativeBuildInputs = with pkgs; [
              babashka
              clj-kondo
            ];

            doCheck = true;

            checkPhase = ''
              runHook preCheck
              ${nu} ${nixScripts}/cli.nu check
              runHook postCheck
            '';

            buildPhase = ''
              runHook preBuild
              ${nu} ${nixScripts}/cli.nu build
              runHook postBuild
            '';

            installPhase = ''
              runHook preInstall
              ${nu} ${nixScripts}/cli.nu install
              runHook postInstall
            '';
          };

          mwaunePkg = naersk'.buildPackage {
            pname = "mwaune";
            version = mwauneVersion;
            src = ./.;

            cargoBuildOptions =
              opts:
              opts
              ++ [
                "-p"
                "mwaune"
                "--features"
                "custom-protocol"
              ];

            nativeBuildInputs = with pkgs; [
              pkg-config
              gtk3
              webkitgtk_4_1
              libsoup_3
              glib
              gdk-pixbuf
              librsvg
            ];

            buildInputs =
              runtimeLibs
              ++ gstPlugins
              ++ (with pkgs; [
                gsettings-desktop-schemas
                glib-networking
              ]);

            preBuild = ''
              ${nu} ${nixScripts}/mwaune.nu pre-build \
                --frontend "${frontend}"
            '';

            postInstall = ''
              ${nu} ${nixScripts}/mwaune.nu post-install \
                --runtime-shell "${pkgs.runtimeShell}" \
                --desktop-item "${desktopItem}" \
                --git-bin-path "${pkgs.lib.makeBinPath [ pkgs.git ]}" \
                --xdg-data-dirs "${pkgs.gsettings-desktop-schemas}/share/gsettings-schemas/${pkgs.gsettings-desktop-schemas.name}:${pkgs.gtk3}/share/gsettings-schemas/${pkgs.gtk3.name}" \
                --gio-extra-modules "${pkgs.glib-networking}/lib/gio/modules" \
                --gst-plugin-path "${pkgs.lib.makeSearchPath "lib/gstreamer-1.0" gstPlugins}" \
                --ld-library-path "${pkgs.lib.makeLibraryPath runtimeLibs}" \
                --babashka-bin "${pkgs.babashka}/bin/bb" \
                --cli-script "${mwauneCli}/share/mwaune/mwaune-cli.clj" \
                --version "${mwauneVersion}"
            '';

            TAURI_SKIP_BUILD = "1";
            TAURI_WEBVIEW = "webkit2gtk";

            meta = with pkgs.lib; {
              description = "Local TUI-inspired book and paper management platform";
              homepage = "https://github.com/givikuna/mwaune";
              license = licenses.isc;
              mainProgram = "mwaune";
              platforms = platforms.linux;
            };
          };
        in
        {
          packages = {
            default = mwaunePkg;
            mwaune = mwaunePkg;
            inherit frontend;
            cli = mwauneCli;
          };

          apps.default = {
            type = "app";
            program = "${mwaunePkg}/bin/mwaune";
          };

          devShells.default = pkgs.mkShell {
            buildInputs =
              (with pkgs; [
                # rust
                rustc
                rust-analyzer
                cargo
                rustfmt
                clippy

                # node
                nodejs_latest
                pkg-config
                prettier
                javascript-typescript-langserver

                # clojure (cli)
                babashka
                clojure
                clojure-lsp
                clj-kondo
                cljfmt

                # nix / shell / scripting
                nixfmt
                nixd
                nushell
                ruby

                # gtk / portal runtime
                gsettings-desktop-schemas
                glib-networking
              ])
              ++ runtimeLibs
              ++ gstPlugins
              ++ [
                (mkScript "mwaune-dev" "scripts/dev.nu")
                (mkScript "mwaune-check" "scripts/check.nu")
                (mkScript "mwaune-cli-test" "scripts/cli-test.rb")
                (mkScript "mwaune-package-lock-hash" "scripts/package-lock-hash.sh")
              ];

            LD_LIBRARY_PATH = "${pkgs.lib.makeLibraryPath runtimeLibs}:/run/opengl-driver/lib";
            RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";

            shellHook = ''
              _mwaune_env="$(${nu} ${nixScripts}/dev-shell-hook.nu \
                --gsettings-schemas "${pkgs.gsettings-desktop-schemas}/share/gsettings-schemas/${pkgs.gsettings-desktop-schemas.name}" \
                --gtk3-schemas "${pkgs.gtk3}/share/gsettings-schemas/${pkgs.gtk3.name}" \
                --gio-modules "${pkgs.glib-networking}/lib/gio/modules")"
              eval "$_mwaune_env"
              unset _mwaune_env
            '';
          };
        }
      );
    in
    perSystem
    // {
      overlays.default = final: _prev: {
        mwaune = self.packages.${final.stdenv.hostPlatform.system}.default;
      };

      homeManagerModules = {
        default = import ./nix/hm-module.nix { inherit self; };
        mwaune = import ./nix/hm-module.nix { inherit self; };
      };

      nixosModules = {
        default = import ./nix/nixos-module.nix { inherit self; };
        mwaune = import ./nix/nixos-module.nix { inherit self; };
      };
    };
}
