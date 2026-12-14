export def shell-quote [
    value: string,
]: nothing -> string {
    let escaped: string = ($value | str replace --all "'" "'\\''")
    $"'($escaped)'"
}

export def make-wrapper [
    runtime_shell: string,
    target: string,
    wrapper_path: string,
    --prefixes: list<record<var: string, sep: string, value: string>> = [],
    --sets: list<record<var: string, value: string>> = [],
    --set-defaults: list<record<var: string, value: string>> = [],
    --flags: list<string> = [],
]: nothing -> nothing {
    let prefix_lines: list<string> = (
        $prefixes
        | each {|entry|
            let quoted_val: string = (shell-quote $entry.value)
            let quoted_sep: string = (shell-quote $entry.sep)
            [
                "export " $entry.var "=" $quoted_val
                "${" $entry.var ":+" $quoted_sep "$" $entry.var "}"
            ]
            | str join ""
        }
    )

    let set_lines: list<string> = (
        $sets
        | each {|entry|
            let quoted_val: string = (shell-quote $entry.value)
            $"export ($entry.var)=($quoted_val)"
        }
    )

    let default_lines: list<string> = (
        $set_defaults
        | each {|entry|
            let quoted_val: string = (shell-quote $entry.value)
            [
                "export " $entry.var "=${" $entry.var "-" $quoted_val "}"
            ]
            | str join ""
        }
    )

    let exec_parts: list<string> = (
        [(shell-quote $target)]
        | append ($flags | each {|flag| shell-quote $flag })
    )
    let exec_line: string = (
        [
            'exec -a "$0" '
            ($exec_parts | str join " ")
            ' "$@"'
        ]
        | str join ""
    )

    let lines: list<string> = (
        [$"#!($runtime_shell) -e"]
        | append $prefix_lines
        | append $set_lines
        | append $default_lines
        | append [$exec_line]
    )

    let parent_dir: string = ($wrapper_path | path dirname)
    mkdir $parent_dir
    $"($lines | str join (char newline))(char newline)" | save --force $wrapper_path
    ^chmod 0755 $wrapper_path
}

export def wrap-program [
    runtime_shell: string,
    program_path: string,
    --prefixes: list<record<var: string, sep: string, value: string>> = [],
    --sets: list<record<var: string, value: string>> = [],
    --set-defaults: list<record<var: string, value: string>> = [],
    --flags: list<string> = [],
]: nothing -> nothing {
    let dir: string = ($program_path | path dirname)
    let name: string = ($program_path | path basename)
    let hidden_path: string = ($dir | path join $".($name)-wrapped")

    mv $program_path $hidden_path

    (make-wrapper
        $runtime_shell
        $hidden_path
        $program_path
        --prefixes $prefixes
        --sets $sets
        --set-defaults $set_defaults
        --flags $flags
    )
}
