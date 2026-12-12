{
  description = "mwaune - book mgmt soft";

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
    flake-utils.lib.eachDefaultSystem (
      system:
      let
        pkgs = nixpkgs.legacyPackages.${system};

        naersk' = pkgs.callPackage naersk { };
        mkScript = mk-script.lib.mkScript pkgs { };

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
          ++ pkgs.lib.optionals pkgs.stdenv.isLinux [
            pkgs.stdenv.cc.cc.lib
          ];

        frontend = pkgs.buildNpmPackage {
          pname = "mwaune-frontend";
          version = "0.1.0";
          src = ./.;
          nodejs = pkgs.nodejs_latest;

          npmDepsHash = pkgs.lib.fakeHash;

          buildPhase = ''
            runHook preBuild
            npm run build
            runHook postBuild
          '';

          installPhase = ''
            runHook preInstall
            mkdir -p $out
            cp -r dist $out/dist
            runHook postInstall
          '';
        };

        tauriApp = naersk'.buildPackage {
          src = ./.;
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
            (with pkgs; [
              openssl
              dbus
              atk
              gtk3
              glib
              cairo
              pango
              gdk-pixbuf
              webkitgtk_4_1
              librsvg
              libxkbcommon
            ])
            ++ (with pkgs.gst_all_1; [
              gstreamer
              gst-plugins-base # appsink/appsrc
              gst-plugins-good
              gst-plugins-bad
              gst-libav
            ]);

          preBuild = ''
            rm -rf dist
            cp -r --no-preserve=mode ${frontend}/dist ./dist
          '';

          TAURI_SKIP_BUILD = "1";
          TAURI_WEBVIEW = "webkit2gtk";
        };
      in
      {
        packages = {
          default = tauriApp;
          inherit frontend;
        };
        apps.default = {
          type = "app";
          program = "${tauriApp}/bin/app";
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

              # nix / shell
              nixfmt
              nixd
              nushell

              # gtk dialogs
              gsettings-desktop-schemas
              glib-networking
            ])
            ++ runtimeLibs
            ++ [
              (mkScript "mwaune-dev" "scripts/dev.nu")
              (mkScript "mwaune-check" "scripts/check.nu")
            ]
            ++ (with pkgs.gst_all_1; [
              gstreamer
              gst-plugins-base # appsink/appsrc
              gst-plugins-good
              gst-plugins-bad
              gst-libav
            ]);

          LD_LIBRARY_PATH = "${pkgs.lib.makeLibraryPath runtimeLibs}:/run/opengl-driver/lib";
          RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";

          shellHook = ''
            export XDG_DATA_DIRS="${pkgs.gsettings-desktop-schemas}/share/gsettings-schemas/${pkgs.gsettings-desktop-schemas.name}:${pkgs.gtk3}/share/gsettings-schemas/${pkgs.gtk3.name}:$XDG_DATA_DIRS"
            export GIO_EXTRA_MODULES="${pkgs.glib-networking}/lib/gio/modules"
            export WEBKIT_DISABLE_DMABUF_RENDERER=1
            export WEBKIT_DISABLE_COMPOSITING_MODE=1

            echo "HI!"
          '';
        };
      }
    );
}
