#!/usr/bin/env nu

def resolve-dev-args [
    flag_dir: string,
    env_dir: string,
    rest_args: list<string>,
]: nothing -> record<data_dir: string, tauri_args: list<string>> {
    if not ($flag_dir | is-empty) {
        return { data_dir: $flag_dir, tauri_args: $rest_args }
    }

    let has_positional_dir: bool = (
        ($env_dir | is-empty)
        and (not ($rest_args | is-empty))
        and (not (($rest_args | first) | str starts-with "-"))
    )

    if $has_positional_dir {
        let dir: string = ($rest_args | first)
        let remaining: list<string> = ($rest_args | skip 1)
        { data_dir: $dir, tauri_args: $remaining }
    } else {
        { data_dir: $env_dir, tauri_args: $rest_args }
    }
}

def ensure-index-html []: nothing -> nothing {
    let root_exists: bool = ("index.html" | path exists)
    let src_exists: bool = ("src/index.html" | path exists)

    if (not $root_exists) and $src_exists {
        print "[dev] moving src/index.html -> ./index.html"
        mv src/index.html index.html
    }
}

def ensure-node-modules []: nothing -> nothing {
    let exists: bool = ("node_modules" | path exists)
    if not $exists {
        print "[dev] node_modules missing, running npm install..."
        ^npm install
    }
}

def is-port-available [
    host: string,
    port: int,
]: nothing -> bool {
    let probe_script: string = 'const net = require("net"); const srv = net.createServer(); srv.once("error", () => process.exit(1)); srv.once("listening", () => srv.close(() => process.exit(0))); srv.listen(Number(process.env.PROBE_PORT), process.env.PROBE_HOST);'
    let port_str: string = ($port | into string)

    let result: record<stdout: string, stderr: string, exit_code: int> = (
        with-env { PROBE_HOST: $host, PROBE_PORT: $port_str } {
            ^node -e $probe_script | complete
        }
    )

    $result.exit_code == 0
}

def run-tauri-dev [
    tauri_args: list<string>,
]: nothing -> nothing {
    if ($tauri_args | is-empty) {
        ^npm run tauri:dev
    } else {
        ^npm run tauri:dev -- ...$tauri_args
    }
}

def main [
    --dir (-d): string = ""
    ...args: string
]: nothing -> nothing {
    let host: string = "127.0.0.1"
    let port: int = 5173

    ensure-index-html
    ensure-node-modules

    let port_free: bool = (is-port-available $host $port)
    if not $port_free {
        print --stderr $"[dev] error: ($host):($port) is already in use. Stop the process holding port ($port) first."
        exit 1
    }

    let env_dir: string = ($env.MWAUNE_DATA_DIR? | default "")
    let resolved: record<data_dir: string, tauri_args: list<string>> = (
        resolve-dev-args $dir $env_dir $args
    )

    if not ($resolved.data_dir | is-empty) {
        print $"[dev] using library dir: ($resolved.data_dir)"
        with-env { MWAUNE_DATA_DIR: $resolved.data_dir } {
            run-tauri-dev $resolved.tauri_args
        }
    } else {
        run-tauri-dev $resolved.tauri_args
    }
}
