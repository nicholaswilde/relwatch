
use builtin;
use str;

set edit:completion:arg-completer[relwatch] = {|@words|
    fn spaces {|n|
        builtin:repeat $n ' ' | str:join ''
    }
    fn cand {|text desc|
        edit:complex-candidate $text &display=$text' '(spaces (- 14 (wcswidth $text)))$desc
    }
    var command = 'relwatch'
    for word $words[1..-1] {
        if (str:has-prefix $word '-') {
            break
        }
        set command = $command';'$word
    }
    var completions = [
        &'relwatch'= {
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN env var, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand -h 'Print help'
            cand --help 'Print help'
            cand -V 'Print version'
            cand --version 'Print version'
            cand check 'Check installed vs upstream versions for configured targets'
            cand notify 'Fetch GitHub release notifications and compare against installed targets'
            cand compose 'Scan Docker Compose files for floating tags and check upstream OCI tags'
            cand list 'List configured targets without executing probes or network calls'
            cand init 'Write a starter .relwatch.toml in the current directory'
            cand doctor 'Check token resolution, config schema, and external probe dependencies'
            cand completions 'Generate shell completions to stdout'
            cand man 'Generate UNIX roff man page to stdout'
            cand update 'Self-update relwatch from GitHub Releases'
            cand self-update 'Self-update relwatch from GitHub Releases'
            cand help 'Print this message or the help of the given subcommand(s)'
        }
        &'relwatch;check'= {
            cand -g 'Filter targets by group name'
            cand --group 'Filter targets by group name'
            cand --node 'Filter targets by Proxmox node name'
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN env var, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;notify'= {
            cand -g 'Filter matched targets by group name'
            cand --group 'Filter matched targets by group name'
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN env var, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand -a 'Include already-read notifications instead of only unread notifications'
            cand --all 'Include already-read notifications instead of only unread notifications'
            cand --mark-read 'Mark matched GitHub notifications as read'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;compose'= {
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN env var, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --ignore-floating 'Do not flag floating tags as outdated/failing'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;list'= {
            cand -g 'Filter targets by group name'
            cand --group 'Filter targets by group name'
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN env var, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;init'= {
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN env var, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand -f 'Overwrite an existing .relwatch.toml file'
            cand --force 'Overwrite an existing .relwatch.toml file'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;doctor'= {
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN env var, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;completions'= {
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN env var, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;man'= {
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN env var, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;update'= {
            cand --version 'Install a specific release version (e.g. 0.2.0)'
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN env var, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --check 'Check if an update is available without installing it'
            cand -y 'Skip confirmation prompt'
            cand --yes 'Skip confirmation prompt'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;self-update'= {
            cand --version 'Install a specific release version (e.g. 0.2.0)'
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN env var, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --check 'Check if an update is available without installing it'
            cand -y 'Skip confirmation prompt'
            cand --yes 'Skip confirmation prompt'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;help'= {
            cand check 'Check installed vs upstream versions for configured targets'
            cand notify 'Fetch GitHub release notifications and compare against installed targets'
            cand compose 'Scan Docker Compose files for floating tags and check upstream OCI tags'
            cand list 'List configured targets without executing probes or network calls'
            cand init 'Write a starter .relwatch.toml in the current directory'
            cand doctor 'Check token resolution, config schema, and external probe dependencies'
            cand completions 'Generate shell completions to stdout'
            cand man 'Generate UNIX roff man page to stdout'
            cand update 'Self-update relwatch from GitHub Releases'
            cand help 'Print this message or the help of the given subcommand(s)'
        }
        &'relwatch;help;check'= {
        }
        &'relwatch;help;notify'= {
        }
        &'relwatch;help;compose'= {
        }
        &'relwatch;help;list'= {
        }
        &'relwatch;help;init'= {
        }
        &'relwatch;help;doctor'= {
        }
        &'relwatch;help;completions'= {
        }
        &'relwatch;help;man'= {
        }
        &'relwatch;help;update'= {
        }
        &'relwatch;help;help'= {
        }
    ]
    $completions[$command]
}
