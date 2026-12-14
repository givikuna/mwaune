#!/usr/bin/env nu

use ./wrapper.nu [make-wrapper]

def main []: nothing -> nothing {
    print --stderr "Usage: hm.nu <wrap-package|external-config>"
    exit 1
}

def "main wrap-package" [
    --runtime-shell: string,
    --package-bin: string,
    --data-dir: string,
]: nothing -> nothing {
    let target_wrapper: string = ($env.out | path join "bin" "mwaune")
    ^rm -f $target_wrapper

    (make-wrapper
        $runtime_shell
        $package_bin
        $target_wrapper
        --set-defaults [
            { var: "MWAUNE_DATA_DIR", value: $data_dir }
        ]
    )
}

def run-hm-cmd [
    cmd: string,
    args: list<string>,
]: nothing -> bool {
    let is_dry_run: bool = (not (($env.DRY_RUN? | default "") | is-empty))
    let is_verbose: bool = (not (($env.VERBOSE? | default "") | is-empty))

    if $is_dry_run or $is_verbose {
        print $"($cmd) ($args | str join ' ')"
    }

    if $is_dry_run {
        return true
    }

    let result: record<stdout: string, stderr: string, exit_code: int> = (
        ^$cmd ...$args | complete
    )
    $result.exit_code == 0
}

def "main external-config" [
    --data-dir: string,
    --config-json: string,
]: nothing -> nothing {
    let created: bool = (run-hm-cmd "mkdir" ["-p" $data_dir])
    if $created {
        let link_path: string = ($data_dir | path join "config.json")
        let linked: bool = (run-hm-cmd "ln" ["-sfn" $config_json $link_path])
        if not $linked {
            print --stderr $"[mwaune] error: failed to symlink ($link_path)"
            exit 1
        }
    } else {
        print $"[mwaune] warning: unable to create ($data_dir) (is the drive mounted?); skipping config.json symlink"
    }
}
