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
      perSystem = flake-utils.lib.eachDefaultSystem (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};

          naersk' = pkgs.callPackage naersk { };
          mkScript = mk-script.lib.mkScript pkgs { };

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
            version = "0.1.0";
            src = ./.;
            nodejs = pkgs.nodejs_latest;

            npmDepsHash = "sha256-ukLR0DJDiC1/aU6/xwuPOV+Op5NC+Jcia8GzIAh6IC8=";
            npmFlags = [ "--legacy-peer-deps" ];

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

          mwaunePkg = naersk'.buildPackage {
            pname = "mwaune";
            version = "0.1.0";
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
              makeWrapper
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
              rm -rf dist
              cp -r --no-preserve=mode ${frontend}/dist ./dist
            '';

            postInstall = ''
              install -Dm644 ${desktopItem}/share/applications/mwaune.desktop \
                $out/share/applications/mwaune.desktop

              if [ -f src-tauri/icons/32x32.png ]; then
                install -Dm644 src-tauri/icons/32x32.png \
                  $out/share/icons/hicolor/32x32/apps/mwaune.png
              fi
              if [ -f src-tauri/icons/128x128.png ]; then
                install -Dm644 src-tauri/icons/128x128.png \
                  $out/share/icons/hicolor/128x128/apps/mwaune.png
              fi
              if [ -f "src-tauri/icons/128x128@2x.png" ]; then
                install -Dm644 "src-tauri/icons/128x128@2x.png" \
                  $out/share/icons/hicolor/256x256/apps/mwaune.png
              fi

              wrapProgram $out/bin/mwaune \
                --prefix PATH : "${pkgs.lib.makeBinPath [ pkgs.git pkgs.openssh ]}" \
                --prefix XDG_DATA_DIRS : "${pkgs.gsettings-desktop-schemas}/share/gsettings-schemas/${pkgs.gsettings-desktop-schemas.name}:${pkgs.gtk3}/share/gsettings-schemas/${pkgs.gtk3.name}" \
                --prefix GIO_EXTRA_MODULES : "${pkgs.glib-networking}/lib/gio/modules" \
                --prefix GST_PLUGIN_SYSTEM_PATH_1_0 : "${pkgs.lib.makeSearchPath "lib/gstreamer-1.0" gstPlugins}" \
                --prefix LD_LIBRARY_PATH : "${pkgs.lib.makeLibraryPath runtimeLibs}" \
                --set-default GTK_USE_PORTAL "1" \
                --set-default WEBKIT_DISABLE_DMABUF_RENDERER "1" \
                --set-default WEBKIT_DISABLE_COMPOSITING_MODE "1"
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

                # nix / shell
                nixfmt
                nixd
                nushell

                # gtk / portal runtimenix run nixpkgs#prefetch-npm-deps -- package-lock.json
                gsettings-desktop-schemas
                glib-networking
              ])
              ++ runtimeLibs
              ++ gstPlugins
              ++ [
                (mkScript "mwaune-dev" "scripts/dev.nu")
                (mkScript "mwaune-check" "scripts/check.nu")
                (mkScript "mwaune-package-lock-hash" "scripts/package-lock-hash.sh")
              ];

            LD_LIBRARY_PATH = "${pkgs.lib.makeLibraryPath runtimeLibs}:/run/opengl-driver/lib";
            RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";

            shellHook = ''
              export XDG_DATA_DIRS="${pkgs.gsettings-desktop-schemas}/share/gsettings-schemas/${pkgs.gsettings-desktop-schemas.name}:${pkgs.gtk3}/share/gsettings-schemas/${pkgs.gtk3.name}:$XDG_DATA_DIRS"
              export GIO_EXTRA_MODULES="${pkgs.glib-networking}/lib/gio/modules"
              export GTK_USE_PORTAL=1
              export WEBKIT_DISABLE_DMABUF_RENDERER=1
              export WEBKIT_DISABLE_COMPOSITING_MODE=1

              echo "HI!"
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
