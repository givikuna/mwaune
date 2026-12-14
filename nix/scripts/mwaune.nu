#!/usr/bin/env nu

use ./wrapper.nu [make-wrapper wrap-program]

def main []: nothing -> nothing {
    print --stderr "Usage: mwaune.nu <pre-build|post-install>"
    exit 1
}

def "main pre-build" [
    --frontend: string,
]: nothing -> nothing {
    if ("dist" | path exists) {
        rm -rf dist
    }
    ^cp -r --no-preserve=mode ($frontend | path join "dist") ./dist
}

def "main post-install" [
    --runtime-shell: string,
    --desktop-item: string,
    --git-bin-path: string,
    --xdg-data-dirs: string,
    --gio-extra-modules: string,
    --gst-plugin-path: string,
    --ld-library-path: string,
    --babashka-bin: string,
    --cli-script: string,
    --version: string,
]: nothing -> nothing {
    let out: string = $env.out

    ^install -Dm644 ($desktop_item | path join "share" "applications" "mwaune.desktop") ($out | path join "share" "applications" "mwaune.desktop")

    let icons: list<record<src: string, size: string>> = [
        { src: "src-tauri/icons/32x32.png",      size: "32x32" }
        { src: "src-tauri/icons/128x128.png",    size: "128x128" }
        { src: "src-tauri/icons/128x128@2x.png", size: "256x256" }
    ]

    for icon in $icons {
        if ($icon.src | path exists) and (($icon.src | path type) == "file") {
            let dest: string = ($out | path join "share" "icons" "hicolor" $icon.size "apps" "mwaune.png")
            ^install -Dm644 $icon.src $dest
        }
    }

    let libexec_dir: string = ($out | path join "libexec")
    let gui_bin: string = ($libexec_dir | path join "mwaune-gui")
    let cli_bin: string = ($out | path join "bin" "mwaune")

    mkdir $libexec_dir
    mv $cli_bin $gui_bin

    (wrap-program
        $runtime_shell
        $gui_bin
        --prefixes [
            { var: "PATH",                       sep: ":", value: $git_bin_path }
            { var: "XDG_DATA_DIRS",              sep: ":", value: $xdg_data_dirs }
            { var: "GIO_EXTRA_MODULES",          sep: ":", value: $gio_extra_modules }
            { var: "GST_PLUGIN_SYSTEM_PATH_1_0", sep: ":", value: $gst_plugin_path }
            { var: "LD_LIBRARY_PATH",            sep: ":", value: $ld_library_path }
        ]
        --set-defaults [
            { var: "GTK_USE_PORTAL",                  value: "1" }
            { var: "WEBKIT_DISABLE_DMABUF_RENDERER",  value: "1" }
            { var: "WEBKIT_DISABLE_COMPOSITING_MODE", value: "1" }
        ]
    )

    (make-wrapper
        $runtime_shell
        $babashka_bin
        $cli_bin
        --flags [$cli_script]
        --sets [
            { var: "MWAUNE_GUI_BIN", value: $gui_bin }
            { var: "MWAUNE_VERSION", value: $version }
        ]
    )
}
