#!/usr/bin/env nu

def build-steps [
    run_lint: bool,
    run_build: bool,
]: nothing -> list<record<label: string, cwd: string, cmd: string, args: list<string>>> {
    let base_steps: list<record<label: string, cwd: string, cmd: string, args: list<string>>> = [
        { label: "TypeScript typecheck", cwd: ".",   cmd: "npx",   args: ["tsc", "--noEmit"] }
        { label: "Vite frontend build",  cwd: ".",   cmd: "npm",   args: ["run", "build"] }
        { label: "Rust cargo check",     cwd: ".",   cmd: "cargo", args: ["check", "--manifest-path", "src-tauri/Cargo.toml"] }
        { label: "Clojure CLI tests",    cwd: "cli", cmd: "bb",    args: ["test"] }
    ]

    let lint_steps: list<record<label: string, cwd: string, cmd: string, args: list<string>>> = if $run_lint {
        [
            { label: "ESLint",             cwd: ".",   cmd: "npm",   args: ["run", "lint"] }
            { label: "Cargo clippy",       cwd: ".",   cmd: "cargo", args: ["clippy", "--manifest-path", "src-tauri/Cargo.toml"] }
            { label: "Clojure clj-kondo",  cwd: "cli", cmd: "bb",    args: ["lint"] }
            { label: "Clojure cljfmt",     cwd: "cli", cmd: "bb",    args: ["fmt-check"] }
        ]
    } else {
        []
    }

    let build_steps: list<record<label: string, cwd: string, cmd: string, args: list<string>>> = if $run_build {
        [
            { label: "Tauri release build", cwd: ".", cmd: "npm", args: ["run", "tauri:build"] }
        ]
    } else {
        []
    }

    [...$base_steps, ...$lint_steps, ...$build_steps]
}

def ensure-node-modules []: nothing -> nothing {
    let exists: bool = ("node_modules" | path exists)
    if not $exists {
        print "[check] node_modules missing, running npm install..."
        ^npm install
    }
}

def run-step [
    step: record<label: string, cwd: string, cmd: string, args: list<string>>,
]: nothing -> nothing {
    print $"[check] ($step.label)..."
    let bin: string = $step.cmd
    let cmd_args: list<string> = $step.args
    cd $step.cwd
    ^$bin ...$cmd_args
}

def main [
    --lint (-l)
    --build (-b)
    --all (-a)
]: nothing -> nothing {
    let should_lint: bool = ($lint or $all)
    let should_build: bool = ($build or $all)

    ensure-node-modules

    let steps: list<record<label: string, cwd: string, cmd: string, args: list<string>>> = (
        build-steps $should_lint $should_build
    )

    $steps
    | each {
        let step: record<label: string, cwd: string, cmd: string, args: list<string>> = $in
        run-step $step
    }
    | ignore

    print "[check] all checks passed."
}
