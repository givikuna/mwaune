#!/usr/bin/env nu

use ./wrapper.nu [shell-quote]

def main [
    --gsettings-schemas: string,
    --gtk3-schemas: string,
    --gio-modules: string,
]: nothing -> nothing {
    let existing_xdg: string = ($env.XDG_DATA_DIRS? | default "")
    let xdg_parts: list<string> = (
        [$gsettings_schemas $gtk3_schemas]
        | append (if ($existing_xdg | is-empty) { [] } else { [$existing_xdg] })
    )
    let xdg_data_dirs: string = ($xdg_parts | str join ":")

    let exports: list<record<var: string, value: string>> = [
        { var: "XDG_DATA_DIRS",                   value: $xdg_data_dirs }
        { var: "GIO_EXTRA_MODULES",               value: $gio_modules }
        { var: "GTK_USE_PORTAL",                  value: "1" }
        { var: "WEBKIT_DISABLE_DMABUF_RENDERER",  value: "1" }
        { var: "WEBKIT_DISABLE_COMPOSITING_MODE", value: "1" }
    ]

    let lines: list<string> = (
        $exports
        | each {|entry|
            $"export ($entry.var)=(shell-quote $entry.value)"
        }
    )

    print ($lines | str join (char newline))
    print --stderr "HI!"
}
